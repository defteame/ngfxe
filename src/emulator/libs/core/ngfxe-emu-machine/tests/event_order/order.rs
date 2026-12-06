// SPDX-License-Identifier: MPL-2.0

//! The step's order: the general step, the switch-off and off branch, the software reset, a model's stop, the sleep
//! skip, the stops at a step's top, the budget.

use super::*;

/// Items 6–21 for a step at which a key and the sound fall due.
#[test]
fn one_general_step_in_the_order_of_record() {
    let mut m = machine(rec(1000, &[(19, Act::Print)]), Cadences::default());
    m.push_input(press(20, KEY_PAD, None));
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 21), RunStop::Reached);
    let log = &m.nodes()[0].log;
    let mut want = Vec::new();
    for n in 0..19 {
        want.extend(quiet_step(n));
    }
    want.extend([
        e(19, 19, Call::RunAgent),                      // items 6-16: the count becomes 20
        e(20, 19, Call::Fire(Cadence::Keys, false)),    // 17a: the key due at 20, now still 19
        e(20, 19, Call::EndQuiet(false)),               // 17a: a key ran: the quiet window ends
        e(20, 19, Call::Fire(Cadence::Outputs, false)), // 17c: the 20th step's sound
        e(20, 19, Call::EndQuiet(false)),               // 17c
        e(20, 19, Call::DevicePhase),                   // 18: now + 1, the device phase
        e(20, 20, Call::TailObserve),                   // 20d
    ]);
    want.extend(quiet_step(20));
    check(log, 0, 21, &want).unwrap();
    // the line printed in step 19's instruction reaches the runner before that step's cadences
    assert_eq!(r.seen, ["diag print at 19", "fire Keys 20", "fire Outputs 20"]);
    // the countdowns: the sound reloaded at 20 and counted once since; the key position one past the last step
    let rs = m.runner_state();
    assert_eq!((rs.audio_left, rs.keys_through), (19, 22));
    assert_eq!(
        m.nodes()[0].n_irq,
        1,
        "the key's line was delivered at the next step's boundary"
    );
}

/// Control: the same log checked against an order with the device phase before item 17 fails, naming the entry.
#[test]
fn the_order_check_fails_on_a_swapped_item() {
    let mut m = machine(rec(1000, &[]), Cadences::default());
    m.push_input(press(5, KEY_PAD, None));
    let mut r = RecRunner::default();
    m.run(&mut r, 6);
    let log = &m.nodes()[0].log;
    let right = [
        e(4, 4, Call::RunAgent),
        e(5, 4, Call::Fire(Cadence::Keys, false)),
        e(5, 4, Call::EndQuiet(false)),
        e(5, 4, Call::DevicePhase),
        e(5, 5, Call::TailObserve),
        e(5, 5, Call::RunAgent),
        e(6, 5, Call::DevicePhase),
        e(6, 6, Call::TailObserve),
    ];
    check(log, 4, 6, &right).unwrap();
    let mut swapped = right;
    swapped.swap(1, 3); // item 18 before item 17
    let why = check(log, 4, 6, &swapped).unwrap_err();
    assert!(why.starts_with("entry 1: got"), "{why}");
}

