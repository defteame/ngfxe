// SPDX-License-Identifier: MPL-2.0

//! A second agent: item 16b, and the DSP-only batch.

use super::*;

/// A quiet general step with the second agent running: items 6–16, 16b (at the new count and the step's time), 18,
/// 20d.
fn dsp_step(n: u64) -> [Entry; 4] {
    [
        e(n, n, Call::RunAgent),
        e(n + 1, n, Call::RunDsp),
        e(n + 1, n, Call::DevicePhase),
        e(n + 1, n + 1, Call::TailObserve),
    ]
}

/// The second agent's retired instructions and local time.
fn dsp_of(m: &M) -> (u64, u64) {
    let d = m.nodes()[0].dsp.as_ref().expect("a second agent");
    (d.retired, d.local)
}

/// Item 16b runs the second agent to the step's boundary after the MCU's items 6–16 (the count moved, `now` not) and
/// before item 17. Released at step 2 (tick 180) on a 20-tick clock, it keeps its own time and runs every instruction
/// that starts before each boundary: 86 by step 21's boundary (`(1890 − 180) / 20` rounded up), not the 95 a reset at
/// each step's start would give.
#[test]
fn item_16b_runs_after_the_mcu_and_before_the_cadences() {
    let mut m = machine(
        rec2(1000, &[(2, Act::Release), (19, Act::Print)], &[(40, DspAct::Print)]),
        Cadences::default(),
    );
    m.push_input(press(20, KEY_PAD, None));
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 21), RunStop::Reached);
    let log = &m.nodes()[0].log;
    let mut want = Vec::new();
    for n in 0..2 {
        want.extend(quiet_step(n)); // held: item 16b is empty
    }
    for n in 2..19 {
        want.extend(dsp_step(n));
    }
    want.extend([
        e(19, 19, Call::RunAgent),                      // items 6-16: the count becomes 20
        e(20, 19, Call::RunDsp),                        // 16b: the DSP to the boundary, `now` still 19
        e(20, 19, Call::Fire(Cadence::Keys, false)),    // 17a
        e(20, 19, Call::EndQuiet(false)),               // 17a
        e(20, 19, Call::Fire(Cadence::Outputs, false)), // 17c
        e(20, 19, Call::EndQuiet(false)),               // 17c
        e(20, 19, Call::DevicePhase),                   // 18
        e(20, 20, Call::TailObserve),                   // 20d
    ]);
    want.extend(dsp_step(20));
    check(log, 0, 21, &want).unwrap();
    // the lines in order: the DSP's (its instruction 40 falls in step 10's item 16b), the MCU's at 19, the cadences
    assert_eq!(
        r.seen,
        [
            "diag dsp print at 40",
            "diag print at 19",
            "fire Keys 20",
            "fire Outputs 20"
        ]
    );
    assert_eq!(
        dsp_of(&m),
        (86, 1_900),
        "its own time: 86 instructions, at its first boundary at or after 1,890"
    );
    let s = m.stats();
    assert_eq!(s.item16b, 19, "one run a step from the release on");
    assert_eq!(m.nodes()[0].infos[1].local, Time(1_900));
}

/// Control for item 16b's place: the same log checked against an order with the DSP's run after item 17 fails, naming
/// the entry.
#[test]
fn a_second_agent_run_after_item_17_is_caught() {
    let mut m = machine(rec2(1000, &[(2, Act::Release)], &[]), Cadences::default());
    m.push_input(press(6, KEY_PAD, None));
    let mut r = RecRunner::default();
    m.run(&mut r, 7);
    let log = &m.nodes()[0].log;
    let right = [
        e(5, 5, Call::RunAgent),
        e(6, 5, Call::RunDsp),
        e(6, 5, Call::Fire(Cadence::Keys, false)),
        e(6, 5, Call::EndQuiet(false)),
        e(6, 5, Call::DevicePhase),
        e(6, 6, Call::TailObserve),
        e(6, 6, Call::RunAgent),
        e(7, 6, Call::RunDsp),
        e(7, 6, Call::DevicePhase),
        e(7, 7, Call::TailObserve),
    ];
    check(log, 5, 6, &right).unwrap();
    let mut late = right;
    late[1..=3].rotate_left(1); // the DSP after the key driver and its end of the quiet window
    let why = check(log, 5, 6, &late).unwrap_err();
    assert!(why.starts_with("entry 1: got"), "{why}");
}

