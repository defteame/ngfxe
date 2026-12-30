// SPDX-License-Identifier: MPL-2.0

//! A Symbian OS phone's files: those on its C: drive ([`drive`]) and a Series 60 phone's tones, in its ROM drive, Z:.
//!
//! A phone with a DiskOnChip keeps its C: there, as a FAT volume, and its image here is that volume by itself
//! ([`is_symbian`] takes both). What follows is of the Series 60 phones, which have all in one flash.
//!
//! The flash image is the phone's NOR dies end to end, one die a chip select. The core's boot memory map says where the CPU
//! reads the ROM, as flash addresses; a chip select is 32 MiB of them, and the dies are of one size, the smallest that holds
//! what the map lays in any \[C:run: the 7610's 16 MiB, the 6600's 8 MiB; the ROM's trees read whole under both\].
//!
//! [`crate::Media::entries`] has what a person has on the phone: the drive's folders but the system's own (`System`, the
//! browser's `cache`), and of `System` the installed Java apps' JARs and descriptors; of the ROM, the tones the phone offers
//! beside a person's own. [`DriveNode`]s are every file and folder of either drive.
//!
//! At its first start a phone copies pictures and other files out of its ROM to C: \[C:run: the 7610's `Rose.jpg`, the 6600's
//! `Slide.mix`, the `1.ota` to `4.ota` of both\]. A file on C: with the bytes of one in the ROM came with the phone.
//!
//! What a person keeps in the system's databases is given as records ([`Kept`]). A record with something in it that is not
//! understood is left out and counted.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_fmt_lffs::{Node, find};
use ngfxe_fmt_symbian::rom::{Kernel, RomHeader};
use ngfxe_fw_mcu::wd2::{self, CORE_ENTRY};
use ngfxe_media::mms::Pdu;
use ngfxe_media::personal::{Calendar, Call, Contact, Note, TextMessage};
use ngfxe_media::{Hint, Whole, sniff, whole};

mod calendar;
mod calls;
mod clock;
mod contacts;
mod drive;
mod images;
mod kept;
mod messages;
mod multimedia;
mod nodes;
mod notes;

pub use kept::Kept;
pub use nodes::{DriveNode, Rom};

use self::calendar::Planned;
use self::clock::{Clock, Home};
use self::drive::{Drive, is_unmade, is_volume};
use self::messages::Index;
use crate::entry::{Attrs, Entry, EntryId, Folder, Mark, Marks, Store};
use crate::{Piece, Refusal};

/// The bytes of a boot block read for its header, its maps and its digest table.
const BOOT: usize = wd2::DIGESTS_AT + 2 * wd2::ENTRY_LEN;
/// The folder in a folder of pictures the phone keeps small ones of them in \[C:run: the 7610 and the 6600 make it in
/// `Nokia/Images` at their first start\].
const SMALL_PICTURES: &str = "_PAlbTN";

/// A multimedia message in a Series 60 phone's own memory.
#[derive(Clone, Debug)]
pub struct Multimedia {
    /// The file that says what it is, with the time the phone lists the message by.
    pub file: Entry,
    /// The files it is in, that one the first, and its parts' own among them.
    pub files: Vec<EntryId>,
    /// The bytes of those files, one after the other: they change for as long as the phone writes any of them.
    pub bytes: Vec<u8>,
    /// What the phone calls the folder it is in.
    pub folder: String,
    /// What it says and its parts, as if it had been read as it was sent.
    pub pdu: Pdu,
}

/// The files of a Symbian OS phone's image.
#[derive(Clone, Debug)]
pub(crate) struct Series60<'a> {
    image: &'a [u8],
    drive: Drive<'a>,
    /// Where the drive is in the image.
    at: usize,
    tones: Vec<DriveNode>,
    /// The drive's listed files that are copies of the ROM's.
    copies: Vec<EntryId>,
    clock: Clock,
    /// The city it is at home in, where it says so.
    home: Option<Home>,
}

/// Whether `image` is a Series 60 phone's flash: a WD2 core's boot block heads it.
#[must_use]
pub fn is_series60(image: &[u8]) -> bool {
    let boot = image.get(..BOOT).unwrap_or_default();
    RomHeader::parse(boot).is_some_and(|h| h.kernel == Kernel::Eka1 && h.base == wd2::ROM_BASE)
        && wd2::digests(boot).is_some_and(|t| t.iter().any(|d| d.entry == CORE_ENTRY))
}

