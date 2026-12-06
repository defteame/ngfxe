// SPDX-License-Identifier: MPL-2.0

//! The `.ngfxe-skin` file: a ZIP archive of a package's files, read and written by `ngfxe-zip` on the package's rules.
//! Read: stored and deflated members, each checked against its CRC-32; no encryption, no ZIP64, no member past the
//! package's limit; a name's backslash read as a slash, folders left out — what an operating system's "compress to a
//! zip" and `ngfxe skin pack` make, taken loosely (bytes after the end record, a name twice). Written: every member
//! deflated when that is smaller, else stored (`ngfxe skin pack`'s, [`write`](fn@write)), or every member stored (the
//! apps' library's export, [`write_stored`]: a module that writes only those carries no deflate compressor), stamped
//! 1980-01-01 00:00 (the earliest MS-DOS time) so that one package always packs to the same bytes.

use ngfxe_zip::{DosTime, Error, Form, Limits, Method, Names, Options, Rules, WriteError};

use crate::v5::MAX_PACKAGE_BYTES;

/// How a package is read: its limit, a backslash read as a slash, an operating system's zip taken as it is.
const READ: Rules = Rules {
    limits: Limits::total(MAX_PACKAGE_BYTES as u64),
    names: Names::Lossy(slashes),
    form: Form::Loose,
};

/// How a package is written: deflated when smaller, the names UTF-8.
const WRITE: Options = Options {
    method: Method::DeflateIfSmaller,
    utf8: true,
};

/// How a package is written stored: every member as it is (method 0), the names UTF-8.
const STORED: Options = Options {
    method: Method::Stored,
    utf8: true,
};

/// A member's name, `/`-separated.
fn slashes(raw: &str) -> Option<String> {
    Some(raw.replace('\\', "/"))
}

/// The members of an archive: each file's name (`/`-separated) and bytes, in the archive's order; folders left out.
///
/// # Errors
/// What makes it unreadable.
pub fn read(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    ngfxe_zip::members(zip, &READ).map_err(|e| match e {
        Error::Encrypted(name) => format!("{name} is encrypted: a skin's files are not"),
        Error::Zip64(name) => format!("{name} is a ZIP64 member: a skin is far smaller"),
        Error::Total(_) => format!(
            "its files hold more than {} MiB: more than a skin may",
            MAX_PACKAGE_BYTES >> 20
        ),
        e => e.to_string(),
    })
}

/// An archive of `files` (each name `/`-separated, UTF-8), in the given order.
///
/// # Errors
/// A file or an archive past 4 GiB, a name past 65,535 bytes, more than 65,535 files.
pub fn write(files: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    written(files, WRITE)
}

/// An archive of `files` as [`write`](fn@write) makes it, every member stored.
///
/// # Errors
/// [`write`](fn@write)'s.
pub fn write_stored(files: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    written(files, STORED)
}

fn written(files: &[(&str, &[u8])], options: Options) -> Result<Vec<u8>, String> {
    ngfxe_zip::write(files, options, DosTime::EARLIEST).map_err(|e| match e {
        WriteError::DirectoryTooLarge => "the archive passed 4 GiB".to_owned(),
        e => e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_round_trips_stored_and_deflated() {
        let text = b"{\"schema\": \"ngfxe.skin/5\"}\n".repeat(40);
        let noise: Vec<u8> = (0u32..4096)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let z = write(&[("skin.json", &text), ("front.jpg", &noise)]).unwrap();
        let back = read(&z).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0], ("skin.json".to_owned(), text.clone()));
        assert_eq!(back[1], ("front.jpg".to_owned(), noise));
        assert!(z.len() < text.len() + 4096 + 200, "the text deflated");
        // the same files pack to the same bytes
        assert_eq!(z, write(&[("skin.json", &text), ("front.jpg", &back[1].1)]).unwrap());
    }

    #[test]
    fn a_stored_archive_keeps_every_member_as_it_is_and_round_trips() {
        let text = b"{\"schema\": \"ngfxe.skin/5\"}\n".repeat(40);
        let picture = vec![7u8; 512];
        let files: [(&str, &[u8]); 2] = [("skin.json", &text), ("front.webp", &picture)];
        let z = write_stored(&files).unwrap();
        // each member's bytes as they are, the first's local header saying method 0
        for (_, bytes) in files {
            assert!(z.windows(bytes.len()).any(|w| w == bytes), "a member stored as it is");
        }
        assert_eq!(u16::from_le_bytes([z[8], z[9]]), 0, "method 0");
        assert!(
            z.len() > write(&files).unwrap().len(),
            "larger than the deflated archive"
        );
        let back = read(&z).unwrap();
        assert_eq!(back, files.map(|(n, b)| (n.to_owned(), b.to_vec())));
        // the same files pack to the same bytes
        assert_eq!(z, write_stored(&files).unwrap());
    }

    #[test]
    fn damage_is_refused_in_words() {
        let mut z = write(&[("a.txt", b"hello, hello, hello")]).unwrap();
        assert!(read(b"PK nothing").unwrap_err().contains("no end record"));
        // flip a byte of the member's data: its CRC no longer holds
        let at = 30 + 5;
        z[at] ^= 0x55;
        let e = read(&z).unwrap_err();
        assert!(e.contains("damaged") || e.contains("inflate"), "{e}");
    }
}
