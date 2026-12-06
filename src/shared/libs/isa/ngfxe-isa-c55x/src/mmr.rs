// SPDX-License-Identifier: MPL-2.0

//! The CPU's memory-mapped registers, data words `0x00`–`0x5F` (SPRU371F Table 2-2, pp. 2-4 to 2-8) \[C\], and the
//! Lead3's use of the addresses that table reserves.
//!
//! On the Lead3, the firmware reads and writes `0x2C` and `0x2D`, which SPRU371F reserves between `DPH` (`0x2B`) and
//! `DP` (`0x2E`): 48 and 8 `mmap` accesses on 04.08's reached paths \[C\]. TI's own C5510 data manual names them
//! `MDP05` and `MDP67` (SPRS076 Table 3-9, the VC5510/5510A column) \[C\], the pre-revision-2 page pointers for
//! AR0–AR5 and AR6–AR7 whose `MOV` forms the reset handler uses
//! ([`crate::table::L3_MDP_K7`]); what they do is the patents' \[R\]. `0x37` (SPRS076: `BIOS`, "data page pointer
//! storage location") acknowledges `ST3_55`'s idle requests (bits 0 and 1) and is polled in the reset and idle paths;
//! `0x5C` (in SPRU371F's reserved `0x50`–`0x5F`) has no `mmap` access in this decoder's reach (the delta register's
//! `L3-MMR-5C`: the one an earlier decoding found was a misdecode inside a seven-byte instruction). Both are \[U\] on
//! the Lead3 and print by address.
//!
//! Status bits: `BSET`/`BCLR k4, STx_55` print the bit by number, as TI's syntax does; where the firmware's use names a
//! bit on the Lead3, the name follows as a comment. The names come from the delta register's per-bit table
//! (`ngfxe_c55x_deltas::STATUS_BITS`): the Lead3's layout is not revision 2's (INTM is `ST1_55`
//! bit 10, SXMD bit 0, CPL bit 8, ARMS bit 9; TC1 and TC2 are `ST0_55` bits 9 and 10), so no revision-2 name is
//! printed for a bit the firmware has not named by its use.

use crate::table::Tag;

/// The status registers' MMR addresses (`ST0_55`–`ST3_55` in order) and their C54x aliases', from the delta register
/// (`ngfxe_c55x_deltas`, where the status layout lives).
pub use ngfxe_c55x_deltas::{ST_ALIAS_MMRS, ST_MMRS};

/// One MMR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mmr {
    /// The data word address.
    pub addr: u8,
    /// The name the disassembler prints.
    pub name: &'static str,
    /// The evidence tag of the name (SPRU371F's names are \[C\]; the Lead3 readings are marked).
    pub tag: Tag,
}

