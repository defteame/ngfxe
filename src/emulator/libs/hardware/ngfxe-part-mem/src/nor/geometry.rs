// SPDX-License-Identifier: MPL-2.0

//! The part: its sector map as a table, its read-while-write bank, its program/erase times, and their conversion to
//! machine ticks.
//!
//! The values are part facts in `ngfxe-parts`, with their evidence; the node fills these plain structs from them, and
//! nothing here names a part.

/// Erase-sector regions a geometry holds (every board's part has two).
pub const NOR_MAX_REGIONS: usize = 8;

/// One run of equally sized erase sectors; regions go lowest address first, as CFI lists them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NorRegion {
    /// The device byte offset of the region's first sector.
    pub first_off: u32,
    /// Bytes per sector.
    pub sector_bytes: u32,
    /// Sectors in the region.
    pub count: u32,
}

/// A die's sector map: a table, so a different part is data.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NorGeometry {
    /// Descriptive; never a code branch.
    pub part: &'static str,
    /// The regions, `nregions` of them live.
    pub regions: [NorRegion; NOR_MAX_REGIONS],
    /// How many regions are live.
    pub nregions: u32,
    /// The array's size in bytes.
    pub total_bytes: u32,
    /// Read-while-write: one bank's size; a program or erase occupies only its bank, and every other bank reads the
    /// array. 0: one bank.
    pub bank_bytes: u32,
}

impl NorGeometry {
    /// A geometry of `regions` (at most [`NOR_MAX_REGIONS`]; the rest are dropped).
    #[must_use]
    pub fn new(part: &'static str, regions: &[NorRegion], total_bytes: u32, bank_bytes: u32) -> NorGeometry {
        let mut g = NorGeometry {
            part,
            regions: [NorRegion::default(); NOR_MAX_REGIONS],
            nregions: 0,
            total_bytes,
            bank_bytes,
        };
        for (slot, r) in g.regions.iter_mut().zip(regions) {
            *slot = *r;
            g.nregions += 1;
        }
        g
    }

    /// The live regions.
    #[must_use]
    pub fn regions(&self) -> &[NorRegion] {
        &self.regions[..(self.nregions as usize).min(NOR_MAX_REGIONS)]
    }

    /// The largest sector size: an erase of a smaller sector is a parameter-sector erase and takes `t_erase_small`.
    #[must_use]
    pub fn largest_sector(&self) -> u32 {
        self.regions().iter().map(|r| r.sector_bytes).max().unwrap_or(0)
    }
}

/// The sector containing `off`, as `(base, bytes)`; `None` outside the array (a region's span is
/// `sector_bytes × count`, computed in `u32`).
#[must_use]
pub fn sector_of(g: &NorGeometry, off: u32) -> Option<(u32, u32)> {
    if off >= g.total_bytes {
        return None;
    }
    for r in g.regions() {
        let span = r.sector_bytes.wrapping_mul(r.count);
        if off >= r.first_off && off - r.first_off < span {
            let idx = (off - r.first_off) / r.sector_bytes;
            return Some((
                r.first_off.wrapping_add(idx.wrapping_mul(r.sector_bytes)),
                r.sector_bytes,
            ));
        }
    }
    None
}

/// A part's program and erase times in real time (the datasheet's typical column). [`NorTiming::ticks`] turns them
/// into machine ticks at the board's clock.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NorTiming {
    /// Where the numbers come from, and its tag.
    pub basis: &'static str,
    /// One word program, in ns.
    pub program_ns: u32,
    /// One erase of a sector of the largest size, in µs.
    pub erase_us: u32,
    /// One erase of a parameter sector, in µs; 0: `erase_us`.
    pub erase_small_us: u32,
    /// Erase-suspend latency, in ns.
    pub suspend_ns: u32,
}

/// `amount / per_second` seconds at `clock_hz`, rounded up (in `u64`).
const fn nor_ticks(amount: u64, per_second: u64, clock_hz: u64) -> u64 {
    amount.wrapping_mul(clock_hz).wrapping_add(per_second - 1) / per_second
}

/// A die's four busy windows in machine ticks (the die's `t_program`, `t_erase`, `t_erase_small`, `t_suspend`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NorTicks {
    /// One word program.
    pub program: u64,
    /// One erase of a sector of the largest size.
    pub erase: u64,
    /// One erase of a smaller sector; 0: `erase`.
    pub erase_small: u64,
    /// From the suspend command until the die answers as suspended.
    pub suspend: u64,
}

impl NorTiming {
    /// The busy windows at `clock_hz` machine ticks a second, rounded up so a nonzero time never becomes 0 ticks. All
    /// zero for no timing or a zero clock (the instant die of `--nor-instant`).
    #[must_use]
    pub const fn ticks(t: Option<&NorTiming>, clock_hz: u64) -> NorTicks {
        let Some(t) = t else {
            return NorTicks {
                program: 0,
                erase: 0,
                erase_small: 0,
                suspend: 0,
            };
        };
        if clock_hz == 0 {
            return NorTicks {
                program: 0,
                erase: 0,
                erase_small: 0,
                suspend: 0,
            };
        }
        let small = if t.erase_small_us != 0 {
            t.erase_small_us
        } else {
            t.erase_us
        };
        NorTicks {
            program: nor_ticks(t.program_ns as u64, 1_000_000_000, clock_hz),
            erase: nor_ticks(t.erase_us as u64, 1_000_000, clock_hz),
            erase_small: nor_ticks(small as u64, 1_000_000, clock_hz),
            suspend: nor_ticks(t.suspend_ns as u64, 1_000_000_000, clock_hz),
        }
    }
}
