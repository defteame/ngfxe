// SPDX-License-Identifier: MPL-2.0

//! ROM directories: the root directory list and the `TRomDir`/`TRomEntry` tree, walked over a virtual memory of one or
//! more windows (a core ROM, its continuation in another partition, an extension ROM).
//!
//! ```text
//! TRomRootDirectoryList { i32 iNumRootDirs; { u32 iHardwareVariant; u32 iAddressLin; } [iNumRootDirs] }
//! TRomDir   { i32 iSize /* bytes of the entry list */; TRomEntry entries[...] (each 4-aligned) }
//! TRomEntry { i32 iSize; u32 iAddressLin; u8 iAtt; u8 iNameLength; u16 iName[iNameLength] /* UTF-16LE */ }
//! ```
//!
//! A directory entry has `iAtt & 0x10`. The walk stops, and says where, at the first directory it cannot read (an
//! address in no window: a region not given, or the compressed part of a demand-paged ROM), a loop, a size out of
//! bounds or more entries than the limit; never a guess.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::Endian;
use ngfxe_fw_core::entry::{OddByte, utf16_lossy};

/// The deepest directory accepted.
pub const DEPTH_MAX: usize = 40;
/// The largest directory block accepted (1 MiB).
pub const DIR_MAX: u32 = 1 << 20;
/// The most root directories accepted.
pub const ROOTS_MAX: u32 = 16;

/// One window of a virtual memory: `bytes` at virtual address `base`.
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    /// The virtual address of `bytes[0]`.
    pub base: u32,
    /// The bytes.
    pub bytes: &'a [u8],
}

/// A virtual memory of windows (the first that holds a range answers).
#[derive(Clone, Debug, Default)]
pub struct VMem<'a> {
    /// The windows.
    pub windows: Vec<Window<'a>>,
}

impl<'a> VMem<'a> {
    /// A memory of one window.
    #[must_use]
    pub fn one(base: u32, bytes: &'a [u8]) -> Self {
        VMem {
            windows: alloc::vec![Window { base, bytes }],
        }
    }

    /// `len` bytes at virtual address `addr`, when one window holds them all.
    #[must_use]
    pub fn read(&self, addr: u32, len: usize) -> Option<&'a [u8]> {
        self.windows.iter().find_map(|w| {
            let off = usize::try_from(addr.checked_sub(w.base)?).ok()?;
            w.bytes.get(off..off.checked_add(len)?)
        })
    }
}

/// One entry of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RomEntry {
    /// The path, `/`-separated, from the root.
    pub path: String,
    /// Whether it is a directory.
    pub dir: bool,
    /// `iSize` (a file's length; a directory's `TRomDir` size is not kept).
    pub size: u32,
    /// `iAddressLin`.
    pub address: u32,
    /// `iAtt`.
    pub att: u8,
}

/// Why a walk stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stop {
    /// A directory at an address no window holds.
    Unmapped {
        /// The address.
        at: u32,
    },
    /// A directory reached twice.
    Loop {
        /// The address.
        at: u32,
    },
    /// A size or count out of bounds.
    Malformed {
        /// The address.
        at: u32,
    },
    /// Deeper than [`DEPTH_MAX`].
    Depth {
        /// The address.
        at: u32,
    },
    /// More entries than the limit.
    Limit,
}

/// A walked ROM tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The hardware variants of the root list.
    pub hw_variants: Vec<u32>,
    /// The entries, in directory order (a directory before its children).
    pub entries: Vec<RomEntry>,
    /// The first place the walk could not go on from.
    pub stop: Option<Stop>,
    /// Directory blocks walked.
    pub dirs: usize,
}

impl Listing {
    /// The files.
    pub fn files(&self) -> impl Iterator<Item = &RomEntry> {
        self.entries.iter().filter(|e| !e.dir)
    }
}

struct Walker<'m, 'a> {
    vm: &'m VMem<'a>,
    out: Listing,
    visited: Vec<u32>,
    max_entries: usize,
}

impl Walker<'_, '_> {
    fn stop(&mut self, s: Stop) {
        if self.out.stop.is_none() {
            self.out.stop = Some(s);
        }
    }

    fn dir(&mut self, at: u32, prefix: &str, depth: usize) {
        if self.out.stop.is_some() {
            return;
        }
        if depth > DEPTH_MAX {
            return self.stop(Stop::Depth { at });
        }
        if self.visited.contains(&at) {
            return self.stop(Stop::Loop { at });
        }
        self.visited.push(at);
        let Some(size) = self.vm.read(at, 4).and_then(|b| le_u32(b, 0)) else {
            return self.stop(Stop::Unmapped { at });
        };
        if size > DIR_MAX {
            return self.stop(Stop::Malformed { at });
        }
        let Some(body) = at.checked_add(4).and_then(|a| self.vm.read(a, size as usize)) else {
            return self.stop(Stop::Unmapped { at });
        };
        self.out.dirs = self.out.dirs.saturating_add(1);
        let mut p = 0usize;
        let mut subdirs = Vec::new();
        while p.saturating_add(10) <= body.len() {
            // the entry: size, address, attributes, the name's length in UTF-16 units, the name
            let e = body.get(p..).unwrap_or_default();
            let (Some(esz), Some(addr), Some(&att), Some(&nl)) = (le_u32(e, 0), le_u32(e, 4), e.get(8), e.get(9))
            else {
                break;
            };
            let name_len = usize::from(nl) * 2;
            let Some(raw) = e.get(10..).and_then(|r| r.get(..name_len)) else {
                return self.stop(Stop::Malformed { at });
            };
            let name = utf16_lossy(raw, Endian::Little, OddByte::Drop);
            let path = if prefix.is_empty() {
                name
            } else {
                alloc::format!("{prefix}/{name}")
            };
            let dir = att & 0x10 != 0;
            if self.out.entries.len() >= self.max_entries {
                return self.stop(Stop::Limit);
            }
            if dir {
                subdirs.push((addr, path.clone()));
            }
            self.out.entries.push(RomEntry {
                path,
                dir,
                size: esz,
                address: addr,
                att,
            });
            p = p.saturating_add(10).saturating_add(name_len).next_multiple_of(4);
        }
        for (addr, path) in subdirs {
            self.dir(addr, &path, depth.saturating_add(1));
        }
    }
}

