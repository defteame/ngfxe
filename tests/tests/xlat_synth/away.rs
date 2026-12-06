// SPDX-License-Identifier: MPL-2.0

//! Tests of blocks made off the machine's thread, warm starts and profiles, and links into closed resume points.

use super::*;

/// Blocks made off the machine's thread and taken back a few dispatcher polls later (at once, delayed or jittered),
/// the interpreter running those bundles meanwhile.
#[test]
fn blocks_made_away_translate_exactly() {
    let t = run_away(
        0x7810_A3A1,
        200,
        Shape::default(),
        Extra::None,
        false,
        Some(Schedule::Instant),
        1_500,
    );
    check(&t);
    assert!(t.translated_steps > 30_000, "too little ran translated: {t:?}");
    assert!(t.made_away > 500 && t.rounds > 0, "too few blocks made away: {t:?}");
    let d = run_away(
        0x7810_A3A2,
        150,
        Shape::default(),
        Extra::None,
        true,
        Some(Schedule::Delay(2)),
        1_500,
    );
    check(&d);
    let j = run_away(
        0x7810_A3A3,
        150,
        Shape::default(),
        Extra::Ports,
        false,
        Some(Schedule::Jitter { seed: 3, max: 4 }),
        1_500,
    );
    check(&j);
    assert!(
        d.translated_steps + j.translated_steps > 20_000,
        "too little ran translated: {d:?} {j:?}"
    );
}

/// Blocks made through the wire, as the browser's second worker makes them (copies and block as bytes): every making
/// must equal the closure's and every run the interpreter's. Half the cases make one round a making, so a block ends
/// before a bundle its copies lack.
#[test]
fn blocks_made_through_the_wire_translate_exactly() {
    let t = run_away_wire(
        0x7810_D1E0,
        200,
        Shape::default(),
        Extra::None,
        false,
        Some(Schedule::Instant),
        1_500,
        true,
        false,
    );
    check(&t);
    assert!(t.translated_steps > 30_000, "too little ran translated: {t:?}");
    assert!(
        t.wire > 500 && t.wire >= t.made_away,
        "too few makings through the wire: {t:?}"
    );
    assert_eq!(
        t.wire_differ, 0,
        "a making through the wire came to something else: {t:?}"
    );
    let j = run_away_wire(
        0x7810_D1E1,
        150,
        Shape::default(),
        Extra::Ports,
        true,
        Some(Schedule::Jitter { seed: 5, max: 4 }),
        1_500,
        true,
        false,
    );
    check(&j);
    assert_eq!(
        j.wire_differ, 0,
        "a making through the wire came to something else: {j:?}"
    );
    assert!(j.wire > 100, "too few makings through the wire: {j:?}");
}

/// A warm start's blocks made ahead through the wire: each case runs cold for its profile, then again with it, the
/// profile's entries handed off ahead of their first meeting. Every run must be the interpreter's and every making the
/// closure's.
#[test]
fn a_warm_start_made_ahead_through_the_wire_runs_as_the_interpreter() {
    let mut t = Tally::default();
    let (seed, cases) = (0x7810_3A2E, 80u32);
    for k in 0..cases {
        let mut cold = Tally::default();
        one_case(
            seed,
            k,
            Shape::default(),
            k % 2 == 1,
            1_200,
            Extra::None,
            false,
            None,
            false,
            None,
            false,
            &mut cold,
        );
        check(&cold);
        let profile = std::mem::take(&mut cold.profile);
        one_case(
            seed,
            k,
            Shape::default(),
            k % 2 == 1,
            1_200,
            Extra::None,
            false,
            Some(Schedule::Jitter { seed: 11, max: 3 }),
            true,
            Some(&profile),
            false,
            &mut t,
        );
    }
    println!(
        "xlat_synth: warm starts {} ({} makings handed off ahead), {} makings through the wire ({} differ), {} steps \
         translated of {}",
        t.warm_starts, t.warm_ahead, t.wire, t.wire_differ, t.translated_steps, t.steps
    );
    check(&t);
    assert_eq!(
        t.wire_differ, 0,
        "a making through the wire came to something else: {t:?}"
    );
    assert!(
        t.warm_starts > 40 && t.warm_ahead > 20,
        "too few makings handed off ahead: {t:?}"
    );
    assert!(t.translated_steps > 10_000, "too little ran translated: {t:?}");
}

#[test]
fn a_warm_start_from_a_profile_runs_as_the_interpreter() {
    // the cold run's profile, written and read back; a fresh translator made from it ahead of the run
    let (mut a, mut b, mut ba, mut bb) = loop_case(3);
    let mut cold = Dispatcher::new(Safe::new(), DispatchOptions::default());
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut cold, 300).unwrap();
    let bytes = cold.cache.profile_bytes();
    let profile = ngfxe_xlat_c55x::cache::parse_profile(&bytes).expect("a profile");
    assert!(!profile.is_empty());
    let (mut a, mut b, mut ba, mut bb) = loop_case(3);
    let mut warm = Dispatcher::new(Safe::new(), DispatchOptions::default());
    let n = warm.warm(&mut b, &mut bb, &profile);
    assert_eq!(n as usize, profile.len(), "every profiled block made ahead");
    let ahead = warm.stats.translated;
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 300).unwrap();
    assert_eq!(warm.stats.translated, ahead, "nothing translated during the warm run");
    assert!(warm.stats.steps > 200, "the warm run ran translated: {:?}", warm.stats);
}

