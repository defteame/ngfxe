// SPDX-License-Identifier: MPL-2.0

//! The reader: the end record found, the central directory walked an entry at a time under the caller's [`Rules`],
//! and an entry's bytes read through its local header (APPNOTE §4.3.16, §4.3.12, §4.3.7).
//!
//! Every read refuses: no end record; a directory entry that is not where the one before it ends, or is cut
//! short; an encrypted entry; an entry whose sizes carry ZIP64's mark; a method other than stored (0) and deflated
//! (8); an entry above the [`Limits`]; a local header that is missing or cut short; an entry's data outside the file;
//! a deflated entry that does not inflate, or inflates to another size; bytes whose CRC-32 is not the entry's.
//!
//! [`Form::Exact`] also refuses, as a JAR loader does: an end record whose comment does not end the file;
//! an archive over several disks, or whose end record carries ZIP64's marks; a central directory that is not where
//! the end record says, or does not end where its size says; an entry whose local header's offset carries ZIP64's
//! mark; a stored entry whose two sizes differ. It checks an entry's method in the directory, before any data is
//! read; [`Form::Loose`] checks it when the entry is read.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use miniz_oxide::inflate::TINFLStatus;
use ngfxe_bytes::endian::{le_u16, le_u32};

/// A local header's signature (§4.3.7).
pub(crate) const LOCAL: u32 = 0x0403_4B50;
/// A central directory entry's signature (§4.3.12).
pub(crate) const CENTRAL: u32 = 0x0201_4B50;
/// The end record's signature (§4.3.16).
pub(crate) const END: u32 = 0x0605_4B50;

/// The end record's fixed part, before its comment.
const END_LEN: usize = 22;
/// A directory entry's fixed part, before its name, extra field and comment.
const CENTRAL_LEN: usize = 46;
/// A local header's fixed part, before its name and extra field.
const LOCAL_LEN: usize = 30;
/// The longest comment an end record carries.
const COMMENT_MAX: usize = 0xFFFF;
/// The general-purpose flag's bit 0: the entry is encrypted (§4.4.4).
const ENCRYPTED: u16 = 1;

/// The bounds a read keeps to, each held against the directory's declared sizes before anything is allocated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    /// The most entries.
    pub entries: usize,
    /// The largest declared uncompressed size of one entry.
    pub entry: u32,
    /// The largest sum of declared uncompressed sizes.
    pub total: u64,
    /// The largest uncompressed : compressed ratio of a deflated entry.
    pub ratio: u32,
}

impl Limits {
    /// Bounded by the sum of the declared sizes alone: every entry count, size and ratio the format holds is taken.
    #[must_use]
    pub const fn total(total: u64) -> Limits {
        Limits {
            entries: usize::MAX,
            entry: u32::MAX,
            total,
            ratio: u32::MAX,
        }
    }
}

/// How the entries' names are read.
#[derive(Clone, Copy, Debug)]
pub enum Names {
    /// UTF-8, each name once and a safe relative path: not empty, not absolute (`/…`), no backslash, no drive letter,
    /// no control character, no `..` segment. A folder (a name ending `/`) is listed as an entry.
    Strict,
    /// Decoded lossily (a sequence not UTF-8 read as U+FFFD); a folder (a name ending `/` or `\`) left out of the
    /// directory, unchecked; every other name taken through the caller's rule: the name as the caller keeps it, or
    /// `None` to refuse it ([`Error::BadName`], with the name as decoded).
    Lossy(fn(&str) -> Option<String>),
}

/// How much of the archive's structure is held to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    /// The end record ends the file (its comment the file's last bytes), on one disk and with no ZIP64 mark; the
    /// directory where the end record says and of the size it says; no entry's local header at ZIP64's mark, a stored
    /// entry's two sizes equal; the methods checked in the directory.
    Exact,
    /// The last end record found in the file's last 64 KiB and 22 bytes taken as it is: its count of entries and the
    /// directory's offset, nothing else of it read; a method checked when its entry is read.
    Loose,
}