/// Items 20b and 4: after the supervisor leaves on, the tail switches the processors off, naming the wake. Each off
/// iteration jumps to the next thing that can happen, runs the key driver, RTC, supervisor, outputs and sound (not the
/// countdowns, FBUS script or network) and ends the quiet window. The alarm starts the power-up sequence, PURX powers
/// on, and no fold is taken while off.
#[test]
fn power_off_waits_for_its_wake_and_takes_no_fold() {
    let mut node = rec(1000, &[(10, Act::SwitchOff(Some(30)))]);
    node.fold_at = vec![25, 40];
    let mut m = machine(node, Cadences::default());
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 45), RunStop::Reached);
    let log = &m.nodes()[0].log;
    let mut want = Vec::new();
    for n in 0..10 {
        want.extend(quiet_step(n));
    }
    want.extend([
        e(10, 10, Call::RunAgent), // the program's switch-off: a CBUS write, retired at the device phase
        e(11, 10, Call::DevicePhase), // the supervisor leaves on
        e(11, 11, Call::PowerOff), // 20b: off; `continue` -- no 20c-e, no sleep skip
        e(11, 11, Call::Jump(19, Jump::Off)), // 4: to the alarm at 30
        e(30, 30, Call::OffTick),  // the RTC's alarm starts the sequence
        e(30, 30, Call::Fire(Cadence::Outputs, true)), // the outputs and the sound, every iteration
        e(30, 30, Call::EndQuiet(true)), // the first step on runs every tick
        e(30, 30, Call::Jump(PURX, Jump::Off)), // to the sequence's end
        e(35, 35, Call::OffTick),  // PURX: power on
        e(35, 35, Call::Fire(Cadence::Outputs, true)),
        e(35, 35, Call::EndQuiet(true)),
    ]);
    for n in 35..43 {
        want.extend(quiet_step(n));
    }
    // the sound's countdown stood still while off: 11 steps before (0-10) and 9 after make its 20, in the step that
    // makes the count 44
    want.extend([
        e(43, 43, Call::RunAgent),
        e(44, 43, Call::Fire(Cadence::Outputs, false)),
        e(44, 43, Call::EndQuiet(false)),
        e(44, 43, Call::DevicePhase),
        e(44, 44, Call::TailObserve),
    ]);
    want.extend(quiet_step(44));
    check(log, 0, 45, &want).unwrap();
    assert_eq!(
        r.events,
        [
            format!(
                "{:?}",
                MachineEvent::PowerOff {
                    step: 11,
                    off_cause: "switched off by its program",
                    then: OffThen::Until {
                        step: 30,
                        what: "the RTC alarm"
                    }
                }
            ),
            format!(
                "{:?}",
                MachineEvent::PowerOn {
                    step: 35,
                    cause: "the power-up sequence ended"
                }
            ),
        ]
    );
    let n = &m.nodes()[0];
    assert_eq!(
        n.folds.iter().map(|f| f.0).collect::<Vec<_>>(),
        [40],
        "the fold at 25 fell in the off stretch"
    );
    // reloaded at 44, one step counted since
    assert_eq!(m.runner_state().audio_left, 19);
    assert_eq!((n.n_off, n.n_on), (1, 1));
}

/// With nothing to switch it on, the off branch ends the run; the budget caps an off jump.
#[test]
fn an_off_phone_with_no_wake_ends_the_run() {
    let mut m = machine(rec(1000, &[(3, Act::SwitchOff(None))]), Cadences::default());
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 100), RunStop::PoweredOff);
    assert!(r.events[0].contains("RunEnds"), "{:?}", r.events);
    assert_eq!(m.steps(), 4, "the tail of step 3 ends the run");
    assert_eq!(m.run(&mut r, 200), RunStop::PoweredOff, "the run is over");
    // with the frame cadence on, it waits: each off iteration jumps one frame, and the budget stops the last exactly
    let mut m = machine(
        rec(1000, &[(3, Act::SwitchOff(None))]),
        Cadences {
            window: true,
            ..Cadences::default()
        },
    );
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 100), RunStop::Reached);
    assert_eq!(m.steps(), 100, "the off jump stops at the budget");
    assert!(!m.powered());
    let jumps: Vec<u64> = m.nodes()[0]
        .log
        .iter()
        .filter_map(|x| match x.call {
            Call::Jump(k, Jump::Off) => Some(k),
            _ => None,
        })
        .collect();
    assert_eq!(jumps, [33, 33, 30], "a frame, a frame, the budget");
    // a scripted power-key press wakes it
    m.push_input(press(120, KEY_POWER, Some("a power-key press")));
    assert_eq!(m.run(&mut r, 140), RunStop::Reached);
    assert!(m.powered());
    let n = &m.nodes()[0];
    assert!(
        n.log.contains(&e(120, 120, Call::Fire(Cadence::Keys, true))),
        "the key driver runs after the jump that lands on the key"
    );
    assert!(
        n.log.contains(&e(125, 125, Call::OffTick)),
        "PURX five steps after the press"
    );
}

/// Runs to `end` in slices of `slice` steps until a stop other than `Reached`; returns the steps it stopped at.
fn run_sliced(m: &mut M, r: &mut RecRunner, end: u64, slice: u64) -> Vec<u64> {
    let mut stops = Vec::new();
    while m.steps() < end {
        let until = (m.steps() + slice).min(end);
        let stop = m.run(r, until);
        stops.push(m.steps());
        if stop != RunStop::Reached {
            break;
        }
    }
    stops
}

