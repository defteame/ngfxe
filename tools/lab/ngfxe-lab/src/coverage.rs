// SPDX-License-Identifier: MPL-2.0

//! **The coverage table**: per row of SPRU375G Table 6-1 and per delta row of the Lead3's page model, which oracle
//! checked it —
//!
//! - **the worked examples**, a valued worked example (the core's, `ngfxe-cpu-c55x/tests/worked`: the rows its vectors
//!   assemble to, [`WORKED_WITHOUT`] listing the others, as `cargo test -p ngfxe-cpu-c55x --test examples -- --ignored
//!   listing` prints them);
//! - **the row differential**, the row ran from random states in each page model (`ran`), or both machines stopped
//!   alike on every case (`stops`: a form the model does not define);
//! - **the program differential**, the row retired inside a random program ([`PROGRAMS_COUNT`] per model and shape, the
//!   drivers' generator and census: the default programs, interrupts everywhere, soft-dual pairs and the other paired
//!   execute-conditionally head);
//! - **the pair differential**, the row ran as a parallel pair's second member ([`PAIRS_PER_ROW`] pairs a row), and a
//!   soft-dual class's packets ran in the pair differential's cases (run again from the state they left);
//! - **the mode matrices**, the row ran under the mode matrices;
//!
//! and under the Lead3's page model the two soft-dual classes (the delta register's `L3-SD-MEM` and `L3-SD-MAR`) as
//! rows of their own, by the reference's numbers for them (`SoftForm::row`): the drivers' packets of each class (the
//! row differential, the program differential, the pair differential, the mode matrices), and the firmware's;
//!
//! and, for a row no worked example checks — **exposed**: both sides could share a misreading of one sentence — the
//! later oracle that closes it: the firmware reaches the row on some build (the tested builds' reached code, when the
//! dies are present), so the firmware trials judge it end to end and, for the D unit's datapath, the codecs' trials
//! bit-exact; or no build reaches it, and nothing needs to.
//!
//! A generator, run by hand: `cargo run --release -p ngfxe-lab -- coverage`. Seeded, so the same table on every host
//! (the firmware column needs the dies).

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_c55x_kit::{CoreUnderTest, shared_row};
use ngfxe_c55x_ref::decode::{Decoder, SoftForm, delta_form};
use ngfxe_c55x_ref::diff::drivers::{
    Sequences, both_models, mode_matrices, pair_differential, program_census, row_differential,
};
use ngfxe_c55x_ref::model::Config;
use ngfxe_c55x_ref::model::sem;
use ngfxe_c55x_ref::shared::{PageModel, RowId};
use ngfxe_c55x_ref::table::ROWS;
use ngfxe_testkit::trial::Trial;

/// The Table 6-1 rows (the ISA table's indices, 0-based) the core's the worked examples vectors do not reach.
const WORKED_WITHOUT: [u16; 277] = [
    2, 4, 5, 6, 7, 9, 10, 11, 12, 14, 21, 30, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
    50, 51, 52, 53, 54, 56, 57, 59, 64, 68, 69, 70, 71, 73, 75, 76, 77, 78, 80, 81, 83, 84, 86, 87, 88, 90, 91, 92, 93,
    94, 95, 96, 98, 100, 101, 103, 104, 105, 106, 107, 108, 109, 110, 111, 113, 114, 115, 116, 118, 121, 123, 124, 125,
    126, 129, 134, 136, 138, 140, 141, 142, 143, 144, 145, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160,
    161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 174, 176, 177, 178, 179, 180, 181, 182, 183, 185, 186,
    187, 189, 190, 191, 192, 193, 196, 198, 200, 201, 206, 207, 208, 209, 210, 211, 213, 214, 215, 216, 224, 225, 226,
    227, 230, 233, 234, 236, 238, 239, 242, 243, 244, 245, 246, 247, 248, 249, 252, 253, 254, 255, 256, 257, 258, 259,
    260, 261, 262, 263, 264, 265, 266, 267, 268, 269, 270, 271, 272, 273, 274, 275, 276, 277, 279, 281, 282, 284, 286,
    287, 288, 290, 291, 292, 293, 294, 296, 297, 299, 300, 301, 302, 303, 304, 306, 307, 308, 309, 310, 311, 313, 314,
    315, 316, 317, 318, 319, 320, 323, 324, 325, 326, 327, 328, 329, 330, 333, 334, 335, 336, 337, 338, 339, 340, 341,
    342, 343, 344, 345, 347, 349, 353, 354, 355, 356, 357, 358, 360, 364, 365, 366, 367, 368, 369, 370, 371, 373, 375,
    379, 382, 383, 384, 385, 386, 387, 388, 389, 390,
];