/// A caller's read: its limits, its names, its form.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// The bounds kept to.
    pub limits: Limits,
    /// How the names are read.
    pub names: Names,
    /// How much of the structure is held to.
    pub form: Form,
}

/// One entry of the central directory.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    /// Its name, as the [`Names`] read it (`/`-separated; a folder's ends in `/`).
    pub name: String,
    /// Its compression method (0 stored, 8 deflated).
    pub method: u16,
    /// Its CRC-32.
    pub crc32: u32,
    /// Its compressed size.
    pub compressed: u32,
    /// Its uncompressed size.
    pub size: u32,
    /// Where its local header is.
    pub local: u32,
}

impl Entry {
    /// Whether it is a folder.
    #[must_use]
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

/// Why an archive was refused. Its words suit any archive; a caller may word it its own way.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Error {
    /// No end record ([`Form::Exact`]: none whose comment ends the file).
    NoEnd,
    /// The end record is cut short.
    ShortEnd,
    /// The archive spans disks.
    Disks,
    /// The end record carries ZIP64's marks.
    Zip64End,
    /// More entries than the limit.
    TooManyEntries(usize),
    /// The central directory is not where the end record says.
    Misplaced,
    /// The central directory does not end where its size says.
    DirectorySize,
    /// No directory entry's signature where the next entry should begin.
    EntrySignature,
    /// A directory entry is cut short.
    ShortEntry,
    /// A directory entry's name runs past the file.
    ShortName,
    /// An entry's name is refused by the [`Names`] (as decoded).
    BadName(String),
    /// Two entries have one name ([`Names::Strict`]).
    Duplicate(String),
    /// An entry is encrypted.
    Encrypted(String),
    /// An entry's method is neither stored nor deflated.
    Method(String, u16),
    /// An entry's sizes (or, [`Form::Exact`], its local header's offset) carry ZIP64's mark.
    Zip64(String),
    /// An entry's declared size is above [`Limits::entry`].
    EntrySize(String),
    /// A deflated entry expands above [`Limits::ratio`].
    Ratio(String),
    /// The declared sizes, up to this entry, sum above [`Limits::total`].
    Total(String),
    /// A stored entry's two sizes differ ([`Form::Exact`]).
    StoredSizes(String),
    /// No local header where an entry's says it is.
    LocalSignature,
    /// A local header is cut short.
    ShortLocal,
    /// An entry's data runs past the file.
    PastEnd,
    /// A deflated entry does not inflate: the inflater's status.
    Inflate(String, TINFLStatus),
    /// An entry's bytes, stored or inflated, are not its declared size.
    Size(String),
    /// An entry's CRC-32 is not its bytes'.
    Crc(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bad = |f: &mut fmt::Formatter<'_>, what: &str| write!(f, "not a readable zip archive: {what}");
        match self {
            Error::NoEnd => bad(f, "no end record"),
            Error::ShortEnd => bad(f, "a short end record"),
            Error::Disks => bad(f, "an archive over several disks"),
            Error::Zip64End => bad(f, "a ZIP64 archive"),
            Error::TooManyEntries(n) => write!(f, "not a readable zip archive: {n} entries, more than its limit"),
            Error::Misplaced => bad(f, "the central directory is not where the end record says"),
            Error::DirectorySize => bad(f, "the central directory does not end where its size says"),
            Error::EntrySignature => bad(f, "a broken central directory"),
            Error::ShortEntry => bad(f, "a short directory entry"),
            Error::ShortName => bad(f, "a short name"),
            Error::BadName(n) => write!(f, "{n}: not a safe relative path"),
            Error::Duplicate(n) => write!(f, "{n}: duplicate member"),
            Error::Encrypted(n) => write!(f, "{n} is encrypted"),
            Error::Method(n, m) => write!(f, "{n} is compressed by method {m}: stored and deflated members only"),
            Error::Zip64(n) => write!(f, "{n} is a ZIP64 member: past 4 GiB"),
            Error::EntrySize(n) => write!(f, "{n} is larger than a member may be"),
            Error::Ratio(n) => write!(f, "{n}: compression ratio over the limit"),
            Error::Total(_) => f.write_str("the archive's files exceed the total size allowed"),
            Error::StoredSizes(n) => write!(f, "not a readable zip archive: {n} is stored with two sizes"),
            Error::LocalSignature => bad(f, "a member's local header is missing"),
            Error::ShortLocal => bad(f, "a short local header"),
            Error::PastEnd => bad(f, "a member runs past the end"),
            Error::Inflate(n, status) => write!(f, "{n} does not inflate: {status:?}"),
            Error::Size(n) | Error::Crc(n) => {
                write!(
                    f,
                    "{n} is damaged: its size or CRC-32 is not the archive's record of it"
                )
            }
        }
    }
}

