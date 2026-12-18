// SPDX-License-Identifier: MPL-2.0

//! The coverage table — per Table 6-1 row: its pages, whether it decodes (in both page models), whether it executes
//! (the row differential driver's random states), and whether a valued worked example checks it — and the machine's
//! stops: an unknown form, a Lead3 delta row, and a stop's promise to change nothing. Determinism last.

mod support;

use std::collections::BTreeSet;

use ngfxe_c55x_ref::decode::{Decoder, EXTENDED_REGISTER_ROWS};
use ngfxe_c55x_ref::diff::drivers::{both_models, row_differential};
use ngfxe_c55x_ref::diff::rng::Rng;
use ngfxe_c55x_ref::diff::{RefUnderTest, synth};
use ngfxe_c55x_ref::model::{Config, Reference};
use ngfxe_c55x_ref::shared::{Lines, Memory, Outcome, PageModel, RawDecode, RowId, Stop};
use ngfxe_c55x_ref::table::ROWS;
use support::*;

/// The sources of the valued worked examples (the sequencer's, a file a subject).
const EXAMPLES: [&str; 12] = [
    include_str!("examples.rs"),
    include_str!("sequencer/repeat.rs"),
    include_str!("sequencer/block_repeat.rs"),
    include_str!("sequencer/xcc.rs"),
    include_str!("sequencer/calls.rs"),
    include_str!("sequencer/interrupts.rs"),
    include_str!("sequencer/idle_reset.rs"),
    include_str!("sequencer/pairing.rs"),
    include_str!("sequencer/branches.rs"),
    include_str!("sequencer/soft_dual.rs"),
    include_str!("sequencer/semantics.rs"),
    include_str!("addressing.rs"),
];

/// The rows the worked examples encode: every `enc(<model>, <row>, ...)` with a literal row in their sources.
fn example_rows() -> BTreeSet<u16> {
    let mut out = BTreeSet::new();
    for src in EXAMPLES {
        for (i, _) in src.match_indices("enc(") {
            let rest = &src[i + 4..];
            let Some(comma) = rest.find(", ") else { continue };
            let digits: String = rest[comma + 2..].chars().take_while(char::is_ascii_digit).collect();
            if let Ok(r) = digits.parse::<u16>()
                && (1..=393).contains(&r)
            {
                out.insert(r);
            }
        }
    }
    out
}

/// One line of the coverage table.
#[derive(Debug)]
struct Line {
    row: u16,
    t61: &'static str,
    ch5: &'static str,
    decoded: bool,
    executed: bool,
    example: bool,
}

/// Does row `id` decode (to itself, or under `Lead3Mdp` to its delta stop) from edge-biased encodings?
fn decodes(model: PageModel, d: &Decoder, id: u16) -> bool {
    let mut rng = Rng::new(u64::from(id) * 7 + model as u64);
    (0..16).any(|_| {
        let b = synth::insn(&mut rng, d, id, 0);
        match d.decode(&b) {
            RawDecode::Insn(i) => i.row == RowId(id),
            RawDecode::Delta { row } => row == RowId(id) && model == PageModel::Lead3Mdp,
            _ => false,
        }
    })
}

fn table() -> Vec<Line> {
    let decs = [Decoder::new(PageModel::Rev2), Decoder::new(PageModel::Lead3Mdp)];
    let mut ut = RefUnderTest::new();
    let run = row_differential(&mut ut, &both_models(), 0xC0FE, 4);
    let examples = example_rows();
    ROWS.iter()
        .map(|r| Line {
            row: r.id,
            t61: r.t61,
            ch5: r.ch5,
            decoded: decodes(PageModel::Rev2, &decs[0], r.id) && decodes(PageModel::Lead3Mdp, &decs[1], r.id),
            executed: run.rows.get(&r.id).is_some_and(|(_, ran)| *ran > 0),
            example: examples.contains(&r.id),
        })
        .collect()
}

