// SPDX-License-Identifier: MPL-2.0

//! The variants' equivalence, the snapshot layout, restores and loads, and the audit's negative controls.

use super::*;

/// A scenario that reaches every item: keys (a keypad key, a power key waking a switched-off phone), device accesses,
/// clock stops and wakes, a timer, a software reset, two switch-offs (woken by an alarm and a key), a starvation under
/// an armed rewind ring, busy periods, printed lines, folds, snapshot points of both kinds; every cadence on but the
/// frame, with a scenario poll at 262,144.
fn scenario(fast: bool) -> (M, RecRunner) {
    scenario_with_links(fast, true)
}

/// [`scenario`] with the host links plugged from the start, or not.
fn scenario_with_links(fast: bool, links: bool) -> (M, RecRunner) {
    let mut script = Vec::new();
    for k in 0..300u64 {
        let at = 997 * k + 13;
        script.push((
            at,
            match k % 9 {
                0 => Act::Touch,
                1 | 5 => Act::Gate,
                2 => Act::Busy(40),
                3 => Act::Print,
                4 => Act::Starve,
                6 if k % 4 == 0 => Act::Reset,
                7 if k == 7 => Act::SwitchOff(Some(9_000)),
                7 if k == 106 => Act::SwitchOff(None),
                _ => Act::Touch,
            },
        ));
    }
    let mut node = rec(733, &script);
    node.fold_at = vec![5_000, 100_001, 250_000];
    node.plain_ok = fast;
    node.sleep_ok = fast;
    let mut m = machine_at(
        node,
        Cadences {
            links,
            scenario: true,
            window: false,
            fbus_script: true,
            shot_every: 1_000,
            shots: true,
        },
        SCN_HZ,
    );
    m.add_point(20_000, None).unwrap();
    m.add_point(50_000, Some(EV_BUSY)).unwrap();
    m.add_point(95_000, Some(EV_OFF)).unwrap();
    m.set_rewind_due(Some(30_000));
    for (at, code) in [
        (200u64, KEY_PAD),
        (60_000, KEY_PAD),
        (120_000, KEY_POWER),
        (190_000, KEY_PAD),
    ] {
        m.push_input(press(at, code, (code == KEY_POWER).then_some("a power-key press")));
    }
    let r = RecRunner {
        scenario: true,
        ..RecRunner::default()
    };
    (m, r)
}

const SCENARIO_END: u64 = 300_000;
/// The scenario's machine clock: the host links every 1,000 steps, the sound every 10,000, leaving the fast variants
/// long stretches between the FBUS script's 256-step pumps.
pub(super) const SCN_HZ: u64 = 1_000_000;

