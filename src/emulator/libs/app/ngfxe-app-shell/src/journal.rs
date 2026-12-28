// SPDX-License-Identifier: MPL-2.0

//! The kept state's journal: what makes a running phone's kept state change all at once in the browser's storage, where
//! the die is written in place a block at a time (writing the whole 16 MiB file every few seconds would cost a phone's
//! flash and battery). Whatever stops a write (a failure, the tab closed, the browser ended), the folder then holds the
//! last state kept or the new one, never a mix: a mix in block order is no state the phone's own flash file system ever
//! wrote, nor one it is made to survive, and a SIM card or a clock of another moment than the die is none the phone was
//! ever in.
//!
//! A phone with a NAND beside its die (the 6230's `upp.nand`) has its blocks in the same records, after the die's, as
//! if the two files were one ([`Media`]): neither is ever of another moment than the other. A memory card's file, and a
//! DiskOnChip's, is added to at its end ([`Added`]): what a state adds is in its record too, and goes into the file with
//! the blocks.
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
//! blocks a cut-short application may have left half-way are in the next record too. The journal files are then emptied,
//! as they are when the phone closes: the one with the older record first ([`let_go_order`]).
//!
//! A phone that starts from another state than the folder's (a snapshot) has its die written whole and at once. The files
//! that go with it are in a record made before that, for that die alone ([`Journal::begin`]: it names the die's digest):
//! until the die is there the record is none, and from then on it is the newest. A NAND can't change at that one moment
//! with the die, so a phone that has one is given such a state as any other: what differs from the folder's is a
//! commit. Where the folder has no die yet, the NAND is written first and the die last, since a NAND alone is no
//! memory.
//!
//! A DiskOnChip's file that is written whole (what was added to it became too much) can't be in a record: it is as long
//! as all the others together. The state that goes with it is committed first, in a record that holds only once that file
//! is there ([`Journal::commit_with`]), and nothing of it is laid. The file then takes the old one's place at once: that is
//! the commit point, and what the record has is written into the die after it ([`Journal::arrived`]). Cut before, the
//! record is none, and the folder has the state before, by the other journal file's record.

use ngfxe_digest::Sha256;

/// The journal's two files, in a phone's folder (`ngfxe_app_model::store::layout::PhoneDir::journal`).
pub const FILES: [&str; 2] = ngfxe_app_model::store::layout::JOURNAL;

/// A record's first bytes.
const MAGIC: &[u8; 4] = b"NGJ2";
/// Those of a record with additions to a file's end.
const MAGIC_3: &[u8; 4] = b"NGJ3";
/// Those of a record that holds only where a file is there that is written whole: the first of its additions, with no
/// bytes ([`Added::needed`]).
const MAGIC_4: &[u8; 4] = b"NGJ4";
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

/// What a state adds at the end of a file kept with the die (a memory card's changed pieces, a DiskOnChip's changed
/// blocks: `ngfxe_card::Addition`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    /// The file's path in the phone's folder.
    pub path: String,
    /// Where: the end of all it held. What lies there already is the rest of a write that was cut short.
    pub at: u64,
    /// The eight bytes before that, as a number: it is the file this was made for.
    pub after: u64,
    /// The bytes.
    pub bytes: Vec<u8>,
}

impl Added {
    /// Nothing to add: the whole `file` at `path`, by its length and its last eight bytes, for a record that needs it.
    #[must_use]
    pub fn needed(path: String, file: &[u8]) -> Added {
        let last = file.len().checked_sub(8).and_then(|n| u64_at(file, n));
        Added {
            path,
            at: file.len() as u64,
            after: last.unwrap_or(0),
            bytes: Vec::new(),
        }
    }

    /// Whether `file`, its bytes read whole, is the one it was made for.
    fn is_of(&self, file: &[u8]) -> bool {
        let [from, at] = [self.before(), self.at].map(|n| usize::try_from(n).unwrap_or(usize::MAX));
        file.get(from..at).is_some_and(|b| b == self.after.to_le_bytes())
    }

    /// Where those eight bytes lie.
    fn before(&self) -> u64 {
        self.at.saturating_sub(8)
    }

