// SPDX-License-Identifier: MPL-2.0

//! The files the entries make, and the folders they are in.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32, le_u64};

use crate::log::{DATA, Log, Place, RECORD, SET_SIZE};
use crate::{Fault, MAX_DEPTH, MAX_FILES, MAX_NUMBER, MAX_PATH, Node};

/// The top folder. Its record is of a kind of its own, as those of the drive's other two files are.
pub(crate) const TOP: u32 = 2;

/// A record's bytes.
const RECORD_LEN: usize = 64;
/// A record's kinds a folder can name.
const FILE: u16 = 1;
const FOLDER: u16 = 2;
/// The block size of a file whose record is not read yet.
const BLOCK_SIZE: u32 = 512;

/// The bytes of a folder's item before its name.
const ITEM: usize = 12;
/// The shortest item, and the end of a folder's list: a length and no file.
const END: usize = 8;

/// What a file's record says.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Record {
    kind: u16,
    /// The bytes one data entry holds.
    block: u32,
    attrs: u32,
    time: u64,
}

/// A file as its entries make it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held {
    pub record: Option<(Place, Record)>,
    /// Its data entries, by the block of the file.
    pub blocks: BTreeMap<u32, Place>,
    size: u32,
}

impl Held {
    fn block_size(&self) -> u32 {
        self.record.as_ref().map_or(BLOCK_SIZE, |(_, r)| r.block)
    }

    /// Where the data entry at `place` of the block `n` ends in the file.
    fn end(&self, n: u32, place: &Place) -> Option<u32> {
        let len = u32::try_from(place.data.len()).unwrap_or(u32::MAX);
        n.checked_mul(self.block_size())?.checked_add(len)
    }
}

/// The record of the file `number` in `data`, and the size it gives.
fn record(data: &[u8], number: u32) -> Option<(Record, u32)> {
    if data.len() < RECORD_LEN || le_u32(data, 0)? != number {
        return None;
    }
    let block = le_u32(data, 12)?;
    let record = Record {
        kind: le_u16(data, 6)?,
        block,
        attrs: le_u32(data, 16)?,
        // its high word is first
        time: le_u64(data, 20)?.rotate_left(32),
    };
    (block > 0).then_some((record, le_u32(data, 8)?))
}

/// The files of `log`, by number.
pub(crate) fn held(area: &[u8], log: &Log) -> Result<BTreeMap<u32, Held>, Fault> {
    let mut out: BTreeMap<u32, Held> = BTreeMap::new();
    for e in &log.entries {
        if !matches!(e.kind, RECORD | DATA | SET_SIZE) {
            continue;
        }
        let file = out.entry(e.file).or_default();
        // of two that are current one was being replaced: what the phone wrote is newer than what a clean-up moved
        let older = |there: Option<&Place>| e.place.moved && there.is_some_and(|p| !p.moved);
        match e.kind {
            RECORD if e.live && !older(file.record.as_ref().map(|(p, _)| p)) => {
                let data = area.get(e.place.data.clone()).unwrap_or_default();
                let (record, size) = record(data, e.file).ok_or(Fault::Record(e.file))?;
                file.record = Some((e.place.clone(), record));
                file.size = size;
                // one that was moved may be older than the data before it, by which the file grew
                if let Some((n, place)) = file.blocks.last_key_value().filter(|_| e.place.moved) {
                    file.size = size.max(file.end(*n, place).ok_or(Fault::Hole(e.file))?);
                }
            }
            DATA if e.live && !older(file.blocks.get(&e.block)) => {
                // a file grows by its data before its record says so
                let end = file.end(e.block, &e.place).ok_or(Fault::Hole(e.file))?;
                file.size = file.size.max(end);
                file.blocks.insert(e.block, e.place.clone());
            }
            SET_SIZE => file.size = e.block,
            _ => {}
        }
    }
    Ok(out)
}

/// Where the bytes of `file` are in the area, in its order, each with its offset in it.
///
/// # Errors
/// When one is not there.
pub(crate) fn pieces(file: &Held) -> Result<Vec<(u64, Range<usize>)>, ()> {
    let block = file.block_size();
    let count = file.size.div_ceil(block);
    // each has an entry, so what is given out is no more than the drive
    if file.blocks.len() < count as usize {
        return Err(());
    }
    let mut out = Vec::with_capacity(count as usize);
    for n in 0..count {
        let at = n.checked_mul(block).ok_or(())?;
        let want = file.size.saturating_sub(at).min(block) as usize;
        let data = &file.blocks.get(&n).ok_or(())?.data;
        if data.len() < want {
            return Err(());
        }
        out.push((u64::from(at), data.start..data.start.saturating_add(want)));
    }
    Ok(out)
}

