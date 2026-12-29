// SPDX-License-Identifier: MPL-2.0

//! A DiskOnChip's contents: its blocks as the phone was made with them and as they are now, and its file
//! (`docs/formats/diskonchip.md`).
//!
//! Most of a chip is erased, and what a phone writes in a day is a small part of the rest. So a [`Disk`] holds only the
//! blocks that hold something, and a block the phone never wrote is the same one in both. Its file begins with the
//! chip as the phone was made with it, whose check names it ([`Disk::made`]): it stays as it is as long as the phone is
//! kept. What the phone changed follows in additions, as in a memory card's file, so a host that keeps a running phone
//! writes a little ([`Written`]), and a snapshot needs only what differs from the chip as made.
//!
//! [`Disk::open`] takes the file or the chip's raw contents, which are then the chip as made. A clone shares every
//! block until one of the two is written.

use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u32, le_u64};
use ngfxe_bytes::{IoError, ReadAt};
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};

use super::Addition;

/// A block's bytes: 64 pages of 512 bytes, each with its 16 spare ones behind it.
pub const BLOCK: usize = 64 * (512 + 16);
/// A floor's blocks. A chip has one floor or two.
pub const FLOOR: u32 = 2048;
/// The most blocks a chip has.
pub const BLOCKS_MAX: u32 = 2 * FLOOR;
/// An erased byte.
pub const ERASED: u8 = 0xFF;

/// The file's first bytes.
pub const MAGIC: [u8; 8] = *b"NGFXDISK";
/// The file's version.
pub const VERSION: u32 = 1;
/// The file's head: the magic, the version, the chip's blocks and the count of those that follow.
const HEAD: usize = 20;
/// The mark on the number of a block that is erased, whose bytes are left out.
const LEFT_OUT: u32 = 1 << 31;
/// The check at the end of the file's first part, and of each addition.
const CHECK: usize = 8;
/// The most bytes that are added to a file before it is written whole again.
pub const ADDED_MAX: u64 = 16 << 20;
/// The longest file: every block as made and changed since, and what is added until it is written whole again.
pub const FILE_MAX: u64 = 2 * BLOCKS_MAX as u64 * (4 + BLOCK as u64) + (HEAD + 4 + 2 * CHECK) as u64 + ADDED_MAX;

/// Whether `bytes`, or a file's first ones, are a chip's file. Its raw contents are none ([`Disk::open`] takes both).
#[must_use]
pub fn is_file(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// Whether a file of `len` bytes that begins with `first` is a chip's: its own file, or its raw contents, which are longer
/// than any other flash memory of a phone.
#[must_use]
pub fn is_chip(first: &[u8], len: u64) -> bool {
    let raw = |blocks: u32| u64::from(blocks).saturating_mul(BLOCK as u64);
    is_file(first) || [FLOOR, BLOCKS_MAX].map(raw).contains(&len)
}

/// Why bytes hold no DiskOnChip's contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DiskError {
    /// A file whose first part ends too early or whose check does not hold.
    #[error("the DiskOnChip's file is damaged or cut short")]
    Damaged,
    /// A file of a later version.
    #[error("the DiskOnChip's file is of a later version ({0}) than this reads")]
    Later(u32),
    /// Raw contents of a size no chip here has.
    #[error("{0} bytes are no DiskOnChip's contents (69,206,016 for each of its one or two floors)")]
    Size(u64),
    /// A chip of another size than the one it is laid in: its bytes, and that one's.
    #[error("{0} bytes, where the chip holds {1}")]
    Other(u64, u64),
}

/// A block's bytes; `None`: erased.
type Block = Option<Arc<[u8]>>;

/// A DiskOnChip's blocks. Two are equal that hold the same now and were made the same. The default is of no chip.
#[derive(Clone, Debug, Default)]
pub struct Disk {
    /// The blocks as the phone was made with them.
    laid: Arc<[Block]>,
    /// The first part's check in the file.
    made: u64,
    /// The blocks now; one never written is the same block as in `laid`.
    now: Vec<Block>,
}

