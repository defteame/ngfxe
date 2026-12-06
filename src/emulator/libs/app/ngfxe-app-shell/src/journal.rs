// SPDX-License-Identifier: MPL-2.0

//! The kept die's journal: what makes a running phone's kept state change all at once in the browser's storage, where
//! the die is written in place a block at a time (writing the whole 16 MiB file every few seconds would cost a phone's
//! flash and battery). Whatever stops a write (a failure, the tab closed, the browser ended), the folder then holds the
//! last state kept or the new one, never a mix: a mix in block order is no state the phone's own flash file system ever
//! wrote, nor one it is made to survive.
//!
//! Two journal files beside the die ([`FILES`]), used in turn. A commit ([`Journal::commit`]):
//!
//! 1. the record (the blocks that changed since the last commit, plus those of a commit not seen to finish reaching the
//!    die, with a sequence number and a SHA-256 of it all, [`encode`]) is written into the file that does not hold the
//!    newest record, and flushed: the commit point. Cut short before, that file holds no whole record and the other
//!    still holds the last one;
//! 2. the record's blocks are written into the die in place and flushed.
//!
//! At an opening (a phone started, its folder exported or listed) the newest whole record ([`newest`]) is written into
//! the die again ([`recover`]): once its record is committed, a state is the folder's whether its blocks reached the
//! die or not. Replaying is idempotent and never moves the die back: a record reaches the die only after it is
//! committed as the newest, so no later state is ever in the die without a newer record beside it, and the blocks a
//! cut-short application may have left half-way are in the next record too. The journal files are then emptied (a
//! phone's whole die written anew at its start comes after, so an older record never lands on it).

use ngfxe_digest::Sha256;

/// The journal's two files, in a phone's folder (`ngfxe_app_model::store::layout::PhoneDir::journal`).
pub const FILES: [&str; 2] = ngfxe_app_model::store::layout::JOURNAL;

/// A record's first bytes.
const MAGIC: &[u8; 4] = b"NGJ1";

/// The header's length: the magic, the sequence number, the die's length, the block's size, the number of blocks.
const HEAD: usize = 4 + 8 + 8 + 4 + 4;

/// The digest's length.
const DIGEST: usize = 32;

/// A file the journal works on: the kept die, a journal file (the web storage's open file; a test's own).
pub trait JournalFile {
    /// Its size.
    ///
    /// # Errors
    /// The storage's.
    fn size(&self) -> Result<u64, String>;
    /// All of it.
    ///
    /// # Errors
    /// The storage's.
    fn read_all(&self) -> Result<Vec<u8>, String>;
    /// `bytes` written at `at`.
    ///
    /// # Errors
    /// The storage's.
    fn write_at(&self, at: u64, bytes: &[u8]) -> Result<(), String>;
    /// Cut to `n` bytes.
    ///
    /// # Errors
    /// The storage's.
    fn truncate(&self, n: u64) -> Result<(), String>;
    /// What was written made durable.
    ///
    /// # Errors
    /// The storage's.
    fn flush(&self) -> Result<(), String>;
}

/// The bytes of block `i` of a die of `len` bytes, by blocks of `block`.
fn span(i: usize, block: usize, len: usize) -> core::ops::Range<usize> {
    let at = (i * block).min(len);
    at..(at + block).min(len)
}

/// The record of commit `seq`: `blocks` (rising, each a block of `image`) of the die `image`, by blocks of `block`.
#[must_use]
pub fn encode(seq: u64, image: &[u8], block: usize, blocks: &[usize]) -> Vec<u8> {
    let data: usize = blocks.iter().map(|&i| span(i, block, image.len()).len()).sum();
    let mut out = Vec::with_capacity(HEAD + 4 * blocks.len() + data + DIGEST);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&(image.len() as u64).to_le_bytes());
    out.extend_from_slice(&u32::try_from(block).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(&u32::try_from(blocks.len()).unwrap_or(u32::MAX).to_le_bytes());
    for &i in blocks {
        out.extend_from_slice(&u32::try_from(i).unwrap_or(u32::MAX).to_le_bytes());
    }
    for &i in blocks {
        out.extend_from_slice(&image[span(i, block, image.len())]);
    }
    let mut h = Sha256::new();
    h.update(&out);
    out.extend_from_slice(&h.finalize());
    out
}

