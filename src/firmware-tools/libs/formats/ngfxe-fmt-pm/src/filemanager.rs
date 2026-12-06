// SPDX-License-Identifier: MPL-2.0

//! The phone's FileManager, read out of the PMM (the reference FileManager reader's view). The Gallery, the Java
//! folders and the tones are not a block file system: they are the FileManager's objects laid over PMM records in
//! category 2, measured on a factory extraction \[C\]:
//!
//! ```text
//! record 157 (0x9D), sub = object id -> the 0xE8-byte object:
//!   +0x00 UCS-2BE name (0xC8 bytes)   +0xC8 timestamp {u16 year, u8 month, day, hour, minute, second, 0}
//!   +0xD0 u32 size (0: not recorded)  +0xD4 u16 data sub   +0xD6 u16 data record (158, or 19 for Messages)
//!   +0xD8 u32 type (2 = folder, else the FMAN type)       +0xDC u32 parent (0x0001nnnn; the root 0x0FFFFFFF)
//!   +0xE0 u8 attrs[4]   +0xE4 u32 flags;   a folder's tail: {u32 length, u32 3, {u16 words, id}...}: its children
//! record 158 (0x9E), sub = data sub -> the file's bytes; a file too big for one record is fragmented: fraglink 0
//!   is the index {u16 count, u16 FFFF, u32 record address x count}, fraglink 1..count the pieces in order
//! ```
//!
//! Every rule is the reference FileManager reader's, so the extraction can be held file for file against it: objects
//! from the live records the scan found (a later object with the same id replaces an earlier one; an object shorter
//! than `0xE8` bytes is skipped); a file's bytes from its data sub's live records (the first simple record, else the
//! index's pieces by address when all are there, else the pieces by `fraglink`); a path from the parents up to, not
//! including, the object whose parent is the root; a file that records size 0 (a camera photo) takes the data record's
//! length. The object's `size` is checked, never trusted.
//!
//! The FileManager's contents are private when they came from a data package's content (the factory's extraction) and
//! unit data in a device dump: this module returns bytes and leaves the class to its caller's provenance.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32};
use ngfxe_fw_core::Endian;
use ngfxe_fw_core::entry::{OddByte, until_nul, utf16_lossy};

use crate::store::{FRAG_MASTER, FRAG_SIMPLE, RecordRow, Scan, Space, fragment_index};

/// The object record.
const REC_OBJ: u16 = 157;
/// The file-data record.
const REC_DATA: u16 = 158;
/// An object's fixed length.
const OBJ_BYTES: usize = 0xE8;
/// The folder type.
pub const FOLDER: u32 = 2;
/// The root's parent.
const ROOT_PARENT: u32 = 0x0FFF_FFFF;

/// A timestamp as the object holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Timestamp {
    /// The year.
    pub year: u16,
    /// Month, day, hour, minute, second.
    pub mdhms: [u8; 5],
}

impl core::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let [mo, d, h, mi, s] = self.mdhms;
        write!(f, "{:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}", self.year)
    }
}

/// One FileManager object.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Object {
    /// Its id (the record-157 sub-index).
    pub id: u16,
    /// Its name.
    pub name: String,
    /// The size it records (0: not recorded).
    pub size: u32,
    /// Its data's sub-index.
    pub data_sub: u16,
    /// Its data's record id.
    pub data_rec: u16,
    /// Its type (2: a folder).
    pub typ: u32,
    /// Its parent (`0x0001nnnn`; the root's is `0x0FFFFFFF`).
    pub parent: u32,
    /// Its four attribute bytes.
    pub attrs: [u8; 4],
    /// Its timestamp, unless the year is `0xFFFF`.
    pub time: Option<Timestamp>,
    /// A folder's children, as their big-endian ids.
    pub children: Vec<u128>,
}

impl Object {
    /// Whether it is a folder.
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.typ == FOLDER
    }
}

