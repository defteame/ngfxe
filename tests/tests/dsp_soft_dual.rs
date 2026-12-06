// SPDX-License-Identifier: MPL-2.0

//! The soft-dual packets on the tested builds (the delta register's `L3-SD-FAMILY`, `L3-SD-LAYOUT`, `L3-SD-MEM`,
//! `L3-SD-MAR`): the census of every `0x88`–`0x8F` head and the firmware-level experiments that decide the adopted
//! reading. An absent die is a loud skip.
//!
//! - `census`: the vector reach and the table reach with the packets decoded. Every head `0x8A`–`0x8F` the reaches meet
//!   decodes; the reaches stay self-consistent (as `dsp_tables.rs` checks the table reach); every packet is at most six
//!   bytes (SPRU374G §2.2) and none pairs with what follows it (no parallel-enable bit, no `9Eh`, no qualifier after
//!   one). The linear sweep's code blocks' heads are counted, decoded or not. The golden rows are hash-only
//!   (`tests/golden/lle/soft-dual.tsv`). `NGFXE_SD_CENSUS`, a directory outside any git tree: the whole census (each
//!   packet's address, bytes, fields, disassembly and the instructions around it) is written there per build. It holds
//!   firmware bytes, so never in a tree.
//! - `discard`, v2's discard path (A 04.08 `0x01CD6E`, A 06.34 `0x01CD9A`, family B `0x019A28`; the first stop at its
//!   `8Ch` packet): a sixteen-pass local loop that reads two words from `MFIRXSR` (port `848Ah`) and stores them by
//!   `MOV T0, *AR0+ || MOV T1, *AR3+` into two eight-word circular buffers. Called from the bare core at `main`'s first
//!   idle with 40 words queued on the port, it must read exactly 32 and return with the buffers holding the block's
//!   last eight I words and last eight Q words in order, both pointers back at their buffers' starts.
//! - `distance`, the weighted-distance search (A 04.08 and A 06.34 `0x82583D`, family B `0x82593F`): its 8D packets
//!   read coherently only with the second opcode first (`L3-SD-LAYOUT`). Four packets form x − c for the first entry;
//!   the block loop weights the previous entry's differences while forming the next's (the pair's execute phase reads
//!   Tn before the SUB writes it) and keeps the least weighted square distance. Called with a seeded codebook, weights
//!   and target (no firmware constant), it must return the argmin on every seeded draw; the same loop rewritten with
//!   each packet's two instructions one after the other (the sequential reading) must not.
//! - `fir`, the decimating FIR (A 04.08 `0x8557A3`, A 06.34 `0x85525C`, family B `0x8475CC`): two outputs a pass
//!   through ten taps (a dual `MPY`, nine dual `MAC`s), each stored by a MAR-class packet `MOV rnd(HI(saturate(ACx <<
//!   T0))), *AR3+ || ASUB #6, ARn` (`L3-SD-MAR`: the first's whole operand byte, `*AR3+`; the MAR's TAy in the prefix).
//!   Called with seeded taps and samples, every output must be the FIR of its taps at twice the output index.

use ngfxe_tests::lead3;
use ngfxe_tests::soft_dual;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use lead3::kernel_builds as builds;
use ngfxe_c55x_kit::dct4::call::{Ended, call, map_trampoline};
use ngfxe_cpu_c55x::{BareBus, Config, LEAD3_SECTION, Lead3};
use ngfxe_fw_analyze::c55x::coverage::{BlockClass, coverage, linear};
use ngfxe_fw_analyze::c55x::{Options, Reach, descend, descend_with_tables};
use ngfxe_fw_mcu::dsp::{DspImage, Flash, Program, dsp_image};
use ngfxe_isa_c55x::decode::{Form, Insn, Unknown, decode};
use ngfxe_isa_c55x::soft_dual::{Class, SoftDual};
use ngfxe_isa_c55x::table::Qual;
use ngfxe_isa_c55x::{Disasm, Modes};
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::golden;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::sha16;
use soft_dual::{self as sd, FifoBus};