/// The plain batches and the sleep skip against the general step alone: the same state at every stop and at the end,
/// the same cadences at the same steps, the same events and rewind triggers; the fast run under the full audit finds
/// nothing.
#[test]
fn the_variants_agree() {
    let (mut slow, mut rs) = scenario(false);
    let (mut fast, mut rf) = scenario(true);
    let (mut audited, mut ra) = scenario(true);
    audited.audit_mode(Audit::Full);
    let mut stops = Vec::new();
    for (m, r) in [(&mut slow, &mut rs), (&mut fast, &mut rf), (&mut audited, &mut ra)] {
        let mut states = Vec::new();
        loop {
            let s = m.run(r, SCENARIO_END);
            states.push((s.clone(), m.steps(), m.save().unwrap()));
            match s {
                RunStop::Point(_) => {}
                RunStop::Rewind => {
                    let next = m.steps() + 30_000;
                    m.set_rewind_due(Some(next));
                }
                RunStop::Reached => break,
                other => panic!("stopped: {other:?}"),
            }
        }
        stops.push(states);
    }
    assert_eq!(stops[0].len(), stops[1].len());
    for (a, b) in stops[0].iter().zip(&stops[1]) {
        assert_eq!((&a.0, a.1), (&b.0, b.1));
        assert!(a.2 == b.2, "the states at the stop at {} differ", a.1);
    }
    assert!(stops[1] == stops[2], "audit mode changes nothing");
    assert_eq!(rs.fires, rf.fires, "the same cadences at the same steps");
    assert_eq!(rs.events, rf.events);
    assert_eq!(rs.rewinds, rf.rewinds);
    assert_eq!(rs.seen, rf.seen, "and the lines in the same order");
    // the scenario reached everything it was built for
    let n = &slow.nodes()[0];
    assert!(
        n.n_off >= 2 && n.n_on >= 2 && n.n_irq > 100,
        "{} {} {}",
        n.n_off,
        n.n_on,
        n.n_irq
    );
    assert_eq!(n.folds.len(), 3);
    assert!(rs.fires.iter().any(|f| f.0 == Cadence::Scenario && f.1 == 262_144));
    for c in [
        Cadence::Keys,
        Cadence::Links,
        Cadence::Outputs,
        Cadence::FbusScript,
        Cadence::Network,
        Cadence::Screenshot,
    ] {
        assert!(rs.fires.iter().any(|f| f.0 == c), "{c:?} fired");
    }
    assert!(rs.fires.iter().any(|f| f.3), "off-branch cadences");
    let (sl, sf, sa) = (slow.stats(), fast.stats(), audited.stats());
    // pinned: how each run spent the 300,000 steps (a change to the horizon moves them); the same off stretches in both
    assert_eq!(
        (sl.general_steps, sl.plain_steps, sl.sleep_skipped, sl.off_jumped),
        (283_679, 0, 0, 16_321)
    );
    assert_eq!(
        (
            sf.general_steps,
            sf.plain_batches,
            sf.plain_steps,
            sf.sleep_skips,
            sf.sleep_skipped,
            sf.off_jumped
        ),
        (1_799, 1_612, 258_929, 207, 22_951, 16_321)
    );
    // audit mode keeps the fast run's state but not its path: each check restores, and a restore restarts the node's
    // quiet window (as after --snapshot-in), which ends a few sleep skips sooner
    assert!(sa.audited > 1_000, "{sa:?}");
    // pinned: the scenario's end state -- any change to the machine's order moves it
    let h = fnv1a64_of(&stops[0].last().unwrap().2);
    assert_eq!(h, PINNED_SCENARIO, "scenario end state {h:#018x}");
}

/// The scenario's end state: FNV-1a-64 of its last save, with the `runner` section at version 2.
const PINNED_SCENARIO: u64 = 0x9570_66E5_69C1_F5A6;

/// A link plugged while the machine runs (`Machine::plug_links`, the session's `Command::OpenLink`) changes nothing
/// saved. No pump fires before it, and the first comes within a link period (1,000 steps); the general step alone and
/// the fast variants fire every cadence at the same steps and reach the same states through the plug, audited with no
/// finding.
#[test]
fn a_link_plugged_while_running_pumps_from_there() {
    const PLUG_AT: u64 = 100_000;
    let run = |fast: bool, audit: bool| {
        let (mut m, mut r) = scenario_with_links(fast, false);
        if audit {
            m.audit_mode(Audit::Full);
        }
        let mut states = Vec::new();
        for until in [PLUG_AT, SCENARIO_END] {
            loop {
                let s = m.run(&mut r, until);
                states.push((s.clone(), m.steps(), m.save().unwrap()));
                match s {
                    RunStop::Point(_) => {}
                    RunStop::Rewind => {
                        let next = m.steps() + 30_000;
                        m.set_rewind_due(Some(next));
                    }
                    RunStop::Reached => break,
                    other => panic!("stopped: {other:?}"),
                }
            }
            if until == PLUG_AT {
                assert_eq!(m.steps(), PLUG_AT);
                assert!(!m.cadences().links);
                let before = m.save().unwrap();
                m.plug_links();
                m.plug_links(); // a second plug changes nothing
                assert!(m.cadences().links);
                assert!(m.save().unwrap() == before, "the plug changes nothing saved");
            }
        }
        (states, r)
    };
    let (slow, rs) = run(false, false);
    let (fast, rf) = run(true, false);
    let (audited, _) = run(true, true);
    assert!(slow == fast, "the variants reach the same states through the plug");
    assert!(fast == audited, "audit mode changes nothing");
    assert_eq!(rs.fires, rf.fires, "the same cadences at the same steps");
    let links: Vec<u64> = rs.fires.iter().filter(|f| f.0 == Cadence::Links).map(|f| f.1).collect();
    assert!(
        links.iter().all(|&s| s > PLUG_AT),
        "no pump before the plug: {:?}",
        &links[..links.len().min(4)]
    );
    assert!(
        links.first().is_some_and(|&s| s <= PLUG_AT + 1_000),
        "the first pump within a link period: {:?}",
        links.first()
    );
    assert!(links.len() > 100, "{} pumps after the plug", links.len());
}

