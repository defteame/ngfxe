// SPDX-License-Identifier: MPL-2.0

//! Instruction-form counts that tell the architecture level an image was built for.
//!
//! ARMv5T added `BLX` (both instruction sets) and `CLZ`; a build for an ARMv4T core (the ARM7TDMI, TI's TI925T) holds
//! none, and reaches Thumb from ARM through `BX`. So the counts of these forms over an image's code say which level
//! its compiler was told: thousands of Thumb `BL` pairs beside a noise-level count of `BLX` is an ARMv4T build
//! \[C:fw for the counts; the level is `[D]`\].
//!
//! | Form | Encoding |
//! |---|---|
//! | Thumb `BL` pair | a halfword `11110…` followed by `11111…` |
//! | Thumb `BLX` pair | a halfword `11110…` followed by `11101…0` |
//! | ARM `BX Rm` | `cond 0001 0010 1111 1111 1111 0001 Rm` |
//! | ARM `BLX Rm` | `cond 0001 0010 1111 1111 1111 0011 Rm` |
//! | ARM `CLZ` | `cond 0001 0110 1111 Rd 1111 0001 Rm` |
//!
//! Halfwords are read at every even offset and words at every fourth, over the code ranges; a pair or a word that is
//! data counts too, which is why the level is read from the ratio and never from one site.

use core::ops::Range;

use ngfxe_fw_kb::census::ArchLevel;

use super::Words;
use crate::record::ArchCounts;

/// The counts over the code `ranges` of `w`.
#[must_use]
pub fn count(w: &Words<'_>, ranges: &[Range<usize>]) -> ArchCounts {
    let mut c = ArchCounts::default();
    for r in ranges {
        let mut at = r.start.saturating_add(1) & !1;
        let mut prev: Option<u16> = None;
        while at.saturating_add(2) <= r.end {
            let h = w.u16(at).unwrap_or(0);
            if let Some(p) = prev
                && p & 0xF800 == 0xF000
            {
                if h & 0xF800 == 0xF800 {
                    c.thumb_bl = c.thumb_bl.saturating_add(1);
                } else if h & 0xF801 == 0xE800 {
                    c.thumb_blx = c.thumb_blx.saturating_add(1);
                }
            }
            prev = Some(h);
            at = at.saturating_add(2);
        }
        let mut at = r.start.saturating_add(3) & !3;
        while at.saturating_add(4) <= r.end {
            let x = w.u32(at).unwrap_or(0);
            if x >> 28 != 0xF {
                match x & 0x0FFF_FFF0 {
                    0x012F_FF10 => c.arm_bx = c.arm_bx.saturating_add(1),
                    0x012F_FF30 => c.arm_blx = c.arm_blx.saturating_add(1),
                    _ => {}
                }
                if x & 0x0FFF_0FF0 == 0x016F_0F10 {
                    c.arm_clz = c.arm_clz.saturating_add(1);
                }
            }
            at = at.saturating_add(4);
        }
    }
    c
}

/// The level the counts imply, as the kb's census word the roll-up writes: [`ArchLevel::V5t`] when `BLX` or `CLZ` are
/// real uses (at least 16 sites and a two-hundredth of the `BL` pairs), [`ArchLevel::V4t`] when the image holds Thumb
/// or interworking code without them, [`ArchLevel::V4`] when it holds neither. `[D]`.
#[must_use]
pub fn level(c: &ArchCounts) -> ArchLevel {
    let v5 = c.thumb_blx.saturating_add(c.arm_blx).saturating_add(c.arm_clz);
    if v5 >= 16 && u64::from(v5).saturating_mul(200) >= u64::from(c.thumb_bl) {
        ArchLevel::V5t
    } else if c.thumb_bl >= 16 || c.arm_bx >= 4 {
        ArchLevel::V4t
    } else {
        ArchLevel::V4
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_bytes::endian::{Order, Words};
    use ngfxe_fw_kb::census::ArchLevel;

    use super::{count, level};

    #[test]
    fn the_forms_are_counted_in_both_byte_orders() {
        for be in [false, true] {
            let mut b = Vec::new();
            let h = |b: &mut Vec<u8>, v: u16| b.extend(if be { v.to_be_bytes() } else { v.to_le_bytes() });
            let x = |b: &mut Vec<u8>, v: u32| b.extend(if be { v.to_be_bytes() } else { v.to_le_bytes() });
            for _ in 0..20 {
                h(&mut b, 0xF012);
                h(&mut b, 0xF934); // BL
            }
            h(&mut b, 0xF012);
            h(&mut b, 0xE934); // BLX
            h(&mut b, 0xB500);
            h(&mut b, 0xBD00);
            x(&mut b, 0xE12F_FF1E); // BX lr
            x(&mut b, 0xE12F_FF33); // BLX r3
            x(&mut b, 0xE16F_0F11); // CLZ r0, r1
            x(&mut b, 0xF16F_0F11); // the never condition: not an instruction
            let c = count(
                &Words::new(&b, if be { Order::Big } else { Order::Little }),
                &[0..b.len()],
            );
            assert_eq!(
                (c.thumb_bl, c.thumb_blx, c.arm_bx, c.arm_blx, c.arm_clz),
                (20, 1, 1, 1, 1),
                "be {be}"
            );
            assert_eq!(
                level(&c),
                ArchLevel::V4t,
                "three v5 sites beside twenty BL pairs are noise"
            );
        }
    }

    #[test]
    fn the_level_follows_the_ratio() {
        use crate::record::ArchCounts;
        let c = |thumb_bl, thumb_blx, arm_bx| ArchCounts {
            thumb_bl,
            thumb_blx,
            arm_bx,
            ..ArchCounts::default()
        };
        assert_eq!(level(&c(255_208, 60, 900)), ArchLevel::V4t);
        assert_eq!(level(&c(40_000, 9_000, 10)), ArchLevel::V5t);
        assert_eq!(level(&c(3, 0, 0)), ArchLevel::V4);
    }
}
