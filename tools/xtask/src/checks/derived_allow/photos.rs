// SPDX-License-Identifier: MPL-2.0

//! The catalog's pictures as history holds them: under the catalog's former roots, each product folder's `photos/`
//! (the one photo of before schema 5 beside its files), each file recorded by the folder's `facts.yaml`. What the
//! guard judges a commit of those times by.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_catalog_facts::yaml::Value;

/// The folder of a product folder that held its pictures.
pub(crate) const DIR: &str = "photos";
/// The lead picture's display copy's stem.
pub(crate) const LEAD: &str = "lead";
/// What an original's name has before its extension: the display copy's stem and this.
pub(crate) const ORIGINAL: &str = "-original";
/// Where a skin package's copy of an original lives: `modules/ngfxe-assets/skins/<id>/<file>`.
const SKIN_ORIGINALS: &str = super::SKINS;
/// Before schema 5, the one photo's display copy in the product's folder, and the stem of its original: what the
/// commits of that time hold, which the guard still judges by their records.
pub(crate) const PHOTO_BEFORE: &str = "photo.jpg";
pub(crate) const ORIGINAL_BEFORE: &str = "photo-original.";

/// A file a product's record names: its path from the product's folder, its recorded SHA-256 and size, and whether git
/// stored it with Git LFS in that era (a pointer whose `oid` and `size` are the record's).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RecordedFile {
    pub(crate) name: String,
    pub(crate) sha256: Option<String>,
    pub(crate) bytes: Option<u64>,
    pub(crate) lfs: bool,
}

fn int(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_int).and_then(|n| u64::try_from(n).ok())
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// The files a `facts.yaml` records: the `photos` list's (schema 5), or the one photo of `identity.photo` before it. A
/// skin package's original named in place of the folder's own is no file of the folder. `lfs` is the Git LFS era's
/// storage (every file but the lead's display copy); the guard now holds every file of `photos/` to plain git.
///
/// # Errors
/// The text is not the catalog's YAML.
pub(crate) fn recorded_files(facts: &str) -> Result<Vec<RecordedFile>, String> {
    let v = ngfxe_catalog_facts::yaml::parse(facts)?;
    let mut out = Vec::new();
    if let Some(list) = v.get("photos") {
        for (i, e) in list.items().iter().enumerate() {
            if let Some(file) = text(e, "file") {
                out.push(RecordedFile {
                    name: file,
                    sha256: text(e, "file_sha256"),
                    bytes: int(e, "file_bytes"),
                    lfs: i != 0,
                });
            }
            if let Some(original) = text(e, "original") {
                out.push(RecordedFile {
                    name: original,
                    sha256: text(e, "sha256"),
                    bytes: int(e, "bytes"),
                    lfs: true,
                });
            }
        }
    } else if let Some(ph) = v.at(&["identity", "photo"]) {
        if let Some(file) = text(ph, "file") {
            out.push(RecordedFile {
                name: file,
                sha256: text(ph, "file_sha256"),
                bytes: None,
                lfs: false,
            });
        }
        if let Some(original) = text(ph, "original").filter(|o| !o.starts_with(SKIN_ORIGINALS)) {
            out.push(RecordedFile {
                name: original,
                sha256: text(ph, "sha256"),
                bytes: int(ph, "bytes"),
                lfs: true,
            });
        }
    }
    Ok(out)
}

/// Whether a file's name is an original's: its stem ends with [`ORIGINAL`] and it has an extension, for a catalog photo
/// (`lead-original.tif`, `photo-original.eps`) and a skin view (`<skin>-<view>-original.<ext>`) alike. A bare dot
/// (`lead-original.`) is no extension, so such a file is judged against its record like any other photo.
pub(crate) fn is_original(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or(name);
    name.rsplit_once('.')
        .is_some_and(|(stem, ext)| stem.ends_with(ORIGINAL) && !ext.is_empty())
}

/// The catalog's originals held in Git LFS before the rule of the originals: their objects' SHA-256 in the tree of
/// `until` (repo-policy.toml `[derived]`), which a later commit of the Git LFS era may hold (`photo-original`, `guard
/// --history`). The current tree holds no original.
///
/// # Errors
/// git cannot list the tree of `until` (not in this repository: a shallow clone, or a rewritten history) or read its
/// files.
pub(crate) fn committed_originals(root: &Path, until: &str) -> Result<BTreeSet<String>> {
    let listing =
        crate::util::process::run_capture(root, "git", &["ls-tree", "-r", "-z", until, "--", super::PRODUCTS])
            .with_context(|| {
                format!(
                    "the commit `{until}` that repo-policy.toml `[derived]` names as the last with the catalog's \
                 originals committed (before the rule of the originals) cannot be read: a shallow \
                 clone, or a rewritten history that names its own"
                )
            })?;
    let blobs: Vec<String> = listing
        .split('\0')
        .filter_map(|line| {
            let (meta, path) = line.split_once('\t')?;
            if path.rsplit('/').nth(1) != Some(DIR) || !is_original(path) {
                return None;
            }
            meta.split_whitespace().nth(2).map(str::to_owned)
        })
        .collect();
    Ok(crate::util::tree::read_blobs(root, &blobs)?
        .iter()
        .map(|d| crate::util::tree::object_of(d))
        .collect())
}
