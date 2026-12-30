// SPDX-License-Identifier: MPL-2.0

//! The files of a phone's flash image: its stores found and composed once, for the apps, the studio and the command
//! lines.
//!
//! [`Media::open`] takes a whole NOR image as the emulator keeps it (16 MiB) and finds the stores through the firmware in
//! it: the permanent memory by the tables in the MCU, the FileManager in its records, and on the 3220 the sector store before
//! it, whose FAT volume holds the Gallery. The 6230 has a second memory, a NAND with the Gallery in it: its image is the NOR's
//! and the NAND's, one after the other. A Series 60 phone (the 7610, the 6600) keeps its files on a drive of its own in the
//! flash, its C:, and its tones in its ROM. [`Media::entries`] are the live files of all of them; [`Media::read`] gives one's
//! bytes. A deleted file is never among them. Every file and folder of a Series 60 phone's drives, the system's own among
//! them, are [`Media::nodes`], C:, and [`Rom::nodes`], Z:. A phone with a DiskOnChip has its C: there: its image is
//! that volume alone ([`is_symbian`]), and its Z: is put together from the images it starts from ([`Rom::of_images`]).
//!
//! - [`card`]: a memory card's files, and a new card made from files.
//! - [`entry`]: an [`Entry`] and what it says of a file.
//! - [`Layout`]: where an image's parts are.
//! - [`prebuilt`]: the files a phone came with ([`PrebuiltSet`]), which [`Media::mark`] marks.
//! - [`json`] (feature `serde`): an entry as the command lines print it.
//! - `history` (feature `analysis`): the deleted files and older copies the flash still holds.
//! - [`integrity`]: whether the phone was writing when the image was taken ([`Integrity`]).
//!
//! An image comes from strangers too: the files, the folders' depth and the bytes given out are bounded
//! ([`MAX_ENTRIES`], [`MAX_DEPTH`]; a record's bytes belong to one file), and nothing here panics.
//! `no_std` + `alloc`.

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

extern crate alloc;

pub mod card;
pub mod entry;
#[cfg(feature = "analysis")]
mod given_up;
#[cfg(feature = "analysis")]
pub mod history;
pub mod integrity;
#[cfg(feature = "serde")]
pub mod json;
mod layout;
mod objects;
pub mod prebuilt;
mod series60;
mod volume;

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use ngfxe_fmt_pm::{GeometryError, Scan, scan};
use ngfxe_fmt_ppm::Ppm;
use ngfxe_media::personal::{Calendar, Call, Contact, TextMessage};

pub use card::Card;
pub use entry::{Attrs, Entry, EntryId, Folder, Mark, Marks, PhoneTime, Store};
#[cfg(feature = "analysis")]
pub use history::History;
pub use integrity::Integrity;
pub use layout::Layout;
pub use prebuilt::PrebuiltSet;
pub use series60::{DriveNode, Kept, Multimedia, Rom, is_persons, is_series60, is_symbian};

use objects::Objects;
use series60::Series60;
use volume::InSectors;

/// The most files and folders of one image: several times what a phone's directory of records allows.
pub const MAX_ENTRIES: usize = 8192;
/// The deepest folder read.
pub const MAX_DEPTH: usize = 16;

/// Why an image or a file was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No firmware in the image says where the phone keeps its files.
    NoStores(GeometryError),
    /// More files than a phone holds: at least this many.
    TooMany(usize),
    /// No file has this id.
    NoEntry(EntryId),
    /// The file's bytes are not in the image.
    NoData(EntryId),
    /// No volume is in the NAND.
    NoVolume,
    /// A Series 60 phone that has not made its C: drive yet: it does when it is started for the first time.
    NoDrive,
    /// A Series 60 phone's C: drive does not read whole: the phone was changing it, or it is damaged. Nothing of it is given.
    Drive(ngfxe_fmt_lffs::Fault),
    /// This list of a person's is not in files that can be read: the phone is no Series 60 one, or its file does not read.
    NoList,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NoStores(e) => write!(f, "this is not a flash image whose files can be read: {e}"),
            Refusal::TooMany(n) => write!(f, "this image claims {n} files and folders, more than a phone holds"),
            Refusal::NoEntry(id) => write!(f, "no file {id} in this image"),
            Refusal::NoData(id) => write!(f, "the bytes of file {id} are not in this image"),
            Refusal::NoVolume => f.write_str("no phone's files are in this NAND"),
            Refusal::NoDrive => f.write_str("this phone has not made its C: drive yet: it does at its first start"),
            Refusal::Drive(e) => write!(f, "this phone's C: drive does not read whole: {e}"),
            Refusal::NoList => f.write_str("this list can't be read from the phone's memory"),
        }
    }
}

