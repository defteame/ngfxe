// SPDX-License-Identifier: MPL-2.0

//! What a phone's flash still holds of files that are no more (feature `analysis`, the firmware studio's alone): the files
//! deleted on the phone, whose records stay until their page is cleaned, and the older copies of files it wrote again.
//!
//! The phone marks a deleted file's object and its data the same way \[C:run: a picture deleted on a 6220\], and writes a
//! file's data again, whole, for each part it receives \[C:run: 4 KiB at a time over the cable\], so an older copy is
//! usually the file's beginning. An object is written again far more often than its data: an older copy of the object alone
//! is no copy of the file.
//!
//! A record gives its bytes to one file here, as in the live listing. Of a FAT volume's files, `given_up` tells.

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fmt_pm::Space;
use ngfxe_fmt_pm::filemanager::{Object, REC_FILES, REC_OBJ, ROOT_PARENT, decode_object};
use ngfxe_fmt_pm::store::{FRAG_MASTER, FRAG_SIMPLE, Fate, RecordRow, dead, fragment_index};
use ngfxe_media::{Hint, Whole, sniff, whole};

use crate::entry::{Attrs, Entry, EntryId, Mark, Marks, PhoneTime, Store};
use crate::given_up::{Gone, gone};
use crate::{Layout, MAX_DEPTH, MAX_ENTRIES, Media, Piece};

/// A file that is no more, found in the flash.
#[derive(Clone, Debug)]
struct Found<'a> {
    bytes: Option<Cow<'a, [u8]>>,
    pieces: Vec<Piece>,
    record: Option<(u16, u16)>,
}

/// The deleted files and the older copies in an image.
#[derive(Clone, Debug, Default)]
pub struct History<'a> {
    entries: Vec<Entry>,
    found: BTreeMap<EntryId, Found<'a>>,
}

/// One copy of a file's data among the dead records.
struct Copy<'a> {
    /// Its records in the order their payloads make it; for a fragmented one without its index.
    rows: Vec<RecordRow>,
    /// Every record it takes, its index too.
    takes: Vec<u32>,
    bytes: Cow<'a, [u8]>,
    /// All its pieces are there.
    complete: bool,
}

/// The dead records of an image, by what they belong to.
struct Dead<'a> {
    space: Space<'a>,
    layout: Layout,
    rows: Vec<RecordRow>,
    by_addr: BTreeMap<u32, RecordRow>,
    /// The records already given to a file.
    given: BTreeSet<u32>,
}

impl<'a> Dead<'a> {
    /// The copies of the data `key` whose records met `fate`, none given yet: one a record, or one a fragmented file's
    /// index with the pieces it names.
    fn copies(&self, key: (u16, u16), fate: Fate) -> Vec<Copy<'a>> {
        let of = |r: &&RecordRow| (r.id, r.sub) == key && r.fate() == fate && !self.given.contains(&r.addr);
        let mut out = Vec::new();
        for r in self.rows.iter().filter(of) {
            let Some(payload) = r.payload(&self.space) else {
                continue;
            };
            if r.fraglink == FRAG_SIMPLE {
                out.push(Copy {
                    rows: Vec::from([*r]),
                    takes: Vec::from([r.addr]),
                    bytes: Cow::Borrowed(payload),
                    complete: true,
                });
            } else if r.fraglink == FRAG_MASTER
                && let Some(addrs) = fragment_index(payload, self.space.order())
            {
                // the pieces up to the first that is gone, each once
                let mut seen = BTreeSet::from([r.addr]);
                let rows: Vec<RecordRow> = addrs
                    .iter()
                    .map_while(|a| {
                        let piece = self.by_addr.get(a).filter(of)?;
                        (piece.fraglink != FRAG_MASTER && seen.insert(*a)).then_some(*piece)
                    })
                    .collect();
                let parts: Vec<&[u8]> = rows.iter().filter_map(|p| p.payload(&self.space)).collect();
                out.push(Copy {
                    complete: rows.len() == addrs.len(),
                    takes: seen.into_iter().collect(),
                    bytes: Cow::Owned(parts.concat()),
                    rows,
                });
            }
        }
        out
    }

    /// Gives `copy`'s records out, and where its bytes lie.
    fn give(&mut self, copy: &Copy<'a>) -> Vec<Piece> {
        self.given.extend(copy.takes.iter().copied());
        let mut at = 0u64;
        copy.rows
            .iter()
            .filter_map(|r| {
                let piece = Piece {
                    range: self.layout.range(r.payload_addr(), r.len)?,
                    at,
                };
                at = at.saturating_add(u64::from(r.len));
                Some(piece)
            })
            .collect()
    }
}

