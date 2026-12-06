// SPDX-License-Identifier: MPL-2.0

//! The phone's sound as the session keeps it for a frontend that drains it (`Session::drain_audio`: an interactive
//! session, `--audio-out`), at most [`PCM_KEEP`] samples.

use alloc::collections::VecDeque;

/// The most samples kept (a minute at 16 kHz); older ones are dropped and counted.
pub(crate) const PCM_KEEP: usize = 16_000 * 60;

/// The sound kept for a frontend that drains it.
pub(crate) struct SoundKeep {
    /// Keep the sound for `drain_audio`.
    pub(crate) keep: bool,
    /// The sound kept.
    pub(crate) pcm: VecDeque<i16>,
    /// Samples dropped for want of a drain.
    pub(crate) dropped: u64,
}

impl SoundKeep {
    /// Keeps samples a node rendered, if the sound is kept.
    pub(crate) fn take(&mut self, samples: &[i16]) {
        if self.keep {
            self.pcm.extend(samples.iter().copied());
        }
    }

    /// Drops and counts the oldest samples past [`PCM_KEEP`].
    pub(crate) fn trim(&mut self) {
        if self.keep && self.pcm.len() > PCM_KEEP {
            let over = self.pcm.len() - PCM_KEEP;
            self.pcm.drain(..over);
            self.dropped += over as u64;
        }
    }
}
