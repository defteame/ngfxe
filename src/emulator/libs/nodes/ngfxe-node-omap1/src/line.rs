// SPDX-License-Identifier: MPL-2.0

//! What comes in at the codec's line inputs from the board's other node ([`LineIn`]): a receiver's left and right
//! output, on a board that wires them there.
//!
//! A link between the nodes carries no samples. It brings what each output carries, as a word
//! ([`ngfxe_part_wireless::outputs`]), and this node makes the sound from that and the time, out of the built-in sounds
//! the host gave it ([`SoundStore`], never state).
//!
//! The sound does not go through the codec's converters, whose frames may not run while the bypass plays, so it is laid
//! over the mixers' ([`crate::sound`]) as the host hears them: by the codec's and the amplifier's settings and the words
//! as they stood at each sample, [`sound::BEHIND`] late as theirs. A phone whose sound the host fetches in
//! other pieces hears the same.
//!
//! State: the `line-in` section, the two words, on such a board only. A snapshot without it has both inputs silent until
//! the other node tells them, which a loaded one does at once.

use alloc::vec::Vec;

use ngfxe_emu_core::Leaf;
use ngfxe_emu_core::surface::{SoundContent, SoundStore};
use ngfxe_part_audio::{Aic23b, Lm4855, aic23b};
use ngfxe_part_wireless::air;
use ngfxe_part_wireless::outputs::{self, Output};

use crate::sound;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: Leaf = ngfxe_emu_core::leaf!("line-in", STATE_VERSION);

/// A programme's full scale at the codec's line inputs, Q16 of theirs \[D: the voltages of the two\].
const LEVEL: i64 = ((outputs::FULL_SCALE_MV as i64) << 16) / aic23b::FULL_SCALE_MV as i64;
/// How long before a piece ends the next is asked for, in samples: 30 s, time for a browser to fetch it.
const AHEAD: u64 = 30 * air::RATE as u64;
/// The most settings kept for a host that has not fetched the sound: past them the oldest go.
const MOST: usize = 256;

const _: () = assert!(air::RATE == ngfxe_part_audio::AUDIO_RATE);

/// How the way from the line inputs to a person stood from a sample on.
#[derive(Clone, Debug)]
struct Stood {
    /// The first sample, as the host counts them.
    from: u64,
    /// The words at the left and the right input.
    at: [u16; 2],
    /// The codec.
    codec: Aic23b,
    /// The amplifier behind it.
    amp: Option<Lm4855>,
}

impl Stood {
    /// What a person hears of `inputs` at the codec.
    fn heard(&self, inputs: [i16; 2]) -> [i16; 2] {
        sound::heard(&self.codec, self.amp.as_ref(), self.codec.bypass(inputs))
    }

    /// Whether anything of the inputs is heard.
    fn sounds(&self) -> bool {
        let one = |k: usize| {
            let mut inputs = [0; 2];
            inputs[k] = i16::MAX;
            self.at[k] != outputs::SILENT && self.heard(inputs) != [0; 2]
        };
        one(0) || one(1)
    }
}

/// The two line inputs.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, Default)]
pub struct LineIn {
    /// The words at the left and the right input.
    #[state]
    at: [u16; 2],
    /// How the way stood, the earliest first, as far back as the host has not heard yet.
    #[skip(transient)]
    stood: Vec<Stood>,
    /// The built-in sounds the host has given.
    #[skip(transient)]
    sounds: SoundStore,
}

impl LineIn {
    /// The words at the left and the right input.
    #[must_use]
    pub const fn words(&self) -> [u16; 2] {
        self.at
    }

    /// The other node's `word` came for the left input (0) or the right one (1).
    pub(crate) const fn told(&mut self, side: usize, word: u16) {
        self.at[side & 1] = word;
    }

    /// Both inputs silent, as before the other node told them.
    pub(crate) const fn renew(&mut self) {
        self.at = [outputs::SILENT; 2];
    }

    /// A load ended: how the way stood before it is not known.
    pub(crate) fn loaded(&mut self) {
        self.stood.clear();
    }

    /// The way stands as `codec` and `amp` have it now, from the host's sample `from` on.
    pub(crate) fn look(&mut self, from: u64, codec: &Aic23b, amp: Option<&Lm4855>) {
        if let Some(s) = self.stood.last()
            && s.at == self.at
            && s.codec.n_words == codec.n_words
            && s.amp.as_ref() == amp
        {
            return;
        }
        if self.stood.len() == MOST {
            self.stood.remove(0);
        }
        self.stood.push(Stood {
            from,
            at: self.at,
            codec: codec.clone(),
            amp: amp.copied(),
        });
    }

    /// Whether the host has any of it to hear in its samples from `from` on.
    pub(crate) fn sounds(&self) -> bool {
        self.stood.iter().any(Stood::sounds)
    }

