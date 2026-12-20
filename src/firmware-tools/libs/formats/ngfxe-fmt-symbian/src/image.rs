// SPDX-License-Identifier: MPL-2.0

//! EKA1 ROM images: an executable's `TRomImageHeader` (0x64 bytes), its export directory and its DLL reference table,
//! read over a virtual memory ([`crate::romdir::VMem`]), as the S60 2nd edition SDK's `e32rom.h` lays them out and as
//! measured on the 7610's ROMs.
//!
//! ```text
//! TRomImageHeader { u32 iUid1, iUid2, iUid3, iUidChecksum; u32 iEntryPoint /* +0x10 */, iCodeAddress, iDataAddress;
//!                   i32 iCodeSize /* +0x1C */, iTextSize, iDataSize, iBssSize, iHeapSizeMin, iHeapSizeMax, iStackSize;
//!                   u32 iDllRefTable /* +0x38 */; i32 iExportDirCount; u32 iExportDir /* +0x40 */; u32 iCheckSumCode;
//!                   u32 iCheckSumData; TVersion iToolsVersion; u32 iFlags; i32 iPriority;
//!                   u32 iDataBssLinearBase /* +0x58 */; u32 iNextExtension; u32 iHardwareVariant }
//! TDllRefTable    { u16 iFlags; u16 iNumberOfEntries; { u32 entry point; u32 DLL reference table; } [iNumberOfEntries] }
//! ```
//!
//! A ROM directory entry of an executable points at its image header, and its code follows the header. A DLL
//! reference table names each image it links by two words, the image's entry point and its own DLL reference table
//! \[C:fw: the 7610's ROMs, each pair equal to those two fields of an image header; the SDK's EKA2 header has one word,
//! the header's address\].

use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32};

use crate::romdir::VMem;

/// A `TRomImageHeader`'s size.
pub const HEADER_LEN: usize = 0x64;
/// The most exports read from a directory.
pub const EXPORTS_MAX: u32 = 0x4000;
/// The most entries read from a DLL reference table.
pub const REFS_MAX: u16 = 0x100;

/// An EKA1 executable's image header: the fields a reader of its links needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageHeader {
    /// Where it lies.
    pub at: u32,
    /// `iUid1`, `iUid2`, `iUid3`.
    pub uids: [u32; 3],
    /// `iEntryPoint`.
    pub entry: u32,
    /// `iCodeAddress`.
    pub code: u32,
    /// `iCodeSize`.
    pub code_size: u32,
    /// `iDataSize`.
    pub data_size: u32,
    /// `iBssSize`.
    pub bss_size: u32,
    /// `iDllRefTable` (0: none).
    pub dll_refs: u32,
    /// `iExportDirCount`.
    pub export_count: u32,
    /// `iExportDir`.
    pub export_dir: u32,
    /// `iDataBssLinearBase`.
    pub data_bss: u32,
}

/// One image a DLL reference table names: its entry point and its own DLL reference table (0: none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DllRef {
    /// The image's entry point.
    pub entry: u32,
    /// The image's DLL reference table.
    pub refs: u32,
}

impl ImageHeader {
    /// The header at `at` over `vm`; `None` when `vm` does not hold its 0x64 bytes.
    #[must_use]
    pub fn read(vm: &VMem<'_>, at: u32) -> Option<ImageHeader> {
        let b = vm.read(at, HEADER_LEN)?;
        let w = |o: usize| le_u32(b, o);
        Some(ImageHeader {
            at,
            uids: [w(0)?, w(4)?, w(8)?],
            entry: w(0x10)?,
            code: w(0x14)?,
            code_size: w(0x1C)?,
            data_size: w(0x24)?,
            bss_size: w(0x28)?,
            dll_refs: w(0x38)?,
            export_count: w(0x3C)?,
            export_dir: w(0x40)?,
            data_bss: w(0x58)?,
        })
    }

    /// Whether its code follows it, as a ROM image's does.
    #[must_use]
    pub fn code_follows(&self) -> bool {
        u64::from(self.at).checked_add(HEADER_LEN as u64) == Some(u64::from(self.code))
    }

    /// The address of export `n` (counted from 1, as `RLibrary::Lookup` counts) in its export directory; `None` past
    /// the count.
    #[must_use]
    pub fn export_slot(&self, n: u32) -> Option<u32> {
        if n == 0 || n > self.export_count {
            return None;
        }
        self.export_dir.checked_add(n.checked_sub(1)?.checked_mul(4)?)
    }

