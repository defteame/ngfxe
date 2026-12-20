// SPDX-License-Identifier: MPL-2.0

//! ROM headers (`symbian.rom.eka1`, `symbian.rom.eka2`, `symbian.ext-rom.eka1`, `symbian.ext-rom.eka2`),
//! little-endian, laid out as the EPL `e32rom.h` (EKA2) and the S60 1.2 SDK's (EKA1) declare them and as measured on
//! the images.
//!
//! The discriminator: EKA2 when `iRomHeaderSize` at `+0xC0` is `0x200`; EKA1 when the root directory list at
//! `+0x94` lies inside `[iRomBase, iRomBase + iRomSize)` (both keep `iRomBase` at `+0x8C`). An extension ROM is EKA2
//! when `u32 +0x0C == u32 +0x04 + 0x80` with a 4 KiB-aligned base, EKA1 when `u32 +0x14 == u32 +0x0C + 0x80`. Times are
//! Symbian `TTime`s: microseconds from a zero 719,540 days (62,168,256,000,000,000 µs) before the Unix epoch, the zero
//! that puts a WD2 build's `iTime` by the date its `sw.txt` spells \[D: 18 of the 7610's builds, 11 on that date, 5 the
//! evening before, 2 four days after; report 2026-12-10 §6.3\]. Counted from 0001-01-01 they fall 378 days late.

use ngfxe_bytes::endian::{le_u16, le_u32, le_u64};

/// A `TVersion`: major, minor, build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// Major.
    pub major: u8,
    /// Minor.
    pub minor: u8,
    /// Build.
    pub build: u16,
}

impl Version {
    fn at(b: &[u8], at: usize) -> Option<Version> {
        Some(Version {
            major: *b.get(at)?,
            minor: *b.get(at.checked_add(1)?)?,
            build: le_u16(b, at.checked_add(2)?)?,
        })
    }
}

/// The kernel generation of a ROM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kernel {
    /// EKA1 (Symbian 6.1–8.1).
    Eka1,
    /// EKA2 (Symbian 9).
    Eka2,
}

/// A core ROM's `TRomHeader`: the fields both kernels keep, and EKA2's extras.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RomHeader {
    /// The kernel generation.
    pub kernel: Kernel,
    /// `iTime` (EKA2 `+0x80`, EKA1 `+0x84`).
    pub time: i64,
    /// `iRomBase` (`+0x8C`).
    pub base: u32,
    /// `iRomSize` (`+0x90`).
    pub size: u32,
    /// `iRomRootDirectoryList` (`+0x94`).
    pub root_list: u32,
    /// `iKernDataAddress` (`+0x98`).
    pub kern_data: u32,
    /// `iPrimaryFile` (`+0xA0`): the TRomEntry of the kernel.
    pub primary: u32,
    /// `iSecondaryFile` (`+0xA4`): the TRomEntry of the file server.
    pub secondary: u32,
    /// `iCheckSum` (`+0xA8`; not reproducible).
    pub checksum: u32,
    /// `iVariantFile` (`+0xCC`).
    pub variant_file: u32,
    /// `iExtensionFile` (`+0xD0`).
    pub extension_file: u32,
    /// EKA2 only: the header's size (`+0xC0`, 0x200).
    pub header_size: Option<u32>,
    /// EKA2 only: `iVersion` (`+0xE8`).
    pub version: Option<Version>,
    /// EKA2 only: `iCompressionType` (`+0xEC`).
    pub compression: Option<u32>,
    /// EKA2 only: `iCompressedSize` (`+0xF0`).
    pub compressed_size: Option<u32>,
    /// EKA2 only: `iUncompressedSize` (`+0xF4`).
    pub uncompressed_size: Option<u32>,
    /// EKA2 only: `iPageableRomStart` (`+0x148`), 0 when the ROM is not demand paged.
    pub pageable_start: Option<u32>,
    /// EKA2 only: `iPageableRomSize` (`+0x14C`).
    pub pageable_size: Option<u32>,
    /// EKA2 only: `iRomPageIndex` (`+0x150`).
    pub page_index: Option<u32>,
}