/// With the budget's end known ([`Machine::set_run_end`]), a run in slices equals the run in one call: the off jump
/// and the wake are measured against what is left of `--steps`. Without the end, a wake past the slice reads as none
/// and the run ends at the switch-off.
#[test]
fn a_run_in_slices_is_the_run_in_one_call_with_its_end_known() {
    let script = [(10, Act::SwitchOff(Some(30)))];
    let mut whole = machine(rec(1000, &script), Cadences::default());
    let mut rw = RecRunner::default();
    assert_eq!(whole.run(&mut rw, 45), RunStop::Reached);

    let mut sliced = machine(rec(1000, &script), Cadences::default());
    sliced.set_run_end(Some(45));
    let mut rs = RecRunner::default();
    let stops = run_sliced(&mut sliced, &mut rs, 45, 7);
    assert_eq!(
        stops,
        [7, 30, 37, 44, 45],
        "the jump from 11 to 30 is taken whole, past the slice at 14"
    );
    assert_eq!(
        sliced.nodes()[0].log,
        whole.nodes()[0].log,
        "the same calls at the same steps"
    );
    assert_eq!(rs.fires, rw.fires, "the same cadences");
    assert_eq!(rs.events, rw.events, "the same lines");
    assert!(rs.events[0].contains("Until { step: 30"), "{:?}", rs.events);

    // the end is the budget's: an alarm past it ends the run at the switch-off, in slices as in one call
    let mut short = machine(rec(1000, &script), Cadences::default());
    short.set_run_end(Some(20));
    let mut rc = RecRunner::default();
    assert_eq!(run_sliced(&mut short, &mut rc, 20, 7), [7, 11]);
    assert_eq!(short.run(&mut rc, 20), RunStop::PoweredOff, "the run is over");
    assert!(
        rc.events[0].contains("RunEnds"),
        "the alarm falls past --steps: {:?}",
        rc.events
    );
    // and it caps an off jump: with the frame cadence (every 33 steps), the budget's end cuts the last frame, the
    // slices none
    let off_jumps = |m: &M| -> Vec<u64> {
        m.nodes()[0]
            .log
            .iter()
            .filter_map(|x| match x.call {
                Call::Jump(k, Jump::Off) => Some(k),
                _ => None,
            })
            .collect()
    };
    let window = Cadences {
        window: true,
        ..Cadences::default()
    };
    let mut capped = machine(rec(1000, &[(3, Act::SwitchOff(None))]), window);
    capped.set_run_end(Some(40));
    let mut rc = RecRunner::default();
    assert_eq!(
        run_sliced(&mut capped, &mut rc, 40, 7),
        [37, 40],
        "off at 4: the first slice's stop comes after the whole frame"
    );
    assert_eq!(off_jumps(&capped), [33, 3], "a frame, then the budget's end");
    // a caller that runs past the end runs on, each slice its own budget (as without an end)
    assert_eq!(capped.run(&mut rc, 50), RunStop::Reached);
    assert_eq!(capped.steps(), 50);
    assert_eq!(off_jumps(&capped), [33, 3, 10]);

    // the negative control: without the end, each slice's `until` is taken for the budget's end
    let mut blind = machine(rec(1000, &script), Cadences::default());
    let mut rb = RecRunner::default();
    let stops = run_sliced(&mut blind, &mut rb, 45, 7);
    assert_eq!(
        stops,
        [7, 11],
        "the wake at 30 falls past the slice at 14: the run ends at the switch-off"
    );
    assert_ne!(rb.events, rw.events);
}

/// Item 20c: the tail takes a latched software reset, ends the quiet window with the lines stale, and skips the rest
/// of the tail (20d-e) and the sleep skip for that step.
#[test]
fn a_software_reset_skips_the_rest_of_the_tail() {
    let mut m = machine(rec(1000, &[(5, Act::Reset)]), Cadences::default());
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 8), RunStop::Reached);
    let mut want = Vec::new();
    for n in 0..5 {
        want.extend(quiet_step(n));
    }
    want.extend([
        e(5, 5, Call::RunAgent),
        e(6, 5, Call::DevicePhase),
        e(6, 6, Call::SwReset),
        e(6, 6, Call::EndQuiet(true)),
    ]);
    for n in 6..8 {
        want.extend(quiet_step(n));
    }
    check(&m.nodes()[0].log, 0, 8, &want).unwrap();
    assert!(r.events[0].starts_with("Reset { step: 6"), "{:?}", r.events);
}