/// The random programs per page model and shape the program differential column counts.
const PROGRAMS_COUNT: u32 = 2_000;

/// The pairs per row and page model the pair differential column counts (the fast tier's size, `c55x_rows.rs`).
const PAIRS_PER_ROW: u32 = 64;

/// The rows the program differential's programs retire in each model -- its four shapes (the default, interrupts
/// everywhere, soft-dual pairs, the other paired execute-conditionally head), the long tier's seeds,
/// [`PROGRAMS_COUNT`] programs each -- counted by the drivers' census on the reference alone (the rows, not the
/// comparison, which is `c55x_sequences.rs`'s).
fn programs_rows(model: PageModel) -> BTreeSet<u16> {
    let one = [Config::new(model)];
    let mut out = BTreeSet::new();
    for (seed, shape) in [
        (0xD17B_0B25 ^ 0x5EED, Sequences::DEFAULT),
        (0xD19B_0B25 ^ 0x5EED, Sequences::INTERRUPTS),
        (0xD19B_50F7 ^ 0x5EED, Sequences::SOFT_DUAL),
        (0xD19B_9F25 ^ 0x5EED, Sequences::XCC_AFTER),
    ] {
        out.extend(program_census(&one, seed, PROGRAMS_COUNT, 8, 200, &shape).rows);
    }
    out
}

/// The rows the tested builds' reached code decodes to, in the shared numbering, and the families (A, B) reaching
/// each; empty without the dies.
fn firmware_rows() -> (BTreeMap<u16, BTreeSet<char>>, usize) {
    use ngfxe_fw_analyze::c55x::{Options, descend_with_tables};
    use ngfxe_fw_mcu::dsp::{Flash, Program, dsp_image};
    use ngfxe_isa_c55x::decode::Form;
    use ngfxe_isa_c55x::soft_dual::Class;
    let mut out: BTreeMap<u16, BTreeSet<char>> = BTreeMap::new();
    let mut builds = 0;
    for build in ngfxe_tests::builds().trialled().family("upp").lle().upp() {
        let Some(path) = ngfxe_tests::die(build.name) else {
            continue;
        };
        builds += 1;
        let family = build.program.map_or('?', |p| p.letter());
        let img = std::fs::read(&path).unwrap();
        let d = dsp_image(&img).unwrap();
        let program = Program::of(Flash::of(&img).unwrap(), &d.boot);
        let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
        let (reach, _) = descend_with_tables(&program, &seeds, &Options::LEAD3, d.boot.cinit.as_ref());
        let shared = |x: &ngfxe_isa_c55x::Insn| {
            let Form::Known(k) = x.form else { return None };
            shared_row(usize::from(k.row)).map(|r| r.0)
        };
        for (_, x) in reach.in_flash_order() {
            // a soft-dual packet: its class, and its members' rows as reached rows
            let rows = match x.soft_dual() {
                Some(p) => vec![
                    Some(match p.class {
                        Class::Memory => SoftForm::Mem.row().0,
                        Class::Mar => SoftForm::Mar.row().0,
                    }),
                    shared(&p.first.insn),
                    shared(&p.second.insn),
                ],
                None => vec![shared(&x)],
            };
            for r in rows.into_iter().flatten() {
                out.entry(r).or_default().insert(family);
            }
        }
    }
    (out, builds)
}

/// The instrument's one run: the table.
pub(crate) fn trials() -> Vec<Trial> {
    vec![Trial::test(
        "coverage: the core's coverage table by oracle, per row of SPRU375G Table 6-1 and per delta row (a generator)",
        || {
            coverage_table();
            Ok(())
        },
    )]
}

