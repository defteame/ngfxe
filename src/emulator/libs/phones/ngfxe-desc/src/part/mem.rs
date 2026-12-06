// SPDX-License-Identifier: MPL-2.0

//! Memory parts (L6): a package on the parts list and its dies (a NOR's identity, sector map and timing; a RAM's size
//! and kind).
//!
//! A combo package carries a NOR die and a RAM die behind one Nokia code; a discrete part carries one. The board's
//! [`Part`](crate::part::Part) says which package is fitted; the attachment point says where each die decodes.

use crate::digest::{digest_fields, digest_keys};
use crate::fact::{Fact, FactValue};

/// A JEDEC identification triple, as the die's identify sequence returns it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct JedecId {
    /// Manufacturer code.
    pub mfr: u16,
    /// Device code.
    pub dev: u16,
    /// Extended device code.
    pub ext: u16,
}

impl FactValue for JedecId {}

/// One run of equally sized erase sectors, lowest address first (the order CFI lists them).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NorRegion {
    /// Device byte offset of the region's first sector.
    pub first_off: u32,
    /// Bytes per sector.
    pub sector_bytes: u32,
    /// Sectors in the region.
    pub count: u32,
}

impl FactValue for NorRegion {}

/// A NOR die's sector map and read-while-write banks.
#[derive(Clone, Copy, Debug)]
pub struct NorGeometry {
    /// A one-line description.
    pub title: &'static str,
    /// The erase-sector regions, lowest address first.
    pub regions: Fact<&'static [NorRegion]>,
    /// The array's size in bytes (the sum of the regions).
    pub total_bytes: Fact<u32>,
    /// The size of one read-while-write bank; `0`: the die is one bank.
    pub bank_bytes: Fact<u32>,
}

/// A NOR die's program and erase times, which the model honours against machine time.
#[derive(Clone, Copy, Debug)]
pub struct NorTiming {
    /// One word program, in ns.
    pub program_ns: Fact<u32>,
    /// One erase of the largest sector size, in µs.
    pub erase_us: Fact<u32>,
    /// One erase of a parameter sector, in µs.
    pub erase_small_us: Fact<u32>,
    /// Erase-suspend latency, in ns.
    pub suspend_ns: Fact<u32>,
}

/// A NOR flash die.
#[derive(Clone, Copy, Debug)]
pub struct NorDie {
    /// A one-line description.
    pub title: &'static str,
    /// Its identify sequence's result.
    pub jedec: Fact<JedecId>,
    /// Its sector map, which gives its size.
    pub geometry: &'static NorGeometry,
    /// Its program and erase times.
    pub timing: &'static NorTiming,
}

/// A RAM die's kind. Descriptive only: every kind is modelled as plain storage, which no firmware can tell apart.
///
/// The SoC's controller in front of SDRAM and DDR is modelled separately.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RamKind {
    /// Asynchronous SRAM.
    Sram,
    /// A pseudo-SRAM: DRAM cells behind an SRAM interface, refreshed by the die (Samsung UtRAM).
    UtRam,
    /// SDRAM.
    Sdram,
    /// DDR SDRAM.
    Ddr,
}

impl FactValue for RamKind {}

/// A RAM die.
#[derive(Clone, Copy, Debug)]
pub struct RamDie {
    /// A one-line description.
    pub title: &'static str,
    /// Its size in bytes.
    pub bytes: Fact<u32>,
    /// Its kind.
    pub kind: Fact<RamKind>,
}

/// A memory package: one Nokia code, one or more dies.
#[derive(Clone, Copy, Debug)]
pub struct MemPackage {
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The parts list's words for it.
    pub desc: Fact<&'static str>,
    /// The vendor's part number.
    pub vendor_die: Fact<&'static str>,
    /// Its NOR die, if any.
    pub nor: Option<&'static NorDie>,
    /// Its RAM die, if any.
    pub ram: Option<&'static RamDie>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(JedecId { mfr => "mfr", dev => "dev", ext => "ext" });

digest_fields!(NorRegion { first_off => "first-off", sector_bytes => "sector-bytes", count => "count" });

digest_fields!(NorGeometry {
    regions => "regions",
    total_bytes => "total-bytes",
    bank_bytes => "bank-bytes",
} skip { title });

digest_fields!(NorTiming {
    program_ns => "program-ns",
    erase_us => "erase-us",
    erase_small_us => "erase-small-us",
    suspend_ns => "suspend-ns",
});

digest_fields!(NorDie { jedec => "jedec", geometry => "geometry", timing => "timing" } skip { title });

digest_keys!(RamKind {
    Sram => "sram",
    UtRam => "utram",
    Sdram => "sdram",
    Ddr => "ddr",
});

digest_fields!(RamDie { bytes => "bytes", kind => "kind" } skip { title });

// The parts list's words (`desc`) only document the package.
digest_fields!(MemPackage {
    nokia_code => "nokia-code",
    vendor_die => "vendor-die",
    nor => "nor",
    ram => "ram",
} skip { desc });
