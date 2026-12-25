// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's sound to the host and the microphone's to the A-DSP: the UPP's codec interface model
//! (`ngfxe_ip_upp::uif::codec::UifCodec`) takes the A-DSP's earpiece words, the node's mixer (`ngfxe_part_audio::Audio`)
//! plays the clips it returns, and each frame's microphone word is the microphone's sample through the power chip's
//! microphone path (`ngfxe_ip_upp::uif::codec::mic_word`), as in the UPP node's LLE mode. The microphone
//! (`ngfxe_part_audio::Mic`) is a `--mic` file, the built-in "Test phrase" (no `--mic`, `crate::sounds`), the host's live
//! sound or silence; with the path off, or with silence, the word is 0, as before the microphone was fitted.
//!
//! Five stereo pairs a frame \[C:fw, C:run\]: 05.50's A-DSP, at each `HW_AudioInt` (vector 4, `0x024868`), reads five
//! `UIFCTDB` words and writes ten `UIFCRDB` words, the start-up tune's in equal pairs (a frame every 125 µs, so pairs
//! at 40 kHz). The UPP's DSP writes five mono words, so the node gives each pair's mean to the codec model, which runs
//! unchanged, and brings half the pair's difference to the mixer's rate beside it ([`Stereo`]). The first word of a
//! pair is taken as the left \[S\]: nothing played before the idle screen tells the two apart.
//!
//! The phone's sound is two channels on this node: the mean's mixer (`Devs::audio`) and the half difference's
//! (`Devs::side`), rendered together as left and right (`render`). The difference is played while the power chip
//! sends two channels out, to a stereo headset (`ngfxe_pmic_uem::Uem::stereo_out`); on every other way out both
//! channels are the mean.
//!
//! The host hears ([`SOURCE`]) whatever the A-DSP writes once the interface starts (`UIFCRCR`): the power chip's
//! converters (the fabric's codec tick), the loudspeaker amplifier's enable (GenIO 30) and the ear-data lines do not
//! gate it.

use alloc::vec::Vec;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_upp::uif::codec::{BATCH, CLIP, FRAME_WORDS, earpiece_pair};
use ngfxe_part_audio::{AUDIO_BLOCK, Audio};

/// The codec interface's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the first word of a pair taken as the left; the microphone through the UPP's path model
    Fidelity {
        device: "codec-sink",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The mixer source the codec's clips play on (the FM radio's is `crate::fm::SOURCE`).
pub const SOURCE: ngfxe_part_audio::SourceId = ngfxe_part_audio::SourceId(0);
/// Its name in the mixer's report.
pub const SOURCE_NAME: &str = "codec";

/// The section of the pairs: `tiku.uif.stereo`.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uif", "stereo", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 2;
/// The section of the difference's mixer: `tiku.audio.side`.
pub const SIDE_SECTION: ngfxe_emu_core::Leaf =
    ngfxe_emu_core::leaf!("audio", "side", ngfxe_part_audio::mixer::STATE_VERSION);

/// The A-DSP's stereo pairs: their mean for the codec's words, and half their difference, left less right, brought to
/// the mixer's rate as the codec model brings the mean.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stereo {
    /// A pair's first word, while `held`.
    pub left: u16,
    /// A first word waits.
    pub held: bool,
    /// Pairs folded.
    pub n_pairs: u64,
    /// Of them those whose two words differ.
    pub n_apart: u64,
    /// Lone words dropped at a frame's end.
    pub n_lone: u64,
    /// This frame's half differences.
    pub side: [u16; FRAME_WORDS],
    /// Of them written.
    pub side_n: u8,
    /// The previous frame's (the filters' history).
    pub side_prev: [u16; FRAME_WORDS],
    /// The clip being filled, in step with the codec model's.
    pub side_clip: [u16; CLIP],
}

impl Stereo {
    /// Takes a `UIFCRDB` word: `None` for a pair's first; the pair's mean, rounded down, for its second.
    pub fn word(&mut self, w: u16) -> Option<u16> {
        if !self.held {
            self.left = w;
            self.held = true;
            return None;
        }
        self.held = false;
        self.n_pairs = self.n_pairs.wrapping_add(1);
        self.n_apart = self.n_apart.wrapping_add(u64::from(self.left != w));
        let (l, r) = (i32::from(self.left as i16), i32::from(w as i16));
        // past a frame's five it is dropped, as the codec model drops the mean
        if let Some(s) = self.side.get_mut(usize::from(self.side_n)) {
            *s = ((l - r) >> 1) as i16 as u16;
            self.side_n += 1;
        }
        Some(((l + r) >> 1) as i16 as u16)
    }

    /// Ends a frame, the clip's frame `slot` (the codec model's `clip_frames` before it ends the same frame), dropping
    /// and counting a lone first word. A full clip comes back unless the two channels were the same all through it.
    pub fn end_frame(&mut self, slot: u8) -> Option<[i16; CLIP]> {
        if self.held {
            self.held = false;
            self.n_lone = self.n_lone.wrapping_add(1);
        }
        let n = usize::from(self.side_n);
        let cur: [u16; FRAME_WORDS] = core::array::from_fn(|k| if k < n { self.side[k] } else { 0 });
        let wide = |w: [u16; FRAME_WORDS]| w.map(|x| i32::from(x as i16));
        let pair = earpiece_pair(&wide(self.side_prev), &wide(cur));
        let at = 2 * usize::from(slot);
        for (to, y) in self.side_clip.iter_mut().skip(at).zip(pair) {
            *to = y as i16 as u16;
        }
        self.side_prev = cur;
        self.side_n = 0;
        let full = usize::from(slot) + 1 == BATCH;
        (full && self.side_clip.iter().any(|&x| x != 0)).then(|| self.side_clip.map(|x| x as i16))
    }