/// [`lockstep`] as run-ahead offers the core to the translator (`Blocks::run_blocks`: a budget in cycles to a limit).
fn lockstep_ahead(
    a: &mut Lead3<SynthBus>,
    b: &mut Lead3<SynthBus>,
    ba: &mut SynthBus,
    bb: &mut SynthBus,
    xl: &mut dyn Blocks<SynthBus>,
    steps: u64,
) -> Result<(), String> {
    let mut i = 0;
    while i < steps {
        let limit = b.clock().local + 400;
        let ran = xl.run_blocks(b, bb, limit, limit);
        let n = if ran > 0 {
            for _ in 0..ran {
                let _ = a.step(ba);
            }
            ran
        } else {
            let (sa, sb) = (a.step(ba), b.step(bb));
            if sa != sb {
                return Err(format!("step {i}: outcomes {sa:?} / {sb:?}"));
            }
            1
        };
        if a.regs() != b.regs() || a.instret() != b.instret() || a.cycles() != b.cycles() || ba.ram != bb.ram {
            return Err(format!(
                "step {i}: {:?}",
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs())
            ));
        }
        i += n;
    }
    Ok(())
}

#[test]
fn a_profile_handed_in_makes_its_blocks_at_their_first_meeting() {
    // run-ahead's entry; the cold run's profile through the trait, as a frontend keeps it beside the phone
    let opts = DispatchOptions {
        front: FrontOptions {
            unit: Unit::Cycles,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut cold = Dispatcher::new(Safe::new(), opts);
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut cold, 300).unwrap();
    let bytes = Blocks::<SynthBus>::profile(&cold);
    assert_eq!(bytes, cold.cache.profile_bytes(), "the trait's profile is the cache's");
    assert!(cold.stats.steps > 200, "the cold run ran translated: {:?}", cold.stats);
    // fresh runs whose blocks are made at the thousandth meeting: without the profile none in 300 bundles; with it,
    // the loop's made at its first meeting; both the interpreter's throughout
    let hot = DispatchOptions { hot: 1_000, ..opts };
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut plain = Dispatcher::new(Safe::new(), hot);
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut plain, 300).unwrap();
    assert_eq!(
        plain.stats.translated, 0,
        "no block before the hot count: {:?}",
        plain.stats
    );
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut warm = Dispatcher::new(Safe::new(), hot);
    assert!(
        !Blocks::<SynthBus>::warm_from(&mut warm, b"XLP9\0\0\0\0"),
        "bytes that are not a profile are refused"
    );
    assert!(Blocks::<SynthBus>::warm_from(&mut warm, &bytes), "the profile taken");
    assert_eq!(
        Blocks::<SynthBus>::profile(&warm),
        bytes,
        "the profile's entries kept before they are made"
    );
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 300).unwrap();
    let r = report_of(&warm);
    assert!(r.contains("hot from the start, 1 of them made"), "{r}");
    assert!(warm.stats.steps > 200, "the warm run ran translated: {:?}", warm.stats);
    assert_eq!(Blocks::<SynthBus>::profile(&warm), bytes, "the same profile again");
}

/// A loop at `synth::CODE` on a tamed random state, both cores and buses: `ADD #1, AC0; ADD #2, AC0; ADD #3, AC0` (L1
/// the second), then `ADD #4, AC1; ADD #5, AC1; B L1`. With blocks of at most three bundles, the second block's end
/// links into the first block's resume point at `L1`, whose run ends at the second block.
fn resume_loop_case() -> (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus) {
    let (a, b, mut ba, _) = loop_case(1);
    // ADD #k, AC0 (0100000E kkkkDDDD), ADD #k, AC1; B L7 (0100101E 0LLLLLLL, relative to the next instruction: -10)
    let code = [0x40, 0x10, 0x40, 0x20, 0x40, 0x30, 0x40, 0x41, 0x40, 0x51, 0x4A, 0x76];
    let at = synth::CODE as usize;
    ba.ram[at..at + code.len()].copy_from_slice(&code);
    let bb = ba.clone();
    (a, b, ba, bb)
}

/// A link into a resume point closed since finds its successor again (`dispatch::DispatchOptions::relink_closed`):
/// the second of two looping blocks links into the first's resume point, which is then closed, as the dispatcher closes
/// one that leaves at its first bundle in most runs. With the option the successor is found and linked again; without
/// it the chain ends there every pass.
#[test]
fn a_link_into_a_closed_resume_point_finds_its_successor_again() {
    let mut seen = Vec::new();
    for relink in [false, true] {
        let (mut a, mut b, mut ba, mut bb) = resume_loop_case();
        let mut xl = Dispatcher::new(
            Safe::new(),
            DispatchOptions {
                relink_closed: relink,
                front: FrontOptions {
                    max_bundles: 3,
                    ..FrontOptions::default()
                },
                ..DispatchOptions::default()
            },
        );
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200).unwrap();
        let into: Vec<(ngfxe_xlat::blocks::Ref, u16)> = xl
            .cache
            .variants()
            .flat_map(|v| v.exits.iter().filter_map(|e| e.link.filter(|l| l.1 != 0)))
            .collect();
        assert!(
            !into.is_empty(),
            "the second block's end linked into the first's resume point"
        );
        for (r, at) in into {
            xl.cache.close_resume(r, at);
        }
        let s0 = xl.stats.clone();
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 400).unwrap();
        let s = xl.stats.clone();
        seen.push((s.relinks_closed, s.firsts[0] - s0.firsts[0], s.linked - s0.linked));
    }
    let ((r0, f0, l0), (r1, f1, l1)) = (seen[0], seen[1]);
    println!(
        "xlat_synth a closed resume point: after the closing, without the option {f0} chains begun at the entry record, \
         {l0} links followed; with it {f1} and {l1}, {r1} link(s) found again"
    );
    assert_eq!(r0, 0, "no link found again without the option");
    assert!(r1 >= 1, "the closed resume point's link found again: {seen:?}");
    assert!(
        l1 > l0 && f1 < f0,
        "with the option the loop's links followed, fewer chains begun: {seen:?}"
    );
}