    /// Lays it on `file`, the file's bytes read whole, where that is the file it was made for.
    pub fn lay_on(&self, file: &mut Vec<u8>) {
        if self.is_of(file) {
            file.truncate(usize::try_from(self.at).unwrap_or(usize::MAX));
            file.extend_from_slice(&self.bytes);
        }
    }

    /// Whether the open `file` is the one it was made for.
    fn is_on<F: JournalFile>(&self, file: &F) -> Result<bool, String> {
        Ok(file.read_at(self.before(), 8)? == self.after.to_le_bytes())
    }

    /// Lays it on the open `file`; whether that is the file it was made for.
    fn lay<F: JournalFile>(&self, file: &F) -> Result<bool, String> {
        if !self.is_on(file)? {
            return Ok(false);
        }
        file.truncate(self.at)?;
        file.write_at(self.at, &self.bytes)?;
        file.flush()?;
        Ok(true)
    }
}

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
    /// Its `n` bytes from `at` on, fewer where it ends before.
    ///
    /// # Errors
    /// The storage's.
    fn read_at(&self, at: u64, n: usize) -> Result<Vec<u8>, String>;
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

/// A phone's kept media, open: its die, and the NAND beside it where it has one, whose bytes go on where the die's end.
/// A die with a NAND after it is a whole number of blocks long.
#[derive(Debug)]
pub struct Media<'a, F> {
    /// The die.
    pub die: &'a F,
    /// Its NAND.
    pub nand: Option<&'a F>,
    /// The files that are added to at their ends, each by its path in the phone's folder: the memory card in its slot, a
    /// DiskOnChip.
    pub ends: &'a [(String, F)],
}

impl<F> Clone for Media<'_, F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F> Copy for Media<'_, F> {}

impl<F: JournalFile> Media<'_, F> {
    /// The lengths a record for these may name: with the NAND, and the die's alone (ngfxe 0.4.6 and before kept a
    /// NAND beside them).
    fn lens(&self) -> Result<Vec<u64>, String> {
        let die = self.die.size()?;
        Ok(match self.nand {
            Some(n) => vec![die, die + n.size()?],
            None => vec![die],
        })
    }

    /// The digest of the first `len` bytes, one of [`Media::lens`].
    fn digest(&self, len: u64) -> Result<[u8; DIGEST], String> {
        let die = self.die.read_all()?;
        let nand = match self.nand {
            Some(n) if len > die.len() as u64 => n.read_all()?,
            _ => Vec::new(),
        };
        Ok(digest_of(&[&die, &nand]))
    }

    /// The open file `a` is for.
    fn end(&self, a: &Added) -> Option<&F> {
        self.ends.iter().find(|(path, _)| *path == a.path).map(|(_, f)| f)
    }

    /// Lays `a` on its file; whether that is open here, and the file it was made for.
    fn add(&self, a: &Added) -> Result<bool, String> {
        self.end(a).map_or(Ok(false), |f| a.lay(f))
    }

    /// Whether the file a record needs is there.
    fn has(&self, a: &Added) -> Result<bool, String> {
        self.end(a).map_or(Ok(false), |f| a.is_on(f))
    }

    /// Writes blocks, each at its offset, into the files they are of.
    fn lay<'b>(&self, blocks: impl Iterator<Item = (u64, &'b [u8])>) -> Result<(), String> {
        let die = self.die.size()?;
        let mut into = [false; 2];
        for (at, b) in blocks {
            match self.nand {
                Some(n) if at >= die => {
                    n.write_at(at - die, b)?;
                    into[1] = true;
                }
                _ => {
                    self.die.write_at(at, b)?;
                    into[0] = true;
                }
            }
        }
        for (f, written) in [Some(self.die), self.nand].into_iter().zip(into) {
            if let Some(f) = f.filter(|_| written) {
                f.flush()?;
            }
        }
        Ok(())
    }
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
    /// The NAND beside it, whole; empty for a phone that has none.
    pub nand: &'a [u8],
    /// The size their changes are told in.
    pub block: usize,
    /// The blocks that differ from the last state kept, rising: the die's, then the NAND's, numbered on from them.
    pub changed: &'a [usize],
    /// The files kept with it, all of them whole.
    pub with: &'a [With],
    /// What it adds to the files that are added to.
    pub added: &'a [Added],
}

