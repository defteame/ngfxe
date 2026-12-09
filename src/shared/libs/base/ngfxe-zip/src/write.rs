// SPDX-License-Identifier: MPL-2.0

//! The writer: each member's local header and data (APPNOTE §4.3.7), then the central directory (§4.3.12) and the end
//! record (§4.3.16); version 2.0 needed and made by (MS-DOS attributes), no extra field, no comment, no ZIP64 (a file
//! or an archive that would need it is refused). The same files, options and stamps always write the same bytes.
//!
//! [`Writer`] holds the archive; [`StreamWriter`] gives its pieces as they come, for a caller that writes or sends them on
//! and never holds more than a file.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::read::{CENTRAL, END, LOCAL};

/// The general-purpose flag's bit 11: the names are UTF-8 (§4.4.4).
const UTF8: u16 = 1 << 11;
/// The general-purpose flag's bit 3: the CRC-32 and the sizes follow the data (§4.4.4).
const FOLLOWS: u16 = 1 << 3;
/// Version 2.0 (§4.4.2, §4.4.3): deflate, MS-DOS attributes.
const VERSION: u16 = 20;
/// A data descriptor's signature (§4.3.9).
const DESCRIPTOR: u32 = 0x0807_4B50;

/// How each member is kept.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    /// Stored (method 0).
    Stored,
    /// Deflated at level 9 (method 8) when that is smaller than the file, else stored.
    DeflateIfSmaller,
}

/// An archive's options, as [`write`](fn@write) takes them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options {
    /// How each member is kept.
    pub method: Method,
    /// Whether the names are flagged UTF-8.
    pub utf8: bool,
}

/// An MS-DOS time and date, as a member is stamped with them (§4.4.6: two-second steps, from 1980).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DosTime {
    /// The time: hour, minute and two-second count (5, 6 and 5 bits).
    pub time: u16,
    /// The date: years since 1980, month and day (7, 4 and 5 bits).
    pub date: u16,
}

impl DosTime {
    /// 1980-01-01 00:00, the earliest MS-DOS time: day 1, month 1, year 0.
    pub const EARLIEST: DosTime = DosTime {
        time: 0,
        date: (1 << 5) | 1,
    };
}

/// Why an archive could not be written.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum WriteError {
    /// More than 65,535 files.
    TooManyFiles,
    /// A file past 4 GiB.
    FileTooLarge(String),
    /// A name past 65,535 bytes.
    NameTooLong(String),
    /// The archive passed 4 GiB.
    ArchiveTooLarge,
    /// The central directory passed 4 GiB.
    DirectoryTooLarge,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::TooManyFiles => f.write_str("more than 65,535 files"),
            WriteError::FileTooLarge(n) => write!(f, "{n}: past 4 GiB"),
            WriteError::NameTooLong(n) => write!(f, "{n}: its name is too long"),
            WriteError::ArchiveTooLarge => f.write_str("the archive passed 4 GiB"),
            WriteError::DirectoryTooLarge => f.write_str("the directory passed 4 GiB"),
        }
    }
}

impl core::error::Error for WriteError {}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// A member's fields, as its local header and its directory entry both give them.
struct Fields<'n> {
    name: &'n str,
    flags: u16,
    method: u16,
    at: DosTime,
    crc: u32,
    compressed: u32,
    size: u32,
}

impl Fields<'_> {
    /// The fields both headers hold, from the version needed to the name's length.
    fn put(&self, out: &mut Vec<u8>, name_len: u16) {
        put16(out, VERSION); // needed
        put16(out, self.flags);
        put16(out, self.method);
        put16(out, self.at.time);
        put16(out, self.at.date);
        put32(out, self.crc);
        put32(out, self.compressed);
        put32(out, self.size);
        put16(out, name_len);
    }

    /// The local header (§4.3.7), up to the data.
    fn local(&self, out: &mut Vec<u8>, name_len: u16) {
        put32(out, LOCAL);
        self.put(out, name_len);
        put16(out, 0); // extra
        out.extend_from_slice(self.name.as_bytes());
    }
}

/// The central directory being collected.
#[derive(Debug)]
struct Directory {
    entries: Vec<u8>,
    count: u16,
    flags: u16,
}

/// Where the next member goes: its offset, its name's length, and the directory's count with it.
struct Place {
    offset: u32,
    name_len: u16,
    count: u16,
}

impl Directory {
    const fn new(utf8: bool) -> Directory {
        Directory {
            entries: Vec::new(),
            count: 0,
            flags: if utf8 { UTF8 } else { 0 },
        }
    }

    /// The place of a member `name` at `offset`, nothing added yet.
    fn place(&self, name: &str, offset: u64) -> Result<Place, WriteError> {
        Ok(Place {
            name_len: u16::try_from(name.len()).map_err(|_| WriteError::NameTooLong(name.to_owned()))?,
            offset: u32::try_from(offset).map_err(|_| WriteError::ArchiveTooLarge)?,
            count: self.count.checked_add(1).ok_or(WriteError::TooManyFiles)?,
        })
    }

