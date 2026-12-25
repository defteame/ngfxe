// SPDX-License-Identifier: MPL-2.0

//! A memory card's files: those of a card read, and a new card made from files.
//!
//! [`Card::open`] finds the FAT volume on a card's image (`ngfxe_card::Image`), at its start, as the 6230 formats one
//! \[C:run\], or in the first partition, as a computer may, and lists its files as [`Entry`]s: they are told from the phone's
//! own by their store and their ids. A card comes from strangers too and is bounded as an image is. [`make()`] lays files on a new
//! card as the 6230 formats one; [`add`] and [`delete`] change a card in place, as a card reader does, and [`need`] counts
//! what files would take before their bytes are read.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_card::{CardError, Image, SECTOR};
use ngfxe_fmt_fat::{Dos, FatError, File, Format, Limits, New, Volume, Write};
pub use ngfxe_fmt_fat::{EditError, MakeError};
use ngfxe_media::{Hint, Whole, sniff, whole};

use crate::entry::{Attrs, Entry, EntryId, Folder, Mark, Marks, PhoneTime, Store};
use crate::{MAX_DEPTH, MAX_ENTRIES, Refusal};

/// Why a card's files were not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// Nothing was written to it yet: the phone formats it.
    Blank,
    /// No volume this reads: formatted as something else, or damaged.
    NoVolume(FatError),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unread::Blank => f.write_str("the memory card is not formatted"),
            Unread::NoVolume(e) => write!(f, "the memory card's files can't be read: {e}"),
        }
    }
}

impl core::error::Error for Unread {}

/// A card, its volume found and its live files listed.
#[derive(Clone, Debug)]
pub struct Card {
    /// The volume's bytes, as far as the card has any.
    volume: Vec<u8>,
    files: BTreeMap<EntryId, File>,
    entries: Vec<Entry>,
    folders: Vec<Folder>,
    used: u64,
    room: u64,
}

impl Card {
    /// The files of `image`.
    ///
    /// # Errors
    /// [`Unread`].
    pub fn open(image: &Image) -> Result<Card, Unread> {
        if image.is_blank() {
            return Err(Unread::Blank);
        }
        let raw = image.used();
        let at = ngfxe_fmt_fat::find(&raw);
        let volume = raw.get(at..).unwrap_or_default().to_vec();
        let v = Volume::open(&volume).map_err(Unread::NoVolume)?;
        let limits = Limits {
            entries: MAX_ENTRIES,
            depth: MAX_DEPTH,
        };
        let files: BTreeMap<EntryId, File> = v
            .files(&limits)
            .into_iter()
            .map(|f| (EntryId::on_card(f.at), f))
            .collect();
        let (mut entries, mut folders) = (Vec::new(), Vec::new());
        // files linked to one another's clusters give no more bytes than the volume has
        let mut left = volume.len() as u64;
        for (&id, f) in &files {
            let attrs = Attrs::Fat(f.attrs);
            let time = f.time.and_then(|t| PhoneTime::new(t.year, t.mdhms));
            if f.is_folder() {
                folders.push(Folder {
                    id,
                    store: Store::Card,
                    folder: f.folder.clone(),
                    name: f.name.clone(),
                    time,
                    attrs,
                });
                continue;
            }
            let taken = left.checked_sub(u64::from(f.size));
            let bytes = if taken.is_some() { v.read(f) } else { Vec::new() };
            left = taken.unwrap_or(left);
            let kind = sniff(&bytes, Hint::name(&f.name));
            let mut marks = Marks::default();
            if attrs.forward_locked() {
                marks.add(Mark::ForwardLocked);
            }
            if taken.is_none() || bytes.is_empty() && f.size > 0 {
                marks.add(Mark::NoData);
            } else if f.short || whole(&bytes, kind.kind) == Whole::No {
                marks.add(Mark::CutShort);
            }
            entries.push(Entry {
                id,
                store: Store::Card,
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
        entries.sort_by_cached_key(Entry::path);
        let (used, room) = v.space();
        Ok(Card {
            volume,
            files,
            entries,
            folders,
            used,
            room,
        })
    }

    /// The live files, by path.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The live folders.
    #[must_use]
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// The bytes its files and folders take, and those there are for them.
    #[must_use]
    pub fn space(&self) -> (u64, u64) {
        (self.used, self.room)
    }

    /// A file's bytes.
    ///
    /// # Errors
    /// [`Refusal::NoEntry`] for an id no file has, [`Refusal::NoData`] for one whose bytes are not there.
    pub fn read(&self, id: EntryId) -> Result<Vec<u8>, Refusal> {
        let file = self.files.get(&id).filter(|f| !f.is_folder());
        let file = file.ok_or(Refusal::NoEntry(id))?;
        let bytes = Volume::open(&self.volume).map(|v| v.read(file)).unwrap_or_default();
        if bytes.is_empty() && file.size > 0 {
            return Err(Refusal::NoData(id));
        }
        Ok(bytes)
    }
}

/// A file for a new card.
#[derive(Clone, Copy, Debug)]
pub struct NewFile<'a> {
    /// The folders it goes into, from the card's top.
    pub folder: &'a [String],
    /// Its name on the card.
    pub name: &'a str,
    /// Its bytes; `None` for a folder.
    pub data: Option<&'a [u8]>,
    /// Its time, the card's own where it has none.
    pub time: Option<PhoneTime>,
}

/// Why no card was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotMade {
    /// No card has this size.
    Size(CardError),
    /// The files do not go on it.
    Files(MakeError),
}

impl fmt::Display for NotMade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotMade::Size(e) => e.fmt(f),
            NotMade::Files(e) => e.fmt(f),
        }
    }
}