/// A write in item 16b to a shared store makes the step's device phase tick the models, as an MCU access would; a line
/// the DSP raises is delivered at the next step's item 16. Without the write the quiet window holds.
#[test]
fn a_shared_write_in_item_16b_ends_the_quiet_window() {
    let ticks = |dsp: &[(u64, DspAct)]| {
        let mut m = machine(rec2(1000, &[(2, Act::Release)], dsp), Cadences::default());
        let mut r = RecRunner::default();
        m.run(&mut r, 12);
        let n = &m.nodes()[0];
        (n.ticks, n.n_irq)
    };
    // the first phase ticks (the quiet window starts at 0), and the release's step; instruction 20 starts at
    // 180 + 400 = 580, inside step 6
    assert_eq!(ticks(&[]), (2, 0), "quiet after the release");
    assert_eq!(ticks(&[(20, DspAct::Touch)]), (3, 0), "the shared write's step ticks");
    assert_eq!(
        ticks(&[(20, DspAct::Raise)]),
        (3, 1),
        "the raise is taken at the next step's delivery"
    );
}

/// The sleeping loop runs item 16b, and the sleep skip waits for every agent: with the MCU gated at step 3, each step
/// runs the DSP until it idles (instruction 60, master tick 1,290, step 14). Then the machine skips, and the timer's
/// edge at 50 wakes both, the DSP from the edge's time.
#[test]
fn the_sleeping_loop_runs_item_16b_and_the_skip_waits_for_every_agent() {
    let mut node = rec2(50, &[(1, Act::Release), (3, Act::Gate)], &[(60, DspAct::Idle)]);
    node.sleep_ok = true;
    let mut m = machine(node, Cadences::default());
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 53), RunStop::Reached);
    let log = &m.nodes()[0].log;
    let mut want = vec![
        e(0, 0, Call::RunAgent),
        e(1, 0, Call::DevicePhase),
        e(1, 1, Call::TailObserve),
    ];
    for n in 1..14 {
        want.extend(dsp_step(n)); // no skip while the DSP runs
    }
    want.extend([
        e(14, 14, Call::RunAgent),
        e(15, 14, Call::RunDsp), // instruction 60: IDLE
        e(15, 14, Call::DevicePhase),
        e(15, 15, Call::TailObserve),
        e(15, 15, Call::Jump(4, Jump::Sleep)), // every agent gated: to 19, before the sound
        e(19, 19, Call::RunAgent),             // item 16b is empty
        e(20, 19, Call::Fire(Cadence::Outputs, false)),
        e(20, 19, Call::EndQuiet(false)),
        e(20, 19, Call::DevicePhase),
        e(20, 20, Call::TailObserve),
        e(20, 20, Call::Jump(19, Jump::Sleep)),
        e(39, 39, Call::RunAgent),
        e(40, 39, Call::Fire(Cadence::Outputs, false)),
        e(40, 39, Call::EndQuiet(false)),
        e(40, 39, Call::DevicePhase),
        e(40, 40, Call::TailObserve),
        e(40, 40, Call::Jump(9, Jump::Sleep)), // to 49: the timer at 50
        e(49, 49, Call::RunAgent),
        e(50, 49, Call::DevicePhase), // the edge: the MCU's line up, the DSP's IDLE ended
        e(50, 50, Call::TailObserve),
    ]);
    want.extend(dsp_step(50)); // the MCU wakes at item 6; the DSP runs from the edge's time
    want.extend(dsp_step(51));
    want.extend(dsp_step(52));
    check(log, 0, 53, &want).unwrap();
    let s = m.stats();
    assert_eq!((s.sleep_skips, s.sleep_skipped), (3, 32));
    assert!(s.sleeping_steps >= 10, "the loop ran the gated steps: {s:?}");
    // 61 instructions to the idle (released at 90), then from the edge (4,500) to 53's boundary (4,770): 14
    assert_eq!(dsp_of(&m), (61 + 14, 4_780));
    assert_eq!(
        m.nodes()[0].dsp_runs_mcu_gated,
        11 + 1,
        "steps 3-13 and 14 with the MCU gated"
    );
}