/// Every row decodes in both page models and executes from some random state; the worked examples check a
/// ratcheted number of rows by value.
#[test]
fn the_coverage_table() {
    let t = table();
    assert_eq!(t.len(), 393);
    let not_decoded: Vec<u16> = t.iter().filter(|l| !l.decoded).map(|l| l.row).collect();
    let not_executed: Vec<u16> = t.iter().filter(|l| !l.executed).map(|l| l.row).collect();
    assert!(not_decoded.is_empty(), "rows that do not decode: {not_decoded:?}");
    assert!(not_executed.is_empty(), "rows that never execute: {not_executed:?}");
    // the delta register's adopted encodings decode and execute under the Lead3 too, but for TI's hardware
    // extensions', which stop: a coprocessor this reference does not model
    let mut ut = RefUnderTest::new();
    let lead3 = row_differential(&mut ut, &[Config::new(PageModel::Lead3Mdp)], 0xC0FE, 4);
    for f in &ngfxe_c55x_ref::decode::DELTA_FORMS {
        let row = ngfxe_c55x_ref::decode::delta_row(f.id, f.form);
        let ran = lead3.rows.get(&row.0).map_or(0, |(_, ran)| *ran);
        assert!(
            ran > 0 || ngfxe_c55x_ref::decode::is_copr(row),
            "{} never executes",
            f.syn
        );
    }
    // and so do both soft-dual classes (the packets reported under the register rows' numbers)
    for f in ngfxe_c55x_ref::decode::SoftForm::ALL {
        assert!(
            lead3.rows.get(&f.row().0).is_some_and(|(_, ran)| *ran > 0),
            "{f:?} never executes"
        );
    }
    let valued = t.iter().filter(|l| l.example).count();
    // the count this package hands back; a lower count is a lost example
    assert!(valued >= 137, "rows with a valued example: {valued}");
    assert!(t.iter().all(|l| !l.t61.is_empty() && !l.ch5.is_empty()));
}

/// An undecodable form stops and reports its head byte and address; it is never a silent `nop`, and the stop changes
/// nothing.
#[test]
fn an_unknown_form_stops_and_reports() {
    for model in [PageModel::Rev2, PageModel::Lead3Mdp] {
        let heads = Decoder::new(model).unassigned_heads();
        assert!(!heads.is_empty());
        for h in heads {
            let st = state(model);
            // (the Lead3's soft-dual heads refuse these bytes: 5Ah is no second opcode, `L3-SD-UNDECIDED` (1))
            let mut m = machine(model, st.clone(), Memory::new(9), &[h, 0x5A, 0x5A, 0x5A]);
            let before = (m.st.clone(), m.mem.clone());
            let o = m.step(&Lines::default());
            // under the Lead3, 9Bh is the hardware extensions' qualifier copr() (L3-COPR-QUAL): alone, illegal
            let want = if model == PageModel::Lead3Mdp && h == 0x9B {
                Stop::Illegal {
                    pc: CODE,
                    what: "a qualifier with no instruction before it",
                }
            } else {
                Stop::Unknown {
                    pc: CODE,
                    head: h,
                    first16: u16::from(h) << 8 | 0x5A,
                }
            };
            assert_eq!(o, Outcome::Stop(want), "{model:?} head {h:02x}");
            assert_eq!((m.st.clone(), m.mem.clone()), before, "a stop changes nothing");
        }
    }
}

/// Under `Lead3Mdp` the extended-register rows stop as deltas (with the row and address); under `Rev2` they execute.
#[test]
fn the_lead3_delta_rows_stop() {
    for row in EXTENDED_REGISTER_ROWS {
        let d = Decoder::new(PageModel::Rev2);
        let mut rng = Rng::new(u64::from(row));
        let bytes = loop {
            let b = synth::insn(&mut rng, &d, row, 0);
            if matches!(d.decode(&b), RawDecode::Insn(i) if i.row == RowId(row)) && b.len() <= 4 {
                break b;
            }
        };
        let mut m = machine(PageModel::Lead3Mdp, state(PageModel::Lead3Mdp), Memory::new(1), &bytes);
        assert_eq!(
            m.step(&Lines::default()),
            Outcome::Stop(Stop::Delta {
                pc: CODE,
                row: RowId(row),
            }),
            "row {row}"
        );
    }
}

/// The reference is a function of its state, memory and inputs: two machines stepped alike stay equal, and a run
/// replayed from a clone matches.
#[test]
fn the_reference_is_deterministic() {
    for model in [PageModel::Rev2, PageModel::Lead3Mdp] {
        let d = Decoder::new(model);
        let mut rng = Rng::new(0xDE7E);
        let prog = synth::program(&mut rng, &d, model, 16, true);
        let mut st = synth::state(&mut rng, model, synth::CODE);
        synth::tame(&mut rng, model, &mut st, true);
        let mut mem = synth::memory(&mut rng, model, &st);
        synth::place(&mut mem, &prog);
        let mut a = Reference::new(Config::new(model), st.clone(), mem.clone());
        let mut b = Reference::new(Config::new(model), st, mem);
        for i in 0..200u32 {
            let l = Lines {
                request: [if i % 17 == 5 { 0x0010 } else { 0 }, 0],
                ..Lines::default()
            };
            let snapshot = a.clone();
            let (x, y) = (a.step(&l), b.step(&l));
            assert_eq!(x, y);
            assert_eq!((&a.st, &a.mem), (&b.st, &b.mem), "{model:?} boundary {i}");
            let mut replay = snapshot;
            assert_eq!(replay.step(&l), x);
            assert_eq!(replay.st, a.st);
        }
    }
}
