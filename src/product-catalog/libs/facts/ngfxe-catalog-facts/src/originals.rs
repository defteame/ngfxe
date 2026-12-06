// SPDX-License-Identifier: MPL-2.0

//! `catalog originals --at <dir>`: the pictures' originals, kept outside the repository, held to their records. Each
//! picture's original is `<dir>/<generation>/<folder>/<the display copy's stem>-original.<original_format>`, with the
//! record's `sha256` and `bytes`.
//!
//! Each is *present*, *present elsewhere* (at another path of the folder, by its digest), *missing*, *different* (another
//! size or digest) or *not fetched* (a Git LFS pointer to the recorded object). Missing, different and not fetched are
//! findings; the folder's files no record names are a note. Never run in CI: it needs the originals.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};

use crate::photos;
use crate::report::Report;
use crate::yaml::{self, Value};

/// One original a record names: its path under the folder, its digest and size, the record.
#[derive(Debug, PartialEq, Eq)]
struct Original {
    at: String,
    sha256: String,
    bytes: u64,
    record: String,
}

/// The originals a product folder's `facts.yaml` records, and what its entries lack.
fn recorded(generation: &str, folder: &str, facts: &str) -> Result<(Vec<Original>, Vec<String>), String> {
    let v = yaml::parse(facts)?;
    let (mut out, mut problems) = (Vec::new(), Vec::new());
    for (i, e) in v.get("photos").map(Value::items).unwrap_or_default().iter().enumerate() {
        let record = format!("{}/{generation}/{folder}/facts.yaml photos[{i}]", crate::ROOT);
        let text = |k: &str| e.get(k).and_then(Value::as_str);
        let Some(file) = text("file") else {
            continue; // a `same_as` entry
        };
        let (Some(format), Some(sha256), Some(bytes)) = (
            text("original_format"),
            text("sha256"),
            e.get("bytes")
                .and_then(Value::as_int)
                .and_then(|n| u64::try_from(n).ok()),
        ) else {
            problems.push(format!("{record}: no `original_format`, `sha256` or `bytes`"));
            continue;
        };
        let base = file.rsplit('/').next().unwrap_or(file);
        let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
        out.push(Original {
            at: format!("{generation}/{folder}/{stem}{}.{format}", photos::ORIGINAL),
            sha256: sha256.to_owned(),
            bytes,
            record,
        });
    }
    Ok((out, problems))
}

/// Every file under `dir`, as paths from it.
fn files(dir: &Path, rel: &str, out: &mut Vec<String>) -> Result<()> {
    for e in std::fs::read_dir(dir.join(rel)).with_context(|| format!("cannot list {}/{rel}", dir.display()))? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if e.file_type()?.is_dir() {
            if !name.starts_with('.') {
                files(dir, &path, out)?;
            }
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// `catalog originals --at <dir>`.
///
/// # Errors
/// A record or a file cannot be read.
pub fn check(root: &Path, at: &Path) -> Result<Report> {
    let mut r = Report::new("originals");
    let mut originals = Vec::new();
    for generation in crate::GENERATIONS {
        let dir = root.join(crate::ROOT).join(generation);
        let mut folders: Vec<String> = std::fs::read_dir(&dir)
            .with_context(|| format!("cannot list {}", dir.display()))?
            .filter_map(Result::ok)
            .filter(|e| e.path().join("facts.yaml").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        folders.sort();
        for folder in folders {
            let text = std::fs::read_to_string(dir.join(&folder).join("facts.yaml"))?;
            match recorded(generation, &folder, &text) {
                Ok((o, problems)) => {
                    originals.extend(o);
                    for p in problems {
                        r.fail(p);
                    }
                }
                Err(e) => r.fail(format!("{generation}/{folder}/facts.yaml: {e}")),
            }
        }
    }
    let mut all = Vec::new();
    files(at, "", &mut all)?;
    let named: BTreeSet<&str> = originals.iter().map(|o| o.at.as_str()).collect();
    // the files no record names, by digest: an original held under another name is found among them
    let mut by_digest: BTreeMap<String, String> = BTreeMap::new();
    let unnamed: Vec<&String> = all.iter().filter(|f| !named.contains(f.as_str())).collect();
    for f in &unnamed {
        let d = std::fs::read(at.join(f))?;
        by_digest.insert(ngfxe_digest::sha256_hex(&d).to_string(), (*f).clone());
    }
    let (mut present, mut elsewhere) = (0, 0);
    let mut claimed = BTreeSet::new();
    for o in &originals {
        match std::fs::read(at.join(&o.at)) {
            Ok(d) => {
                if let Some((oid, _)) = photos::lfs_pointer(&d).filter(|(oid, _)| *oid == o.sha256) {
                    r.fail(format!(
                        "{}: not fetched, a Git LFS pointer to {oid} ({})",
                        o.at, o.record
                    ));
                } else if d.len() as u64 != o.bytes || ngfxe_digest::sha256_hex(&d).to_string() != o.sha256 {
                    r.fail(format!(
                        "{}: different: {} bytes and another digest than its record's {} ({})",
                        o.at,
                        d.len(),
                        o.bytes,
                        o.record
                    ));
                } else {
                    present += 1;
                }
            }
            Err(_) => match by_digest.get(&o.sha256) {
                Some(other) => {
                    elsewhere += 1;
                    claimed.insert(other.clone());
                    r.note(format!("{}: present by its digest at {other} ({})", o.at, o.record));
                }
                None => r.fail(format!("{}: missing ({})", o.at, o.record)),
            },
        }
    }
    let stray: Vec<&&String> = unnamed.iter().filter(|f| !claimed.contains(f.as_str())).collect();
    r.note(format!(
        "{} originals recorded: {present} present, {elsewhere} present elsewhere; {} files no record names",
        originals.len(),
        stray.len()
    ));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::recorded;

    #[test]
    fn an_original_is_named_by_its_display_copy() {
        let facts = "photos:\n  - file: \"photos/back-pink.webp\"\n    original_format: \"tif\"\n    sha256: \"a\"\n    \
                     bytes: 3\n  - same_as: \"ZZ-1\"\n  - file: \"photos/lead.webp\"\n";
        let (got, problems) = recorded("dct4", "a-b1", facts).expect("parses");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].at, "dct4/a-b1/back-pink-original.tif");
        assert_eq!(problems.len(), 1, "{problems:?}");
    }
}