/// A stop inside item 16b finishes the step with the DSP frozen at its instruction boundary, and the run stops at the
/// next step's top, before the budget there. Running on executes the breakpoint's instruction next. A model's stop
/// repeats until the node clears it.
#[test]
fn a_stop_inside_item_16b_finishes_the_step_and_stops_at_the_next_top() {
    let mut node = rec2(1000, &[(1, Act::Release)], &[(10, DspAct::Break), (30, DspAct::Stop)]);
    node.sleep_ok = true;
    let mut m = machine(node, Cadences::default());
    let mut r = RecRunner::default();
    // instruction 10 starts at 90 + 200 = 290, inside step 3
    assert_eq!(
        m.run(&mut r, 4),
        RunStop::AgentHalted {
            agent: AgentId(1),
            exit: RunExit::Breakpoint { pc: 10 }
        },
        "reported at the top of step 4, before the budget there"
    );
    assert_eq!(m.steps(), 4);
    assert_eq!(dsp_of(&m), (10, 290), "frozen before instruction 10");
    let log = &m.nodes()[0].log;
    assert_eq!(
        &log[log.len() - 4..],
        &dsp_step(3),
        "the step finished: items 17-20 ran, nothing after"
    );
    assert!(m.save().is_ok(), "a stop at a step's top is a sync point");
    assert_eq!(m.run(&mut r, 4), RunStop::Reached, "reported once");
    // on: the breakpoint's instruction runs first; the model's stop at 30 (at 690, step 7) stops the run at 8
    assert_eq!(
        m.run(&mut r, 20),
        RunStop::AgentHalted {
            agent: AgentId(1),
            exit: RunExit::Stop
        }
    );
    assert_eq!((m.steps(), dsp_of(&m)), (8, (30, 690)));
    // latched until the node clears it: each step's item 16b reports it again
    assert_eq!(
        m.run(&mut r, 20),
        RunStop::AgentHalted {
            agent: AgentId(1),
            exit: RunExit::Stop
        }
    );
    assert_eq!(m.steps(), 9);
    let d = m.node_mut(0).dsp.as_mut().unwrap();
    d.stopped = false;
    d.script.clear();
    assert_eq!(m.run(&mut r, 20), RunStop::Reached);
    let (retired, local) = dsp_of(&m);
    assert_eq!(local, 90 + 20 * retired, "no instruction lost or run twice");
    assert!(local >= 20 * TPS);
}

/// The plain batch runs only while every other agent is gated. The step that releases one is the batch's last, and the
/// node runs its item 16b before the device phase (`StepNode::run_plain`'s contract): the general step's state, under
/// the full audit too. Control: the audit names a batch that releases the DSP without its item 16b.
#[test]
fn the_plain_batch_waits_for_the_second_agent_and_its_release_step_runs_item_16b() {
    let run = |general_only: bool, audit: Audit, lie: bool| {
        let mut node = rec2(1_000_000, &[(700, Act::Release), (2_000, Act::Hold)], &[]);
        node.plain_ok = true;
        node.lie_batch_skips_16b = lie;
        let mut m = machine(node, Cadences::default());
        m.set_general_only(general_only);
        m.audit_mode(audit);
        let mut r = RecRunner::default();
        let s = m.run(&mut r, 3_000);
        (s, m.save().unwrap(), *m.stats(), dsp_of(&m))
    };
    let (s, reference, _, dsp) = run(true, Audit::Off, false);
    assert_eq!(s, RunStop::Reached);
    // released at 700 (63,000), held again by the MCU's step 2,000 before that step's item 16b: 1,300 steps
    assert_eq!(dsp, (5_850, 180_000));
    let (s, fast, st, _) = run(false, Audit::Off, false);
    assert_eq!(s, RunStop::Reached);
    assert!(
        fast == reference,
        "the batches and the general step reach the same state"
    );
    assert!(
        st.plain_batches > 0 && st.plain_steps > 1_500,
        "batches before and after: {st:?}"
    );
    assert_eq!(st.item16b, 1_299, "item 16b from the release's next step to the hold's");
    let (s, audited, _, _) = run(false, Audit::Full, false);
    assert_eq!(s, RunStop::Reached);
    assert!(audited == reference, "audit mode changes nothing");
    // the control
    let (s, _, _, _) = run(false, Audit::Full, true);
    let RunStop::Audit(f) = s else {
        panic!("a batch without the release step's item 16b was not caught: {s:?}")
    };
    assert_eq!(f.what, "plain batch");
    assert!(f.section.starts_with("section 'dsp'"), "{f}");
}

