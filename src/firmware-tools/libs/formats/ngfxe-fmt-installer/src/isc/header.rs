// SPDX-License-Identifier: MPL-2.0

//! The InstallShield header volume (`data1.hdr`): the common header, the cabinet descriptor, the directory and file
//! tables, the file descriptors of both layouts (major ≤ 5: variable 0x3A-byte records through the file table; major ≥
//! 6: packed 0x57-byte records at `file_table_offset2`).
//!
//! All little-endian; offsets relative to the start of the header volume. Strings are NUL-terminated cp1252 below major
//! 17 and UTF-16LE from major 17 (IS 2011): an ANSI reader yields one-character names there, the reference tools'
//! extractor's defect on RH-125 Care 10.11 (`utf16-names-as-cp1252` in `tests/golden/python-defects.md`).

use alloc::vec::Vec;

use ngfxe_bytes::endian::{bytes_at, le_u16, le_u32, le_u64};
use ngfxe_fw_core::entry::{Name, NameEnc};
use ngfxe_fw_core::read::bad;
use ngfxe_fw_core::{Error, Limits};

use super::ISC;
use crate::read::{cstr, wstr};

/// `ISc(` as a little-endian dword.
pub const SIGNATURE: u32 = 0x2863_5349;
/// The common header's length.
pub(crate) const COMMON_HEADER_LEN: usize = 20;
/// File flag: the file continues in the next volume.
pub const FILE_SPLIT: u16 = 0x0001;
/// File flag: the InstallShield byte scrambler applies (never set in 426,283 archive descriptors).
pub const FILE_OBFUSCATED: u16 = 0x0002;
/// File flag: chunked raw DEFLATE.
pub const FILE_COMPRESSED: u16 = 0x0004;
/// File flag: a placeholder with no data.
pub const FILE_INVALID: u16 = 0x0008;
/// Link flag: the descriptor is an alias of `link_previous`.
pub const LINK_PREV: u8 = 0x01;
/// The packed descriptor length (major ≥ 6).
const DESC_V6: usize = 0x57;
/// The variable descriptor length (major ≤ 5).
const DESC_V5: usize = 0x3A;
/// The longest string read.
const STRING_MAX: usize = 4096;

/// The version dword → the "major" of unshield: `0x0100600C` → 6, `0x01007000` → 7, `0x01009500` → 9, `0x020004B0` →
/// 12, `0x02000640` → 16, `0x040006A4` → 17; anything else 0 (the 5 layout).
#[must_use]
pub fn major(version: u32) -> u32 {
    match version >> 24 {
        1 => (version >> 12) & 0xF,
        2 | 4 => (version & 0xFFFF) / 100,
        _ => 0,
    }
}

/// The 20-byte header every volume starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommonHeader {
    /// The version dword.
    pub version: u32,
    /// `volume_info` (0 in all measured).
    pub volume_info: u32,
    /// Where the cabinet descriptor starts (0x200 in 1,891/1,891 sets).
    pub cab_descriptor_offset: u32,
    /// Its size: non-zero only in the header volume.
    pub cab_descriptor_size: u32,
}

/// The common header at the start of `b`, when it carries the `ISc(` signature.
#[must_use]
pub fn common_header(b: &[u8]) -> Option<CommonHeader> {
    if le_u32(b, 0)? != SIGNATURE {
        return None;
    }
    Some(CommonHeader {
        version: le_u32(b, 4)?,
        volume_info: le_u32(b, 8)?,
        cab_descriptor_offset: le_u32(b, 12)?,
        cab_descriptor_size: le_u32(b, 16)?,
    })
}

/// One file descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDescriptor {
    /// Its index in the file table.
    pub index: u32,
    /// `FILE_*` flags.
    pub flags: u16,
    /// The expanded size.
    pub expanded: u64,
    /// The compressed size.
    pub compressed: u64,
    /// Where the data starts in its volume (0: not in the cabinet).
    pub data_offset: u64,
    /// The MD5 of the expanded data (major ≥ 5).
    pub md5: Option<[u8; 16]>,
    /// The name's offset in the file table (0: no name).
    pub name_offset: u32,
    /// The name, when `name_offset` is non-zero.
    pub name: Option<Name>,
    /// The directory index.
    pub dir: u16,
    /// `link_previous`.
    pub link_prev: u32,
    /// `link_next`.
    pub link_next: u32,
    /// The link flags: [`LINK_PREV`]; `0x02` when another descriptor aliases this one (not read).
    pub link_flags: u8,
    /// The volume (1-based `dataN.cab`; 0 below major 6, where the volume headers decide).
    pub volume: u16,
    /// The file version `(MS, LS)` (major ≥ 6, 0 for data files).
    pub file_version: Option<(u32, u32)>,
    /// The Win32 attributes (major ≥ 6).
    pub attributes: Option<u32>,
    /// The DOS date and time (major ≥ 6).
    pub dos_date_time: Option<(u16, u16)>,
}

