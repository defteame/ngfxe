// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's `C:` drive, written as the phone writes it: entries appended to the block being filled, the replaced
//! ones' state cleared, a block cleaned into the spare one (`ngfxe-fmt-lffs` has the layout). Validated by: the 7610's and the
//! 6600's drives, whose blocks, entries and states it follows; a long file's lists of blocks (types `0x91` to `0x93`) are
//! left out, as a file's data entries say the same.

use std::collections::BTreeMap;

/// A block's bytes.
pub const BLOCK: usize = 0x1_0000;
/// The top folder's number.
pub const TOP: u32 = 2;
/// An entry's bytes.
pub const ENTRY: usize = 28;
/// A written entry's state, and what it is once it is replaced.
pub const LIVE: u8 = 0x4F;
/// The same, replaced.
pub const REPLACED: u8 = 0x43;
/// The state of an entry while it is written.
pub const WRITING: u8 = 0x7F;
/// The state of an entry a clean-up moved.
pub const MOVED: u8 = 0x8C;
/// The types of entries a test writes itself.
pub const REMOVED: u8 = 0x11;
/// The same: a file's size set.
pub const SET_SIZE: u8 = 0x12;
/// The same: a file's record.
pub const RECORD: u8 = 0x81;
/// The same: a file's data.
pub const DATA: u8 = 0x84;

/// The first slot the phone writes to: the two before it are what a block is started with.
const FIRST: usize = 3;
/// The kind of the drive's own files, the first three, and of a folder.
const OWN: u16 = 3;
const FOLDER: u16 = 2;
/// The file that lists the records.
pub const LIST: u32 = 1;
/// Microseconds since the year 0: 13 January 2004, 9:00.
const TIME: u64 = 63_241_203_600_000_000;

/// The format's checksum of `data`.
fn sum(data: &[u8]) -> u32 {
    !crc32fast::hash(data)
}

/// The place of an entry: its block's logical number and its slot.
pub type Slot = (usize, usize);

/// A file or folder of the drive being written.
#[derive(Clone, Debug, Default)]
struct File {
    kind: u16,
    size: usize,
    record: Option<Slot>,
    blocks: Vec<Slot>,
    /// A folder's items: their numbers and names.
    items: Vec<(u32, String)>,
}

impl File {
    /// The bytes one data entry of it holds.
    const fn piece(&self) -> usize {
        if self.kind == OWN { 64 } else { 512 }
    }
}

/// A drive being written.
#[derive(Clone, Debug)]
pub struct Drive {
    /// Its bytes, at any time what the phone's flash holds then.
    pub bytes: Vec<u8>,
    /// Where each logical number's block is.
    place: Vec<usize>,
    /// The spare block.
    spare: usize,
    /// The running number the next cleaned block gets.
    run: u32,
    /// The block being filled, its next slot, the slot written before it, and its lowest data.
    head: usize,
    slot: usize,
    before: usize,
    low: usize,
    files: BTreeMap<u32, File>,
    next: u32,
}

fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Signs the entry at `at` of `b`: its checksum with the state's lowest bit alone.
pub fn sign(b: &mut [u8], at: usize) {
    let mut head = b[at..at + 24].to_vec();
    head[0] &= 1;
    put(b, at + 24, sum(&head));
}

/// Signs the header of the block at `at` of `b`.
pub fn sign_block(b: &mut [u8], at: usize) {
    let s = sum(&b[at..at + 0x2C]);
    put(b, at + 0x2C, s);
}

/// The kind of an entry and what it is of.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Its state.
    pub state: u8,
    /// Its type.
    pub kind: u8,
    /// The file's number.
    pub file: u32,
    /// The block of the file, or a set size.
    pub block: u32,
}

impl Drive {
    /// A drive of `blocks` blocks as the phone formats it: its top folder and nothing else, the last block spare.
    ///
    /// # Panics
    /// For fewer than 3 blocks or more than 128.
    #[must_use]
    pub fn new(blocks: usize) -> Drive {
        assert!((3..=128).contains(&blocks), "a drive has 3 to 128 blocks");
        let mut d = Drive {
            bytes: vec![0xFF; blocks * BLOCK],
            place: (0..blocks - 1).collect(),
            spare: blocks - 1,
            run: blocks as u32,
            head: 0,
            slot: FIRST,
            before: 1,
            low: BLOCK,
            files: BTreeMap::new(),
            next: 11,
        };
        for p in 0..blocks {
            d.header(p, p as u32 + 1, p, false);
        }
        for p in 0..blocks - 1 {
            d.start(p, p as u32 + 1, p, false);
        }
        d.files.insert(
            TOP,
            File {
                kind: OWN,
                ..File::default()
            },
        );
        d.settle(TOP);
        d
    }

