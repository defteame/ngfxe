// SPDX-License-Identifier: MPL-2.0

//! A bounded ZIP reader for JARs (PKWARE's APPNOTE 6.3 §4, read for facts): the central directory, and an entry's bytes
//! stored or deflated — with every size bounded before anything is allocated, and no path games. The reader is
//! ngfxe-zip's, on a JAR's rules: [JAR]'s limits, its strict names and its exact form; the words are a JAR's.
//!
//! What is refused. A central directory that is not where its end record says, or that does not end where its
//! size says; more than [`Limits::entries`] entries; ZIP64 sizes; encrypted entries; methods other than stored (0) and
//! deflated (8); an entry name that is empty, absolute (`/…`, `\…`, a drive letter), holds `..`, a backslash, a NUL
//! or a control character, or repeats another's; an entry's data outside the file; a declared size above
//! [`Limits::entry`]; declared sizes summing above [`Limits::total`]; an expansion above [`Limits::ratio`] to one; a
//! stored entry whose sizes differ; inflated bytes that do not come to the declared size exactly; a CRC-32 that
//! does not match. Every refusal is a [`ZipError`] with its words.
//!
//! What is not read. Only the central directory and the local headers it points at: bytes a local header does
//! not reach (a prefix, gaps) are ignored, as a JAR loader does. Multi-disk archives are refused by their end record.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use ngfxe_zip::{Entry, Limits};
use ngfxe_zip::{Form, Names, Rules};

/// A JAR on these phones: files of 512 KiB at most (`ngfxe_desc::content::ContentLimits::file_max`), so an entry of 4 MiB
/// and 16 MiB in all are far above anything a phone runs; 4,096 entries; a ratio of 1,000.
pub const JAR: Limits = Limits {
    entries: 4096,
    entry: 4 << 20,
    total: 16 << 20,
    ratio: 1000,
};

/// Why an archive was refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ZipError {
    /// No end-of-central-directory record.
    NoEnd,
    /// The archive spans disks, or uses ZIP64.
    Unsupported(&'static str),
    /// The central directory or a local header is cut short or inconsistent.
    Malformed(&'static str),
    /// More entries than the limit.
    TooManyEntries(usize),
    /// An entry's name is not a safe relative path.
    BadName(String),
    /// Two entries have one name.
    Duplicate(String),
    /// An entry is encrypted.
    Encrypted(String),
    /// An entry's compression method is not stored or deflated.
    Method(String, u16),
    /// An entry or the whole archive expands above the limits.
    TooLarge(String),
    /// A deflated entry does not inflate to its declared size.
    Inflate(String),
    /// An entry's CRC-32 does not match its bytes.
    Crc(String),
}

impl fmt::Display for ZipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZipError::NoEnd => f.write_str("not a ZIP archive: no end of central directory"),
            ZipError::Unsupported(w) => write!(f, "a ZIP archive this reader does not take: {w}"),
            ZipError::Malformed(w) => write!(f, "a damaged ZIP archive: {w}"),
            ZipError::TooManyEntries(n) => write!(f, "a ZIP archive of {n} entries, more than a JAR has"),
            ZipError::BadName(n) => write!(f, "a ZIP entry named {n:?}, which is not a safe relative path"),
            ZipError::Duplicate(n) => write!(f, "two ZIP entries named {n:?}"),
            ZipError::Encrypted(n) => write!(f, "the ZIP entry {n:?} is encrypted"),
            ZipError::Method(n, m) => write!(
                f,
                "the ZIP entry {n:?} is compressed with method {m}, not stored or deflated"
            ),
            ZipError::TooLarge(n) => write!(f, "the ZIP entry {n:?} expands beyond the limits"),
            ZipError::Inflate(n) => write!(f, "the ZIP entry {n:?} does not inflate to its size"),
            ZipError::Crc(n) => write!(f, "the ZIP entry {n:?} fails its CRC-32"),
        }
    }
}

impl core::error::Error for ZipError {}

