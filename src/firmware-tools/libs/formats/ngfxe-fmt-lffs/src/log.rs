// SPDX-License-Identifier: MPL-2.0

//! The drive's blocks and their entries, checked and put in order.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_digest::crc32;

use crate::{BLOCK, Fault, MAX_BLOCKS};

/// A block's header, and its last word, the checksum.
const HEAD: usize = 0x30;
const HEAD_SUM: usize = 0x2C;
/// An entry.
const ENTRY: usize = 28;
/// The slots of a block: a reference has 9 bits for them, and 0 is none.
const SLOTS: u16 = 512;
/// The bytes of a block but its header.
pub(crate) const ROOM: u64 = (BLOCK - HEAD) as u64;

/// The state's bits an entry has while it is written, and those it loses once it is replaced. One that was cut off keeps the
/// first and loses the others at the phone's next start, which writes it again elsewhere.
const UNDER_WAY: u8 = 0x30;
const LIVE: u8 = 0x0C;
/// The state of an entry whose every bit was cleared: the phone never writes it \[C:run: a chip that could not keep a write
/// apart from the erase it interrupted left it\].
const WIPED: u8 = 0;
/// The bit of an entry's own number that a clean-up clears.
const WRITTEN: u32 = 0x8000_0000;

/// The types of entries. The others are a checkpoint (1), counts a block is started with (3, 5, 6), and the lists of a long
/// file's blocks (0x91 to 0x93), which its data entries say themselves.
pub(crate) const START: u8 = 0x02;
/// A removed file: its entries are all marked as replaced.
const REMOVED: u8 = 0x11;
pub(crate) const SET_SIZE: u8 = 0x12;
pub(crate) const RECORD: u8 = 0x81;
pub(crate) const DATA: u8 = 0x84;
/// The types a block is started with.
const STARTING: [u8; 4] = [START, 3, 5, 6];

/// Where an entry and its data are in the area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub entry: Range<usize>,
    pub data: Range<usize>,
    /// A clean-up put it there: it is older than its place says.
    pub moved: bool,
}

/// An entry whose checksums are right.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub kind: u8,
    /// It was not replaced.
    pub live: bool,
    /// It was wiped instead: whether another replaced it, only the others say.
    pub wiped: bool,
    /// The file's number.
    pub file: u32,
    /// The block of the file; a set-size entry's size.
    pub block: u32,
    pub place: Place,
}

/// The drive's entries in the order they count in.
#[derive(Clone, Debug, Default)]
pub(crate) struct Log {
    pub entries: Vec<Entry>,
    /// A write was under way; the number of its file, where its entry had got so far.
    pub writing: Option<Option<u32>>,
    /// The bytes the live entries take, and the blank slots between a block's entries, which the phone counts too.
    pub used: u64,
}

/// A block's header.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Head {
    /// Its place in the drive.
    pub place: u16,
    /// Its running number.
    pub run: u32,
    /// The drive's blocks.
    pub count: u16,
}

/// The format's checksum of `data`.
fn sum(data: &[u8]) -> u32 {
    !crc32(data)
}

fn blank(b: &[u8]) -> bool {
    b.iter().all(|b| *b == 0xFF)
}

impl Head {
    /// The header `block` starts with, where it is one.
    pub(crate) fn read(block: &[u8]) -> Option<Head> {
        let small = |at| le_u32(block, at).and_then(|v| u16::try_from(v).ok());
        // the block size first: most blocks of an image are none of a drive
        if le_u32(block, 0x10)? as usize != BLOCK {
            return None;
        }
        let head = Head {
            place: small(0)?,
            run: le_u32(block, 8)?,
            count: small(0x14)?,
        };
        let fits = head.place < head.count && usize::from(head.count) <= MAX_BLOCKS;
        (fits && sum(block.get(..HEAD_SUM)?) == le_u32(block, HEAD_SUM)?).then_some(head)
    }
}

/// An entry's fields, its header's checksum right.
#[derive(Clone, Copy, Debug)]
struct Fields {
    kind: u8,
    own: u32,
    file: u32,
    block: u32,
    data: u16,
    len: u16,
    data_sum: u32,
}