/// Item 20e: a model's stop ends the run after the boot-ROM observer, with a rewind trigger. Item 20a: a new watchdog
/// starvation is a rewind trigger while a ring is armed.
#[test]
fn the_tail_takes_a_starvation_and_a_model_stop() {
    let mut m = machine(rec(1000, &[(3, Act::Starve), (6, Act::Stop)]), Cadences::default());
    m.set_rewind_due(Some(1000));
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 50), RunStop::ModelStop);
    let log = &m.nodes()[0].log;
    check(
        log,
        6,
        7,
        &[
            e(6, 6, Call::RunAgent),
            e(7, 6, Call::DevicePhase),
            e(7, 7, Call::TailObserve),
            e(7, 7, Call::Stop),
        ],
    )
    .unwrap();
    assert_eq!(
        r.rewinds,
        [("watchdog starved".to_string(), 4), ("model stop".to_string(), 7)]
    );
    assert!(r.events[0].starts_with("ModelStop { step: 7"));
    assert_eq!(m.run(&mut r, 60), RunStop::ModelStop, "the run is over");
}

/// Item 21: with the MCU gated, nothing touched and no line up, the machine jumps to the step before the next due (the
/// sound, then the timer at 50). The timer's line wakes the MCU at item 6 of the next step, which executes its
/// instruction before the delivery.
#[test]
fn the_sleep_skip_lands_before_the_first_due() {
    let mut node = rec(50, &[(3, Act::Gate)]);
    node.sleep_ok = true;
    let mut m = machine(node, Cadences::default());
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 53), RunStop::Reached);
    let mut want = Vec::new();
    for n in 0..3 {
        want.extend(quiet_step(n));
    }
    want.extend([
        e(3, 3, Call::RunAgent), // the clock stops
        e(4, 3, Call::DevicePhase),
        e(4, 4, Call::TailObserve),
        e(4, 4, Call::Jump(15, Jump::Sleep)), // to 19: the sound falls in the step that makes the count 20
        e(19, 19, Call::RunAgent),            // a gated step
        e(20, 19, Call::Fire(Cadence::Outputs, false)),
        e(20, 19, Call::EndQuiet(false)),
        e(20, 19, Call::DevicePhase), // the quiet window ended: the models tick (the timer is not due)
        e(20, 20, Call::TailObserve),
        e(20, 20, Call::Jump(19, Jump::Sleep)), // to 39: the next sound
        e(39, 39, Call::RunAgent),
        e(40, 39, Call::Fire(Cadence::Outputs, false)),
        e(40, 39, Call::EndQuiet(false)),
        e(40, 39, Call::DevicePhase),
        e(40, 40, Call::TailObserve),
        e(40, 40, Call::Jump(9, Jump::Sleep)), // to 49: the next step's device phase is the first to reach 50
        e(49, 49, Call::RunAgent),
        e(50, 49, Call::DevicePhase), // the timer fires: its line is up
        e(50, 50, Call::TailObserve), // no sleep skip with a line up
        e(50, 50, Call::RunAgent),    // item 6: the wake; the instruction; item 16: the delivery
        e(51, 50, Call::DevicePhase),
        e(51, 51, Call::TailObserve),
    ]);
    want.extend(quiet_step(51));
    want.extend(quiet_step(52));
    check(&m.nodes()[0].log, 0, 53, &want).unwrap();
    let s = m.stats();
    assert_eq!((s.sleep_skips, s.sleep_skipped), (3, 43));
    assert_eq!(m.nodes()[0].n_irq, 1);
}

/// With the budget's end known, a sleep skip that crosses a slice's end is taken whole and the run returns where it
/// lands: the same node calls and skips as one call. Without the end, the slices cut the skips: the same state, other
/// counts.
#[test]
fn a_sleep_skip_crosses_a_slice_end_whole() {
    let node = || {
        let mut n = rec(50, &[(3, Act::Gate)]);
        n.sleep_ok = true;
        n
    };
    let mut whole = machine(node(), Cadences::default());
    let mut rw = RecRunner::default();
    assert_eq!(whole.run(&mut rw, 53), RunStop::Reached);
    assert_eq!((whole.stats().sleep_skips, whole.stats().sleep_skipped), (3, 43));

    let mut sliced = machine(node(), Cadences::default());
    sliced.set_run_end(Some(53));
    let mut rs = RecRunner::default();
    let stops = run_sliced(&mut sliced, &mut rs, 53, 7);
    assert_eq!(
        stops,
        [19, 39, 49, 53],
        "the skips land past the slices' ends, where they land alone"
    );
    assert_eq!(
        sliced.nodes()[0].log,
        whole.nodes()[0].log,
        "the same calls at the same steps"
    );
    assert_eq!(rs.fires, rw.fires);
    assert_eq!((sliced.stats().sleep_skips, sliced.stats().sleep_skipped), (3, 43));

    // the negative control: without the end, the slices cut the skips and the counts move (the state does not)
    let mut blind = machine(node(), Cadences::default());
    let mut rb = RecRunner::default();
    run_sliced(&mut blind, &mut rb, 53, 7);
    let s = blind.stats();
    assert_ne!((s.sleep_skips, s.sleep_skipped), (3, 43), "{s:?}");
    assert_eq!(blind.nodes()[0].n_irq, whole.nodes()[0].n_irq);
    assert_eq!(blind.steps(), 53);
}