/// The bytes of `file`.
///
/// # Errors
/// When some are not there.
pub(crate) fn bytes(area: &[u8], file: &Held) -> Result<Vec<u8>, ()> {
    let mut out = Vec::new();
    for (_, r) in pieces(file)? {
        out.extend_from_slice(area.get(r).ok_or(())?);
    }
    Ok(out)
}

/// A walk of the folders.
struct Walk<'a> {
    area: &'a [u8],
    files: &'a BTreeMap<u32, Held>,
    writing: Option<u32>,
    seen: BTreeSet<u32>,
    nodes: Vec<Node>,
}

/// The files and folders under the top folder, each with all its bytes there.
pub(crate) fn walk(area: &[u8], files: &BTreeMap<u32, Held>, writing: Option<u32>) -> Result<Vec<Node>, Fault> {
    let mut w = Walk {
        area,
        files,
        writing,
        seen: BTreeSet::from([TOP]),
        nodes: Vec::new(),
    };
    if files.get(&TOP).is_none_or(|f| f.record.is_none()) {
        return Err(Fault::Record(TOP));
    }
    w.folder(TOP, &mut Vec::new(), 0)?;
    Ok(w.nodes)
}

impl Walk<'_> {
    /// What is in the folder `number`, whose path is `path`, `long` characters.
    fn folder(&mut self, number: u32, path: &mut Vec<String>, long: usize) -> Result<(), Fault> {
        let damaged = Fault::Folder(number);
        if path.len() > MAX_DEPTH {
            return Err(damaged);
        }
        let file = self.files.get(&number).ok_or(Fault::Record(number))?;
        let data = bytes(self.area, file).map_err(|()| Fault::Hole(number))?;
        if data.is_empty() {
            return Ok(());
        }
        let mut rest = data.as_slice();
        loop {
            let len = le_u32(rest, 0).ok_or(damaged)?.cast_signed();
            let child = le_u32(rest, 4).ok_or(damaged)?;
            // the list's end: how far back its last item is, and no file
            if len < 0 && child == 0 {
                return Ok(());
            }
            let (item, more) = usize::try_from(len)
                .ok()
                .filter(|n| *n >= END)
                .and_then(|n| rest.split_at_checked(n))
                .ok_or(damaged)?;
            rest = more;
            // a deleted file's item is kept, its number 0, or what is left of it
            if child == 0 {
                continue;
            }
            let units = item.get(ITEM..).unwrap_or_default().chunks_exact(2);
            let units = units.filter_map(|u| le_u16(u, 0)).take_while(|u| *u != 0);
            let name: String = char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect();
            let long = long.saturating_add(name.chars().count()).saturating_add(1);
            if name.is_empty() || long > MAX_PATH || !self.seen.insert(child) {
                return Err(damaged);
            }
            self.child(child, name, path, long)?;
        }
    }

    /// The file or folder `number`, named in the folder of `path`.
    fn child(&mut self, number: u32, name: String, path: &mut Vec<String>, long: usize) -> Result<(), Fault> {
        let file = self.files.get(&number).ok_or(Fault::Record(number))?;
        let (_, record) = file.record.as_ref().ok_or(Fault::Record(number))?;
        if !matches!(record.kind, FILE | FOLDER) || number > MAX_NUMBER {
            return Err(Fault::Record(number));
        }
        pieces(file).map_err(|()| Fault::Hole(number))?;
        if self.nodes.len() >= MAX_FILES {
            return Err(Fault::TooMany);
        }
        let is_folder = record.kind == FOLDER;
        self.nodes.push(Node {
            number,
            folder: path.clone(),
            name: name.clone(),
            is_folder,
            size: file.size,
            attrs: record.attrs,
            time: record.time,
            writing: self.writing == Some(number),
        });
        if is_folder {
            path.push(name);
            self.folder(number, path, long)?;
            path.pop();
        }
        Ok(())
    }
}
