// SPDX-License-Identifier: MPL-2.0

//! TI's worked examples ([`worked`]) as a conformance suite. In the fast tier every vector must pass: every
//! instruction row has its semantics (`tests/processor.rs` pins the count), so a vector that stops at a row, an operand
//! form or a decode no unit implements fails like any other. The other tests check the data itself.
//!
//! `cargo test -p ngfxe-cpu-c55x --test examples listing -- --ignored --nocapture` prints every vector's bytes, its
//! disassembly and its verdict.

#![allow(clippy::print_stderr, clippy::disallowed_macros)]

mod worked;

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_isa_c55x::{Disasm, Form, Modes, Rows, decode_with};
use worked::asm::{Ctx, assemble};
use worked::run::{Verdict, run};
use worked::{Doc, errata, prose, units};

#[test]
fn every_implemented_vector_passes() {
    let mut problems = Vec::new();
    for v in worked::all() {
        match run(v).verdict {
            Verdict::Pass => {}
            Verdict::NotImplemented { unit, what } => {
                problems.push(format!("{}: not implemented ({unit}): {what}", v.cite()));
            }
            Verdict::Fail(d) => problems.push(format!(
                "{} [{}]: {}",
                v.cite(),
                v.text().replace('\n', " / "),
                d.join("; ")
            )),
            Verdict::NotAssembled(why) => problems.push(format!("{}: not assembled: {why}", v.cite())),
        }
    }
    assert!(
        problems.is_empty(),
        "{} vector(s) fail:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[test]
fn the_counts_by_unit() {
    let all = worked::all();
    // unit -> (pass, fail, not implemented)
    let mut by_unit: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    for v in &all {
        let o = run(v);
        let e = by_unit.entry(o.unit).or_default();
        match o.verdict {
            Verdict::Pass => e.0 += 1,
            Verdict::Fail(_) | Verdict::NotAssembled(_) => e.1 += 1,
            Verdict::NotImplemented { unit, .. } => {
                e.2 += 1;
                assert!(
                    [units::D, units::A, units::P, units::DECODER].contains(&unit),
                    "{}: waits on {unit}",
                    v.cite()
                );
            }
        }
    }
    eprintln!(
        "the worked examples: {} vectors (SPRU374G and SPRU371F) in the revision-2 page model",
        all.len()
    );
    eprintln!("  {:<22} {:>5} {:>5} {:>16}", "unit", "pass", "fail", "not implemented");
    let mut tot = (0, 0, 0);
    for (u, (p, f, n)) in &by_unit {
        eprintln!("  {u:<22} {p:>5} {f:>5} {n:>16}");
        tot = (tot.0 + p, tot.1 + f, tot.2 + n);
    }
    eprintln!("  {:<22} {:>5} {:>5} {:>16}", "total", tot.0, tot.1, tot.2);
    assert_eq!(tot.0 + tot.1 + tot.2, all.len());
}

/// The SPRU374G vector of `page`, example `ex`.
fn vector(page: &str, ex: u8) -> &'static worked::Vector {
    worked::all()
        .into_iter()
        .find(|v| v.doc == Doc::Spru374g && v.page == page && v.ex == ex)
        .unwrap_or_else(|| panic!("no vector for p. {page}"))
}

fn fails_with(v: &worked::Vector, what: &str) {
    match run(v).verdict {
        Verdict::Fail(d) => assert!(
            d.iter().any(|x| x.contains(what)),
            "{}: {d:?} does not name {what}",
            v.cite()
        ),
        other => panic!("{}: a planted error gave {other:?}", v.cite()),
    }
}

#[test]
fn the_harness_catches_a_planted_error() {
    // negative controls on vectors that pass: a wrong after value, and an effect the table leaves out
    let b = vector("5-86", 0); // B AC0
    assert_eq!(run(b).verdict, Verdict::Pass, "the control's base passes");
    let wrong_pc = worked::Vector {
        rows: &[
            (worked::Ac(0), 0x00_0000_403D, 0x00_0000_403D),
            (worked::Pc, 0x001F0A, 0x00403E),
        ],
        ..*b
    };
    fails_with(&wrong_pc, "PC: expected 00403E");
    let mov = vector("5-255", 0); // MOV *AR3+, AR1
    assert_eq!(run(mov).verdict, Verdict::Pass);
    let no_ar3 = worked::Vector {
        rows: &[(worked::Ar(1), 0xFC00, 0x3400), (worked::Mem(0x0200), 0x3400, 0x3400)],
        chosen: &[(worked::Ar(3), 0x0200)],
        note: "the control",
        ..*mov
    };
    fails_with(&no_ar3, "AR3 changed");
    let store = vector("5-271", 0); // MOV #248, *(#0501h)
    assert_eq!(run(store).verdict, Verdict::Pass);
    let unlisted = worked::Vector { rows: &[], ..*store };
    fails_with(&unlisted, "data word 000501h written");
}

/// Which planted defects the vectors kill (a vector that passes clean and fails with the defect on). Run with
/// `--features faults`.
#[cfg(feature = "faults")]
#[test]
fn the_planted_defects_the_vectors_kill() {
    use ngfxe_cpu_c55x::fault::{FAULTS, Faults};
    let all = worked::all();
    let clean: Vec<bool> = all.iter().map(|v| run(v).verdict == Verdict::Pass).collect();
    for row in FAULTS {
        let set = Faults::NONE.with(row.fault).0;
        let killers: Vec<String> = all
            .iter()
            .zip(&clean)
            .filter(|(v, ok)| **ok && matches!(worked::run::run_faulted(v, set).verdict, Verdict::Fail(_)))
            .map(|(v, _)| v.cite())
            .collect();
        eprintln!("{:?}: killed by {} vector(s) {killers:?}", row.fault, killers.len());
        if row.fault == ngfxe_cpu_c55x::fault::Fault::BranchSign {
            assert!(
                !killers.is_empty(),
                "a backward branch (p. 5-92) must catch the offset's lost sign"
            );
        }
    }
}

#[test]
fn every_vector_assembles_to_its_pages_instruction() {
    for v in worked::all() {
        let insns = worked::run::assemble(v).unwrap_or_else(|e| panic!("{}: {e}", v.cite()));
        assert!(!insns.is_empty(), "{}", v.cite());
        // TI's mnemonic is the first instruction's: the page's own
        let first = v.text().split_whitespace().next().unwrap();
        let syn = ngfxe_isa_c55x::ROWS[insns[0].row].syntax;
        let head: String = syn
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        assert!(
            first.to_ascii_uppercase().starts_with(&head) || syn.starts_with('{'),
            "{}: {first} assembled as row {} ({syn})",
            v.cite(),
            insns[0].row
        );
        // and each instruction decodes back, in revision 2's reading, to its row and length
        for i in &insns {
            let d = decode_with(&i.bytes, Rows::Rev2);
            match d.form {
                Form::Known(k) => assert_eq!(
                    (usize::from(k.row), usize::from(d.len)),
                    (i.row, i.bytes.len()),
                    "{}: {}",
                    v.cite(),
                    i.text
                ),
                Form::Unknown(u) => panic!("{}: {} decodes as {u:?}", v.cite(), i.text),
            }
        }
    }
}

#[test]
fn the_assembler_reads_tis_operand_forms() {
    // (text, where, symbols, bytes) -- each byte from SPRU374G Table 6-1's opcode and Table 6-2's operand encodings
    type Case = (&'static str, u32, &'static [(&'static str, u32)], &'static [u8]);
    let cases: &[Case] = &[
        // MOV Smem, dst: 1010 FDDD; *AR3+ is PPP m mmm 1 = 011 0 001 1
        ("MOV *AR3+, AR1", 0, &[], &[0xA9, 0x63]),
        // MOV K16, Smem (248 does not fit K8), *(#k23): 0011 0001 and a 3-byte extension after the opcode
        (
            "MOV #248, *(#0501h)",
            0,
            &[],
            &[0xFB, 0x31, 0x00, 0xF8, 0x00, 0x05, 0x01],
        ),
        // BCC L16, ARn_mod != #0 with *AR1(#6) (0010 1101 and its K16), the label 2 bytes past the 6-byte instruction
        (
            "BCC branch, *AR1(#6) != #0",
            0x4004,
            &[("branch", 0x400C)],
            &[0xFC, 0x2D, 0x00, 0x02, 0x00, 0x06],
        ),
        // BTST Baddr, src, TC1 with @#12 (SPRU374G §1.4.2 rule 2): dma 12 is 0001 100 0
        ("BTST @#12, T0, TC1", 0, &[], &[0xEC, 0x18, 0x48]),
        // MOV src, Smem through port() on the written operand: the write qualifier 9Ah
        ("MOV T2, port(@127)", 0, &[], &[0xC6, 0xFE, 0x9A]),
        // MOV Smem, dst through mmap(): the MMR's name gives the offset, the qualifier 98h follows
        ("MOV mmap(@AC0L), AR2", 0, &[], &[0xAA, 0x10, 0x98]),
        // DP direct with .dp (SPRU371F §6.3.1.1): Doffset = (FFF4h - FFF0h) & 7Fh = 4
        ("MOV @0FFF4h, T2", 0, &[(".dp", 0xFFF0)], &[0xA6, 0x08]),
        // BSET f-name: CARRY is ST0_55 bit 11
        ("BSET CARRY", 0, &[], &[0x46, 0xB1]),
        // the shortest form that holds the constant: MOV k4, dst
        ("MOV #3, AC0", 0, &[], &[0x3C, 0x30]),
    ];
    for &(text, at, symbols, want) in cases {
        let got = assemble(text, at, None, &[], &Ctx { symbols }).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(got.len(), 1, "{text}");
        assert_eq!(got[0].bytes, want, "{text}");
    }
    // what no row takes is refused, with a reason
    for bad in ["AND #0FC0, *AR1", "MOV #248, *AR8", "RETCC ACOV0 = #0"] {
        assert!(
            assemble(bad, 0, None, &[], &Ctx { symbols: &[] }).is_err(),
            "{bad} assembled"
        );
    }
}

#[test]
fn vectors_are_unique_and_cited() {
    let all = worked::all();
    let mut seen = BTreeMap::new();
    for v in &all {
        assert!(
            !v.page.is_empty() && !v.mnemonic.is_empty() && !v.ti.is_empty(),
            "{v:?}"
        );
        let key = (v.doc, v.page, v.ex, v.what);
        assert!(seen.insert(key, v.cite()).is_none(), "{} twice", v.cite());
        assert!(
            v.asm.is_none() || !v.note.is_empty() || !v.errata.is_empty(),
            "{}: an asm override says why",
            v.cite()
        );
        assert!(
            (v.chosen.is_empty() && v.fields.is_empty() && v.derived.is_empty()) || !v.note.is_empty(),
            "{}: chosen state says why",
            v.cite()
        );
    }
}

#[test]
fn the_errata_and_the_vectors_cite_each_other() {
    let all = worked::all();
    for v in &all {
        for id in v.errata {
            assert!(
                errata::ERRATA.iter().any(|e| e.id == *id),
                "{} cites the unknown erratum {id}",
                v.cite()
            );
        }
    }
    let mut ids = BTreeSet::new();
    for e in errata::ERRATA {
        assert!(ids.insert(e.id), "erratum {} twice", e.id);
        let used = all.iter().any(|v| v.errata.contains(&e.id));
        assert!(
            used || !e.vector.is_empty(),
            "erratum {} is cited by no vector and says nothing of one",
            e.id
        );
    }
}

#[test]
fn the_counts_are_the_manuals() {
    let all = worked::all();
    let valued_374: BTreeSet<(&str, u8)> = all
        .iter()
        .filter(|v| v.doc == Doc::Spru374g)
        .map(|v| (v.page, v.ex))
        .collect();
    let prose_374 = prose::PROSE.iter().filter(|p| p.doc == Doc::Spru374g).count();
    assert_eq!(valued_374.len(), 133, "SPRU374G's examples with a Before/After table");
    assert_eq!(prose_374, 199, "SPRU374G's prose-only examples");
    assert_eq!(valued_374.len() + prose_374, 332, "SPRU374G's example headings");
    for p in prose::PROSE {
        assert!(
            !valued_374.contains(&(p.page, p.ex)) || p.doc != Doc::Spru374g,
            "{} {} is both valued and prose",
            p.page,
            p.ex
        );
    }
}

#[test]
#[ignore = "a listing for the reader: every vector's bytes, disassembly and verdict"]
fn listing() {
    for v in worked::all() {
        let at = worked::run::code_at(v);
        match worked::run::assemble(v) {
            Err(e) => eprintln!("{:<40} {:<50} ERR {e}", v.cite(), v.text().replace('\n', " / ")),
            Ok(insns) => {
                let mut pc = at;
                for i in insns {
                    let d = decode_with(&i.bytes, Rows::Rev2);
                    let hex: Vec<String> = i.bytes.iter().map(|b| format!("{b:02X}")).collect();
                    eprintln!(
                        "{:<40} {:<50} row {:>3} [{}] {}",
                        v.cite(),
                        i.text,
                        i.row,
                        hex.join(" "),
                        Disasm::new(&d, pc, Modes::default())
                    );
                    pc += i.bytes.len() as u32;
                }
            }
        }
        let o = run(v);
        eprintln!("    -> {:?} ({})", o.verdict, o.unit);
    }
    // the rows the examples reach, and Table 6-1's rows no valued example reaches
    let covered: BTreeSet<usize> = worked::all()
        .iter()
        .filter_map(|v| worked::run::assemble(v).ok())
        .flatten()
        .map(|i| i.row)
        .collect();
    eprintln!("rows with a valued example: {}", covered.len());
    let table61 = ngfxe_isa_c55x::ROWS.iter().enumerate().filter(|(_, r)| {
        r.role == ngfxe_isa_c55x::Role::Insn && matches!(r.cite, ngfxe_isa_c55x::table::Cite::Table61 { .. })
    });
    let mut uncovered = BTreeSet::new();
    for (i, r) in table61 {
        if !covered.contains(&i) {
            uncovered.insert(i);
            eprintln!("no valued example: row {i:>3} {} ({})", r.syntax, units::prospective(i));
        }
    }
    // the prose examples' rows, as far as TI's text assembles as it stands
    let mut prose_rows = BTreeSet::new();
    let mut refused = 0;
    for p in prose::PROSE {
        let at = if p.page == "5-127" { 0x1000 } else { 0 };
        match assemble(
            p.ti,
            at,
            None,
            &[],
            &Ctx {
                symbols: &[("FOO", 0x2000)],
            },
        ) {
            Ok(insns) => prose_rows.extend(insns.iter().map(|i| i.row)),
            Err(e) => {
                refused += 1;
                eprintln!(
                    "prose not assembled: {} p. {} {}: {e}",
                    p.doc.name(),
                    p.page,
                    p.ti.replace('\n', " / ")
                );
            }
        }
    }
    let reached = prose_rows.intersection(&uncovered).count();
    eprintln!(
        "prose: {} examples, {refused} not assembled as printed; they reach {} rows, {reached} of them without a \
         valued example",
        prose::PROSE.len(),
        prose_rows.len()
    );
}
