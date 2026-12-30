// SPDX-License-Identifier: MPL-2.0

//! The ROM drive of a phone that starts from images in a DiskOnChip (the 9500, the 7710), as its file server puts it
//! together:
//!
//! - the core ROM and the language's extension ROM, whose tree names the core's files too, as in the other phones' flash;
//! - the core's ROFS and, behind it, the ROFx with the languages' files, whose tree names the core's files too. The ROFx
//!   starts where the ROFS's header says the core may end, and its addresses count from the ROFS's start. Without a ROFx the
//!   tree is the ROFS's own.
//!
//! \[C:run: composed so, the 9500's package of 05.22 gives 2,606 files in 158 folders, 47,246,662 bytes, and the 7710's gives
//! 3,220 in 103, 40,628,904 bytes\] No file is in both the ROMs and the ROFS \[C:run: both packages\], and most folders are.
//!
//! The ROMs lie packed, each as one stream; the ROFS images lie as they are. A program in the 9500's ROFS is packed by
//! itself, and its folder gives the size it unpacks to. A ROFS has a file's size in its folder alone, so what is read of such a
//! file is as many bytes from its start on, past its end into what comes after. So is it read here.
//!
//! The extension is the one the loader takes where the modem names no language: a phone set to another of its languages
//! starts another one.

use alloc::borrow::Cow;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;
use core::ops::Range;

use ngfxe_card::images::directory;
use ngfxe_fmt_symbian::ape::ApeHeader;
use ngfxe_fmt_symbian::rofs::{self, RofsHeader};
use ngfxe_fmt_symbian::rom::{ExtRomHeader, RomHeader};
use ngfxe_fmt_symbian::romdir::{self, VMem, Window};

use super::BOOT;
use super::nodes::{Found, ROM_ENTRIES, Rom, Room};

/// The ids of the images the drive is made of: the core ROM, the extension ROM, the ROFS and the ROFx.
const CORE: u32 = 2;
const EXTENSION: u32 = 3;
const ROFS: u32 = 5;
const ROFX: u32 = 6;
/// The largest image that is unpacked: several times a phone's.
const IMAGE_MAX: u32 = 64 << 20;

/// What the bytes of a ROM drive's files are in, one after the other: the volume of the images as it lies in the chip, the
/// extension ROM unpacked, and the core ROM, which is unpacked once a file of it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Images {
    volume: Vec<u8>,
    extension: Vec<u8>,
    core: Option<Packed>,
}

/// A ROM in the volume.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Packed {
    /// Where it lies.
    at: Range<usize>,
    header: ApeHeader,
    /// As the phone runs it, once it was needed; empty where it does not unpack.
    runs: OnceCell<Vec<u8>>,
}

impl Packed {
    fn new(at: Range<usize>, volume: &[u8]) -> Option<Packed> {
        let header = ApeHeader::parse(volume.get(at.clone())?)?;
        (header.size <= IMAGE_MAX).then(|| Packed {
            at,
            header,
            runs: OnceCell::new(),
        })
    }

    fn unpacked(&self, volume: &[u8]) -> &[u8] {
        self.runs.get_or_init(|| {
            let image = volume.get(self.at.clone()).and_then(|node| self.header.image(node));
            image.map(Cow::into_owned).unwrap_or_default()
        })
    }
}

impl Images {
    /// The images of `volume`, their files and folders put into `rom`; `None`: it holds none a drive is made of.
    pub(super) fn listed(volume: Vec<u8>, rom: &mut Rom) -> Option<Images> {
        let part = |at: usize, len: usize| volume.get(at..at.saturating_add(len)).unwrap_or_default();
        let rows = directory(|at, len| part(at, len).to_vec())?;
        let at = |id| {
            let row = rows.iter().find(|r| r.id == id)?;
            volume.get(row.range()).map(|_| row.range())
        };
        let core = at(CORE).and_then(|r| Packed::new(r, &volume));
        let extension = at(EXTENSION).and_then(|r| Packed::new(r, &volume));
        let extension = extension.map(|e| e.unpacked(&volume).to_vec()).unwrap_or_default();
        let of = |id| at(id).unwrap_or_default();
        let (rofs, rofx) = (of(ROFS), of(ROFX));
        let own = Images {
            volume,
            extension,
            core,
        };
        let len = own.len();
        // a packed program counts by the size it unpacks to
        let mut room = Room {
            windows: Vec::new(),
            len,
            left: len.saturating_mul(2),
            tones: false,
        };
        own.list_rom(rom, &mut room);
        own.list_rofs(&rofs, &rofx, rom, &mut room);
        (!rom.nodes().is_empty()).then_some(own)
    }