const GOLDEN: &str = include_str!("../golden/lle/soft-dual.tsv");
const RECORD: &str = "soft-dual.tsv";

/// The directory the private census goes to, when set (never inside a git tree).
const CENSUS_VAR: &str = "NGFXE_SD_CENSUS";

// ---------------------------------------------------------------------------------------------------------------
// The census

fn class_name(p: &SoftDual) -> &'static str {
    match p.class {
        Class::Memory => "mem",
        Class::Mar => "mar",
    }
}

fn text(i: &Insn, at: u32) -> String {
    format!("{}", Disasm::new(i, at, Modes::default()))
}

/// Where a private census may be written: `NGFXE_SD_CENSUS`, outside any git tree.
fn census_dir() -> Result<Option<PathBuf>, Failed> {
    let Some(d) = std::env::var_os(CENSUS_VAR).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let dir = PathBuf::from(d);
    let mut p = Some(dir.as_path());
    while let Some(q) = p {
        if q.join(".git").exists() {
            return Err(fail(format!("{CENSUS_VAR} = {} is inside a git tree", dir.display())));
        }
        p = q.parent();
    }
    std::fs::create_dir_all(&dir).map_err(fail)?;
    Ok(Some(dir))
}

/// The census's canonical rows and, when asked for, its private listing.
fn census(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let d: DspImage = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let flash = Flash::of(&nor).map_err(fail)?;
    let program = Program::new(flash, &d.boot.sections);
    let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
    let vectors = descend(&program, &seeds, &Options::LEAD3);
    let (reach, _) = descend_with_tables(&program, &seeds, &Options::LEAD3, d.boot.cinit.as_ref());
    for (name, r) in [("vector", &vectors), ("table", &reach)] {
        c.eq(&format!("{name} reach: stops"), r.stops(), vec![])?;
        c.eq(
            &format!("{name} reach: targets inside an instruction"),
            r.overlaps(),
            vec![],
        )?;
        c.eq(
            &format!("{name} reach: decodes sharing a byte"),
            r.shared_starts(),
            vec![],
        )?;
        c.eq(
            &format!("{name} reach: targets on a pair's second half"),
            r.into_pairs(),
            vec![],
        )?;
        c.eq(&format!("{name} reach: targets in no store"), r.unmapped.len(), 0)?;
    }
    let packets = |r: &Reach| -> Vec<(u32, u32, Insn, SoftDual)> {
        r.sites
            .iter()
            .filter_map(|(a, s)| s.insn.soft_dual().map(|p| (*a, s.flash, s.insn, p)))
            .collect()
    };
    let (pv, pt) = (packets(&vectors), packets(&reach));
    // none longer than six bytes, none pairing with what follows it
    let mut by: BTreeMap<String, u32> = BTreeMap::new();
    let mut canon = String::new();
    let mut listing = String::new();
    let sites: Vec<(u32, Insn)> = reach.sites.iter().map(|(a, s)| (*a, s.insn)).collect();
    for (a, fl, i, p) in &pt {
        c.ok(&format!("{a:06X}: at most six bytes"), p.len <= 6)?;
        let next = program.code(a + u32::from(p.len)).map(decode);
        c.ok(
            &format!("{a:06X}: nothing pairs with the packet"),
            next.is_none_or(|j| {
                !j.pairs_with_previous() && !matches!(j.form, Form::Unknown(Unknown::StrayQualifier(_)))
            }),
        )?;
        if let Some(bytes) = program.code(a + u32::from(p.len))
            && let Some(&b) = bytes.first()
        {
            c.ok(
                &format!("{a:06X}: no qualifier after the packet"),
                Qual::of(b).is_none(),
            )?;
        }
        *by.entry(format!("{:02X}", i.head())).or_default() += 1;
        *by.entry(class_name(p).to_owned()).or_default() += 1;
        *by.entry(format!("len{}", p.len)).or_default() += 1;
        let rows = (p.first.insn.known().unwrap().row, p.second.insn.known().unwrap().row);
        let _ = writeln!(
            canon,
            "{a:06X} {} {} {} {:?} {:?} {}",
            class_name(p),
            rows.0,
            rows.1,
            p.first.dual,
            p.second.dual,
            p.len
        );
        // the private listing: the bytes, the fields, the disassembly, the instructions around it
        let bytes = program.code(*a).unwrap_or(&[]);
        let k = sites.iter().position(|(s, _)| s == a).unwrap_or(0);
        let around = |range: std::ops::Range<usize>| -> String {
            sites
                .get(range)
                .unwrap_or(&[])
                .iter()
                .map(|(s, j)| format!("{s:06X}: {}", text(j, *s)))
                .collect::<Vec<_>>()
                .join(" ; ")
        };
        let fields = match p.class {
            Class::Memory => format!(
                "Xmem {:06b} Ymem {:06b}",
                p.first.dual.unwrap_or(0),
                p.second.dual.unwrap_or(0)
            ),
            Class::Mar => format!(
                "operand byte {:02X} TAy {:X} code {:X}",
                bytes.get(1).copied().unwrap_or(0),
                bytes.get(2).copied().unwrap_or(0) >> 4,
                bytes.get(3).copied().unwrap_or(0) & 0xF
            ),
        };
        let _ = writeln!(
            listing,
            "{a:06X} (flash {fl:06X}) [{}] {} {fields}\n    {}\n    before: {}\n    after: {}",
            bytes
                .iter()
                .take(usize::from(p.len))
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" "),
            class_name(p),
            text(i, *a),
            around(k.saturating_sub(3)..k),
            around(k + 1..k + 4),
        );
    }
    // the linear sweep's code blocks: every soft-dual head, decoded or not
    let lin = linear(&flash);
    let blocks = coverage(&flash, &reach, &lin);
    let code: std::collections::BTreeSet<u32> = blocks
        .iter()
        .filter(|b| b.class == BlockClass::Code)
        .map(|b| b.start)
        .collect();
    let in_code = |a: u32| code.contains(&(ngfxe_fw_mcu::dsp::flash_of_program(a) & !0x3FF));
    let (mut lin_ok, mut lin_no) = (BTreeMap::<u8, u32>::new(), BTreeMap::<u8, u32>::new());
    let _ = writeln!(
        listing,
        "\nthe linear sweep's code blocks, the heads the reach does not hold:"
    );
    for (a, i) in &lin {
        let h = i.head();
        if h & 0xF8 != 0x88 || !in_code(*a) {
            continue;
        }
        let bucket = if i.soft_dual().is_some() {
            &mut lin_ok
        } else {
            &mut lin_no
        };
        *bucket.entry(h).or_default() += 1;
        if !reach.sites.values().any(|s| s.flash == *a) {
            let bytes = flash.code_xip(*a).unwrap_or(&[]);
            let _ = writeln!(
                listing,
                "{a:06X} [{}] {}",
                bytes
                    .iter()
                    .take(8)
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                text(i, *a)
            );
        }
    }
    if let Some(dir) = census_dir()? {
        std::fs::write(dir.join(format!("{build}.txt")), &listing).map_err(fail)?;
        say(&format!("{build}: the census in {}", dir.display()));
    }
    let counts = |m: &BTreeMap<String, u32>| m.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>().join(" ");
    let heads = |m: &BTreeMap<u8, u32>| {
        m.iter()
            .map(|(k, v)| format!("{k:02X}:{v}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    say(&format!(
        "{build}: vector reach {} instructions, {} packets; table reach {} instructions, {} packets [{}]",
        vectors.instructions(),
        pv.len(),
        reach.instructions(),
        pt.len(),
        counts(&by)
    ));
    let rows = vec![
        (
            "vector-reach".to_owned(),
            format!("insns {} packets {}", vectors.instructions(), pv.len()),
        ),
        (
            "table-reach".to_owned(),
            format!(
                "insns {} packets {} [{}] sha {}",
                reach.instructions(),
                pt.len(),
                counts(&by),
                sha16(&canon)
            ),
        ),
        (
            "linear-code".to_owned(),
            format!("decoded [{}] not [{}]", heads(&lin_ok), heads(&lin_no)),
        ),
    ];
    golden::pin(c, GOLDEN, RECORD, build, &rows, None)
}