/// Negative control for audit mode: a node whose due function hides its timer by 40 steps sleeps past it; the audit
/// runs the skipped steps with forced device phases and names the step and the section. Without audit the run goes on
/// to another state than the honest node's.
#[test]
fn audit_catches_a_node_that_hides_a_due() {
    let honest = |lie: u64, audit: Audit| {
        let mut node = rec(50, &[(3, Act::Gate)]);
        node.sleep_ok = true;
        node.lie = lie;
        let mut m = machine(node, Cadences::default());
        m.audit_mode(audit);
        let mut r = RecRunner::default();
        let s = m.run(&mut r, 200);
        (s, m.save().unwrap())
    };
    let (s, good) = honest(0, Audit::Full);
    assert_eq!(s, RunStop::Reached);
    let (s, _) = honest(40, Audit::Full);
    let RunStop::Audit(f) = s else {
        panic!("the lie was not caught: {s:?}")
    };
    assert_eq!((f.what, f.at), ("sleep skip", 40));
    assert!(f.section.starts_with("section 'dev'"), "{f}");
    let (s, lied) = honest(40, Audit::Off);
    assert_eq!(s, RunStop::Reached);
    assert!(lied != good, "the hidden due changed the run");
}

/// A node that keeps a part of its state outside its sections: a save has it brought in, and under the audit, which
/// saves and restores the sections at every skip it checks, the node keeps none there. The audit finds nothing and
/// changes nothing.
#[test]
fn under_the_audit_a_node_keeps_nothing_aside() {
    let end = |aside: bool, audit: Audit| {
        let mut node = rec(
            733,
            &[
                (40, Act::Touch),
                (100, Act::Gate),
                (900, Act::Gate),
                (1_700, Act::Touch),
            ],
        );
        (node.plain_ok, node.sleep_ok) = (true, true);
        node.aside = aside.then_some(0);
        let mut m = machine(node, Cadences::default());
        m.audit_mode(audit);
        let mut r = RecRunner::default();
        let mut states = Vec::new();
        for until in [500, 3_000] {
            assert_eq!(m.run(&mut r, until), RunStop::Reached);
            let mut none = |_: usize, _: &mut dyn Visitor| {};
            states.push(m.schema_with(SnapId::default(), &mut none).unwrap().0);
            states.push(m.snapshot(SnapId::default()).unwrap());
        }
        states
    };
    let whole = end(false, Audit::Off);
    let every = Audit::Sampled(Sampling {
        every: 1,
        batch_every: 1,
        ..Sampling::DEFAULT
    });
    for audit in [Audit::Off, Audit::Full, every] {
        assert!(end(true, audit) == whole, "{audit:?}");
    }
}

/// Runs a scenario machine to its end through every stop; returns each stop with its step and state.
pub(super) fn to_end(m: &mut M, r: &mut RecRunner) -> Vec<(RunStop, u64, Vec<u8>)> {
    let mut states = Vec::new();
    loop {
        let s = m.run(r, SCENARIO_END);
        states.push((s.clone(), m.steps(), m.save().unwrap()));
        match s {
            RunStop::Point(_) => {}
            RunStop::Rewind => {
                let next = m.steps() + 30_000;
                m.set_rewind_due(Some(next));
            }
            RunStop::Reached => break,
            other => panic!("stopped: {other:?}"),
        }
    }
    states
}

