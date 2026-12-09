// SPDX-License-Identifier: MPL-2.0

//! The files of a phone's flash image: its stores found and composed once, for the apps, the studio and the command
//! lines.
//!
//! [`Media::open`] takes a whole NOR image as the emulator keeps it (16 MiB at `0x01000000`) and finds the stores through
//! the firmware in it: the permanent memory by the tables in the MCU, the FileManager in its records, and on the 3220 the
//! sector store before it, whose FAT volume holds the Gallery. [`Media::entries`] are the live files of all of them;
//! [`Media::read`] gives one's bytes. A deleted file is never among them.
//!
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

pub mod entry;
#[cfg(feature = "analysis")]
pub mod history;
pub mod integrity;
#[cfg(feature = "serde")]
pub mod json;
mod layout;
mod objects;
pub mod prebuilt;
mod volume;

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use ngfxe_fmt_pm::{GeometryError, Scan, Space, scan};
use ngfxe_fmt_ppm::Ppm;
use ngfxe_fw_mcu::DCT4_LINK_BASE;

pub use entry::{Attrs, Entry, EntryId, Folder, Mark, Marks, PhoneTime, Store};
#[cfg(feature = "analysis")]
pub use history::History;
pub use integrity::Integrity;
pub use layout::Layout;
pub use prebuilt::PrebuiltSet;

use objects::Objects;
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
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NoStores(e) => write!(f, "this is not a flash image whose files can be read: {e}"),
            Refusal::TooMany(n) => write!(f, "this image claims {n} files and folders, more than a phone holds"),
            Refusal::NoEntry(id) => write!(f, "no file {id} in this image"),
            Refusal::NoData(id) => write!(f, "the bytes of file {id} are not in this image"),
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
    nor: &'a [u8],
    objects: Objects<'a>,
    volume: Option<InSectors<'a>>,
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
    /// The files of `nor`, a whole NOR image.
    ///
    /// # Errors
    /// [`Refusal::NoStores`] when nothing in it says where a phone's files are, [`Refusal::TooMany`] past
    /// [`MAX_ENTRIES`].
    pub fn open(nor: &'a [u8]) -> Result<Media<'a>, Refusal> {
        let layout = Layout::of(nor).map_err(Refusal::NoStores)?;
        let space = Space::flat(DCT4_LINK_BASE, nor);
        let records: Scan = scan(&space, &layout.geometry, 0);
        let objects = Objects::read(&space, &layout.geometry, &records);
        let volume = layout.sectors.clone().and_then(|area| InSectors::read(nor, area));
        let count = objects.len().saturating_add(volume.as_ref().map_or(0, InSectors::len));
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
        integrity.cut_short = entries.iter().filter(|e| e.marks.has(Mark::CutShort)).count();
        entries.sort_by(|a, b| (&a.folder, &a.name, a.id).cmp(&(&b.folder, &b.name, b.id)));
        folders.sort_by(|a, b| (&a.folder, &a.name, a.id).cmp(&(&b.folder, &b.name, b.id)));
        Ok(Media {
            nor,
            objects,
            volume,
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
        let bytes = match &self.volume {
            _ if lost => None,
            Some(v) if id.is_in_volume() => v.read_data(id).map(Cow::Owned),
            _ => self.objects.read_data(id).map(Cow::Borrowed),
        };
        bytes.ok_or(Refusal::NoData(id))
    }

    /// Where in the image the file of `id` lies, sorted: the records of its object and its data, or the sectors of its
    /// directory entry and its bytes. A file whose places did not change is the same file.
    #[must_use]
    pub fn extents(&self, id: EntryId) -> Vec<Range<usize>> {
        merged(match &self.volume {
            Some(v) if id.is_in_volume() => v.extents(id),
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

    /// Where in the image the bytes of the file of `id` are, in the file's order. A volume's sector that is not live has no
    /// place: the pieces before and after it stand `at` their own offsets of the file.
    #[must_use]
    pub fn pieces(&self, id: EntryId) -> Vec<Piece> {
        match &self.volume {
            Some(v) if id.is_in_volume() => v.pieces(id),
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

    /// The language pack's window in the image, when it holds one.
    #[must_use]
    pub fn window(&self) -> Option<&'a [u8]> {
        self.nor.get(self.layout.window.clone()?)
    }

    /// The window's chunk of `tag` (`MIDI`, the sound bank; `TEXT`), whole, as it lies in the image.
    #[must_use]
    pub fn window_chunk(&self, tag: [u8; 4]) -> Option<&'a [u8]> {
        let window = self.window()?;
        let range = Ppm::parse(window).ok()?.chunk(&tag)?.range();
        window.get(range)
    }

    /// Marks the files that are in `set` as ones the phone came with.
    pub fn mark(&mut self, set: &PrebuiltSet) {
        for e in &mut self.entries {
            if set.has(e) {
                // a file the factory wrote is whole, whatever its format's end says
                e.marks.remove(Mark::CutShort);
                e.marks.add(Mark::Prebuilt);
            } else {
                e.marks.remove(Mark::Prebuilt);
            }
        }
    }
}
