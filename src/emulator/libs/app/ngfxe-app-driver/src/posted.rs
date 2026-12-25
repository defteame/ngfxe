// SPDX-License-Identifier: MPL-2.0

//! The sound the browser's core posted to the page's audio worklet last, as much of it as the longest queue holds
//! ([`Posted`]): a worklet put in place of another starts with what that one had still to play
//! ([`crate::driver::RingCarry`]). Portable, so tested natively.

use std::collections::VecDeque;

use ngfxe_app_proto::protocol::sound_ring::{QUEUES_MS, RATE};

/// The sound posted last, without a break in it.
#[derive(Default)]
pub(crate) struct Posted {
    /// The two channels' mean, and half their difference.
    samples: VecDeque<[i16; 2]>,
    /// The index in the phone's stream of the sample after them.
    end: u64,
}

impl Posted {
    /// The longest queue's worth, 16 kHz samples.
    const KEPT: usize = (QUEUES_MS[QUEUES_MS.len() - 1] * RATE / 1_000) as usize;

    /// `samples` were posted, the first of them sample `first` of the stream, with half the two channels' difference in
    /// `side` (empty: they are the same): after a break in it only they are kept.
    pub(crate) fn push(&mut self, first: u64, samples: &[i16], side: &[i16]) {
        if first != self.end {
            self.samples.clear();
        }
        let side = side.iter().copied().chain(core::iter::repeat(0));
        self.samples.extend(samples.iter().zip(side).map(|(&m, s)| [m, s]));
        self.end = first + samples.len() as u64;
        let excess = self.samples.len().saturating_sub(Self::KEPT);
        self.samples.drain(..excess);
    }

    /// The first one's index in the stream of the last `n` of them (all, where there are fewer), they, and half their
    /// channels' difference, empty where there is none.
    pub(crate) fn last(&self, n: usize) -> (u64, Vec<i16>, Vec<i16>) {
        let last = || self.samples.range(self.samples.len().saturating_sub(n)..);
        let samples: Vec<i16> = last().map(|s| s[0]).collect();
        let mut side = Vec::new();
        if last().any(|s| s[1] != 0) {
            side.extend(last().map(|s| s[1]));
        }
        (self.end - samples.len() as u64, samples, side)
    }
}

#[cfg(test)]
mod tests {
    use super::Posted;

    #[test]
    fn the_last_of_the_sound_is_kept_up_to_the_longest_queue_and_never_across_a_break() {
        let mut p = Posted::default();
        assert_eq!(p.last(800), (0, Vec::new(), Vec::new()));
        p.push(0, &[1; 640], &[]);
        p.push(640, &[2; 640], &[7; 640]);
        let (first, s, side) = p.last(700);
        assert_eq!((first, s.len(), side.len()), (580, 700, 700));
        assert_eq!((s[0], s[59], s[60]), (1, 1, 2));
        assert_eq!((side[0], side[59], side[60]), (0, 0, 7), "the two channels apart");
        assert_eq!(p.last(5_000).0, 0, "all there is");
        // two seconds at most
        for k in 2..100 {
            p.push(k * 640, &[3; 640], &[]);
        }
        let (first, s, side) = p.last(usize::MAX);
        assert_eq!((first, s.len(), side.len()), (32_000, 32_000, 0));
        // the sound went unposted for a while (switched off, full speed), or another phone's begins
        p.push(70_000, &[4; 640], &[]);
        assert_eq!(p.last(usize::MAX), (70_000, vec![4; 640], Vec::new()));
        p.push(0, &[5; 640], &[]);
        assert_eq!(p.last(usize::MAX), (0, vec![5; 640], Vec::new()));
    }
}