/// Decodes a record-157 payload, `None` when it is shorter than an object.
#[must_use]
pub fn decode_object(id: u16, payload: &[u8]) -> Option<Object> {
    if payload.len() < OBJ_BYTES {
        return None;
    }
    // UTF-16BE, NUL-padded
    let name = until_nul(utf16_lossy(payload.get(..0xC8)?, Endian::Big, OddByte::Replace));
    let ts = payload.get(0xC8..0xD0)?;
    let year = be_u16(ts, 0)?;
    let time = (year != 0xFFFF).then(|| Timestamp {
        year,
        mdhms: [
            ts.get(2).copied().unwrap_or(0),
            ts.get(3).copied().unwrap_or(0),
            ts.get(4).copied().unwrap_or(0),
            ts.get(5).copied().unwrap_or(0),
            ts.get(6).copied().unwrap_or(0),
        ],
    });
    let mut children = Vec::new();
    let tail = payload.get(OBJ_BYTES..).unwrap_or_default();
    if tail.len() >= 8 && be_u32(tail, 4) == Some(3) {
        let end = tail.len().min(usize::try_from(be_u32(tail, 0)?).unwrap_or(usize::MAX));
        let mut i = 8usize;
        while i.saturating_add(2) <= end {
            let words = usize::from(be_u16(tail, i)?);
            let stop = i.saturating_add(2).saturating_add(words.saturating_mul(2));
            if words == 0 || stop > end || words > 8 {
                break;
            }
            let id = tail
                .get(i.saturating_add(2)..stop)?
                .iter()
                .fold(0u128, |a, b| (a << 8) | u128::from(*b));
            children.push(id);
            i = stop;
        }
    }
    Some(Object {
        id,
        name,
        size: be_u32(payload, 0xD0)?,
        data_sub: be_u16(payload, 0xD4)?,
        data_rec: be_u16(payload, 0xD6)?,
        typ: be_u32(payload, 0xD8)?,
        parent: be_u32(payload, 0xDC)?,
        attrs: [
            *payload.get(0xE0)?,
            *payload.get(0xE1)?,
            *payload.get(0xE2)?,
            *payload.get(0xE3)?,
        ],
        time,
        children,
    })
}

/// A data sub's live records: `(fraglink, header address, payload)`.
type Pieces<'a> = Vec<(u8, u32, &'a [u8])>;

/// The bytes of one data sub from its pieces.
fn assemble(pieces: &Pieces<'_>) -> Vec<u8> {
    if let Some((_, _, p)) = pieces.iter().find(|(f, _, _)| *f == FRAG_SIMPLE) {
        return p.to_vec();
    }
    if let Some((_, _, ix)) = pieces.iter().find(|(f, _, _)| *f == FRAG_MASTER)
        && let Some(addrs) = fragment_index(ix)
    {
        let by_addr: BTreeMap<u32, &[u8]> = pieces.iter().map(|(_, a, p)| (*a, *p)).collect();
        if addrs.iter().all(|a| by_addr.contains_key(a)) {
            return addrs
                .iter()
                .filter_map(|a| by_addr.get(a))
                .flat_map(|p| p.iter().copied())
                .collect();
        }
    }
    let frags: BTreeMap<u8, &[u8]> = pieces
        .iter()
        .filter(|(f, _, _)| *f != FRAG_MASTER && *f != FRAG_SIMPLE)
        .map(|(f, _, p)| (*f, *p))
        .collect();
    frags.values().flat_map(|p| p.iter().copied()).collect()
}

/// A file of the FileManager: its path, its object and its bytes (`None` when it has no data record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File<'fm> {
    /// Its path (`/Gallery/Tones/…`).
    pub path: String,
    /// Its object.
    pub object: &'fm Object,
    /// Its bytes.
    pub data: Option<&'fm [u8]>,
}

impl File<'_> {
    /// Whether the data disagrees with the object's size (0 is "not recorded", never a disagreement) or is missing:
    /// the reference reader's "bad" file.
    #[must_use]
    pub fn bad(&self) -> bool {
        match self.data {
            None => true,
            Some(d) => self.object.size != 0 && d.len() != self.object.size as usize,
        }
    }
}

/// The FileManager over a scanned store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileManager {
    /// The objects by id.
    pub objects: BTreeMap<u16, Object>,
    /// The object ids in first-appearance order (a later duplicate keeps the first one's place).
    pub order: Vec<u16>,
    /// Each data sub's bytes.
    pub data: BTreeMap<u16, Vec<u8>>,
    /// The number of live record-158 records.
    pub data_records: usize,
}

