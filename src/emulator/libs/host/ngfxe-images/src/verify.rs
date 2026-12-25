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
use crate::manifest::{Blob, Image, Medium, Profile, Remote, medium_ext};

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
    open_member(("image file", "die"), &img.image, &img.file, got)
}

/// One of an image's other media in what came down for it: checked as the die is ([`open_image`]).
///
/// # Errors
/// [`VerifyError`]: the first check that fails.
pub fn open_medium(m: &Medium, got: &[u8]) -> Result<Vec<u8>, VerifyError> {
    open_member(("other medium's file", "other medium"), &m.image, &m.file, got)
}

/// The translator's profile in what came down for it: checked as the die is ([`open_image`]).
///
/// # Errors
/// [`VerifyError`]: the first check that fails.
pub fn open_profile(p: &Profile, got: &[u8]) -> Result<Vec<u8>, VerifyError> {
    open_member(("profile's file", "profile"), &p.image, &p.file, got)
}

/// A member and what it holds, by the names `what` an error gives them.
fn open_member(
    what: (&'static str, &'static str),
    image: &Blob,
    file: &Remote,
    got: &[u8],
) -> Result<Vec<u8>, VerifyError> {
    let n = got.len() as u64;
    if n == image.size && n != file.size && sha256_hex(got).to_string() == image.sha256 {
        return Ok(got.to_vec()); // inflated on the way (`Content-Encoding: gzip`), and exactly the medium
    }
    check(what.0, file.size, &file.sha256, got)?;
    let out = gzip::gunzip(got, image.size).map_err(VerifyError::Gzip)?;
    check(what.1, image.size, &image.sha256, &out)?;
    Ok(out)
}

/// Whether the stamp `v` names exactly the media `want` beside its die, each by its own name (the last part of its
/// slot: `x.nand`), size and SHA-256. A stamp without the list names none.
pub(crate) fn stamps_media(v: &serde_json::Value, want: &[Medium]) -> bool {
    let named = v
        .get("die")
        .and_then(|d| d.get("media"))
        .and_then(serde_json::Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let is = |s: &serde_json::Value, m: &Medium| {
        let slot = s.get("slot").and_then(serde_json::Value::as_str).unwrap_or_default();
        let image = s.get("image");
        medium_ext(&m.name) == Some(slot.rsplit_once('.').map_or(slot, |(_, own)| own))
            && image.and_then(|i| i.get("size")).and_then(serde_json::Value::as_u64) == Some(m.image.size)
            && image.and_then(|i| i.get("sha256")).and_then(serde_json::Value::as_str) == Some(&m.image.sha256)
    };
    named.len() == want.len() && want.iter().all(|m| named.iter().any(|s| is(s, m)))
}

/// Checks the factory stamp that came with `img`: the manifest's size and SHA-256 for it, and that it stamps this
/// build, factory revision, machine behaviour and die, and for a die of a lay of its own exactly its other media (none
/// where it has none).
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
        // an image judged by the one pair is held to what it always was: what else its stamp says is the factory's
        (
            "list of other media",
            (img.media.is_empty() && !img.of_own_lay()) || stamps_media(&v, &img.media),
        ),
    ];
    match facts.iter().find(|(_, ok)| !ok) {
        Some((what, _)) => Err(VerifyError::Stamp(format!("its {what} is not the entry's"))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::{image, two_media};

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

    /// A die's stamp names its other media: one that names another, more, fewer or none does not describe the entry,
    /// so a NOR never comes with another image's NAND.
    #[test]
    fn a_stamp_names_every_medium_of_its_entry() {
        let mut img = two_media("ab12-0200");
        img.stamp = None;
        let nand = serde_json::json!({"slot": "soc.nand", "image": {"size": 2048, "sha256": "d".repeat(64)}});
        let stamped_as = |img: &Image, media: serde_json::Value| {
            let mut v: serde_json::Value = serde_json::from_slice(&stamp(img)).unwrap();
            if !media.is_null() {
                v["die"]["media"] = media;
            }
            check_stamp(img, &serde_json::to_vec(&v).unwrap())
        };
        let stamped = |media: serde_json::Value| stamped_as(&img, media);
        assert_eq!(stamped(serde_json::json!([nand])), Ok(()));
        let mut other = nand.clone();
        other["image"]["sha256"] = serde_json::json!("f".repeat(64));
        let mut slot = nand.clone();
        slot["slot"] = serde_json::json!("soc.sram");
        for bad in [
            serde_json::Value::Null,
            serde_json::json!([]),
            serde_json::json!([other]),
            serde_json::json!([slot]),
            serde_json::json!([nand, nand]),
        ] {
            let e = stamped(bad.clone()).unwrap_err();
            assert!(e.to_string().contains("list of other media"), "{bad}: {e}");
        }
        // a die of a lay of its own and no other medium: its stamp names none
        let mut own = img.clone();
        own.media.clear();
        assert_eq!(stamped_as(&own, serde_json::Value::Null), Ok(()));
        assert_eq!(stamped_as(&own, serde_json::json!([])), Ok(()));
        assert!(stamped_as(&own, serde_json::json!([nand])).is_err(), "a NAND it lacks");
        own.procedure.clear();
        assert_eq!(
            stamped_as(&own, serde_json::json!([nand])),
            Ok(()),
            "judged by the one pair, as it always was"
        );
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