impl Fields {
    fn read(raw: &[u8]) -> Option<Fields> {
        let mut signed: [u8; 24] = raw.get(..24)?.try_into().ok()?;
        if let Some(state) = signed.first_mut() {
            *state &= 1;
        }
        if sum(&signed) != le_u32(raw, 24)? {
            return None;
        }
        Some(Fields {
            kind: *raw.get(1)?,
            own: le_u32(raw, 4)?,
            file: le_u32(raw, 8)?,
            block: le_u32(raw, 12)?,
            data: le_u16(raw, 16)?,
            len: le_u16(raw, 18)?,
            data_sum: le_u32(raw, 20)?,
        })
    }

    /// Where its data are in its block, after the entry that ends at `past`.
    fn range(&self, past: usize) -> Option<Range<usize>> {
        let len = usize::from(self.len);
        if len == 0 {
            return Some(past..past);
        }
        let at = usize::from(self.data).checked_mul(2)?;
        let end = at.checked_add(len)?;
        (at >= past && end <= BLOCK).then_some(at..end)
    }
}

/// A block in use.
#[derive(Clone, Copy, Debug)]
struct Used<'a> {
    bytes: &'a [u8],
    /// Where it is in the area.
    at: usize,
    run: u32,
    logical: u16,
}

/// What one block's entries came to.
#[derive(Debug, Default)]
struct Read {
    entries: Vec<Entry>,
    /// The phone wrote an entry into it, not only a clean-up.
    written: bool,
    /// The slot of an entry that was being written, its last, and its file.
    writing: Option<(u16, Option<u32>)>,
}

impl Used<'_> {
    fn read(&self, used: &mut u64) -> Result<Read, Fault> {
        let mut out = Read::default();
        let mut blanks = 0u64;
        // where the entries' data are, each with its slot
        let mut taken: Vec<(usize, usize, u16)> = Vec::new();
        // the lowest data so far: the entries end where it starts
        let mut low = BLOCK;
        let mut at = HEAD;
        for slot in 1..SLOTS {
            let past = at.saturating_add(ENTRY);
            if past > low {
                break;
            }
            let raw = self.bytes.get(at..past).unwrap_or_default();
            let start = at;
            at = past;
            if blank(raw) {
                blanks = blanks.saturating_add(ENTRY as u64);
                continue;
            }
            *used = used.saturating_add(core::mem::take(&mut blanks));
            let damaged = Fault::Entry(self.logical, slot);
            let state = raw.first().copied().unwrap_or_default();
            let fields = Fields::read(raw);
            let moved = fields.is_some_and(|f| f.own & WRITTEN == 0);
            // nothing the phone writes follows an entry that is being written; what a clean-up moved may
            let cut = state & (UNDER_WAY | LIVE) == UNDER_WAY;
            if let Some((unfinished, _)) = out.writing.filter(|_| !moved && !cut) {
                return Err(Fault::Entry(self.logical, unfinished));
            }
            if state & UNDER_WAY == UNDER_WAY {
                if let Some(r) = fields.and_then(|f| f.range(past)) {
                    low = low.min(r.start.max(past));
                }
                if cut {
                    continue;
                }
                // a clean-up's own write is not the drive's newest
                if moved {
                    return Err(damaged);
                }
                out.writing = Some((slot, fields.map(|f| f.file)));
                out.written = true;
                continue;
            }
            let f = fields.ok_or(damaged)?;
            let data = f.range(past).ok_or(damaged)?;
            let held = self.bytes.get(data.clone()).unwrap_or_default();
            let whole = f.len == 0 || sum(held) == f.data_sum;
            let is_live = state & LIVE == LIVE;
            if !whole || state & UNDER_WAY != 0 || !is_live && state & LIVE != 0 {
                return Err(damaged);
            }
            if f.len > 0 {
                low = low.min(data.start);
                taken.push((data.start, data.end, slot));
            }
            if is_live && f.kind != START {
                let data = u64::from(f.len).next_multiple_of(2);
                *used = used.saturating_add(data.saturating_add(ENTRY as u64));
            }
            out.written |= !moved && !STARTING.contains(&f.kind);
            let place = |r: Range<usize>| self.at.saturating_add(r.start)..self.at.saturating_add(r.end);
            out.entries.push(Entry {
                kind: f.kind,
                live: is_live,
                wiped: state == WIPED,
                file: f.file,
                block: f.block,
                place: Place {
                    entry: place(start..past),
                    data: place(data),
                    moved,
                },
            });
        }
        // no two entries have the same bytes, so what they give is no more than the drive
        taken.sort_unstable();
        let twice = taken.array_windows().find(|[a, b]| a.1 > b.0);
        twice.map_or(Ok(out), |[a, b]| Err(Fault::Entry(self.logical, a.2.max(b.2))))
    }
}

