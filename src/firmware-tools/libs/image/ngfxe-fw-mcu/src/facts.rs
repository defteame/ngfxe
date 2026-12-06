// SPDX-License-Identifier: MPL-2.0

//! What the runner derives from an image before it builds a machine: the MCU span from the header's end pointer, the
//! identity over that span only, and the entry word and target over the same span. Also header `+0x8C`, the image's
//! own PPM base, where the laying puts the window when it lies on the die (`ngfxe-fw-write`'s
//! `layout::DieLayout::of_image`; `0x01800000` on every registered build).
//!
//! These are the DCT-4 image platform's facts (the image's format, not a die's), read by the emulator's image opener
//! (`ngfxe-emu-session`'s `open::dct4`: an image's identity, its format's check, `ngfxe identify`), the app's shell and
//! the tools. Where a machine starts is its node's own (its die's boot contract, `UppRevFacts::entry`), which for a
//! DCT-4 image on a UPP die is the same reset branch.

use crate::entry::{EntryError, EntryRule, entry_decode, entry_word};
use crate::ident::{FwIdent, IdentError, identify};
use crate::span::{McuSpan, mcu_bytes};

/// The address every DCT-4 MCU image is linked for, a property of the image format: the entry branch, the PPM window at
/// `+0x8C` and the end pointer at `+0xFC` all assume it \[C\] 30/30; TIKU images link at 0.
pub const DCT4_LINK_BASE: u32 = 0x0100_0000;

/// An image's facts, as the runner derives them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFacts {
    /// Bytes loaded (the file's length, clamped to 32 bits).
    pub loaded: u32,
    /// The MCU span.
    pub span: McuSpan,
    /// The identity block in the span.
    pub identity: Result<FwIdent, IdentError>,
    /// The entry word at `0x01000100`, when the span holds it (the runner prints `0x00000000` otherwise).
    pub entry_word: Option<u32>,
    /// The decoded entry.
    pub entry: Result<u32, EntryError>,
    /// Header `+0x8C` of the image, when it holds one.
    pub ppm_base: Option<u32>,
}

/// The facts of a whole image (a bare MCU image, or a die) in memory, linked at [`DCT4_LINK_BASE`].
#[must_use]
pub fn image_facts(stage: &[u8]) -> ImageFacts {
    let loaded = u32::try_from(stage.len()).unwrap_or(u32::MAX);
    let span = mcu_bytes(stage, DCT4_LINK_BASE, loaded);
    let mcu = span.slice(stage);
    ImageFacts {
        loaded,
        span,
        identity: identify(mcu, DCT4_LINK_BASE),
        entry_word: entry_word(mcu, DCT4_LINK_BASE, EntryRule::DCT4).ok(),
        entry: entry_decode(mcu, DCT4_LINK_BASE, EntryRule::DCT4),
        ppm_base: ngfxe_bytes::endian::be_u32(stage, 0x8C),
    }
}

impl ImageFacts {
    /// The image's MCU span as a slice of `stage` (the bytes the identity, the entry, the landmarks and the C2
    /// digest cover).
    #[must_use]
    pub fn mcu<'a>(&self, stage: &'a [u8]) -> &'a [u8] {
        self.span.slice(stage)
    }
}
