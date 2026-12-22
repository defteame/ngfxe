// SPDX-License-Identifier: MPL-2.0

//! The kept state's journal: what makes a running phone's kept state change all at once in the browser's storage, where
//! the die is written in place a block at a time (writing the whole 16 MiB file every few seconds would cost a phone's
//! flash and battery). Whatever stops a write (a failure, the tab closed, the browser ended), the folder then holds the
//! last state kept or the new one, never a mix: a mix in block order is no state the phone's own flash file system ever
//! wrote, nor one it is made to survive, and a SIM card or a clock of another moment than the die is none the phone was
//! ever in.
//!
//! Two journal files beside the die ([`FILES`]), used in turn. A commit ([`Journal::commit`]):
//!
//! 1. the record (the blocks that changed since the last commit, plus those of a commit not seen to finish reaching the
//!    die, and the small files kept with the die whole ([`With`]: the SIM card's contents, the clock), with a sequence
//!    number and a SHA-256 of it all, [`encode`]) is written into the file that does not hold the newest record, and
//!    flushed: the commit point. Cut short before, that file holds no whole record and the other still holds the last
//!    one;
//! 2. the record's blocks are written into the die in place and flushed. The small files stay in the record, which every
//!    record has whole, until the phone closes.
//!
//! At an opening (a phone started, its folder exported or listed) the newest whole record ([`newest`]) is written into
//! the die again, and its files into theirs ([`recover`]): once its record is committed, a state is the folder's whether
//! its blocks reached the die or not. Replaying is idempotent and never moves the die back: a record reaches the die only
//! after it is committed as the newest, so no later state is ever in the die without a newer record beside it, and the
//! blocks a cut-short application may have left half-way are in the next record too. The journal files are then emptied.
//!
//! A phone that starts from another state than the folder's (a snapshot) has its die written whole and at once. The files
//! that go with it are in a record made before that, for that die alone ([`Journal::begin`]: it names the die's digest):
//! until the die is there the record is none, and from then on it is the newest.

use ngfxe_digest::Sha256;

/// The journal's two files, in a phone's folder (`ngfxe_app_model::store::layout::PhoneDir::journal`).
pub const FILES: [&str; 2] = ngfxe_app_model::store::layout::JOURNAL;

/// A record's first bytes.
const MAGIC: &[u8; 4] = b"NGJ2";
/// Those of a record of blocks alone, as ngfxe 0.3.1 and before wrote them.
const MAGIC_1: &[u8; 4] = b"NGJ1";

/// The header's length: the magic, the sequence number, the die's length, the block's size, the number of blocks.
const HEAD: usize = 4 + 8 + 8 + 4 + 4;
/// What follows it: the number of files, and the digest of the die the record is for alone (zeros: for any).
const HEAD_2: usize = HEAD + 4 + DIGEST;

/// The digest's length.
const DIGEST: usize = 32;

/// A small file kept with the die: its path in the phone's folder, and its bytes whole.
pub type With = (String, Vec<u8>);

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

/// A state to keep ([`Journal::commit`]).
#[derive(Clone, Copy, Debug)]
pub struct State<'a> {
    /// The die whole.
    pub image: &'a [u8],
    /// The size its changes are told in.
    pub block: usize,
    /// The blocks that differ from the last state kept, rising.
    pub changed: &'a [usize],
    /// The files kept with it, all of them whole.
    pub with: &'a [With],
}

