// SPDX-License-Identifier: MPL-2.0

//! Whether the A-DSP's own processor core ([`crate::beside`]) is worth it: the work the second node takes off the
//! machine's thread is the gain, every wait for it the loss. A host with no core to spare runs the two in turns of its
//! own and the waits are the longer; the A-DSP then stays home for a time, and what the split lost is a small part of
//! it. The times choose where the A-DSP runs, which nothing in the phone can tell.

use crate::TIME_BASE;

/// Steps between two looks at the clock while the second node runs.
const LOOK: u64 = 1_024;
/// The most the work between two looks is taken for, in nanoseconds: so much, and so much a step, some four times the
/// phone's own time. What is over is no work of its own: a host with no core to spare gave its core to another thread,
/// for some milliseconds at the least.
const AT_MOST: u64 = 100_000;
const A_STEP: u64 = 150;
/// The time the split may lose before the A-DSP comes home, and the most it may have saved before, in nanoseconds: on a
/// full host a start alone waits some tens of milliseconds for the other thread's turn.
const LOSS: i64 = 100_000_000;
const SAVED: i64 = 100_000_000;
/// The A-DSP stays home until the loss is one part in so many of the time.
const PARTS: u64 = 30;

/// What a run of the second node is worth on the machine's thread, by looks at the clock on the way.
pub(crate) struct Meter {
    step: u64,
    at: u64,
    worth: u64,
}

impl Meter {
    /// A run from `step` on, begun at `now`.
    pub(crate) fn new(step: u64, now: u64) -> Meter {
        Meter {
            step,
            at: now,
            worth: 0,
        }
    }

    /// Whether the run has come far enough for a look.
    pub(crate) fn due(&self, step: u64) -> bool {
        step >= self.step + LOOK
    }

    /// The run is at `step` at time `now`: what it was worth up to here.
    pub(crate) fn look(&mut self, step: u64, now: u64) -> u64 {
        let most = AT_MOST + step.saturating_sub(self.step) * A_STEP;
        self.worth += now.saturating_sub(self.at).min(most);
        (self.step, self.at) = (step, now);
        self.worth
    }
}

/// What the split has saved, less what it lost, in nanoseconds; then all it saved and all it lost, for the report.
#[derive(Default)]
pub(crate) struct Gain {
    now: i64,
    saved: u64,
    lost: u64,
}

impl Gain {
    /// The second node did work worth `ns`; a tenth of it is what the machine's node does again.
    pub(crate) fn worth(&mut self, ns: u64) {
        self.saved += ns / 10 * 9;
        self.now = (self.now + ns as i64 / 10 * 9).min(SAVED);
    }

    /// The machine's node waited, or worked for the split alone, for `ns`.
    pub(crate) fn waited(&mut self, ns: u64) {
        self.lost += ns;
        self.now -= ns as i64;
    }

    /// All it saved and all it lost, in seconds.
    pub(crate) fn sums(&self) -> (f64, f64) {
        (self.saved as f64 / 1e9, self.lost as f64 / 1e9)
    }

    /// Where the split lost more than it may: the steps the A-DSP stays home.
    pub(crate) fn lost(&mut self) -> Option<u64> {
        (self.now < -LOSS)
            .then(|| core::mem::take(&mut self.now).unsigned_abs() * PARTS / 1_000 * TIME_BASE.step_hz() / 1_000_000)
    }
}

#[cfg(test)]
mod tests {
    use super::{Gain, Meter};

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

    #[test]
    fn a_core_of_its_own_is_kept() {
        let mut g = Gain::default();
        for k in 0..1_000 {
            // now light work, now heavy: each is worth what it took
            let (worth, took) = run(5, if k % 2 == 0 { 10_000 } else { 90_000 }, 0, 0);
            assert_eq!(worth, took);
            g.worth(worth);
            g.waited(took * 4 / 5);
            assert_eq!(g.lost(), None);
        }
    }

    #[test]
    fn a_core_shared_with_others_sends_it_home() {
        let mut g = Gain::default();
        // work of 50 us a look, three quarters of the time another thread's turns of 15 ms, all waited for
        let home = (0..1_000).find_map(|_| {
            let (worth, took) = run(100, 50_000, 100, 15_000_000);
            assert!(worth < took / 3, "{worth} of {took}");
            g.worth(worth);
            g.waited(took);
            g.lost()
        });
        // 100 ms lost: three seconds at home
        let steps = home.expect("it comes home");
        assert!(
            (3_000..3_600).contains(&(steps * 1_000 / crate::TIME_BASE.step_hz())),
            "{steps}"
        );
        assert_eq!(g.lost(), None, "and starts anew");
    }
}
