// SPDX-License-Identifier: MPL-2.0

//! Checks what came down before anything uses it: the image's file against the manifest's size and SHA-256, the die
//! it inflates to against the die's, and the factory stamp against its entry. A frontend installs a die only through
//! [`open_image`], so a file the manifest does not name never reaches the die cache.
//!
//! A transport that honours `Content-Encoding: gzip` (a browser's `fetch` always does) hands over the die itself.
//! [`open_image`] accepts such bytes only when they have the die's size and SHA-256.

use std::fmt;

use ngfxe_digest::sha256_hex;

use crate::gzip::{self, GzipError};
use crate::manifest::Image;

/// The factory stamp's schema id.
pub use ngfxe_emu_proto::FACTORY_STAMP_SCHEMA as STAMP_SCHEMA;

/// Why what came down was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// A file is not the size the manifest gives.
    Size {
        /// Which (`image file`, `die`, `stamp`).
        what: &'static str,
        /// The manifest's.
        want: u64,
        /// What came.
        got: u64,
    },
    /// A file's SHA-256 is not the manifest's.
    Hash {
        /// Which.
        what: &'static str,
        /// The manifest's.
        want: String,
        /// What came.
        got: String,
    },
    /// The image's file does not inflate.
    Gzip(GzipError),
    /// The stamp does not describe the entry: why.
    Stamp(String),
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VerifyError::Size { what, want, got } => {
                write!(f, "the {what} is {got} bytes; the manifest says {want}")
            }
            VerifyError::Hash { what, want, got } => {
                write!(f, "the {what}'s SHA-256 is {got}; the manifest says {want}")
            }
            VerifyError::Gzip(e) => write!(f, "the image file does not inflate: {e}"),
            VerifyError::Stamp(why) => write!(f, "the factory stamp does not describe this image: {why}"),
        }
    }
}

impl std::error::Error for VerifyError {}

/// Checks `bytes` against a size and a SHA-256.
///
/// # Errors
/// [`VerifyError::Size`], [`VerifyError::Hash`].
pub fn check(what: &'static str, size: u64, sha256: &str, bytes: &[u8]) -> Result<(), VerifyError> {
    if bytes.len() as u64 != size {
        return Err(VerifyError::Size {
            what,
            want: size,
            got: bytes.len() as u64,
        });
    }
    let got = sha256_hex(bytes).to_string();
    if got != sha256 {
        return Err(VerifyError::Hash {
            what,
            want: sha256.to_owned(),
            got,
        });
    }
    Ok(())
}

/// The die in what came down for `img`: the member checked (size, SHA-256), inflated no further than the die's size,
/// and the die checked (size, SHA-256).
///
/// # Errors
/// [`VerifyError`]: the first check that fails.
pub fn open_image(img: &Image, got: &[u8]) -> Result<Vec<u8>, VerifyError> {
    let n = got.len() as u64;
    if n == img.image.size && n != img.file.size && sha256_hex(got).to_string() == img.image.sha256 {
        return Ok(got.to_vec()); // inflated on the way (`Content-Encoding: gzip`), and exactly the die
    }
    check("image file", img.file.size, &img.file.sha256, got)?;
    let die = gzip::gunzip(got, img.image.size).map_err(VerifyError::Gzip)?;
    check("die", img.image.size, &img.image.sha256, &die)?;
    Ok(die)
}