/// Whether `image` is a Symbian OS phone's memory: a Series 60 phone's flash ([`is_series60`]), or the C: of one that
/// keeps it on a DiskOnChip, by itself, made or not yet ([`ngfxe_card::volumes::drive`]).
#[must_use]
pub fn is_symbian(image: &[u8]) -> bool {
    is_series60(image) || is_volume(image) || is_unmade(image)
}

/// Whether what is called `name` in `folder` of a Series 60 phone's memory, or of its card, is a person's to see, a folder
/// with `is_folder`: not in the system's folder, or an installed Java app's part, and none of the small pictures the phone
/// makes of the others for its list of them.
#[must_use]
pub fn is_persons(folder: &[String], name: &str, is_folder: bool) -> bool {
    let top = folder.first().map_or(name, String::as_str);
    if top.eq_ignore_ascii_case("System") {
        let app = matches!(folder, [_, m, _] if m.eq_ignore_ascii_case("MIDlets"));
        let part = name
            .rsplit_once('.')
            .is_some_and(|(_, e)| ["jar", "jad"].iter().any(|k| e.eq_ignore_ascii_case(k)));
        return app && part && !is_folder;
    }
    let mut path = folder.iter().map(String::as_str).chain([name]);
    !path.any(|f| f.eq_ignore_ascii_case(SMALL_PICTURES))
}

/// Whether the drive's `node` is a person's to see. The browser's own folder is on the drive alone.
fn listed(node: &Node) -> bool {
    let top = node.folder.first().unwrap_or(&node.name);
    !top.eq_ignore_ascii_case("cache") && is_persons(&node.folder, &node.name, node.is_folder)
}

