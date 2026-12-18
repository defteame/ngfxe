// SPDX-License-Identifier: MPL-2.0

//! A FAT volume's files as entries: the 3220's Gallery, in a sector store between the language window and the permanent
//! memory, and the 6230's, in its NAND.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_fmt_cnt::{SECTOR, Store as InNor, nand};
use ngfxe_fmt_fat::{File, Limits, Volume};
use ngfxe_media::{Hint, Whole, sniff, whole};

use crate::entry::{Attrs, DIRECTORY_ENTRY, Entry, EntryId, Folder, Mark, Marks, PhoneTime, Store};
use crate::{MAX_DEPTH, MAX_ENTRIES, Piece};

/// A sector store.
#[derive(Clone, Debug)]
enum Sectors<'a> {
    Nor(InNor<'a>),
    Nand(nand::Store<'a>),
}

impl Sectors<'_> {
    /// The volume its sectors make.
    fn volume(&self) -> Vec<u8> {
        match self {
            Sectors::Nor(s) => s.volume(),
            Sectors::Nand(s) => s.volume(),
        }
    }

    /// Where in its area the copy of `sector` in use is, with what says so, and where the sector's bytes are in it.
    fn place(&self, sector: u32) -> Option<(Range<usize>, Range<usize>)> {
        match self {
            Sectors::Nor(s) => s.slot(sector).map(|s| (s.range(), s.data())),
            Sectors::Nand(s) => s.page(sector).map(|p| {
                let data = p.start..p.start.saturating_add(SECTOR);
                (p, data)
            }),
        }
    }

    fn twice(&self) -> &BTreeSet<u32> {
        match self {
            Sectors::Nor(s) => s.twice(),
            Sectors::Nand(s) => s.twice(),
        }
    }

    fn changing(&self) -> usize {
        match self {
            Sectors::Nor(s) => s.changing(),
            Sectors::Nand(s) => s.changing(),
        }
    }
}

/// A volume in a sector store of an image.
#[derive(Clone, Debug)]
pub(crate) struct InSectors<'a> {
    #[cfg(feature = "analysis")]
    image: &'a [u8],
    sectors: Sectors<'a>,
    /// Where the store's area is in the image.
    area: Range<usize>,
    /// The volume's bytes, its sectors in order.
    bytes: Vec<u8>,
    files: BTreeMap<EntryId, File>,
}

impl<'a> InSectors<'a> {
    /// The volume in the sector store at `area` of `nor`: `None` when its blocks make none.
    pub(crate) fn read(nor: &'a [u8], area: Range<usize>) -> Option<InSectors<'a>> {
        InSectors::of(nor, Sectors::Nor(InNor::read(nor.get(area.clone())?)?), area)
    }

    /// The volume in the NAND at `area` of `image`: `None` when its units make none.
    pub(crate) fn in_nand(image: &'a [u8], area: Range<usize>) -> Option<InSectors<'a>> {
        InSectors::of(image, Sectors::Nand(nand::Store::read(image.get(area.clone())?)?), area)
    }

    #[cfg_attr(
        not(feature = "analysis"),
        allow(unused_variables, reason = "what is no more is read from it")
    )]
    fn of(image: &'a [u8], sectors: Sectors<'a>, area: Range<usize>) -> Option<InSectors<'a>> {
        let bytes = sectors.volume();
        let limits = Limits {
            entries: MAX_ENTRIES.saturating_add(1),
            depth: MAX_DEPTH,
        };
        let files = Volume::open(&bytes)
            .ok()?
            .files(&limits)
            .into_iter()
            .map(|f| (EntryId::in_volume(f.at), f))
            .collect();
        Some(InSectors {
            #[cfg(feature = "analysis")]
            image,
            sectors,
            area,
            bytes,
            files,
        })
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// How many files and folders.
    pub(crate) fn len(&self) -> usize {
        self.files.len()
    }

    pub(crate) fn span(&self) -> Range<usize> {
        self.area.clone()
    }

    /// The copies of each sector that are not in use, the newest first: their bytes' places in the store's area.
    #[cfg(feature = "analysis")]
    pub(crate) fn older(&self) -> BTreeMap<u32, Vec<Range<usize>>> {
        match &self.sectors {
            Sectors::Nor(s) => s.older(),
            Sectors::Nand(s) => s.older(),
        }
    }