impl core::error::Error for Error {}

/// An archive's central directory, read and checked on a caller's [`Rules`]; its entries' bytes read on demand.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Zip<'a> {
    data: &'a [u8],
    entries: Vec<Entry>,
    limits: Limits,
}

impl<'a> Zip<'a> {
    /// Reads `data`'s central directory and checks every entry.
    ///
    /// # Errors
    /// An [`Error`] for the first thing refused.
    pub fn read(data: &'a [u8], rules: &Rules) -> Result<Zip<'a>, Error> {
        let mut walk = Walk::open(data, rules)?;
        let mut entries = Vec::with_capacity(walk.left);
        while let Some(e) = walk.next()? {
            entries.push(e);
        }
        walk.close()?;
        Ok(Zip {
            data,
            entries,
            limits: rules.limits,
        })
    }

    /// The entries, in the central directory's order.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entry named `name`.
    #[must_use]
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// The entry's bytes: stored or inflated, exactly its declared size, its CRC-32 checked.
    ///
    /// # Errors
    /// An [`Error`]: its local header or data outside the archive, another method, a bad inflation, a size or CRC-32
    /// that is not the entry's.
    pub fn read_entry(&self, e: &Entry) -> Result<Vec<u8>, Error> {
        member(self.data, e, &self.limits)
    }
}

/// The files of an archive read whole on a caller's [`Rules`]: each one's name and bytes, in the directory's order,
/// folders left out. Each entry's bytes are read as soon as its directory entry is checked, so the first fault met in
/// that order is the one refused.
///
/// # Errors
/// An [`Error`] for the first thing refused.
pub fn members(data: &[u8], rules: &Rules) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let mut walk = Walk::open(data, rules)?;
    let mut out = Vec::new();
    while let Some(e) = walk.next()? {
        if e.is_dir() {
            continue;
        }
        let bytes = member(data, &e, &rules.limits)?;
        out.push((e.name, bytes));
    }
    walk.close()?;
    Ok(out)
}

/// A 32-bit field as an offset or a length: the whole of it on every target ngfxe builds for.
fn us(v: u32) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

/// `at + by`, `None` past `usize`.
fn plus(at: usize, by: usize) -> Option<usize> {
    at.checked_add(by)
}

/// The central directory, an entry at a time.
struct Walk<'a> {
    data: &'a [u8],
    rules: &'a Rules,
    /// Where the next entry begins.
    at: usize,
    /// The entries not yet walked.
    left: usize,
    /// Where the directory must end ([`Form::Exact`]).
    end: Option<usize>,
    /// The names met ([`Names::Strict`]).
    seen: BTreeSet<String>,
    /// The declared sizes so far.
    sum: u64,
}

