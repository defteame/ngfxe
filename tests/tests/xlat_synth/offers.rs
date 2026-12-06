// SPDX-License-Identifier: MPL-2.0

//! Offers refused in the core's run loop with the translator's filter lent, against a call for every offer.

use super::*;

use ngfxe_emu_core::Time;
use ngfxe_tests::offers::Counted;

/// Where a run of the core's loop ends: the core, the memory, the translator's counts, profile and cache size, and
/// every offer.
#[derive(Debug, PartialEq, Eq)]
struct End {
    exits: Vec<ngfxe_emu_core::RunExit>,
    regs: ngfxe_cpu_c55x::Regs,
    counts: (u64, u64, u64),
    ram: Vec<u8>,
    log: Vec<u32>,
    stats: ngfxe_xlat_c55x::dispatch::Stats,
    profile: Vec<u8>,
    blocks: usize,
    offers: u64,
}

/// Runs [`loop_case`]'s loop `k` in the core's run-ahead loop (`Lead3::run_ahead_with`), `runs` runs of `span` master
/// ticks, the filter lent when `lend`; returns the end and the count of each path (calls, past the filter, lendings,
/// refused in the loop).
fn through_the_loop(k: u8, hot: u32, sched: Schedule, span: u64, runs: u32, lend: bool) -> (End, [u64; 4]) {
    let (_, mut b, _, mut bb) = loop_case(k);
    let opts = DispatchOptions {
        hot,
        away: true,
        front: FrontOptions {
            unit: Unit::Cycles,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let mut x = Counted::new(Dispatcher::new(Scheduled::new(Safe::new(), sched), opts), lend);
    let mut exits = Vec::new();
    for _ in 0..runs {
        let limit = b.clock().local + span;
        exits.push(b.run_ahead_with(&mut bb, Time(limit), Time(limit), Some(&mut x)));
    }
    let xl = &x.inner;
    let end = End {
        exits,
        regs: *b.regs(),
        counts: (b.instret(), b.cycles(), b.clock().local),
        ram: bb.ram.clone(),
        log: bb.log.clone(),
        stats: xl.stats(),
        profile: xl.cache.profile_bytes(),
        blocks: xl.cache.len(),
        offers: x.offers(),
    };
    (end, [x.calls, x.offered, x.lent, x.refused])
}

/// The offers refused in the core's loop are the translator's: the lockstep loops in short and long run-ahead runs,
/// blocks made at the 2nd, 7th and 40th meeting, away on an instant, a delayed and a jittered schedule. With the filter
/// lent, every count must match a run that calls the translator for each offer; the translator is called only past
/// the filter, and each of the filter's reasons refuses some offers.
#[test]
fn the_offers_refused_in_the_cores_loop_are_the_translators() {
    let mut seen = [0u64; 3];
    for k in 1..=3u8 {
        for hot in [2, 7, 40] {
            for sched in [
                Schedule::Instant,
                Schedule::Delay(3),
                Schedule::Jitter {
                    seed: u64::from(k),
                    max: 5,
                },
            ] {
                for (span, runs) in [(18 * 12, 3_000), (18 * 400, 200)] {
                    let what = format!("loop {k}, hot {hot}, {sched:?}, runs of {span} ticks");
                    let (old, o) = through_the_loop(k, hot, sched, span, runs, false);
                    let (new, n) = through_the_loop(k, hot, sched, span, runs, true);
                    assert_eq!(old, new, "{what}");
                    assert_eq!((o[1], o[2], o[3]), (0, 0, 0), "{what}: the reference lent its filter");
                    assert_eq!(n[0], 0, "{what}: the translator called past the lent filter");
                    assert!(
                        n[2] == u64::from(runs) && n[1] > 0 && n[3] > 0,
                        "{what}: lent once a run: {n:?}"
                    );
                    assert!(
                        new.stats.translated > 0 && new.stats.steps > 0,
                        "{what}: {:?}",
                        new.stats
                    );
                    let why = |w: &str| new.stats.why.iter().find(|(r, _)| r.contains(w)).map_or(0, |r| r.1);
                    seen[0] += why("not hot");
                    seen[1] += why("being made");
                    seen[2] += new.stats.short;
                }
            }
        }
    }
    assert!(
        seen.iter().all(|&n| n > 0),
        "every reason of the filter's met: {seen:?}"
    );
}