    /// Whether anything of the inputs is heard as the way stands now.
    pub(crate) fn sounding(&self) -> bool {
        self.stood.last().is_some_and(Stood::sounds)
    }

    /// Lays the inputs' sound over `pairs`, left and right in turn, the host's samples from `from` on.
    pub(crate) fn over(&mut self, from: u64, pairs: &mut [i16]) {
        let end = from + (pairs.len() / 2) as u64;
        for k in 0..self.stood.len() {
            let next = self.stood.get(k + 1).map_or(u64::MAX, |s| s.from);
            let s = &self.stood[k];
            // the first stands for all that was before it
            let start = if k == 0 { from } else { s.from.max(from) };
            let stop = next.min(end);
            if start >= stop || !s.sounds() {
                continue;
            }
            // the air at the time the codec's own sound of this sample is from
            let (at, air) = (s.at, start.saturating_sub(sound::BEHIND));
            let n = (stop - start) as usize;
            let left = self.programme(at[0], air, n);
            let right = if at[1] == at[0] {
                left.clone()
            } else {
                self.programme(at[1], air, n)
            };
            let s = &self.stood[k];
            let to = 2 * (start - from) as usize;
            for ((lr, l), r) in pairs[to..].chunks_exact_mut(2).zip(left).zip(right) {
                let heard = s.heard([l, r]);
                lr.copy_from_slice(&[lr[0].saturating_add(heard[0]), lr[1].saturating_add(heard[1])]);
            }
        }
        // the last stands on
        while self.stood.get(1).is_some_and(|s| s.from <= end) {
            self.stood.remove(0);
        }
    }

    /// The `n` samples at an input with `word` from the air's sample `air` on, as the codec takes them. A piece the
    /// host has not given is silent and asked for, as is the next in time.
    fn programme(&mut self, word: u16, air: u64, n: usize) -> Vec<i16> {
        let mut out = Vec::with_capacity(n);
        let Some(output) = Output::of(word) else {
            out.resize(n, 0);
            return out;
        };
        while out.len() < n {
            let at = air + out.len() as u64;
            let Some(s) = outputs::stretch(output, at) else { break };
            if s.samples < AHEAD {
                let _ = outputs::stretch(output, at + s.samples).and_then(|s| self.sounds.pcm(&s.form.sha256));
            }
            let many = usize::try_from(s.samples).unwrap_or(n).min(n - out.len());
            let pcm = self.sounds.pcm(&s.form.sha256);
            out.extend((0..many).map(|k| {
                let x = pcm.as_ref().and_then(|p| p.get(s.first + k * s.step));
                x.map_or(0, |x| ((i64::from(*x) * LEVEL + (1 << 15)) >> 16) as i16)
            }));
        }
        out.resize(n, 0);
        out
    }

    /// The built-in sounds asked for since the last call.
    pub(crate) fn wants(&mut self, out: &mut Vec<[u8; 32]>) {
        self.sounds.drain_wants(out);
    }

    /// The built-in sounds the inputs play at the host's sample `now`, where the host has not given them.
    pub(crate) fn waiting(&mut self, now: u64, out: &mut Vec<[u8; 32]>) {
        if let Some(s) = self.stood.last().filter(|s| s.sounds()) {
            for word in s.at {
                let _ = self.programme(word, now.saturating_sub(sound::BEHIND), 1);
            }
        }
        self.sounds.waiting(out);
    }

    /// The host's answer; whether one was awaited.
    pub(crate) fn given(&mut self, sha256: [u8; 32], content: &SoundContent) -> bool {
        self.sounds.awaits(&sha256) && self.sounds.give(sha256, content.clone())
    }
}

#[cfg(test)]
mod tests {
    use alloc::sync::Arc;

    use ngfxe_emu_core::pins::i2c::I2cTarget as _;
    use ngfxe_emu_core::{Effects, FaultPolicy};
    use ngfxe_part_audio::aic23b::{ADDRESS, reg};
    use ngfxe_part_wireless::outputs::Channel;

    use super::*;

    /// The codec with the bypass on, both line inputs at `volume`, its left headphone output at 0 dB.
    fn codec(volume: u16) -> Aic23b {
        let mut c = Aic23b::new(ADDRESS);
        for (n, bits) in [
            (reg::LINE_LEFT, 0x100 | volume),
            (reg::ANALOG, 0x10A),
            (reg::POWER_DOWN, 0x06E),
        ] {
            tell(&mut c, n, bits);
        }
        c
    }

    fn tell(c: &mut Aic23b, n: usize, bits: u16) {
        let mut fx = Effects::new(FaultPolicy::Zero);
        assert!(c.addressed(ADDRESS, false, &mut fx));
        for b in ((n as u16) << 9 | bits).to_be_bytes() {
            assert!(c.written(b, &mut fx));
        }
    }

    fn word(channel: Channel) -> u16 {
        Output { station: 0, channel }.word()
    }

