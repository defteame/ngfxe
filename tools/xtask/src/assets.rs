// SPDX-License-Identifier: MPL-2.0

//! `assets check --originals <dir>`: the high-resolution sources the repository records as held in **ngfxe-originals**
//! (a private repository, every picture in Git LFS: `docs/decisions.md#catalog-originals-kept-out`), checked in the
//! folder given, each by its size and SHA-256.
//!
//! **What it reads** (every record of an original ngfxe-originals holds):
//! - the catalog's pictures (`src/product-catalog/data/<generation>/<folder>/facts.yaml`, `photos`): every entry's
//!   original at `registry/originals/<generation>/<folder>/<the display copy's stem>-original.<ext>`;
//! - the built-in skin packages' views (`modules/ngfxe-assets/skins/<package>/skin.json`): each picture's `original`
//!   at `skins/<package>/<look>-<view>-original.<ext>`; a skin's record gives no byte count, so its original is held
//!   to its digest alone.
//!
//! **What it says**, for each: *present* (at its path, else at another path by its digest, so a picture a skin and the
//! catalog share is held once), *missing*, *different* (another size or digest), or *not fetched* (a Git LFS pointer:
//! `git lfs pull` in ngfxe-originals); and it notes the folder's files no record names. Missing, different and not
//! fetched are findings.
//!
//! **Never a step of the gate**: nothing in `validate`, a hook or a test reads ngfxe-originals; this command runs only
//! when a person names the folder.
//!
//! `assets attribution [--check]` ([`attribution`], a step of the gate) writes the assets' `ATTRIBUTION.tsv` from the
//! records; `skins take` ([`take`]) writes a corrected skin package back over its built-in, and the attribution with
//! it.

pub(crate) mod attribution;
pub(crate) mod take;

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_skin::v5::{Folder, MANIFEST, Package};

use crate::checks::skins::SKINS;
use crate::util::args::value;
use crate::util::report::{Print as _, Report};
use ngfxe_catalog_facts::yaml;

/// The report's name.
const NAME: &str = "assets check";
/// ngfxe-originals' folder of the catalog's originals: `registry/originals/<generation>/<folder>/`.
pub(crate) const REGISTRY: &str = "registry/originals";
/// What an original's name has before its extension: the display copy's or the view's stem, and this.
const ORIGINAL: &str = "-original";
/// A folder's notes, which no record names.
const README: &str = "README.md";

/// One source the repository records as held in ngfxe-originals: its path there (`/`-separated, from the folder's
/// root), its recorded SHA-256 and size in bytes (where its record gives one: a skin's gives none), and the record
/// that names it (for the findings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) at: String,
    pub(crate) sha256: String,
    pub(crate) bytes: Option<u64>,
    pub(crate) record: String,
}

impl Source {
    /// What its record says it is, in words: its digest, and its size where given.
    fn recorded(&self) -> String {
        match self.bytes {
            Some(b) => format!("`{}`, {b} bytes", self.sha256),
            None => format!("`{}`", self.sha256),
        }
    }

    /// Whether a file of `sha256` and `len` bytes is it.
    fn is(&self, sha256: &str, len: u64) -> bool {
        sha256 == self.sha256 && self.bytes.is_none_or(|b| b == len)
    }
}

/// What the records say: the sources, how many of each kind, and the records that name an original without its digest
/// or size (the generator's and `skins check`'s findings too; repeated here so that nothing is passed over silently).
#[derive(Debug, Default)]
pub(crate) struct Recorded {
    pub(crate) sources: Vec<Source>,
    pub(crate) catalog: usize,
    pub(crate) skins: usize,
    pub(crate) problems: Vec<String>,
}