impl PartialEq for Disk {
    fn eq(&self, other: &Disk) -> bool {
        self.made == other.made && self.now.len() == other.now.len() && self.changed(other).next().is_none()
    }
}

impl Eq for Disk {}

/// A part of a file: its blocks, each with its number, and its length.
type Listed<'a> = (Vec<(u32, Option<&'a [u8]>)>, usize);

/// The `count` blocks that `bytes` begin with. `None` where they are cut short.
fn listed(bytes: &[u8], count: u32) -> Option<Listed<'_>> {
    let (mut out, mut at) = (Vec::new(), 0usize);
    for _ in 0..count {
        let n = le_u32(bytes, at)?;
        at = at.checked_add(4)?;
        if n & LEFT_OUT != 0 {
            out.push((n & !LEFT_OUT, None));
            continue;
        }
        let end = at.checked_add(BLOCK)?;
        out.push((n, Some(bytes.get(at..end)?)));
        at = end;
    }
    Some((out, at))
}

/// How far a file was read: the end of its first part with the addition after it, of all that holds, and the check
/// there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Read {
    first: usize,
    end: usize,
    check: u64,
}

impl Disk {
    /// A chip of `blocks` as it leaves its maker, every block erased; `None` for a count no chip here has.
    #[must_use]
    pub fn erased(blocks: u32) -> Option<Disk> {
        let ok = blocks == FLOOR || blocks == BLOCKS_MAX;
        ok.then(|| Disk::of(alloc::vec![None; blocks as usize]))
    }

    /// The chip a phone was made with, which holds `laid`.
    fn of(laid: Vec<Block>) -> Disk {
        let mut check = FNV1A64_OFFSET;
        first_part(&laid, &mut |b| check = fnv1a64(check, b));
        Disk {
            now: laid.clone(),
            laid: laid.into(),
            made: check,
        }
    }

    /// The chip in `bytes`: its file, or its raw contents, block after block.
    ///
    /// # Errors
    /// [`DiskError`].
    pub fn open(bytes: &[u8]) -> Result<Disk, DiskError> {
        if is_file(bytes) {
            return Disk::from_file(bytes);
        }
        let size = DiskError::Size(bytes.len() as u64);
        let blocks = bytes.chunks_exact(BLOCK);
        let count = u32::try_from(blocks.len()).map_err(|_| size)?;
        if !blocks.remainder().is_empty() || (count != FLOOR && count != BLOCKS_MAX) {
            return Err(size);
        }
        Ok(Disk::of(blocks.map(held).collect()))
    }

    /// The chip in its file, with the additions that hold.
    fn from_file(bytes: &[u8]) -> Result<Disk, DiskError> {
        let word = |at| le_u32(bytes, at).ok_or(DiskError::Damaged);
        let version = word(8)?;
        if version != VERSION {
            return Err(DiskError::Later(version));
        }
        let mut laid = Disk::erased(word(12)?).ok_or(DiskError::Damaged)?.now;
        let part = bytes.get(HEAD..).and_then(|b| listed(b, word(16).ok()?));
        let (blocks, len) = part.ok_or(DiskError::Damaged)?;
        let mut next = 0u32;
        for (n, b) in blocks {
            let slot = laid.get_mut(n as usize).filter(|_| n >= next);
            let block = b.and_then(held).ok_or(DiskError::Damaged)?;
            *slot.ok_or(DiskError::Damaged)? = Some(block);
            next = n.saturating_add(1);
        }
        let mut disk = Disk::of(laid);
        let first = len.saturating_add(HEAD);
        if le_u64(bytes, first) != Some(disk.made) {
            return Err(DiskError::Damaged);
        }
        disk.take(bytes, first.saturating_add(CHECK));
        Ok(disk)
    }

