// SPDX-License-Identifier: MPL-2.0

//! The TIKU (DCT-4.5) MCU header's layout: where its marks and its fields lie in an image's first `0x200` bytes, at
//! flash address 0 (little-endian; DCT-4's header rearranged), one definition for the cipher, which reads the window,
//! the stored checksum and the end pointer (`ngfxe-fw-crypt`'s `tiku`, where the header was measured) and the entry
//! (its ladder's `EntryArm` step), and for the image facts, which read every field (`ngfxe-fw-mcu`'s `tiku::header`).
//! What a field's value must be to count is each reader's own rule; the places are these.
//!
//! | Field | Where | Evidence |
//! |---|---|---|
//! | the marks ([`marked`]) | `+0x100` `7E AD 1B B6`, `+0x128` `KaeP` | DCT-4's header marks word-swapped \[C:fw\] |
//! | the stored checksum (`u16le`) | `+0x170` | Nokia's sum from the window's start, 72 of 72 TIKU images \[C\] |
//! | the enciphered window `[start, end)` | `+0x174`, `+0x178` | the cipher's own bounds \[C:fw\] |
//! | the C-DSP program's range: its first byte and its last word | `+0x190`, `+0x194` | named on the 6230's builds from 04.43 on, zero before \[C:fw\] |
//! | the entry word | `+0x1E0` | `0x200` on the 6230 and 6230i, where an on-chip boot stage enters \[C:fw\] |
//! | the end pointer: the inclusive last MCU byte | `+0x1FC`, all ones on the WCDMA builds | the first code region's end on the 6230's builds \[C:fw\] |

/// The header's magic: DCT-4's `AD 7E B6 1B`, word-swapped \[C:fw\].
pub const MAGIC: [u8; 4] = [0x7E, 0xAD, 0x1B, 0xB6];
/// Where [`MAGIC`] is.
pub const MAGIC_AT: usize = 0x100;
/// `KaeP`: DCT-4's `PeaK`, word-swapped, on every TIKU image and on no WD2 core \[C:fw\].
pub const MARK: [u8; 4] = *b"KaeP";
/// Where [`MARK`] is.
pub const MARK_AT: usize = 0x128;
/// The stored checksum (`u16le`; the word's high half `0`, all ones on a WD2 core: none stored).
pub const STORED_SUM_AT: usize = 0x170;
/// The window's first byte (`u32le`).
pub const WINDOW_START_AT: usize = 0x174;
/// One past the window's last byte (`u32le`).
pub const WINDOW_END_AT: usize = 0x178;
/// The C-DSP program's first byte (`u32le`).
pub const CDSP_START_AT: usize = 0x190;
/// The C-DSP program's last word (`u32le`).
pub const CDSP_LAST_AT: usize = 0x194;
/// The entry word (`u32le`).
pub const ENTRY_AT: usize = 0x1E0;
/// The end pointer, the inclusive last MCU byte (`u32le`; `FFFFFFFF` when absent).
pub const END_POINTER_AT: usize = 0x1FC;

/// Whether the image `b` carries a TIKU header's two marks, [`MAGIC`] and [`MARK`] (plaintext in either state, so an
/// enciphered image carries them too).
#[must_use]
pub fn marked(b: &[u8]) -> bool {
    b.get(MAGIC_AT..MAGIC_AT.saturating_add(4)) == Some(&MAGIC[..])
        && b.get(MARK_AT..MARK_AT.saturating_add(4)) == Some(&MARK[..])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both marks at their offsets, or the image is not marked.
    #[test]
    fn the_marks_are_read_at_their_offsets() {
        let mut b = alloc::vec![0u8; 0x200];
        assert!(!marked(&b));
        b[MAGIC_AT..MAGIC_AT + 4].copy_from_slice(&MAGIC);
        assert!(!marked(&b));
        b[MARK_AT..MARK_AT + 4].copy_from_slice(&MARK);
        assert!(marked(&b));
        assert!(!marked(&b[..MARK_AT + 2]));
    }
}