fn coverage_table() {
    let mut b2r: BTreeMap<PageModel, BTreeMap<u16, (u64, u64)>> = BTreeMap::new();
    let mut b3r: BTreeMap<PageModel, BTreeMap<u16, (u64, u64)>> = BTreeMap::new();
    let mut b2pr: BTreeMap<PageModel, BTreeMap<u16, (u64, u64)>> = BTreeMap::new();
    for c in both_models() {
        let one = std::slice::from_ref(&c);
        let rep = row_differential(&mut CoreUnderTest::new(), one, 0xD17B_C0DE, 64);
        assert_eq!(rep.mismatches, 0, "rows: {}", rep.summary());
        b2r.insert(c.model, rep.rows);
        let rep = pair_differential(&mut CoreUnderTest::new(), one, 0xD19B_C0DE, PAIRS_PER_ROW);
        assert_eq!(rep.mismatches, 0, "pairs: {}", rep.summary());
        b2pr.insert(c.model, rep.rows);
        let rep = mode_matrices(&mut CoreUnderTest::new(), one, 0xD17B_C0DE, 1, 1);
        assert_eq!(rep.mismatches, 0, "modes: {}", rep.summary());
        b3r.insert(c.model, rep.rows);
    }
    let b2s: BTreeMap<PageModel, BTreeSet<u16>> = [PageModel::Rev2, PageModel::Lead3Mdp]
        .iter()
        .map(|m| (*m, programs_rows(*m)))
        .collect();
    let (fw, builds) = firmware_rows();
    let worked_without: BTreeSet<u16> = WORKED_WITHOUT.iter().map(|i| i + 1).collect();

    let lead3 = Decoder::new(PageModel::Lead3Mdp);
    let mut rows: Vec<u16> = ROWS.iter().map(|r| r.id).collect();
    rows.extend(lead3.delta_rows());
    if lead3.soft_dual_head(0x8A) {
        rows.extend(SoftForm::ALL.iter().map(|f| f.row().0));
    }
    let mark = |m: &BTreeMap<u16, (u64, u64)>, r: u16| match m.get(&r) {
        Some((_, ran)) if *ran > 0 => "ran",
        Some((c, _)) if *c > 0 => "stops",
        _ => "—",
    };
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut paired = [0usize; 3];
    println!(
        "| row | form | class | worked examples | rows rev. 2 | rows Lead3 | programs | pairs | modes | firmware | oracle beyond worked examples |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for r in rows {
        let (form, table61) = if !RowId(r).is_delta() {
            (ROWS[usize::from(r) - 1].syn.to_owned(), true)
        } else {
            (
                match (delta_form(RowId(r)), SoftForm::of_row(RowId(r))) {
                    (Some(f), _) => format!("{} form {}", f.id, f.form),
                    (None, Some(s)) => format!("{}: a soft-dual packet", s.id()),
                    (None, None) => "?".to_owned(),
                },
                false,
            )
        };
        let class = sem::class(r);
        let qualifier = table61 && ngfxe_c55x_ref::decode::QUALIFIER_ROWS.contains(&r);
        let b1 = if !table61 {
            "—"
        } else if qualifier || !worked_without.contains(&r) {
            "yes"
        } else {
            "no"
        };
        let programs_mark = |m: PageModel| b2s[&m].contains(&r);
        let s_mark = match (programs_mark(PageModel::Rev2), programs_mark(PageModel::Lead3Mdp)) {
            (true, true) => "both",
            (true, false) => "rev. 2",
            (false, true) => "Lead3",
            (false, false) => "—",
        };
        let p_mark = match (mark(&b2pr[&PageModel::Rev2], r), mark(&b2pr[&PageModel::Lead3Mdp], r)) {
            ("ran", "ran") => "both",
            ("ran", _) => "rev. 2",
            (_, "ran") => "Lead3",
            _ => "—",
        };
        match p_mark {
            "both" => paired[0] += 1,
            "rev. 2" => paired[1] += 1,
            "Lead3" => paired[2] += 1,
            _ => {}
        }
        let modes_mark = match (mark(&b3r[&PageModel::Rev2], r), mark(&b3r[&PageModel::Lead3Mdp], r)) {
            ("ran", "ran") => "both",
            ("ran", _) => "rev. 2",
            (_, "ran") => "Lead3",
            _ => "—",
        };
        let fw_mark = match fw.get(&r) {
            Some(f) if builds > 0 => f.iter().collect::<String>(),
            _ if builds == 0 => "?".to_owned(),
            _ => "—".to_owned(),
        };
        let beyond = if b1 == "yes" {
            "worked examples".to_owned()
        } else if builds == 0 {
            "exposed: ? (no dies)".to_owned()
        } else if fw.contains_key(&r) {
            if matches!(class, "arith" | "logic" | "mac") {
                "exposed: the codecs' trials (the datapath, bit-exact), the firmware trials".to_owned()
            } else {
                "exposed: the firmware trials (end to end)".to_owned()
            }
        } else {
            "exposed: none needed (no build reaches it)".to_owned()
        };
        let key = if b1 == "yes" {
            "worked examples"
        } else if fw.contains_key(&r) {
            "exposed, reached"
        } else {
            "exposed, unreached"
        };
        *counts.entry(key).or_default() += 1;
        println!(
            "| {r} | `{}` | {class} | {b1} | {} | {} | {s_mark} | {p_mark} | {modes_mark} | {fw_mark} | {beyond} |",
            form.replace('|', r"\|"),
            mark(&b2r[&PageModel::Rev2], r),
            mark(&b2r[&PageModel::Lead3Mdp], r),
        );
    }
    println!(
        "\nsummary: {counts:?}; the pair differential ran as a second member: both models {}, revision 2's only {}, the Lead3's only {}; \
         builds read: {builds}",
        paired[0], paired[1], paired[2]
    );
}
