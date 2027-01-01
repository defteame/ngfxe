// SPDX-License-Identifier: MPL-2.0

//! The DCT-4 MCU header at the flash base: the fields a reader keys on, read at their fixed offsets. The header below
//! `+0x84` is plaintext; encryption starts at `+0x84`, whose plaintext is the four-fold `FFFF` anchor.
//!
//! | offset | field |
//! |---|---|
//! | `+0x00` | magic (`AD 7E B6 1A`, `…1B` on 2007–08 u3 builds) |
//! | `+0x24` | `F81F` |
//! | `+0x26` | the stored MCU checksum ([`crate::checksum`]) |
//! | `+0x28` | `PeaK` |
//! | `+0x2C..+0x64` | per-unit data (FAID, the PM-208 mirror), never in any `.fls` ([`HOLE_OFFSET`]) |
//! | `+0x6C`, `+0x74`, `+0x78` | FCHK value, count, start (algorithm unknown) |
//! | `+0x84..+0x8C` | the anchor: `FF` × 8 in plaintext |
//! | `+0x8C`, `+0x90` | unencrypted range 1: the PPM window base on plaintext-PPM builds (six values over 30 images) |
//! | `+0x94`, `+0x98` | unencrypted range 2 |
//! | `+0x9C` | `FFFFFFFF` |
//! | `+0xFC` | the inclusive last MCU byte ([`crate::span`]); `0x0299C6B2` or `FFFFFFFF` on 17/100 builds, zero on the Series 30 builds before 5.60 |
//! | `+0x100` | the entry `B` ([`crate::entry`]) |

use ngfxe_bytes::endian::{be_u16, be_u32, bytes_at};

/// The per-unit hole's offset from the base: FAID 14 B, the PM-208 mirror 40 B, 2 B unused \[C\].
pub const HOLE_OFFSET: u32 = 0x2C;
/// The hole's length.
pub const HOLE_LEN: u32 = 0x38;
/// The FAID's length, at the hole's start.
pub const FAID_LEN: u32 = 14;
/// The PM-208 mirror's offset from the base, after the FAID.
pub const PM208_OFFSET: u32 = 0x3A;
/// The PM-208 mirror's length.
pub const PM208_LEN: u32 = 40;

/// The header fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct McuHeader {
    /// `+0x00`.
    pub magic: [u8; 4],
    /// `+0x24` (`0xF81F`).
    pub f81f: u16,
    /// `+0x26`: the stored checksum.
    pub stored_checksum: u16,
    /// `+0x28` (`PeaK`).
    pub peak: [u8; 4],
    /// `+0x6C`: FCHK value.
    pub fchk: u32,
    /// `+0x74`: FCHK count.
    pub fchk_count: u32,
    /// `+0x78`: FCHK start.
    pub fchk_start: u32,
    /// `+0x84..+0x8C`: the plaintext anchor.
    pub anchor: [u8; 8],
    /// `+0x8C`, `+0x90`: unencrypted range 1.
    pub range1: (u32, u32),
    /// `+0x94`, `+0x98`: unencrypted range 2.
    pub range2: (u32, u32),
    /// `+0x9C`.
    pub anchor2: u32,
    /// `+0xFC`: the inclusive last MCU byte.
    pub end_pointer: u32,
    /// `+0x100`: the entry word.
    pub entry_word: u32,
}

impl McuHeader {
    /// The bytes an image must hold for the header to be read.
    pub const LEN: usize = 0x104;

    /// Reads the header at the start of `image`; `None` when the image is shorter than [`McuHeader::LEN`].
    #[must_use]
    pub fn parse(image: &[u8]) -> Option<McuHeader> {
        Some(McuHeader {
            magic: bytes_at(image, 0x00)?,
            f81f: be_u16(image, 0x24)?,
            stored_checksum: be_u16(image, 0x26)?,
            peak: bytes_at(image, 0x28)?,
            fchk: be_u32(image, 0x6C)?,
            fchk_count: be_u32(image, 0x74)?,
            fchk_start: be_u32(image, 0x78)?,
            anchor: bytes_at(image, 0x84)?,
            range1: (be_u32(image, 0x8C)?, be_u32(image, 0x90)?),
            range2: (be_u32(image, 0x94)?, be_u32(image, 0x98)?),
            anchor2: be_u32(image, 0x9C)?,
            end_pointer: be_u32(image, 0xFC)?,
            entry_word: be_u32(image, 0x100)?,
        })
    }

    /// Header `+0x8C`: the PPM window base on plaintext-PPM builds (the first flash DECL of the scatter table in
    /// 30/30); on S30/lite builds it is `FFFFFFFF` or a PMM-sized window and the PPM follows the MCU tail instead.
    #[must_use]
    pub const fn ppm_base(&self) -> u32 {
        self.range1.0
    }

    /// Whether the phone reads flash address `at` in the clear: it lies in unencrypted range 1 (`+0x8C`, `+0x90`). An
    /// end of `…FFFF` is the range's last byte, any other end is one past it; a start of `FFFFFFFF` is no range. What
    /// lies outside it, a data file too, is enciphered as the image is (6,336 of 6,336 data files of 93 products).
    #[must_use]
    pub const fn reads_clear(&self, at: u32) -> bool {
        let (start, end) = self.range1;
        let before_end = if end & 0xFFFF == 0xFFFF { at <= end } else { at < end };
        start != 0xFFFF_FFFF && start <= at && before_end
    }

    /// Whether `+0x28` reads `PeaK`.
    #[must_use]
    pub fn has_peak(&self) -> bool {
        &self.peak == b"PeaK"
    }

    /// Whether the plaintext anchor at `+0x84` reads `FF` × 8 (a decrypted image; the key recovery's crib).
    #[must_use]
    pub fn anchor_is_plain(&self) -> bool {
        self.anchor == [0xFF; 8]
    }

    /// Whether the entry word at `+0x100` is an always-condition ARM `B`, which ciphertext's is not.
    #[must_use]
    pub const fn entry_is_branch(&self) -> bool {
        ngfxe_isa_arm::b_always_target(self.entry_word, 0).is_some()
    }

    /// Whether the header reads as a decrypted DCT-4 MCU image's (the die checks' plaintext guard): `PeaK` at `+0x28`,
    /// a `B` at `+0x100`, the `FFFF` anchors at `+0x84`.
    #[must_use]
    pub fn is_plaintext(&self) -> bool {
        self.has_peak() && self.entry_is_branch() && self.anchor_is_plain()
    }

    /// Whether the end pointer addresses the last byte of an image of `len` bytes loaded at `base` (the end
    /// pointer is valid only then; 83/100 builds).
    #[must_use]
    pub fn end_pointer_is_last_byte(&self, base: u32, len: u32) -> bool {
        len.checked_sub(1).and_then(|last| base.checked_add(last)) == Some(self.end_pointer)
    }
}