impl<'a> Walk<'a> {
    /// The end record read: the directory's first entry, its count.
    fn open(data: &'a [u8], rules: &'a Rules) -> Result<Walk<'a>, Error> {
        let lowest = data.len().saturating_sub(END_LEN + COMMENT_MAX);
        let (at, left, end) = match rules.form {
            Form::Exact => {
                let last = data.len().checked_sub(END_LEN).ok_or(Error::NoEnd)?;
                let e = (lowest..=last)
                    .rev()
                    .find(|&i| {
                        le_u32(data, i) == Some(END)
                            && plus(i, 20)
                                .and_then(|c| le_u16(data, c))
                                .and_then(|c| plus(i, END_LEN)?.checked_add(usize::from(c)))
                                == Some(data.len())
                    })
                    .ok_or(Error::NoEnd)?;
                let f16 = |o| plus(e, o).and_then(|i| le_u16(data, i)).ok_or(Error::ShortEnd);
                let f32 = |o| plus(e, o).and_then(|i| le_u32(data, i)).ok_or(Error::ShortEnd);
                let (disk, cd_disk, here, total) = (f16(4)?, f16(6)?, f16(8)?, f16(10)?);
                let (cd_size, cd_off) = (f32(12)?, f32(16)?);
                if disk != 0 || cd_disk != 0 || here != total {
                    return Err(Error::Disks);
                }
                if total == u16::MAX || cd_size == u32::MAX || cd_off == u32::MAX {
                    return Err(Error::Zip64End);
                }
                let n = usize::from(total);
                if n > rules.limits.entries {
                    return Err(Error::TooManyEntries(n));
                }
                let (cd_off, cd_size) = (us(cd_off), us(cd_size));
                let cd_end = plus(cd_off, cd_size).filter(|&end| end <= e).ok_or(Error::Misplaced)?;
                (cd_off, n, Some(cd_end))
            }
            Form::Loose => {
                let e = (lowest..=data.len().saturating_sub(END_LEN))
                    .rev()
                    .find(|&i| le_u32(data, i) == Some(END))
                    .ok_or(Error::NoEnd)?;
                let n = usize::from(plus(e, 10).and_then(|i| le_u16(data, i)).ok_or(Error::ShortEnd)?);
                let cd_off = us(plus(e, 16).and_then(|i| le_u32(data, i)).ok_or(Error::ShortEnd)?);
                if n > rules.limits.entries {
                    return Err(Error::TooManyEntries(n));
                }
                (cd_off, n, None)
            }
        };
        Ok(Walk {
            data,
            rules,
            at,
            left,
            end,
            seen: BTreeSet::new(),
            sum: 0,
        })
    }

    /// The next entry checked, or `None` past the last; a folder the [`Names`] leave out is passed over.
    fn next(&mut self) -> Result<Option<Entry>, Error> {
        let (data, exact) = (self.data, self.rules.form == Form::Exact);
        loop {
            let Some(left) = self.left.checked_sub(1) else {
                return Ok(None);
            };
            self.left = left;
            let p = self.at;
            if le_u32(data, p) != Some(CENTRAL) {
                return Err(Error::EntrySignature);
            }
            let f16 = |o| plus(p, o).and_then(|i| le_u16(data, i)).ok_or(Error::ShortEntry);
            let f32 = |o| plus(p, o).and_then(|i| le_u32(data, i)).ok_or(Error::ShortEntry);
            let flags = f16(8)?;
            let method = f16(10)?;
            let crc32 = f32(16)?;
            let compressed = f32(20)?;
            let size = f32(24)?;
            let name_len = usize::from(f16(28)?);
            let extra = usize::from(f16(30)?);
            let comment = usize::from(f16(32)?);
            let local = f32(42)?;
            let from = plus(p, CENTRAL_LEN).ok_or(Error::ShortName)?;
            let name_bytes = plus(from, name_len)
                .and_then(|to| data.get(from..to))
                .ok_or(Error::ShortName)?;
            self.at = from
                .saturating_add(name_len)
                .saturating_add(extra)
                .saturating_add(comment);
            let name = match self.rules.names {
                Names::Strict => {
                    let Ok(name) = core::str::from_utf8(name_bytes) else {
                        // CP437 names: bytes above 0x7F are refused rather than guessed
                        return Err(Error::BadName(String::from_utf8_lossy(name_bytes).into_owned()));
                    };
                    if !safe_name(name) {
                        return Err(Error::BadName(name.to_owned()));
                    }
                    if !self.seen.insert(name.to_owned()) {
                        return Err(Error::Duplicate(name.to_owned()));
                    }
                    name.to_owned()
                }
                Names::Lossy(rule) => {
                    let raw = String::from_utf8_lossy(name_bytes);
                    if raw.ends_with('/') || raw.ends_with('\\') {
                        continue;
                    }
                    rule(&raw).ok_or_else(|| Error::BadName(raw.into_owned()))?
                }
            };
            if flags & ENCRYPTED != 0 {
                return Err(Error::Encrypted(name));
            }
            if exact && method != 0 && method != 8 {
                return Err(Error::Method(name, method));
            }
            if compressed == u32::MAX || size == u32::MAX || (exact && local == u32::MAX) {
                return Err(Error::Zip64(name));
            }
            let limits = &self.rules.limits;
            if size > limits.entry {
                return Err(Error::EntrySize(name));
            }
            if exact && method == 0 && size != compressed {
                return Err(Error::StoredSizes(name));
            }
            if method == 8 && u64::from(size) > u64::from(compressed.max(1)).saturating_mul(u64::from(limits.ratio)) {
                return Err(Error::Ratio(name));
            }
            self.sum = self.sum.saturating_add(u64::from(size));
            if self.sum > limits.total {
                return Err(Error::Total(name));
            }
            return Ok(Some(Entry {
                name,
                method,
                crc32,
                compressed,
                size,
                local,
            }));
        }
    }

    /// The walk's end: [`Form::Exact`]'s directory ends where its size says.
    fn close(self) -> Result<(), Error> {
        match self.end {
            Some(end) if end != self.at => Err(Error::DirectorySize),
            _ => Ok(()),
        }
    }
}