/// Walks the tree whose root directory list is at `root_list`, keeping at most `max_entries` entries. With several
/// root directories (hardware variants), each tree's paths start with `hw-<variant>`.
#[must_use]
pub fn walk(vm: &VMem<'_>, root_list: u32, max_entries: usize) -> Listing {
    let mut w = Walker {
        vm,
        out: Listing::default(),
        visited: Vec::new(),
        max_entries,
    };
    let Some(n) = vm.read(root_list, 4).and_then(|b| le_u32(b, 0)) else {
        w.stop(Stop::Unmapped { at: root_list });
        return w.out;
    };
    if n == 0 || n > ROOTS_MAX {
        w.stop(Stop::Malformed { at: root_list });
        return w.out;
    }
    let Some(list) = root_list
        .checked_add(4)
        .and_then(|a| vm.read(a, usize::try_from(n).unwrap_or(0).saturating_mul(8)))
    else {
        w.stop(Stop::Unmapped { at: root_list });
        return w.out;
    };
    let roots: Vec<(u32, u32)> = list
        .chunks_exact(8)
        .filter_map(|c| Some((le_u32(c, 0)?, le_u32(c, 4)?)))
        .collect();
    w.out.hw_variants = roots.iter().map(|r| r.0).collect();
    let many = roots.len() > 1;
    for (hw, dir) in roots {
        let prefix = if many {
            alloc::format!("hw-{hw:08x}")
        } else {
            String::new()
        };
        w.dir(dir, &prefix, 0);
    }
    w.out
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec::Vec;

    use super::{Stop, VMem, walk};

    fn entry(out: &mut Vec<u8>, size: u32, addr: u32, att: u8, name: &str) {
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&addr.to_le_bytes());
        out.push(att);
        out.push(name.len() as u8);
        for u in name.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    fn dir_at(img: &mut [u8], off: usize, entries: &[u8]) {
        img[off..off + 4].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        img[off + 4..off + 4 + entries.len()].copy_from_slice(entries);
    }

    #[test]
    fn a_two_level_tree_walks_and_loops_and_holes_stop_it() {
        let base = 0x8000_0000u32;
        let mut img = alloc::vec![0u8; 0x400];
        // root list at 0x10: one root dir at 0x40
        img[0x10..0x14].copy_from_slice(&1u32.to_le_bytes());
        img[0x14..0x18].copy_from_slice(&7u32.to_le_bytes());
        img[0x18..0x1C].copy_from_slice(&(base + 0x40).to_le_bytes());
        let mut root = Vec::new();
        entry(&mut root, 0, base + 0x100, 0x11, "sys");
        entry(&mut root, 5, base + 0x300, 0x01, "a.txt");
        dir_at(&mut img, 0x40, &root);
        let mut sys = Vec::new();
        entry(&mut sys, 9, base + 0x310, 0x81, "k.exe");
        dir_at(&mut img, 0x100, &sys);
        let vm = VMem::one(base, &img);
        let l = walk(&vm, base + 0x10, 100);
        assert_eq!(l.stop, None, "{l:?}");
        let paths: Vec<&str> = l.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["sys", "a.txt", "sys/k.exe"]);
        assert_eq!(l.files().count(), 2);
        assert_eq!(l.hw_variants, [7]);
        // a directory pointing back at the root: a loop, reported
        let mut sys = Vec::new();
        entry(&mut sys, 0, base + 0x40, 0x10, "up");
        dir_at(&mut img, 0x100, &sys);
        let vm = VMem::one(base, &img);
        assert_eq!(walk(&vm, base + 0x10, 100).stop, Some(Stop::Loop { at: base + 0x40 }));
        // a directory outside the window: unmapped, with its address
        let mut root = Vec::new();
        entry(&mut root, 0, base + 0x9000, 0x10, "far");
        dir_at(&mut img, 0x40, &root);
        let vm = VMem::one(base, &img);
        assert_eq!(
            walk(&vm, base + 0x10, 100).stop,
            Some(Stop::Unmapped { at: base + 0x9000 })
        );
        assert_eq!(
            walk(&vm, base + 0x2000, 100).stop,
            Some(Stop::Unmapped { at: base + 0x2000 })
        );
    }
}