    /// Where the extension begins, and where the core does.
    fn starts(&self) -> (usize, usize) {
        let extension = self.volume.len();
        (extension, extension.saturating_add(self.extension.len()))
    }

    fn len(&self) -> usize {
        let core = self.core.as_ref().map_or(0, |c| c.header.size as usize);
        self.starts().1.saturating_add(core)
    }

    /// The bytes `r` of all there are.
    pub(super) fn bytes(&self, r: Range<usize>) -> Option<&[u8]> {
        let (extension, core) = self.starts();
        let (from, of): (usize, &[u8]) = if r.start >= core {
            (core, self.core.as_ref()?.unpacked(&self.volume))
        } else if r.start >= extension {
            (extension, &self.extension)
        } else {
            (0, &self.volume)
        };
        of.get(r.start.checked_sub(from)?..r.end.checked_sub(from)?)
    }

    /// Lists the ROM's files. The core is unpacked for it only where the extension doesn't have all its folders.
    fn list_rom(&self, rom: &mut Rom, room: &mut Room) {
        let (extension_at, core_at) = self.starts();
        let core = self.core.as_ref().and_then(|c| {
            let head = c.header.first(self.volume.get(c.at.clone())?, BOOT)?;
            Some((RomHeader::parse(&head)?, c))
        });
        let extension = ExtRomHeader::parse(&self.extension);
        let base = core.as_ref().map(|(h, _)| h.base);
        let Some(root) = extension
            .as_ref()
            .map(|h| h.root_list)
            .or_else(|| core.as_ref().map(|(h, _)| h.root_list))
        else {
            return;
        };
        let mut vm = VMem::default();
        let mut windows = Vec::new();
        if let Some(h) = &extension {
            vm.windows.push(Window {
                base: h.base,
                bytes: &self.extension,
            });
            windows.push((h.base, extension_at..core_at));
        }
        let mut tree = romdir::walk(&vm, root, ROM_ENTRIES);
        if let Some((base, (_, core))) = base.zip(core) {
            windows.push((base, core_at..self.len()));
            if matches!(tree.stop, Some(romdir::Stop::Unmapped { .. })) {
                let bytes = core.unpacked(&self.volume);
                vm.windows.push(Window { base, bytes });
                tree = romdir::walk(&vm, root, ROM_ENTRIES);
            }
        }
        room.windows = windows;
        rom.list_tree(&tree, room);
    }

    /// Lists the files of the ROFS at `core` and of the ROFx at `more`, and those of their folders that aren't listed yet.
    fn list_rofs(&self, core: &Range<usize>, more: &Range<usize>, rom: &mut Rom, room: &mut Room) {
        let image = |r: &Range<usize>| self.volume.get(r.clone()).unwrap_or_default();
        let header = |r| RofsHeader::parse(image(r));
        let (Some(first), second) = (header(core), header(more)) else {
            return;
        };
        let (tree_in, h) = second.map_or((core, first), |h| (more, h));
        let origin = rofs::origin(&h);
        let tree = rofs::listing(image(tree_in), &h, origin, ROM_ENTRIES);
        rom.ended(tree.stop.is_some());
        room.windows = alloc::vec![(0, core.clone())];
        if h.extension {
            let end = core.start.saturating_add(origin as usize).min(core.end);
            room.windows = alloc::vec![(0, core.start..end), (origin, more.clone())];
        }
        let folder = |path: &str| path.to_lowercase();
        let mut there: BTreeSet<String> = rom
            .nodes()
            .iter()
            .filter(|n| n.is_folder)
            .map(|n| folder(n.path().trim_start_matches('/')))
            .collect();
        for e in &tree.entries {
            // one the phone hides has no place
            let hidden = !e.dir && e.address == u32::MAX;
            if hidden || e.dir && !there.insert(folder(&e.path)) {
                continue;
            }
            rom.list(
                &Found {
                    path: &e.path,
                    dir: e.dir,
                    size: e.size,
                    // the walk counts from the image it is in
                    address: e.address.wrapping_add(origin),
                    att: e.att,
                },
                room,
            );
        }
    }
}
