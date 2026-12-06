// SPDX-License-Identifier: MPL-2.0

//! The writer: each member's local header and data (APPNOTE §4.3.7), then the central directory (§4.3.12) and the end
//! record (§4.3.16); version 2.0 needed and made by (MS-DOS attributes), no extra field, no comment, no ZIP64 (a file
//! or an archive that would need it is refused). The same files, options and stamps always write the same bytes.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::read::{CENTRAL, END, LOCAL};

/// The general-purpose flag's bit 11: the names are UTF-8 (§4.4.4).
const UTF8: u16 = 1 << 11;
/// Version 2.0 (§4.4.2, §4.4.3): deflate, MS-DOS attributes.
const VERSION: u16 = 20;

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

/// An archive being written, a member at a time. Each member's method is its call's ([`Writer::add`] stores,
/// [`Writer::add_smallest`] deflates when that is smaller), so a writer that only stores links no deflater.
#[derive(Debug)]
pub struct Writer {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u16,
    flags: u16,
}

impl Writer {
    /// An empty archive, its names flagged UTF-8 when `utf8`.
    #[must_use]
    pub fn new(utf8: bool) -> Writer {
        Writer {
            out: Vec::new(),
            central: Vec::new(),
            count: 0,
            flags: if utf8 { UTF8 } else { 0 },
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
        let name_len = u16::try_from(name.len()).map_err(|_| WriteError::NameTooLong(name.to_owned()))?;
        let offset = u32::try_from(self.out.len()).map_err(|_| WriteError::ArchiveTooLarge)?;
        let count = self.count.checked_add(1).ok_or(WriteError::TooManyFiles)?;
        let crc = ngfxe_digest::crc32(bytes);
        let deflated = deflate(bytes);
        let (method, data): (u16, &[u8]) = match &deflated {
            Some(d) if d.len() < bytes.len() => (8, d),
            _ => (0, bytes),
        };
        let csize = u32::try_from(data.len()).map_err(|_| too_large())?;
        self.count = count;
        // the local header (§4.3.7)
        let out = &mut self.out;
        put32(out, LOCAL);
        put16(out, VERSION); // needed
        put16(out, self.flags);
        put16(out, method);
        put16(out, at.time);
        put16(out, at.date);
        put32(out, crc);
        put32(out, csize);
        put32(out, size);
        put16(out, name_len);
        put16(out, 0); // extra
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        // its central directory entry (§4.3.12)
        let c = &mut self.central;
        put32(c, CENTRAL);
        put16(c, VERSION); // made by: MS-DOS attributes
        put16(c, VERSION); // needed
        put16(c, self.flags);
        put16(c, method);
        put16(c, at.time);
        put16(c, at.date);
        put32(c, crc);
        put32(c, csize);
        put32(c, size);
        put16(c, name_len);
        put16(c, 0); // extra
        put16(c, 0); // comment
        put16(c, 0); // disk
        put16(c, 0); // internal attributes
        put32(c, 0); // external attributes
        put32(c, offset);
        c.extend_from_slice(name.as_bytes());
        Ok(())
    }

    /// The archive's bytes: the members, the central directory, the end record.
    ///
    /// # Errors
    /// An archive or a directory past 4 GiB.
    pub fn finish(mut self) -> Result<Vec<u8>, WriteError> {
        let at = u32::try_from(self.out.len()).map_err(|_| WriteError::ArchiveTooLarge)?;
        let size = u32::try_from(self.central.len()).map_err(|_| WriteError::DirectoryTooLarge)?;
        self.out.append(&mut self.central);
        // the end record (§4.3.16)
        let out = &mut self.out;
        put32(out, END);
        put16(out, 0); // this disk
        put16(out, 0); // the directory's disk
        put16(out, self.count);
        put16(out, self.count);
        put32(out, size);
        put32(out, at);
        put16(out, 0); // comment
        Ok(self.out)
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