    fn header(&mut self, place: usize, run: u32, logical: usize, erased: bool) {
        let count = (self.bytes.len() / BLOCK) as u32;
        let at = place * BLOCK;
        let words = [
            place as u32,
            if erased { 0x8140_2D50 } else { 0 },
            run,
            logical as u32,
            BLOCK as u32,
            count,
            0x001C_0002,
            0x090E_0040,
            0x0200_0080,
            0x6400_C810,
            0x0004_000C,
        ];
        for (i, w) in words.into_iter().enumerate() {
            put(&mut self.bytes, at + 4 * i, w);
        }
        sign_block(&mut self.bytes, at);
    }

    /// The first entry of the block at `place`: its logical number where the data's place would be. A cleaned block has a
    /// count after it.
    fn start(&mut self, place: usize, run: u32, logical: usize, cleaned: bool) {
        let at = place * BLOCK + 0x30;
        let own = if cleaned { 1 } else { 0x8000_0001 };
        let mut entries = vec![[0x028C, own, run, place as u32, logical as u32, 0]];
        if cleaned {
            entries.push([0x068C, 1, 1, 0, 0, u32::MAX]);
        }
        for (e, at) in entries.into_iter().zip((at..).step_by(ENTRY)) {
            for (i, w) in e.into_iter().enumerate() {
                put(&mut self.bytes, at + 4 * i, w);
            }
            sign(&mut self.bytes, at);
        }
    }

    /// Where the entry of `slot` is in the drive's bytes.
    #[must_use]
    pub fn at(&self, (logical, slot): Slot) -> usize {
        self.place[logical] * BLOCK + 0x14 + ENTRY * slot
    }

    /// Where the block of the logical number `logical` is in the drive's bytes.
    #[must_use]
    pub fn block(&self, logical: usize) -> usize {
        self.place[logical] * BLOCK
    }

    /// Where the spare block is in the drive's bytes.
    #[must_use]
    pub fn spare(&self) -> usize {
        self.spare * BLOCK
    }

    /// Goes on to the next block, whatever room this one has.
    pub fn next_block(&mut self) {
        (self.head, self.slot, self.before, self.low) = (self.head + 1, FIRST, 1, BLOCK);
    }

    /// Goes on in the block `logical`, which was cleaned, as the phone does once all are filled: in the slots left blank
    /// between the moved entries, the data below theirs.
    pub fn fill(&mut self, logical: usize) {
        let base = self.block(logical);
        let mut low = BLOCK;
        for at in (FIRST..512).map(|slot| 0x14 + ENTRY * slot) {
            if at + ENTRY > low {
                break;
            }
            let data = word(&self.bytes, base + at + 16);
            if self.bytes[base + at] != 0xFF && data >> 16 > 0 {
                low = low.min((data & 0xFFFF) as usize * 2);
            }
        }
        (self.head, self.slot, self.before, self.low) = (logical, FIRST, 2, low);
    }

    /// Appends the entry `e` with `data`.
    ///
    /// # Panics
    /// Where the drive has no room.
    pub fn append(&mut self, e: Spec, data: &[u8]) -> Slot {
        let room = data.len().next_multiple_of(2);
        while self.slot < 512 && self.bytes[self.at((self.head, self.slot))] != 0xFF {
            self.slot += 1;
        }
        if self.slot >= 512 || 0x14 + ENTRY * (self.slot + 1) + room > self.low {
            self.next_block();
        }
        let base = self.place[self.head] * BLOCK;
        let at = base + 0x14 + ENTRY * self.slot;
        let own = 0x8000_0000 | self.before as u32;
        self.low -= room;
        self.entry(at, (e, own), base, self.low, data);
        self.before = self.slot;
        self.slot += 1;
        (self.head, self.before)
    }

    /// Writes an entry at `at`, its data at `low` of the block at `base`.
    fn entry(&mut self, at: usize, (e, own): (Spec, u32), base: usize, low: usize, data: &[u8]) {
        let place = if data.is_empty() {
            0
        } else {
            (low / 2) as u32 | (data.len() as u32) << 16
        };
        let head = u32::from(e.state) | u32::from(e.kind) << 8 | 1 << 16;
        for (i, w) in [head, own, e.file, e.block, place, sum(data)].into_iter().enumerate() {
            put(&mut self.bytes, at + 4 * i, w);
        }
        sign(&mut self.bytes, at);
        self.bytes[base + low..base + low + data.len()].copy_from_slice(data);
    }

