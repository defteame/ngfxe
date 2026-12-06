// SPDX-License-Identifier: MPL-2.0

//! The static device-address census: which hardware addresses an image's code loads.
//!
//! Compiled ARM and Thumb code reaches a register block through its base address, loaded from a literal pool by a
//! PC-relative `LDR`. Counting those loads by the address they fetch shows which blocks of the SoC the build's MCU
//! software touches, and how much; the blocks the region table declares but the code never loads are another agent's
//! (the DSP's) \[C:fw for the sites; a site is code that names the address, not a count of accesses\].
//!
//! The rule: in the code ranges, every always-or-conditional ARM `LDR Rd, [PC, #±imm12]` at a word boundary and
//! every Thumb `LDR Rd, [PC, #imm8·4]` at a halfword boundary; the literal it addresses is read, and counted when it
//! lies in one of the platform's device windows ([`windows`]: a range and, where the hardware's addresses are sparse,
//! the alignment its addresses have). Sites are summed per 256-byte bucket; buckets with
//! fewer than [`MIN_SITES`] sites are dropped (a data word decoded as a load), and at most [`MAX_BUCKETS`] are kept,
//! the busiest first, then sorted by address.
//!
//! What it misses: bases a build computes (a shift, an index) or keeps in a structure, and blocks reached only through
//! such a base. An absent bucket is not an unused block.

use core::ops::Range;
use std::collections::BTreeMap;

use ngfxe_fw_mcu::thumb;
use ngfxe_isa_arm::is_arm_ldr_literal;

use super::Words;
use crate::record::{MmioBucket, Platform};

/// The sites a bucket needs.
pub const MIN_SITES: u32 = 2;
/// The most buckets kept.
pub const MAX_BUCKETS: usize = 384;

/// A device window: the addresses of `range` that are multiples of `align`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The addresses.
    pub range: Range<u32>,
    /// The alignment a device address in it has (1: any).
    pub align: u32,
}

impl Window {
    /// Whether `v` is a device address of the window.
    #[must_use]
    pub fn holds(&self, v: u32) -> bool {
        self.range.contains(&v) && v.is_multiple_of(self.align.max(1))
    }
}

const fn window(start: u32, end: u32, align: u32) -> Window {
    Window {
        range: start..end,
        align,
    }
}

/// The DCT-4 line's (the UPP dies'): the trace window's ports, 64 KiB apart from `0x04000000`; the API RAM at
/// `0x05000000` and its second page at `0x05100000`; the register blocks from `0x06000000` (`ngfxe-ip-upp`'s bases,
/// and the images' own region tables) \[C:fw\]. Between them lie only numbers that look like addresses.
const DCT4: &[Window] = &[
    window(0x0400_0000, 0x0500_0000, 0x1_0000),
    window(0x0500_0000, 0x0500_2000, 1),
    window(0x0510_0000, 0x0510_1000, 1),
    window(0x0600_0000, 0x0620_0000, 1),
];
/// TIKU's: the memory controller's page, the on-chip ROM's page (its callable services) and the range from the API RAM
/// up; the on-chip RAM and the DSP memory windows between them are memory, not devices \[C:fw\].
const TIKU: &[Window] = &[
    window(0x0800_0000, 0x0800_1000, 1),
    window(0x0C00_0000, 0x0C00_1000, 1),
    window(0x0C20_0000, 0x0C44_0000, 1),
];
/// WD2's: the memory controller's page; from the API RAM at `0x0C100000` up (the internal RAM below it is memory); and
/// the kernel's device mapping of the same range from `0x58100000` \[C:fw\].
const WD2: &[Window] = &[
    window(0x0800_0000, 0x0800_1000, 1),
    window(0x0C10_0000, 0x0E00_0000, 1),
    window(0x5810_0000, 0x5E00_0000, 1),
];

/// The device windows of a platform: where its register blocks, API RAM and trace ports lie.
#[must_use]
pub fn windows(p: Platform) -> &'static [Window] {
    match p {
        Platform::Dct4 => DCT4,
        Platform::Tiku => TIKU,
        Platform::Wd2 => WD2,
        _ => &[],
    }
}