impl FileManager {
    /// Reads the FileManager out of `scan`'s live records over `space`.
    #[must_use]
    pub fn read(space: &Space<'_>, scan: &Scan) -> FileManager {
        let mut objects = BTreeMap::new();
        let mut order = Vec::new();
        let mut pieces: BTreeMap<u16, Pieces<'_>> = BTreeMap::new();
        let mut data_records = 0usize;
        for r in &scan.records {
            let Some(payload) = RecordRow::payload(r, space) else {
                continue;
            };
            if r.id == REC_OBJ {
                if let Some(o) = decode_object(r.sub, payload)
                    && objects.insert(r.sub, o).is_none()
                {
                    order.push(r.sub);
                }
            } else if r.id == REC_DATA {
                pieces.entry(r.sub).or_default().push((r.fraglink, r.addr, payload));
                data_records = data_records.saturating_add(1);
            }
        }
        let data = pieces.iter().map(|(sub, p)| (*sub, assemble(p))).collect();
        FileManager {
            objects,
            order,
            data,
            data_records,
        }
    }

    /// The path of object `id`: the names from it up to, not including, the object whose parent is the root.
    #[must_use]
    pub fn path(&self, id: u16) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut oid = id;
        while let Some(o) = self.objects.get(&oid) {
            if !seen.insert(oid) || o.parent == ROOT_PARENT {
                break;
            }
            parts.push(&o.name);
            oid = (o.parent & 0xFFFF) as u16;
        }
        let mut s = String::from("/");
        for (i, p) in parts.iter().rev().enumerate() {
            if i > 0 {
                s.push('/');
            }
            s.push_str(p);
        }
        s
    }

    /// Every file object, by ascending id, with its path and bytes.
    #[must_use]
    pub fn files(&self) -> Vec<File<'_>> {
        self.objects
            .values()
            .filter(|o| !o.is_folder())
            .map(|o| File {
                path: self.path(o.id),
                object: o,
                data: (o.data_rec == REC_DATA)
                    .then(|| self.data.get(&o.data_sub).map(Vec::as_slice))
                    .flatten(),
            })
            .collect()
    }

    /// Every folder's path.
    #[must_use]
    pub fn folders(&self) -> BTreeSet<String> {
        self.objects
            .values()
            .filter(|o| o.is_folder())
            .map(|o| self.path(o.id))
            .collect()
    }

    /// Every object with its path, sorted by path (ties in first-appearance order): the reference reader's listing.
    #[must_use]
    pub fn listing(&self) -> Vec<(String, &Object)> {
        let mut rows: Vec<(String, &Object)> = self
            .order
            .iter()
            .filter_map(|id| Some((self.path(*id), self.objects.get(id)?)))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    }

    /// What the reference reader's extraction writes: every good file at its path (a later file at the same path
    /// replaces an earlier one), and the paths of the bad ones.
    #[must_use]
    pub fn extraction(&self) -> (BTreeMap<String, &[u8]>, Vec<String>) {
        let mut out = BTreeMap::new();
        let mut bad = Vec::new();
        for f in self.files() {
            match f.data {
                Some(d) if !f.bad() => {
                    out.insert(f.path.trim_start_matches('/').to_owned(), d);
                }
                _ => bad.push(f.path),
            }
        }
        (out, bad)
    }
}

/// One entry a FileManager is compared with (a UCP's content list): its folder path (without a trailing `/`), its name,
/// whether it is a folder, and its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expected<'a> {
    /// The folder path (`/Gallery/Tones`, or empty for the root).
    pub path: &'a str,
    /// The name.
    pub name: &'a str,
    /// Whether it is a folder.
    pub folder: bool,
    /// The bytes.
    pub data: &'a [u8],
}

/// What [`compare`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Files byte-identical on the die.
    pub identical: usize,
    /// Their bytes.
    pub bytes: u64,
    /// Folders expected.
    pub folders: usize,
    /// One line per problem, in the reference reader's words (`MISSING …`, `DIFFERS …`).
    pub problems: Vec<String>,
}