/// The blocks of `area` that are in use, in the order of their running numbers.
fn used(area: &[u8]) -> Result<Vec<Used<'_>>, Fault> {
    let count = area.len().checked_div(BLOCK).unwrap_or(0);
    if area.len().checked_rem(BLOCK) != Some(0) || !(2..=MAX_BLOCKS).contains(&count) {
        return Err(Fault::Size);
    }
    let mut out: Vec<Used<'_>> = Vec::with_capacity(count);
    let mut spare = 0u16;
    for ((bytes, at), n) in area.chunks_exact(BLOCK).zip((0..).step_by(BLOCK)).zip(0u16..) {
        let (head, rest) = bytes.split_at_checked(HEAD).unwrap_or_default();
        let (first, _) = rest.split_at_checked(ENTRY).unwrap_or_default();
        // a spare block is blank, or has its header alone
        if blank(first) {
            if !blank(rest) || !blank(head) && Head::read(bytes).is_none_or(|h| h.place != n) {
                return Err(Fault::Block(n));
            }
            spare = spare.saturating_add(1);
            continue;
        }
        let head = Head::read(bytes).filter(|h| h.place == n && usize::from(h.count) == count);
        let (Some(head), Some(start)) = (head, Fields::read(first)) else {
            return Err(Fault::Block(n));
        };
        let state = first.first().copied().unwrap_or_default();
        // where its data would be, the first entry has the block's logical number
        if start.kind != START || start.file != head.run || start.len != 0 || state & (UNDER_WAY | LIVE) != LIVE {
            return Err(Fault::Block(n));
        }
        let logical = start.data;
        if usize::from(logical) >= count.saturating_sub(1) {
            return Err(Fault::Block(n));
        }
        if out.iter().any(|u| u.logical == logical) {
            return Err(Fault::Twice(logical));
        }
        // the order is not known of two with one running number
        if out.iter().any(|u| u.run == head.run) {
            return Err(Fault::Block(n));
        }
        out.push(Used {
            bytes,
            at,
            run: head.run,
            logical,
        });
    }
    if let Some(n) = (0u16..)
        .take(count.saturating_sub(1))
        .find(|n| out.iter().all(|u| u.logical != *n))
    {
        return Err(if out.is_empty() {
            Fault::Spare(spare)
        } else {
            Fault::Missing(n)
        });
    }
    if spare != 1 {
        return Err(Fault::Spare(spare));
    }
    out.sort_unstable_by_key(|u| u.run);
    Ok(out)
}

/// The entries of the drive in `area`.
pub(crate) fn read(area: &[u8]) -> Result<Log, Fault> {
    let mut log = Log::default();
    // the entry that was being written, while no later block was written to
    let mut last: Option<(u16, u16, Option<u32>)> = None;
    for block in used(area)? {
        let mut read = block.read(&mut log.used)?;
        if let Some((b, s, _)) = last.filter(|_| read.written || read.writing.is_some()) {
            return Err(Fault::Entry(b, s));
        }
        if let Some((slot, file)) = read.writing {
            last = Some((block.logical, slot, file));
        }
        log.entries.append(&mut read.entries);
    }
    log.writing = last.map(|(_, _, file)| file);
    Ok(log)
}

impl Log {
    /// Whether an entry of a file's record or data was wiped and there is no other: the phone did not mean it to go.
    pub(crate) fn lost(&self) -> bool {
        let of = |e: &Entry| (e.file, e.kind, e.block);
        let wiped = |e: &&Entry| matches!(e.kind, RECORD | DATA) && e.wiped;
        let mut lost: BTreeSet<_> = self.entries.iter().filter(wiped).map(of).collect();
        if lost.is_empty() {
            return false;
        }
        // the one it was replaced by may stand before it: a clean-up gives a block a newer running number
        for e in &self.entries {
            if e.live {
                lost.remove(&of(e));
            }
            // a deleted file's entries go one after another
            if e.kind == REMOVED {
                lost.retain(|(file, ..)| *file != e.file);
            }
        }
        !lost.is_empty()
    }
}
