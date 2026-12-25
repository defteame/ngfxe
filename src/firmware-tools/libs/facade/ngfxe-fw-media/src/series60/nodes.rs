// SPDX-License-Identifier: MPL-2.0

//! Every file and folder of a Series 60 phone's C: and Z:, the system's own among them: names, sizes, attributes and places,
//! none of the files' bytes read for them.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_fmt_symbian::rom::{ExtRomHeader, RomHeader};
use ngfxe_fmt_symbian::romdir::{self, Listing, VMem, Window};
use ngfxe_fw_mcu::wd2::{self, BootMap, EXTENSION_ENTRY};

use super::{BOOT, is_series60};
use crate::entry::{Attrs, EntryId, Mark, Marks, PhoneTime, Store};
use crate::{MAX_DEPTH, Piece};

/// The flash addresses of a chip select.
const SELECT: u64 = 0x0200_0000;
/// An extension ROM's bytes read for its header.
const EXTENSION_HEAD: usize = 0x80;
/// The most entries of the ROM's tree walked: a phone's has some 2,500.
const ROM_ENTRIES: usize = 0x4000;
/// The ROM's folder of tones.
const TONES: [&str; 2] = ["Nokia", "Sounds"];

/// A file or a folder of a Series 60 phone's C: or Z:, as the folder it is in has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveNode {
    /// Its id: of a file that [`crate::Media::entries`] lists too, the one it has there.
    pub id: EntryId,
    /// [`Store::Drive`], C:, or [`Store::Rom`], Z:.
    pub store: Store,
    /// The names of the folders it is in, from the drive's top, as the phone has them.
    pub folder: Vec<String>,
    /// Its name as the phone has it.
    pub name: String,
    /// It is a folder.
    pub is_folder: bool,
    /// The size its folder's record gives it, 0 for a folder.
    pub size: u32,
    /// Its time; the ROM keeps none.
    pub time: Option<PhoneTime>,
    /// Its attributes.
    pub attrs: Attrs,
    /// It is one of those the phone offers a person ([`crate::Media::entries`], [`crate::Media::folders`]), none of the
    /// system's own.
    pub persons: bool,
    /// [`Mark::BeingWritten`] and [`Mark::NoData`], where they are so.
    pub marks: Marks,
    /// Where its bytes are in the image, in its order.
    pub places: Vec<Piece>,
}

impl DriveNode {
    /// Its bytes in `image`, the one it was listed from or a later one of the same phone where it did not change; `None` where
    /// they are not in it, and for a folder.
    #[must_use]
    pub fn bytes<'a>(&self, image: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        if self.is_folder || self.marks.has(Mark::NoData) {
            return None;
        }
        match self.places.as_slice() {
            [one] => image.get(one.range.clone()).map(Cow::Borrowed),
            all => {
                let parts: Option<Vec<&[u8]>> = all.iter().map(|p| image.get(p.range.clone())).collect();
                parts.map(|p| Cow::Owned(p.concat()))
            }
        }
    }

    /// Its path, `/`-separated, from the drive's top.
    #[must_use]
    pub fn path(&self) -> String {
        crate::entry::path(&self.folder, &self.name)
    }

    /// The tones the phone offers beside a person's own.
    pub(super) fn is_tone(&self) -> bool {
        self.store == Store::Rom && self.persons
    }
}

/// A Series 60 phone's ROM drive, Z:, its tree walked once: the phone never changes it.
///
/// The variant's extension ROM names every file of the drive, the core's among them, so where it is there its tree is the
/// drive's; else it is the core's own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rom {
    nodes: Vec<DriveNode>,
    cut: bool,
}

impl Rom {
    /// The ROM drive of `image`, a phone's whole flash; an empty one where it is no Series 60 phone's, or its ROM has no tree.
    /// The phone's C: is not needed for it.
    #[must_use]
    pub fn of(image: &[u8]) -> Rom {
        if !is_series60(image) {
            return Rom::default();
        }
        let boot = image.get(..BOOT).unwrap_or_default();
        let maps = wd2::boot_maps(boot);
        let read = maps
            .iter()
            .filter_map(windows)
            .filter_map(|w| Rom::through(image, boot, &w));
        // the first of the maps that give the most
        read.reduce(|best, rom| if rom.nodes.len() > best.nodes.len() { rom } else { best })
            .unwrap_or_default()
    }

    /// The ROM as the CPU reads it through `windows`.
    fn through(image: &[u8], boot: &[u8], windows: &[(u32, Range<usize>)]) -> Option<Rom> {
        let window = |(base, r): &(u32, Range<usize>)| {
            let bytes = image.get(r.clone())?;
            Some(Window { base: *base, bytes })
        };
        let vm = VMem {
            windows: windows.iter().filter_map(window).collect(),
        };
        let extension = wd2::digests(boot)
            .unwrap_or_default()
            .iter()
            .find(|d| d.entry == EXTENSION_ENTRY)
            .and_then(|d| ExtRomHeader::parse(vm.read(d.first, EXTENSION_HEAD)?).filter(|h| h.base == d.first))
            .map(|h| h.root_list);
        let root = extension.or_else(|| RomHeader::parse(boot).map(|h| h.root_list))?;
        Some(Rom::listed(&romdir::walk(&vm, root, ROM_ENTRIES), windows, image.len()))
    }

