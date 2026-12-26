// SPDX-License-Identifier: MPL-2.0

//! The steps in which the MCU waits and the DSP runs, taken together (`ngfxe_node_wd2`'s `dsp_batch`), against the
//! machine's own, on programs made here ([`support::two`]).

mod support;

use support::two::{self, *};

use ngfxe_emu_core::{AgentId, PhoneIo, StepNode};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::levers::DSP_BATCH;

/// The node of `make` step by step, against the batch, the same at each of `points`; the batch's node.
fn same(make: &dyn Fn() -> Wd2Node, points: &[u64]) -> Wd2Node {
    let [n] = two::same(make, [&[DSP_BATCH]], points);
    n
}

/// The node with the MCU just come to its wait for a timer, the DSP at work.
fn at_a_wait() -> Wd2Node {
    let mut n = build(&at_the_timer(90_001, 9, Meets::Waited), &dsp());
    run(&mut n, 90_000);
    while !n.core().waiting() {
        let next = n.clock().steps + 1;
        run(&mut n, next);
    }
    n
}

/// The DSP at its memory, the shared words and a port while the MCU waits for a timer: each wait ends where the steps end
/// it.
#[test]
fn a_waiting_mcu_wakes_where_the_steps_wake_it() {
    let p = dsp();
    for (period, turns) in [(4_001, 30), (1_607, 5), (90_001, 200)] {
        let n = same(
            &|| build(&at_the_timer(period, turns, Meets::Waited), &p),
            &[2_001, 33_331, 80_003, 200_009],
        );
        let met = n.fab().word(0x0A00_1020).unwrap();
        assert!(met >= 2 && own(&n, 0x3000) > 50, "{period}: {met}");
    }
}

/// The MCU writes the DSP's code while the DSP runs it: the DSP runs what was written last, though the core keeps its
/// bundles decoded.
#[test]
fn the_dsp_runs_the_code_the_mcu_wrote() {
    let points: Vec<u64> = (1..12).map(|k| k * 20_011).collect();
    let n = same(&|| rewritten(30_011), &points);
    let (turns, sum) = (own(&n, TURNS), own(&n, SUM));
    assert!(turns > 500 && sum > 5 * turns, "{sum} in {turns} turns");
}

/// The DSP's own post wakes the MCU, in the step it is made in.
#[test]
fn the_dsp_s_mail_wakes_the_mcu_in_its_step() {
    for (n, turns) in [(60, 5), (300, 1)] {
        let n = same(
            &|| build(&at_the_mail(turns, Some(Meets::Waited)), &posts(n)),
            &[2_001, 33_331, 200_009, 600_011],
        );
        let met = n.fab().word(0x0A00_1020).unwrap();
        assert!(met > 5, "{turns}: {met}");
    }
}

/// The DSP in and out of its `IDLE` at the codec interface's frames while the MCU waits: the steps in which both rest pass
/// too.
#[test]
fn a_dsp_that_idles_beside_a_waiting_mcu_wakes_in_the_steps() {
    let make = || codec_beside(&at_the_timer(200_003, 9, Meets::Waited), 400);
    let n = same(&make, &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7]);
    assert!(own(&n, FRAMES) > 40);
}

/// The DSP starts the codec interface while the MCU waits: its frames fall due in the steps they would.
#[test]
fn what_a_port_starts_falls_due_in_the_wait() {
    let make = || {
        let mut p = Vec::new();
        work(&mut p, 2_000);
        let at = CODE + p.len() as u32;
        p.extend_from_slice(&at_the_codec_from(at, 400));
        sounding(&at_the_timer(200_003, 9, Meets::Waited), &p)
    };
    let mut n = make();
    run(&mut n, 5_000);
    assert!(n.core().waiting(), "the MCU waits before the start");
    let n = same(&make, &[2_001, 5_003, 40 * FRAME_STEPS + 7]);
    assert!(own(&n, FRAMES) > 20);
}

/// The DSP at work and interrupted by the codec interface's frames while the MCU waits: each interrupt is taken at the
/// end of the step its frame falls in.
#[test]
fn an_interrupt_is_taken_at_the_end_of_its_step() {
    let make = || interrupted_beside(&at_the_timer(200_003, 9, Meets::Waited), 0x1000, 0x1100);
    let n = same(&make, &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7]);
    assert!(own(&n, FRAMES) > 40 && own(&n, 0x3000) > 50);
}

/// The DSP's acknowledge of a codec frame moving a cycle a frame over the end of the next: in one of the steps the line
/// falls with the acknowledge and rises with the frame between two of its bundles, and that is a request like any other
/// (`ngfxe_cpu_c55x::LineFall`), so the frames go on. A core that missed it would wait in its `IDLE` for good: no later
/// frame can raise a source still pending.
#[test]
fn a_codec_frame_that_ends_in_the_step_of_the_last_one_s_acknowledge_is_a_request() {
    let cycles = frame_cycles();
    let make = || codec_beside(&at_the_timer(200_003, 9, Meets::Waited), cycles as u32 - 150);
    let n = same(&make, &[100_003, 400 * FRAME_STEPS]);
    // each turn past the frame's end misses one, no more
    let (frames, delay) = (own(&n, FRAMES), csr(&n));
    assert!(frames > 200, "{frames} frames of 400, CSR {delay} of {cycles}");
    assert!(
        delay > cycles,
        "the acknowledge went past the frame's end: CSR {delay} of {cycles}"
    );
}

/// The batch covers the wait: one call takes it to the line that ends it, and none without the switch.
#[test]
fn one_call_takes_the_wait() {
    let mut n = at_a_wait();
    let from = n.clock().steps;
    assert_eq!(n.run_plain(AgentId(1), from + 1_000_000, &[]).steps, 0, "off");
    assert!(n.set_speed(DSP_BATCH, true));
    let first = n.run_plain(AgentId(1), from + 1_000_000, &[]);
    assert!(first.steps > 1_000 && !first.tail && first.halt.is_none(), "{first:?}");
    assert_eq!(n.clock().steps, from + first.steps);
    assert_ne!(n.core().irq_lines().0, 0, "a line ends it");
    let n1 = n.clock().steps;
    assert_eq!(n.run_plain(AgentId(1), n1 + 1_000, &[]).steps, 0, "a line is up");
}

/// The batch ends at its bound, and leaves the steps something looks at one by one to the machine: an event point's, a
/// step observer's.
#[test]
fn a_bound_ends_it_and_an_observer_keeps_it_out() {
    let mut n = at_a_wait();
    assert!(n.set_speed(DSP_BATCH, true));
    let from = n.clock().steps;
    assert_eq!(n.run_plain(AgentId(1), from, &[]).steps, 0);
    assert_eq!(n.run_plain(AgentId(1), from + 77, &[]).steps, 77);
    assert_eq!(n.clock().steps, from + 77);
    assert_eq!(n.run_plain(AgentId(1), from + 1_000, &[1]).steps, 0, "an event point");
    n.fab_mut().dsp.as_deref_mut().unwrap().steps = Some(Vec::new());
    assert_eq!(n.run_plain(AgentId(1), from + 1_000, &[]).steps, 0, "a step observer");
}