impl RomHeader {
    /// Reads a core ROM header at the start of `b`; `None` when the rule does not hold: an ARM branch first (the reset
    /// vector of `iJump`), a non-zero page-aligned `iRomBase`, a non-zero `iRomSize`, and the root directory list and
    /// the primary file inside the ROM. EKA2 by `iRomHeaderSize` 0x200 (measured on an S60 5th-edition core; an S60
    /// 2nd-edition core's EKA1 header passes the same rule).
    ///
    /// `ngfxe-fmt-phoenix` sniffs a BB5 partition's image by a copy of this rule (its `bb5::images`), as no format
    /// crate depends on another; a change here belongs there too.
    #[must_use]
    pub fn parse(b: &[u8]) -> Option<RomHeader> {
        let base = le_u32(b, 0x8C)?;
        let size = le_u32(b, 0x90)?;
        let root_list = le_u32(b, 0x94)?;
        let inside = |a: u32| a >= base && u64::from(a) < u64::from(base).saturating_add(u64::from(size));
        let branch = le_u32(b, 0)? >> 24 == 0xEA;
        if !branch || base == 0 || base & 0xFFF != 0 || size == 0 || !inside(root_list) || !inside(le_u32(b, 0xA0)?) {
            return None;
        }
        let eka2 = le_u32(b, 0xC0) == Some(0x200);
        let time = if eka2 { le_u64(b, 0x80)? } else { le_u64(b, 0x84)? };
        let x = |o: usize| if eka2 { le_u32(b, o) } else { None };
        Some(RomHeader {
            kernel: if eka2 { Kernel::Eka2 } else { Kernel::Eka1 },
            time: i64::from_le_bytes(time.to_le_bytes()),
            base,
            size,
            root_list,
            kern_data: le_u32(b, 0x98)?,
            primary: le_u32(b, 0xA0)?,
            secondary: le_u32(b, 0xA4)?,
            checksum: le_u32(b, 0xA8)?,
            variant_file: le_u32(b, 0xCC)?,
            extension_file: le_u32(b, 0xD0)?,
            header_size: x(0xC0),
            version: if eka2 { Version::at(b, 0xE8) } else { None },
            compression: x(0xEC),
            compressed_size: x(0xF0),
            uncompressed_size: x(0xF4),
            pageable_start: x(0x148),
            pageable_size: x(0x14C),
            page_index: x(0x150),
        })
    }

    /// Whether the ROM is demand paged (its pageable part is stored page by page, compressed).
    #[must_use]
    pub fn paged(&self) -> bool {
        self.pageable_start.is_some_and(|p| p != 0) && self.pageable_size.is_some_and(|s| s != 0)
    }
}

/// An extension ROM's `TExtensionRomHeader`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtRomHeader {
    /// The kernel generation.
    pub kernel: Kernel,
    /// `iVersion`.
    pub version: Version,
    /// `iTime`.
    pub time: i64,
    /// `iRomBase`.
    pub base: u32,
    /// `iRomSize`.
    pub size: u32,
    /// `iRomRootDirectoryList`.
    pub root_list: u32,
    /// `iCheckSum`.
    pub checksum: u32,
    /// `iKernelVersion`: must equal the core's `iVersion`.
    pub kernel_version: Version,
    /// `iKernelTime`: must equal the core's `iTime`.
    pub kernel_time: i64,
    /// `iKernelCheckSum`: must equal the core's `iCheckSum`.
    pub kernel_checksum: u32,
}