/// The DSP-only batch: with the MCU gated at step 3 and the DSP running, the node runs gated steps 4–14 in one call,
/// ending at the DSP's `IDLE` (instruction 60, tick 1,290). The log is the sleeping loop's with those steps as one
/// call; the end state equals the run without the batch and the general step's alone.
#[test]
fn the_dsp_only_batch_runs_the_sleeping_loops_gated_steps_at_once() {
    let run = |batch: bool, general_only: bool| {
        let mut node = rec2(50, &[(1, Act::Release), (3, Act::Gate)], &[(60, DspAct::Idle)]);
        node.sleep_ok = true;
        node.dsp_batch_ok = batch;
        let mut m = machine(node, Cadences::default());
        m.set_general_only(general_only);
        let mut r = RecRunner::default();
        assert_eq!(m.run(&mut r, 53), RunStop::Reached);
        m
    };
    let m = run(true, false);
    let log = &m.nodes()[0].log;
    let mut want = vec![
        e(0, 0, Call::RunAgent),
        e(1, 0, Call::DevicePhase),
        e(1, 1, Call::TailObserve),
    ];
    for n in 1..4 {
        want.extend(dsp_step(n)); // the release at 1, the MCU's own gate at 3: general steps
    }
    want.extend([
        e(4, 4, Call::DspBatch(11, false)), // steps 4-14 in one call: the IDLE in step 14 its last
        e(15, 15, Call::Jump(4, Jump::Sleep)), // every agent gated: to 19, before the sound
        e(19, 19, Call::RunAgent),
        e(20, 19, Call::Fire(Cadence::Outputs, false)),
        e(20, 19, Call::EndQuiet(false)),
        e(20, 19, Call::DevicePhase),
        e(20, 20, Call::TailObserve),
        e(20, 20, Call::Jump(19, Jump::Sleep)),
        e(39, 39, Call::RunAgent),
        e(40, 39, Call::Fire(Cadence::Outputs, false)),
        e(40, 39, Call::EndQuiet(false)),
        e(40, 39, Call::DevicePhase),
        e(40, 40, Call::TailObserve),
        e(40, 40, Call::Jump(9, Jump::Sleep)),
        e(49, 49, Call::RunAgent),
        e(50, 49, Call::DevicePhase), // the edge: the MCU's line up (the batch declines step 50), the DSP awake
        e(50, 50, Call::TailObserve),
    ]);
    want.extend(dsp_step(50));
    want.extend(dsp_step(51));
    want.extend(dsp_step(52));
    check(log, 0, 53, &want).unwrap();
    let s = m.stats();
    assert_eq!((s.dsp_batches, s.dsp_batch_steps), (1, 11));
    assert_eq!(
        (s.sleep_skips, s.sleep_skipped),
        (3, 32),
        "the same skips as without the batch"
    );
    assert_eq!(dsp_of(&m), (61 + 14, 4_780));
    let mut m = m;
    let batch = m.save().unwrap();
    let mut without = run(false, false);
    assert_eq!(without.stats().dsp_batches, 0, "a node that declines");
    assert!(
        batch == without.save().unwrap(),
        "the batch leaves the state the loop's steps leave"
    );
    assert!(
        batch == run(false, true).save().unwrap(),
        "and the general step's alone"
    );
}