/// The record of commit `seq`: `s.changed` (rising, each a block of `s.image`) and `s.with`; for the die whose digest
/// `only` is alone, where it is given.
#[must_use]
pub fn encode(seq: u64, s: &State<'_>, only: Option<&[u8; DIGEST]>) -> Vec<u8> {
    let (image, block, blocks) = (s.image, s.block, s.changed);
    let small = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    let data: usize = blocks.iter().map(|&i| span(i, block, image.len()).len()).sum();
    let files: usize = s.with.iter().map(|(n, b)| 8 + n.len() + b.len()).sum();
    let mut out = Vec::with_capacity(HEAD_2 + 4 * blocks.len() + data + files + DIGEST);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&(image.len() as u64).to_le_bytes());
    out.extend_from_slice(&small(block));
    out.extend_from_slice(&small(blocks.len()));
    out.extend_from_slice(&small(s.with.len()));
    out.extend_from_slice(only.unwrap_or(&[0; DIGEST]));
    for &i in blocks {
        out.extend_from_slice(&small(i));
    }
    for &i in blocks {
        out.extend_from_slice(&image[span(i, block, image.len())]);
    }
    for (name, bytes) in s.with {
        out.extend_from_slice(&small(name.len()));
        out.extend_from_slice(&small(bytes.len()));
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(bytes);
    }
    let sum = digest(&out);
    out.extend_from_slice(&sum);
    out
}

/// The digest of `bytes`.
fn digest(bytes: &[u8]) -> [u8; DIGEST] {
    let mut h = Sha256::new();
    h.update(bytes);
    let mut out = [0; DIGEST];
    out.copy_from_slice(&h.finalize()[..]);
    out
}

/// A whole record ([`parse`]): its sequence number, each block's index and bytes, and the files kept with the die.
#[derive(Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Its commit's sequence number.
    pub seq: u64,
    /// The die's length it was written for.
    pub die_len: u64,
    /// The digest of the die it is for alone; `None`: for the folder's, whatever it has taken of it.
    pub only: Option<[u8; DIGEST]>,
    /// Each block: its offset in the die, and its bytes.
    pub blocks: Vec<(u64, &'a [u8])>,
    /// The files, each its path in the phone's folder and its bytes.
    pub with: Vec<(&'a str, &'a [u8])>,
}

impl Record<'_> {
    /// The files' paths and bytes, the record let go.
    fn files(&self) -> Vec<With> {
        self.with.iter().map(|(n, b)| ((*n).to_owned(), b.to_vec())).collect()
    }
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
    let magic = bytes.get(..4)?;
    let old = magic == MAGIC_1;
    let head = if old { HEAD } else { HEAD_2 };
    if bytes.len() < head + DIGEST || (!old && magic != MAGIC) {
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
    if digest(&bytes[..body])[..] != bytes[body..] {
        return None;
    }
    let mut at = head.checked_add(count.checked_mul(4)?)?;
    let mut blocks = Vec::new();
    let mut last: Option<usize> = None;
    for k in 0..count {
        let i = usize::try_from(u32_at(bytes, head + 4 * k)?).ok()?;
        if last.is_some_and(|l| i <= l) || i >= len.div_ceil(block) {
            return None;
        }
        last = Some(i);
        let n = span(i, block, len).len();
        blocks.push(((i * block) as u64, bytes.get(at..at + n)?));
        at += n;
    }
    let (mut only, mut with) = (None, Vec::new());
    if !old {
        let sum: [u8; DIGEST] = bytes.get(HEAD + 4..HEAD_2)?.try_into().ok()?;
        only = (sum != [0; DIGEST]).then_some(sum);
        for _ in 0..u32_at(bytes, HEAD)? {
            let [name, data] = [u32_at(bytes, at)?, u32_at(bytes, at + 4)?].map(|n| n as usize);
            let from = (at + 8).checked_add(name)?;
            let to = from.checked_add(data)?;
            let path = core::str::from_utf8(bytes.get(at + 8..from)?).ok()?;
            with.push((path, bytes.get(from..to)?));
            at = to;
        }
    }
    (at == body).then_some(Record {
        seq,
        die_len,
        only,
        blocks,
        with,
    })
}