/// The copy that is the deleted object's: the one of the size it records, else the only one there is. Where several files
/// used one data record in turn and none has that size, nothing tells whose a copy is.
fn chosen<'a>(mut copies: Vec<Copy<'a>>, size: u32) -> Option<Copy<'a>> {
    if size != 0
        && let Some(i) = copies.iter().position(|c| c.bytes.len() == size as usize)
    {
        return Some(copies.swap_remove(i));
    }
    let only = copies.pop();
    only.filter(|_| copies.is_empty())
}

impl<'a> Media<'a> {
    /// The files that are no more, as far as the flash still holds them.
    #[must_use]
    pub fn history(&self) -> History<'a> {
        let space = self.layout.space(self.image);
        let rows = dead(&space, &self.layout.geometry, 0);
        let mut left = Dead {
            by_addr: rows.iter().map(|r| (r.addr, *r)).collect(),
            rows,
            space,
            layout: self.layout.clone(),
            given: BTreeSet::new(),
        };
        let objects: Vec<(u32, Object)> = left
            .rows
            .iter()
            .filter(|r| r.id == REC_OBJ && r.fate() == Fate::Deleted)
            .filter_map(|r| {
                Some((
                    r.addr,
                    decode_object(r.sub, r.payload(&left.space)?, left.space.order())?,
                ))
            })
            .collect();
        // a folder deleted with what was in it
        let folders: BTreeMap<u16, Object> = objects
            .iter()
            .filter(|(_, o)| o.is_folder())
            .map(|(_, o)| (o.id, o.clone()))
            .collect();
        let mut out = History::default();
        for (addr, o) in objects.iter().filter(|(_, o)| !o.is_folder()).take(MAX_ENTRIES) {
            let key = (o.data_rec, o.data_sub);
            let copy = chosen(left.copies(key, Fate::Deleted), o.size);
            let pieces = copy.as_ref().map(|c| left.give(c)).unwrap_or_default();
            let complete = copy.as_ref().is_none_or(|c| c.complete);
            let found = Found {
                bytes: copy.map(|c| c.bytes),
                pieces,
                record: Some(key),
            };
            let folder = self.folders_of(o, &folders);
            out.add(EntryId(*addr), o, folder, Mark::Deleted, complete, found);
        }
        // the older copies, under the file whose data record they were
        let owners: BTreeMap<(u16, u16), (Object, Vec<String>)> = objects
            .iter()
            .map(|(_, o)| o)
            .chain(self.objects.objects())
            .filter(|o| !o.is_folder())
            .map(|o| ((o.data_rec, o.data_sub), (o.clone(), self.folders_of(o, &folders))))
            .collect();
        let rewritten: BTreeSet<(u16, u16)> = left
            .rows
            .iter()
            .filter(|r| REC_FILES.contains(&r.id) && r.fate() == Fate::Superseded)
            .map(|r| (r.id, r.sub))
            .collect();
        for key in rewritten {
            let Some((o, folder)) = owners.get(&key) else { continue };
            for copy in left.copies(key, Fate::Superseded) {
                let room = MAX_ENTRIES.checked_mul(2).is_some_and(|n| out.entries.len() < n);
                let Some(first) = copy.rows.first().filter(|_| room) else {
                    continue;
                };
                let id = EntryId(first.addr);
                let pieces = left.give(&copy);
                let found = Found {
                    bytes: Some(copy.bytes),
                    pieces,
                    record: Some(key),
                };
                // what an older copy lacks is in its nature: its size and its end are not held against it
                let older = Object {
                    size: 0,
                    time: None,
                    ..o.clone()
                };
                out.add(id, &older, folder.clone(), Mark::OlderCopy, true, found);
            }
        }
        for g in self.volume.iter().flat_map(gone) {
            out.add_gone(g, self.layout.base);
        }
        out.entries
            .sort_by(|a, b| (&a.folder, &a.name, a.id).cmp(&(&b.folder, &b.name, b.id)));
        out
    }

    /// The names of the folders above `o`, from the top, through live folders and, past those, deleted ones.
    fn folders_of(&self, o: &Object, deleted: &BTreeMap<u16, Object>) -> Vec<String> {
        let mut names = Vec::new();
        let mut seen: BTreeSet<u16> = BTreeSet::new();
        let mut parent = o.parent;
        while names.len() < MAX_DEPTH
            && let id = (parent & 0xFFFF) as u16
            && seen.insert(id)
            && let Some(f) = self.objects.folder(id).or_else(|| deleted.get(&id))
            && f.parent != ROOT_PARENT
        {
            names.push(f.name.clone());
            parent = f.parent;
        }
        names.reverse();
        names
    }
}