// ---------------------------------------------------------------------------------------------------------------
// The calls (their inputs and answers: `soft_dual`, shared with the trace replay)

/// The boot to `main`'s first idle, as a snapshot and its bus.
fn booted(build: &'static str) -> Result<(Vec<u8>, Box<lead3::Boot>), Failed> {
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let mut boot = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
    if boot.gate.is_none() {
        return Err(fail(format!("{build}: the boot did not reach main's first idle")));
    }
    let snap = lead3::snapshot(&mut boot.core);
    Ok((snap, boot))
}

fn discard(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let (snap, boot) = booted(build)?;
    let mut core: Lead3<FifoBus> = Lead3::new(Config::lead3());
    ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, &snap).map_err(fail)?;
    core.regs_mut().idle = false;
    let words = sd::discard_words();
    let mut bus = FifoBus {
        inner: boot.bus.inner.clone(),
        fifo: words.iter().copied().collect(),
        taken: 0,
        empty: 0,
    };
    sd::discard_context(core.regs_mut());
    let entry = sd::discard_of(build);
    let map = |b: &mut FifoBus, code: &[u8]| map_trampoline(&mut b.inner, code);
    let n = sd::run_call(&mut core, &mut bus, map, entry, 10_000).map_err(|e| fail(format!("{build}: {e}")))?;
    let (bsa01, bsa23) = (u32::from(core.regs().bsa[0]), u32::from(core.regs().bsa[1]));
    let buf = |base: u32| -> Vec<u16> { (0..8).map(|k| bus.inner.word(base + k).unwrap_or(0)).collect() };
    let (i_buf, q_buf) = (buf(bsa01), buf(bsa23));
    let i_want: Vec<u16> = (8..16).map(|k| words[2 * k]).collect();
    let q_want: Vec<u16> = (8..16).map(|k| words[2 * k + 1]).collect();
    say(&format!(
        "{build} v2's discard path {entry:06X}: returned after {n} instructions, {} words read of the port ({} past \
         the queue), the buffers at {bsa01:04X}/{bsa23:04X}",
        bus.taken, bus.empty
    ));
    c.eq("the words the path reads from MFIRXSR", (bus.taken, bus.empty), (32, 0))?;
    c.eq("the I buffer: the block's last eight I words", i_buf, i_want)?;
    c.eq("the Q buffer: the block's last eight Q words", q_buf, q_want)?;
    c.eq(
        "AR0 and AR3 back at their buffers' starts",
        (core.regs().ar[0], core.regs().ar[3]),
        (0, 0),
    )?;
    Ok(())
}