/// Items 2 and 3: the machine stops at a point's step (one point per top), at the first top from an event point's step
/// on where its event holds, and for the rewind capture after the points. Nothing runs at a stop.
#[test]
fn stops_at_the_top_for_points_and_the_rewind() {
    let mut m = machine(rec(1000, &[(14, Act::Busy(3))]), Cadences::default());
    let p0 = m.add_point(7, None).unwrap();
    let p1 = m.add_point(7, None).unwrap();
    let p2 = m.add_point(12, Some(EV_BUSY)).unwrap();
    m.set_rewind_due(Some(9));
    let mut r = RecRunner::default();
    let stops = run_through(&mut m, &mut r, 30);
    assert_eq!(
        stops,
        [
            (RunStop::Point(p0), 7),
            (RunStop::Point(p1), 8),
            (RunStop::Rewind, 9),
            (RunStop::Point(p2), 15),
            (RunStop::Rewind, 19),
            (RunStop::Rewind, 29),
            (RunStop::Reached, 30),
        ]
    );
    // the log has one general step per count: nothing ran twice around a stop
    let runs = m.nodes()[0].log.iter().filter(|x| x.call == Call::RunAgent).count();
    assert_eq!(runs, 30);
}

/// The budget is a horizon entry: a plain batch, a sleep skip and the switched-off jump each stop exactly at it.
#[test]
fn the_budget_stops_every_variant_exactly() {
    // a plain batch
    let mut node = rec(1_000_000, &[]);
    node.plain_ok = true;
    let mut m = machine(node, Cadences::default());
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 37), RunStop::Reached);
    assert_eq!(m.steps(), 37);
    assert!(m.stats().plain_steps > 0);
    // a sleep skip
    let mut node = rec(1_000_000, &[(1, Act::Gate)]);
    node.sleep_ok = true;
    let mut m = machine(node, Cadences::default());
    for until in [5, 11, 12, 37] {
        assert_eq!(m.run(&mut r, until), RunStop::Reached);
        assert_eq!(m.steps(), until);
    }
    assert!(m.stats().sleep_skips > 0);
    // the switched-off jump: with the alarm past the budget and no frame cadence, the run ends at the switch-off ...
    let off = || rec(1_000_000, &[(1, Act::SwitchOff(Some(1_000)))]);
    let mut m = machine(off(), Cadences::default());
    assert_eq!(m.run(&mut r, 37), RunStop::PoweredOff);
    assert_eq!(m.steps(), 2);
    assert!(
        r.events
            .last()
            .unwrap()
            .contains("RunEnds { what: Some(\"the RTC alarm\") }")
    );
    // ... inside it, the phone waits for the alarm
    let mut m = machine(off(), Cadences::default());
    assert_eq!(m.run(&mut r, 2_000), RunStop::Reached);
    assert!(m.powered(), "the alarm at 1,000 and the sequence woke it");
    // with the frame cadence on it waits whatever the budget, each off jump stopping exactly at the budget
    let mut m = machine(
        off(),
        Cadences {
            window: true,
            ..Cadences::default()
        },
    );
    for until in [37, 38, 100, 1_003] {
        assert_eq!(m.run(&mut r, until), RunStop::Reached);
        assert_eq!((m.steps(), m.powered()), (until, false));
    }
    assert_eq!(m.run(&mut r, 1_010), RunStop::Reached);
    assert!(m.powered(), "PURX at 1,005");
}

/// A cadence that ends the run stops it at once, after item 17 and before `now + 1`: the count is one ahead of the
/// time.
#[test]
fn a_cadence_that_ends_the_run_leaves_the_mid_step_state() {
    let mut m = machine(rec(1000, &[]), Cadences::default());
    let mut r = RecRunner {
        end_at: Some((Cadence::Outputs, 40)),
        ..RecRunner::default()
    };
    assert_eq!(m.run(&mut r, 100), RunStop::Ended);
    let c = m.clock();
    assert_eq!((c.steps, c.now.0 / TPS), (40, 39));
    assert_eq!(m.nodes()[0].log.last(), Some(&e(40, 39, Call::EndQuiet(false))));
    assert!(m.save().is_ok(), "the --snapshot-out is taken there too");
    assert_eq!(m.run(&mut r, 100), RunStop::Ended, "the run is over");
}
