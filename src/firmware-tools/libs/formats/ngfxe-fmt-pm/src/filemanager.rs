// SPDX-License-Identifier: MPL-2.0

//! The records of the phone's FileManager, read out of the PMM (the reference FileManager reader's view): its objects and
//! each one's bytes. The files they make, with their paths, are `ngfxe-fw-media`'s, beside the phone's other stores. The
//! Gallery, the Java folders and the tones are not a block file system: they are objects laid over PMM records in category
//! 2, measured on a factory extraction \[C\]:
//!
//! ```text
//! record 157 (0x9D), sub = object id -> the 0xE8-byte object:
//!   +0x00 UCS-2 name (0xC8 bytes)     +0xC8 timestamp {u16 year, u8 month, day, hour, minute, second, 0}
//!   +0xD0 u32 size (0: not recorded)  +0xD4 u16 data sub   +0xD6 u16 data record (158, or 19 for Messages)
//!   +0xD8 u32 type (2 = folder, else the FMAN type)       +0xDC u32 parent (0x0001nnnn; the root 0x0FFFFFFF)
//!   +0xE0 u8 attrs[4]   +0xE4 u32 flags;   a folder's tail: {u32 length, u32 3, {u16 words, id}...}: its children
//! record 158 (0x9E), sub = data sub -> the file's bytes; a file too big for one record is fragmented: fraglink 0
//!   is the index {u16 count, u16 FFFF, u32 record address x count}, fraglink 1..count the pieces in order
//! record 19 (0x13) and record 18 (0x12) hold a message's and a Java app's bytes the same way \[C:run: a multimedia
//!   message received on a 6220, the 3220's Java apps\]
//! ```
//!
//! Every number is big-endian, the name's letters too; on a little-endian phone they are all little-endian, and a folder's
//! tail is a list of 32-bit ids \[C:run: the 6230's 05.50\].
//!
//! Every rule is the reference FileManager reader's, so the files can be held to it one by one: objects from the live
//! records the scan found (a later object with the same id replaces an earlier one; an object shorter than `0xE8` bytes is
//! skipped); a file's bytes from its data sub's live records (the first simple record, else the index's pieces by address
//! when all are there and none is named twice, else the pieces by `fraglink`). An object's `size` of 0 is none recorded (a
//! camera photo): its bytes are the data's. A record that is being written again stays the one read until its new copy is
//! live ([`Scan::in_use`]), and an index's pieces are found by their addresses whether or not they are being replaced too.
//!
//! The FileManager's contents are private when they came from a data package's content (the factory's extraction) and
//! unit data in a device dump: this module returns bytes and leaves the class to its caller's provenance.

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_bytes::endian::Order;
use ngfxe_fw_core::entry::{OddByte, until_nul, utf16_lossy};

use crate::store::{FRAG_MASTER, FRAG_SIMPLE, RecordRow, Scan, Space, fragment_index};

/// The object record.
pub const REC_OBJ: u16 = 157;
/// The file-data record.
const REC_DATA: u16 = 158;
/// The records that hold files' bytes: `REC_DATA`, a message's and a Java app's.
pub const REC_FILES: [u16; 3] = [REC_DATA, 19, 18];
/// An object's fixed length.
const OBJ_BYTES: usize = 0xE8;
/// The folder type.
pub const FOLDER: u32 = 2;
/// The root's parent.
pub const ROOT_PARENT: u32 = 0x0FFF_FFFF;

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
    /// A folder's children, as their ids.
    pub children: Vec<u128>,
}

impl Object {
    /// Whether it is a folder.
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.typ == FOLDER
    }
}

/// Decodes a record-157 payload whose words are of `order`, `None` when it is shorter than an object.
#[must_use]
pub fn decode_object(id: u16, payload: &[u8], order: Order) -> Option<Object> {
    if payload.len() < OBJ_BYTES {
        return None;
    }
    // UTF-16, NUL-padded
    let name = until_nul(utf16_lossy(payload.get(..0xC8)?, order, OddByte::Replace));
    let ts = payload.get(0xC8..0xD0)?;
    let year = order.u16(ts, 0)?;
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
    let tail = payload.get(OBJ_BYTES..).unwrap_or_default();
    Some(Object {
        id,
        name,
        size: order.u32(payload, 0xD0)?,
        data_sub: order.u16(payload, 0xD4)?,
        data_rec: order.u16(payload, 0xD6)?,
        typ: order.u32(payload, 0xD8)?,
        parent: order.u32(payload, 0xDC)?,
        attrs: [
            *payload.get(0xE0)?,
            *payload.get(0xE1)?,
            *payload.get(0xE2)?,
            *payload.get(0xE3)?,
        ],
        time,
        children: children(tail, order)?,
    })
}

/// The ids in `tail`, what follows a folder's object.
fn children(tail: &[u8], order: Order) -> Option<Vec<u128>> {
    let mut children = Vec::new();
    if tail.len() < 8 || order.u32(tail, 4) != Some(3) {
        return Some(children);
    }
    let end = tail
        .len()
        .min(usize::try_from(order.u32(tail, 0)?).unwrap_or(usize::MAX));
    if order == Order::Little {
        let ids = tail.get(8..end).unwrap_or_default().chunks_exact(4);
        return Some(ids.filter_map(|id| order.u32(id, 0)).map(u128::from).collect());
    }
    let mut i = 8usize;
    while i.saturating_add(2) <= end {
        let words = usize::from(order.u16(tail, i)?);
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
    Some(children)
}

/// A record of a data sub.
struct Piece<'a> {
    frag: u8,
    addr: u32,
    payload: &'a [u8],
    /// It is live, not being replaced.
    live: bool,
}

