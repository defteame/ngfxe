// SPDX-License-Identifier: MPL-2.0

//! ROFS and ROFx images (`symbian.rofs`, `symbian.rofx`), little-endian, laid out as the EPL `rofs.h` declares them:
//!
//! ```text
//! TRofsHeader (0x30)  'ROFS' | 'ROFx' · u8 iHeaderSize · u8 iReserved · u16 iRofsFormatVersion (0x200)
//!                     · u32 iDirTreeOffset · u32 iDirTreeSize · u32 iDirFileEntriesOffset · u32 iDirFileEntriesSize
//!                     · i64 iTime · TVersion iImageVersion · u32 iImageSize · u32 iCheckSum · u32 iMaxImageSize
//! TRofsDir            u16 iStructSize · u8 pad · u8 iFirstEntryOffset · u32 iFileBlockAddress · u32 iFileBlockSize
//!                     · the subdirectories' TRofsEntry up to iStructSize
//! TRofsEntry          u16 iStructSize · u8 iUids[16] · u8 iNameOffset · u8 iAtt · u32 iFileSize · u32 iFileAddress
//!                     · u8 iAttExtra · u8 iNameLength · u16 iName[iNameLength]
//! ```
//!
//! A directory's subdirectory entries live in its block (`iFileAddress` → the child `TRofsDir`), its files in the
//! separate file block. Offsets are the image's own for `ROFS`; for `ROFx` they are absolute in the space the core
//! ROFS starts (the ROFx at `core.iMaxImageSize`), so the listing is given the image's origin in that
//! space ([`origin`] measures it from the header). An entry whose address is `0xFFFFFFFF` is a hidden file.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32, le_u64};
use ngfxe_fw_core::Endian;
use ngfxe_fw_core::entry::{OddByte, utf16_lossy};

use crate::rom::Version;

/// The header's size.
pub const HEADER_LEN: usize = 0x30;
/// The deepest directory accepted.
pub const DEPTH_MAX: usize = 40;

/// A `TRofsHeader`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RofsHeader {
    /// `ROFx` (an extension) rather than `ROFS`.
    pub extension: bool,
    /// `iHeaderSize`.
    pub header_size: u8,
    /// `iRofsFormatVersion`.
    pub format_version: u16,
    /// `iDirTreeOffset`.
    pub dir_tree_offset: u32,
    /// `iDirTreeSize`.
    pub dir_tree_size: u32,
    /// `iDirFileEntriesOffset`.
    pub file_entries_offset: u32,
    /// `iDirFileEntriesSize`.
    pub file_entries_size: u32,
    /// `iTime`.
    pub time: i64,
    /// `iImageVersion`.
    pub image_version: Version,
    /// `iImageSize`.
    pub image_size: u32,
    /// `iCheckSum`.
    pub checksum: u32,
    /// `iMaxImageSize`.
    pub max_image_size: u32,
}

impl RofsHeader {
    /// Reads a header at the start of `b`.
    #[must_use]
    pub fn parse(b: &[u8]) -> Option<RofsHeader> {
        let extension = match b.get(..4)? {
            b"ROFS" => false,
            b"ROFx" => true,
            _ => return None,
        };
        let header_size = *b.get(4)?;
        if usize::from(header_size) < HEADER_LEN {
            return None;
        }
        Some(RofsHeader {
            extension,
            header_size,
            format_version: le_u16(b, 6)?,
            dir_tree_offset: le_u32(b, 8)?,
            dir_tree_size: le_u32(b, 0x0C)?,
            file_entries_offset: le_u32(b, 0x10)?,
            file_entries_size: le_u32(b, 0x14)?,
            time: i64::from_le_bytes(le_u64(b, 0x18)?.to_le_bytes()),
            image_version: Version {
                major: *b.get(0x20)?,
                minor: *b.get(0x21)?,
                build: le_u16(b, 0x22)?,
            },
            image_size: le_u32(b, 0x24)?,
            checksum: le_u32(b, 0x28)?,
            max_image_size: le_u32(b, 0x2C)?,
        })
    }
}