    /// The files and folders of `tree`, whose bytes are in an image of `len` bytes.
    fn listed(tree: &Listing, windows: &[(u32, Range<usize>)], len: usize) -> Rom {
        let mut rom = Rom {
            nodes: Vec::with_capacity(tree.entries.len()),
            cut: tree.stop.is_some(),
        };
        // two names of a phone's may have the same bytes, but all together they are less than the image \[C:run\]
        let mut left = len;
        for e in &tree.entries {
            let mut folder: Vec<String> = e.path.split('/').map(String::from).collect();
            let name = folder.pop().unwrap_or_default();
            if folder.len() > MAX_DEPTH || e.path.len() > ngfxe_fmt_lffs::MAX_PATH {
                rom.cut = true;
                continue;
            }
            // a folder's size is of its list
            let size = if e.dir { 0 } else { e.size };
            let places = in_image(windows, e.address, size, len).filter(|_| left >= size as usize);
            let mut marks = Marks::default();
            match &places {
                Some(_) => left = left.saturating_sub(size as usize),
                None => marks.add(Mark::NoData),
            }
            let of_tones = folder
                .iter()
                .zip(TONES)
                .filter(|(f, t)| f.eq_ignore_ascii_case(t))
                .count();
            rom.nodes.push(DriveNode {
                id: EntryId::in_rom(rom.nodes.len()),
                store: Store::Rom,
                persons: size > 0 && places.is_some() && of_tones == TONES.len(),
                folder,
                name,
                is_folder: e.dir,
                size,
                time: None,
                attrs: Attrs::Symbian(e.att),
                marks,
                places: places.unwrap_or_default(),
            });
        }
        rom
    }

    /// Its files and folders, a folder before what is in it.
    #[must_use]
    pub fn nodes(&self) -> &[DriveNode] {
        &self.nodes
    }

    /// The one of `id`.
    #[must_use]
    pub fn node(&self, id: EntryId) -> Option<&DriveNode> {
        self.nodes.get(id.in_tree()?)
    }

    /// Whether its tree was walked to the end: where it was not, there are files that are not listed.
    #[must_use]
    pub const fn whole(&self) -> bool {
        !self.cut
    }
}

/// The ROM's virtual windows in an image, as `map` lays them: each one's first address and its place.
fn windows(map: &BootMap) -> Option<Vec<(u32, Range<usize>)>> {
    let last = u64::from(wd2::ROM_BASE).checked_add(map.rom_len())?.checked_sub(1)?;
    let pieces = map.rom_pieces(wd2::ROM_BASE, u32::try_from(last).ok()?)?;
    let of = |at: u64| Some((at.checked_div(SELECT)?, at.checked_rem(SELECT)?));
    let mut die = 1u64;
    for (_, r) in &pieces {
        die = die.max(
            of(r.end.checked_sub(1)?)?
                .1
                .checked_add(1)?
                .checked_next_power_of_two()?,
        );
    }
    let mut out: Vec<(u32, Range<usize>)> = Vec::new();
    for (virt, r) in pieces {
        let (select, off) = of(r.start)?;
        let start = usize::try_from(select.checked_mul(die)?.checked_add(off)?).ok()?;
        let end = start.checked_add(usize::try_from(r.end.checked_sub(r.start)?).ok()?)?;
        match out.last_mut() {
            // the dies follow one another in the image, and what the ROM has across two is read as one
            Some((_, prev)) if prev.end == start => prev.end = end,
            _ => out.push((virt, start..end)),
        }
    }
    Some(out)
}

/// Where the `size` bytes at `address` are, through `windows`, in an image of `len` bytes; `None` where not all are in it.
fn in_image(windows: &[(u32, Range<usize>)], address: u32, size: u32, len: usize) -> Option<Vec<Piece>> {
    let (mut from, mut left) = (u64::from(address), size as usize);
    let (mut out, mut at) = (Vec::new(), 0u64);
    while left > 0 {
        let (start, room) = windows.iter().find_map(|(virt, r)| {
            let off = usize::try_from(from.checked_sub(u64::from(*virt))?).ok()?;
            let start = r.start.checked_add(off)?;
            (start < r.end).then(|| (start, r.end.saturating_sub(start)))
        })?;
        let n = room.min(left);
        let range = start..start.checked_add(n).filter(|end| *end <= len)?;
        out.push(Piece { range, at });
        left = left.saturating_sub(n);
        from = from.checked_add(n as u64)?;
        at = at.checked_add(n as u64)?;
    }
    Some(out)
}
