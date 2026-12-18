// SPDX-License-Identifier: MPL-2.0

//! Run-ahead with more than one DSP agent under `StepNode::run_plain`'s contract, on `ngfxe-emu-testkit`'s run-ahead
//! node (real cores on one fabric: the architecture ARM core as the MCU, one or two Lead3 agents as DSPs) in two
//! shapes: twin (an MCU and two DSPs sharing a dual-port store) and fast (an MCU of several instructions a step and one
//! DSP). The tests check:
//!
//! * two DSP agents run ahead of a gated MCU deterministically: each crosses steps while the other is gated, both run
//!   whole steps while both run, and two runs are byte-identical;
//! * exactness: run-ahead off, the DSP-only batch off and the general step alone reach the same bytes at every point
//!   and at the end, and the full audit holds every batch to its general steps;
//! * the MCU's gate is the node's predicate, read from a saved clock-control register: a snapshot at every point
//!   restores to the uninterrupted end with the same predicate;
//! * the rule is needed: the audit catches the control node, which lets both DSPs cross, and its end differs.

use ngfxe_emu_core::{Node, StepNode};
use ngfxe_emu_machine::{Audit, Fire, Flow, Machine, MachineConfig, RunStop, Runner};
use ngfxe_emu_state::d4sn::D4snVersion;
use ngfxe_emu_testkit::run_ahead::{self, Knobs, RunAheadNode, Shape};

type M = Machine<RunAheadNode>;

/// Where every run ends.
const END: u64 = 60_000;
/// The snapshot points: inside the DSP-only batches, the sleep skips and the MCU's runs alike.
const POINTS: [u64; 7] = [2_600, 7_000, 16_000, 25_501, 33_333, 41_000, 52_000];

/// A runner that does nothing at the cadences.
struct Quiet;

impl Runner<RunAheadNode> for Quiet {
    fn fire(&mut self, _: &mut [RunAheadNode], _: &mut Fire<'_>) -> Flow {
        Flow::Go
    }
}

fn machine(s: Shape, k: Knobs) -> M {
    Machine::stepped(
        run_ahead::node(s).with_knobs(k),
        MachineConfig {
            snapshot: D4snVersion::V3,
            ..MachineConfig::stepped(run_ahead::TIME_BASE)
        },
    )
    .expect("the run-ahead node builds")
}

/// A run to [`END`], saved at every point of [`POINTS`] and at its end.
struct Run {
    points: Vec<(u64, Vec<u8>)>,
    end: Vec<u8>,
    m: M,
}

fn run(mut m: M) -> Run {
    for p in POINTS {
        m.add_point(p, None).expect("a point");
    }
    let mut points = Vec::new();
    loop {
        match m.run(&mut Quiet, END) {
            RunStop::Point(_) => points.push((m.steps(), m.save().expect("a save at a point"))),
            RunStop::Reached => break,
            other => panic!("the run stopped at {}: {other:?}", m.steps()),
        }
    }
    let end = m.save().expect("a save at the end");
    Run { points, end, m }
}

/// The reference: the general step alone, no batch, no run-ahead.
fn reference(s: Shape) -> Run {
    let mut m = machine(
        s,
        Knobs {
            batch: false,
            run_ahead: false,
            both_cross: false,
        },
    );
    m.set_general_only(true);
    run(m)
}

fn assert_same(what: &str, a: &Run, b: &Run) {
    assert_eq!(a.points.len(), POINTS.len(), "{what}: every point reached");
    for ((sa, xa), (sb, xb)) in a.points.iter().zip(&b.points) {
        assert_eq!(sa, sb, "{what}: the points' steps");
        assert!(xa == xb, "{what}: the state at step {sa} differs");
    }
    assert!(a.end == b.end, "{what}: the end differs");
}

#[test]
fn two_dsps_run_ahead_of_a_gated_mcu_deterministically() {
    let a = run(machine(Shape::Twin, Knobs::ON));
    let b = run(machine(Shape::Twin, Knobs::ON));
    assert_same("two runs", &a, &b);
    let n = &a.m.nodes()[0];
    let s = n.stats();
    assert!(
        s.crossed[0] > 0 && s.crossed[1] > 0,
        "each DSP crossed steps while the other was gated: {s:?}"
    );
    assert!(
        s.whole_with_two > 0,
        "both ran together, each to every step's end: {s:?}"
    );
    assert!(s.batches > 0, "{s:?}");
    assert_eq!(s.mcu_exceptions, 0, "the MCU's program runs as written");
    let ms = a.m.stats();
    assert!(
        ms.dsp_batches > 0 && ms.sleep_skips > 0,
        "the machine batched the DSPs' steps and skipped when every agent slept: {ms:?}"
    );
    let rings = n.fab.dev.rings;
    assert!(rings.iter().all(|&r| r > 0), "every agent woken by a ring: {rings:?}");
}