/// The sampled audit checks in place: over the scenario, with every skip checked (`every` 1) or one in 64 (far fewer
/// checks), it finds nothing and keeps the unaudited fast run's stops, states, cadences and path. It catches and names
/// the node that hides its timer by 40 steps.
#[test]
fn the_sampled_audit_checks_in_place() {
    let (mut fast, mut rf) = scenario(true);
    let every = |n: u32| {
        Audit::Sampled(Sampling {
            every: n,
            ..Sampling::DEFAULT
        })
    };
    let a = to_end(&mut fast, &mut rf);
    let mut checked = Vec::new();
    for n in [1, 64] {
        let (mut sampled, mut rs) = scenario(true);
        sampled.audit_mode(every(n));
        let b = to_end(&mut sampled, &mut rs);
        assert!(a == b, "the sampled audit (every {n}) changes nothing");
        assert_eq!(rf.fires, rs.fires, "the same cadences at the same steps");
        let (sf, ss) = (fast.stats(), sampled.stats());
        assert_eq!(
            (sf.plain_steps, sf.sleep_skips, sf.sleep_skipped, sf.general_steps),
            (ss.plain_steps, ss.sleep_skips, ss.sleep_skipped, ss.general_steps),
            "the same path"
        );
        checked.push(ss.audited);
    }
    assert!(checked[0] > 1_000 && checked[1] * 16 < checked[0], "{checked:?}");
    // the negative control, as audit_catches_a_node_that_hides_a_due's
    let mut node = rec(50, &[(3, Act::Gate)]);
    node.sleep_ok = true;
    node.lie = 40;
    let mut m = machine(node, Cadences::default());
    m.audit_mode(every(1));
    let mut r = RecRunner::default();
    let RunStop::Audit(f) = m.run(&mut r, 200) else {
        panic!("the lie was not caught")
    };
    assert!(f.section.starts_with("section 'dev'"), "{f}");
    // the check names the step it forced the tick at: past the timer's due (50), before the due the lie names (90)
    assert!(f.what == "sleep skip" && (50..90).contains(&f.at), "{f}");
}

/// The flat snapshot layout: node 0's sections under their own names, `runner` between `power` and `cpu`, the optional
/// `scenario` after it. The `runner` section holds the machine's countdowns, then the node's part; the D4SN header
/// carries the node's tick and steps.
#[test]
fn snapshots_have_the_layout_of_record() {
    let mut m: M = Machine::stepped(
        rec(1000, &[]),
        MachineConfig {
            step: Some(clock()),
            cadences: Cadences {
                shot_every: 77,
                shots: true,
                window: true,
                ..Cadences::default()
            },
            extras: vec![ngfxe_emu_core::section!("scenario", 3).or_absent()],
            ..MachineConfig::stepped(TIME)
        },
    )
    .unwrap();
    let names: Vec<&str> = m.registry().entries().iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["ctx", "dev", "power", "runner", "scenario", "cpu"]);
    let mut r = RecRunner::default();
    m.run(&mut r, 10);
    // the extra section is the caller's: a save without it refuses, a save with it works
    assert!(m.save().is_err());
    let mut scn = ScnSection(0xABCD);
    let buf = m.save_with(&mut scn).unwrap();
    let frames: Vec<(String, Vec<u8>)> = ngfxe_emu_state::registry::Framing::new(&buf)
        .map(|f| {
            let f = f.unwrap();
            (f.name_lossy(), buf[f.range].to_vec())
        })
        .collect();
    let runner = &frames[3];
    assert_eq!(runner.0, "runner");
    let le = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    assert_eq!(runner.1.len(), 5 * 8 + 8 + 4);
    assert_eq!(le(&runner.1, 0), 77 - 10, "shot_left");
    assert_eq!(le(&runner.1, 16), 33 - 10, "win_left");
    assert_eq!(le(&runner.1, 24), 20 - 10, "audio_left");
    assert_eq!(le(&runner.1, 32), 11, "keys_through");
    // the D4SN file
    let id = SnapId {
        machine_config: 1,
        firmware: 2,
        options: 3,
        die: 4,
    };
    let file = m.snapshot_with(id, &mut scn).unwrap();
    let info = d4sn::read_header(&file, "x").unwrap();
    assert_eq!((info.tick, info.steps), (10, 10));
    let mut back: M = Machine::stepped(
        rec(1000, &[]),
        MachineConfig {
            step: Some(clock()),
            cadences: Cadences {
                shot_every: 77,
                shots: true,
                window: true,
                ..Cadences::default()
            },
            extras: vec![ngfxe_emu_core::section!("scenario", 3).or_absent()],
            ..MachineConfig::stepped(TIME)
        },
    )
    .unwrap();
    let mut scn2 = ScnSection(0);
    back.restore_with(&file, &id, "x", &mut scn2).unwrap();
    assert_eq!(scn2.0, 0xABCD);
    assert_eq!(back.steps(), 10);
    assert!(
        back.restore(&file, &SnapId { die: 9, ..id }, "x").is_err(),
        "another die refuses"
    );
}

