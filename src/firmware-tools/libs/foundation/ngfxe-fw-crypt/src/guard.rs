// SPDX-License-Identifier: MPL-2.0

//! The plaintext guard: no cipher ever runs over bytes that already look like plaintext (prior tools destroyed every
//! plaintext PPM they were given). It inspects only bytes the cipher would transform:
//!
//! - a DCT-4 MCU image is refused only when both hold: the raw bytes at `+0x84..+0x8C` read `FF` × 8 (the key
//!   anchor is plaintext), and the word at `+0x100` is an always-condition ARM `B` whose target
//!   `flash_base + 0x108 + (sign_extend24(w) << 2)` lies inside the image. The header below `+0x84` (magic, `F8 1F`,
//!   `PeaK`) is plaintext in both states and never a guard input; the `0xEA` byte alone would refuse about 1/256 of
//!   genuine ciphertexts;
//! - a TIKU MCU image or a WD2 ISA window is refused when its window already reads as plaintext: a TIKU window's
//!   raw halfwords sum to the stored checksum at `+0x170` (ciphertext does by chance once in 65,536), or at least 1 %
//!   of the raw halfwords read `0x0000`. The cipher maps a constant plaintext to address-dependent ciphertext, so
//!   ciphertext never concentrates on one value, while plaintext images hold 3–6 % zero halfwords (72 TIKU images, 96
//!   WD2 windows).
//!
//! A refusal is `Rejected{guard: PlaintextGuard}` with `CRY0002`. The tests and the corpus trial refuse every decrypted
//! sibling and none of the ciphertexts.

use core::ops::Range;

use ngfxe_bytes::endian::be_u32;
use ngfxe_isa_arm::b_always_target;

use crate::tiku;

/// Why the guard refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Plaintext {
    /// An MCU image whose anchor and entry branch are already plaintext.
    McuImage,
    /// A TIKU/WD2 cipher window that already reads as plaintext.
    TikuWindow,
}

impl Plaintext {
    /// A public description.
    #[must_use]
    pub const fn what(self) -> &'static str {
        match self {
            Plaintext::McuImage => "the MCU's key anchor and entry branch already read as plaintext",
            Plaintext::TikuWindow => "the TIKU/WD2 cipher window already reads as plaintext",
        }
    }
}

/// The MCU rule over an image's first bytes (`head` holds at least `0x104` of them) of an image of `len` bytes at
/// `flash_base`.
#[must_use]
pub fn mcu(head: &[u8], flash_base: u32, len: u64) -> Option<Plaintext> {
    let anchor_plain = head.get(0x84..0x8C).is_some_and(|a| a.iter().all(|&b| b == 0xFF));
    let entry_inside = be_u32(head, 0x100).is_some_and(|w| {
        let Some(target) = b_always_target(w, flash_base.wrapping_add(0x108)) else {
            return false;
        };
        let end = u64::from(flash_base).saturating_add(len);
        u64::from(target) >= u64::from(flash_base) && u64::from(target) < end
    });
    (anchor_plain && entry_inside).then_some(Plaintext::McuImage)
}

/// The share of `0x0000` halfwords above which a window is plaintext: 1 in 100 (ciphertext: about 1 in 65,536).
const ZERO_SHARE: u64 = 100;

/// The TIKU/WD2 rule over a whole image (`bytes` at flash address 0; `holes` its never-written ranges) whose cipher
/// window is `window` (offsets): the raw window already sums to a stored checksum (TIKU), or holds a plaintext's share
/// of `0x0000` halfwords.
#[must_use]
pub fn tiku_window(bytes: &[u8], holes: &[Range<u64>], window: &Range<u64>) -> Option<Plaintext> {
    let head = bytes.get(..0x200)?;
    if let (Some(w), Some(s)) = (tiku::Window::parse(head), tiku::StoredSum::parse(head))
        && let Some(r) = s.range(&w, bytes.len() as u64)
        && tiku::sum16(bytes, r, holes) == s.stored
    {
        return Some(Plaintext::TikuWindow);
    }
    let (mut zeros, mut n) = (0u64, 0u64);
    let mut off = window.start;
    while off.saturating_add(1) < window.end {
        let in_hole = holes.iter().any(|h| h.start < off.saturating_add(2) && off < h.end);
        if !in_hole {
            n = n.saturating_add(1);
            let v = usize::try_from(off).ok().and_then(|o| bytes.get(o..o.checked_add(2)?));
            if v == Some(&[0, 0][..]) {
                zeros = zeros.saturating_add(1);
            }
        }
        off = off.saturating_add(2);
    }
    (n >= 4096 && zeros.saturating_mul(ZERO_SHARE) >= n).then_some(Plaintext::TikuWindow)
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::{Plaintext, mcu};

    fn mcu_head(anchor: u8, entry: u32) -> vec::Vec<u8> {
        let mut h = vec![0x11u8; 0x104];
        h[0x84..0x8C].fill(anchor);
        h[0x100..0x104].copy_from_slice(&entry.to_be_bytes());
        h
    }

    #[test]
    fn the_mcu_rule_needs_both_conditions() {
        let base = 0x0100_0000;
        // B to 0x01090000: EA + (0x01090000 - 0x01000108) / 4
        let b = 0xEA00_0000 | ((0x0109_0000u32 - 0x0100_0108) >> 2);
        assert_eq!(mcu(&mcu_head(0xFF, b), base, 0x0070_0000), Some(Plaintext::McuImage));
        assert_eq!(
            mcu(&mcu_head(0x12, b), base, 0x0070_0000),
            None,
            "the anchor is ciphertext"
        );
        assert_eq!(mcu(&mcu_head(0xFF, 0x1234_5678), base, 0x0070_0000), None, "no branch");
        assert_eq!(
            mcu(&mcu_head(0xFF, b), base, 0x0008_0000),
            None,
            "a target outside the image"
        );
        let back = 0xEAFF_FFB0; // -0x50 words: to base - 0x38, before the image
        assert_eq!(mcu(&mcu_head(0xFF, back), base, 0x0070_0000), None);
        let itself = 0xEAFF_FFFE; // `B .` at +0x100: inside
        assert_eq!(
            mcu(&mcu_head(0xFF, itself), base, 0x0070_0000),
            Some(Plaintext::McuImage)
        );
        assert_eq!(mcu(&[0xFF; 0x20], base, 0x100), None, "too short to judge");
    }
}