    /// Lays the additions in `file` behind `first`, as far as they hold.
    fn take(&mut self, file: &[u8], first: usize) -> Read {
        let mut r = Read {
            first,
            end: first,
            check: self.made,
        };
        while let Some((len, check)) = self.take_one(file.get(r.end..).unwrap_or_default(), r.check) {
            r.end = r.end.saturating_add(len);
            r.check = check;
            // what the file was last written whole with
            if r.first == first {
                r.first = r.end;
            }
        }
        r
    }

    /// The addition `bytes` begin with, after a part with the check `after`: its length and its check, laid whole or not
    /// at all.
    fn take_one(&mut self, bytes: &[u8], after: u64) -> Option<(usize, u64)> {
        let (blocks, len) = listed(bytes.get(4..)?, le_u32(bytes, 0)?)?;
        let end = len.checked_add(4)?;
        let check = le_u64(bytes, end)?;
        if fnv1a64(after, bytes.get(..end)?) != check || blocks.iter().any(|(n, _)| *n >= self.blocks()) {
            return None;
        }
        for (n, b) in blocks {
            self.lay(n, b);
        }
        Some((end.checked_add(CHECK)?, check))
    }

    /// The chip's blocks.
    #[must_use]
    pub fn blocks(&self) -> u32 {
        u32::try_from(self.now.len()).unwrap_or(0)
    }

    /// What the chip as the phone was made with it is known by: the check at the end of its file's first part, which
    /// its raw contents have too.
    #[must_use]
    pub fn made(&self) -> u64 {
        self.made
    }

    /// The chip as it is now, as one that a phone is made with.
    #[must_use]
    pub fn as_made(&self) -> Disk {
        Disk::of(self.now.clone())
    }

    /// Block `n`'s bytes; `None` where it is erased, and past the chip's end.
    #[must_use]
    pub fn block(&self, n: u32) -> Option<&[u8]> {
        self.now.get(n as usize)?.as_deref()
    }

    /// Block `n`'s bytes to be written, [`ERASED`] where it held none; `None` past the chip's end. The chip as made, and a
    /// clone, keep theirs.
    pub fn block_mut(&mut self, n: u32) -> Option<&mut [u8]> {
        let slot = self.now.get_mut(n as usize)?;
        Some(Arc::make_mut(
            slot.get_or_insert_with(|| alloc::vec![ERASED; BLOCK].into()),
        ))
    }

    /// Lays block `n`, erased with `None`; `false`, with nothing laid, past the chip's end and for bytes that are no
    /// block's.
    pub fn lay(&mut self, n: u32, block: Option<&[u8]>) -> bool {
        let whole = block.is_none_or(|b| b.len() == BLOCK);
        match self.now.get_mut(n as usize).filter(|_| whole) {
            Some(slot) => {
                *slot = block.and_then(held);
                true
            }
            None => false,
        }
    }

    /// Goes back to the chip as made.
    pub fn undo(&mut self) {
        self.now = self.laid.to_vec();
    }