/// An entry's bytes, through its local header: stored or inflated (the output bounded by its declared size and the
/// limit of one entry), exactly its declared size, its CRC-32 checked.
fn member(data: &[u8], e: &Entry, limits: &Limits) -> Result<Vec<u8>, Error> {
    let l = us(e.local);
    if le_u32(data, l) != Some(LOCAL) {
        return Err(Error::LocalSignature);
    }
    let f16 = |o| plus(l, o).and_then(|i| le_u16(data, i)).ok_or(Error::ShortLocal);
    let name_len = usize::from(f16(26)?);
    let extra = usize::from(f16(28)?);
    let raw = plus(l, LOCAL_LEN)
        .and_then(|s| plus(s, name_len))
        .and_then(|s| plus(s, extra))
        .and_then(|start| data.get(start..plus(start, us(e.compressed))?))
        .ok_or(Error::PastEnd)?;
    let bytes = match e.method {
        0 => raw.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, us(e.size).min(us(limits.entry)))
            .map_err(|x| Error::Inflate(e.name.clone(), x.status))?,
        m => return Err(Error::Method(e.name.clone(), m)),
    };
    if bytes.len() != us(e.size) {
        return Err(Error::Size(e.name.clone()));
    }
    if ngfxe_digest::crc32(&bytes) != e.crc32 {
        return Err(Error::Crc(e.name.clone()));
    }
    Ok(bytes)
}

/// Whether `name` is a safe relative path ([`Names::Strict`]).
fn safe_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') {
        return false;
    }
    if name.as_bytes().get(1) == Some(&b':') {
        return false; // a drive letter
    }
    if name.chars().any(char::is_control) {
        return false;
    }
    !name.split('/').any(|seg| seg == "..")
}