/// The newest whole record of the journal files' `contents` for a die of `die_len` bytes: its file's index and the
/// record. A record for one die alone is taken only where that is the die (`die`: the digest of the one there). `None`:
/// none holds one.
pub fn newest<'a>(
    contents: &[&'a [u8]],
    die_len: u64,
    mut die: impl FnMut() -> Option<[u8; DIGEST]>,
) -> Option<(usize, Record<'a>)> {
    let mut best: Option<(usize, Record<'a>)> = None;
    let mut sum = None;
    for (slot, &b) in contents.iter().enumerate() {
        if let Some(r) = parse(b).filter(|r| r.die_len == die_len)
            && best.as_ref().is_none_or(|(_, n)| r.seq > n.seq)
            && (r.only.is_none() || r.only == *sum.get_or_insert_with(&mut die))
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
/// ([`overlay`]) and the files kept with it; when they do not, `None` and the image untouched, to be read again. A
/// record's blocks reach the die only after it is committed, so a die read while no record was being committed holds
/// nothing newer than the newest record then, and that record laid over it is the committed state, whatever part of it
/// the die had taken. A record committed between the reads may have reached the die part-way, and the older one laid over
/// it would leave a mix of two states.
#[must_use]
pub fn committed(before: &[&[u8]], image: &mut [u8], after: &[&[u8]]) -> Option<Vec<With>> {
    if before != after {
        return None;
    }
    let found = newest(before, image.len() as u64, || Some(digest(image)));
    Some(found.map_or_else(Vec::new, |(_, r)| {
        overlay(&r, image);
        r.files()
    }))
}

/// A folder's kept die and journal as a reader of its committed state reads them ([`read_committed`]): the storage's
/// own reads (the web's OPFS or IndexedDB, a test's files).
pub trait FolderReads {
    /// The journal's files as they stand, in [`FILES`]' order (an empty one where there is none).
    ///
    /// # Errors
    /// The storage's. A file that is there and does not read may hold the newest record: never told as an empty one.
    fn journal(&self) -> impl Future<Output = Result<Vec<Vec<u8>>, String>>;
    /// The die whole as it stands; `None` where there is none.
    ///
    /// # Errors
    /// The storage's.
    fn die(&self) -> impl Future<Output = Result<Option<Vec<u8>>, String>>;
}

/// How many times [`read_committed`] reads a die between two reads of its journal before it gives up, each time because
/// a record was committed between them (the phone keeps its state every few seconds).
pub const COMMITTED_TRIES: u32 = 5;

/// A folder's state as last committed ([`read_committed`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committed {
    /// Its die.
    pub die: Vec<u8>,
    /// The files kept with it that are newer than the folder's own, or not there yet.
    pub with: Vec<With>,
}

/// A folder's state as last committed (what *Export phone instance* zips): its die read whole between two reads of its
/// journal, the newest whole record laid over it when the two agree ([`committed`]); read again when a record was
/// committed between them. `None`: there is no die.
///
/// # Errors
/// The storage's; and a record committed between the reads every one of [`COMMITTED_TRIES`] times (never a mix of two
/// states).
pub async fn read_committed<F: FolderReads>(folder: &F) -> Result<Option<Committed>, String> {
    for _ in 0..COMMITTED_TRIES {
        let before = folder.journal().await?;
        let Some(mut die) = folder.die().await? else {
            return Ok(None);
        };
        let after = folder.journal().await?;
        let b: Vec<&[u8]> = before.iter().map(Vec::as_slice).collect();
        let a: Vec<&[u8]> = after.iter().map(Vec::as_slice).collect();
        if let Some(with) = committed(&b, &mut die, &a) {
            return Ok(Some(Committed { die, with }));
        }
    }
    Err(format!(
        "its state was committed again at each of {COMMITTED_TRIES} reads (the phone running)"
    ))
}

/// What an opening found in a journal ([`recover`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recovered {
    /// The newest record: its sequence number, and its file's place among those given.
    pub newest: (u64, usize),
    /// The files kept with the die, for the caller to write into the folder.
    pub with: Vec<With>,
}

/// A die opened: the newest whole record of the `journal` files is written into `die` and flushed. Returns that record's
/// place and its files, or `None` when there was none. The caller writes the files, and empties the journal after.
///
/// # Errors
/// The storage's: the die is then as it was, or part-way to the record's state, written again at the next opening.
pub fn recover<F: JournalFile>(die: &F, journal: &[&F]) -> Result<Option<Recovered>, String> {
    let die_len = die.size()?;
    let contents = journal.iter().map(|f| f.read_all()).collect::<Result<Vec<_>, _>>()?;
    let views: Vec<&[u8]> = contents.iter().map(Vec::as_slice).collect();
    let mut unread = None;
    let found = newest(&views, die_len, || match die.read_all() {
        Ok(b) => Some(digest(&b)),
        Err(e) => {
            unread = Some(e);
            None
        }
    });
    if let Some(e) = unread {
        return Err(e);
    }
    let Some((slot, r)) = found else {
        return Ok(None);
    };
    for &(at, b) in &r.blocks {
        die.write_at(at, b)?;
    }
    if !r.blocks.is_empty() {
        die.flush()?;
    }
    Ok(Some(Recovered {
        newest: (r.seq, slot),
        with: r.files(),
    }))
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
    /// The newest record's files.
    with: Vec<With>,
}

/// `record` written whole into `file`, and flushed.
fn put<F: JournalFile>(file: &F, record: &[u8]) -> Result<(), String> {
    file.truncate(0)?;
    file.write_at(0, record)?;
    file.flush()
}

impl Journal {
    /// A journal whose files are empty (the opening's, [`recover`] and the files emptied).
    #[must_use]
    pub fn new() -> Journal {
        Journal::default()
    }

    /// A journal that still holds `r`, the record an opening found: its files were not taken by the folder yet, so it
    /// stays until a later record or a close.
    #[must_use]
    pub fn resumed(r: Recovered) -> Journal {
        Journal {
            newest: Some(r.newest),
            behind: Vec::new(),
            with: r.with,
        }
    }

    /// The place of the record after the newest: its sequence number and its file.
    fn next(&self) -> (u64, usize) {
        self.newest.map_or((1, 0), |(s, f)| (s + 1, 1 - f))
    }

    /// A die about to be written whole over the folder's, with the files `with`: a record of them for that die alone
    /// (`image`), made before it is there, so die and files change at one moment.
    ///
    /// # Errors
    /// The storage's: the folder holds the last state, whole.
    pub fn begin<F: JournalFile>(&mut self, journal: [&F; 2], image: &[u8], with: Vec<With>) -> Result<(), String> {
        let (seq, slot) = self.next();
        let s = State {
            image,
            block: 1,
            changed: &[],
            with: &with,
        };
        let record = encode(seq, &s, Some(&digest(image)));
        put(journal[slot], &record).inspect_err(|_| {
            let _ = journal[slot].truncate(0);
        })?;
        *self = Journal {
            newest: Some((seq, slot)),
            behind: Vec::new(),
            with,
        };
        Ok(())
    }

    /// Commits the state `s`: its changed blocks, plus the blocks the die is behind on, and its files, recorded into the
    /// file not holding the newest record; then its blocks written into `die`.
    pub fn commit<F: JournalFile>(&mut self, die: &F, journal: [&F; 2], s: &State<'_>) -> Commit {
        let mut blocks: Vec<usize> = s.changed.iter().chain(&self.behind).copied().collect();
        blocks.sort_unstable();
        blocks.dedup();
        if blocks.is_empty() && self.with == s.with {
            return Commit::Kept;
        }
        let (seq, slot) = self.next();
        let (image, block) = (s.image, s.block);
        let record = encode(seq, &State { changed: &blocks, ..*s }, None);
        if let Err(e) = put(journal[slot], &record) {
            return Commit::NotKept(e);
        }
        // the commit point
        self.newest = Some((seq, slot));
        self.with = s.with.to_vec();
        if blocks.is_empty() {
            return Commit::Kept;
        }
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

    /// The files of the state last committed, for the folder once the phone closes.
    #[must_use]
    pub fn with(&self) -> &[With] {
        &self.with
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
