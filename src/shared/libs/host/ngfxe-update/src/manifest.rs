// SPDX-License-Identifier: MPL-2.0

//! A release's update manifest, `ngfxe-update.json` (`ngfxe.update/1`), attached to every release beside the desktop
//! programs' files and signed beside it (`ngfxe-update.json.sig`, `ngfxe.sig/1`) by the release workflow with ngfxe's
//! key: the release's version, and each file's name, size and SHA-256. A program takes an update only from a manifest
//! its built-in keys verify, and a file only when its bytes are the manifest's: an account that could change a release's
//! files cannot make the programs take another, and a release without a signed manifest offers no update.
//!
//! JSON, written deterministically (the files sorted by name, two-space indentation, a trailing newline):
//! `{"schema": "ngfxe.update/1", "version": "0.1.4", "files": [{"name": …, "size": …, "sha256": …}]}`; read strictly
//! (the schema, a version, names that are plain file names, 64 lower-case hexadecimal digits), unknown fields ignored.

use serde::{Deserialize, Serialize};

use crate::version::Version;

/// The manifest's file name in a release.
pub const NAME: &str = "ngfxe-update.json";
/// Its schema id.
pub const SCHEMA: &str = "ngfxe.update/1";
/// The largest manifest read.
pub const MAX: u64 = 64 * 1024;

/// One file of a release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Its name in the release.
    pub name: String,
    /// Its size, bytes.
    pub size: u64,
    /// Its SHA-256, lower-case hexadecimal.
    pub sha256: String,
}

/// A release's update manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// [`SCHEMA`].
    pub schema: String,
    /// The release's version (`0.1.4`).
    pub version: String,
    /// Its files.
    pub files: Vec<File>,
}

fn plain_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 128
        && n.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && n.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

fn sha256(s: &str) -> Option<[u8; 32]> {
    ngfxe_digest::unhex_lower::<32>(s)
}

impl Manifest {
    /// A manifest of `version`'s `files` (sorted by name).
    #[must_use]
    pub fn new(version: &Version, mut files: Vec<File>) -> Manifest {
        files.sort_by(|a, b| a.name.cmp(&b.name));
        Manifest {
            schema: SCHEMA.to_owned(),
            version: version.to_string(),
            files,
        }
    }

    /// Reads a manifest.
    ///
    /// # Errors
    /// Why it is not one.
    pub fn read(bytes: &[u8]) -> Result<Manifest, String> {
        if bytes.len() as u64 > MAX {
            return Err(format!("the update manifest is more than {MAX} bytes"));
        }
        let m: Manifest =
            serde_json::from_slice(bytes).map_err(|e| format!("the update manifest is not {SCHEMA}: {e}"))?;
        if m.schema != SCHEMA {
            return Err(format!(
                "the update manifest is `{}`; this program reads `{SCHEMA}`",
                m.schema
            ));
        }
        if Version::parse(&m.version).is_none() {
            return Err(format!("the update manifest's version `{}` is no version", m.version));
        }
        for f in &m.files {
            if !plain_name(&f.name) || sha256(&f.sha256).is_none() || f.size == 0 {
                return Err(format!(
                    "the update manifest's file `{}` is not a name, a size and a SHA-256",
                    f.name
                ));
            }
        }
        Ok(m)
    }

    /// The manifest as its file holds it.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut m = self.clone();
        m.files.sort_by(|a, b| a.name.cmp(&b.name));
        let mut s = serde_json::to_string_pretty(&m).unwrap_or_default();
        s.push('\n');
        s
    }

    /// The file named `name`: its size and SHA-256.
    #[must_use]
    pub fn file(&self, name: &str) -> Option<(u64, [u8; 32])> {
        self.files
            .iter()
            .find(|f| f.name == name)
            .and_then(|f| Some((f.size, sha256(&f.sha256)?)))
    }

    /// Reads a manifest and checks its signature (`sig`, the `.sig` file's bytes) against `keys`.
    ///
    /// # Errors
    /// The signature's refusal or the manifest's.
    pub fn verified(bytes: &[u8], sig: &[u8], keys: &[ngfxe_signing::PublicKey]) -> Result<Manifest, String> {
        let s = ngfxe_signing::Signature::read(sig).map_err(|e| format!("the update manifest's signature: {e}"))?;
        s.verify(bytes, keys)
            .map_err(|e| format!("the update manifest's signature: {e}"))?;
        Manifest::read(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest::new(
            &Version::parse("0.1.4").unwrap(),
            vec![
                File {
                    name: "ngfxe-windows-x64-portable.zip".to_owned(),
                    size: 10,
                    sha256: "ab".repeat(32),
                },
                File {
                    name: "ngfxe-fw-studio-windows-x64-portable.zip".to_owned(),
                    size: 20,
                    sha256: "cd".repeat(32),
                },
            ],
        )
    }

    #[test]
    fn a_manifest_round_trips_and_names_its_files() {
        let m = manifest();
        let text = m.to_json();
        assert!(
            text.starts_with("{\n  \"schema\": \"ngfxe.update/1\",\n  \"version\": \"0.1.4\""),
            "{text}"
        );
        let back = Manifest::read(text.as_bytes()).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.file("ngfxe-windows-x64-portable.zip"), Some((10, [0xab; 32])));
        assert_eq!(back.file("other.zip"), None);
        assert!(back.files[0].name < back.files[1].name, "sorted");
    }

    #[test]
    fn what_is_no_manifest_is_refused() {
        let text = manifest().to_json();
        for bad in [
            text.replace("ngfxe.update/1", "ngfxe.update/2"),
            text.replace("0.1.4", "four"),
            text.replace(&"ab".repeat(32), &"AB".repeat(32)),
            text.replace("ngfxe-windows", "../ngfxe-windows"),
            "[]".to_owned(),
        ] {
            assert!(Manifest::read(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_a_manifest_the_keys_verify_is_taken() {
        let seed = ngfxe_signing::Seed::from_bytes([5; 32]);
        let other = ngfxe_signing::Seed::from_bytes([6; 32]);
        let text = manifest().to_json();
        let sig = seed.sign(text.as_bytes()).to_json();
        assert_eq!(
            Manifest::verified(text.as_bytes(), sig.as_bytes(), &[seed.public()]).unwrap(),
            manifest()
        );
        assert!(Manifest::verified(text.as_bytes(), sig.as_bytes(), &[other.public()]).is_err());
        assert!(
            Manifest::verified(text.as_bytes(), sig.as_bytes(), &[]).is_err(),
            "no key built in"
        );
        let changed = text.replace("\"size\": 10", "\"size\": 11");
        assert!(Manifest::verified(changed.as_bytes(), sig.as_bytes(), &[seed.public()]).is_err());
    }
}