    /// The blocks that differ from the chip as made, by number.
    pub fn written(&self) -> impl Iterator<Item = u32> + '_ {
        differing(&self.now, &self.laid)
    }

    /// The blocks that differ from `other`'s, by number.
    pub fn changed<'a>(&'a self, other: &'a Disk) -> impl Iterator<Item = u32> + 'a {
        differing(&self.now, &other.now)
    }

    /// The chip's file: as the phone was made with it, then what differs since in one addition.
    #[must_use]
    pub fn to_file(&self) -> Vec<u8> {
        // its size is known: grown as it fills, the file would take up to three times that, and what differs since is a
        // part of it like the first
        let listed = |n: usize| n.saturating_mul(4usize.saturating_add(BLOCK));
        let part = listed(self.laid.iter().flatten().count()).saturating_add(HEAD + CHECK);
        let since = match self.written().count() {
            0 => 0,
            n => listed(n).saturating_add(4 + CHECK),
        };
        let mut out = Vec::with_capacity(part.saturating_add(since));
        self.file_to(&mut |b| out.extend_from_slice(b));
        out
    }

    /// The chip's file given to `out` piece by piece. Gives the check at its end.
    fn file_to(&self, out: &mut dyn FnMut(&[u8])) -> u64 {
        first_part(&self.laid, out);
        out(&self.made.to_le_bytes());
        let changed: Vec<u32> = self.written().collect();
        if changed.is_empty() {
            return self.made;
        }
        let (bytes, check) = self.addition(&changed, self.made);
        out(&bytes);
        check
    }

    /// The blocks `changed` as an addition behind a part with the check `after`, and its own check.
    fn addition(&self, changed: &[u32], after: u64) -> (Vec<u8>, u64) {
        let mut out = Vec::with_capacity(changed.len().saturating_mul(BLOCK.saturating_add(4)));
        out.extend_from_slice(&u32::try_from(changed.len()).unwrap_or(0).to_le_bytes());
        for n in changed {
            match self.block(*n).filter(|b| !is_erased(b)) {
                Some(b) => {
                    out.extend_from_slice(&n.to_le_bytes());
                    out.extend_from_slice(b);
                }
                None => out.extend_from_slice(&(n | LEFT_OUT).to_le_bytes()),
            }
        }
        let check = fnv1a64(after, &out);
        out.extend_from_slice(&check.to_le_bytes());
        (out, check)
    }

    /// The chip's contents as they are now, block after block.
    #[must_use]
    pub fn raw(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.now.len().saturating_mul(BLOCK));
        for b in &self.now {
            match b {
                Some(b) => out.extend_from_slice(b),
                None => out.resize(out.len().saturating_add(BLOCK), ERASED),
            }
        }
        out
    }
}

/// The contents as they are now, block after block, as [`Disk::raw`] gives them whole.
impl ReadAt for Disk {
    fn len(&self) -> u64 {
        u64::from(self.blocks()).saturating_mul(BLOCK as u64)
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let part = |n: Option<u64>| usize::try_from(n?).ok();
        let (n, within) = (part(off.checked_div(BLOCK as u64)), part(off.checked_rem(BLOCK as u64)));
        let (Some(slot), Some(within)) = (n.and_then(|n| self.now.get(n)), within) else {
            return Ok(0);
        };
        let len = BLOCK.saturating_sub(within).min(buf.len());
        let to = buf.get_mut(..len).unwrap_or_default();
        match slot.as_deref().and_then(|b| b.get(within..)?.get(..len)) {
            Some(b) => to.copy_from_slice(b),
            None => to.fill(ERASED),
        }
        Ok(len)
    }
}

/// A file's first part for a chip made with `laid`, without its check, given to `out` piece by piece.
fn first_part(laid: &[Block], out: &mut dyn FnMut(&[u8])) {
    let held = || (0u32..).zip(laid).filter_map(|(n, b)| Some((n, b.as_deref()?)));
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    out(&MAGIC);
    out(&VERSION.to_le_bytes());
    out(&count(laid.len()));
    out(&count(held().count()));
    for (n, b) in held() {
        out(&n.to_le_bytes());
        out(b);
    }
}

/// The numbers of the blocks in which `a` and `b` differ. A block that is the same one in both is not read.
fn differing<'a>(a: &'a [Block], b: &'a [Block]) -> impl Iterator<Item = u32> + 'a {
    let pairs = (0u32..).zip(a.iter().zip(b));
    pairs
        .filter(|(_, (a, b))| match (a, b) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && a != b,
            (Some(x), None) | (None, Some(x)) => !is_erased(x),
            (None, None) => false,
        })
        .map(|(n, _)| n)
}

/// Whether every byte of a block is erased.
fn is_erased(block: &[u8]) -> bool {
    block.iter().all(|b| *b == ERASED)
}

/// A block as a disk holds it: none where it is erased.
fn held(block: &[u8]) -> Block {
    (!is_erased(block)).then(|| block.into())
}