/// The caller's extra section of [`snapshots_have_the_layout_of_record`] (the optional `scenario`).
struct ScnSection(u64);

impl ngfxe_emu_state::SectionSource for ScnSection {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        assert_eq!(index, 0);
        v.u64(&mut self.0);
    }
}

/// A restore at every stop of the scenario into a fresh machine reaches the uninterrupted run's end, with the same
/// cadences from there. The load resets the step's caches: the node re-derives and item 19's horizon starts over.
#[test]
fn restorable_at_every_stop() {
    let (mut whole, mut rw) = scenario(true);
    let mut cuts = Vec::new();
    loop {
        let s = whole.run(&mut rw, SCENARIO_END);
        match s {
            RunStop::Point(_) | RunStop::Rewind => {
                cuts.push((whole.steps(), whole.save().unwrap(), rw.fires.len()));
                if s == RunStop::Rewind {
                    let next = whole.steps() + 30_000;
                    whole.set_rewind_due(Some(next));
                }
            }
            RunStop::Reached => break,
            other => panic!("{other:?}"),
        }
    }
    assert!(cuts.len() >= 8, "{} stops", cuts.len());
    let end = whole.save().unwrap();
    for (at, snap, k) in cuts {
        let (mut m, mut r) = scenario(true);
        m.load(&snap).unwrap();
        assert_eq!(m.steps(), at);
        let on = m.powered();
        assert_eq!(m.plain_until(), 0, "the horizon starts over");
        assert_eq!(m.nodes()[0].log.last().map(|x| x.call), Some(Call::Loaded));
        // the stop that cut the run is behind the restored machine: its point is done, its rewind re-armed
        m.set_rewind_due(whole_rewind_after(at));
        loop {
            match m.run(&mut r, SCENARIO_END) {
                RunStop::Point(_) => {}
                RunStop::Rewind => {
                    let next = m.steps() + 30_000;
                    m.set_rewind_due(Some(next));
                }
                RunStop::Reached => break,
                other => panic!("{other:?}"),
            }
        }
        assert!(m.save().unwrap() == end, "restored at {at}: the end state differs");
        // every cadence at the same step but the links': a restore re-plugs them and their 1 ms countdown starts over
        // (`link_left` is not in `runner`)
        let not_links = |f: &&(Cadence, u64, u64, bool)| f.0 != Cadence::Links;
        assert_eq!(
            rw.fires[k..].iter().filter(not_links).collect::<Vec<_>>(),
            r.fires.iter().filter(not_links).collect::<Vec<_>>(),
            "restored at {at}: the cadences differ"
        );
        // re-plugged: a full period to the first pump, unless the phone goes off first (the off branch pumps every
        // iteration)
        let first = r.fires.iter().find(|f| f.0 == Cadence::Links || f.3);
        if let Some(f) = first.filter(|f| on && !f.3) {
            assert_eq!(
                f.1,
                at + SCN_HZ / 1000,
                "restored at {at}: the links re-plugged, a full period to the pump"
            );
        }
    }
}

/// The rewind's next due after a stop at `at` in [`scenario`]'s run: 30,000, then 30,000 steps after each capture.
pub(super) fn whole_rewind_after(at: u64) -> Option<u64> {
    Some(if at < 30_000 {
        30_000
    } else {
        (at / 30_000) * 30_000 + 30_000
    })
}