/// The named MMRs (`0x2C`/`0x2D` by SPRS076 Table 3-9, the rest by SPRU371F Table 2-2). Where SPRU371F gives two
/// addresses for one register (T3 `0x0E`/`0x23`, RSA0L `0x1B`/`0x3D`, REA0L
/// `0x1C`/`0x3F`, SP `0x18`/`0x4D`; the protected aliases ST0/ST1/PMST `0x06`/`0x07`/`0x1D`), each address has its own
/// row with the manual's name for it.
pub const MMRS: &[Mmr] = &[
    mmr(0x00, "IER0", Tag::C),
    mmr(0x01, "IFR0", Tag::C),
    mmr(0x02, "ST0_55", Tag::C),
    mmr(0x03, "ST1_55", Tag::C),
    mmr(0x04, "ST3_55", Tag::C),
    mmr(0x06, "ST0", Tag::C),
    mmr(0x07, "ST1", Tag::C),
    mmr(0x08, "AC0L", Tag::C),
    mmr(0x09, "AC0H", Tag::C),
    mmr(0x0A, "AC0G", Tag::C),
    mmr(0x0B, "AC1L", Tag::C),
    mmr(0x0C, "AC1H", Tag::C),
    mmr(0x0D, "AC1G", Tag::C),
    mmr(0x0E, "T3", Tag::C),
    mmr(0x0F, "TRN0", Tag::C),
    mmr(0x10, "AR0", Tag::C),
    mmr(0x11, "AR1", Tag::C),
    mmr(0x12, "AR2", Tag::C),
    mmr(0x13, "AR3", Tag::C),
    mmr(0x14, "AR4", Tag::C),
    mmr(0x15, "AR5", Tag::C),
    mmr(0x16, "AR6", Tag::C),
    mmr(0x17, "AR7", Tag::C),
    mmr(0x18, "SP", Tag::C),
    mmr(0x19, "BK03", Tag::C),
    mmr(0x1A, "BRC0", Tag::C),
    mmr(0x1B, "RSA0L", Tag::C),
    mmr(0x1C, "REA0L", Tag::C),
    mmr(0x1D, "PMST", Tag::C),
    mmr(0x1E, "XPC", Tag::C),
    mmr(0x20, "T0", Tag::C),
    mmr(0x21, "T1", Tag::C),
    mmr(0x22, "T2", Tag::C),
    mmr(0x23, "T3", Tag::C),
    mmr(0x24, "AC2L", Tag::C),
    mmr(0x25, "AC2H", Tag::C),
    mmr(0x26, "AC2G", Tag::C),
    mmr(0x27, "CDP", Tag::C),
    mmr(0x28, "AC3L", Tag::C),
    mmr(0x29, "AC3H", Tag::C),
    mmr(0x2A, "AC3G", Tag::C),
    mmr(0x2B, "DPH", Tag::C),
    mmr(0x2C, "MDP05", Tag::C),
    mmr(0x2D, "MDP67", Tag::C),
    mmr(0x2E, "DP", Tag::C),
    mmr(0x2F, "PDP", Tag::C),
    mmr(0x30, "BK47", Tag::C),
    mmr(0x31, "BKC", Tag::C),
    mmr(0x32, "BSA01", Tag::C),
    mmr(0x33, "BSA23", Tag::C),
    mmr(0x34, "BSA45", Tag::C),
    mmr(0x35, "BSA67", Tag::C),
    mmr(0x36, "BSAC", Tag::C),
    mmr(0x38, "TRN1", Tag::C),
    mmr(0x39, "BRC1", Tag::C),
    mmr(0x3A, "BRS1", Tag::C),
    mmr(0x3B, "CSR", Tag::C),
    mmr(0x3C, "RSA0H", Tag::C),
    mmr(0x3D, "RSA0L", Tag::C),
    mmr(0x3E, "REA0H", Tag::C),
    mmr(0x3F, "REA0L", Tag::C),
    mmr(0x40, "RSA1H", Tag::C),
    mmr(0x41, "RSA1L", Tag::C),
    mmr(0x42, "REA1H", Tag::C),
    mmr(0x43, "REA1L", Tag::C),
    mmr(0x44, "RPTC", Tag::C),
    mmr(0x45, "IER1", Tag::C),
    mmr(0x46, "IFR1", Tag::C),
    mmr(0x47, "DBIER0", Tag::C),
    mmr(0x48, "DBIER1", Tag::C),
    mmr(0x49, "IVPD", Tag::C),
    mmr(0x4A, "IVPH", Tag::C),
    mmr(0x4B, "ST2_55", Tag::C),
    mmr(0x4C, "SSP", Tag::C),
    mmr(0x4D, "SP", Tag::C),
    mmr(0x4E, "SPH", Tag::C),
    mmr(0x4F, "CDPH", Tag::C),
];

const fn mmr(addr: u8, name: &'static str, tag: Tag) -> Mmr {
    Mmr { addr, name, tag }
}

/// The name of MMR `addr`, if it has one (reserved addresses such as `0x05`, `0x1F`, `0x37`, `0x50`–`0x5F` have none).
#[must_use]
pub fn name(addr: u8) -> Option<&'static str> {
    MMRS.iter().find(|m| m.addr == addr).map(|m| m.name)
}

/// Whether `addr` is an MMR address (`0x00`–`0x5F`): the first 96 data words (SPRU371F §3.1) \[C:doc\]. The core's
/// test of a data address too (`ngfxe_cpu_c55x::mmr::is_mmr` is this function), on every memory operand: inlined.
#[must_use]
#[inline]
pub const fn is_mmr(addr: u32) -> bool {
    addr < 0x60
}
