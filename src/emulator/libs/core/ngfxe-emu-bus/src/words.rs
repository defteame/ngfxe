// SPDX-License-Identifier: MPL-2.0

//! Word spaces over the byte fabric: the view transform.
//!
//! A word-addressed master (the Lead3, whose data and I/O spaces count 16-bit words, SPRU371F ch. 3) reaches the
//! node's stores and devices through byte [`View`](crate::View)s by one rule:
//!
//! - word `w` is its view's bytes `2w` and `2w + 1`, most significant first. An MCU halfword at byte `2w` of a shared
//!   store is the DSP's word `w` unswapped, and an MCU 32-bit load at `2w` holds word `w` high and `w + 1` low: the
//!   C55x's long-word order (SPRU371F §3.3.2);
//! - program byte `2w` is data word `w`'s high byte (SPRU371F §3.1): one view serves the program and data spaces;
//! - I/O port `p` is its I/O view's byte `2p`, so a device at byte offset `o` of the MCU's window is port `p = o / 2`
//!   of the same window placed at `2 × p_base` in the I/O view: `o = 2p`, the RHEA dual view. One device instance
//!   serves both masters at the same offset.
//!
//! The word order's evidence \[D\]: the MCU is big-endian (BE-32: its halfword at byte `2w` has its most significant
//! byte at `2w`; the UPP8M's core facts in `ngfxe-parts`) and reads the DSP's words as its halfwords unchanged, so a
//! word's most significant byte is the MCU's byte `2w`:
//!
//! - the MDI rings' cursors: the DSP writes words `0x61F5` (the m2d tail) and `0x61F6` (the d2m head) and reads
//!   `0x61F4`/`0x61F7`, which the MCU reads and writes as its halfwords at `+0x3EA`, `+0x3EC`, `+0x3E8` and `+0x3EE`,
//!   both sides taking them as the same index into the same 250-word rings at words `0x6000`/`0x60FA` and bytes
//!   `+0x000`/`+0x1F4` \[C\] — a byte lane swapped inside the word would make index `i` read as `i × 256`, past the
//!   ring;
//! - the long-word order: the DSP writes its frame counter's high half to word `0x6328` and its low half to `0x6329`
//!   \[C\], which the MCU reads as its high halfword at `+0x650` and its low at `+0x652` (the reader at 04.08
//!   `0x0135715C`, `ngfxe_mdi::DSP_FN_HI` \[C\]);
//! - the HLE writes every API RAM cell the DSP would as a big-endian halfword (`ngfxe_mdi::wr16`), and the six
//!   builds' firmware reads them as the DSP's words in every MDI exchange of the goldens recorded on it \[C\].
//!
//! Where each window lies on each side (the API RAM at DSP word `0x6000` and MCU `0x05000000`, the banks, the flash,
//! the RHEA base and scale) is a silicon fact in `ngfxe_desc::DspFacts`; this module is the arithmetic.

use ngfxe_emu_core::{Access, MasterId};

/// Bytes a word of a word space spans.
pub const WORD_BYTES: u32 = 2;

/// The view byte of word `w`: `2w`, its most significant byte; the low byte is next (\[D\] from the MDI rings' cursors
/// and the frame counter \[C\]). Wraps as the bus's addresses do; a word space's addresses (23-bit data, 16-bit I/O)
/// never reach the wrap.
#[must_use]
pub const fn byte_of(w: u32) -> u32 {
    w.wrapping_mul(WORD_BYTES)
}

/// The word a view byte falls in: `b / 2` (either of its two bytes).
#[must_use]
pub const fn word_of(b: u32) -> u32 {
    b / WORD_BYTES
}

/// A window of a word space in MCU bytes: word `w` of `[word, word + words)` is MCU byte `mcu + 2 (w − word)`, as for
/// the API RAM (`0x6000` ↔ `0x05000000`) or a RHEA block (`p_base` ↔ `0x06000000 + 2 p_base`). The UPP's RHEA bus is
/// one: its blocks' DSP sides and the node's bus map their ports through it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct WordWindow {
    /// The window's first word.
    pub word: u32,
    /// Its first byte as the MCU sees it.
    pub mcu: u32,
    /// Its length in words.
    pub words: u32,
}

impl WordWindow {
    /// The MCU byte of word `w`, when the window holds it.
    #[must_use]
    pub const fn mcu_of(&self, w: u32) -> Option<u32> {
        if w >= self.word && w - self.word < self.words {
            Some(self.mcu.wrapping_add(byte_of(w - self.word)))
        } else {
            None
        }
    }

    /// The word an MCU byte falls in, when the window holds it.
    #[must_use]
    pub const fn word_at(&self, mcu: u32) -> Option<u32> {
        if mcu >= self.mcu && word_of(mcu - self.mcu) < self.words {
            Some(self.word + word_of(mcu - self.mcu))
        } else {
            None
        }
    }
}

/// Which side of a dual view an access comes from: the DSP's bus master is the DSP's side, every other master (the
/// MCU, BRAIN's DMA, the runner) the MCU's.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Side {
    /// The MCU's bus: the MCU, BRAIN's DMA, the runner's own accesses.
    Mcu = 0,
    /// The DSP's I/O space.
    Dsp = 1,
}

impl Side {
    /// The side of `a` for a block whose DSP master is `dsp`.
    #[must_use]
    pub const fn of(a: &Access, dsp: MasterId) -> Side {
        if a.master.0 == dsp.0 { Side::Dsp } else { Side::Mcu }
    }

    /// The side of `a` for a block whose attached LLE-mode half names its DSP master `dsp`: [`Side::of`] in LLE mode,
    /// the MCU's in HLE mode (no half).
    #[inline]
    #[must_use]
    pub const fn of_part(a: &Access, dsp: Option<MasterId>) -> Side {
        match dsp {
            Some(d) => Side::of(a, d),
            None => Side::Mcu,
        }
    }

    /// An index for per-side counters (the MCU's 0, the DSP's 1).
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_two_bytes_most_significant_first() {
        assert_eq!((byte_of(0), byte_of(0x6000), byte_of(0x8000)), (0, 0xC000, 0x1_0000));
        for b in [0, 1, 0xC000, 0xC001, 0x1_0001] {
            assert_eq!(byte_of(word_of(b)), b & !1);
        }
        // the API RAM and CTSI on the RHEA bus
        let api = WordWindow {
            word: 0x6000,
            mcu: 0x0500_0000,
            words: 0x3F8,
        };
        assert_eq!(api.mcu_of(0x6000), Some(0x0500_0000));
        assert_eq!(
            api.mcu_of(0x6328),
            Some(0x0500_0650),
            "the frame counter's high half, +0x650"
        );
        assert_eq!(api.mcu_of(0x63F8), None);
        assert_eq!(api.word_at(0x0500_0653), Some(0x6329));
        let io = WordWindow {
            word: 0,
            mcu: 0x0600_0000,
            words: 0x1_0000,
        };
        assert_eq!(io.mcu_of(0x8000), Some(0x0601_0000), "a block at word 0x8000: o = 2p");
        assert_eq!(io.word_at(0x0600_B004), Some(0x5802), "a block's third register");
        assert_eq!(io.word_at(0x0610_0000), None, "a block past the 16-bit I/O space");
    }
}