#[test]
fn run_ahead_and_the_batch_move_no_byte() {
    for s in [Shape::Twin, Shape::Fast] {
        let r = reference(s);
        for (what, k) in [
            ("as built", Knobs::ON),
            (
                "no run-ahead",
                Knobs {
                    run_ahead: false,
                    ..Knobs::ON
                },
            ),
            (
                "no batch",
                Knobs {
                    batch: false,
                    ..Knobs::ON
                },
            ),
        ] {
            assert_same(&format!("{s:?}, {what}"), &run(machine(s, k)), &r);
        }
    }
}

#[test]
fn the_full_audit_holds_every_batch() {
    for s in [Shape::Twin, Shape::Fast] {
        let mut m = machine(s, Knobs::ON);
        m.audit_mode(Audit::Full);
        let a = run(m);
        assert!(a.m.stats().audited > 0, "{s:?}: the audit checked");
        assert!(a.m.nodes()[0].stats().crossed[0] > 0, "{s:?}: a DSP ran ahead");
        assert!(a.end == reference(s).end, "{s:?}: the audited run's end");
    }
}

/// The MCU's gate is the node's predicate, read from its saved clock-control register: restored at every point, the
/// predicate, the register and the node table's gate agree, and the run reaches the uninterrupted end.
#[test]
fn a_restore_at_every_point_reaches_the_uninterrupted_end() {
    for s in [Shape::Twin, Shape::Fast] {
        let a = run(machine(s, Knobs::ON));
        let mut gated = 0;
        for (step, bytes) in &a.points {
            let mut m = machine(s, Knobs::ON);
            m.load(bytes).expect("the point's snapshot loads");
            let n = &m.nodes()[0];
            let runs = n.step_agent_runs();
            assert_eq!(
                runs, !n.fab.dev.clk_stopped,
                "{s:?} {step}: the predicate is the register's bit"
            );
            assert_eq!(
                runs,
                n.agents()[0].gate().is_open(),
                "{s:?} {step}: the node table's gate"
            );
            gated += u32::from(!runs);
            assert_eq!(m.run(&mut Quiet, END), RunStop::Reached);
            assert!(
                m.save().expect("a save") == a.end,
                "{s:?}: restored at {step}, the end differs"
            );
        }
        assert!(gated > 0, "{s:?}: a point with the MCU gated");
    }
}

/// The fast shape's MCU runs several instructions a step (104 MHz on a 26 MHz step: four cycles; its program's
/// instructions a wake in the steps the ARM9TDMI's cycles give, `run_ahead::mcu_wake`), and its one DSP runs ahead as
/// the twin's do.
#[test]
fn the_fast_mcu_runs_several_instructions_a_step() {
    let (per_wake, steps) = run_ahead::mcu_wake(Shape::Fast);
    assert!(
        per_wake >= 2 * steps,
        "{per_wake} instructions in {steps} steps a wake: several a step"
    );
    let a = run(machine(Shape::Fast, Knobs::ON));
    let s = a.m.nodes()[0].stats();
    assert_eq!(s.mcu_exceptions, 0);
    // each wake runs its instructions in at most that many steps (the first, from reset, without the branch)
    assert!(
        s.mcu_steps > 0 && (s.mcu_instructions + per_wake) * steps >= s.mcu_steps * per_wake,
        "{s:?}, {per_wake} instructions in {steps} steps a wake"
    );
    assert!(s.crossed[0] > 0, "{s:?}");
}

/// Control: a node that lets both DSPs cross a step's end in turn breaks the step's order (the second DSP's ring to the
/// MCU lands in the step the first crossed to, not its own); the full audit names it, and its end differs from the
/// general step's.
#[test]
fn the_control_both_dsps_crossing_is_caught() {
    let broken = Knobs {
        both_cross: true,
        ..Knobs::ON
    };
    let mut m = machine(Shape::Twin, broken);
    m.audit_mode(Audit::Full);
    let stop = m.run(&mut Quiet, END);
    let RunStop::Audit(finding) = stop else {
        panic!("the audit let the broken batch through: {stop:?}");
    };
    assert_eq!(finding.what, "DSP-only batch", "{finding:?}");
    let unaudited = run(machine(Shape::Twin, broken));
    assert!(unaudited.end != reference(Shape::Twin).end, "the broken batch's end");
}