    /// The first station's two channels at the inputs, its decoding given: 8,480 on the left, -4,240 on the right.
    fn tuned() -> LineIn {
        let mut l = LineIn::default();
        l.told(0, word(Channel::Left));
        l.told(1, word(Channel::Right));
        let form = outputs::stretch(Output::of(l.at[0]).unwrap(), 0).unwrap().form;
        let pcm: Arc<[i16]> = [8_480, -4_240].into_iter().cycle().take(2 * 64_000).collect();
        let _ = l.sounds.pcm(&form.sha256);
        assert!(l.given(form.sha256, &SoundContent::Pcm(pcm)));
        l
    }

    /// The first samples of `n` pairs from `from` on, laid over silence.
    fn over(l: &mut LineIn, from: u64, n: usize) -> Vec<[i16; 2]> {
        let mut pairs = alloc::vec![0; 2 * n];
        l.over(from, &mut pairs);
        pairs.chunks_exact(2).map(|p| [p[0], p[1]]).collect()
    }

    /// With no amplifier behind the codec its headphone outputs are heard, left and right apart, at the voltage the
    /// receiver gives.
    #[test]
    fn the_two_outputs_are_heard_apart() {
        let mut l = tuned();
        l.look(0, &codec(0x17), None);
        assert!(l.sounds());
        assert_eq!(over(&mut l, 200, 3), [[2_500, -1_250]; 3]);
        // and the host's own sound beside it
        let mut pairs = [1_000, 1_000, i16::MAX, i16::MIN];
        l.over(400, &mut pairs);
        assert_eq!(pairs, [3_500, -250, i16::MAX, i16::MIN]);
    }

    /// At a sample the air is heard of the time the codec's own sound there is from.
    #[test]
    fn the_air_is_as_late_as_the_codec_s_sound() {
        let mut l = LineIn::default();
        let left = word(Channel::Left);
        l.told(0, left);
        let form = outputs::stretch(Output::of(left).unwrap(), 0).unwrap().form;
        // each sample of a second another
        let pcm: Arc<[i16]> = (0..2 * 64_000).map(|k| (k / 2 % 4_000 * 8) as i16).collect();
        let _ = l.sounds.pcm(&form.sha256);
        assert!(l.given(form.sha256, &SoundContent::Pcm(pcm)));
        l.look(0, &codec(0x17), None);
        let heard: Vec<i16> = over(&mut l, 1_000, 3).iter().map(|lr| lr[0]).collect();
        assert_eq!(heard, l.programme(left, 1_000 - sound::BEHIND, 3));
        assert_ne!(heard, l.programme(left, 1_000, 3));
    }

    /// Each setting is heard from its own sample on, however the host cuts the time.
    #[test]
    fn a_setting_is_heard_from_its_sample_on() {
        let settings = |l: &mut LineIn| {
            let mut c = codec(0x17);
            l.look(0, &c, None);
            tell(&mut c, reg::LINE_LEFT, 0x197);
            l.look(1_000, &c, None);
            l.look(1_005, &c, None);
            tell(&mut c, reg::LINE_LEFT, 0x113);
            l.look(1_010, &c, None);
        };
        let mut l = tuned();
        settings(&mut l);
        let whole = over(&mut l, 990, 40);
        assert_eq!(whole[9..11], [[2_500, -1_250], [0, 0]]);
        assert_eq!(whole[19..21], [[0, 0], [1_253, -626]]);
        assert_eq!(l.stood.len(), 1, "what the host has heard is let go");
        for cut in 1..40 {
            let mut l = tuned();
            settings(&mut l);
            let mut parts = over(&mut l, 990, cut);
            parts.extend(over(&mut l, 990 + cut as u64, 40 - cut));
            assert_eq!(parts, whole, "cut at {cut}");
        }
    }

    /// A station's sounds are asked for once it is heard, and only then; a loaded machine asks again.
    #[test]
    fn a_sound_is_asked_for_where_it_is_heard() {
        let mut l = LineIn::default();
        let mut wants = Vec::new();
        l.told(0, word(Channel::Mono));
        l.told(1, word(Channel::Mono));
        let mut c = codec(0x97);
        l.look(0, &c, None);
        assert!(!l.sounds(), "muted");
        l.waiting(500, &mut wants);
        assert!(wants.is_empty());
        tell(&mut c, reg::LINE_LEFT, 0x117);
        l.look(500, &c, None);
        assert_eq!(over(&mut l, 500, 2), [[0, 0]; 2], "silent until it is given");
        l.wants(&mut wants);
        assert_eq!(wants.len(), 1);
        let mut again = Vec::new();
        l.waiting(500, &mut again);
        assert_eq!(again, wants);
        assert!(!l.given([0; 32], &SoundContent::Pcm(Arc::from([]))), "nobody asked");
        l.renew();
        l.loaded();
        assert!(!l.sounds());
    }
}