impl<'a> History<'a> {
    /// A volume's file, in an image whose first byte is at `base`.
    fn add_gone(&mut self, g: Gone, base: u32) {
        let f = g.file;
        let id = EntryId(u32::try_from(g.at).map_or(u32::MAX, |at| at.saturating_add(base)));
        let attrs = Attrs::Fat(f.attrs);
        let kind = sniff(&g.bytes, Hint::name(&f.name));
        let mut marks = Marks::default();
        marks.add(if g.replaced { Mark::OlderCopy } else { Mark::Deleted });
        if attrs.forward_locked() {
            marks.add(Mark::ForwardLocked);
        }
        if g.bytes.is_empty() {
            marks.add(Mark::NoData);
        } else if g.bytes.len() as u64 != u64::from(f.size) || whole(&g.bytes, kind.kind) == Whole::No {
            marks.add(Mark::CutShort);
        }
        self.entries.push(Entry {
            id,
            store: Store::Fat,
            folder: f.folder,
            name: f.name,
            size: g.bytes.len() as u64,
            recorded_size: Some(f.size),
            time: f.time.and_then(|t| PhoneTime::new(t.year, t.mdhms)),
            kind,
            store_type: None,
            attrs,
            marks,
            crc16: ngfxe_digest::crc::fman16(&g.bytes),
        });
        let bytes = (!g.bytes.is_empty()).then_some(Cow::Owned(g.bytes));
        self.found.insert(
            id,
            Found {
                bytes,
                pieces: g.pieces,
                record: None,
            },
        );
    }

    fn add(&mut self, id: EntryId, o: &Object, folder: Vec<String>, what: Mark, complete: bool, found: Found<'a>) {
        let bytes = found.bytes.as_deref().unwrap_or_default();
        let attrs = Attrs::FileManager(o.attrs);
        let kind = sniff(
            bytes,
            Hint {
                name: &o.name,
                store_type: Some(o.typ),
            },
        );
        let recorded_size = (o.size != 0).then_some(o.size);
        let mut marks = Marks::default();
        marks.add(what);
        if attrs.forward_locked() {
            marks.add(Mark::ForwardLocked);
        }
        if found.bytes.is_none() {
            marks.add(Mark::NoData);
        } else if what == Mark::Deleted
            && (!complete
                || recorded_size.is_some_and(|n| n as usize != bytes.len())
                || whole(bytes, kind.kind) == Whole::No)
        {
            marks.add(Mark::CutShort);
        }
        self.entries.push(Entry {
            id,
            store: Store::FileManager,
            folder,
            name: o.name.clone(),
            size: bytes.len() as u64,
            recorded_size,
            time: o.time.and_then(|t| PhoneTime::new(t.year, t.mdhms)),
            kind,
            store_type: Some(o.typ),
            attrs,
            marks,
            crc16: ngfxe_digest::crc::fman16(bytes),
        });
        self.found.insert(id, found);
    }

    /// The files, by path: each marked [`Mark::Deleted`] or [`Mark::OlderCopy`]. An id is the flash address of the record or
    /// the directory entry that tells of it.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The bytes of the file of `id`, as far as they are there.
    #[must_use]
    pub fn read(&self, id: EntryId) -> Option<&[u8]> {
        self.found.get(&id)?.bytes.as_deref()
    }

    /// Where in the image they are, in the file's order.
    #[must_use]
    pub fn pieces(&self, id: EntryId) -> &[Piece] {
        self.found.get(&id).map_or(&[], |f| &f.pieces)
    }

    /// The record its data were in.
    #[must_use]
    pub fn record(&self, id: EntryId) -> Option<(u16, u16)> {
        self.found.get(&id)?.record
    }
}
