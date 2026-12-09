// SPDX-License-Identifier: MPL-2.0

//! The header of a little-endian image (TIKU's, and WD2's of the same layout): its layout facts at their fixed
//! offsets, read from the decrypted image. The offsets and the marks are `ngfxe_fw_core::tiku`'s, the layout the
//! cipher reads too; which values count as facts is this module's rule.
//!
//! | Field | Where | Evidence |
//! |---|---|---|
//! | the marks (`ngfxe_fw_core::tiku::marked`) | `+0x100` `7E AD 1B B6`, `+0x128` `KaeP` | DCT-4's header marks word-swapped (`ngfxe-fw-crypt`'s `tiku`) \[C:fw\] |
//! | the enciphered window `[start, end)` | `+0x174`, `+0x178` | the cipher's own bounds (`ngfxe-fw-crypt`'s `tiku`) \[C:fw\] |
//! | the entry word | `+0x1E0` | `0x200` on the 6230 and 6230i, where an on-chip boot stage enters \[C:fw\] |
//! | the inclusive last MCU byte | `+0x1FC`, all ones on the WCDMA builds | the first code region's end on the 6230's builds \[C:fw\] |
//! | the C-DSP program's range | `+0x190`, `+0x194`: its first byte and its last word | named on the 6230's builds from 04.43 on, zero before \[C:fw\] |
//! | the eight exception handlers | the vector table: a zero reset word, `LDR PC, [PC, #0x18]` with its literal at `+0x20…`, or a branch | \[C:fw\] |
//!
//! A field is kept only where its value is one: a window that is not a range below 256 MiB, an entry word of zero or
//! beyond the image, an end of all ones or beyond the image, a DSP range that is not a range are not facts.

use alloc::vec::Vec;

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::tiku::{CDSP_LAST_AT, CDSP_START_AT, END_POINTER_AT, ENTRY_AT, WINDOW_END_AT, WINDOW_START_AT};

use crate::entry::decode_branch;

/// The little-endian `LDR PC, [PC, #0x18]` of a vector.
const LDR_PC_PC_18: u32 = 0xE59F_F018;

/// A little-endian header's facts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// The enciphered window `[start, end)`.
    pub window: Option<[u32; 2]>,
    /// The entry word.
    pub entry: Option<u32>,
    /// The inclusive last byte of the MCU software's first code region.
    pub end: Option<u32>,
    /// The C-DSP program's range: its first byte and its last word's address.
    pub cdsp: Option<[u32; 2]>,
    /// Whether the reset vector is a zero word (an on-chip boot stage enters elsewhere).
    pub reset_zero: Option<bool>,
    /// The eight exception handlers' targets, in vector order (`0` where a vector has none); empty when none has one.
    pub handlers: Vec<u32>,
}

/// The header facts of the decrypted little-endian image `b` (linked at 0).
#[must_use]
pub fn parse(b: &[u8]) -> Header {
    let len = u32::try_from(b.len()).unwrap_or(u32::MAX);
    let mut h = Header::default();
    if let (Some(a), Some(z)) = (le_u32(b, WINDOW_START_AT), le_u32(b, WINDOW_END_AT))
        && a < z
        && z <= 0x1000_0000
    {
        h.window = Some([a, z]);
    }
    h.entry = le_u32(b, ENTRY_AT).filter(|e| *e != 0 && *e < len);
    h.end = le_u32(b, END_POINTER_AT).filter(|e| *e != u32::MAX && *e < len);
    if let (Some(lo), Some(hi)) = (le_u32(b, CDSP_START_AT), le_u32(b, CDSP_LAST_AT))
        && lo != 0
        && hi > lo
    {
        h.cdsp = Some([lo, hi]);
    }
    let Some(reset) = le_u32(b, 0) else {
        return h;
    };
    h.reset_zero = Some(reset == 0);
    for i in 0..8usize {
        let at = i.saturating_mul(4);
        let word = le_u32(b, at).unwrap_or(0);
        let target = if word == LDR_PC_PC_18 {
            le_u32(b, at.saturating_add(0x20)).unwrap_or(0)
        } else {
            decode_branch(word, u32::try_from(at).unwrap_or(0).saturating_add(8)).unwrap_or(0)
        };
        h.handlers.push(target);
    }
    if h.handlers.iter().all(|t| *t == 0) {
        h.handlers.clear();
    }
    h
}

/// Whether `b` carries a little-endian header's two marks, in either state of the image (`ngfxe_fw_core::tiku::marked`):
/// for a reader that tells these images from DCT-4's through this crate alone.
#[must_use]
pub fn marked(b: &[u8]) -> bool {
    ngfxe_fw_core::tiku::marked(b)
}