/// One call of the search on a seeded draw: the index it returns, or how it ended; and the argmin.
fn search(core: &mut Lead3<BareBus>, bus: &mut BareBus, entry: u32, seed: u32) -> (Result<usize, String>, usize) {
    let want = sd::search_inputs(&mut |w, v| bus.put_words(w, v), core.regs_mut(), seed);
    let rep = call(core, bus, entry, 200_000);
    let got = match rep.ended {
        Ended::Returned => Ok((core.regs().ac[0] & 0xFFFF) as usize),
        Ended::Stopped(s) => Err(format!("stop at {:06X}: {}", s.pc, s.stop)),
        Ended::Idle => Err("idle".to_owned()),
        Ended::Budget => Err(format!("budget at {:06X}", rep.pc)),
    };
    (got, want)
}

/// The search's loop with each packet's two instructions written one after the other (the sequential reading): the
/// members' revision-2 encodings, whose operand bytes read as the dual operands (`placeholder`).
fn sequential(bus: &mut BareBus, entry: u32) -> usize {
    let mut n = 0;
    let mut a = entry;
    while a < entry + 0x60 {
        let mut w = [0u8; 8];
        for (k, b) in w.iter_mut().enumerate() {
            *b = bus.byte(a + k as u32).unwrap_or(0);
        }
        let i = decode(&w);
        if let Some(p) = i.soft_dual() {
            let (f, s) = (p.first.insn, p.second.insn);
            let (lf, ls) = (usize::from(f.len), usize::from(s.len));
            let mut bytes = f.word.to_be_bytes()[..lf].to_vec();
            bytes.extend_from_slice(&s.word.to_be_bytes()[..ls]);
            assert_eq!(bytes.len(), usize::from(p.len), "the two instructions fill the packet");
            bus.load(a, &bytes);
            n += 1;
        }
        a += u32::from(i.len.max(1));
    }
    n
}

