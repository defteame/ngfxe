// SPDX-License-Identifier: MPL-2.0

//! The FileManager's files as entries: its objects and data in the permanent memory's records, with where each lies.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_fmt_pm::filemanager::{FileManager, Object, REC_FILES, REC_OBJ, ROOT_PARENT};
use ngfxe_fmt_pm::store::REC_HDR;
use ngfxe_fmt_pm::{Scan, Space};
use ngfxe_media::{Hint, Whole, sniff, whole};

use crate::entry::{Attrs, Entry, EntryId, Folder, Mark, Marks, PhoneTime, Store};
use crate::{Layout, MAX_DEPTH, Piece};

/// What an object's id is or'ed with in the phone's own file service, and in a parent's field.
const SERVICE: u32 = 0x0001_0000;

/// The FileManager of an image.
#[derive(Clone, Debug)]
pub(crate) struct Objects<'a> {
    fm: FileManager<'a>,
    /// Where each record of the FileManager's lies, by its id and sub-index.
    at: BTreeMap<(u16, u16), Vec<Range<usize>>>,
    /// Where each of those records' data is in the image, by its header's address.
    data_at: BTreeMap<u32, Range<usize>>,
    /// The records there are two live copies of.
    twice: BTreeSet<(u16, u16)>,
    /// The object each data record belongs to: the first that names it. The phone gives each file its own, so a second
    /// object that names it is damage, and no image makes more bytes than it holds.
    owner: BTreeMap<(u16, u16), u16>,
    /// The pages the FileManager's records are written to.
    spans: Vec<Range<usize>>,
}

/// An object's id of an entry's, when it is one.
fn object_id(id: EntryId) -> Option<u16> {
    u16::try_from(id.0.checked_sub(SERVICE)?).ok()
}

