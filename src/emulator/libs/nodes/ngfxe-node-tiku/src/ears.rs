// SPDX-License-Identifier: MPL-2.0

//! What the phone will hear, for the A-DSP on a processor core of its own ([`crate::beside`]). The second node ends its
//! codec frames ahead of the phone, so it needs the microphone's next samples before the phone hears them: a stretch
//! of the sound, or what a live microphone has queued. It gets them with a start, then where the stretch runs out and
//! where the host changes what is heard. A sample it had wrong is a value that differs when the A-DSP reads it.

use alloc::vec::Vec;
use core::ops::Range;

use crate::devs::Devs;
use crate::fabric::Fab;

/// The microphone's word, a port of the A-DSP's.
pub(crate) const WORD: u32 = 0x421B;

/// Samples of a stretch: half a second.
pub(crate) const STRETCH: u64 = 4_000;

/// The microphone's next samples.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ears {
    /// A live microphone's: counted in the machine's sample time, not from the start of the listening.
    pub(crate) live: bool,
    /// The first one's number.
    pub(crate) from: u64,
    pub(crate) pcm: Vec<i16>,
}

impl Ears {
    /// What a frame that ends at step `at` hears, sample `k` of its listening.
    pub(crate) fn heard(&self, at: u64, k: u64) -> i16 {
        let k = if self.live {
            ngfxe_part_audio::sample_time(at, crate::TIME_BASE.step_hz())
        } else {
            k
        };
        k.checked_sub(self.from)
            .and_then(|i| self.pcm.get(usize::try_from(i).ok()?))
            .copied()
            .unwrap_or(0)
    }

    /// The samples at which the phone needs no other stretch yet; `None` where it needs none until the host says so.
    pub(crate) fn good_for(&self) -> Option<Range<u64>> {
        (!self.live && !self.pcm.is_empty()).then(|| self.from..self.from + self.pcm.len() as u64 / 2)
    }
}

impl Devs {
    /// The sample the phone listens at: a Bluetooth headset's (`crate::voice`), else the codec interface's; `None` while
    /// it does not listen.
    fn listened(&self) -> Option<u64> {
        if self.headset_listens() {
            Some(self.pcm.frames)
        } else {
            self.codec.mic_path().then(|| self.codec.mic_sample())
        }
    }
}

impl Fab {
    /// What the microphone will be heard as from now, `n` samples of a sound.
    pub(crate) fn ears(&self, n: u64) -> Ears {
        let mic = &self.d.mic;
        if let Some((from, pcm)) = mic.live_queued(self.cx.now) {
            return Ears { live: true, from, pcm };
        }
        let from = self.d.listened().unwrap_or_else(|| self.d.codec.mic_sample());
        Ears {
            live: false,
            from,
            pcm: mic.ahead(u32::try_from(from).unwrap_or(u32::MAX), n as usize),
        }
    }

    /// The host changed what the microphone will be heard as: the second node hears it too, where the A-DSP is out.
    pub(crate) fn beside_hears(&mut self) {
        let Some(n) = self.beside.as_deref().filter(|b| b.out).map(|b| b.stretch) else {
            return;
        };
        let e = self.ears(n);
        if let Some(b) = self.beside.as_deref_mut() {
            b.hear(e);
        }
    }

    /// After a codec frame or a headset's: the next stretch, where the phone listens and the one the second node has runs
    /// out or is another listening's.
    pub(crate) fn beside_hears_on(&mut self) {
        let Some(k) = self.d.listened() else { return };
        let runs_out =
            |b: &crate::beside::Beside| b.out && !b.hears.as_ref().is_none_or(|r: &Range<u64>| r.contains(&k));
        if self.beside.as_deref().is_some_and(runs_out) {
            self.beside_hears();
        }
    }
}