/// `cargo xtask assets check --originals <dir>`, or `assets attribution [--check]`.
///
/// # Errors
/// The usage is wrong, the folder is not one, or a record cannot be read.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    const USAGE: &str = "usage: cargo xtask assets check --originals <dir> (ngfxe-originals' folder, e.g. \
                         ../ngfxe-originals) | assets attribution [--check]";
    if let Some(("attribution", rest)) = rest.split_first().map(|(a, r)| (a.as_str(), r)) {
        return attribution::command(root, rest);
    }
    anyhow::ensure!(rest.first().map(String::as_str) == Some("check"), "{USAGE}");
    // the folder, never the next option
    let dir = value(rest, "--originals").filter(|d| !d.starts_with("--"));
    let Some(dir) = dir else {
        anyhow::bail!("{USAGE}: the folder is named, never guessed (the repository does not depend on it)");
    };
    let recorded = recorded(root)?;
    Ok(check(Path::new(dir), &recorded)?.print())
}

/// Every source the repository's records name as held in ngfxe-originals: the catalog's, then the built-in skins'.
///
/// # Errors
/// A generation's folder or a skin package cannot be listed, or a record cannot be read or parsed.
pub(crate) fn recorded(root: &Path) -> Result<Recorded> {
    let mut out = Recorded::default();
    for generation in ngfxe_catalog_facts::GENERATIONS {
        let dir = root.join(ngfxe_catalog_facts::ROOT).join(generation);
        if !dir.is_dir() {
            continue;
        }
        let mut folders: Vec<_> = std::fs::read_dir(&dir)
            .with_context(|| format!("cannot list {}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join("facts.yaml").is_file())
            .collect();
        folders.sort();
        for f in folders {
            let folder = f.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
            let text = std::fs::read_to_string(f.join("facts.yaml"))
                .with_context(|| format!("cannot read {}", f.join("facts.yaml").display()))?;
            let (sources, problems) = catalog_sources(generation, &folder, &text)
                .map_err(|e| anyhow::anyhow!("{}/{generation}/{folder}/facts.yaml: {e}", ngfxe_catalog_facts::ROOT))?;
            out.catalog += sources.len();
            out.sources.extend(sources);
            out.problems.extend(problems);
        }
    }
    let dir = root.join(crate::checks::skins::DIR);
    if dir.is_dir() {
        let mut packages: Vec<_> = std::fs::read_dir(&dir)
            .with_context(|| format!("cannot list {}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join(MANIFEST).is_file())
            .collect();
        packages.sort();
        for p in packages {
            let path = p.join(MANIFEST);
            let bytes = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
            let (f, _) = Folder::from_files(vec![(MANIFEST.to_owned(), bytes)])
                .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
            let (sources, problems) = skin_sources(&f.package);
            out.skins += sources.len();
            out.sources.extend(sources);
            out.problems.extend(problems);
        }
    }
    Ok(out)
}

/// The sources a product folder's `facts.yaml` records: each picture's original, held outside the repository (its
/// `original_format`), at `registry/originals/<generation>/<folder>/<the display copy's stem>-original.<ext>`.
///
/// # Errors
/// The text is not the catalog's YAML.
pub(crate) fn catalog_sources(
    generation: &str,
    folder: &str,
    facts: &str,
) -> Result<(Vec<Source>, Vec<String>), String> {
    let v = yaml::parse(facts)?;
    let (mut sources, mut problems) = (Vec::new(), Vec::new());
    let Some(list) = v.get("photos") else {
        return Ok((sources, problems));
    };
    for (i, e) in list.items().iter().enumerate() {
        let record = format!(
            "{}/{generation}/{folder}/facts.yaml photos[{i}]",
            ngfxe_catalog_facts::ROOT
        );
        let text = |key: &str| e.get(key).and_then(yaml::Value::as_str);
        let Some(file) = text("file") else {
            continue; // a `same_as` entry
        };
        let Some(format) = text("original_format") else {
            problems.push(format!("{record}: `{file}` with no `original_format`"));
            continue;
        };
        // the display copy's name with `-original` before the original's own extension
        let base = file.rsplit('/').next().unwrap_or(file);
        let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
        let name = format!("{stem}{ORIGINAL}.{format}");
        let (Some(sha256), Some(bytes)) = (
            text("sha256"),
            e.get("bytes")
                .and_then(yaml::Value::as_int)
                .and_then(|n| u64::try_from(n).ok()),
        ) else {
            problems.push(format!("{record}: the original `{name}` with no `sha256` or `bytes`"));
            continue;
        };
        sources.push(Source {
            at: format!("{REGISTRY}/{generation}/{folder}/{name}"),
            sha256: sha256.to_owned(),
            bytes: Some(bytes),
            record,
        });
    }
    Ok((sources, problems))
}

/// The name a skin view's original has in ngfxe-originals: its own where it is named by the rule
/// (`<skin>-<view>-original.<ext>`), else the rule's name with its file's extension.
pub(crate) fn skin_original_name(skin: &str, view: &str, file: &str) -> String {
    let base = file.rsplit('/').next().unwrap_or(file);
    let named = base
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| stem.ends_with(ORIGINAL) && !ext.is_empty());
    if named {
        return base.to_owned();
    }
    match base.rsplit_once('.') {
        Some((_, ext)) => format!("{skin}-{view}{ORIGINAL}.{ext}"),
        None => format!("{skin}-{view}{ORIGINAL}"),
    }
}

/// The sources a built-in skin package's manifest records: each picture's original (kept outside the package), at
/// `skins/<package>/<look>-<view>-original.<ext>`.
pub(crate) fn skin_sources(p: &Package) -> (Vec<Source>, Vec<String>) {
    let (mut sources, mut problems) = (Vec::new(), Vec::new());
    for l in &p.looks {
        for v in l.views() {
            let Some(o) = &v.picture.original else { continue };
            let record = format!(
                "{}/{}/{MANIFEST} {}/{}",
                crate::checks::skins::DIR,
                p.id,
                l.id,
                v.name()
            );
            let name = skin_original_name(&l.id, &v.name(), &o.file);
            let Some(sha256) = &o.sha256 else {
                problems.push(format!("{record}: the original `{}` with no `sha256`", o.file));
                continue;
            };
            sources.push(Source {
                at: format!("{SKINS}/{}/{name}", p.id),
                sha256: sha256.clone(),
                bytes: None,
                record,
            });
        }
    }
    (sources, problems)
}

/// Every file of the folder by its `/`-separated path, but git's own (`.git/`), the dot-files (`.gitattributes`) and
/// the folders' notes ([`README`]).
fn listing(dir: &Path) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((path, rel)) = stack.pop() {
        for e in std::fs::read_dir(&path).with_context(|| format!("cannot list {}", path.display()))? {
            let e = e.with_context(|| format!("cannot list {}", path.display()))?;
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let at = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let kind = e
                .file_type()
                .with_context(|| format!("cannot read {}", e.path().display()))?;
            if kind.is_dir() {
                stack.push((e.path(), at));
            } else if name != README {
                out.insert(at);
            }
        }
    }
    Ok(out)
}

/// How a recorded source stands in the folder.
#[derive(Debug, PartialEq, Eq)]
enum Standing {
    Present,
    /// Not at its path: found again by its digest, or not.
    Missing,
    Different(String),
    NotFetched,
}

/// The source at its path, read and judged.
fn judge(path: &Path, s: &Source) -> Result<Standing> {
    if !path.is_file() {
        return Ok(Standing::Missing);
    }
    let d = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    if let Some((oid, size)) = crate::util::tree::lfs_pointer(&d) {
        return Ok(if s.is(&oid, size) {
            Standing::NotFetched
        } else {
            Standing::Different(format!("a Git LFS pointer to `{oid}` ({size} bytes)"))
        });
    }
    let sha = ngfxe_digest::sha256_hex(&d).to_string();
    Ok(if s.is(&sha, d.len() as u64) {
        Standing::Present
    } else {
        Standing::Different(format!("`{sha}`, {} bytes", d.len()))
    })
}

/// Every source checked in `dir` (ngfxe-originals' folder), and its files no record names listed.
///
/// # Errors
/// `dir` is not a folder, or a file of it cannot be read.
pub(crate) fn check(dir: &Path, recorded: &Recorded) -> Result<Report> {
    anyhow::ensure!(
        dir.is_dir(),
        "--originals {}: not a folder (ngfxe-originals' folder, e.g. ../ngfxe-originals)",
        dir.display()
    );
    let mut r = Report::new(NAME);
    for p in &recorded.problems {
        r.fail(p.clone());
    }
    let mut unrecorded = listing(dir)?;
    let mut missing = Vec::new();
    let (mut present, mut by_digest, mut different, mut not_fetched) = (0usize, 0usize, 0usize, 0usize);
    for s in &recorded.sources {
        unrecorded.remove(&s.at);
        match judge(&dir.join(&s.at), s)? {
            Standing::Present => present += 1,
            Standing::Missing => missing.push(s),
            Standing::Different(got) => {
                different += 1;
                r.fail(format!(
                    "{}: different — {got}; {} records {}",
                    s.at,
                    s.record,
                    s.recorded()
                ));
            }
            Standing::NotFetched => {
                not_fetched += 1;
                r.fail(format!(
                    "{}: not fetched — a Git LFS pointer to its recorded object (`git lfs pull` in {})",
                    s.at,
                    dir.display()
                ));
            }
        }
    }
    // a source not at its path may be held under another name: found by its digest among the files no record names,
    // each hashed once
    if !missing.is_empty() {
        let mut index: Vec<(String, u64, String)> = Vec::new();
        for at in &unrecorded {
            let d = std::fs::read(dir.join(at)).with_context(|| format!("cannot read {at} in {}", dir.display()))?;
            index.push((ngfxe_digest::sha256_hex(&d).to_string(), d.len() as u64, at.clone()));
        }
        let mut found = BTreeSet::new();
        for s in missing {
            match index.iter().find(|(sha, len, _)| s.is(sha, *len)).map(|(_, _, at)| at) {
                Some(other) => {
                    by_digest += 1;
                    found.insert(other.clone());
                    r.note(format!("{}: present by its digest at {other} ({})", s.at, s.record));
                }
                None => r.fail(format!("{}: missing — {} records {}", s.at, s.record, s.recorded())),
            }
        }
        unrecorded.retain(|at| !found.contains(at));
    }
    let n = recorded.sources.len();
    let absent = n - present - by_digest - different - not_fetched;
    r.note(format!(
        "{n} sources recorded ({} of the catalog, {} of the built-in skins): {} present{}, {absent} missing, \
         {different} different, {not_fetched} not fetched; {} file{} no record names",
        recorded.catalog,
        recorded.skins,
        present + by_digest,
        if by_digest > 0 {
            format!(" ({by_digest} by digest)")
        } else {
            String::new()
        },
        unrecorded.len(),
        if unrecorded.len() == 1 { "" } else { "s" }
    ));
    for at in &unrecorded {
        r.note(format!("{at}: no record names it"));
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ngfxe_testkit::scratch::TempDir;

    use super::{Recorded, Source, catalog_sources, check, command, recorded, skin_original_name};

    const A: &str = "1111111111111111111111111111111111111111111111111111111111111111";

    fn sha(d: &[u8]) -> String {
        ngfxe_digest::sha256_hex(d).to_string()
    }

    fn put(dir: &Path, at: &str, d: &[u8]) {
        let p = dir.join(at);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, d).expect("write");
    }

    fn source(at: &str, d: &[u8]) -> Source {
        Source {
            at: at.to_owned(),
            sha256: sha(d),
            bytes: Some(d.len() as u64),
            record: format!("the record of {at}"),
        }
    }

    fn of(sources: Vec<Source>) -> Recorded {
        Recorded {
            catalog: sources.len(),
            sources,
            ..Recorded::default()
        }
    }

    #[test]
    fn a_catalog_record_names_its_originals() {
        let facts = format!(
            "photos:\n  - file: \"dct4/1234-rm1/lead.webp\"\n    original_format: \"tif\"\n    sha256: \"{A}\"\n    \
             bytes: 12\n  - same_as: \"ZZ-1\"\n    note: \"the model's\"\n  - file: \"dct4/1234-rm1/back.webp\"\n    \
             original_format: \"eps\"\n  - file: \"dct4/1234-rm1/top.webp\"\n"
        );
        let (sources, problems) = catalog_sources("dct4", "1234-rm1", &facts).expect("parsed");
        let at: Vec<(&str, Option<u64>)> = sources.iter().map(|s| (s.at.as_str(), s.bytes)).collect();
        assert_eq!(at, [("registry/originals/dct4/1234-rm1/lead-original.tif", Some(12))]);
        assert!(sources.iter().all(|s| s.sha256 == A));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("photos[2]") && problems[0].contains("back-original.eps"));
        assert!(problems[1].contains("photos[3]") && problems[1].contains("no `original_format`"));
    }

    #[test]
    fn a_skin_original_is_named_by_the_rule() {
        assert_eq!(
            skin_original_name("grey", "front", "front.jpg"),
            "grey-front-original.jpg"
        );
        assert_eq!(
            skin_original_name("blue", "front", "front.tif"),
            "blue-front-original.tif"
        );
        assert_eq!(
            skin_original_name("blue", "left", "blue-left-original.png"),
            "blue-left-original.png"
        );
    }

    /// The repository's own records: every source has a digest and a place of its own, and both kinds are read.
    #[test]
    fn the_repository_records_its_sources_once_each() {
        let r = recorded(&crate::util::tree::repo_root()).expect("the records");
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert!(r.catalog > 0 && r.skins > 0, "{} {}", r.catalog, r.skins);
        let mut at: Vec<&str> = r.sources.iter().map(|s| s.at.as_str()).collect();
        at.sort_unstable();
        at.dedup();
        assert_eq!(at.len(), r.sources.len(), "two records name one path");
        assert!(
            r.sources.iter().all(
                |s| s.sha256.len() == 64 && (s.at.starts_with("registry/originals/") || s.at.starts_with("skins/"))
            )
        );
    }

    #[test]
    fn present_missing_different_not_fetched_and_unrecorded() {
        let scratch = TempDir::new("originals-cases").expect("scratch");
        let dir = scratch.path();
        let (a, c, d, e, f) = (&b"aaaa"[..], &b"cccc"[..], &b"dddd"[..], &b"eeee"[..], &b"ffff"[..]);
        let b = &b"bbbb"[..];
        put(dir, "registry/originals/dct4/x/a-original.jpg", a);
        // c: another size; d: the same size, another digest
        put(dir, "registry/originals/dct4/x/c-original.png", b"cc");
        put(dir, "skins/p/d-front-original.tif", b"DDDD");
        // e: not at its path, but held under another name
        put(dir, "registry/originals/dct4/y/lead-original.jpg", e);
        // f: its Git LFS pointer, not fetched
        let pointer = format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize {}\n",
            sha(f),
            f.len()
        );
        put(dir, "skins/p/f-front-original.jpg", pointer.as_bytes());
        // what no record names, and what is never a source
        put(dir, "registry/originals/dct4/z/stray-original.eps", b"zz");
        put(dir, "registry/originals/README.md", b"# notes");
        put(dir, ".gitattributes", b"*.jpg filter=lfs");
        put(dir, ".git/lfs/objects/aa/bb/x", b"an object");
        let recorded = of(vec![
            source("registry/originals/dct4/x/a-original.jpg", a),
            source("registry/originals/dct4/x/b-original.jpg", b),
            source("registry/originals/dct4/x/c-original.png", c),
            source("skins/p/d-front-original.tif", d),
            source("skins/p/e-front-original.jpg", e),
            source("skins/p/f-front-original.jpg", f),
        ]);
        let r = check(dir, &recorded).expect("checked");
        assert!(!r.ok());
        let fails = r.failures.join("\n");
        assert_eq!(r.failures.len(), 4, "{fails}");
        assert!(fails.contains("x/b-original.jpg: missing"), "{fails}");
        assert!(
            fails.contains("x/c-original.png: different") && fails.contains("2 bytes"),
            "{fails}"
        );
        assert!(fails.contains("p/d-front-original.tif: different"), "{fails}");
        assert!(fails.contains("p/f-front-original.jpg: not fetched"), "{fails}");
        let notes = r.notes.join("\n");
        assert!(
            notes.contains(
                "skins/p/e-front-original.jpg: present by its digest at registry/originals/dct4/y/lead-original.jpg"
            ),
            "{notes}"
        );
        assert!(
            notes.contains(
                "6 sources recorded (6 of the catalog, 0 of the built-in skins): 2 present (1 by digest), 1 missing, \
                 2 different, 1 not fetched; 1 file no record names"
            ),
            "{notes}"
        );
        assert!(
            notes.contains("registry/originals/dct4/z/stray-original.eps: no record names it"),
            "{notes}"
        );
        assert!(!notes.contains("README") && !notes.contains(".git"), "{notes}");
    }

    /// A skin's source, recorded by its digest alone, is held to its digest: present at its path or by it elsewhere,
    /// different where its digest differs.
    #[test]
    fn a_source_of_no_recorded_size_is_held_to_its_digest() {
        let scratch = TempDir::new("originals-digest").expect("scratch");
        let dir = scratch.path();
        let (a, b, c) = (&b"one"[..], &b"two"[..], &b"three"[..]);
        put(dir, "skins/p/a-front-original.jpg", a);
        put(dir, "skins/q/elsewhere.jpg", b);
        put(dir, "skins/p/c-front-original.jpg", b"not three");
        let digest = |at: &str, d: &[u8]| Source {
            bytes: None,
            ..source(at, d)
        };
        let recorded = of(vec![
            digest("skins/p/a-front-original.jpg", a),
            digest("skins/p/b-front-original.jpg", b),
            digest("skins/p/c-front-original.jpg", c),
        ]);
        let r = check(dir, &recorded).expect("checked");
        let fails = r.failures.join("\n");
        assert_eq!(r.failures.len(), 1, "{fails}");
        assert!(fails.contains("p/c-front-original.jpg: different"), "{fails}");
        let notes = r.notes.join("\n");
        assert!(
            notes.contains("present by its digest at skins/q/elsewhere.jpg"),
            "{notes}"
        );
    }

    #[test]
    fn every_source_present_passes() {
        let scratch = TempDir::new("originals-clean").expect("scratch");
        let dir = scratch.path();
        let (a, b) = (&b"one"[..], &b"two"[..]);
        put(dir, "registry/originals/dct4/x/lead-original.jpg", a);
        put(dir, "skins/p/main-front-original.tif", b);
        let recorded = of(vec![
            source("registry/originals/dct4/x/lead-original.jpg", a),
            source("skins/p/main-front-original.tif", b),
        ]);
        let r = check(dir, &recorded).expect("checked");
        assert!(r.ok(), "{:?}", r.failures);
        assert_eq!(
            r.notes,
            [
                "2 sources recorded (2 of the catalog, 0 of the built-in skins): 2 present, 0 missing, 0 different, 0 \
              not fetched; 0 files no record names"
            ]
        );
    }

    #[test]
    fn a_record_without_its_digest_is_a_finding() {
        let scratch = TempDir::new("originals-problem").expect("scratch");
        let dir = scratch.path();
        let recorded = Recorded {
            problems: vec!["somewhere: the original `x` with no `sha256` or `bytes`".to_owned()],
            ..Recorded::default()
        };
        let r = check(dir, &recorded).expect("checked");
        assert_eq!(r.failures.len(), 1);
    }

    #[test]
    fn the_folder_is_named_never_guessed() {
        let root = crate::util::tree::repo_root();
        let usage = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
            command(&root, &args).expect_err("a usage error").to_string()
        };
        assert!(usage(&["check"]).contains("never guessed"));
        assert!(usage(&["check", "--originals"]).contains("never guessed"));
        assert!(usage(&["list"]).starts_with("usage:"));
        let scratch = TempDir::new("originals-none").expect("scratch");
        let missing = scratch.path().join("none").to_string_lossy().into_owned();
        assert!(usage(&["check", "--originals", &missing]).contains("not a folder"));
    }
}
