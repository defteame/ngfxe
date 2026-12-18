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
//! at 40 kHz). The UPP's DSP writes five mono words, so the node folds each pair into its mean ([`Stereo`]) and the
//! codec model runs unchanged. The first word of a pair is taken as the left \[S\]: nothing played before the idle
//! screen tells the two apart.
//!
//! The host hears ([`SOURCE`]) whatever the A-DSP writes once the interface starts (`UIFCRCR`). The mixer models no
//! routing, as on the UPP: the power chip's converters (the fabric's codec tick), the UEME's earpiece and loudspeaker
//! paths, the loudspeaker amplifier's enable (GenIO 30) and the ear-data lines do not gate it.

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::{Visit, Visitor};

/// The codec interface's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // stereo folded to mono; the microphone through the UPP's path model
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

/// The section of the fold: `tiku.uif.stereo`.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uif", "stereo", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;

/// The fold of the A-DSP's stereo pairs into the codec's mono words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stereo {
    /// A pair's first word, while `held`.
    pub left: u16,
    /// A first word waits.
    pub held: bool,
    /// Pairs folded.
    pub n_pairs: u64,
    /// Lone words dropped at a frame's end.
    pub n_lone: u64,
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
        let mean = (i32::from(self.left as i16) + i32::from(w as i16)) >> 1;
        Some(mean as i16 as u16)
    }

    /// Ends a frame, dropping and counting a lone first word.
    pub fn end_frame(&mut self) {
        if self.held {
            self.held = false;
            self.n_lone = self.n_lone.wrapping_add(1);
        }
    }

    /// The die's reset: no word waits; the counts stay.
    pub fn reset(&mut self) {
        self.held = false;
        self.left = 0;
    }
}

impl Visit for Stereo {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("left");
        v.u16(&mut self.left);
        v.field("held");
        v.bool(&mut self.held);
        v.field("n_pairs");
        v.u64(&mut self.n_pairs);
        v.field("n_lone");
        v.u64(&mut self.n_lone);
    }
}

#[cfg(test)]
mod tests {
    use super::Stereo;

    #[test]
    fn a_pair_folds_to_its_mean() {
        let mut s = Stereo::default();
        assert_eq!(s.word(100), None);
        assert_eq!(s.word(300), Some(200));
        assert_eq!(s.word((-101i16) as u16), None);
        assert_eq!(s.word((-100i16) as u16), Some((-101i16) as u16), "rounded down");
        assert_eq!(s.word(i16::MAX as u16), None);
        assert_eq!(s.word(i16::MAX as u16), Some(i16::MAX as u16), "no overflow");
        assert_eq!(s.n_pairs, 3);
    }

    #[test]
    fn a_frame_ends_on_a_lone_word() {
        let mut s = Stereo::default();
        assert_eq!(s.word(7), None);
        s.end_frame();
        assert_eq!((s.held, s.n_lone), (false, 1));
        assert_eq!(s.word(8), None, "the next frame's first word starts a pair");
        assert_eq!(s.word(10), Some(9));
    }
}