/// With the DSP-only batch on, the two-agent scenario, audited or not, gives the general step's states at every stop,
/// its cadences, lines and events, and the pinned end state.
#[test]
fn the_variants_agree_with_the_dsp_only_batch() {
    let batched = || {
        let (mut m, r) = scenario2(true);
        m.node_mut(0).dsp_batch_ok = true;
        (m, r)
    };
    let (mut slow, mut rs) = scenario2(true);
    slow.set_general_only(true);
    let (mut fast, mut rf) = batched();
    let (mut audited, mut ra) = batched();
    audited.audit_mode(Audit::Full);
    let a = to_end(&mut slow, &mut rs);
    let b = to_end(&mut fast, &mut rf);
    let c = to_end(&mut audited, &mut ra);
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!((&x.0, x.1), (&y.0, y.1));
        assert!(x.2 == y.2, "the states at the stop at {} differ", x.1);
    }
    assert!(b == c, "audit mode changes nothing");
    assert_eq!(rs.fires, rf.fires, "the same cadences at the same steps");
    assert_eq!(rs.events, rf.events);
    assert_eq!(rs.rewinds, rf.rewinds);
    assert_eq!(rs.seen, rf.seen, "and the lines in the same order");
    // pinned: 76 batches take 7,380 of the 7,523 gated steps (the horizon's cadences bound them); the node declines
    // the rest, steps whose top wakes the MCU
    let (sf, sa) = (fast.stats(), audited.stats());
    assert_eq!(
        (sf.dsp_batches, sf.dsp_batch_steps, sf.sleeping_steps),
        (76, 7_380, 143),
        "{sf:?}"
    );
    assert!(sa.audited > sa.dsp_batches, "every batch audited: {sa:?}");
    let h = fnv1a64_of(&b.last().unwrap().2);
    assert_eq!(h, PINNED_SCENARIO2, "scenario 2 end state {h:#018x}, with the batch");
}

/// Control for the DSP-only batch: a due function hides the timer by 30 steps while the DSP runs across its edge at
/// 110, inside the batch of steps 100–118 (the sound makes 119 a general step). The full audit names the batch, its
/// first step and the timer's section. Unaudited, the run ends in another state than the honest node's.
#[test]
fn audit_catches_a_dsp_only_batch_over_a_hidden_due() {
    let run = |lie: u64, audit: Audit| {
        let mut node = rec2(110, &[(1, Act::Release), (3, Act::Gate)], &[]);
        node.sleep_ok = true;
        node.dsp_batch_ok = true;
        node.lie = lie;
        let mut m = machine(node, Cadences::default());
        m.audit_mode(audit);
        let mut r = RecRunner::default();
        let s = m.run(&mut r, 200);
        (s, m.save().unwrap(), *m.stats())
    };
    let (s, honest, st) = run(0, Audit::Full);
    assert_eq!(s, RunStop::Reached);
    assert!(st.dsp_batches > 0, "{st:?}");
    let (s, _, _) = run(30, Audit::Full);
    let RunStop::Audit(f) = s else {
        panic!("the batch over the hidden due was not caught: {s:?}")
    };
    assert_eq!((f.what, f.at), ("DSP-only batch", 100), "{f}");
    assert!(f.section.starts_with("section 'dev'"), "{f}");
    let (s, lied, _) = run(30, Audit::Off);
    assert_eq!(s, RunStop::Reached);
    assert!(lied != honest, "the hidden due changed the run");
}

/// The two-agent scenario: the MCU releases the DSP early, gates itself often, and wakes on the timer and the DSP's
/// raises; the DSP writes shared stores, prints and idles until the timer's next edge; keys, snapshot points, a rewind
/// ring, every cadence but the frame.
fn scenario2(fast: bool) -> (M, RecRunner) {
    scenario2_with(fast, false)
}