    /// The bytes at `place` of the store's area.
    #[cfg(feature = "analysis")]
    pub(crate) fn in_area(&self, place: &Range<usize>) -> Option<&'a [u8]> {
        self.image.get(self.in_image(place.start)..self.in_image(place.end))
    }

    /// The image offset of `at` of the store's area.
    #[cfg(feature = "analysis")]
    pub(crate) const fn in_image(&self, at: usize) -> usize {
        self.area.start.saturating_add(at)
    }

    /// The image offset of byte `at` of the volume.
    #[cfg(feature = "analysis")]
    pub(crate) fn place_of(&self, at: usize) -> Option<usize> {
        let sector = at.checked_div(SECTOR).and_then(|s| u32::try_from(s).ok())?;
        let (_, data) = self.sectors.place(sector)?;
        Some(self.in_image(data.start).saturating_add(at & (SECTOR - 1)))
    }

    /// Whether the volume has `sector`.
    #[cfg(feature = "analysis")]
    pub(crate) fn is_live(&self, sector: u32) -> bool {
        self.sectors.place(sector).is_some()
    }

    /// The live files and folders, as the volume has them.
    #[cfg(feature = "analysis")]
    pub(crate) fn files(&self) -> impl Iterator<Item = &File> {
        self.files.values()
    }

    /// The sectors there are two live copies of.
    pub(crate) fn twice(&self) -> usize {
        self.sectors.twice().len()
    }

    /// The sectors' copies being written, and those they replace.
    pub(crate) fn changing(&self) -> usize {
        self.sectors.changing()
    }

    pub(crate) fn read_data(&self, id: EntryId) -> Option<Vec<u8>> {
        let file = self.files.get(&id).filter(|f| !f.is_folder())?;
        Some(Volume::open(&self.bytes).ok()?.read(file))
    }

    /// The sectors `file` is in: its directory entry's and its bytes'.
    fn sectors_of(file: &File) -> BTreeSet<u32> {
        let entry = file.at..file.at.saturating_add(DIRECTORY_ENTRY);
        core::iter::once(&entry)
            .chain(&file.runs)
            .flat_map(|r| (r.start & !(SECTOR - 1)..r.end).step_by(SECTOR))
            .filter_map(|at| u32::try_from(at.checked_div(SECTOR)?).ok())
            .collect()
    }

    pub(crate) fn pieces(&self, id: EntryId) -> Vec<Piece> {
        let Some(file) = self.files.get(&id).filter(|f| !f.is_folder()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut at = 0u64;
        for run in &file.runs {
            let mut from = run.start;
            while from < run.end {
                // up to the sector's end
                let to = (from | (SECTOR - 1)).saturating_add(1).min(run.end);
                let len = to.saturating_sub(from);
                let sector = from.checked_div(SECTOR).and_then(|s| u32::try_from(s).ok());
                if let Some((_, data)) = sector.and_then(|s| self.sectors.place(s)) {
                    let start = self
                        .area
                        .start
                        .saturating_add(data.start)
                        .saturating_add(from & (SECTOR - 1));
                    out.push(Piece {
                        range: start..start.saturating_add(len),
                        at,
                    });
                }
                at = at.saturating_add(len as u64);
                from = to;
            }
        }
        out
    }

    pub(crate) fn extents(&self, id: EntryId) -> Vec<Range<usize>> {
        self.files
            .get(&id)
            .map(Self::sectors_of)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|s| self.sectors.place(s))
            .filter_map(|(r, _)| Some(self.area.start.checked_add(r.start)?..self.area.start.checked_add(r.end)?))
            .collect()
    }

    /// The live files and folders.
    pub(crate) fn entries(&self) -> (Vec<Entry>, Vec<Folder>) {
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        // files linked to one another's clusters give no more bytes than the volume has
        let mut left = self.bytes.len() as u64;
        let Ok(volume) = Volume::open(&self.bytes) else {
            return (files, folders);
        };
        for (&id, f) in &self.files {
            let attrs = Attrs::Fat(f.attrs);
            let time = f.time.and_then(|t| PhoneTime::new(t.year, t.mdhms));
            if f.is_folder() {
                folders.push(Folder {
                    id,
                    store: Store::Fat,
                    folder: f.folder.clone(),
                    name: f.name.clone(),
                    time,
                    attrs,
                });
                continue;
            }
            let taken = left.checked_sub(u64::from(f.size));
            let bytes = if taken.is_some() { volume.read(f) } else { Vec::new() };
            left = taken.unwrap_or(left);
            let kind = sniff(&bytes, Hint::name(&f.name));
            let mut marks = Marks::default();
            if attrs.forward_locked() {
                marks.add(Mark::ForwardLocked);
            }
            let sectors = Self::sectors_of(f);
            let gone = f.short || sectors.iter().any(|s| self.sectors.place(*s).is_none());
            if taken.is_none() || bytes.is_empty() && f.size > 0 {
                marks.add(Mark::NoData);
            } else if gone || whole(&bytes, kind.kind) == Whole::No {
                marks.add(Mark::CutShort);
            }
            if !sectors.is_disjoint(self.sectors.twice()) {
                marks.add(Mark::TwoCopies);
            }
            files.push(Entry {
                id,
                store: Store::Fat,
                folder: f.folder.clone(),
                name: f.name.clone(),
                size: bytes.len() as u64,
                recorded_size: Some(f.size),
                time,
                kind,
                store_type: None,
                attrs,
                marks,
                crc16: ngfxe_digest::crc::fman16(&bytes),
            });
        }
        (files, folders)
    }
}