/// The address of the image's first byte in the space its offsets count in: 0 for `ROFS`; for `ROFx` the directory
/// tree's offset less the header, the tree's measured place right after the header (`0x012D4030 =
/// core.iMaxImageSize + 0x30`; the BB5 corpus's 543 ROFx: `0x013EFC30`, among them images larger than the
/// tree's offset, so its lying inside the image says nothing). A standalone ROFx, its tree at `0x30`, counts from 0.
#[must_use]
pub fn origin(h: &RofsHeader) -> u32 {
    if h.extension {
        h.dir_tree_offset.saturating_sub(u32::from(h.header_size))
    } else {
        0
    }
}

/// One entry of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RofsEntry {
    /// The path, `/`-separated.
    pub path: String,
    /// Whether it is a directory.
    pub dir: bool,
    /// `iFileSize` (for an EKA1-era compressed executable, the uncompressed size).
    pub size: u32,
    /// `iFileAddress` in the image (the origin removed); `u32::MAX` for a hidden file.
    pub address: u32,
    /// `iAtt`.
    pub att: u8,
    /// `iAttExtra` (inverted flags).
    pub att_extra: u8,
    /// The first UID (of the three `iUids` carries).
    pub uid1: u32,
}

/// Why a listing stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stop {
    /// A block outside the image.
    Outside {
        /// The block's offset in the image.
        at: u32,
    },
    /// A directory reached twice.
    Loop {
        /// The block's offset.
        at: u32,
    },
    /// A size out of bounds.
    Malformed {
        /// The block's offset.
        at: u32,
    },
    /// Deeper than [`DEPTH_MAX`].
    Depth {
        /// The block's offset.
        at: u32,
    },
    /// More entries than the limit.
    Limit,
}

/// A walked ROFS tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The entries, directory before children.
    pub entries: Vec<RofsEntry>,
    /// Where the walk could not go on.
    pub stop: Option<Stop>,
    /// Hidden files (`iFileAddress` = `0xFFFFFFFF`).
    pub hidden: usize,
}

impl Listing {
    /// The files.
    pub fn files(&self) -> impl Iterator<Item = &RofsEntry> {
        self.entries.iter().filter(|e| !e.dir)
    }
}

/// A `TRofsEntry`'s fields: `iStructSize`, `iUids`, `iAtt`, `iFileSize`, `iFileAddress`, `iAttExtra` and the name.
type RawEntry = (u16, [u8; 16], u8, u32, u32, u8, String);

/// One `TRofsEntry` at `p` of `b`.
fn entry(b: &[u8], p: usize) -> Option<RawEntry> {
    let size = le_u16(b, p)?;
    let uids: [u8; 16] = b.get(p.checked_add(2)?..p.checked_add(18)?)?.try_into().ok()?;
    let att = *b.get(p.checked_add(19)?)?;
    let file_size = le_u32(b, p.checked_add(20)?)?;
    let addr = le_u32(b, p.checked_add(24)?)?;
    let att_extra = *b.get(p.checked_add(28)?)?;
    let nl = usize::from(*b.get(p.checked_add(29)?)?);
    let raw = b.get(p.checked_add(30)?..p.checked_add(30)?.checked_add(nl.checked_mul(2)?)?)?;
    let name = utf16_lossy(raw, Endian::Little, OddByte::Drop);
    Some((size, uids, att, file_size, addr, att_extra, name))
}

struct Walker<'a> {
    b: &'a [u8],
    origin: u32,
    out: Listing,
    visited: Vec<u32>,
    max: usize,
}