/// [`scenario2`], on a D4SN version-3 machine when `v3`.
fn scenario2_with(fast: bool, v3: bool) -> (M, RecRunner) {
    let mut script = vec![(50, Act::Release)];
    for k in 0..200u64 {
        let at = 1_499 * k + 211;
        script.push((
            at,
            match k % 5 {
                0 | 2 => Act::Gate,
                1 => Act::Touch,
                3 => Act::Print,
                _ => Act::Busy(30),
            },
        ));
    }
    let mut dsp = Vec::new();
    for k in 0..3_000u64 {
        let at = 997 * k + 37;
        dsp.push((
            at,
            match k % 7 {
                0 | 4 => DspAct::Touch,
                2 => DspAct::Print,
                3 => DspAct::Raise,
                _ => DspAct::Idle,
            },
        ));
    }
    let mut node = rec2(733, &script, &dsp);
    node.fold_at = vec![5_000, 100_001];
    node.plain_ok = fast;
    node.sleep_ok = fast;
    let mut m = Machine::stepped(
        node,
        MachineConfig {
            cadences: Cadences {
                links: true,
                scenario: true,
                window: false,
                fbus_script: true,
                shot_every: 1_000,
                shots: true,
            },
            step: Some(StepClock {
                ticks_per_step: TPS,
                hz: SCN_HZ,
            }),
            snapshot: if v3 {
                d4sn::D4snVersion::V3
            } else {
                d4sn::D4snVersion::V2
            },
            ..MachineConfig::stepped(TIME)
        },
    )
    .unwrap();
    m.add_point(20_000, None).unwrap();
    m.add_point(50_000, Some(EV_BUSY)).unwrap();
    m.set_rewind_due(Some(30_000));
    for at in [200u64, 60_000, 190_000] {
        m.push_input(press(at, KEY_PAD, None));
    }
    let r = RecRunner {
        scenario: true,
        ..RecRunner::default()
    };
    (m, r)
}

/// Over 300,000 steps in which the MCU sleeps while the DSP runs, the general step alone and the default machine,
/// audited or not, give the same state at every stop, the same cadences at the same steps and the same lines.
/// Control: a sleeping loop that leaves the DSP standing ends in another state.
#[test]
fn the_variants_agree_with_a_running_second_agent() {
    let (mut slow, mut rs) = scenario2(true);
    slow.set_general_only(true);
    let (mut fast, mut rf) = scenario2(true);
    let (mut audited, mut ra) = scenario2(true);
    audited.audit_mode(Audit::Full);
    let a = to_end(&mut slow, &mut rs);
    let b = to_end(&mut fast, &mut rf);
    let c = to_end(&mut audited, &mut ra);
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!((&x.0, x.1), (&y.0, y.1));
        assert!(x.2 == y.2, "the states at the stop at {} differ", x.1);
    }
    assert!(b == c, "audit mode changes nothing");
    assert_eq!(rs.fires, rf.fires, "the same cadences at the same steps");
    assert_eq!(rs.events, rf.events);
    assert_eq!(rs.rewinds, rf.rewinds);
    assert_eq!(rs.seen, rf.seen, "and the lines in the same order");
    // the scenario covers DSP runs with the MCU gated, skips while both sleep, batches while the DSP idles
    let (sl, sf) = (slow.stats(), fast.stats());
    assert_eq!((sl.plain_steps, sl.sleep_skips, sl.sleeping_steps), (0, 0, 0), "{sl:?}");
    assert!(
        sf.sleeping_steps > 1_000 && sf.sleep_skips > 10 && sf.plain_steps > 10_000,
        "{sf:?}"
    );
    // item 16b in the same steps but the release step's, which a batch runs inside the node (StepNode::run_plain)
    assert!(sl.item16b.abs_diff(sf.item16b) <= 1, "{} {}", sl.item16b, sf.item16b);
    // pinned: how the default run spent the 300,000 steps (a change to the horizon or to item 16b's conditions moves
    // them)
    assert_eq!(
        (
            sf.general_steps,
            sf.sleeping_steps,
            sf.plain_batches,
            sf.plain_steps,
            sf.sleep_skips,
            sf.sleep_skipped,
            sf.item16b
        ),
        (159_494, 7_523, 877, 120_996, 151, 19_510, 158_736)
    );
    let n = &fast.nodes()[0];
    assert!(n.dsp_runs_mcu_gated > 1_000, "{}", n.dsp_runs_mcu_gated);
    assert!(n.n_irq > 100, "{}", n.n_irq);
    let d = n.dsp.as_ref().unwrap();
    assert!(d.retired > 100_000, "{}", d.retired);
    // pinned: the end state
    let h = fnv1a64_of(&a.last().unwrap().2);
    assert_eq!(h, PINNED_SCENARIO2, "scenario 2 end state {h:#018x}");
    // the control: the DSP left standing while the MCU sleeps
    let (mut still, mut rt) = scenario2(true);
    still.node_mut(0).lie_dsp_stands_while_gated = true;
    let d = to_end(&mut still, &mut rt);
    assert!(
        d.last().unwrap().2 != a.last().unwrap().2,
        "a DSP standing while the MCU sleeps is seen"
    );
}