impl core::error::Error for Refusal {}

/// A run of a file's bytes in an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Its place in the image.
    pub range: Range<usize>,
    /// The file's offset its first byte is at.
    pub at: u64,
}

/// A phone's flash image, its stores found and its live files listed. It borrows the image.
#[derive(Clone, Debug)]
pub struct Media<'a> {
    image: &'a [u8],
    objects: Objects<'a>,
    volume: Option<InSectors<'a>>,
    series60: Option<Series60<'a>>,
    spans: Vec<Range<usize>>,
    layout: Layout,
    entries: Vec<Entry>,
    folders: Vec<Folder>,
    integrity: Integrity,
}

/// `ranges` sorted, those that touch made one.
fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

impl<'a> Media<'a> {
    /// The files of `image`, a whole NOR image, and after it the phone's NAND where it has one, whole with its pages' spare
    /// bytes.
    ///
    /// # Errors
    /// [`Refusal::NoStores`] when nothing in it says where a phone's files are, [`Refusal::TooMany`] past
    /// [`MAX_ENTRIES`], [`Refusal::NoDrive`] and [`Refusal::Drive`] of a Series 60 phone's.
    pub fn open(image: &'a [u8]) -> Result<Media<'a>, Refusal> {
        Media::open_with(image, &Rom::of(image))
    }

    /// As [`Media::open`], with the image's ROM drive read before: `rom`, which never changes.
    ///
    /// # Errors
    /// As [`Media::open`].
    pub fn open_with(image: &'a [u8], rom: &Rom) -> Result<Media<'a>, Refusal> {
        if is_symbian(image) {
            return Media::composed(image, Layout::of_drives(image.len()), Some(Series60::read(image, rom)?));
        }
        Media::composed(image, Layout::find(image).map_err(Refusal::NoStores)?, None)
    }

    /// The files of `nand`, a phone's NAND without its NOR: the Gallery alone.
    ///
    /// # Errors
    /// [`Refusal::NoVolume`] when it has none, [`Refusal::TooMany`] past [`MAX_ENTRIES`].
    pub fn open_nand(nand: &'a [u8]) -> Result<Media<'a>, Refusal> {
        let media = Media::composed(nand, Layout::nand_alone(nand.len()), None)?;
        match media.volume {
            Some(_) => Ok(media),
            None => Err(Refusal::NoVolume),
        }
    }

    fn composed(image: &'a [u8], layout: Layout, series60: Option<Series60<'a>>) -> Result<Media<'a>, Refusal> {
        let space = layout.space(image);
        let records: Scan = scan(&space, &layout.geometry, 0);
        let objects = Objects::read(&space, &layout, &records);
        let volume = match (&layout.sectors, &layout.nand) {
            (Some(area), _) => InSectors::read(image, area.clone()),
            (None, Some(area)) => InSectors::in_nand(image, area.clone()),
            (None, None) => None,
        };
        let count = objects
            .len()
            .saturating_add(volume.as_ref().map_or(0, InSectors::len))
            .saturating_add(series60.as_ref().map_or(0, Series60::len));
        if count > MAX_ENTRIES {
            return Err(Refusal::TooMany(count));
        }
        let (mut entries, mut folders) = objects.entries();
        let mut spans = objects.spans();
        let mut integrity = Integrity {
            unfinished: records.unfinished.saturating_add(records.replaced.len()),
            twice: records.twice.len(),
            ..Integrity::default()
        };
        if let Some(v) = &volume {
            let (mut files, mut dirs) = v.entries();
            entries.append(&mut files);
            folders.append(&mut dirs);
            spans.push(v.span());
            integrity.twice = integrity.twice.saturating_add(v.twice());
            integrity.unfinished = integrity.unfinished.saturating_add(v.changing());
        }
        if let Some(s) = &series60 {
            let (mut files, mut dirs) = s.entries();
            entries.append(&mut files);
            folders.append(&mut dirs);
            spans.push(s.span());
            integrity.unfinished = integrity.unfinished.saturating_add(usize::from(s.unfinished()));
        }
        integrity.cut_short = entries.iter().filter(|e| e.marks.has(Mark::CutShort)).count();
        entries.sort_by(|a, b| (&a.folder, &a.name, a.id).cmp(&(&b.folder, &b.name, b.id)));
        folders.sort_by(|a, b| (&a.folder, &a.name, a.id).cmp(&(&b.folder, &b.name, b.id)));
        Ok(Media {
            image,
            objects,
            volume,
            series60,
            spans: merged(spans),
            layout,
            entries,
            folders,
            integrity,
        })
    }

    /// The live files, by path.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The live folders, by path.
    #[must_use]
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// Every file and folder of a Series 60 phone's C:, a folder before what is in it; none of another phone.
    #[must_use]
    pub fn nodes(&self) -> Vec<DriveNode> {
        self.series60.as_ref().map(Series60::all).unwrap_or_default()
    }

    /// The file of `id`.
    #[must_use]
    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The bytes of the file of `id`, whatever its marks.
    ///
    /// # Errors
    /// [`Refusal::NoEntry`] for an id of no live file, [`Refusal::NoData`] for a file whose bytes are gone.
    pub fn read(&self, id: EntryId) -> Result<Cow<'_, [u8]>, Refusal> {
        let entry = self.entry(id).ok_or(Refusal::NoEntry(id))?;
        let lost = entry.marks.has(Mark::NoData);
        let bytes = match (&self.series60, &self.volume) {
            _ if lost => None,
            (Some(s), _) => s.read_data(id),
            (None, Some(v)) if id.is_in_volume() => v.read_data(id).map(Cow::Owned),
            _ => self.objects.read_data(id).map(Cow::Borrowed),
        };
        bytes.ok_or(Refusal::NoData(id))
    }

    /// Where in the image the file of `id` lies, sorted: the records of its object and its data, or the sectors of its
    /// directory entry and its bytes. A file whose places did not change is the same file.
    #[must_use]
    pub fn extents(&self, id: EntryId) -> Vec<Range<usize>> {
        merged(match (&self.series60, &self.volume) {
            (Some(s), _) => s.extents(id),
            (None, Some(v)) if id.is_in_volume() => v.extents(id),
            _ => self.objects.extents(id),
        })
    }

    /// The record the data of the file of `id` are in, for a file of the FileManager.
    #[must_use]
    pub fn record(&self, id: EntryId) -> Option<(u16, u16)> {
        self.objects.record(id)
    }

    /// The bytes of the FAT volume in the sector store, its sectors in order, when the image has one.
    #[must_use]
    pub fn volume(&self) -> Option<&[u8]> {
        self.volume.as_ref().map(InSectors::bytes)
    }

    /// The bytes the files and folders of that volume take, or a Series 60 phone's C: drive, and those there are for them: how
    /// full the phone's memory is, where it keeps its Gallery on such a volume.
    #[must_use]
    pub fn volume_space(&self) -> Option<(u64, u64)> {
        if let Some(s) = &self.series60 {
            return Some(s.space());
        }
        ngfxe_fmt_fat::Volume::open(self.volume()?).ok().map(|v| v.space())
    }

    /// Where in the image the bytes of the file of `id` are, in the file's order. A volume's sector that is not live has no
    /// place: the pieces before and after it stand `at` their own offsets of the file.
    #[must_use]
    pub fn pieces(&self, id: EntryId) -> Vec<Piece> {
        match (&self.series60, &self.volume) {
            (Some(s), _) => s.pieces(id),
            (None, Some(v)) if id.is_in_volume() => v.pieces(id),
            _ => self.objects.pieces(id),
        }
    }

    /// Where in the image the phone writes files, sorted: an image that changed nowhere in them lists the same files.
    #[must_use]
    pub fn spans(&self) -> &[Range<usize>] {
        &self.spans
    }

    /// Where the image's parts are.
    #[must_use]
    pub const fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Whether the phone was writing when the image was taken.
    #[must_use]
    pub fn integrity(&self) -> &Integrity {
        &self.integrity
    }

    /// Whether a Series 60 phone's C: drive lost something that no file listed here needs, but the phone does.
    #[must_use]
    pub fn damaged(&self) -> bool {
        self.series60.as_ref().is_some_and(Series60::damaged)
    }

    /// The contacts a Series 60 phone keeps in its own memory; the SIM card's are not there.
    ///
    /// # Errors
    /// [`Refusal::NoList`] of another phone's image, and where the list does not read.
    pub fn contacts(&self) -> Result<Kept<Contact>, Refusal> {
        let kept = self.series60.as_ref().and_then(Series60::contacts);
        kept.ok_or(Refusal::NoList)
    }

    /// A Series 60 phone's calendar, its to-do list and its notes, and how many more of them could not be read.
    ///
    /// # Errors
    /// As [`Media::contacts`].
    pub fn calendar(&self) -> Result<(Calendar, u32), Refusal> {
        let kept = self.series60.as_ref().and_then(Series60::calendar);
        kept.ok_or(Refusal::NoList)
    }

    /// The calls in a Series 60 phone's lists of missed, received and dialled ones, the newest first.
    ///
    /// # Errors
    /// As [`Media::contacts`].
    pub fn calls(&self) -> Result<Kept<Call>, Refusal> {
        let kept = self.series60.as_ref().and_then(Series60::calls);
        kept.ok_or(Refusal::NoList)
    }

    /// The text messages in a Series 60 phone's own memory, by folder, the newest first: those that came, those it sent, to
    /// each person they went to, its drafts and its templates.
    ///
    /// # Errors
    /// As [`Media::contacts`].
    pub fn messages(&self) -> Result<Kept<TextMessage>, Refusal> {
        let kept = self.series60.as_ref().and_then(Series60::messages);
        kept.ok_or(Refusal::NoList)
    }

    /// The multimedia messages in a Series 60 phone's own memory, by folder, the newest first.
    ///
    /// # Errors
    /// As [`Media::contacts`].
    pub fn multimedia(&self) -> Result<Kept<Multimedia>, Refusal> {
        let kept = self.series60.as_ref().and_then(Series60::multimedia);
        kept.ok_or(Refusal::NoList)
    }

    /// The language pack's window in the image, when it holds one.
    #[must_use]
    pub fn window(&self) -> Option<&'a [u8]> {
        self.image.get(self.layout.window.clone()?)
    }

    /// The window's chunk of `tag` (`MIDI`, the sound bank; `TEXT`), whole, as it lies in the image.
    #[must_use]
    pub fn window_chunk(&self, tag: [u8; 4]) -> Option<&'a [u8]> {
        let window = self.window()?;
        let range = Ppm::parse(window).ok()?.chunk(&tag)?.range();
        window.get(range)
    }

    /// Marks the files that are in `set` as ones the phone came with, as those in its ROM are, and those it copies out of it.
    pub fn mark(&mut self, set: &PrebuiltSet) {
        let rom = self.series60.as_ref();
        for e in &mut self.entries {
            if rom.is_some_and(|s| s.of_rom(e)) || set.has(e) {
                e.marks.came_with_the_phone();
            } else {
                e.marks.remove(Mark::Prebuilt);
            }
        }
    }
}
