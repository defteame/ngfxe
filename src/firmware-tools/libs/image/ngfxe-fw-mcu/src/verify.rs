// SPDX-License-Identifier: MPL-2.0

//! The image facts a decrypt's verification ladder asks for, answered from a decrypted DCT-4 MCU image as the
//! foundation's verdicts (`ngfxe_fw_core::Verdict`). The crypt crate cannot call these itself (it may not depend on the
//! image facts); the caller gives each of the ladder's steps, the knowledge base's `Oracle`, the fact it names.
//!
//! | oracle | verdict |
//! |---|---|
//! | end pointer | `Pass` when `BE32(+0xFC)` addresses the image's last byte (83/100 builds); `NotApplicable` for the two absent forms, the constant `0x0299C6B2` (13/100) and `FFFFFFFF` (4/100); `Fail` for any other value (the field lies above the crypt start, so a wrong key scrambles it) |
//! | MCU checksum | the closed-interval sum ([`crate::checksum`]): `Pass` on a match; `NotApplicable` for a stored `FFFF` (never programmed, two 2002 builds); `Fail` on a mismatch or an image whose entry word is not a branch |
//! | banner | the identity block ([`crate::ident`]) over the MCU span: `Pass` when one is found; `Unverifiable` otherwise (a grammar that does not know a build's banner proves nothing either way) |

use ngfxe_fw_core::Verdict;

use crate::checksum::{ChecksumVerdict, mcu_checksum};
use crate::header::McuHeader;
use crate::ident::identify;
use crate::span::mcu_span;

/// The two values `+0xFC` holds on builds without an end pointer.
pub const END_POINTER_ABSENT: [u32; 2] = [0x0299_C6B2, 0xFFFF_FFFF];

/// The end-pointer verdict of the decrypted image `image` whose offset 0 lies at `base`.
#[must_use]
pub fn end_pointer(image: &[u8], base: u32) -> Verdict {
    let Some(h) = McuHeader::parse(image) else {
        return Verdict::Fail;
    };
    let len = u32::try_from(image.len()).unwrap_or(u32::MAX);
    if h.end_pointer_is_last_byte(base, len) {
        Verdict::Pass
    } else if END_POINTER_ABSENT.contains(&h.end_pointer) {
        Verdict::NotApplicable
    } else {
        Verdict::Fail
    }
}

/// The MCU-checksum verdict of the decrypted image `image` whose offset 0 lies at `base`.
#[must_use]
pub fn checksum(image: &[u8], base: u32) -> Verdict {
    match mcu_checksum(image, base).map(|c| c.verdict) {
        Ok(ChecksumVerdict::Match) => Verdict::Pass,
        Ok(ChecksumVerdict::NotProgrammed) => Verdict::NotApplicable,
        Ok(ChecksumVerdict::Mismatch) | Err(_) => Verdict::Fail,
    }
}

/// The banner verdict of the decrypted image `image` whose offset 0 lies at `base` (read over its MCU span).
#[must_use]
pub fn banner(image: &[u8], base: u32) -> Verdict {
    match identify(mcu_span(image, base).slice(image), base) {
        Ok(_) => Verdict::Pass,
        Err(_) => Verdict::Unverifiable,
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use ngfxe_fw_core::Verdict;

    use super::{banner, checksum, end_pointer};

    const BASE: u32 = 0x0100_0000;

    fn image(end: u32, stored: u16) -> vec::Vec<u8> {
        let mut img = vec![0u8; 0x200];
        img[..4].copy_from_slice(&[0xAD, 0x7E, 0xB6, 0x1A]);
        img[0x24..0x26].copy_from_slice(&[0xF8, 0x1F]);
        img[0x28..0x2C].copy_from_slice(b"PeaK");
        img[0xFC..0x100].copy_from_slice(&end.to_be_bytes());
        img[0x100..0x104].copy_from_slice(&0xEA00_0000u32.to_be_bytes());
        img[0x26..0x28].copy_from_slice(&stored.to_be_bytes());
        img
    }

    #[test]
    fn end_pointer_answers() {
        assert_eq!(end_pointer(&image(BASE + 0x1FF, 0), BASE), Verdict::Pass);
        assert_eq!(end_pointer(&image(0x0299_C6B2, 0), BASE), Verdict::NotApplicable);
        assert_eq!(end_pointer(&image(0xFFFF_FFFF, 0), BASE), Verdict::NotApplicable);
        assert_eq!(end_pointer(&image(0x1234_5678, 0), BASE), Verdict::Fail);
        assert_eq!(end_pointer(&[0u8; 16], BASE), Verdict::Fail);
    }

    #[test]
    fn checksum_answers() {
        // the entry word is summed from 0x100: 0xEA00 + 0x0000 over the closed interval
        assert_eq!(checksum(&image(BASE + 0x1FF, 0xEA00), BASE), Verdict::Pass);
        assert_eq!(checksum(&image(BASE + 0x1FF, 0xFFFF), BASE), Verdict::NotApplicable);
        assert_eq!(checksum(&image(BASE + 0x1FF, 0x1234), BASE), Verdict::Fail);
        let mut cipher = image(BASE + 0x1FF, 0xEA00);
        cipher[0x100] = 0x12;
        assert_eq!(checksum(&cipher, BASE), Verdict::Fail, "not decrypted");
        assert_eq!(banner(&image(BASE + 0x1FF, 0), BASE), Verdict::Unverifiable);
    }
}