impl Walker<'_> {
    fn stop(&mut self, s: Stop) {
        if self.out.stop.is_none() {
            self.out.stop = Some(s);
        }
    }

    /// An image offset from a space address.
    fn off(&self, addr: u32) -> Option<usize> {
        usize::try_from(addr.checked_sub(self.origin)?).ok()
    }

    /// Walks the entries in `[start, end)` of the image; `dirs` collects subdirectories.
    fn entries(&mut self, start: usize, end: usize, prefix: &str, dirs: &mut Vec<(u32, String)>) -> bool {
        let mut p = start;
        while p.saturating_add(30) <= end {
            let Some((size, uids, att, file_size, addr, att_extra, name)) = entry(self.b, p) else {
                return false;
            };
            if size < 30 {
                return false;
            }
            let path = if prefix.is_empty() {
                name
            } else {
                alloc::format!("{prefix}/{name}")
            };
            let dir = att & 0x10 != 0;
            if self.out.entries.len() >= self.max {
                self.stop(Stop::Limit);
                return true;
            }
            if dir {
                dirs.push((addr, path.clone()));
            } else if addr == u32::MAX {
                self.out.hidden = self.out.hidden.saturating_add(1);
            }
            self.out.entries.push(RofsEntry {
                path,
                dir,
                size: file_size,
                address: if addr == u32::MAX {
                    addr
                } else {
                    addr.wrapping_sub(self.origin)
                },
                att,
                att_extra,
                uid1: le_u32(&uids, 0).unwrap_or(0),
            });
            p = p.saturating_add((usize::from(size) + 3) & !3);
        }
        true
    }

    fn dir(&mut self, addr: u32, prefix: &str, depth: usize) {
        if self.out.stop.is_some() {
            return;
        }
        let Some(at) = self.off(addr) else {
            return self.stop(Stop::Outside { at: addr });
        };
        let at32 = u32::try_from(at).unwrap_or(u32::MAX);
        if depth > DEPTH_MAX {
            return self.stop(Stop::Depth { at: at32 });
        }
        if self.visited.contains(&addr) {
            return self.stop(Stop::Loop { at: at32 });
        }
        self.visited.push(addr);
        let (Some(size), Some(&first), Some(fb), Some(fbs)) = (
            le_u16(self.b, at),
            self.b.get(at.saturating_add(3)),
            le_u32(self.b, at.saturating_add(4)),
            le_u32(self.b, at.saturating_add(8)),
        ) else {
            return self.stop(Stop::Outside { at: at32 });
        };
        let end = at.saturating_add(usize::from(size));
        if end > self.b.len() || usize::from(first) < 12 {
            return self.stop(Stop::Malformed { at: at32 });
        }
        let mut subdirs = Vec::new();
        if !self.entries(at.saturating_add(usize::from(first)), end, prefix, &mut subdirs) {
            return self.stop(Stop::Malformed { at: at32 });
        }
        if fbs > 0 {
            match self.off(fb) {
                Some(f) if f.saturating_add(fbs as usize) <= self.b.len() => {
                    let mut none = Vec::new();
                    if !self.entries(f, f.saturating_add(fbs as usize), prefix, &mut none) {
                        return self.stop(Stop::Malformed {
                            at: u32::try_from(f).unwrap_or(u32::MAX),
                        });
                    }
                }
                _ => return self.stop(Stop::Outside { at: fb }),
            }
        }
        for (addr, path) in subdirs {
            self.dir(addr, &path, depth.saturating_add(1));
        }
    }
}