    /// The member's entry (§4.3.12).
    fn add(&mut self, f: &Fields<'_>, at: &Place) {
        self.count = at.count;
        let c = &mut self.entries;
        put32(c, CENTRAL);
        put16(c, VERSION); // made by: MS-DOS attributes
        f.put(c, at.name_len);
        put16(c, 0); // extra
        put16(c, 0); // comment
        put16(c, 0); // disk
        put16(c, 0); // internal attributes
        put32(c, 0); // external attributes
        put32(c, at.offset);
        c.extend_from_slice(f.name.as_bytes());
    }

    /// The directory and the end record (§4.3.16), for an archive whose members end at `at`.
    fn finish(mut self, at: u64) -> Result<Vec<u8>, WriteError> {
        let at = u32::try_from(at).map_err(|_| WriteError::ArchiveTooLarge)?;
        let size = u32::try_from(self.entries.len()).map_err(|_| WriteError::DirectoryTooLarge)?;
        let out = &mut self.entries;
        put32(out, END);
        put16(out, 0); // this disk
        put16(out, 0); // the directory's disk
        put16(out, self.count);
        put16(out, self.count);
        put32(out, size);
        put32(out, at);
        put16(out, 0); // comment
        Ok(self.entries)
    }
}

/// An archive being written, a member at a time. Each member's method is its call's ([`Writer::add`] stores,
/// [`Writer::add_smallest`] deflates when that is smaller), so a writer that only stores links no deflater.
#[derive(Debug)]
pub struct Writer {
    out: Vec<u8>,
    directory: Directory,
}

impl Writer {
    /// An empty archive, its names flagged UTF-8 when `utf8`.
    #[must_use]
    pub fn new(utf8: bool) -> Writer {
        Writer {
            out: Vec::new(),
            directory: Directory::new(utf8),
        }
    }

    /// Adds a file, stored: its name in the archive (`/`-separated) and its bytes, stamped `at`.
    ///
    /// # Errors
    /// A file or an archive past 4 GiB, a name past 65,535 bytes, more than 65,535 files; nothing is added then.
    pub fn add(&mut self, name: &str, bytes: &[u8], at: DosTime) -> Result<(), WriteError> {
        self.member(name, bytes, at, |_| None)
    }

    /// Adds a file deflated at level 9 when that is smaller than the file, else stored, as [`Writer::add`] does.
    ///
    /// # Errors
    /// As [`Writer::add`]'s.
    pub fn add_smallest(&mut self, name: &str, bytes: &[u8], at: DosTime) -> Result<(), WriteError> {
        self.member(name, bytes, at, |b| Some(miniz_oxide::deflate::compress_to_vec(b, 9)))
    }

    /// A member written: its checks first, then `deflate`'s bytes when they are smaller than the file's.
    fn member(
        &mut self,
        name: &str,
        bytes: &[u8],
        at: DosTime,
        deflate: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
    ) -> Result<(), WriteError> {
        let too_large = || WriteError::FileTooLarge(name.to_owned());
        let size = u32::try_from(bytes.len()).map_err(|_| too_large())?;
        let place = self.directory.place(name, self.out.len() as u64)?;
        let crc = ngfxe_digest::crc32(bytes);
        let deflated = deflate(bytes);
        let (method, data): (u16, &[u8]) = match &deflated {
            Some(d) if d.len() < bytes.len() => (8, d),
            _ => (0, bytes),
        };
        let fields = Fields {
            name,
            flags: self.directory.flags,
            method,
            at,
            crc,
            compressed: u32::try_from(data.len()).map_err(|_| too_large())?,
            size,
        };
        fields.local(&mut self.out, place.name_len);
        self.out.extend_from_slice(data);
        self.directory.add(&fields, &place);
        Ok(())
    }

    /// The archive's bytes: the members, the central directory, the end record.
    ///
    /// # Errors
    /// An archive or a directory past 4 GiB.
    pub fn finish(mut self) -> Result<Vec<u8>, WriteError> {
        let mut rest = self.directory.finish(self.out.len() as u64)?;
        self.out.append(&mut rest);
        Ok(self.out)
    }
}

/// An archive of stored files given out as it is made: every call returns the bytes that come next, which the caller
/// writes or sends on before the next call. A file held whole is [`StreamWriter::file`]: the archive is then the one
/// [`Writer`] makes, byte for byte. A file that comes in parts is [`StreamWriter::begin`]: its CRC-32 and size follow its
/// data.
#[derive(Debug)]
pub struct StreamWriter {
    directory: Directory,
    /// The bytes given out so far, the files' own among them.
    given: u64,
}