fn distance(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let (snap, boot) = booted(build)?;
    let entry = sd::distance_of(build);
    let mut rows = Vec::new();
    for (name, rewrite) in [("the packets", false), ("the sequential reading", true)] {
        let mut hits = 0;
        let mut runs = 0;
        let mut last = String::new();
        for seed in 0..8u32 {
            let (mut core, mut bus) = lead3::plain(&snap, &boot.bus);
            if rewrite {
                let n = sequential(&mut bus, entry);
                c.eq("the packets the search's code holds", n, 8)?;
            }
            let (got, want) = search(&mut core, &mut bus, entry, sd::SEARCH_SEED + seed);
            runs += 1;
            if got.as_ref() == Ok(&want) {
                hits += 1;
            }
            last = format!("{got:?} (want {want})");
        }
        say(&format!(
            "{build} the weighted-distance search {entry:06X}, {name}: the argmin found in {hits} of {runs} draws (last {last})"
        ));
        rows.push((name, hits, runs));
    }
    c.eq("the packets: the argmin every draw", (rows[0].1, rows[0].2), (8, 8))?;
    c.ok(
        "the sequential reading: not the argmin every draw",
        rows[1].1 < rows[1].2,
    )?;
    Ok(())
}

fn fir(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let (snap, boot) = booted(build)?;
    let entry = sd::fir_of(build).0;
    let (mut core, mut bus) = lead3::plain(&snap, &boot.bus);
    let want = sd::fir_inputs(&mut |w, v| bus.put_words(w, v), core.regs_mut(), build);
    let rep = call(&mut core, &mut bus, entry, 100_000);
    let got: Vec<u16> = (0..2 * sd::PASSES as u32)
        .map(|k| bus.word(sd::OUT + k).unwrap_or(0))
        .collect();
    say(&format!(
        "{build} the decimating FIR {entry:06X}: {:?}; {} of {} outputs the FIR of its taps",
        rep.ended,
        got.iter().zip(&want).filter(|(a, b)| a == b).count(),
        want.len()
    ));
    c.eq("the FIR returns", rep.ended, Ended::Returned)?;
    c.eq("every output the FIR of its taps at twice its index", got, want)?;
    c.eq(
        "nothing past the outputs written",
        bus.word(sd::OUT + 2 * sd::PASSES as u32),
        Some(0xDEAD),
    )?;
    Ok(())
}

fn trials_for(build: &'static str) -> Vec<Trial> {
    // one skipped trial for a build without its die
    if let Err(e) = ngfxe_testkit::corpus::die_or_why(build) {
        return vec![trial::no_die(&format!("soft-dual {build}"), &e).with_kind(Root::Cache.canonical())];
    }
    let one = |what: &'static str, f: fn(&'static str, &mut Checks) -> Result<(), Failed>| {
        trial::on_die(&format!("soft-dual {what} {build}"), build, false, move |c| f(build, c))
    };
    vec![
        one("census", census),
        one("discard", discard),
        one("distance", distance),
        one("fir", fir),
    ]
}

fn main() {
    trial::run_within_jobs(builds().into_iter().flat_map(trials_for).collect());
}
