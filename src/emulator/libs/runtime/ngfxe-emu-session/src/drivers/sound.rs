// SPDX-License-Identifier: MPL-2.0

//! The phone's sound as the session keeps it for a frontend that drains it (`Session::drain_sound`: an interactive
//! session, `--audio-out`), at most [`PCM_KEEP`] samples a channel.
//!
//! The streams of the phone's nodes are one sound ([`SoundSum`]). It is kept as the mean of its channels, which is the
//! sound of a frontend with one ([`Session::drain_audio`]), and, from a stream in stereo, half the left's lead over the
//! right beside it. A node that renders `mean + half` and `mean - half` gets both back exactly.
//!
//! [`Session::drain_audio`]: crate::Session::drain_audio

use alloc::collections::VecDeque;

use ngfxe_emu_core::surface::{PhoneIo, SoundSum};

/// The most samples kept (a minute at 16 kHz); older ones are dropped and counted.
pub(crate) const PCM_KEEP: usize = 16_000 * 60;

/// The sound kept for a frontend that drains it.
pub(crate) struct SoundKeep {
    /// Keep the sound for the drains.
    pub(crate) keep: bool,
    /// The sound kept: the mean of the channels.
    pub(crate) pcm: VecDeque<i16>,
    /// Half the left channel less the right, a sample for each of `pcm`'s; empty where the phone's stream is mono.
    pub(crate) side: VecDeque<i16>,
    /// Samples dropped for want of a drain.
    pub(crate) dropped: u64,
    /// The nodes' streams as one.
    pub(crate) sum: SoundSum,
}

impl SoundKeep {
    /// Renders the sound of `nodes` to their time and keeps it. Whether there was any.
    pub(crate) fn render<N: PhoneIo>(&mut self, nodes: &mut [N]) -> bool {
        let mut rendered = false;
        let mut sum = core::mem::take(&mut self.sum);
        sum.render(nodes, &mut |b, channels| {
            self.take(b, channels);
            rendered |= !b.is_empty();
        });
        self.sum = sum;
        rendered
    }

    /// The run ends: what one node's stream has past another's.
    pub(crate) fn end(&mut self) {
        let mut sum = core::mem::take(&mut self.sum);
        sum.end(&mut |b, channels| self.take(b, channels));
        self.sum = sum;
    }

    /// The phone went to another time: what was kept belongs to the one before.
    pub(crate) fn clear(&mut self) {
        self.pcm.clear();
        self.side.clear();
        self.sum.clear();
    }

    /// Keeps samples a node rendered in `channels` (1, or 2 with the left first), if the sound is kept.
    pub(crate) fn take(&mut self, samples: &[i16], channels: u8) {
        if !self.keep {
            return;
        }
        if channels != 2 {
            self.pcm.extend(samples.iter().copied());
            return;
        }
        let pairs = || samples.chunks_exact(2).map(|p| (i32::from(p[0]), i32::from(p[1])));
        self.pcm.extend(pairs().map(|(l, r)| ((l + r) >> 1) as i16));
        self.side.extend(pairs().map(|(l, r)| ((l - r) >> 1) as i16));
    }

    /// Drops and counts the oldest samples past [`PCM_KEEP`].
    pub(crate) fn trim(&mut self) {
        if self.keep && self.pcm.len() > PCM_KEEP {
            let over = self.pcm.len() - PCM_KEEP;
            self.pcm.drain(..over);
            self.side.drain(..over.min(self.side.len()));
            self.dropped += over as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PCM_KEEP, SoundKeep, SoundSum};
    use alloc::collections::VecDeque;

    fn keep() -> SoundKeep {
        SoundKeep {
            keep: true,
            pcm: VecDeque::new(),
            side: VecDeque::new(),
            dropped: 0,
            sum: SoundSum::default(),
        }
    }

    /// A stereo stream is kept as its mean and half its difference, both as the node had them; a mono one as it comes.
    #[test]
    fn a_stereo_stream_is_kept_as_its_mean_and_half_its_difference() {
        let mut s = keep();
        let of = [(700i16, 0i16), (-3, 2), (1_000, -999), (0, 32_767)];
        for (mean, half) in of {
            s.take(&[mean + half, mean - half], 2);
        }
        assert!(s.pcm.iter().zip(&s.side).map(|(&m, &h)| (m, h)).eq(of));
        let mut s = keep();
        s.take(&[1, -2, 3], 1);
        assert_eq!((s.pcm.len(), s.side.len()), (3, 0));
    }

    #[test]
    fn both_channels_drop_the_same_samples() {
        let mut s = keep();
        for k in 0..PCM_KEEP as i32 + 10 {
            let half = (k % 100) as i16;
            s.take(&[half, -half], 2);
        }
        s.trim();
        assert_eq!((s.pcm.len(), s.side.len(), s.dropped), (PCM_KEEP, PCM_KEEP, 10));
        assert_eq!(s.side[0], 10);
    }
}