/// The two-agent scenario's end state: FNV-1a-64 of its last save, with the `runner` section at version 2.
const PINNED_SCENARIO2: u64 = 0xCA48_E422_3B85_D8A6;

/// A restore at every stop of the two-agent scenario into a fresh machine reaches the uninterrupted run's end: the
/// DSP's local time, gate and retired count live in its section, and the machine keeps no state for item 16b.
#[test]
fn the_two_agent_scenario_restores_at_every_stop() {
    let (mut whole, mut rw) = scenario2(true);
    let stops = to_end(&mut whole, &mut rw);
    let end = &stops.last().unwrap().2;
    assert!(stops.len() >= 8, "{} stops", stops.len());
    for (s, at, snap) in &stops[..stops.len() - 1] {
        let (mut m, mut r) = scenario2(true);
        m.load(snap).unwrap();
        assert_eq!(m.steps(), *at, "{s:?}");
        m.set_rewind_due(whole_rewind_after(*at));
        let rest = to_end(&mut m, &mut r);
        assert!(
            &rest.last().unwrap().2 == end,
            "restored at {at}: the end state differs"
        );
    }
}

/// The identity list of [`version_3_carries_the_node_table_and_the_identity_list`], `behaviour` last.
fn identity(behaviour: u64) -> Vec<(&'static str, u64)> {
    vec![
        ("the machine configuration", 1),
        ("the firmware", 2),
        ("the machine options (the DSP mode folded in)", 3),
        ("the die", 4),
        ("the DSP mode (--dsp)", 5),
        ("the machine's behaviour (MACHINE_BEHAVIOUR)", behaviour),
    ]
}

/// The sections of a D4SN file, by name and payload.
fn frames(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    let payload = &file[d4sn::HEADER_BYTES..];
    ngfxe_emu_state::registry::Framing::new(payload)
        .map(|f| {
            let f = f.unwrap();
            (f.name_lossy(), payload[f.range].to_vec())
        })
        .collect()
}