impl Comparison {
    /// The compare's verdict: no problem and at least one identical file.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.problems.is_empty() && self.identical > 0
    }

    /// Its summary line.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "-- {} UCP file(s) byte-identical on the die ({} bytes), {} UCP folder(s), {} problem(s)",
            self.identical,
            self.bytes,
            self.folders,
            self.problems.len()
        )
    }
}

/// Holds `expected` (a content list) against the FileManager, file by file and byte for byte (the factory's check
/// after the content extraction).
#[must_use]
pub fn compare(fm: &FileManager, expected: &[Expected<'_>]) -> Comparison {
    let files = fm.files();
    let mut by_path: BTreeMap<&str, &File<'_>> = BTreeMap::new();
    for f in &files {
        by_path.insert(f.path.as_str(), f);
    }
    let folders = fm.folders();
    let mut c = Comparison::default();
    for e in expected {
        let full = if e.path.is_empty() {
            format!("/{}", e.name)
        } else {
            format!("{}/{}", e.path, e.name)
        };
        if e.folder {
            c.folders = c.folders.saturating_add(1);
            if !folders.contains(&full) {
                c.problems.push(format!("MISSING folder {full}"));
            }
            continue;
        }
        match by_path.get(full.as_str()) {
            None => c.problems.push(format!("MISSING {full}")),
            Some(f) if f.data != Some(e.data) => c.problems.push(format!(
                "DIFFERS {full}: {} vs {} bytes in the UCP",
                f.data
                    .map_or_else(|| String::from("no data"), |d| format!("{} bytes", d.len())),
                e.data.len()
            )),
            Some(_) => {
                c.identical = c.identical.saturating_add(1);
                c.bytes = c.bytes.saturating_add(e.data.len() as u64);
            }
        }
    }
    c
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec::Vec;

    use alloc::string::ToString;

    use super::{OBJ_BYTES, decode_object};

    fn object(name: &str, typ: u32, parent: u32, size: u32, data_sub: u16, tail: &[u8]) -> Vec<u8> {
        let mut p = alloc::vec![0u8; OBJ_BYTES];
        for (i, u) in name.encode_utf16().enumerate() {
            p[2 * i..2 * i + 2].copy_from_slice(&u.to_be_bytes());
        }
        p[0xC8..0xCA].copy_from_slice(&2003u16.to_be_bytes());
        p[0xCA..0xCF].copy_from_slice(&[11, 3, 10, 2, 0]);
        p[0xD0..0xD4].copy_from_slice(&size.to_be_bytes());
        p[0xD4..0xD6].copy_from_slice(&data_sub.to_be_bytes());
        p[0xD6..0xD8].copy_from_slice(&158u16.to_be_bytes());
        p[0xD8..0xDC].copy_from_slice(&typ.to_be_bytes());
        p[0xDC..0xE0].copy_from_slice(&parent.to_be_bytes());
        p[0xE0..0xE4].copy_from_slice(&[1, 0, 0, 0]);
        p.extend_from_slice(tail);
        p
    }

    #[test]
    fn objects_decode_with_their_children() {
        let tail = [0, 0, 0, 18, 0, 0, 0, 3, 0, 1, 0, 7, 0, 2, 0, 1, 0, 9];
        let o = decode_object(4, &object("Tones", 2, 0x0001_0001, 0, 0, &tail)).unwrap();
        assert_eq!((o.name.as_str(), o.is_folder(), o.parent), ("Tones", true, 0x0001_0001));
        assert_eq!(o.children, [7, 0x0001_0009]);
        assert_eq!(o.time.unwrap().to_string(), "2003-11-03 10:02:00");
        assert_eq!(decode_object(1, &[0u8; OBJ_BYTES - 1]), None);
        // a name ends at its first NUL; a lone surrogate is U+FFFD
        let mut bad = object("Tones", 2, 0x0001_0001, 0, 0, &tail);
        bad[2..4].copy_from_slice(&[0xD8, 0x00]);
        assert_eq!(decode_object(4, &bad).unwrap().name, "T\u{FFFD}nes");
    }
}
