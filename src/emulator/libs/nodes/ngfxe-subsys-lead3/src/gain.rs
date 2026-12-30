// SPDX-License-Identifier: MPL-2.0

//! Whether a DSP's own processor core ([`crate::ahead`]) is worth it: the work the second node takes off the machine's
//! thread is the gain, every wait for it the loss. A host with no core to spare runs the two in turns of its own and the
//! waits are the longer; the DSP then stays home for a time, and what the split lost is a small part of it. The times
//! choose where the DSP runs, which nothing in the phone can tell.

/// Steps between two looks at the clock while the second node runs.
const LOOK: u64 = 1_024;
/// The most the work between two looks is taken for, in nanoseconds: so much, and so much a step, some four times the
/// phone's own time. What is over is no work of its own: a host with no core to spare gave its core to another thread,
/// for some milliseconds at the least.
const AT_MOST: u64 = 100_000;
const A_STEP: u64 = 150;
/// The split's account, in nanoseconds: what it saves goes in, what it loses out, and one part in [`PARTS`] of the
/// phone's time goes in besides, for so much it may cost on a host that is full for good. The DSP comes home where the
/// account is so far below nothing, and goes out again once the time has made it up. The most there may be on it: a
/// call's first second, whose blocks are made anew, loses some hundred milliseconds before the split pays.
const LOSS: i64 = 100_000_000;
const SAVED: i64 = 400_000_000;
const PARTS: u64 = 30;
/// The most one wait counts, in nanoseconds. A longer one is hardly the host's cores: the whole program stood still, a
/// browser's page or the computer, and the second node with it. So one wait alone brings nothing home that had not lost
/// something already; where long waits are the rule, each counts so much.
const ONE_WAIT: u64 = 100_000_000;

/// What a run of the second node is worth on the machine's thread, by looks at the clock on the way.
pub struct Meter {
    step: u64,
    at: u64,
    worth: u64,
}

impl Meter {
    /// A run from `step` on, begun at `now`.
    #[must_use]
    pub const fn new(step: u64, now: u64) -> Meter {
        Meter {
            step,
            at: now,
            worth: 0,
        }
    }

    /// Whether the run has come far enough for a look.
    #[must_use]
    pub const fn due(&self, step: u64) -> bool {
        step >= self.step + LOOK
    }

    /// The run is at `step` at time `now`: what it was worth up to here.
    pub fn look(&mut self, step: u64, now: u64) -> u64 {
        let most = AT_MOST + step.saturating_sub(self.step) * A_STEP;
        self.worth += now.saturating_sub(self.at).min(most);
        (self.step, self.at) = (step, now);
        self.worth
    }
}

/// What the split has saved, less what it lost, in nanoseconds; then all it saved and all it lost, for the report.
pub struct Gain {
    /// The machine's steps in a microsecond of the phone's time.
    mhz: u64,
    now: i64,
    /// The step the time is counted up to.
    at: u64,
    saved: u64,
    lost: u64,
}

impl Gain {
    /// The account of a machine of `mhz` steps a microsecond, nothing on it.
    #[must_use]
    pub const fn new(mhz: u64) -> Gain {
        Gain {
            mhz,
            now: 0,
            at: 0,
            saved: 0,
            lost: 0,
        }
    }

    /// The second node did work worth `ns`; a tenth of it is what the machine's node does again.
    pub fn worth(&mut self, ns: u64) {
        self.saved += ns / 10 * 9;
        self.now = (self.now + ns as i64 / 10 * 9).min(SAVED);
    }

    /// The machine's node waited, or worked for the split alone, for `ns`.
    pub fn waited(&mut self, ns: u64) {
        self.lost += ns;
        self.now -= ns.min(ONE_WAIT) as i64;
    }

    /// All it saved and all it lost, in seconds.
    #[must_use]
    pub fn sums(&self) -> (f64, f64) {
        (self.saved as f64 / 1e9, self.lost as f64 / 1e9)
    }

    /// At step `step`: where the split lost more than it may, the steps the DSP stays home.
    pub fn lost(&mut self, step: u64) -> Option<u64> {
        let steps = step.saturating_sub(core::mem::replace(&mut self.at, step));
        self.now = (self.now + (steps * 1_000 / self.mhz / PARTS) as i64).min(SAVED);
        (self.now < -LOSS).then(|| self.now.unsigned_abs() * PARTS / 1_000 * self.mhz)
    }
}

/// How long a core has been at work without a rest, in steps. Its way to the second node costs the machine's thread some
/// milliseconds, and a burst of work may be over by then: a key's sound, a frame of the network heard at rest. A person
/// waits for just that key's picture. So the core goes out only once it has been at work for a while.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Stretch {
    /// The step it began at and the last it was seen at work; `None` at rest.
    from: Option<(u64, u64)>,
}

impl Stretch {
    /// At step `step` the core has worked since the last look, or not. How long it has been at work, a pause of up to
    /// `rest` steps counted in; `None` where it has not worked now.
    pub fn look(&mut self, step: u64, works: bool, rest: u64) -> Option<u64> {
        if !works {
            return None;
        }
        let from = match self.from {
            Some((from, last)) if step.saturating_sub(last) <= rest => from,
            _ => step,
        };
        self.from = Some((from, step));
        Some(step.saturating_sub(from))
    }