impl<'a> Objects<'a> {
    pub(crate) fn read(space: &Space<'a>, layout: &Layout, records: &Scan) -> Objects<'a> {
        let fm = FileManager::read(space, records);
        let mut at: BTreeMap<(u16, u16), Vec<Range<usize>>> = BTreeMap::new();
        let mut data_at = BTreeMap::new();
        for r in records.records.iter().chain(&records.replaced) {
            if (r.id == REC_OBJ || REC_FILES.contains(&r.id))
                && let Some(range) = layout.range(r.addr, r.total)
            {
                at.entry((r.id, r.sub)).or_default().push(range);
                if let Some(data) = r.addr.checked_add(REC_HDR).and_then(|a| layout.range(a, r.len)) {
                    data_at.insert(r.addr, data);
                }
            }
        }
        let mut owner = BTreeMap::new();
        for o in fm.objects.values().filter(|o| !o.is_folder()) {
            owner.entry((o.data_rec, o.data_sub)).or_insert(o.id);
        }
        let categories: BTreeSet<u8> = REC_FILES
            .iter()
            .chain(&[REC_OBJ])
            .filter_map(|id| layout.geometry.type_of(*id))
            .map(|t| t.category)
            .collect();
        let pages = layout
            .geometry
            .device(0)
            .into_iter()
            .filter(|p| p.category.is_some_and(|c| categories.contains(&c)))
            .filter_map(|p| layout.range(p.addr, p.sector))
            .collect();
        Objects {
            fm,
            at,
            data_at,
            twice: records.twice.clone(),
            owner,
            spans: pages,
        }
    }

    /// The live objects.
    #[cfg(feature = "analysis")]
    pub(crate) fn objects(&self) -> impl Iterator<Item = &Object> {
        self.fm.objects.values()
    }

    /// The live folder of the object id `id`.
    #[cfg(feature = "analysis")]
    pub(crate) fn folder(&self, id: u16) -> Option<&Object> {
        self.fm.objects.get(&id).filter(|o| o.is_folder())
    }

    /// How many objects.
    pub(crate) fn len(&self) -> usize {
        self.fm.objects.len()
    }

    pub(crate) fn spans(&self) -> Vec<Range<usize>> {
        self.spans.clone()
    }

    fn object(&self, id: EntryId) -> Option<&Object> {
        self.fm.objects.get(&object_id(id)?)
    }

    /// The object's data, when it is its own.
    fn data(&self, o: &Object) -> Option<&[u8]> {
        let key = (o.data_rec, o.data_sub);
        (self.owner.get(&key) == Some(&o.id))
            .then(|| self.fm.data.get(&key).map(AsRef::as_ref))
            .flatten()
    }

    pub(crate) fn record(&self, id: EntryId) -> Option<(u16, u16)> {
        self.object(id)
            .filter(|o| !o.is_folder())
            .map(|o| (o.data_rec, o.data_sub))
    }

    pub(crate) fn read_data(&self, id: EntryId) -> Option<&[u8]> {
        self.data(self.object(id)?)
    }

    pub(crate) fn pieces(&self, id: EntryId) -> Vec<Piece> {
        let Some(o) = self.object(id).filter(|o| self.data(o).is_some()) else {
            return Vec::new();
        };
        let mut at = 0u64;
        self.fm
            .places
            .get(&(o.data_rec, o.data_sub))
            .into_iter()
            .flatten()
            .filter_map(|a| {
                let range = self.data_at.get(a)?.clone();
                let piece = Piece { at, range };
                at = at.saturating_add(piece.range.len() as u64);
                Some(piece)
            })
            .collect()
    }

    pub(crate) fn extents(&self, id: EntryId) -> Vec<Range<usize>> {
        let Some(o) = self.object(id) else {
            return Vec::new();
        };
        [(REC_OBJ, o.id), (o.data_rec, o.data_sub)]
            .iter()
            .filter_map(|k| self.at.get(k))
            .flatten()
            .cloned()
            .collect()
    }

    /// The names of the folders above an object whose parent is `parent`, from the top: the object under the root is the
    /// store itself and has no name in a path. A chain that loops, or is deeper than [`MAX_DEPTH`], ends there.
    fn folders_above(&self, mut parent: u32) -> Vec<String> {
        let mut names = Vec::new();
        let mut seen: Vec<u16> = Vec::new();
        while names.len() < MAX_DEPTH
            && let Some(o) = self.fm.objects.get(&((parent & 0xFFFF) as u16))
            && o.parent != ROOT_PARENT
            && !seen.contains(&o.id)
        {
            seen.push(o.id);
            names.push(o.name.clone());
            parent = o.parent;
        }
        names.reverse();
        names
    }

    /// The live files and folders.
    pub(crate) fn entries(&self) -> (Vec<Entry>, Vec<Folder>) {
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        for o in self.fm.objects.values() {
            let id = EntryId(SERVICE | u32::from(o.id));
            let attrs = Attrs::FileManager(o.attrs);
            let time = o.time.and_then(|t| PhoneTime::new(t.year, t.mdhms));
            let top = o.parent == ROOT_PARENT;
            let (folder, name) = if top {
                (Vec::new(), String::new())
            } else {
                (self.folders_above(o.parent), o.name.clone())
            };
            if o.is_folder() {
                folders.push(Folder {
                    id,
                    store: Store::FileManager,
                    folder,
                    name,
                    time,
                    attrs,
                });
                continue;
            }
            let data = self.data(o);
            let bytes = data.unwrap_or_default();
            let hint = Hint {
                name: &o.name,
                store_type: Some(o.typ),
            };
            let kind = sniff(bytes, hint);
            let recorded_size = (o.size != 0).then_some(o.size);
            let mut marks = Marks::default();
            if attrs.forward_locked() {
                marks.add(Mark::ForwardLocked);
            }
            if data.is_none() {
                marks.add(Mark::NoData);
            } else if recorded_size.is_some_and(|n| n as usize != bytes.len()) || whole(bytes, kind.kind) == Whole::No {
                marks.add(Mark::CutShort);
            }
            if self.twice.contains(&(REC_OBJ, o.id)) || self.twice.contains(&(o.data_rec, o.data_sub)) {
                marks.add(Mark::TwoCopies);
            }
            files.push(Entry {
                id,
                store: Store::FileManager,
                folder,
                name,
                size: bytes.len() as u64,
                recorded_size,
                time,
                kind,
                store_type: Some(o.typ),
                attrs,
                marks,
                crc16: ngfxe_digest::crc::fman16(bytes),
            });
        }
        (files, folders)
    }
}