/// The sites over the code `ranges` of `w` that load an address in the device `windows`, counted by bucket.
#[must_use]
pub fn count(w: &Words<'_>, ranges: &[Range<usize>], windows: &[Window]) -> Vec<MmioBucket> {
    if windows.is_empty() {
        return Vec::new();
    }
    let mut buckets: BTreeMap<u32, u32> = BTreeMap::new();
    let mut note = |lit: Option<usize>| {
        if let Some(v) = lit.filter(|l| l & 3 == 0).and_then(|l| w.u32(l))
            && windows.iter().any(|r| r.holds(v))
        {
            let n = buckets.entry(v & !0xFF).or_insert(0);
            *n = n.saturating_add(1);
        }
    };
    for r in ranges {
        let mut at = r.start.saturating_add(3) & !3;
        while at.saturating_add(4) <= r.end {
            let x = w.u32(at).unwrap_or(0);
            if x >> 28 != 0xF && is_arm_ldr_literal(x) {
                note(super::arm_literal_at(x, at));
            }
            at = at.saturating_add(4);
        }
        let mut at = r.start.saturating_add(1) & !1;
        while at.saturating_add(2) <= r.end {
            let h = w.u16(at).unwrap_or(0);
            if let Some(lit) = u32::try_from(at).ok().and_then(|va| thumb::ldr_literal(h, va)) {
                note(usize::try_from(lit).ok());
            }
            at = at.saturating_add(2);
        }
    }
    let mut v: Vec<MmioBucket> = buckets
        .into_iter()
        .filter(|(_, n)| *n >= MIN_SITES)
        .map(|(base, sites)| MmioBucket { base, sites })
        .collect();
    if v.len() > MAX_BUCKETS {
        v.sort_by(|a, b| b.sites.cmp(&a.sites).then(a.base.cmp(&b.base)));
        v.truncate(MAX_BUCKETS);
    }
    v.sort_by_key(|b| b.base);
    v
}

#[cfg(test)]
mod tests {
    use ngfxe_bytes::endian::{Order, Words};

    use super::{count, windows};
    use crate::record::Platform;

    #[test]
    fn literal_loads_are_counted_per_bucket_in_arm_and_thumb() {
        for be in [false, true] {
            let mut b = vec![0u8; 0x100];
            let x = |b: &mut [u8], at: usize, v: u32| {
                b[at..at + 4].copy_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
            };
            let h = |b: &mut [u8], at: usize, v: u16| {
                b[at..at + 2].copy_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
            };
            x(&mut b, 0x00, 0xE59F_0038); // LDR r0, [pc, #0x38] -> 0x40
            x(&mut b, 0x04, 0xE59F_1034); // LDR r1, [pc, #0x34] -> 0x40
            h(&mut b, 0x08, 0x480E); // LDR r0, [pc, #0x38] -> ((0x0C) & !3) + 0x38 = 0x44
            h(&mut b, 0x0A, 0x490E); // -> ((0x0E) & !3) + 0x38 = 0x44
            h(&mut b, 0x0C, 0x4A0E); // -> 0x10 + 0x38 = 0x48 (one site: dropped)
            x(&mut b, 0x40, 0x0601_0204);
            x(&mut b, 0x44, 0x0601_0010);
            x(&mut b, 0x48, 0x0500_0000);
            let v = count(
                &Words::new(&b, if be { Order::Big } else { Order::Little }),
                &[0..0x40],
                windows(Platform::Dct4),
            );
            let got: Vec<(u32, u32)> = v.iter().map(|m| (m.base, m.sites)).collect();
            assert_eq!(got, vec![(0x0601_0000, 2), (0x0601_0200, 2)], "be {be}");
        }
    }

    #[test]
    fn addresses_outside_the_windows_and_platforms_without_windows_count_nothing() {
        let mut b = vec![0u8; 0x80];
        b[0..4].copy_from_slice(&0xE59F_0038u32.to_le_bytes());
        b[4..8].copy_from_slice(&0xE59F_1034u32.to_le_bytes());
        // SDRAM and the on-chip RAM are memory, not devices
        for memory in [0x0A00_4000u32, 0x0C12_4B00] {
            b[0x40..0x44].copy_from_slice(&memory.to_le_bytes());
            let w = Words::new(&b, Order::Little);
            assert!(count(&w, &[0..0x40], windows(Platform::Tiku)).is_empty());
        }
        b[0x40..0x44].copy_from_slice(&0x0C34_8000u32.to_le_bytes());
        let w = Words::new(&b, Order::Little);
        assert_eq!(count(&w, &[0..0x40], windows(Platform::Tiku)).len(), 1);
        assert!(count(&w, &[0..0x40], windows(Platform::Unknown)).is_empty());
        // a trace port is a multiple of 64 KiB; a number that only looks like an address is not one
        let dct4 = windows(Platform::Dct4);
        assert!(dct4.iter().any(|x| x.holds(0x0412_0000)) && !dct4.iter().any(|x| x.holds(0x0405_0500)));
        assert!(!dct4.iter().any(|x| x.holds(0x05F5_E100)), "100,000,000 is a number");
    }
}
