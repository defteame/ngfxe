// SPDX-License-Identifier: MPL-2.0

//! The emulator's named folds (`docs/formats/hash-folds.md`), each exactly as specified there. The golden files
//! pin their values, so a fold here is a wire format, not an implementation detail.

use crate::fnv::{FNV1A32_OFFSET, FNV1A32_PRIME, FNV1A64_OFFSET, fnv1a64, fnv1a64_byte, fnv1a64_u32_be};

/// The boot-guard fold: FNV-1a-64 over the executed instruction's `pc`, `r0`–`r15` (sixteen words, `r15` as the core
/// holds it) and CPSR, each word most-significant byte first (`docs/formats/hash-folds.md#the-boot-guard-fold`;
/// `boot-guard.json`, `--fold-at`).
#[inline]
#[must_use]
pub fn boot_guard(pc: u32, gprs: &[u32; 16], cpsr: u32) -> u64 {
    let mut h = fnv1a64_u32_be(FNV1A64_OFFSET, pc);
    for &r in gprs {
        h = fnv1a64_u32_be(h, r);
    }
    fnv1a64_u32_be(h, cpsr)
}

/// The LST1 `S` record's fold of `r0`–`r14` and `CPSR & 0xF00000FF` (`docs/formats/hash-folds.md#the-lst1-step-fold`):
/// 32-bit, word-wise, multiply then XOR (`h = h * 0x01000193 ^ w`) from `0x811C9DC5`. It is called FNV-1a-32, but the
/// traces are written with the FNV-1 order over whole words. `cpsr` is the full register; the mask is part of the fold.
#[inline]
#[must_use]
pub fn lst1(r0_r14: &[u32; 15], cpsr: u32) -> u32 {
    let mut h = FNV1A32_OFFSET;
    for &r in r0_r14 {
        h = h.wrapping_mul(FNV1A32_PRIME) ^ r;
    }
    h.wrapping_mul(FNV1A32_PRIME) ^ (cpsr & 0xF000_00FF)
}

/// One MMIO record into the boot-order trace fold: the address and the value big-endian, then the size byte and the
/// direction byte (1 = write), FNV-1a-64 (`docs/formats/hash-folds.md#the-boot-order-trace-fold`;
/// `boot-order-trace-fold.json`). The fold starts at [`FNV1A64_OFFSET`] and takes a DR4T trace's MMIO records in trace
/// order, up to and including the last matched boot-order expectation. The checker picks the records and the window;
/// this is the arithmetic.
#[inline]
#[must_use]
pub fn boot_order_record(h: u64, addr: u32, value: u32, size: u8, write: bool) -> u64 {
    let h = fnv1a64(h, &addr.to_be_bytes());
    let h = fnv1a64(h, &value.to_be_bytes());
    fnv1a64_byte(fnv1a64_byte(h, size), u8::from(write))
}

/// The screen hash of a scenario checkpoint: FNV-1a-64 over the RGB888 bytes of the region `x, y, w, h` of a frame
/// `cols` pixels wide, row by row (`docs/formats/hash-folds.md#the-screen-hash`).
///
/// The row loop runs while `r < (u16)(y + h)`, so a region whose `y + h` wraps past `u16::MAX` hashes no row and
/// answers the offset basis (kept). A region whose bytes lie outside `rgb` answers `None`.
#[must_use]
pub fn screen_hash(rgb: &[u8], cols: u16, x: u16, y: u16, w: u16, h: u16) -> Option<u64> {
    let mut v = FNV1A64_OFFSET;
    let end = y.wrapping_add(h);
    let row_len = usize::from(w).checked_mul(3)?;
    for r in y..end {
        let start = usize::from(r)
            .checked_mul(usize::from(cols))?
            .checked_add(usize::from(x))?
            .checked_mul(3)?;
        let row = rgb.get(start..start.checked_add(row_len)?)?;
        v = fnv1a64(v, row);
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lst1_masks_cpsr_bits_8_to_27() {
        let r = [0u32; 15];
        assert_eq!(lst1(&r, 0x6000_00D3), lst1(&r, 0x6FFF_FFD3));
        assert_ne!(lst1(&r, 0x6000_00D3), lst1(&r, 0x7000_00D3));
    }

    #[test]
    fn screen_hash_refuses_a_region_outside_the_frame() {
        let rgb = [0u8; 4 * 3 * 3];
        assert!(screen_hash(&rgb, 4, 0, 0, 4, 3).is_some());
        assert_eq!(
            screen_hash(&rgb, 4, 1, 0, 4, 3),
            None,
            "the last row runs past the frame"
        );
        assert_eq!(screen_hash(&rgb, 4, 0, 0, 4, 4), None);
        assert_eq!(
            screen_hash(&rgb, 4, 0, u16::MAX, 1, 2),
            Some(FNV1A64_OFFSET),
            "the wrapped row bound"
        );
    }
}