    /// Marks the entry of `slot` as replaced.
    pub fn replace(&mut self, slot: Slot) {
        let at = self.at(slot);
        self.bytes[at] &= !0x0C;
    }

    /// Clears every bit of the state of `slot`'s entry, one a clean-up moved: what a chip leaves that can't keep a write apart
    /// from the erase it interrupted.
    pub fn wipe(&mut self, slot: Slot) {
        let at = self.at(slot);
        self.bytes[at] = 0;
        sign(&mut self.bytes, at);
    }

    /// Where the data entries of the file `number` are, in the file's order.
    ///
    /// # Panics
    /// For a number of no file.
    #[must_use]
    pub fn data(&self, number: u32) -> &[Slot] {
        &self.files[&number].blocks
    }

    /// The items of a folder as its data, its end behind them; a folder that never had one has no data.
    fn items(items: &[(u32, String)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut last = 0;
        for (number, name) in items {
            let mut units: Vec<u16> = name.encode_utf16().collect();
            if units.len() % 2 == 1 {
                units.push(0);
            }
            last = 12 + 2 * units.len() as i32;
            out.extend(last.to_le_bytes());
            out.extend(number.to_le_bytes());
            out.extend(1u32.to_le_bytes());
            out.extend(units.into_iter().flat_map(u16::to_le_bytes));
        }
        if last > 0 {
            out.extend((-last).to_le_bytes());
            out.extend([0; 4]);
        }
        out
    }

    /// The record of the file `number`.
    fn record(&self, number: u32) -> Vec<u8> {
        let f = &self.files[&number];
        let mut r = vec![0; 64];
        put(&mut r, 0, number);
        put(&mut r, 4, 1 | u32::from(f.kind) << 16);
        put(&mut r, 8, f.size as u32);
        put(&mut r, 12, f.piece() as u32);
        if f.kind != OWN {
            put(&mut r, 16, if f.kind == FOLDER { 0x10 } else { 0x20 });
            put(&mut r, 20, (TIME >> 32) as u32);
            put(&mut r, 24, TIME as u32);
        }
        for (b, at) in f.blocks.iter().zip((28..56).step_by(2)) {
            r[at..at + 2].copy_from_slice(&((b.0 << 9 | b.1) as u16).to_le_bytes());
        }
        r
    }

    /// Writes the record of the file `number` again.
    pub fn settle(&mut self, number: u32) -> Slot {
        let record = self.record(number);
        let new = self.append(
            Spec {
                state: LIVE,
                kind: RECORD,
                file: number,
                block: 0,
            },
            &record,
        );
        let old = self
            .files
            .get_mut(&number)
            .expect("a file of the drive")
            .record
            .replace(new);
        if let Some(old) = old {
            self.replace(old);
        }
        new
    }

    /// Writes `data` as the bytes of the file `number`, its record last.
    ///
    /// # Panics
    /// For a number of no file.
    pub fn write(&mut self, number: u32, data: &[u8]) {
        let file = self.files.get_mut(&number).expect("a file of the drive");
        let (old, long) = (std::mem::take(&mut file.blocks), file.piece());
        for (n, piece) in data.chunks(long).enumerate() {
            let new = self.piece(number, n as u32, piece);
            self.files
                .get_mut(&number)
                .expect("a file of the drive")
                .blocks
                .push(new);
        }
        self.files.get_mut(&number).expect("a file of the drive").size = data.len();
        self.settle(number);
        for o in old {
            self.replace(o);
        }
    }

    /// Appends the block `n` of the file `number`, and nothing of its record.
    pub fn piece(&mut self, number: u32, n: u32, data: &[u8]) -> Slot {
        self.append(
            Spec {
                state: LIVE,
                kind: DATA,
                file: number,
                block: n,
            },
            data,
        )
    }

    /// Adds the item `name` to the folder `parent`, for the file `number`.
    ///
    /// # Panics
    /// For a number of no folder.
    pub fn name(&mut self, parent: u32, number: u32, name: &str) {
        let folder = self.files.get_mut(&parent).expect("a folder of the drive");
        folder.items.push((number, name.to_owned()));
        let data = Drive::items(&folder.items);
        self.write(parent, &data);
    }

    fn node(&mut self, parent: u32, name: &str, kind: u16, data: &[u8]) -> u32 {
        let number = self.next;
        self.next += 1;
        self.files.insert(
            number,
            File {
                kind,
                ..File::default()
            },
        );
        self.write(number, data);
        self.name(parent, number, name);
        number
    }

    /// Adds a folder; its number.
    pub fn folder(&mut self, parent: u32, name: &str) -> u32 {
        self.node(parent, name, FOLDER, &[])
    }

    /// Adds a file; its number.
    pub fn file(&mut self, parent: u32, name: &str, data: &[u8]) -> u32 {
        self.node(parent, name, 1, data)
    }

    /// Adds the file at `path` (`/`-separated, from the top), and the folders it is in where they are not there; its number.
    ///
    /// # Panics
    /// For an empty path.
    pub fn file_at(&mut self, path: &str, data: &[u8]) -> u32 {
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut parent = TOP;
        for f in folders.split('/').filter(|f| !f.is_empty()) {
            let there = self.files[&parent]
                .items
                .iter()
                .find(|(i, n)| *i != 0 && n == f)
                .map(|(n, _)| *n);
            parent = there.unwrap_or_else(|| self.folder(parent, f));
        }
        self.file(parent, name, data)
    }

    /// Deletes the file `number` of the folder `parent` as the phone does: its item, a removed entry, its entries replaced.
    ///
    /// # Panics
    /// For a number of no file.
    pub fn delete(&mut self, parent: u32, number: u32) {
        let folder = self.files.get_mut(&parent).expect("a folder of the drive");
        for (n, _) in folder.items.iter_mut().filter(|(n, _)| *n == number) {
            *n = 0;
        }
        let data = Drive::items(&folder.items);
        self.write(parent, &data);
        let gone = self.files.remove(&number).expect("a file of the drive");
        self.append(
            Spec {
                state: 0x8D,
                kind: REMOVED,
                file: number,
                block: 0,
            },
            &[],
        );
        for s in gone.blocks.into_iter().chain(gone.record) {
            self.replace(s);
        }
    }

    /// Writes the list of all records.
    pub fn list(&mut self) {
        let last = self.files.keys().copied().max().unwrap_or(TOP);
        let mut data = Vec::new();
        for n in TOP..=last {
            let (b, s) = self.files.get(&n).and_then(|f| f.record).unwrap_or_default();
            data.extend(((b << 9 | s) as u16).to_le_bytes());
        }
        self.files.entry(LIST).or_insert(File {
            kind: OWN,
            ..File::default()
        });
        self.write(LIST, &data);
    }

    /// Copies the live entries of the block `logical` into the spare block as the phone's clean-up does, in the same slots,
    /// and nothing erased yet: the drive has the block twice.
    pub fn copy_block(&mut self, logical: usize) {
        let (from, to) = (self.place[logical] * BLOCK, self.spare * BLOCK);
        let run = self.run + 1;
        self.run = run;
        self.header(self.spare, run, logical, true);
        self.start(self.spare, run, logical, true);
        // the entries of the old one end where its lowest data start
        let (mut low, mut end) = (BLOCK, BLOCK);
        for slot in FIRST..512 {
            let at = 0x14 + ENTRY * slot;
            if at + ENTRY > end {
                break;
            }
            let old = self.bytes[from + at..from + at + ENTRY].to_vec();
            if old[0] == 0xFF {
                continue;
            }
            let (off, len) = ((word(&old, 16) & 0xFFFF) as usize * 2, (word(&old, 16) >> 16) as usize);
            if len > 0 {
                end = end.min(off);
            }
            if old[0] & 0x0C == 0 {
                continue;
            }
            let data = self.bytes[from + off..from + off + len].to_vec();
            low -= len.next_multiple_of(2);
            let e = Spec {
                state: MOVED,
                kind: old[1],
                file: word(&old, 8),
                block: word(&old, 12),
            };
            self.entry(to + at, (e, slot as u32 - 1), to, low, &data);
        }
    }

    /// Erases the block `logical` after [`Drive::copy_block`]: it is the spare one now.
    pub fn erase(&mut self, logical: usize) {
        let old = self.place[logical];
        self.bytes[old * BLOCK..][..BLOCK].fill(0xFF);
        self.header(old, 0, old, true);
        self.place[logical] = self.spare;
        self.spare = old;
    }

    /// Cleans the block `logical`.
    pub fn clean(&mut self, logical: usize) {
        self.copy_block(logical);
        self.erase(logical);
    }
}
