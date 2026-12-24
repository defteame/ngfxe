// SPDX-License-Identifier: MPL-2.0

//! Whether the A-DSP's own processor core ([`crate::beside`]) is worth it: the work the second node takes off the
//! machine's thread is the gain, every wait for it the loss. A host with no core to spare runs the two in turns of its
//! own and the waits are the longer; the A-DSP then stays home for a time, and what the split lost is a small part of
//! it. The times choose where the A-DSP runs, which nothing in the phone can tell.

use crate::TIME_BASE;

/// Steps of the core's work a take has, and how many such takes the best is of.
const TAKE: u64 = 10_000;
const TAKES: usize = 16;
/// The time the split may lose before the A-DSP comes home, and the most it may have saved before, in nanoseconds: on a
/// full host a start alone waits some tens of milliseconds for the other thread's turn.
const LOSS: i64 = 100_000_000;
const SAVED: i64 = 100_000_000;
/// The A-DSP stays home until the loss is one part in so many of the time.
const PARTS: u64 = 30;

/// The second node's best speed over its last takes: what it does where nothing takes its processor core away.
#[derive(Default)]
pub(crate) struct Speed {
    /// Nanoseconds a thousand steps.
    takes: [u64; TAKES],
    n: usize,
    steps: u64,
    ns: u64,
}

impl Speed {
    /// `steps` of the core's work took `ns`: the time the steps of a whole take are worth, 0 until there is one.
    pub(crate) fn take(&mut self, steps: u64, ns: u64) -> u64 {
        self.steps += steps;
        self.ns += ns;
        if self.steps < TAKE {
            return 0;
        }
        self.takes[self.n % TAKES] = self.ns * 1_000 / self.steps;
        self.n += 1;
        let best = self.takes.iter().take(self.n).copied().min().unwrap_or(0);
        let worth = best * self.steps / 1_000;
        (self.steps, self.ns) = (0, 0);
        worth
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
    use super::{Gain, Speed};

    #[test]
    fn a_core_of_its_own_is_kept() {
        let (mut s, mut g) = (Speed::default(), Gain::default());
        for _ in 0..1_000 {
            g.worth(s.take(5_000, 500_000));
            g.waited(400_000);
            assert_eq!(g.lost(), None);
        }
    }

    #[test]
    fn a_core_shared_with_others_sends_it_home() {
        let (mut s, mut g) = (Speed::default(), Gain::default());
        // one take in eight undisturbed, the others four times as long and waited for
        let home = (0..1_000).find_map(|k| {
            let ns = if k % 16 < 2 { 500_000 } else { 2_000_000 };
            g.worth(s.take(5_000, ns));
            g.waited(ns);
            g.lost()
        });
        // 100 ms lost: three seconds at home
        let steps = home.expect("it comes home");
        assert!(
            (3_000..3_200).contains(&(steps * 1_000 / crate::TIME_BASE.step_hz())),
            "{steps}"
        );
        assert_eq!(g.lost(), None, "and starts anew");
    }
}