impl From<ngfxe_zip::Error> for ZipError {
    fn from(e: ngfxe_zip::Error) -> ZipError {
        use ngfxe_zip::Error as E;
        match e {
            E::NoEnd => ZipError::NoEnd,
            E::ShortEnd => ZipError::Malformed("the end record"),
            E::Disks => ZipError::Unsupported("an archive over several disks"),
            E::Zip64End | E::Zip64(_) => ZipError::Unsupported("ZIP64"),
            E::TooManyEntries(n) => ZipError::TooManyEntries(n),
            E::Misplaced => ZipError::Malformed("the central directory is not where the end record says"),
            E::DirectorySize => ZipError::Malformed("the central directory does not end where its size says"),
            E::EntrySignature | E::ShortEntry => ZipError::Malformed("a central directory entry"),
            E::ShortName => ZipError::Malformed("a central directory name"),
            E::BadName(n) => ZipError::BadName(n),
            E::Duplicate(n) => ZipError::Duplicate(n),
            E::Encrypted(n) => ZipError::Encrypted(n),
            E::Method(n, m) => ZipError::Method(n, m),
            E::EntrySize(n) | E::Ratio(n) | E::Total(n) => ZipError::TooLarge(n),
            E::StoredSizes(_) => ZipError::Malformed("a stored entry whose sizes differ"),
            E::LocalSignature | E::ShortLocal => ZipError::Malformed("a local header"),
            E::PastEnd => ZipError::Malformed("an entry's data runs past the archive"),
            E::Inflate(n, _) | E::Size(n) => ZipError::Inflate(n),
            E::Crc(n) => ZipError::Crc(n),
        }
    }
}

/// An archive's central directory, checked.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Zip<'a>(ngfxe_zip::Zip<'a>);

impl<'a> Zip<'a> {
    /// Reads `data`'s central directory and checks every entry.
    ///
    /// # Errors
    ///
    /// A [`ZipError`] for the first thing refused.
    pub fn read(data: &'a [u8], limits: Limits) -> Result<Zip<'a>, ZipError> {
        let rules = Rules {
            limits,
            names: Names::Strict,
            form: Form::Exact,
        };
        Ok(Zip(ngfxe_zip::Zip::read(data, &rules)?))
    }

    /// The entries, in the central directory's order.
    pub fn entries(&self) -> &[Entry] {
        self.0.entries()
    }

    /// The entry named `name`.
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.0.entry(name)
    }

    /// The entry's bytes: stored or inflated, exactly its declared size, its CRC-32 checked.
    ///
    /// # Errors
    ///
    /// A [`ZipError`]: its local header or data outside the archive, a bad inflation, a CRC mismatch.
    pub fn read_entry(&self, e: &Entry) -> Result<Vec<u8>, ZipError> {
        Ok(self.0.read_entry(e)?)
    }
}

/// A stored archive of `files` (name, bytes), as this crate's tests build a JAR (the fixture's `build_stored`, stamped
/// with another time, for every other test).
#[cfg(test)]
pub(crate) fn build_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let stored = ngfxe_zip::Options {
        method: ngfxe_zip::Method::Stored,
        utf8: false,
    };
    ngfxe_zip::write(files, stored, ngfxe_zip::DosTime::EARLIEST).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_archive_reads_back() {
        let z = build_stored(&[
            ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n"),
            ("a/B.class", &[1, 2, 3]),
        ]);
        let r = Zip::read(&z, JAR).unwrap();
        assert_eq!(r.entries().len(), 2);
        assert_eq!(r.read_entry(r.entry("a/B.class").unwrap()).unwrap(), [1u8, 2, 3]);
        assert!(r.entry("nope").is_none());
    }

    #[test]
    fn names_that_climb_or_root_are_refused() {
        for bad in ["../x", "a/../../x", "/etc/x", "\\x", "C:x", "a\\b", "", "a\u{0}b"] {
            let z = build_stored(&[(bad, b"x")]);
            assert!(matches!(Zip::read(&z, JAR), Err(ZipError::BadName(_))), "{bad:?}");
        }
        let z = build_stored(&[("x", b"1"), ("x", b"2")]);
        assert_eq!(Zip::read(&z, JAR), Err(ZipError::Duplicate(String::from("x"))));
    }

    #[test]
    fn a_bomb_is_refused_before_it_is_inflated() {
        // a deflated entry claiming 1 GiB from 10 bytes
        let mut z = build_stored(&[("big", b"0123456789")]);
        let cd = z.len() - 22 - (46 + 3);
        z[cd + 10] = 8; // method deflated
        z[cd + 24..cd + 28].copy_from_slice(&(1u32 << 30).to_le_bytes());
        assert!(matches!(Zip::read(&z, JAR), Err(ZipError::TooLarge(_))));
    }

    #[test]
    fn a_crc_mismatch_is_refused() {
        let mut z = build_stored(&[("x", b"abc")]);
        let at = 30 + 1; // the data of the one entry
        z[at] ^= 0xFF;
        let r = Zip::read(&z, JAR).unwrap();
        assert_eq!(
            r.read_entry(r.entry("x").unwrap()),
            Err(ZipError::Crc(String::from("x")))
        );
    }

    #[test]
    fn truncations_never_panic() {
        let z = build_stored(&[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n"), ("b", b"xyz")]);
        for n in 0..z.len() {
            if let Ok(r) = Zip::read(&z[..n], JAR) {
                for e in r.entries() {
                    let _ = r.read_entry(e);
                }
            }
        }
    }
}