/// A data sub's records: the live ones, then those being replaced.
type Pieces<'a> = Vec<Piece<'a>>;

/// The bytes of one data sub from its pieces, each piece's at most once, and the pieces' header addresses in their order.
/// The record the data start at is a live one where there is one, whole or an index.
fn assemble<'a>(pieces: &Pieces<'a>, order: Order) -> (Cow<'a, [u8]>, Vec<u32>) {
    let start = |live: bool, frag: u8| pieces.iter().find(|p| p.live == live && p.frag == frag);
    let first = [
        (true, FRAG_SIMPLE),
        (true, FRAG_MASTER),
        (false, FRAG_SIMPLE),
        (false, FRAG_MASTER),
    ]
    .into_iter()
    .find_map(|(live, frag)| start(live, frag));
    if let Some(p) = first.filter(|p| p.frag == FRAG_SIMPLE) {
        return (Cow::Borrowed(p.payload), vec![p.addr]);
    }
    if let Some(addrs) = first.and_then(|p| fragment_index(p.payload, order)) {
        let mut by_addr: BTreeMap<u32, &[u8]> = pieces.iter().map(|p| (p.addr, p.payload)).collect();
        let found: Vec<&[u8]> = addrs.iter().map_while(|a| by_addr.remove(a)).collect();
        if found.len() == addrs.len() {
            return (Cow::Owned(found.concat()), addrs);
        }
    }
    // a live piece over one being replaced, the last of two
    let of = |live: bool| pieces.iter().filter(move |p| p.live == live);
    let frags: BTreeMap<u8, (u32, &[u8])> = of(false)
        .chain(of(true))
        .filter(|p| p.frag != FRAG_MASTER && p.frag != FRAG_SIMPLE)
        .map(|p| (p.frag, (p.addr, p.payload)))
        .collect();
    let (addrs, found): (Vec<u32>, Vec<&[u8]>) = frags.into_values().unzip();
    (Cow::Owned(found.concat()), addrs)
}

/// The FileManager over a scanned store, its files' bytes borrowed from the flash where one record holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileManager<'a> {
    /// The objects by id.
    pub objects: BTreeMap<u16, Object>,
    /// Each data sub's bytes, by its record and sub-index.
    pub data: BTreeMap<(u16, u16), Cow<'a, [u8]>>,
    /// Where each data sub's bytes are: its records' header addresses, in the order their payloads make them.
    pub places: BTreeMap<(u16, u16), Vec<u32>>,
}

impl<'a> FileManager<'a> {
    /// Reads the FileManager out of the records of `scan` in use, over `space`.
    #[must_use]
    pub fn read(space: &Space<'a>, scan: &Scan) -> FileManager<'a> {
        let mut objects = BTreeMap::new();
        let mut pieces: BTreeMap<(u16, u16), Pieces<'a>> = BTreeMap::new();
        // the live ones first; of those being replaced, the objects still in use, and every piece an index may name
        let replaced = scan.replaced.iter().filter(|r| r.used || r.id != REC_OBJ);
        for (r, live) in scan
            .records
            .iter()
            .map(|r| (r, true))
            .chain(replaced.map(|r| (r, false)))
        {
            let Some(payload) = RecordRow::payload(r, space) else {
                continue;
            };
            if r.id == REC_OBJ {
                if let Some(o) = decode_object(r.sub, payload, space.order()) {
                    objects.insert(r.sub, o);
                }
            } else if REC_FILES.contains(&r.id) {
                pieces.entry((r.id, r.sub)).or_default().push(Piece {
                    frag: r.fraglink,
                    addr: r.addr,
                    payload,
                    live,
                });
            }
        }
        let (mut data, mut places) = (BTreeMap::new(), BTreeMap::new());
        for (key, p) in &pieces {
            let (bytes, at) = assemble(p, space.order());
            data.insert(*key, bytes);
            places.insert(*key, at);
        }
        FileManager { objects, data, places }
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec::Vec;

    use alloc::string::ToString;

    use super::{OBJ_BYTES, Order, decode_object};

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
        let o = decode_object(4, &object("Tones", 2, 0x0001_0001, 0, 0, &tail), Order::Big).unwrap();
        assert_eq!((o.name.as_str(), o.is_folder(), o.parent), ("Tones", true, 0x0001_0001));
        assert_eq!(o.children, [7, 0x0001_0009]);
        assert_eq!(o.time.unwrap().to_string(), "2003-11-03 10:02:00");
        assert_eq!(decode_object(1, &[0u8; OBJ_BYTES - 1], Order::Big), None);
        // a name ends at its first NUL; a lone surrogate is U+FFFD
        let mut bad = object("Tones", 2, 0x0001_0001, 0, 0, &tail);
        bad[2..4].copy_from_slice(&[0xD8, 0x00]);
        assert_eq!(decode_object(4, &bad, Order::Big).unwrap().name, "T\u{FFFD}nes");
    }
}