/// A whole record ([`parse`]): its sequence number, and each block's index and bytes.
#[derive(Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Its commit's sequence number.
    pub seq: u64,
    /// The die's length it was written for.
    pub die_len: u64,
    /// Each block: its offset in the die, and its bytes.
    pub blocks: Vec<(u64, &'a [u8])>,
}

/// A little-endian u32 at `at`.
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_le_bytes)
}

/// A little-endian u64 at `at`.
fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    b.get(at..at + 8)
        .and_then(|s| s.try_into().ok())
        .map(u64::from_le_bytes)
}

/// `bytes` as a whole record, or `None`: cut short, torn, of another file.
#[must_use]
pub fn parse(bytes: &[u8]) -> Option<Record<'_>> {
    if bytes.len() < HEAD + DIGEST || bytes.get(..4)? != MAGIC {
        return None;
    }
    let seq = u64_at(bytes, 4)?;
    let die_len = u64_at(bytes, 12)?;
    let block = usize::try_from(u32_at(bytes, 20)?).ok()?;
    let count = usize::try_from(u32_at(bytes, 24)?).ok()?;
    let len = usize::try_from(die_len).ok()?;
    if block == 0 {
        return None;
    }
    let body = bytes.len() - DIGEST;
    let mut h = Sha256::new();
    h.update(&bytes[..body]);
    if h.finalize()[..] != bytes[body..] {
        return None;
    }
    let mut at = HEAD.checked_add(count.checked_mul(4)?)?;
    let mut blocks = Vec::with_capacity(count);
    let mut last: Option<usize> = None;
    for k in 0..count {
        let i = usize::try_from(u32_at(bytes, HEAD + 4 * k)?).ok()?;
        if last.is_some_and(|l| i <= l) || i >= len.div_ceil(block) {
            return None;
        }
        last = Some(i);
        let n = span(i, block, len).len();
        blocks.push(((i * block) as u64, bytes.get(at..at + n)?));
        at += n;
    }
    (at == body).then_some(Record { seq, die_len, blocks })
}

/// The newest whole record of the journal files' `contents` for a die of `die_len` bytes: its file's index and the
/// record. `None`: none holds one.
#[must_use]
pub fn newest<'a>(contents: &[&'a [u8]], die_len: u64) -> Option<(usize, Record<'a>)> {
    let mut best: Option<(usize, Record<'a>)> = None;
    for (slot, &b) in contents.iter().enumerate() {
        if let Some(r) = parse(b).filter(|r| r.die_len == die_len)
            && best.as_ref().is_none_or(|(_, n)| r.seq > n.seq)
        {
            best = Some((slot, r));
        }
    }
    best
}

/// The record's blocks laid over `image` (a die read whole): the state it commits, as an export takes it.
pub fn overlay(r: &Record<'_>, image: &mut [u8]) {
    for &(at, b) in &r.blocks {
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        if let Some(d) = image.get_mut(at..at + b.len()) {
            d.copy_from_slice(b);
        }
    }
}

/// The state a die read whole commits (`image`, read as it stands, for example while the phone commits, between two
/// reads of the journal's files, `before` and `after`): when the two reads agree, the newest whole record laid over it
/// ([`overlay`]) and `true`; when they do not, `false` and the image untouched, to be read again. A record's blocks
/// reach the die only after it is committed, so a die read while no record was being committed holds nothing newer than
/// the newest record then, and that record laid over it is the committed state, whatever part of it the die had taken.
/// A record committed between the reads may have reached the die part-way, and the older one laid over it would leave a
/// mix of two states.
#[must_use]
pub fn committed(before: &[&[u8]], image: &mut [u8], after: &[&[u8]]) -> bool {
    if before != after {
        return false;
    }
    if let Some((_, r)) = newest(before, image.len() as u64) {
        overlay(&r, image);
    }
    true
}

/// A folder's kept die and journal as a reader of its committed state reads them ([`read_committed`]): the storage's
/// own reads (the web's OPFS or IndexedDB, a test's files).
pub trait FolderReads {
    /// The journal's files as they stand, in [`FILES`]' order (an empty one where there is none).
    fn journal(&self) -> impl Future<Output = Vec<Vec<u8>>>;
    /// The die whole as it stands; `None` where there is none.
    ///
    /// # Errors
    /// The storage's.
    fn die(&self) -> impl Future<Output = Result<Option<Vec<u8>>, String>>;
}

/// How many times [`read_committed`] reads a die between two reads of its journal before it gives up, each time because
/// a record was committed between them (the phone keeps its state every few seconds).
pub const COMMITTED_TRIES: u32 = 5;

/// A folder's die as last committed (what *Export phone instance* zips): read whole between two reads of its journal,
/// the newest whole record laid over it when the two agree ([`committed`]); read again when a record was committed
/// between them. `None`: there is no die.
///
/// # Errors
/// The storage's; and a record committed between the reads every one of [`COMMITTED_TRIES`] times (never a mix of two
/// states).
pub async fn read_committed<F: FolderReads>(folder: &F) -> Result<Option<Vec<u8>>, String> {
    for _ in 0..COMMITTED_TRIES {
        let before = folder.journal().await;
        let Some(mut die) = folder.die().await? else {
            return Ok(None);
        };
        let after = folder.journal().await;
        let b: Vec<&[u8]> = before.iter().map(Vec::as_slice).collect();
        let a: Vec<&[u8]> = after.iter().map(Vec::as_slice).collect();
        if committed(&b, &mut die, &a) {
            return Ok(Some(die));
        }
    }
    Err(format!(
        "its state was committed again at each of {COMMITTED_TRIES} reads (the phone running)"
    ))
}

/// A die opened: the newest whole record of the `journal` files is written into `die` and flushed. Returns its sequence
/// number, or `None` when there was none. The caller empties the journal files after.
///
/// # Errors
/// The storage's: the die is then as it was, or part-way to the record's state, written again at the next opening.
pub fn recover<F: JournalFile>(die: &F, journal: &[&F]) -> Result<Option<u64>, String> {
    let die_len = die.size()?;
    let contents = journal.iter().map(|f| f.read_all()).collect::<Result<Vec<_>, _>>()?;
    let views: Vec<&[u8]> = contents.iter().map(Vec::as_slice).collect();
    let Some((_, r)) = newest(&views, die_len) else {
        return Ok(None);
    };
    for &(at, b) in &r.blocks {
        die.write_at(at, b)?;
    }
    die.flush()?;
    Ok(Some(r.seq))
}

/// What a commit came to ([`Journal::commit`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Commit {
    /// The state is kept, and the die holds it.
    Kept,
    /// The state is kept (its record committed) but the die was not brought to it (why): its blocks go into the next
    /// record, and an opening writes them.
    KeptBehind(String),
    /// The state is not kept (why): the folder holds the last one.
    NotKept(String),
}