impl<'a> State<'a> {
    /// The bytes of block `i`, and where they lie.
    fn at(&self, i: usize) -> (u64, &'a [u8]) {
        let at = i * self.block;
        let bytes = match at.checked_sub(self.image.len()) {
            Some(n) if !self.nand.is_empty() => &self.nand[span(n / self.block, self.block, self.nand.len())],
            _ => &self.image[span(i, self.block, self.image.len())],
        };
        (at as u64, bytes)
    }
}

/// Where a record holds.
#[derive(Clone, Copy, Debug)]
pub enum Holds<'a> {
    /// In the folder it is in.
    There,
    /// For the die of this digest alone.
    ForDie(&'a [u8; DIGEST]),
    /// Once this file is there ([`Added::needed`]).
    With(&'a Added),
}

/// The record of commit `seq`: `s.changed` (rising, each a block of `s.image`) and `s.with`; it `holds` there.
#[must_use]
pub fn encode(seq: u64, s: &State<'_>, holds: Holds<'_>) -> Vec<u8> {
    let blocks = s.changed;
    let (only, needs) = match holds {
        Holds::There => (None, None),
        Holds::ForDie(d) => (Some(d), None),
        Holds::With(a) => (None, Some(a)),
    };
    let all = needs.into_iter().chain(s.added);
    let small = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    let data: usize = blocks.iter().map(|&i| s.at(i).1.len()).sum();
    let files: usize = s.with.iter().map(|(n, b)| 8 + n.len() + b.len()).sum();
    let added: usize = all.clone().map(|a| 24 + a.path.len() + a.bytes.len()).sum();
    let mut out = Vec::with_capacity(HEAD_2 + 4 * blocks.len() + data + files + 4 + added + DIGEST);
    out.extend_from_slice(match needs {
        Some(_) => MAGIC_4,
        None if s.added.is_empty() => MAGIC,
        None => MAGIC_3,
    });
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&((s.image.len() + s.nand.len()) as u64).to_le_bytes());
    out.extend_from_slice(&small(s.block));
    out.extend_from_slice(&small(blocks.len()));
    out.extend_from_slice(&small(s.with.len()));
    out.extend_from_slice(only.unwrap_or(&[0; DIGEST]));
    for &i in blocks {
        out.extend_from_slice(&small(i));
    }
    for &i in blocks {
        out.extend_from_slice(s.at(i).1);
    }
    for (name, bytes) in s.with {
        out.extend_from_slice(&small(name.len()));
        out.extend_from_slice(&small(bytes.len()));
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(bytes);
    }
    let n = all.clone().count();
    if n > 0 {
        out.extend_from_slice(&small(n));
    }
    for a in all {
        out.extend_from_slice(&small(a.path.len()));
        out.extend_from_slice(&small(a.bytes.len()));
        out.extend_from_slice(&a.at.to_le_bytes());
        out.extend_from_slice(&a.after.to_le_bytes());
        out.extend_from_slice(a.path.as_bytes());
        out.extend_from_slice(&a.bytes);
    }
    let sum = digest(&out);
    out.extend_from_slice(&sum);
    out
}

/// The digest of `bytes`.
fn digest(bytes: &[u8]) -> [u8; DIGEST] {
    digest_of(&[bytes])
}

/// The digest of `parts`, one after another.
fn digest_of(parts: &[&[u8]]) -> [u8; DIGEST] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    let mut out = [0; DIGEST];
    out.copy_from_slice(&h.finalize()[..]);
    out
}