    /// Export `n` (from 1): the address its slot holds.
    #[must_use]
    pub fn export(&self, vm: &VMem<'_>, n: u32) -> Option<u32> {
        let slot = self.export_slot(n)?;
        le_u32(vm.read(slot, 4)?, 0)
    }

    /// Its exports, in order; `None` when a slot is not in `vm` or there are more than [`EXPORTS_MAX`].
    #[must_use]
    pub fn exports(&self, vm: &VMem<'_>) -> Option<Vec<u32>> {
        if self.export_count > EXPORTS_MAX {
            return None;
        }
        (1..=self.export_count).map(|n| self.export(vm, n)).collect()
    }

    /// The images its DLL reference table names, in order; empty without one; `None` when the table is not in `vm` or
    /// names more than [`REFS_MAX`].
    #[must_use]
    pub fn dll_refs(&self, vm: &VMem<'_>) -> Option<Vec<DllRef>> {
        if self.dll_refs == 0 {
            return Some(Vec::new());
        }
        let head = vm.read(self.dll_refs, 4)?;
        let n = le_u16(head, 2)?;
        if n > REFS_MAX {
            return None;
        }
        let body = vm.read(self.dll_refs.checked_add(4)?, usize::from(n).checked_mul(8)?)?;
        (0..usize::from(n))
            .map(|k| {
                let o = k.checked_mul(8)?;
                Some(DllRef {
                    entry: le_u32(body, o)?,
                    refs: le_u32(body, o.checked_add(4)?)?,
                })
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::unwrap_used)]
mod tests {
    use alloc::vec;

    use super::*;

    const BASE: u32 = 0x5040_0000;

    fn put(b: &mut [u8], va: u32, v: u32) {
        let o = (va - BASE) as usize;
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// A header at `at` whose code follows it: its entry, its DLL reference table, its exports' directory.
    fn header(b: &mut [u8], at: u32, entry: u32, refs: u32, exports: &[u32], dir: u32) {
        put(b, at, 0x1000_0079);
        put(b, at + 0x10, entry);
        put(b, at + 0x14, at + HEADER_LEN as u32);
        put(b, at + 0x1C, 0x40);
        put(b, at + 0x38, refs);
        put(b, at + 0x3C, exports.len() as u32);
        put(b, at + 0x40, dir);
        put(b, at + 0x58, 0x8000_2230);
        for (k, &e) in exports.iter().enumerate() {
            put(b, dir + 4 * k as u32, e);
        }
    }

    /// A header's fields, its exports in order by number, its DLL reference table's pairs; a header past the memory,
    /// an export past the count and a table that names too many are refused.
    #[test]
    fn a_header_its_exports_and_its_links_read_as_laid() {
        let mut b = vec![0u8; 0x1000];
        header(
            &mut b,
            BASE + 0x100,
            BASE + 0x164,
            BASE + 0x300,
            &[0x11, 0x22, 0x33],
            BASE + 0x280,
        );
        put(&mut b, BASE + 0x300, 0x0002_0001);
        put(&mut b, BASE + 0x304, 0x5037_E7D4);
        put(&mut b, BASE + 0x308, 0);
        put(&mut b, BASE + 0x30C, 0x5042_A644);
        put(&mut b, BASE + 0x310, 0x5042_A6AC);
        let vm = VMem::one(BASE, &b);
        let h = ImageHeader::read(&vm, BASE + 0x100).unwrap();
        assert!(h.code_follows());
        assert_eq!(
            (h.entry, h.dll_refs, h.export_count, h.data_bss),
            (BASE + 0x164, BASE + 0x300, 3, 0x8000_2230)
        );
        assert_eq!(h.exports(&vm), Some(vec![0x11, 0x22, 0x33]));
        assert_eq!(
            (h.export(&vm, 2), h.export(&vm, 4), h.export_slot(0)),
            (Some(0x22), None, None)
        );
        assert_eq!(h.export_slot(3), Some(BASE + 0x288));
        assert_eq!(
            h.dll_refs(&vm),
            Some(vec![
                DllRef {
                    entry: 0x5037_E7D4,
                    refs: 0
                },
                DllRef {
                    entry: 0x5042_A644,
                    refs: 0x5042_A6AC
                },
            ])
        );
        assert_eq!(ImageHeader::read(&vm, BASE + 0xFC0), None, "past the memory");
        put(&mut b, BASE + 0x300, 0x0101_0001);
        let vm = VMem::one(BASE, &b);
        assert_eq!(
            ImageHeader::read(&vm, BASE + 0x100).unwrap().dll_refs(&vm),
            None,
            "257 entries"
        );
    }
}