/// Checks the factory stamp that came with `img`: the manifest's size and SHA-256 for it, and that it stamps this
/// build, factory revision, machine behaviour and die.
///
/// # Errors
/// [`VerifyError`].
pub fn check_stamp(img: &Image, stamp: &[u8]) -> Result<(), VerifyError> {
    if let Some(r) = &img.stamp {
        check("stamp", r.size, &r.sha256, stamp)?;
    }
    let v: serde_json::Value =
        serde_json::from_slice(stamp).map_err(|e| VerifyError::Stamp(format!("not JSON: {e}")))?;
    let at = |path: &[&str]| path.iter().try_fold(&v, |v, k| v.get(k));
    let text = |path: &[&str]| at(path).and_then(serde_json::Value::as_str).unwrap_or_default();
    let num = |path: &[&str]| at(path).and_then(serde_json::Value::as_u64);
    if text(&["schema"]) != STAMP_SCHEMA {
        return Err(VerifyError::Stamp(format!("its schema is not {STAMP_SCHEMA}")));
    }
    let facts = [
        ("build", text(&["build"]) == img.build),
        (
            "factory revision",
            num(&["key", "factory"]) == Some(u64::from(img.factory)),
        ),
        (
            "machine behaviour",
            num(&["key", "machine"]) == Some(u64::from(img.machine_behaviour)),
        ),
        ("die's SHA-256", text(&["die", "image", "sha256"]) == img.image.sha256),
        ("die's size", num(&["die", "image", "size"]) == Some(img.image.size)),
    ];
    match facts.iter().find(|(_, ok)| !ok) {
        Some((what, _)) => Err(VerifyError::Stamp(format!("its {what} is not the entry's"))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::image;

    /// A synthetic die, an entry for it and its member.
    fn fixture() -> (Image, Vec<u8>, Vec<u8>) {
        let die: Vec<u8> = (0..20_000u32)
            .map(|i| if i % 7 == 0 { 0xFF } else { (i % 13) as u8 })
            .collect();
        let gz = gzip::gzip(&die);
        let mut img = image("ab12-0100");
        img.image.size = die.len() as u64;
        img.image.sha256 = sha256_hex(&die).to_string();
        img.file.size = gz.len() as u64;
        img.file.sha256 = sha256_hex(&gz).to_string();
        (img, die, gz)
    }

    fn stamp(img: &Image) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schema": STAMP_SCHEMA,
            "build": img.build,
            "key": {"factory": img.factory, "machine": img.machine_behaviour},
            "die": {"image": {"size": img.image.size, "sha256": img.image.sha256}},
        }))
        .unwrap()
    }

    #[test]
    fn a_good_file_opens_and_a_bad_one_does_not() {
        let (img, die, gz) = fixture();
        assert_eq!(open_image(&img, &gz).unwrap(), die);
        // the die itself, inflated on the way: taken only because it is exactly the die
        assert_eq!(open_image(&img, &die).unwrap(), die);
        let mut other = die.clone();
        other[5] ^= 1;
        assert!(matches!(
            open_image(&img, &other),
            Err(VerifyError::Size { what: "image file", .. })
        ));
        let mut bad = gz.clone();
        let at = bad.len() / 2;
        bad[at] ^= 0x10;
        assert!(matches!(
            open_image(&img, &bad),
            Err(VerifyError::Hash { what: "image file", .. })
        ));
        assert!(matches!(
            open_image(&img, &gz[..gz.len() - 1]),
            Err(VerifyError::Size { .. })
        ));
        // the manifest's file but not its die (a wrong manifest): refused on the die's hash
        let mut wrong = img.clone();
        wrong.image.sha256 = "0".repeat(64);
        assert!(matches!(
            open_image(&wrong, &gz),
            Err(VerifyError::Hash { what: "die", .. })
        ));
        // a die larger than the manifest says is never inflated past it
        let mut small = img;
        small.image.size = die.len() as u64 - 1;
        assert!(matches!(open_image(&small, &gz), Err(VerifyError::Gzip(_))));
    }

    #[test]
    fn a_stamp_must_describe_its_entry() {
        let (mut img, _, _) = fixture();
        let s = stamp(&img);
        img.stamp = img.stamp.map(|mut r| {
            r.size = s.len() as u64;
            r.sha256 = sha256_hex(&s).to_string();
            r
        });
        check_stamp(&img, &s).unwrap();
        let mut other = img.clone();
        other.machine_behaviour = 1;
        other.stamp = None;
        let e = check_stamp(&other, &s).unwrap_err();
        assert!(e.to_string().contains("machine behaviour"), "{e}");
        let mut tampered = s.clone();
        tampered.push(b' ');
        assert!(matches!(check_stamp(&img, &tampered), Err(VerifyError::Size { .. })));
        img.stamp = None;
        assert!(matches!(check_stamp(&img, b"[]"), Err(VerifyError::Stamp(_))));
    }
}