/// A whole record ([`parse`]): its sequence number, each block's index and bytes, and the files kept with the die.
#[derive(Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Its commit's sequence number.
    pub seq: u64,
    /// The die's length it was written for, with its NAND's.
    pub die_len: u64,
    /// The digest of the die it is for alone; `None`: for the folder's, whatever it has taken of it.
    pub only: Option<[u8; DIGEST]>,
    /// The file it holds with alone ([`Added::needed`]); `None`: with those there.
    pub needs: Option<Added>,
    /// Each block: its offset in the die, and its bytes.
    pub blocks: Vec<(u64, &'a [u8])>,
    /// The files, each its path in the phone's folder and its bytes.
    pub with: Vec<(&'a str, &'a [u8])>,
    /// What it adds to the files that are added to, each file's in order.
    pub added: Vec<Added>,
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
    let adds = magic == MAGIC_3 || magic == MAGIC_4;
    if bytes.len() < head + DIGEST || (!old && !adds && magic != MAGIC) {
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
    let mut added = Vec::new();
    if adds {
        let n = u32_at(bytes, at)?;
        at += 4;
        for _ in 0..n {
            let [name, data] = [u32_at(bytes, at)?, u32_at(bytes, at + 4)?].map(|n| n as usize);
            let from = (at + 24).checked_add(name)?;
            let to = from.checked_add(data)?;
            added.push(Added {
                path: core::str::from_utf8(bytes.get(at + 24..from)?).ok()?.to_owned(),
                at: u64_at(bytes, at + 8)?,
                after: u64_at(bytes, at + 16)?,
                bytes: bytes.get(from..to)?.to_vec(),
            });
            at = to;
        }
    }
    let mut needs = None;
    if magic == MAGIC_4 {
        if added.is_empty() {
            return None;
        }
        needs = Some(added.remove(0));
    }
    (at == body).then_some(Record {
        seq,
        die_len,
        only,
        needs,
        blocks,
        with,
        added,
    })
}

/// The newest whole record of the journal files' `contents` for a die of one of the lengths `lens` ([`Media`]): its
/// file's index and the record. A record for one die alone is taken only where that is the die (`die`: the digest of
/// that many bytes of the one there), and one that needs a file only where that is there (`has`). `None`: none holds one.
pub fn newest<'a>(
    contents: &[&'a [u8]],
    lens: &[u64],
    mut die: impl FnMut(u64) -> Option<[u8; DIGEST]>,
    mut has: impl FnMut(&Added) -> bool,
) -> Option<(usize, Record<'a>)> {
    let mut best: Option<(usize, Record<'a>)> = None;
    for (slot, &b) in contents.iter().enumerate() {
        if let Some(r) = parse(b).filter(|r| lens.contains(&r.die_len))
            && best.as_ref().is_none_or(|(_, n)| r.seq > n.seq)
            && (r.only.is_none() || r.only == die(r.die_len))
            && r.needs.as_ref().is_none_or(&mut has)
        {
            best = Some((slot, r));
        }
    }
    best
}

/// The record's blocks laid over `image` and the `nand` after it (a phone's media read whole): the state it commits, as
/// an export takes it.
pub fn overlay(r: &Record<'_>, image: &mut [u8], nand: &mut [u8]) {
    for &(at, b) in &r.blocks {
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        let to = match at.checked_sub(image.len()) {
            Some(at) => nand.get_mut(at..at.saturating_add(b.len())),
            None => image.get_mut(at..at + b.len()),
        };
        if let Some(d) = to {
            d.copy_from_slice(b);
        }
    }
}

/// The state a die read whole commits (`image`, and the `nand` beside it, read as they stand, for example while the
/// phone commits, between two reads of the journal's files, `before` and `after`): when the two reads agree, the newest
/// whole record laid over it ([`overlay`]), the files kept with it and what it adds to the others; when they do not,
/// `None` and the image untouched, to be read again. A record's blocks reach the die only after it is committed,
/// so a die read while no record was being committed holds nothing newer than the newest record then, and that record
/// laid over it is the committed state, whatever part of it the die had taken. A record committed between the reads may
/// have reached the die part-way, and the older one laid over it would leave a mix of two states. A record that needs a
/// file is one where `nand` is that file: a DiskOnChip's is read there.
#[must_use]
pub fn committed(
    before: &[&[u8]],
    image: &mut [u8],
    nand: &mut [u8],
    after: &[&[u8]],
) -> Option<(Vec<With>, Vec<Added>)> {
    if before != after {
        return None;
    }
    let die = image.len() as u64;
    let lens = [die, die + nand.len() as u64];
    let of = |len| {
        let nand: &[u8] = if len > die { nand } else { &[] };
        Some(digest_of(&[image, nand]))
    };
    let found = newest(before, &lens, of, |a| a.is_of(nand));
    Some(found.map_or_else(Default::default, |(_, r)| {
        overlay(&r, image, nand);
        (r.files(), r.added)
    }))
}

/// A phone's die read whole, and the NAND beside it (empty for a phone that has none).
pub type MediaRead = (Vec<u8>, Vec<u8>);

/// A folder's kept die and journal as a reader of its committed state reads them ([`read_committed`]): the storage's
/// own reads (the web's OPFS or IndexedDB, a test's files).
pub trait FolderReads {
    /// The journal's files as they stand, in [`FILES`]' order (an empty one where there is none, or where they were being
    /// let go: [`part_let_go`]).
    ///
    /// # Errors
    /// The storage's. A file that is there and does not read may hold the newest record: never told as an empty one.
    fn journal(&self) -> impl Future<Output = Result<Vec<Vec<u8>>, String>>;
    /// The die and its NAND as they stand; `None` where there is no die, or one that is no memory without the NAND that is
    /// not there.
    ///
    /// # Errors
    /// The storage's.
    fn media(&self) -> impl Future<Output = Result<Option<MediaRead>, String>>;
}

/// How many times [`read_committed`] reads a die between two reads of its journal before it gives up, each time because
/// a record was committed between them (the phone keeps its state every few seconds).
pub const COMMITTED_TRIES: u32 = 5;

/// A folder's state as last committed ([`read_committed`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committed {
    /// Its die.
    pub die: Vec<u8>,
    /// The NAND beside it; empty for a phone that has none.
    pub nand: Vec<u8>,
    /// The files kept with it that are newer than the folder's own, or not there yet.
    pub with: Vec<With>,
    /// What the files that are added to may not have yet ([`Added::lay_on`]).
    pub added: Vec<Added>,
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
        let Some((mut die, mut nand)) = folder.media().await? else {
            return Ok(None);
        };
        let after = folder.journal().await?;
        let b: Vec<&[u8]> = before.iter().map(Vec::as_slice).collect();
        let a: Vec<&[u8]> = after.iter().map(Vec::as_slice).collect();
        if let Some((with, added)) = committed(&b, &mut die, &mut nand, &a) {
            return Ok(Some(Committed { die, nand, with, added }));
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

/// A die opened: the newest whole record of the `journal` files is written into `media` and flushed. Returns that
/// record's place and its files, or `None` when there was none. The caller writes the files, and empties the journal
/// after.
///
/// # Errors
/// The storage's: the die is then as it was, or part-way to the record's state, written again at the next opening.
pub fn recover<F: JournalFile>(media: Media<'_, F>, journal: &[&F]) -> Result<Option<Recovered>, String> {
    let lens = media.lens()?;
    let contents = journal.iter().map(|f| f.read_all()).collect::<Result<Vec<_>, _>>()?;
    let views: Vec<&[u8]> = contents.iter().map(Vec::as_slice).collect();
    let (mut unread, mut unknown) = (None, None);
    let found = newest(
        &views,
        &lens,
        |len| media.digest(len).map_err(|e| unread = Some(e)).ok(),
        |a| media.has(a).map_err(|e| unknown = Some(e)).unwrap_or(false),
    );
    if let Some(e) = unread.or(unknown) {
        return Err(e);
    }
    let Some((slot, r)) = found else {
        return Ok(None);
    };
    media.lay(r.blocks.iter().copied())?;
    // a file that is another now (the card taken out, or written anew since) is not what they were made for: each says
    // what lies before it, so none after it fits either
    for a in &r.added {
        media.add(a)?;
    }
    Ok(Some(Recovered {
        newest: (r.seq, slot),
        with: r.files(),
    }))
}

/// The journal's two files, by their places, in the order they are emptied once the folder holds their state: the one with
/// the newest record (`newest`) last. The older record left alone would be taken for the newest one, and its blocks
/// written over those of a later state. Where one is not emptied, those after it stay too.
#[must_use]
pub const fn let_go_order(newest: Option<usize>) -> [usize; 2] {
    match newest {
        Some(0) => [1, 0],
        _ => [0, 1],
    }
}

/// Whether a folder's journal was being let go when its page went away, by which of its two files are there. Both are made
/// before the first record, and one is gone alone only once the folder holds all their state: what the other still has is
/// nothing new, and may be the older record (ngfxe 0.4.6 and before removed them by their names' order alone).
#[must_use]
pub const fn part_let_go(there: [bool; 2]) -> bool {
    there[0] != there[1]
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
    /// The newest record's additions their files were not seen to take.
    unlaid: Vec<Added>,
    /// The newest record's files.
    with: Vec<With>,
    /// The file the newest record needs, on its way ([`Journal::commit_with`]).
    waits: Option<Added>,
}

/// `record` written whole into `file`, and flushed.
fn put<F: JournalFile>(file: &F, record: &[u8]) -> Result<(), String> {
    file.truncate(0)?;
    file.write_at(0, record)?;
    file.flush()
}

/// Why nothing is committed while a state waits for its file.
const WAITS: &str = "the state before it waits for a file that is being written";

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
            unlaid: Vec::new(),
            with: r.with,
            waits: None,
        }
    }

    /// The place of the record after the newest: its sequence number and its file.
    fn next(&self) -> (u64, usize) {
        self.newest.map_or((1, 0), |(s, f)| (s + 1, 1 - f))
    }

    /// A die about to be written whole over the folder's, with the files `with`: a record of them for that die alone
    /// (`image`, with the `nand` there already), made before it is there, so die and files change at one moment.
    ///
    /// # Errors
    /// The storage's: the folder holds the last state, whole.
    pub fn begin<F: JournalFile>(
        &mut self,
        journal: [&F; 2],
        (image, nand): (&[u8], &[u8]),
        with: Vec<With>,
    ) -> Result<(), String> {
        let (seq, slot) = self.next();
        let s = State {
            image,
            nand,
            block: 1,
            changed: &[],
            with: &with,
            added: &[],
        };
        let record = encode(seq, &s, Holds::ForDie(&digest_of(&[image, nand])));
        put(journal[slot], &record).inspect_err(|_| {
            let _ = journal[slot].truncate(0);
        })?;
        *self = Journal {
            newest: Some((seq, slot)),
            behind: Vec::new(),
            unlaid: Vec::new(),
            with,
            waits: None,
        };
        Ok(())
    }

    /// The blocks a record of `s` has: those that changed, and those the die is behind on. `Err`: a die with a NAND after it
    /// that is no whole number of blocks long.
    fn blocks_of(&self, s: &State<'_>) -> Result<Vec<usize>, String> {
        if !s.nand.is_empty() && !s.image.len().is_multiple_of(s.block) {
            return Err(String::from("the die is no whole number of blocks long"));
        }
        let mut blocks: Vec<usize> = s.changed.iter().chain(&self.behind).copied().collect();
        blocks.sort_unstable();
        blocks.dedup();
        Ok(blocks)
    }

    /// Commits the state `s`: its changed blocks, plus the blocks the die is behind on, and its files, recorded into the
    /// file not holding the newest record; then its blocks written into `media`.
    pub fn commit<F: JournalFile>(&mut self, media: Media<'_, F>, journal: [&F; 2], s: &State<'_>) -> Commit {
        if self.waits.is_some() {
            return Commit::NotKept(String::from(WAITS));
        }
        let blocks = match self.blocks_of(s) {
            Ok(b) => b,
            Err(e) => return Commit::NotKept(e),
        };
        let added: Vec<Added> = self.unlaid.iter().chain(s.added).cloned().collect();
        if blocks.is_empty() && added.is_empty() && self.with == s.with {
            return Commit::Kept;
        }
        let (seq, slot) = self.next();
        let record = encode(
            seq,
            &State {
                changed: &blocks,
                added: &added,
                ..*s
            },
            Holds::There,
        );
        if let Err(e) = put(journal[slot], &record) {
            return Commit::NotKept(e);
        }
        // the commit point
        self.newest = Some((seq, slot));
        self.with = s.with.to_vec();
        self.behind = blocks;
        self.unlaid = added;
        if let Err(e) = media.lay(self.behind.iter().map(|&i| s.at(i))) {
            return Commit::KeptBehind(e);
        }
        self.behind.clear();
        self.add(media)
    }

    /// What is to be added to the files that are added to, laid on them.
    fn add<F: JournalFile>(&mut self, media: Media<'_, F>) -> Commit {
        // one file's failure is not another's; what a failed one was to have after it stays too, untried: a write that
        // failed may have landed, and what is laid after it would be cut off as that one is written again
        let mut why = None;
        let mut failed: Vec<String> = Vec::new();
        self.unlaid.retain(|a| {
            if failed.contains(&a.path) {
                return true;
            }
            let left = match media.add(a) {
                Ok(true) => return false,
                Ok(false) => format!("{}: another file than it was", a.path),
                Err(e) => e,
            };
            why.get_or_insert(left);
            failed.push(a.path.clone());
            true
        });
        why.map_or(Commit::Kept, Commit::KeptBehind)
    }

    /// Commits the state `s` to hold with the file `needs` ([`Added::needed`]), which the caller writes whole over the one
    /// there next, at once: the state is the folder's from that moment on, and until then, or if the file never comes, the
    /// last one is. Nothing of it is laid, and nothing more is committed, before [`Journal::arrived`].
    ///
    /// # Errors
    /// The state is not kept (why): the folder holds the last one, and the file is not to be written.
    pub fn commit_with<F: JournalFile>(&mut self, needs: Added, journal: [&F; 2], s: &State<'_>) -> Result<(), String> {
        if self.waits.is_some() {
            return Err(String::from(WAITS));
        }
        let blocks = self.blocks_of(s)?;
        // the file has all that was to be added to the one before it
        let others = self.unlaid.iter().filter(|a| a.path != needs.path);
        let added: Vec<Added> = others.chain(s.added).cloned().collect();
        let (seq, slot) = self.next();
        let now = State {
            changed: &blocks,
            added: &added,
            ..*s
        };
        put(journal[slot], &encode(seq, &now, Holds::With(&needs)))?;
        *self = Journal {
            newest: Some((seq, slot)),
            behind: blocks,
            unlaid: added,
            with: s.with.to_vec(),
            waits: Some(needs),
        };
        Ok(())
    }

    /// The file the last commit needs ([`Journal::commit_with`]), by its path in the phone's folder, until it is known to
    /// be there.
    #[must_use]
    pub fn waits_for(&self) -> Option<&str> {
        self.waits.as_ref().map(|a| a.path.as_str())
    }

    /// The writing of that file is over, and `media` has it open: what its state has is laid, as the record has it, since
    /// the phone may have gone on.
    ///
    /// # Errors
    /// The file did not come, or it is not known: the folder holds the state before, or this one, as an opening finds
    /// ([`recover`]). This journal is through: nothing more may be committed with it.
    pub fn arrived<F: JournalFile>(&mut self, media: Media<'_, F>, journal: [&F; 2]) -> Result<Commit, String> {
        let (Some(needs), Some((_, slot))) = (&self.waits, self.newest) else {
            return Ok(Commit::Kept);
        };
        if !media.has(needs)? {
            return Err(format!("{}: not the file that was written", needs.path));
        }
        self.waits = None;
        let laid = journal[slot].read_all().and_then(|b| match parse(&b) {
            Some(r) => media.lay(r.blocks.iter().copied()),
            None => Err(String::from("the journal's record does not read back")),
        });
        if let Err(e) = laid {
            return Ok(Commit::KeptBehind(e));
        }
        self.behind.clear();
        Ok(self.add(media))
    }

    /// The files of the state last committed, for the folder once the phone closes.
    #[must_use]
    pub fn with(&self) -> &[With] {
        &self.with
    }

    /// The order this journal's files are emptied in ([`let_go_order`]).
    #[must_use]
    pub fn let_go_order(&self) -> [usize; 2] {
        let_go_order(self.newest.map(|(_, slot)| slot))
    }

    /// Whether the die, or a file that is added to, is behind the newest record, or that waits for its file (the journal
    /// files then hold state they lack, which an opening writes).
    #[must_use]
    pub fn behind(&self) -> bool {
        self.waits.is_some() || !self.behind.is_empty() || !self.unlaid.is_empty()
    }

    /// Whether the file `path` of the phone's folder is, one that is added to.
    #[must_use]
    pub fn end_behind(&self, path: &str) -> bool {
        self.unlaid.iter().any(|a| a.path == path)
    }

    /// The file `path` is written whole: nothing is left to add to it.
    pub fn end_anew(&mut self, path: &str) {
        self.unlaid.retain(|a| a.path != path);
    }
}

#[cfg(test)]
mod tests;
