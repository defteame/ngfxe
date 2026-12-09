// SPDX-License-Identifier: MPL-2.0

//! A die's map and checks (`ngfxe.fw.die-map/1`): the regions a flat DCT-4 image holds (the MCU span, the per-unit
//! hole, the PPM or UCP window at the header's `+0x8C`, the PMM's pages by category, a sector store, and what lies between
//! them), as a
//! die splitter reports them without a layout manifest; the die checks as they apply to a finished die; and the
//! window's, the PMM's and the FileManager's summaries: counts and lengths, the records and files themselves being
//! [`crate::phone`]'s.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::node::{PrivacyDto, VerdictDto};
use crate::request::ByteRange;

/// What a region is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum RegionKind {
    /// The MCU software: the span the end pointer at `+0xFC` gives.
    Mcu,
    /// The 56 bytes at `+0x2C` no Phoenix container writes: FAID and the PM-208 mirror (per unit, unit data).
    Hole,
    /// The language pack's window.
    Ppm,
    /// The content package's window.
    Ucp,
    /// The PMM's pages of one category.
    Pmm,
    /// A sector store: a FAT volume's sectors in flash blocks (the 3220's Gallery).
    Sectors,
    /// Erased bytes (all `0xFF`) outside every other region.
    Erased,
    /// Programmed bytes outside every other region.
    Data,
}

impl RegionKind {
    /// Its short name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            RegionKind::Mcu => "MCU",
            RegionKind::Hole => "hole",
            RegionKind::Ppm => "PPM window",
            RegionKind::Ucp => "UCP window",
            RegionKind::Pmm => "PMM",
            RegionKind::Sectors => "sector store",
            RegionKind::Erased => "erased",
            RegionKind::Data => "data",
        }
    }
}

/// One region of the die.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DieRegion {
    /// What it is.
    pub kind: RegionKind,
    /// Its label (`MCU`, `PMM category 1`, …; public).
    pub label: String,
    /// Its bytes, as offsets into the node.
    pub range: ByteRange,
    /// The flash address of its first byte.
    pub address: u32,
    /// The class of its bytes.
    pub privacy: PrivacyDto,
    /// What was measured (public).
    pub note: String,
}

/// One die check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DieCheckDto {
    /// The check's name (`size`, `erase-areas`, … `span`: the builder's table).
    pub id: String,
    /// Whether a failure would refuse a build (the `pairing` is advisory, the `span` informational).
    pub required: bool,
    /// The verdict.
    pub verdict: VerdictDto,
    /// What was measured (public).
    pub detail: String,
}

/// The window at the header's `+0x8C` (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WindowSummary {
    /// `ppm` or `ucp`.
    pub kind: String,
    /// Its length up to and including the terminator.
    pub len: u64,
    /// The header's banner fields (version, date, type, copyright).
    pub banner: Vec<String>,
    /// The letter at `+0x28`.
    pub letter: String,
    /// Its chunks.
    pub chunks: u32,
    /// Chunks whose stored sum is not the computed one.
    pub bad_sums: u32,
    /// Its languages (the `TEXT` chunk's sub-entries).
    pub languages: u32,
}

/// The PMM (public: shapes and counts, never a payload).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PmmSummary {
    /// Devices in the geometry.
    pub devices: u32,
    /// Device 0's page slots.
    pub slots: u32,
    /// Pages holding records.
    pub used_pages: u32,
    /// Its live records.
    pub records: u32,
    /// Payload bytes of those records.
    pub payload_bytes: u64,
    /// Findings of the walk: errors.
    pub errors: u32,
    /// Findings of the walk: warnings.
    pub warnings: u32,
    /// Record types in the image's directory.
    pub types: u32,
}

/// The FileManager over records 157/158 (public: counts only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FmSummary {
    /// Objects.
    pub objects: u32,
    /// Folders among them.
    pub folders: u32,
    /// Files whose data were found.
    pub files: u32,
    /// Their bytes.
    pub bytes: u64,
}

/// A DCT-4 MCU image's or die's map and checks (`ngfxe.fw.die-map/1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DieReport {
    /// `die` (a whole NOR image: a window or PMM pages beyond the MCU) or `mcu-image` (the MCU alone).
    pub kind: String,
    /// The flash address of the node's first byte.
    pub base: u32,
    /// The node's length.
    pub size: u64,
    /// The regions, in address order.
    pub regions: Vec<DieRegion>,
    /// The die checks, in the table's order.
    pub checks: Vec<DieCheckDto>,
    /// The window.
    pub window: Option<WindowSummary>,
    /// The PMM.
    pub pmm: Option<PmmSummary>,
    /// The FileManager.
    pub fm: Option<FmSummary>,
}