impl StreamWriter {
    /// An empty archive, its names flagged UTF-8 when `utf8`.
    #[must_use]
    pub fn new(utf8: bool) -> StreamWriter {
        StreamWriter {
            directory: Directory::new(utf8),
            given: 0,
        }
    }

    /// The header of a file held whole: its name in the archive and its bytes, stamped `at`. The caller gives out the
    /// header, then `bytes`.
    ///
    /// # Errors
    /// As [`Writer::add`]'s; nothing is added then.
    pub fn file(&mut self, name: &str, bytes: &[u8], at: DosTime) -> Result<Vec<u8>, WriteError> {
        let size = u32::try_from(bytes.len()).map_err(|_| WriteError::FileTooLarge(name.to_owned()))?;
        let place = self.directory.place(name, self.given)?;
        let fields = Fields {
            name,
            flags: self.directory.flags,
            method: 0,
            at,
            crc: ngfxe_digest::crc32(bytes),
            compressed: size,
            size,
        };
        let mut header = Vec::new();
        fields.local(&mut header, place.name_len);
        self.directory.add(&fields, &place);
        self.give(header.len());
        self.give(bytes.len());
        Ok(header)
    }

    /// Begins a file that comes in parts, stamped `at`. Every part goes through [`Part::add`], and [`Part::end`] ends the
    /// file; a file given up is an archive given up.
    ///
    /// # Errors
    /// An archive past 4 GiB, a name past 65,535 bytes, more than 65,535 files; nothing is added then.
    pub fn begin<'w>(&'w mut self, name: &'w str, at: DosTime) -> Result<Part<'w>, WriteError> {
        let place = self.directory.place(name, self.given)?;
        let fields = Fields {
            name,
            flags: self.directory.flags | FOLLOWS,
            method: 0,
            at,
            crc: 0,
            compressed: 0,
            size: 0,
        };
        let mut header = Vec::new();
        fields.local(&mut header, place.name_len);
        self.give(header.len());
        Ok(Part {
            to: self,
            fields,
            place,
            header,
            crc: ngfxe_digest::Crc32::new(),
            size: 0,
        })
    }

    /// The archive's last bytes: the central directory and the end record.
    ///
    /// # Errors
    /// An archive or a directory past 4 GiB.
    pub fn finish(self) -> Result<Vec<u8>, WriteError> {
        self.directory.finish(self.given)
    }

    fn give(&mut self, n: usize) {
        self.given = self.given.saturating_add(n as u64);
    }
}

/// A file that comes in parts, in a [`StreamWriter`]'s archive.
pub struct Part<'w> {
    to: &'w mut StreamWriter,
    fields: Fields<'w>,
    place: Place,
    header: Vec<u8>,
    crc: ngfxe_digest::Crc32,
    size: u32,
}

impl Part<'_> {
    /// The file's header, which the caller gives out before the first part.
    #[must_use]
    pub fn header(&self) -> &[u8] {
        &self.header
    }

    /// Counts the file's next bytes, which the caller gives out.
    ///
    /// # Errors
    /// [`WriteError::FileTooLarge`] past 4 GiB.
    pub fn add(&mut self, part: &[u8]) -> Result<(), WriteError> {
        self.size = u32::try_from(part.len())
            .ok()
            .and_then(|n| self.size.checked_add(n))
            .ok_or_else(|| WriteError::FileTooLarge(self.fields.name.to_owned()))?;
        self.crc.update(part);
        self.to.give(part.len());
        Ok(())
    }

    /// Ends the file: its data descriptor (§4.3.9), which the caller gives out after the last part.
    #[must_use]
    pub fn end(mut self) -> Vec<u8> {
        self.fields.crc = self.crc.finalize();
        self.fields.compressed = self.size;
        self.fields.size = self.size;
        let mut out = Vec::new();
        put32(&mut out, DESCRIPTOR);
        put32(&mut out, self.fields.crc);
        put32(&mut out, self.fields.compressed);
        put32(&mut out, self.fields.size);
        self.to.directory.add(&self.fields, &self.place);
        self.to.give(out.len());
        out
    }
}

/// An archive of `files` (name, bytes), in their order, every member stamped `at`.
///
/// # Errors
/// More than 65,535 files (before any is written), then [`Writer::add`]'s and [`Writer::finish`]'s.
pub fn write(files: &[(&str, &[u8])], options: Options, at: DosTime) -> Result<Vec<u8>, WriteError> {
    if u16::try_from(files.len()).is_err() {
        return Err(WriteError::TooManyFiles);
    }
    let mut w = Writer::new(options.utf8);
    for (name, bytes) in files {
        match options.method {
            Method::Stored => w.add(name, bytes, at)?,
            Method::DeflateIfSmaller => w.add_smallest(name, bytes, at)?,
        }
    }
    w.finish()
}