/// Lists the image `b` (starting with its header `h`), whose first byte is at `origin` of the offsets' space.
#[must_use]
pub fn listing(b: &[u8], h: &RofsHeader, origin: u32, max_entries: usize) -> Listing {
    let mut w = Walker {
        b,
        origin,
        out: Listing::default(),
        visited: Vec::new(),
        max: max_entries,
    };
    w.dir(h.dir_tree_offset, "", 0);
    w.out
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec::Vec;

    use super::{RofsHeader, Stop, listing, origin};

    fn rofs_entry(out: &mut Vec<u8>, att: u8, size: u32, addr: u32, name: &str) {
        let start = out.len();
        let total = 30 + name.len() * 2;
        out.extend_from_slice(&(total as u16).to_le_bytes());
        out.extend_from_slice(&[0x79, 0, 0, 0x10]);
        out.extend_from_slice(&[0; 12]);
        out.push(0x1E);
        out.push(att);
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&addr.to_le_bytes());
        out.push(0xFF);
        out.push(name.len() as u8);
        for u in name.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        while !(out.len() - start).is_multiple_of(4) {
            out.push(0);
        }
    }

    /// A ROFS (or ROFx at `org`) with a root holding `sys` and a file, `sys` holding one file.
    fn image(tag: &[u8; 4], org: u32) -> Vec<u8> {
        let mut b = alloc::vec![0u8; 0x400];
        b[..4].copy_from_slice(tag);
        b[4] = 0x30;
        b[6..8].copy_from_slice(&0x200u16.to_le_bytes());
        b[8..12].copy_from_slice(&(org + 0x30).to_le_bytes());
        // root dir at 0x30: its block holds the `sys` entry; files at 0x100
        let mut sub = Vec::new();
        rofs_entry(&mut sub, 0x10, 0, org + 0x80, "sys");
        let root_size = 12 + sub.len();
        b[0x30..0x32].copy_from_slice(&(root_size as u16).to_le_bytes());
        b[0x33] = 12;
        b[0x34..0x38].copy_from_slice(&(org + 0x100).to_le_bytes());
        let mut files = Vec::new();
        rofs_entry(&mut files, 0x01, 7, org + 0x200, "a.txt");
        b[0x38..0x3C].copy_from_slice(&(files.len() as u32).to_le_bytes());
        b[0x3C..0x3C + sub.len()].copy_from_slice(&sub);
        b[0x100..0x100 + files.len()].copy_from_slice(&files);
        // `sys` at 0x80: no subdirectories, one file at 0x180
        b[0x80..0x82].copy_from_slice(&12u16.to_le_bytes());
        b[0x83] = 12;
        b[0x84..0x88].copy_from_slice(&(org + 0x180).to_le_bytes());
        let mut f2 = Vec::new();
        rofs_entry(&mut f2, 0x01, 9, u32::MAX, "hidden.dll");
        b[0x88..0x8C].copy_from_slice(&(f2.len() as u32).to_le_bytes());
        b[0x180..0x180 + f2.len()].copy_from_slice(&f2);
        b
    }

    #[test]
    fn rofs_and_rofx_list_their_trees() {
        for (tag, org) in [(b"ROFS", 0u32), (b"ROFx", 0x0100_0000)] {
            let b = image(tag, org);
            let h = RofsHeader::parse(&b).unwrap();
            assert_eq!(h.extension, org != 0);
            let o = origin(&h);
            assert_eq!(o, org);
            let l = listing(&b, &h, o, 100);
            assert_eq!(l.stop, None, "{l:?}");
            let paths: Vec<&str> = l.entries.iter().map(|e| e.path.as_str()).collect();
            assert_eq!(paths, ["sys", "a.txt", "sys/hidden.dll"]);
            assert_eq!(l.entries[1].address, 0x200);
            assert_eq!((l.hidden, l.files().count()), (1, 2));
            assert_eq!(l.entries[1].uid1, 0x1000_0079);
        }
        assert!(RofsHeader::parse(b"ROFZ").is_none());
    }

    #[test]
    fn a_rofx_larger_than_its_trees_offset_still_counts_from_its_core() {
        // the corpus's customised variants: 21 MB of image, the tree at 0x013EFC30 of the core's space
        let org = 0x013E_FC00u32;
        let mut b = image(b"ROFx", org);
        b.resize(0x0150_0000, 0);
        let h = RofsHeader::parse(&b).unwrap();
        assert!(h.dir_tree_offset as usize <= b.len());
        assert_eq!(origin(&h), org);
        let l = listing(&b, &h, org, 100);
        assert_eq!((l.stop, l.files().count()), (None, 2));
    }

    #[test]
    fn broken_trees_stop_with_a_reason() {
        let mut b = image(b"ROFS", 0);
        b[0x81] = 0xFF; // `sys` block size far past the image
        b[0x80] = 0xFF;
        let h = RofsHeader::parse(&b).unwrap();
        let l = listing(&b, &h, 0, 100);
        assert_eq!(l.stop, Some(Stop::Malformed { at: 0x80 }));
        let l = listing(&b, &h, 0, 1);
        assert_eq!(l.stop, Some(Stop::Limit));
    }
}