impl core::error::Error for NotMade {}

/// The name a new card has, the one the 6230 gives a card it formats \[C:run\].
const LABEL: &str = "Memory card";

/// The bytes a new card of `sectors` has for files and folders; `None` for no card's size.
#[must_use]
pub fn room(sectors: u32) -> Option<u64> {
    ngfxe_fmt_fat::room(sectors)
}

/// A phone's time as a FAT entry holds it.
fn dos(t: PhoneTime) -> Dos {
    Dos {
        year: t.year,
        mdhms: [t.month, t.day, t.hour, t.minute, t.second],
    }
}

/// A new card of `sectors`, formatted at `now`, with `files` on it.
///
/// # Errors
/// [`NotMade`].
pub fn make(sectors: u32, now: PhoneTime, files: &[NewFile<'_>]) -> Result<Image, NotMade> {
    let mut card = Image::blank(sectors).map_err(NotMade::Size)?;
    let new: Vec<New<'_>> = files
        .iter()
        .map(|f| New {
            folder: f.folder,
            name: f.name,
            data: f.data,
            time: f.time.map(dos),
        })
        .collect();
    // another number for each moment a card is made at
    let serial = [now.day, now.hour, now.minute, now.second];
    let format = Format {
        sectors: card.sectors(),
        before: 0,
        serial: u32::from_le_bytes(serial),
        label: LABEL,
        time: dos(now),
    };
    let put = &mut |n: u32, s: &[u8; SECTOR]| {
        card.write(n, s);
    };
    ngfxe_fmt_fat::make(&format, &new, put).map_err(NotMade::Files)?;
    Ok(card)
}

/// Why a card was not changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotChanged {
    /// Its files can't be read.
    Unread(Unread),
    /// The change can't be made.
    Edit(EditError),
}

impl fmt::Display for NotChanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotChanged::Unread(e) => e.fmt(f),
            NotChanged::Edit(e) => e.fmt(f),
        }
    }
}

impl core::error::Error for NotChanged {}

/// Adds a file of `data` named `name` into `folder` of the card `image` (its names from the top; a folder that is not there is
/// made), written at `now`: in place, as a card reader adds one.
///
/// # Errors
/// [`NotChanged`]; the card is as it was.
pub fn add(image: &mut Image, folder: &[String], name: &str, data: &[u8], now: PhoneTime) -> Result<(), NotChanged> {
    change(image, |v| v.add(folder, name, data, dos(now)))
}