impl FileDescriptor {
    /// Whether the descriptor has no data of its own: an `INVALID` placeholder, a zero data offset (the
    /// self-referencing Disk1 entries) or no name (the reference tools' extractor's own rule).
    #[must_use]
    pub fn is_placeholder(&self) -> bool {
        self.flags & FILE_INVALID != 0 || self.data_offset == 0 || self.name.as_ref().is_none_or(|n| n.raw().is_empty())
    }

    /// Whether it is an alias of `link_prev`.
    #[must_use]
    pub fn is_alias(&self) -> bool {
        self.link_flags & LINK_PREV != 0
    }
}

/// The parsed header volume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The common header.
    pub common: CommonHeader,
    /// The major (see [`major`]).
    pub major: u32,
    /// Whether strings are UTF-16LE (major ≥ 17).
    pub unicode: bool,
    /// `file_table_offset` (relative to the descriptor).
    pub file_table_offset: u32,
    /// `file_table_size`.
    pub file_table_size: u32,
    /// `directory_count`.
    pub directory_count: u32,
    /// `file_count`.
    pub file_count: u32,
    /// `file_table_offset2` (relative to the file table; 8 … 1,880 measured, so always read).
    pub file_table_offset2: u32,
    /// The directory names (`None` where a name does not parse).
    pub dirs: Vec<Option<Name>>,
    /// The file descriptors, in table order.
    pub files: Vec<FileDescriptor>,
}

impl Header {
    /// The string encoding.
    #[must_use]
    pub fn encoding(&self) -> NameEnc {
        if self.unicode {
            NameEnc::Utf16Le
        } else {
            NameEnc::Cp1252
        }
    }