    /// The die's reset: no word waits; the counts stay.
    pub fn reset(&mut self) {
        *self = Stereo {
            n_pairs: self.n_pairs,
            n_apart: self.n_apart,
            n_lone: self.n_lone,
            ..Stereo::default()
        };
    }
}

/// Renders the phone's sound to `now` in pairs, the left first: the mean's mixer more and less the half difference's.
/// With no difference both are the mean, sample for sample.
pub(crate) fn render(mean: &mut Audio, side: &mut Audio, now: u64, sink: &mut dyn FnMut(&[i16])) {
    let mut apart = Vec::new();
    side.render(now, |b| apart.extend_from_slice(b));
    let mut apart = apart.into_iter();
    let mut pairs = [0i16; 2 * AUDIO_BLOCK];
    mean.render(now, |b| {
        let out = &mut pairs[..2 * b.len()];
        for (lr, &m) in out.chunks_exact_mut(2).zip(b) {
            let s = apart.next().unwrap_or(0);
            lr.copy_from_slice(&[m.saturating_add(s), m.saturating_sub(s)]);
        }
        sink(out);
    });
}

impl Visit for Stereo {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("left");
        v.u16(&mut self.left);
        v.field("held");
        v.bool(&mut self.held);
        v.field("n_pairs");
        v.u64(&mut self.n_pairs);
        v.field("n_apart");
        v.u64(&mut self.n_apart);
        v.field("n_lone");
        v.u64(&mut self.n_lone);
        v.field("side");
        v.u16s(&mut self.side);
        v.field("side_n");
        v.u8(&mut self.side_n);
        v.field("side_prev");
        v.u16s(&mut self.side_prev);
        v.field("side_clip");
        v.u16s(&mut self.side_clip);
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{BATCH, CLIP, FRAME_WORDS, Stereo, render};
    use ngfxe_part_audio::{AUDIO_RATE, Audio};

    #[test]
    fn a_pair_folds_to_its_mean() {
        let mut s = Stereo::default();
        assert_eq!(s.word(100), None);
        assert_eq!(s.word(300), Some(200));
        assert_eq!(s.word((-101i16) as u16), None);
        assert_eq!(s.word((-100i16) as u16), Some((-101i16) as u16), "rounded down");
        assert_eq!(s.word(i16::MAX as u16), None);
        assert_eq!(s.word(i16::MAX as u16), Some(i16::MAX as u16), "no overflow");
        assert_eq!((s.n_pairs, s.n_apart), (3, 2));
    }

    #[test]
    fn a_frame_ends_on_a_lone_word() {
        let mut s = Stereo::default();
        assert_eq!(s.word(7), None);
        assert_eq!(s.end_frame(0), None);
        assert_eq!((s.held, s.n_lone), (false, 1));
        assert_eq!(s.word(8), None, "the next frame's first word starts a pair");
        assert_eq!(s.word(10), Some(9));
    }

    /// The clip of `BATCH` frames of the pair `(l, r)`, after as many to fill the filters.
    fn played(s: &mut Stereo, l: i16, r: i16) -> Option<[i16; CLIP]> {
        let mut out = None;
        for slot in (0..BATCH as u8).chain(0..BATCH as u8) {
            for _ in 0..FRAME_WORDS {
                assert_eq!(s.word(l as u16), None);
                assert!(s.word(r as u16).is_some());
            }
            out = s.end_frame(slot);
        }
        out
    }

    #[test]
    fn the_channels_apart_are_half_their_difference() {
        let mut s = Stereo::default();
        assert_eq!(played(&mut s, 700, 700), None, "equal pairs are one channel");
        assert_eq!(played(&mut s, 3_000, 1_000), Some([1_000; CLIP]));
        assert_eq!(
            played(&mut s, i16::MIN, i16::MAX),
            Some([i16::MIN; CLIP]),
            "no overflow"
        );
        s.reset();
        assert_eq!((s.side_prev, s.side_clip, s.n_lone), ([0; FRAME_WORDS], [0; CLIP], 0));
    }

    #[test]
    fn the_two_mixers_render_as_left_and_right() {
        // a tick a sample
        let [mut mean, mut side] = [0; 2].map(|_| Audio::new(AUDIO_RATE).expect("a clock"));
        let [a, b] = [&mut mean, &mut side].map(|m| m.source("codec").expect("a source"));
        mean.pcm(a, 0, AUDIO_RATE, &[2_000; 1_200]).expect("room");
        side.pcm(b, 600, AUDIO_RATE, &[500; 100]).expect("room");
        let (mut out, mut blocks) = (Vec::new(), 0);
        render(&mut mean, &mut side, 1_000, &mut |b| {
            blocks += 1;
            out.extend_from_slice(b);
        });
        assert_eq!((out.len(), blocks), (2_000, 2));
        for (k, lr) in out.chunks_exact(2).enumerate() {
            let want = if (600..700).contains(&k) {
                [2_500, 1_500]
            } else {
                [2_000; 2]
            };
            assert_eq!(lr, want, "sample {k}");
        }
        assert_eq!((mean.pos(), side.pos()), (1_000, 1_000));
    }
}