impl ExtRomHeader {
    /// Reads an extension ROM header at the start of `b`: EKA2's layout, else EKA1's, each by its root list at
    /// `iRomBase + 0x80`. `ngfxe-fmt-phoenix`'s BB5 partition sniff (its `bb5::images`) applies the EKA2 rule alone.
    #[must_use]
    pub fn parse(b: &[u8]) -> Option<ExtRomHeader> {
        let i64_at = |o: usize| le_u64(b, o).map(|v| i64::from_le_bytes(v.to_le_bytes()));
        // EKA2: iVersion, iRomBase @4, iRomSize @8, root @0xC, iTime @0x10, iCheckSum @0x18, iKernelVersion @0x1C,
        // iKernelTime @0x20, iKernelCheckSum @0x28
        let (b2, r2) = (le_u32(b, 4)?, le_u32(b, 0x0C)?);
        if b2 != 0 && b2 & 0xFFF == 0 && Some(r2) == b2.checked_add(0x80) {
            return Some(ExtRomHeader {
                kernel: Kernel::Eka2,
                version: Version::at(b, 0)?,
                time: i64_at(0x10)?,
                base: b2,
                size: le_u32(b, 8)?,
                root_list: r2,
                checksum: le_u32(b, 0x18)?,
                kernel_version: Version::at(b, 0x1C)?,
                kernel_time: i64_at(0x20)?,
                kernel_checksum: le_u32(b, 0x28)?,
            });
        }
        // EKA1: iVersion, iTime @4, iRomBase @0xC, iRomSize @0x10, root @0x14, iCheckSum @0x18, iKernelVersion
        // @0x1C, iKernelTime @0x20, iKernelCheckSum @0x28
        let (b1, r1) = (le_u32(b, 0x0C)?, le_u32(b, 0x14)?);
        if b1 != 0 && Some(r1) == b1.checked_add(0x80) {
            return Some(ExtRomHeader {
                kernel: Kernel::Eka1,
                version: Version::at(b, 0)?,
                time: i64_at(4)?,
                base: b1,
                size: le_u32(b, 0x10)?,
                root_list: r1,
                checksum: le_u32(b, 0x18)?,
                kernel_version: Version::at(b, 0x1C)?,
                kernel_time: i64_at(0x20)?,
                kernel_checksum: le_u32(b, 0x28)?,
            });
        }
        None
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::{ExtRomHeader, Kernel, RomHeader};

    fn put(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn eka2_and_eka1_core_headers_are_told_apart() {
        let mut b = alloc::vec![0u8; 0x200];
        put(&mut b, 0, 0xEA00_061E);
        put(&mut b, 0x8C, 0x8000_0000);
        put(&mut b, 0x90, 0x0200_0000);
        put(&mut b, 0x94, 0x8004_0000);
        put(&mut b, 0xA0, 0x8004_4C50);
        put(&mut b, 0xC0, 0x200);
        put(&mut b, 0xE8, 0x0000_0100);
        put(&mut b, 0x148, 0x0075_7000);
        put(&mut b, 0x14C, 0x0100_0000);
        let h = RomHeader::parse(&b).unwrap();
        // iVersion 0x100: a TVersion of major 0, minor 1 (bytes 00 01 00 00)
        assert_eq!(
            (h.kernel, h.base, h.version.unwrap().minor),
            (Kernel::Eka2, 0x8000_0000, 1)
        );
        assert!(h.paged());
        put(&mut b, 0xC0, 12);
        let h = RomHeader::parse(&b).unwrap();
        assert_eq!(h.kernel, Kernel::Eka1);
        // every clause of the rule: the root list and the primary file inside, a page-aligned base, a branch first
        for (at, v) in [
            (0x94, 0x1000),
            (0xA0, 0x7FFF_FFFF),
            (0x8C, 0x8000_0200),
            (0, 0xE59F_F018),
            (0x90, 0),
        ] {
            let mut c = b.clone();
            put(&mut c, at, v);
            assert!(RomHeader::parse(&c).is_none(), "{at:#x} = {v:#x}");
        }
        // a Phoenix container's first bytes are not a ROM (its B2 type byte is no branch)
        let mut c = b.clone();
        c[..5].copy_from_slice(&[0xB2, 0, 0, 0x10, 0]);
        assert!(RomHeader::parse(&c).is_none());
        assert!(RomHeader::parse(&[0; 16]).is_none());
    }

    #[test]
    fn extension_headers_of_both_kernels() {
        let mut b = alloc::vec![0u8; 0x40];
        put(&mut b, 4, 0xFC00_0000);
        put(&mut b, 0x0C, 0xFC00_0080);
        let e = ExtRomHeader::parse(&b).unwrap();
        assert_eq!((e.kernel, e.base), (Kernel::Eka2, 0xFC00_0000));
        let mut b = alloc::vec![0u8; 0x40];
        put(&mut b, 0x0C, 0x51B0_0000);
        put(&mut b, 0x14, 0x51B0_0080);
        assert_eq!(ExtRomHeader::parse(&b).unwrap().kernel, Kernel::Eka1);
        assert!(ExtRomHeader::parse(&[0; 0x40]).is_none());
    }
}