    /// It was at work up to step `step`, elsewhere.
    pub fn worked(&mut self, step: u64) {
        if let Some((_, last)) = &mut self.from {
            *last = step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Gain, Meter, Stretch};

    /// A run of `looks` looks, `ns` each; one in `every` waits `turn` for its core besides: its worth and its time.
    fn run(looks: u64, ns: u64, every: u64, turn: u64) -> (u64, u64) {
        let (mut m, mut now, mut worth) = (Meter::new(0, 0), 0, 0);
        for k in 1..=looks {
            now += ns + if every != 0 && k % every == 0 { turn } else { 0 };
            assert!(m.due(k * 1_024) && !m.due(k * 1_024 - 1));
            worth = m.look(k * 1_024, now);
        }
        (worth, now)
    }

    /// Steps in a millisecond.
    const MS: u64 = 26_000;

    #[test]
    fn a_core_of_its_own_is_kept() {
        let mut g = Gain::new(26);
        for k in 0..1_000 {
            // now light work, now heavy: each is worth what it took
            let (worth, took) = run(5, if k % 2 == 0 { 10_000 } else { 90_000 }, 0, 0);
            assert_eq!(worth, took);
            g.worth(worth);
            g.waited(took * 4 / 5);
            assert_eq!(g.lost(0), None);
        }
    }

    #[test]
    fn a_core_shared_with_others_sends_it_home() {
        let mut g = Gain::new(26);
        // work of 50 us a look, three quarters of the time another thread's turns of 15 ms, all waited for
        let mut turn = |step| {
            (0..1_000).find_map(|_| {
                let (worth, took) = run(100, 50_000, 100, 15_000_000);
                assert!(worth < took / 3, "{worth} of {took}");
                g.worth(worth);
                g.waited(took);
                g.lost(step)
            })
        };
        // 100 ms lost: three seconds at home, and as much again to lose after them
        let mut step = 0;
        for _ in 0..2 {
            let home = turn(step).expect("it comes home");
            assert!((3_000..3_600).contains(&(home / MS)), "{home}");
            step += home;
        }
    }

    /// Ten minutes on a host that is full for good: the split loses half of any time it is out.
    #[test]
    fn a_host_with_all_cores_busy_brings_it_home() {
        let (mut g, mut step, mut lost, mut out) = (Gain::new(26), 0, 0u64, 0u64);
        while step < 600_000 * MS {
            step += MS;
            out += 1;
            g.waited(500_000);
            lost += 500_000;
            if let Some(home) = g.lost(step) {
                step += home;
            }
        }
        let part = lost as f64 / (step / MS * 1_000_000) as f64;
        assert!(part < 0.034 && out > 10_000, "{part} of the time lost, out {out} ms");
    }

    /// The seconds of the 6230's day as a page with cores to spare had them, from its ringing on to its call: what the
    /// second node's work was worth and what was waited for it, in milliseconds. In the call's first two it makes its
    /// blocks, and loses 300 ms more than it gains \[I: counted in the 6230's scenes\].
    #[test]
    fn a_pause_for_making_blocks_keeps_it_out() {
        let (mut g, mut step) = (Gain::new(26), 0);
        let day = [
            (162, 182),
            (291, 29),
            (281, 24),
            (282, 15),
            (268, 8),
            (254, 16),
            (276, 17),
            (277, 23),
        ];
        let call = [
            (424, 420),
            (505, 730),
            (409, 312),
            (386, 231),
            (354, 126),
            (362, 153),
            (360, 123),
        ];
        for (at, (worth, waited)) in day.into_iter().chain(call).enumerate() {
            for ms in 0..1_000 {
                step += MS;
                g.worth(worth * 1_000);
                g.waited(waited * 1_000);
                assert_eq!(g.lost(step), None, "second {at}, {ms} ms");
            }
        }
    }

    /// Bursts of 40 ms, 100 ms apart, are never a stretch of 150 ms; work with pauses of 5 ms is one, and stays one over
    /// the time it was elsewhere.
    #[test]
    fn a_stretch_goes_on_over_short_pauses_alone() {
        let longest = |on: u64, off: u64| {
            let mut s = Stretch::default();
            let looks = (0..4_000).filter_map(|k| s.look(k * MS / 2, k % (2 * (on + off)) < 2 * on, 10 * MS));
            looks.max().unwrap_or(0) / MS
        };
        assert_eq!([longest(40, 60), longest(40, 5)], [39, 1_999]);
        let mut s = Stretch::default();
        assert_eq!(s.look(MS, true, 10 * MS), Some(0));
        s.worked(500 * MS);
        assert_eq!(s.look(505 * MS, false, 10 * MS), None);
        assert_eq!(s.look(510 * MS, true, 10 * MS), Some(509 * MS));
        assert_eq!(s.look(521 * MS, true, 10 * MS), Some(0));
    }

    /// The program halted in the midst of one wait, for 0.75 s and for ten: it stays out, whether the split had saved
    /// something before or not.
    #[test]
    fn a_halt_in_one_wait_keeps_it_out() {
        for halt in [750_000_000, 10_000_000_000] {
            for saved in [0, 1_000_000_000] {
                let mut g = Gain::new(26);
                g.worth(saved);
                g.waited(halt);
                assert_eq!(g.lost(0), None, "{halt} ns, {saved} ns saved before");
            }
        }
    }

    /// Long waits one after another are the host's: the sixth from a full account brings it home, for six seconds.
    #[test]
    fn long_waits_one_after_another_bring_it_home() {
        let mut g = Gain::new(26);
        g.worth(1_000_000_000);
        let home = (1..=10).find_map(|n| {
            g.waited(200_000_000);
            g.lost(0).map(|steps| (n, steps / MS))
        });
        assert_eq!(home, Some((6, 6_000)));
    }
}