/// Where a chip's file ends, read from the file alone ([`End::of`]): what the next addition to it goes on from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    made: u64,
    at: u64,
    check: u64,
    added: u64,
}

impl End {
    /// The end of the chip's file `file`. The blocks of its first part are passed over: whoever opens the file checks
    /// them ([`Disk::open`]). `None` where it can't be added to, and is written whole: raw contents, no chip's file, or
    /// one whose end does not hold.
    #[must_use]
    pub fn of(file: &[u8]) -> Option<End> {
        if !is_file(file) || le_u32(file, 8)? != VERSION {
            return None;
        }
        let (_, len) = listed(file.get(HEAD..)?, le_u32(file, 16)?)?;
        let first = len.checked_add(HEAD)?;
        let made = le_u64(file, first)?;
        // the additions, over a chip that is let go
        let mut over = Disk {
            made,
            ..Disk::erased(le_u32(file, 12)?)?
        };
        let r = over.take(file, first.checked_add(CHECK)?);
        (r.end == file.len()).then(|| End {
            made,
            at: r.end as u64,
            check: r.check,
            added: r.end.saturating_sub(r.first) as u64,
        })
    }
}

/// A chip's file as it was last written.
#[derive(Clone, Debug)]
pub struct Written {
    disk: Disk,
    end: End,
}

impl Written {
    /// `disk` as its file, whole.
    #[must_use]
    pub fn whole(disk: &Disk) -> (Written, Vec<u8>) {
        let file = disk.to_file();
        let check = file.len().checked_sub(CHECK).and_then(|n| le_u64(&file, n));
        (Written::ending(disk, file.len() as u64, check.unwrap_or(0)), file)
    }

    /// As [`Written::whole`], the file given to `out` piece by piece: a host that writes the pieces as they come never
    /// holds the chip twice.
    #[must_use]
    pub fn in_pieces(disk: &Disk, out: &mut dyn FnMut(&[u8])) -> Written {
        let mut at = 0u64;
        let check = disk.file_to(&mut |b| {
            at = at.saturating_add(b.len() as u64);
            out(b);
        });
        Written::ending(disk, at, check)
    }

    /// `disk` in a file just written whole, of `at` bytes with `check` at its end.
    fn ending(disk: &Disk, at: u64, check: u64) -> Written {
        let end = End {
            made: disk.made(),
            at,
            check,
            added: 0,
        };
        let disk = disk.clone();
        Written { disk, end }
    }

    /// `disk`, as it was opened from the file that ends at `end`. `None` where it was made otherwise than that file's.
    #[must_use]
    pub fn opened(disk: &Disk, end: End) -> Option<Written> {
        (disk.made() == end.made).then(|| Written {
            disk: disk.clone(),
            end,
        })
    }

    /// What `now` adds to the file, which is taken as written; with no bytes where nothing changed. `None` where the file is
    /// better written whole: after [`ADDED_MAX`], and for a chip that was made otherwise.
    pub fn add(&mut self, now: &Disk) -> Option<Addition> {
        if now.made() != self.disk.made() || now.blocks() != self.disk.blocks() {
            return None;
        }
        let mut out = Addition {
            at: self.end.at,
            after: self.end.check,
            bytes: Vec::new(),
        };
        let changed: Vec<u32> = now.changed(&self.disk).collect();
        if changed.is_empty() {
            return Some(out);
        }
        let most = (changed.len() as u64).saturating_mul(BLOCK as u64);
        if self.end.added.saturating_add(most) > ADDED_MAX {
            return None;
        }
        let (bytes, check) = now.addition(&changed, self.end.check);
        let len = bytes.len() as u64;
        out.bytes = bytes;
        self.disk = now.clone();
        self.end = End {
            made: self.end.made,
            at: self.end.at.saturating_add(len),
            check,
            added: self.end.added.saturating_add(len),
        };
        Some(out)
    }
}