    /// Parses a header volume. Counts are checked against the bytes present and `limits.max_entries` before any
    /// table is allocated.
    ///
    /// # Errors
    /// `Error::Format` (`installer.isc`) for a missing signature, a descriptor or table outside the volume, a
    /// data volume given as the header (descriptor size 0); `Error::Limit` for more files than the limit.
    pub fn parse(b: &[u8], limits: &Limits) -> Result<Header, Error> {
        let common = common_header(b).ok_or_else(|| bad(ISC, 0, "ISc( signature"))?;
        if common.cab_descriptor_size == 0 {
            return Err(bad(ISC, 16, "cab_descriptor_size (a data volume, not the header)"));
        }
        let major = major(common.version);
        let unicode = major >= 17;
        let cdo = usize::try_from(common.cab_descriptor_offset).map_err(|_| bad(ISC, 12, "cab_descriptor_offset"))?;
        let d = |off: usize, field: &'static str| -> Result<u32, Error> {
            cdo.checked_add(off)
                .and_then(|at| le_u32(b, at))
                .ok_or_else(|| bad(ISC, (cdo as u64).saturating_add(off as u64), field))
        };
        let file_table_offset = d(0x0C, "file_table_offset")?;
        let file_table_size = d(0x14, "file_table_size")?;
        let directory_count = d(0x1C, "directory_count")?;
        let file_count = d(0x28, "file_count")?;
        let file_table_offset2 = d(0x2C, "file_table_offset2")?;
        limits.check_entries(u64::from(file_count))?;
        let ftb = cdo
            .checked_add(file_table_offset as usize)
            .filter(|&t| t <= b.len())
            .ok_or_else(|| bad(ISC, (cdo as u64).saturating_add(0x0C), "file_table_offset"))?;
        let ft_words = if major <= 5 {
            u64::from(directory_count).saturating_add(u64::from(file_count))
        } else {
            u64::from(directory_count)
        };
        if ft_words.saturating_mul(4) > b.len().saturating_sub(ftb) as u64 {
            return Err(bad(ISC, ftb as u64, "file table (counts past the volume)"));
        }
        let word = |i: u64| -> u32 { le_u32(b, ftb.saturating_add((i as usize).saturating_mul(4))).unwrap_or(0) };
        let string = |rel: u32| -> Option<Name> {
            let at = ftb.checked_add(rel as usize)?;
            let raw = if unicode {
                wstr(b, at, STRING_MAX)?.0
            } else {
                cstr(b, at, STRING_MAX)?.0
            };
            Some(Name::decode(
                raw,
                if unicode { NameEnc::Utf16Le } else { NameEnc::Cp1252 },
            ))
        };
        let mut dirs = Vec::new();
        dirs.try_reserve_exact(directory_count as usize)
            .map_err(|_| Error::NoMem {
                wanted: u64::from(directory_count),
            })?;
        for i in 0..u64::from(directory_count) {
            dirs.push(string(word(i)));
        }
        let mut files = Vec::new();
        files.try_reserve_exact(file_count as usize).map_err(|_| Error::NoMem {
            wanted: u64::from(file_count),
        })?;
        if major >= 6 {
            let base = ftb
                .checked_add(file_table_offset2 as usize)
                .ok_or_else(|| bad(ISC, ftb as u64, "file_table_offset2"))?;
            let need = (file_count as usize)
                .checked_mul(DESC_V6)
                .and_then(|n| base.checked_add(n));
            if need.is_none_or(|end| end > b.len()) {
                return Err(bad(ISC, base as u64, "file descriptors (past the volume)"));
            }
            for i in 0..file_count {
                let p = base.saturating_add((i as usize).saturating_mul(DESC_V6));
                let r = b
                    .get(p..p.saturating_add(DESC_V6))
                    .ok_or_else(|| bad(ISC, p as u64, "file descriptor"))?;
                let name_offset = le_u32(r, 0x3A).unwrap_or(0);
                let md5 = bytes_at(r, 0x1A).unwrap_or([0; 16]);
                files.push(FileDescriptor {
                    index: i,
                    flags: le_u16(r, 0).unwrap_or(0),
                    expanded: le_u64(r, 0x02).unwrap_or(0),
                    compressed: le_u64(r, 0x0A).unwrap_or(0),
                    data_offset: le_u64(r, 0x12).unwrap_or(0),
                    md5: Some(md5),
                    name_offset,
                    name: if name_offset == 0 { None } else { string(name_offset) },
                    dir: le_u16(r, 0x3E).unwrap_or(0),
                    link_prev: le_u32(r, 0x4C).unwrap_or(0),
                    link_next: le_u32(r, 0x50).unwrap_or(0),
                    link_flags: r.get(0x54).copied().unwrap_or(0),
                    volume: le_u16(r, 0x55).unwrap_or(0),
                    file_version: Some((le_u32(r, 0x2A).unwrap_or(0), le_u32(r, 0x2E).unwrap_or(0))),
                    attributes: le_u32(r, 0x40),
                    dos_date_time: Some((le_u16(r, 0x44).unwrap_or(0), le_u16(r, 0x46).unwrap_or(0))),
                });
            }
        } else {
            for i in 0..file_count {
                let rel = word(u64::from(directory_count).saturating_add(u64::from(i)));
                let p = ftb
                    .checked_add(rel as usize)
                    .filter(|p| p.checked_add(DESC_V5).is_some_and(|e| e <= b.len()))
                    .ok_or_else(|| bad(ISC, ftb as u64, "file descriptor (major <= 5)"))?;
                let r = b
                    .get(p..p.saturating_add(DESC_V5))
                    .ok_or_else(|| bad(ISC, p as u64, "file descriptor"))?;
                let name_offset = le_u32(r, 0).unwrap_or(0);
                let md5 = (major == 5).then(|| bytes_at(r, 0x2A).unwrap_or([0; 16]));
                files.push(FileDescriptor {
                    index: i,
                    flags: le_u16(r, 8).unwrap_or(0),
                    expanded: u64::from(le_u32(r, 10).unwrap_or(0)),
                    compressed: u64::from(le_u32(r, 14).unwrap_or(0)),
                    data_offset: u64::from(le_u32(r, 0x26).unwrap_or(0)),
                    md5,
                    name_offset,
                    name: if name_offset == 0 { None } else { string(name_offset) },
                    dir: le_u16(r, 4).unwrap_or(0),
                    link_prev: 0,
                    link_next: 0,
                    link_flags: 0,
                    volume: 0,
                    file_version: None,
                    attributes: None,
                    dos_date_time: None,
                });
            }
        }
        Ok(Header {
            common,
            major,
            unicode,
            file_table_offset,
            file_table_size,
            directory_count,
            file_count,
            file_table_offset2,
            dirs,
            files,
        })
    }

    /// Directory `i`'s name.
    #[must_use]
    pub fn dir_name(&self, i: u16) -> Option<&Name> {
        self.dirs.get(usize::from(i)).and_then(Option::as_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::major;

    #[test]
    fn majors_as_measured() {
        assert_eq!(major(0x0100_600C), 6);
        assert_eq!(major(0x0100_7000), 7);
        assert_eq!(major(0x0100_9500), 9);
        assert_eq!(major(0x0200_04B0), 12);
        assert_eq!(major(0x0200_0640), 16);
        assert_eq!(major(0x0400_06A4), 17);
        assert_eq!(major(0x0300_0001), 0);
    }
}