/// The bytes `files` take of the card `image`, each its folder from the card's top, its name and its bytes' length, added in
/// order as [`add`] adds them, counted before their bytes are read: their bytes in whole clusters, the folders made on
/// their way and their folders' entries.
///
/// # Errors
/// [`NotChanged`]: [`EditError::Full`] where they take more than is free, with what they take in all and what is free;
/// else what [`add`] would say.
pub fn need(image: &Image, files: &[(Vec<String>, String, u64)], now: PhoneTime) -> Result<u64, NotChanged> {
    if image.is_blank() {
        return Err(NotChanged::Unread(Unread::Blank));
    }
    let raw = image.used();
    let at = ngfxe_fmt_fat::find(&raw);
    let v = Volume::open(raw.get(at..).unwrap_or_default()).map_err(|e| NotChanged::Unread(Unread::NoVolume(e)))?;
    let files: Vec<(&[String], &str, u64)> = files
        .iter()
        .map(|(folder, name, len)| (folder.as_slice(), name.as_str(), *len))
        .collect();
    v.need(&files, dos(now)).map_err(NotChanged::Edit)
}

/// Deletes the file `name` of `folder` from the card `image`, as a card reader deletes one: its clusters freed, its bytes left
/// until another file takes their place.
///
/// # Errors
/// [`NotChanged`]; the card is as it was.
pub fn delete(image: &mut Image, folder: &[String], name: &str) -> Result<(), NotChanged> {
    change(image, |v| v.delete(folder, name))
}

/// Makes a folder `name` in `folder` of the card `image` (its names from the top), with nothing in it, at `now`, as a card
/// reader makes one.
///
/// # Errors
/// [`NotChanged`]; the card is as it was.
pub fn add_folder(image: &mut Image, folder: &[String], name: &str, now: PhoneTime) -> Result<(), NotChanged> {
    change(image, |v| v.add_folder(folder, name, dos(now)))
}

/// Deletes the folder `folder` (its names from the top) and all there is in it from the card `image`, as a card reader deletes
/// one.
///
/// # Errors
/// [`NotChanged`]; the card is as it was.
pub fn delete_folder(image: &mut Image, folder: &[String]) -> Result<(), NotChanged> {
    change(image, |v| v.delete_folder(folder))
}

/// Makes the change `edit` gives on the card's volume.
fn change(
    image: &mut Image,
    edit: impl FnOnce(&Volume<'_>) -> Result<Vec<Write>, EditError>,
) -> Result<(), NotChanged> {
    if image.is_blank() {
        return Err(NotChanged::Unread(Unread::Blank));
    }
    let raw = image.used();
    let at = ngfxe_fmt_fat::find(&raw);
    let v = Volume::open(raw.get(at..).unwrap_or_default()).map_err(|e| NotChanged::Unread(Unread::NoVolume(e)))?;
    let writes = edit(&v).map_err(NotChanged::Edit)?;
    for w in writes {
        write_at(image, at.saturating_add(w.at), &w.bytes);
    }
    Ok(())
}

/// Writes `bytes` onto the card from its byte `at` on, sector by sector, as far as the card goes.
fn write_at(image: &mut Image, at: usize, bytes: &[u8]) {
    let mut done = 0usize;
    while let Some(rest) = bytes.get(done..)
        && !rest.is_empty()
    {
        let pos = at.saturating_add(done);
        let (n, off) = (pos / SECTOR, pos % SECTOR);
        let Some(mut sector) = u32::try_from(n).ok().and_then(|n| image.sector(n)).copied() else {
            return;
        };
        let len = SECTOR.saturating_sub(off).min(rest.len());
        if let (Some(to), Some(from)) = (sector.get_mut(off..off.saturating_add(len)), rest.get(..len)) {
            to.copy_from_slice(from);
        }
        image.write(u32::try_from(n).unwrap_or(u32::MAX), &sector);
        done = done.saturating_add(len);
    }
}