/// The journal of a running phone's kept die: what this session committed.
#[derive(Debug, Default)]
pub struct Journal {
    /// The newest record committed: its sequence number and its file.
    newest: Option<(u64, usize)>,
    /// The newest record's blocks the die was not seen to take (its application failed or was cut short).
    behind: Vec<usize>,
}

impl Journal {
    /// A journal whose files are empty (the opening's, [`recover`] and the files emptied).
    #[must_use]
    pub fn new() -> Journal {
        Journal::default()
    }

    /// Commits the state `image`: `changed`, the blocks of `block` bytes that differ from the last committed state,
    /// plus the blocks the die is behind on, recorded into the file not holding the newest record, then written into
    /// `die`.
    pub fn commit<F: JournalFile>(
        &mut self,
        die: &F,
        journal: [&F; 2],
        image: &[u8],
        block: usize,
        changed: &[usize],
    ) -> Commit {
        let mut blocks: Vec<usize> = changed.iter().chain(&self.behind).copied().collect();
        blocks.sort_unstable();
        blocks.dedup();
        if blocks.is_empty() {
            return Commit::Kept;
        }
        let (seq, slot) = self.newest.map_or((1, 0), |(s, f)| (s + 1, 1 - f));
        let record = encode(seq, image, block, &blocks);
        let file = journal[slot];
        if let Err(e) = file
            .truncate(0)
            .and_then(|()| file.write_at(0, &record))
            .and_then(|()| file.flush())
        {
            return Commit::NotKept(e);
        }
        // the commit point
        self.newest = Some((seq, slot));
        self.behind = blocks;
        for &i in &self.behind {
            let s = span(i, block, image.len());
            if let Err(e) = die.write_at(s.start as u64, &image[s]) {
                return Commit::KeptBehind(e);
            }
        }
        if let Err(e) = die.flush() {
            return Commit::KeptBehind(e);
        }
        self.behind.clear();
        Commit::Kept
    }

    /// Whether the die is behind the newest record (its journal files then hold state the die lacks, which an opening
    /// writes).
    #[must_use]
    pub fn behind(&self) -> bool {
        !self.behind.is_empty()
    }
}

#[cfg(test)]
mod tests;