/// The load's two phases: a buffer that does not frame is refused before anything is touched; one refused while loading
/// (a bool out of range in a late section) is undone and the machine runs on exactly as it was; if the undo fails too,
/// the machine is broken and refuses to run.
#[test]
fn a_load_is_two_phase() {
    let mut m = machine(rec(1000, &[]), Cadences::default());
    let mut r = RecRunner::default();
    m.run(&mut r, 10);
    let before = m.save().unwrap();
    assert!(matches!(
        m.load(&before[..before.len() - 1]),
        Err(ngfxe_emu_machine::LoadError::Refused(_))
    ));
    // the `power` section's first byte is a bool: 7 is refused after `ctx` and `dev` were loaded
    let mut bad = before.clone();
    let at = ngfxe_emu_state::registry::Framing::new(&before)
        .map(Result::unwrap)
        .find(|f| f.name == b"power")
        .unwrap()
        .range
        .start;
    bad[at] = 7;
    let mut other = machine(rec(1000, &[]), Cadences::default());
    let p = other.add_point(20, None).unwrap();
    other.run(&mut r, 20);
    let mine = other.save().unwrap();
    let err = other.load(&bad).unwrap_err();
    assert!(matches!(err, ngfxe_emu_machine::LoadError::Refused(_)), "{err}");
    assert!(other.save().unwrap() == mine, "the refused load was undone");
    // exactly: the point due at this top is still pending after the undo, and is taken now
    assert_eq!(other.run(&mut r, 25), RunStop::Point(p));
    assert_eq!(other.run(&mut r, 25), RunStop::Reached, "and the machine runs on");
    // a node that refuses every load: the undo fails too
    let mut broken = machine(rec(1000, &[]), Cadences::default());
    broken.node_mut(0).refuse_loads = true;
    let err = broken.load(&before).unwrap_err();
    assert!(matches!(err, ngfxe_emu_machine::LoadError::Broken { .. }), "{err}");
    assert!(broken.broken().is_some());
    assert_eq!(broken.run(&mut r, 30), RunStop::Broken);
    // a load that succeeds makes the points behind the restored machine its history
    let mut fresh = machine(rec(1000, &[]), Cadences::default());
    let q = fresh.add_point(10, None).unwrap();
    fresh.load(&before).unwrap();
    assert_eq!(
        fresh.run(&mut r, 12),
        RunStop::Reached,
        "the point at 10 is behind a machine restored at 10"
    );
    assert!(fresh.points()[usize::from(q.0)].done);
}

/// Only a stepped machine runs: a machine of nodes has no step clock, and `Machine::new` refuses one.
#[test]
fn only_the_stepped_machine_runs() {
    let mut r = RecRunner::default();
    let mut plain: M = Machine::new(
        vec![rec(1000, &[])],
        MachineConfig {
            step: None,
            ..MachineConfig::stepped(TIME)
        },
    )
    .unwrap();
    assert_eq!(plain.run(&mut r, 10), RunStop::WrongRun);
    assert_eq!(plain.steps(), 0);
    assert!(M::new(vec![rec(1, &[])], MachineConfig::stepped(TIME)).is_err());
}

/// Queued inputs: a key given at a stop goes to item 17a of the next step and is logged with that step; the cached
/// horizon is dropped so a plain batch cannot run past it.
#[test]
fn a_key_given_at_a_stop_lands_in_the_next_steps_item_17() {
    let mut node = rec(1_000_000, &[]);
    node.plain_ok = true;
    let mut m = machine(node, Cadences::default());
    let mut r = RecRunner::default();
    assert_eq!(m.run(&mut r, 1000), RunStop::Reached);
    assert!(m.plain_until() > 1001, "a batch could run past the next step");
    let at = m.steps() + 1;
    m.push_input(press(at, KEY_PAD, None));
    assert_eq!(m.plain_until(), 0);
    assert_eq!(m.run(&mut r, 1003), RunStop::Reached);
    assert_eq!(
        r.fires.iter().filter(|f| f.0 == Cadence::Keys).collect::<Vec<_>>(),
        [&(Cadence::Keys, 1001, 1000, false)]
    );
}