/// D4SN version 3 on the two-agent scenario: the `machine` section (version 2) first, then the version-2 machine's
/// sections unchanged. A fresh version-3 machine restores the file and runs to the uninterrupted end. A load compares
/// the identity list (another `MACHINE_BEHAVIOUR` is refused by name) and the agents' masters, not their rate and gate
/// (saved with agent 1 running, loaded where it is held). Versions 2 and 3 refuse each other's files.
#[test]
fn version_3_carries_the_node_table_and_the_identity_list() {
    let id = SnapId {
        machine_config: 1,
        firmware: 2,
        options: 3,
        die: 4,
    };
    let (mut v2, mut r2) = scenario2_with(true, false);
    let (mut v3, mut r3) = scenario2_with(true, true);
    v3.set_identity(identity(2));
    assert_eq!((v2.d4sn_version(), v3.d4sn_version()), (2, 3));
    let names = |m: &M| {
        m.registry()
            .entries()
            .iter()
            .map(|e| (e.name.clone(), e.version))
            .collect::<Vec<_>>()
    };
    let mut want = vec![(String::from("machine"), 2)];
    want.extend(names(&v2));
    assert_eq!(
        names(&v3),
        want,
        "`machine` v2 first, the one-node sections after it unchanged"
    );
    // to the first stop past the release: agent 1 runs
    let (s2, s3) = (v2.run(&mut r2, 20_000), v3.run(&mut r3, 20_000));
    assert_eq!((&s2, v2.steps()), (&s3, v3.steps()));
    assert!(v3.nodes()[0].agents()[1].gate().is_open(), "agent 1 runs at the save");
    let f2 = v2.snapshot(id).unwrap();
    let f3 = v3.snapshot(id).unwrap();
    assert_eq!((d4sn::version_of(&f2), d4sn::version_of(&f3)), (Some(2), Some(3)));
    let (a, b) = (frames(&f2), frames(&f3));
    assert_eq!(b[0].0, "machine");
    assert_eq!(
        &b[1..],
        &a[..],
        "every other section byte for byte the version-2 machine's"
    );
    // the `machine` section: the counts, the node table, the identity list
    let m = &b[0].1;
    let le = |at: usize| u64::from_le_bytes(m[at..at + 8].try_into().unwrap());
    assert_eq!((le(0), le(8)), (1, 0), "one node, no link");
    assert_eq!(
        le(m.len() - 8),
        2,
        "the identity list ends with the machine's behaviour"
    );
    // a fresh version-3 machine restores it and reaches the same end
    let (mut back, mut rb) = scenario2_with(true, true);
    back.set_identity(identity(2));
    assert!(
        !back.nodes()[0].agents()[1].gate().is_open(),
        "held in the fresh machine"
    );
    back.restore(&f3, &id, "s.snap").unwrap();
    assert_eq!(back.save().unwrap(), v3.save().unwrap());
    let end3 = to_end(&mut v3, &mut r3);
    let endb = to_end(&mut back, &mut rb);
    assert!(end3.last().unwrap().2 == endb.last().unwrap().2, "the same end");
    // another machine behaviour: refused, named, the machine untouched
    let (mut other, _) = scenario2_with(true, true);
    other.set_identity(identity(3));
    let before = other.save().unwrap();
    let e = other.restore(&f3, &id, "s.snap").unwrap_err().to_string();
    assert!(
        e.contains("the machine's behaviour (MACHINE_BEHAVIOUR) is 2 (0x2) in the snapshot and 3 (0x3)"),
        "{e}"
    );
    assert_eq!(
        other.save().unwrap(),
        before,
        "a refused load leaves the machine as it was"
    );
    // a shorter identity list: refused by its length
    let (mut short, _) = scenario2_with(true, true);
    short.set_identity(identity(2)[..5].to_vec());
    let e = short.restore(&f3, &id, "s.snap").unwrap_err().to_string();
    assert!(e.contains("the identity list's length"), "{e}");
    // version 2 and version 3 refuse each other by version
    let e = back.restore(&f2, &id, "t.snap").unwrap_err().to_string();
    assert!(
        e.contains("t.snap is a version 2 snapshot; this machine's are version 3"),
        "{e}"
    );
    let e = v2.restore(&f3, &id, "s.snap").unwrap_err().to_string();
    assert!(
        e.contains("s.snap is a version 3 snapshot; this machine's are version 2"),
        "{e}"
    );
}

/// The node table compares each agent's bus master: a machine whose agent 1 is another master refuses the file,
/// naming the column.
#[test]
fn version_3_refuses_another_bus_master() {
    let id = SnapId::default();
    let (mut a, mut ra) = scenario2_with(true, true);
    a.set_identity(identity(2));
    let _ = a.run(&mut ra, 1_000);
    let f = a.snapshot(id).unwrap();
    let (mut b, _) = scenario2_with(true, true);
    b.set_identity(identity(2));
    b.node_mut(0).infos[1].master = MasterId(7);
    let e = b.restore(&f, &id, "s.snap").unwrap_err().to_string();
    assert!(
        e.contains("an agent's bus master is 2 (0x2) in the snapshot and 7 (0x7)"),
        "{e}"
    );
}