impl<'a> Series60<'a> {
    /// The files of `image`, [`is_symbian`]'s, whose ROM drive is `rom`.
    ///
    /// # Errors
    /// [`Refusal::NoDrive`] where the phone has not made its C: yet, [`Refusal::Drive`] where it does not read whole.
    pub(crate) fn read(image: &'a [u8], rom: &Rom) -> Result<Series60<'a>, Refusal> {
        let (at, drive) = if is_volume(image) {
            (0, Drive::fat(image)?)
        } else {
            let at = find(image).ok_or(Refusal::NoDrive)?;
            (at.start, Drive::log(image.get(at).unwrap_or_default())?)
        };
        let mut phone = Series60 {
            image,
            drive,
            at,
            tones: rom.nodes().iter().filter(|n| n.is_tone()).cloned().collect(),
            copies: Vec::new(),
            clock: Clock::of(None),
            home: None,
        };
        phone.copies = phone.copied(rom);
        if let Some(set) = phone.file(&clock::FILE) {
            let set = phone.drive.read(set.number).unwrap_or_default();
            (phone.clock, phone.home) = (Clock::of(Some(&set)), Home::of(Some(&set)));
        }
        Ok(phone)
    }

    /// The listed files that have the bytes of one in `rom`; only those of a size that one there has are read for it.
    fn copied(&self, rom: &Rom) -> Vec<EntryId> {
        let is_copy = |n: &&Node| {
            let mut alike = rom
                .nodes()
                .iter()
                .filter(|r| r.size == n.size && !r.is_folder)
                .peekable();
            if n.is_folder || n.size == 0 || alike.peek().is_none() {
                return false;
            }
            let bytes = self.drive.read(n.number);
            bytes.is_some_and(|b| alike.any(|r| rom.bytes(r, self.image).is_some_and(|own| own[..] == b[..])))
        };
        self.nodes()
            .filter(is_copy)
            .map(|n| EntryId::in_drive(n.number))
            .collect()
    }

    /// Whether `file` is in the ROM, or a copy of one there.
    pub(crate) fn of_rom(&self, file: &Entry) -> bool {
        file.store == Store::Rom || self.copies.contains(&file.id)
    }

    /// The drive's file at `path`, the names of its folders and its own.
    fn file(&self, path: &[&str]) -> Option<&Node> {
        self.drive.nodes().iter().find(|n| {
            let names = n.folder.iter().map(String::as_str).chain([n.name.as_str()]);
            !n.is_folder
                && n.folder.len().checked_add(1) == Some(path.len())
                && names.zip(path).all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    }

    /// What `read` makes of the drive's file at `path`: nothing kept where there is none yet, `None` where it does not read.
    fn kept<T>(&self, path: &[&str], read: impl Fn(&[u8]) -> Option<Kept<T>>) -> Option<Kept<T>> {
        let Some(node) = self.file(path) else {
            return Some(Kept::of(core::iter::empty(), 0));
        };
        read(&self.drive.read(node.number)?)
    }

    pub(crate) fn contacts(&self) -> Option<Kept<Contact>> {
        self.kept(&["System", "Data", "Contacts.cdb"], contacts::read)
    }

    /// The calendar, the to-do list and the notes, and how many more of them could not be read.
    pub(crate) fn calendar(&self) -> Option<(Calendar, u32)> {
        let planned = self.kept(&["System", "Data", "Calendar"], |file| calendar::read(file, self.home))?;
        let mut notes = self.kept(&["System", "Data", "Notepad.dat"], calendar::notes)?;
        let apart = self.notes_apart();
        notes.records.extend(apart.records);
        notes.lost = notes.lost.saturating_add(apart.lost);
        let mut all = Calendar {
            notes: notes.records,
            ..Calendar::default()
        };
        for p in planned.records {
            match p {
                Planned::Event(e) => all.events.push(e),
                Planned::Todo(t) => all.todos.push(t),
            }
        }
        Some((all, planned.lost.saturating_add(notes.lost)))
    }

    /// The notes of a phone that keeps each in a file of its own.
    fn notes_apart(&self) -> Kept<Note> {
        let one = |n: &&Node| {
            let same = |(a, b): (&String, &str)| a.eq_ignore_ascii_case(b);
            !n.is_folder && n.folder.len() == notes::FOLDER.len() && n.folder.iter().zip(notes::FOLDER).all(same)
        };
        let read = |n: &Node| {
            Some(Note {
                location: n.number,
                text: notes::read(&self.drive.read(n.number)?)?,
            })
        };
        Kept::of(self.drive.nodes().iter().filter(one).map(read), 0)
    }

    pub(crate) fn calls(&self) -> Option<Kept<Call>> {
        self.kept(&["System", "Data", "Logdbu.dat"], |file| calls::read(file, self.clock))
    }

    /// A file of the phone's folder of messages.
    fn mail(&self, path: &[&str]) -> Option<&Node> {
        self.file(&[&["System", "Mail"], path].concat())
    }

    pub(crate) fn messages(&self) -> Option<Kept<TextMessage>> {
        let of = |path: &[&str]| self.drive.read(self.mail(path)?.number);
        self.kept(&["System", "Mail", "Index"], |index| {
            Some(messages::read(&Index::open(index)?, of))
        })
    }

    pub(crate) fn multimedia(&self) -> Option<Kept<Multimedia>> {
        let of = |path: &[&str]| self.drive.read(self.mail(path)?.number);
        let whole = |held: multimedia::Held| {
            let node = |path: &Vec<String>| self.mail(&path.iter().map(String::as_str).collect::<Vec<&str>>());
            let nodes = held.files.iter().map(node).collect::<Option<Vec<&Node>>>()?;
            let mut file = self.entry(nodes.first()?);
            file.time = held.time.and_then(|t| Clock::AS_KEPT.time(u64::try_from(t).ok()?));
            Some(Multimedia {
                file,
                files: nodes.iter().map(|n| EntryId::in_drive(n.number)).collect(),
                bytes: held.bytes,
                folder: held.folder,
                pdu: held.pdu,
            })
        };
        self.kept(&["System", "Mail", "Index"], |index| {
            let read = multimedia::read(&Index::open(index)?, of);
            Some(Kept::of(read.into_iter().map(|held| whole(held?)), 0))
        })
    }

    /// Every file and folder of the drive.
    pub(crate) fn all(&self) -> Vec<DriveNode> {
        let node = |n: &Node| {
            let mut marks = Marks::default();
            if n.writing {
                marks.add(Mark::BeingWritten);
            }
            let id = EntryId::in_drive(n.number);
            DriveNode {
                id,
                store: Store::Drive,
                folder: n.folder.clone(),
                name: n.name.clone(),
                is_folder: n.is_folder,
                size: if n.is_folder { 0 } else { n.size },
                time: self.clock.time(n.time),
                attrs: Attrs::Symbian(n.attrs.to_le_bytes()[0]),
                persons: listed(n),
                marks,
                places: if n.is_folder { Vec::new() } else { self.pieces(id) },
            }
        };
        self.drive.nodes().iter().map(node).collect()
    }

    /// The drive's nodes that are listed.
    fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.drive.nodes().iter().filter(|n| listed(n))
    }

    pub(crate) fn len(&self) -> usize {
        self.nodes().count().saturating_add(self.tones.len())
    }

    /// `r` of the drive as a range of the image.
    fn placed(&self, r: &Range<usize>) -> Range<usize> {
        self.at.saturating_add(r.start)..self.at.saturating_add(r.end)
    }

    /// Where the drive is: the ROM never changes.
    pub(crate) fn span(&self) -> Range<usize> {
        self.placed(&(0..self.drive.len()))
    }

    pub(crate) fn space(&self) -> (u64, u64) {
        self.drive.space()
    }

    pub(crate) fn unfinished(&self) -> bool {
        self.drive.unfinished()
    }

    pub(crate) fn damaged(&self) -> bool {
        self.drive.damaged()
    }

    fn tone(&self, id: EntryId) -> Option<&DriveNode> {
        self.tones.iter().find(|t| t.id == id)
    }

    pub(crate) fn read_data(&self, id: EntryId) -> Option<Cow<'a, [u8]>> {
        if let Some(number) = id.number() {
            return self.drive.read(number).map(Cow::Owned);
        }
        self.tone(id)?.bytes(self.image)
    }

    pub(crate) fn extents(&self, id: EntryId) -> Vec<Range<usize>> {
        match id.number() {
            Some(n) => self.drive.extents(n).iter().map(|r| self.placed(r)).collect(),
            None => self.pieces(id).into_iter().map(|p| p.range).collect(),
        }
    }

    pub(crate) fn pieces(&self, id: EntryId) -> Vec<Piece> {
        if let Some(n) = id.number() {
            let piece = |(at, r): (u64, Range<usize>)| Piece {
                range: self.placed(&r),
                at,
            };
            return self.drive.pieces(n).into_iter().map(piece).collect();
        }
        self.tone(id).map(|t| t.places.clone()).unwrap_or_default()
    }

    /// The drive's file `n`.
    fn entry(&self, n: &Node) -> Entry {
        let id = EntryId::in_drive(n.number);
        let bytes = self.read_data(id).unwrap_or_default();
        let kind = sniff(&bytes, Hint::name(&n.name));
        let mut marks = Marks::default();
        if n.writing || whole(&bytes, kind.kind) == Whole::No {
            marks.add(Mark::CutShort);
        }
        Entry {
            id,
            store: Store::Drive,
            folder: n.folder.clone(),
            name: n.name.clone(),
            size: bytes.len() as u64,
            recorded_size: Some(n.size),
            time: self.clock.time(n.time),
            kind,
            store_type: None,
            attrs: Attrs::Symbian(n.attrs.to_le_bytes()[0]),
            marks,
            crc16: ngfxe_digest::crc::fman16(&bytes),
        }
    }

    /// The listed files and folders.
    pub(crate) fn entries(&self) -> (Vec<Entry>, Vec<Folder>) {
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        for n in self.nodes() {
            if n.is_folder {
                folders.push(Folder {
                    id: EntryId::in_drive(n.number),
                    store: Store::Drive,
                    folder: n.folder.clone(),
                    name: n.name.clone(),
                    time: self.clock.time(n.time),
                    attrs: Attrs::Symbian(n.attrs.to_le_bytes()[0]),
                });
                continue;
            }
            let mut file = self.entry(n);
            if self.of_rom(&file) {
                file.marks.came_with_the_phone();
            }
            files.push(file);
        }
        for t in &self.tones {
            let bytes = self.read_data(t.id).unwrap_or_default();
            let mut marks = Marks::default();
            marks.came_with_the_phone();
            files.push(Entry {
                id: t.id,
                store: Store::Rom,
                folder: t.folder.clone(),
                name: t.name.clone(),
                size: bytes.len() as u64,
                recorded_size: u32::try_from(bytes.len()).ok(),
                time: None,
                kind: sniff(&bytes, Hint::name(&t.name)),
                store_type: None,
                attrs: t.attrs,
                marks,
                crc16: ngfxe_digest::crc::fman16(&bytes),
            });
        }
        (files, folders)
    }
}
