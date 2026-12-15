// SPDX-License-Identifier: MPL-2.0

//! `assets attribution [--check]`: the `ATTRIBUTION.tsv` of each mounted repository that holds files not the project's
//! own, one row per such file: whose it is, where it was found and when, on what terms, and what the project did to
//! it. Made from the records that already name each file, never written by hand. In **ngfxe-assets**
//! (`modules/ngfxe-assets`):
//! - the product catalog's pictures (`product-catalog/`), each display copy by its `photos` record in the catalog's
//!   `facts.yaml`: Nokia's own pictures alone; a third-party copy is refused, its record holding no licence or
//!   permission (`THIRD_PARTY`);
//! - a built-in skin's pictures, a view's and its lights' `lit` ones, by its package's `skin.json` (its credit and
//!   year, terms or licence, sources, how it was made; its digest and size computed from the file);
//! - an archived file of the device content, by `catalogue.tsv` (its folder, provenance, size and SHA-256) and the
//!   vendor its application's `app.toml` names;
//! - a built-in sound of another's, by `sounds.json` (the author, the credit asked for, its page and source, its
//!   licence, what was changed).
//!
//! The command writes the file; `--check` holds it to the records. Every file of those parts is named by one row or is
//! the project's own (a record, a README, the licence, the notice, the takedown form, a sound the project made), every
//! row's file is there with its recorded size, and the repository holds its `LICENSE` (MPL-2.0, for the project's own
//! files there) and its `NOTICE.md`. The digests are held elsewhere (the guard's derived records, `skins check`,
//! `catalog check`): this reads no file's bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_catalog_facts::ROOT as FACTS;
use ngfxe_catalog_facts::yaml;
use ngfxe_skin::v5::{Folder, Light, MANIFEST, Rights, View, licence_page};
use ngfxe_sounds::manifest::{Item, Manifest as Sounds, Piece};

use crate::util::generated::{FileState, write_or_check};
use crate::util::report::Print as _;
use crate::util::{report::Report, tree::Source};

/// Where ngfxe-assets is mounted.
pub(crate) const ASSETS: &str = "modules/ngfxe-assets";
/// The attribution's file, in each repository's root.
pub(crate) const FILE: &str = "ATTRIBUTION.tsv";
/// The assets' part that holds the product catalog's pictures: each at `<generation>/<folder>/<file>` below it, its
/// record in the catalog's facts.
pub(crate) const PRODUCT_CATALOG: &str = "product-catalog";
/// The assets' part that holds the built-in skin packages.
const SKINS: &str = "skins";
/// The assets' part that holds the device content: what ngfxe provides to the phones that is neither their firmware
/// nor its code, a folder for each kind (the catalogue's `content`).
const DEVICE_CONTENT: &str = "device-content";
/// The assets' part that holds the built-in sounds.
const SOUNDS: &str = "sounds";
/// The built-in sounds' record of every piece and file, in their folder.
const SOUNDS_MANIFEST: &str = "sounds.json";
/// The device content's record of its archived files.
const CATALOGUE: &str = "catalogue.tsv";
/// A part's own files, by name: its records and notes, which no row names (the built-in skins' fit list among them:
/// the outlines held below the threshold, `skins/fit-list.json`).
const OWN: &[&str] = &[
    "README.md",
    "skin.json",
    "fit-list.json",
    SOUNDS_MANIFEST,
    "CREDITS.md",
    CATALOGUE,
    "cover.toml",
    "app.toml",
    ".gitattributes",
    ".gitignore",
];
/// The assets' root's own files and folders: the licence, the notes, this file, the takedown form's folder.
const OWN_ROOT: &[&str] = &[
    "LICENSE",
    "README.md",
    "NOTICE.md",
    FILE,
    ".gitattributes",
    ".gitignore",
    ".git",
    ".github",
];
/// The file's columns.
const COLUMNS: [&str; 11] = [
    "path",
    "sha256",
    "bytes",
    "kind",
    "rights_holder",
    "credit",
    "source_url",
    "archive_url",
    "date_read",
    "terms",
    "made_by_ngfxe",
];
/// The assets' file's opening lines.
const ASSETS_HEAD: &str = "# ngfxe-assets: every file here that is not the ngfxe project's own -- whose it is, where it was \
                           found and when,\n# on what terms, and what the project did to it. Made from the records (the \
                           skins' skin.json, catalogue.tsv, the sounds'\n# sounds.json, the product catalog's facts.yaml \
                           in ngfxe) by `cargo xtask assets attribution` in ngfxe; never edited\n# by hand.\n";
/// What a row says where its record says nothing of the terms.
const NO_TERMS: &str = "none recorded";
/// The catalog's kind of a picture another site published, a copy of an official one: refused, for a picture's record
/// holds no licence or permission (the schema has no field for either), and such a picture comes in only once a field
/// of the schema records the licence it is published under or the permission given.
const THIRD_PARTY: &str = "third-party copy of an official picture";

/// One row: a file of a repository, by its path from that repository's root, and what its record says of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Row {
    path: String,
    sha256: String,
    bytes: u64,
    kind: String,
    rights_holder: String,
    credit: String,
    source_url: String,
    archive_url: String,
    date_read: String,
    terms: String,
    made: String,
}

impl Row {
    /// The row as a line of the file: its cells in [`COLUMNS`]' order, each on one line and free of tabs.
    fn line(&self) -> String {
        let bytes = self.bytes.to_string();
        let cells = [
            &self.path,
            &self.sha256,
            &bytes,
            &self.kind,
            &self.rights_holder,
            &self.credit,
            &self.source_url,
            &self.archive_url,
            &self.date_read,
            &self.terms,
            &self.made,
        ];
        let cells: Vec<String> = cells
            .iter()
            .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        cells.join("\t")
    }
}

/// One repository's attribution as the records make it: where the repository is mounted, and its file's text.
struct Made {
    at: &'static str,
    text: String,
}

/// `cargo xtask assets attribution [--check]`.
///
/// # Errors
/// The usage is wrong, a record cannot be read, or a file cannot be written.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    const USAGE: &str = "usage: cargo xtask assets attribution [--check]";
    match rest {
        [] => Ok(write(root)?.print()),
        [flag] if flag == "--check" => Ok(check(root)?.print()),
        _ => anyhow::bail!("{USAGE}"),
    }
}

/// `assets attribution`: each repository's `ATTRIBUTION.tsv` written from the records (`skins take` writes it after a
/// take too).
///
/// # Errors
/// A record or a folder cannot be read, or a file cannot be written.
pub(crate) fn write(root: &Path) -> Result<Report> {
    let (report, made) = made(root)?;
    for m in made {
        write_or_check(&root.join(m.at).join(FILE), &m.text, false)?;
    }
    Ok(report)
}

/// `assets attribution --check`: the rows the records make, every file not the project's own named by one, every row's
/// file there with its size; each repository's `ATTRIBUTION.tsv` the rows' text.
///
/// # Errors
/// A record or a folder cannot be read.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let (mut r, made) = made(root)?;
    for m in made {
        if write_or_check(&root.join(m.at).join(FILE), &m.text, true)? != FileState::Current {
            r.fail(format!(
                "{}/{FILE} is not the records' (run `cargo xtask assets attribution`)",
                m.at
            ));
        }
    }
    Ok(r)
}

/// The rows the records make, held to the files: the report, and each repository's file's text.
fn made(root: &Path) -> Result<(Report, Vec<Made>)> {
    let mut r = Report::new("assets attribution");
    let listed = crate::util::tree::paths(root, Source::Worktree)?;
    let mut problems = Vec::new();
    // the assets' skins, device content, sounds and the catalog's pictures
    let mut rows = Vec::new();
    let pictures = catalog_rows(root, &mut rows, &mut problems)?;
    let skins = skin_rows(root, &mut rows, &mut problems)?;
    let content = content_rows(root, &mut rows, &mut problems)?;
    let (sounds, own_sounds) = sound_rows(root, &mut rows, &mut problems)?;
    let assets = by_path(rows, &mut problems);
    hold_assets(root, &listed, &assets, &own_sounds, &mut problems)?;
    // the repository's licence and notice
    hold_licences(root, &mut problems);
    for p in problems {
        r.fail(p);
    }
    r.note(format!(
        "{ASSETS}/{FILE}: {} rows -- {skins} skin pictures, {pictures} pictures of the product catalog, {content} \
         archived files of the device content, {sounds} files of the built-in sounds",
        assets.len()
    ));
    let made = vec![Made {
        at: ASSETS,
        text: text_of(ASSETS_HEAD, assets.values()),
    }];
    Ok((r, made))
}

/// The rows by their path, in its order; a path two records name is a problem.
fn by_path(rows: Vec<Row>, problems: &mut Vec<String>) -> BTreeMap<String, Row> {
    let mut by_path: BTreeMap<String, Row> = BTreeMap::new();
    for row in rows {
        if by_path.contains_key(&row.path) {
            problems.push(format!("{}: two records name it", row.path));
        }
        by_path.insert(row.path.clone(), row);
    }
    by_path
}

/// A file's text: its opening lines, the columns, a row a line in the paths' order.
fn text_of<'a>(head: &str, rows: impl Iterator<Item = &'a Row>) -> String {
    let mut s = String::from(head);
    s.push_str(&COLUMNS.join("\t"));
    s.push('\n');
    for row in rows {
        s.push_str(&row.line());
        s.push('\n');
    }
    s
}

/// Every row's file there (`at` its repository's mount) with its recorded size.
fn hold_rows(root: &Path, at: &str, rows: &BTreeMap<String, Row>, problems: &mut Vec<String>) {
    for row in rows.values() {
        let file = format!("{at}/{}", row.path);
        match std::fs::metadata(root.join(&file)) {
            Ok(m) if m.len() == row.bytes => {}
            Ok(m) => problems.push(format!("{file}: {} bytes; its record says {}", m.len(), row.bytes)),
            Err(_) => problems.push(format!("{file}: its record names it; it is not there")),
        }
    }
}

/// The assets: every file of each part named by a row (but the project's own: its records and notes, the sounds it made
/// itself, `own_sounds`), every archived file of the device content in a kind's folder its catalogue names, nothing at
/// the root but the parts and their notes, every row's file there with its recorded size.
fn hold_assets(
    root: &Path,
    listed: &[String],
    rows: &BTreeMap<String, Row>,
    own_sounds: &BTreeSet<String>,
    problems: &mut Vec<String>,
) -> Result<()> {
    // the kinds' folders the device content's rows name
    let kinds: BTreeSet<&str> = rows
        .keys()
        .filter_map(|p| p.strip_prefix(DEVICE_CONTENT)?.strip_prefix('/')?.split('/').next())
        .collect();
    for part in [SKINS, DEVICE_CONTENT, SOUNDS, PRODUCT_CATALOG] {
        let at = format!("{ASSETS}/{part}");
        for rel in files_of(root, listed, &at) {
            let name = rel.rsplit('/').next().unwrap_or(&rel);
            if OWN.contains(&name) || own_sounds.contains(&format!("{part}/{rel}")) {
                continue;
            }
            let segments: Vec<&str> = rel.split('/').collect();
            // of the device content only an archived file: an original (an application's) or a memory image (a cover's)
            let attributed = part != DEVICE_CONTENT || segments.contains(&"original") || segments.contains(&"memory");
            if !attributed {
                problems.push(format!("{at}/{rel}: not a file the assets hold (no record names it)"));
            } else if let Some(why) = (part == DEVICE_CONTENT).then(|| outside_kinds(&rel, &kinds)).flatten() {
                problems.push(format!("{at}/{rel}: {why}"));
            } else if !rows.contains_key(&format!("{part}/{rel}")) {
                problems.push(format!("{at}/{rel}: no row (a file of the assets no record names)"));
            }
        }
    }
    let dir = root.join(ASSETS);
    let entries = std::fs::read_dir(&dir).with_context(|| format!("cannot list {}", dir.display()))?;
    for e in entries.filter_map(Result::ok) {
        let name = e.file_name().to_string_lossy().into_owned();
        if ![SKINS, DEVICE_CONTENT, SOUNDS, PRODUCT_CATALOG].contains(&name.as_str())
            && !OWN_ROOT.contains(&name.as_str())
        {
            problems.push(format!("{ASSETS}/{name}: not one of the assets' parts or their notes"));
        }
    }
    hold_rows(root, ASSETS, rows, problems);
    Ok(())
}

/// The files git lists below `at` (a path from the root; a mounted submodule's too), each as a path from `at`.
fn files_of(root: &Path, listed: &[String], at: &str) -> Vec<String> {
    let prefix = format!("{at}/");
    let mut v: Vec<String> = listed
        .iter()
        .filter_map(|p| p.strip_prefix(&prefix))
        .filter(|rel| root.join(at).join(rel).is_file())
        .map(str::to_owned)
        .collect();
    v.sort();
    v
}

/// The catalog pictures' rows: each `facts.yaml`'s `photos` (a `same_as` entry has no file); how many.
fn catalog_rows(root: &Path, rows: &mut Vec<Row>, problems: &mut Vec<String>) -> Result<usize> {
    let before = rows.len();
    for generation in ngfxe_catalog_facts::GENERATIONS {
        let dir = root.join(FACTS).join(generation);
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
            let record = format!("{FACTS}/{generation}/{folder}/facts.yaml");
            let text =
                std::fs::read_to_string(f.join("facts.yaml")).with_context(|| format!("cannot read {record}"))?;
            match catalog_rows_of(&text) {
                Ok((r, p)) => {
                    rows.extend(r);
                    problems.extend(p.into_iter().map(|p| format!("{record}: {p}")));
                }
                Err(e) => problems.push(format!("{record}: {e}")),
            }
        }
    }
    Ok(rows.len() - before)
}

/// The rows a product folder's `facts.yaml` makes, and what its entries lack.
///
/// # Errors
/// The text is not the catalog's YAML.
fn catalog_rows_of(facts: &str) -> Result<(Vec<Row>, Vec<String>), String> {
    let v = yaml::parse(facts)?;
    let (mut rows, mut problems) = (Vec::new(), Vec::new());
    let Some(list) = v.get("photos") else {
        return Ok((rows, problems));
    };
    for (i, e) in list.items().iter().enumerate() {
        let text = |key: &str| e.get(key).and_then(yaml::Value::as_str).unwrap_or_default().to_owned();
        let file = text("file");
        if file.is_empty() {
            continue; // a `same_as` entry: the picture is another folder's
        }
        let sha256 = text("file_sha256");
        let bytes = e
            .get("file_bytes")
            .and_then(yaml::Value::as_int)
            .and_then(|n| u64::try_from(n).ok());
        let (source_url, archive_url) = (text("source_url"), text("image_url"));
        let kind = text("kind");
        if kind == THIRD_PARTY {
            problems.push(format!(
                "photos[{i}]: `{file}` is a {THIRD_PARTY}, refused: its record holds no licence or permission (the \
                 catalog's schema has no field to record either; a field of the schema comes first, then such a picture)"
            ));
            continue;
        }
        let Some((rights_holder, credit)) = picture_rights(&kind) else {
            problems.push(format!(
                "photos[{i}]: the kind `{kind}` says nothing of whose the picture is"
            ));
            continue;
        };
        let Some(bytes) = bytes.filter(|_| !sha256.is_empty()) else {
            problems.push(format!("photos[{i}]: `{file}` with no `file_sha256` or `file_bytes`"));
            continue;
        };
        if source_url.is_empty() && archive_url.is_empty() {
            problems.push(format!("photos[{i}]: `{file}` with no `source_url` or `image_url`"));
        }
        rows.push(Row {
            path: format!("{PRODUCT_CATALOG}/{file}"),
            sha256,
            bytes,
            kind: format!("catalog picture: {kind}"),
            rights_holder,
            credit,
            source_url,
            archive_url,
            date_read: text("date_read"),
            terms: Some(text("terms"))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| NO_TERMS.to_owned()),
            made: made_of_picture(e),
        });
    }
    Ok((rows, problems))
}

/// What the project did to a catalog picture, by its record (`width` and `height` the original's, `file_width` and
/// `file_height` the copy's): a WebP display copy, resized only where its long edge or its short one is not its
/// original's, and turned where its long edge runs the other way, as the catalog takes a copy of an original turned
/// upright (the catalog's picture rules). A record without both sizes is said to give none: nothing is claimed of
/// what it does not say.
fn made_of_picture(e: &yaml::Value) -> String {
    let size = |w: &str, h: &str| {
        let n = |k: &str| e.get(k).and_then(yaml::Value::as_int);
        n(w).zip(n(h))
    };
    let Some((o, c)) = size("width", "height").zip(size("file_width", "file_height")) else {
        return "a WebP display copy (its sizes not recorded)".to_owned();
    };
    let edges = |(w, h): (i64, i64)| (w.max(h), w.min(h));
    let resized = edges(o) != edges(c);
    // the copy's long edge across where the original's runs down, or down where it runs across
    let turned = (o.0 > o.1 && c.0 < c.1) || (o.0 < o.1 && c.0 > c.1);
    let turn = if c.1 > c.0 {
        "turned upright"
    } else {
        "turned on its side"
    };
    let (cw, ch, ow, oh) = (c.0, c.1, o.0, o.1);
    match (turned, resized) {
        (false, false) => "a WebP display copy at its original's size, nothing else".to_owned(),
        (false, true) => format!("resized to a WebP display copy of {cw} × {ch}, from {ow} × {oh}; nothing else"),
        (true, false) => {
            format!("{turn}, a WebP display copy of {cw} × {ch}, from {ow} × {oh}, its size kept; nothing else")
        }
        (true, true) => {
            format!("{turn} and resized to a WebP display copy of {cw} × {ch}, from {ow} × {oh}; nothing else")
        }
    }
}

/// Whose a catalog picture is and how it is credited, by its kind (the schema's): Nokia's own (`None`: a kind this does
/// not know; a third-party copy is refused before, [`THIRD_PARTY`]).
fn picture_rights(kind: &str) -> Option<(String, String)> {
    match kind {
        "Nokia press photo" | "picture from Nokia's site" => Some(("Nokia".to_owned(), "Nokia".to_owned())),
        _ => None,
    }
}

/// The built-in sounds' rows: every stored file (Ogg Opus) and its far end's frames of a piece of another's (a credited
/// one: `ngfxe_sounds::manifest::credited`), by the sounds' manifest; how many, and the files of the sounds the project
/// made itself — its own, which the manifest records and no row names.
fn sound_rows(root: &Path, rows: &mut Vec<Row>, problems: &mut Vec<String>) -> Result<(usize, BTreeSet<String>)> {
    let record = format!("{ASSETS}/{SOUNDS}/{SOUNDS_MANIFEST}");
    let text = std::fs::read_to_string(root.join(&record)).with_context(|| format!("cannot read {record}"))?;
    let mut own = BTreeSet::new();
    let m = match Sounds::parse(&text) {
        Ok(m) => m,
        Err(e) => {
            problems.push(format!("{record}: {e}"));
            return Ok((0, own));
        }
    };
    let before = rows.len();
    for item in &m.items {
        let Some(piece) = m.piece(&item.piece) else {
            problems.push(format!(
                "{record}: `{}` is made of `{}`, which is no piece",
                item.id, item.piece
            ));
            continue;
        };
        if ngfxe_sounds::manifest::credited(piece) {
            rows.extend(sound_rows_of(piece, item));
        } else {
            own.insert(format!("{SOUNDS}/{}", item.file));
            own.extend(item.frames.iter().map(|f| format!("{SOUNDS}/{}", f.file)));
        }
    }
    Ok((rows.len() - before, own))
}

/// The assets hold their licence and their notice: `LICENSE` (ngfxe's own text, MPL-2.0: the licence of the project's
/// files there) and `NOTICE.md` (whose the rest is, and the takedown).
fn hold_licences(root: &Path, problems: &mut Vec<String>) {
    let ours = std::fs::read(root.join("LICENSE")).ok();
    match std::fs::read(root.join(ASSETS).join("LICENSE")) {
        Ok(text) if Some(&text) == ours.as_ref() => {}
        Ok(_) => problems.push(format!("{ASSETS}/LICENSE: not ngfxe's LICENSE (MPL-2.0) byte for byte")),
        Err(_) => problems.push(format!(
            "{ASSETS}/LICENSE: not there (the licence of the project's own files there, MPL-2.0)"
        )),
    }
    if !root.join(ASSETS).join("NOTICE.md").is_file() {
        problems.push(format!(
            "{ASSETS}/NOTICE.md: not there (whose its files are, and the takedown)"
        ));
    }
}

/// The rows a stored sound makes: its Ogg Opus file, then each of its far end's frames, under its piece's record — the
/// author, the credit asked for, the piece's page and the file fetched (with the day), the licence, what was changed.
fn sound_rows_of(piece: &Piece, item: &Item) -> Vec<Row> {
    let (fetched, day) = piece
        .source
        .as_ref()
        .map_or((String::new(), piece.licence.read.clone()), |s| {
            (s.url.clone(), s.fetched.clone())
        });
    let base = Row {
        rights_holder: piece.author.clone(),
        // the credit its author asks for, verbatim (a public-domain or CC0 piece asks none)
        credit: if piece.credit.is_empty() {
            "none asked".to_owned()
        } else {
            piece.credit.join(" ")
        },
        source_url: piece.page.clone(),
        archive_url: fetched,
        date_read: day,
        terms: format!(
            "{} ({}), {}",
            piece.licence.spdx, piece.licence.url, piece.licence.where_
        ),
        ..Row::default()
    };
    let mut rows = vec![Row {
        path: format!("{SOUNDS}/{}", item.file),
        sha256: item.sha256.clone(),
        bytes: item.bytes,
        kind: format!("built-in sound (Ogg Opus): {} -- {}", piece.title, item.use_),
        made: item.changes.clone(),
        ..base.clone()
    }];
    for f in &item.frames {
        rows.push(Row {
            path: format!("{SOUNDS}/{}", f.file),
            sha256: f.sha256.clone(),
            bytes: f.bytes,
            kind: format!(
                "built-in sound's far-end frames ({}): {} -- {}",
                f.codec.name(),
                piece.title,
                item.use_
            ),
            made: format!("{} These frames coded by {}.", item.changes, f.by),
            ..base.clone()
        });
    }
    rows
}

/// The built-in skins' rows: each package's views' pictures, by its manifest (read by the skin crate's opener) and its
/// files; how many.
fn skin_rows(root: &Path, rows: &mut Vec<Row>, problems: &mut Vec<String>) -> Result<usize> {
    let before = rows.len();
    let skins = format!("{ASSETS}/{SKINS}");
    let dir = root.join(&skins);
    if !dir.is_dir() {
        problems.push(format!("{skins}: not there"));
        return Ok(0);
    }
    let mut packages: Vec<_> = std::fs::read_dir(&dir)
        .with_context(|| format!("cannot list {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join(MANIFEST).is_file())
        .collect();
    packages.sort();
    for p in packages {
        let (r, pr) = skin_package_rows(&skins, &p)?;
        rows.extend(r);
        problems.extend(pr);
    }
    Ok(rows.len() - before)
}

/// One built-in package's rows and what it lacks, its folder read whole by the skin crate's opener (a frame of its
/// own: a package's files are large, and clippy's stack threshold).
#[inline(never)]
fn skin_package_rows(skins: &str, p: &Path) -> Result<(Vec<Row>, Vec<String>)> {
    let id = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let at = format!("{skins}/{id}/{MANIFEST}");
    let mut files = Vec::new();
    for e in std::fs::read_dir(p).with_context(|| format!("cannot list {}", p.display()))? {
        let path = e.with_context(|| format!("cannot list {}", p.display()))?.path();
        if path.is_file() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
            let bytes = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
            files.push((format!("{id}/{name}"), bytes));
        }
    }
    Ok(match Folder::from_files(files) {
        Ok((f, _)) => {
            let (r, pr) = skin_rows_of(&f);
            (r, pr.into_iter().map(|p| format!("{at}: {p}")).collect())
        }
        Err(e) => (Vec::new(), vec![format!("{at}: {e}")]),
    })
}

/// The rows a skin package makes — each view's picture and its lights' under their rights, its digest and size computed
/// from its file — and what it lacks.
fn skin_rows_of(f: &Folder) -> (Vec<Row>, Vec<String>) {
    let (mut rows, mut problems) = (Vec::new(), Vec::new());
    for v in f.package.looks.iter().flat_map(|l| l.views()) {
        let lit = v.lights.iter().filter_map(|l| Some((l.lit.as_ref()?, lit_made(l))));
        for (pic, made) in std::iter::once((&v.picture, made_of(v))).chain(lit) {
            match (f.sha256(&pic.file), f.file(&pic.file)) {
                (Some(sha256), Some(bytes)) => rows.push(skin_row(
                    &f.package.id,
                    &pic.file,
                    &sha256,
                    bytes.len() as u64,
                    "skin picture",
                    &pic.rights,
                    match changed(&pic.rights) {
                        Some(said) => format!("{said}; {made}"),
                        None => made,
                    },
                )),
                _ => problems.push(format!("`{}` is not in the package", pic.file)),
            }
        }
    }
    (rows, problems)
}

/// A credit line without the year it ends with (`Nokia press image, 2003`: `Nokia press image`).
fn without_year(credit: &str) -> &str {
    match credit.rsplit_once(", ") {
        Some((head, year)) if year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => credit,
    }
}

/// Whose a skin's picture is, by its rights: Nokia's, for a press picture its credit says is Nokia's; whoever the
/// credit names before its licence (`A. Person / A Museum, CC BY 4.0. …`: `A. Person / A Museum`); else the credit,
/// without the year it ends with.
fn holder_of(rights: &Rights) -> String {
    let credit = without_year(&rights.credit);
    if rights.licence.is_none() && credit.contains("Nokia") {
        return "Nokia".to_owned();
    }
    // the licence as a credit writes it: "CC BY-SA 4.0" for `CC-BY-SA-4.0`
    let plain = |s: &str| s.replace('-', " ");
    let by = rights
        .licence
        .as_ref()
        .and_then(|l| plain(credit).find(&format!(", {}", plain(l))))
        .map_or(credit, |at| &credit[..at])
        .trim();
    if by.is_empty() {
        "unknown (no credit recorded)".to_owned()
    } else {
        by.to_owned()
    }
}

/// What a licensed picture's credit says was changed, after its `Changed: ` (`…, CC BY 4.0. Changed: straightened`).
fn changed(rights: &Rights) -> Option<&str> {
    rights.licence.as_ref()?;
    rights
        .credit
        .rsplit_once("Changed: ")
        .map(|(_, said)| said.trim_end_matches('.'))
}

/// A skin file's row under its picture's rights: its terms the publisher's as the package gives them, else its licence
/// with that licence's page.
fn skin_row(package: &str, file: &str, sha256: &str, bytes: u64, kind: &str, rights: &Rights, made: String) -> Row {
    let source = rights.sources.first();
    Row {
        path: format!("{SKINS}/{package}/{file}"),
        sha256: sha256.to_owned(),
        bytes,
        kind: kind.to_owned(),
        rights_holder: holder_of(rights),
        credit: rights.credit.clone(),
        source_url: source.map(|s| s.url.clone()).unwrap_or_default(),
        archive_url: source.and_then(|s| s.archive.clone()).unwrap_or_default(),
        date_read: String::new(),
        terms: match (&rights.terms, &rights.licence) {
            (Some(t), _) => t.clone(),
            (None, Some(l)) => licence_page(l).map_or_else(|| l.clone(), |page| format!("{l} ({page})")),
            (None, None) => NO_TERMS.to_owned(),
        },
        made,
    }
}

/// What the project did to a light's `lit` picture.
fn lit_made(l: &Light) -> String {
    format!(
        "the view's picture with its light `{}` on: a lossless WebP with alpha, transparent where the light changes \
         nothing",
        l.light
    )
}

/// What the project did to a view's picture, by its recipe.
fn made_of(v: &View) -> String {
    let Some(c) = &v.picture.cutout else {
        return "the view's picture as its package gives it (no recipe recorded)".to_owned();
    };
    let mut s = "cut out of its background into a lossless WebP with alpha".to_owned();
    if let Some([w, h]) = c.reduce {
        let _ = write!(s, ", reduced to {w}x{h} pixels");
    }
    if !c.shade.is_empty() {
        s.push_str(", the frame's shade laid on the screen's glass");
    }
    s
}

/// The device content's rows: each file `catalogue.tsv` records, in its kind's folder, its vendor its application's
/// `app.toml`'s; how many.
fn content_rows(root: &Path, rows: &mut Vec<Row>, problems: &mut Vec<String>) -> Result<usize> {
    let at = format!("{ASSETS}/{DEVICE_CONTENT}");
    let path = format!("{at}/{CATALOGUE}");
    let text = std::fs::read_to_string(root.join(&path)).with_context(|| format!("cannot read {path}"))?;
    let mut vendors: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut vendor_of = |content: &str, accessory: &str, app: &str| -> Option<String> {
        let record = format!("{at}/{content}/{accessory}/apps/{app}/app.toml");
        vendors
            .entry(record.clone())
            .or_insert_with(|| {
                let text = std::fs::read_to_string(root.join(&record)).ok()?;
                let v: toml::Value = toml::from_str(&text).ok()?;
                v.get("vendor").and_then(toml::Value::as_str).map(str::to_owned)
            })
            .clone()
    };
    let is_folder = |content: &str| root.join(&at).join(content).is_dir();
    let (r, p) = content_rows_of(&text, &mut vendor_of, &is_folder);
    let n = r.len();
    rows.extend(r);
    problems.extend(p.into_iter().map(|p| format!("{path}: {p}")));
    Ok(n)
}

/// Whether a catalogue's part is one folder's or file's name: a place made of such names stays in its kind's folder.
fn one_name(part: &str) -> bool {
    !part.is_empty() && !matches!(part, "." | "..") && !part.contains(['/', '\\'])
}

/// Why an archived file of the device content (`rel`, from the device content's folder) lies outside every kind's
/// folder the catalogue's rows name (`kinds`), or `None` where it is in one.
fn outside_kinds(rel: &str, kinds: &BTreeSet<&str>) -> Option<String> {
    let kind = rel.split_once('/').map_or("", |(k, _)| k);
    (!kinds.contains(kind)).then(|| {
        let named: Vec<String> = kinds.iter().map(|k| format!("{k}/")).collect();
        format!(
            "outside every kind's folder {CATALOGUE} names ({}): an archived file is in the folder its row's `content` \
             names",
            named.join(", ")
        )
    })
}

/// The rows a catalogue's text makes (`vendor_of`: an application's vendor, by its kind's folder, its accessory and its
/// slug; `is_folder`: whether a kind's folder is there), and what its rows lack — a row whose kind's folder is not
/// there, or whose place would leave that folder, among them.
fn content_rows_of(
    text: &str,
    vendor_of: &mut dyn FnMut(&str, &str, &str) -> Option<String>,
    is_folder: &dyn Fn(&str) -> bool,
) -> (Vec<Row>, Vec<String>) {
    let (mut rows, mut problems) = (Vec::new(), Vec::new());
    let mut lines = text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    let header: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
    let col = |name: &str| header.iter().position(|h| *h == name);
    let names = [
        "content",
        "accessory",
        "app",
        "file",
        "kind",
        "size",
        "sha256",
        "source_url",
        "archived_url",
        "retrieved",
    ];
    let Some(cols) = names.iter().map(|n| col(n)).collect::<Option<Vec<usize>>>() else {
        problems.push(format!("its columns are not {}", names.join(", ")));
        return (rows, problems);
    };
    for (i, l) in lines.enumerate() {
        let f: Vec<&str> = l.split('\t').collect();
        let at = |k: usize| f.get(cols[k]).copied().unwrap_or_default().trim();
        let (content, accessory, app, file, kind) = (at(0), at(1), at(2), at(3), at(4));
        let memory = app == "-";
        // each part one name, so that the place is in its kind's folder; and that folder there
        let mut parts = [content, accessory, file].into_iter().chain((!memory).then_some(app));
        if let Some(part) = parts.find(|p| !one_name(p)) {
            problems.push(format!(
                "row {}: `{file}`: `{part}` is not one folder's or file's name: its place would leave its kind's \
                 folder `{content}/`",
                i + 1
            ));
            continue;
        }
        if !is_folder(content) {
            problems.push(format!(
                "row {}: `{file}`: its kind's folder `{content}/` is not there ({DEVICE_CONTENT}/{content}/)",
                i + 1
            ));
            continue;
        }
        let Ok(bytes) = at(5).parse::<u64>() else {
            problems.push(format!("row {}: `{file}`: its size `{}` is not a number", i + 1, at(5)));
            continue;
        };
        let (path, rights_holder) = if memory {
            (
                format!("{DEVICE_CONTENT}/{content}/{accessory}/memory/{file}"),
                Some("unknown (a cover's memory image, as the cover holds it)".to_owned()),
            )
        } else {
            (
                format!("{DEVICE_CONTENT}/{content}/{accessory}/apps/{app}/original/{file}"),
                vendor_of(content, accessory, app),
            )
        };
        let Some(rights_holder) = rights_holder else {
            problems.push(format!(
                "row {}: `{file}`: {content}/{accessory}/apps/{app}/app.toml names no `vendor`",
                i + 1
            ));
            continue;
        };
        if at(6).len() != 64 || at(7).is_empty() {
            problems.push(format!("row {}: `{file}` with no SHA-256 or no source", i + 1));
            continue;
        }
        rows.push(Row {
            path,
            sha256: at(6).to_owned(),
            bytes,
            kind: format!("device content ({kind})"),
            credit: rights_holder.clone(),
            rights_holder,
            source_url: at(7).to_owned(),
            archive_url: if at(8) == "-" { String::new() } else { at(8).to_owned() },
            date_read: at(9).to_owned(),
            terms: NO_TERMS.to_owned(),
            made: "nothing: archived byte for byte".to_owned(),
        });
    }
    (rows, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_third_party_copy_is_refused_its_record_holding_no_licence_or_permission() {
        // a picture another site published, as the catalog recorded such copies: refused, and no row
        let facts = "schema: 6\n\nphotos:\n  - file: \"dct4/zz-1-zz1/lead.webp\"\n    original_held: \"local\"\n    \
                     original_format: \"jpg\"\n    view: \"front\"\n    kind: \"third-party copy of an official picture\"\n    \
                     confidence: \"high\"\n    source_url: \"https://www.shop.example/zz-1/\"\n    \
                     image_url: \"https://www.shop.example/img/zz-1.jpg\"\n    date_read: \"2026-10-09\"\n    \
                     file_sha256: \"ab\"\n    file_bytes: 12\n";
        let (rows, problems) = catalog_rows_of(facts).unwrap();
        assert!(rows.is_empty(), "{rows:?}");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with(
                "photos[0]: `dct4/zz-1-zz1/lead.webp` is a third-party copy of an official picture, refused"
            ),
            "{problems:?}"
        );
        assert!(problems[0].contains("no licence or permission"), "{problems:?}");
    }

    #[test]
    fn a_product_folders_pictures_make_rows_and_a_same_as_none() {
        let facts = "schema: 5\n\nphotos:\n  - file: \"dct4/zz-1-zz1/lead.webp\"\n    kind: \"Nokia press photo\"\n    \
                     source_url: \"http://a.example/page\"\n    image_url: \"http://a.example/a.jpg\"\n    \
                     date_read: \"2026-10-09\"\n    file_sha256: \"ab\"\n    file_bytes: 12\n  - same_as: \"ZZ-2\"\n  \
                     - file: \"dct4/zz-1-zz1/back.webp\"\n    kind: \"third-party copy of an official picture\"\n    \
                     image_url: \"https://web.archive.org/web/2005id_/http://shop.example:80/b.jpg\"\n    \
                     file_sha256: \"cd\"\n    file_bytes: 7\n  - file: \"dct4/zz-1-zz1/box.webp\"\n    kind: \"a drawing\"\n    \
                     file_sha256: \"ef\"\n    file_bytes: 1\n";
        let (rows, problems) = catalog_rows_of(facts).unwrap();
        // Nokia's own picture a row; the third-party copy refused; a kind not the schema's said so
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].path, "product-catalog/dct4/zz-1-zz1/lead.webp");
        assert_eq!((rows[0].rights_holder.as_str(), rows[0].bytes), ("Nokia", 12));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems[0].contains("third-party copy of an official picture, refused"),
            "{problems:?}"
        );
        assert!(problems[1].contains("a drawing"), "{problems:?}");
        // its record gives no terms: the row says none were recorded
        assert_eq!(rows[0].terms, NO_TERMS);
        // the terms its record gives, the row's
        let given = facts.replacen(
            "date_read: \"2026-10-09\"\n",
            "date_read: \"2026-10-09\"\n    terms: \"Press Use Only. Copyright © Nokia, 2003.\"\n",
            1,
        );
        let (rows, _) = catalog_rows_of(&given).unwrap();
        assert_eq!(rows[0].terms, "Press Use Only. Copyright © Nokia, 2003.");
    }

    #[test]
    fn a_catalog_picture_is_said_resized_only_where_its_size_changed() {
        let made = |sizes: &str| {
            let facts = format!(
                "schema: 6\n\nphotos:\n  - file: \"dct4/zz-1-zz1/lead.webp\"\n    kind: \"Nokia press photo\"\n    \
                 source_url: \"http://a.example/page\"\n    date_read: \"2026-10-09\"\n{sizes}    file_sha256: \"ab\"\n    \
                 file_bytes: 12\n"
            );
            let (rows, problems) = catalog_rows_of(&facts).unwrap();
            assert!(problems.is_empty(), "{problems:?}");
            rows[0].made.clone()
        };
        let sizes = |w: u32, h: u32, fw: u32, fh: u32| {
            format!("    width: {w}\n    height: {h}\n    file_width: {fw}\n    file_height: {fh}\n")
        };
        assert_eq!(
            made(&sizes(1024, 1536, 512, 768)),
            "resized to a WebP display copy of 512 × 768, from 1024 × 1536; nothing else"
        );
        // a copy at its original's size is no resize
        assert_eq!(
            made(&sizes(624, 1020, 624, 1020)),
            "a WebP display copy at its original's size, nothing else"
        );
        // a copy turned upright at its original's size is turned, not resized; turned and reduced, it is both
        assert_eq!(
            made(&sizes(1536, 1024, 1024, 1536)),
            "turned upright, a WebP display copy of 1024 × 1536, from 1536 × 1024, its size kept; nothing else"
        );
        assert_eq!(
            made(&sizes(1536, 1024, 512, 768)),
            "turned upright and resized to a WebP display copy of 512 × 768, from 1536 × 1024; nothing else"
        );
        assert_eq!(
            made(&sizes(1024, 1536, 768, 512)),
            "turned on its side and resized to a WebP display copy of 768 × 512, from 1024 × 1536; nothing else"
        );
        // a record that gives no sizes claims nothing of them
        assert_eq!(made(""), "a WebP display copy (its sizes not recorded)");
    }

    #[test]
    fn a_catalogues_rows_are_in_their_places_with_their_vendor() {
        let sha = "a".repeat(64);
        let text = format!(
            "content\taccessory\tapp\tfile\tkind\tsize\tsha256\tsource_url\tarchived_url\tretrieved\n\
             zz-kind\tzz-cover\tzz-app\tzz.jar\tjar\t10\t{sha}\thttp://a.example/zz.jar\t-\t2026-10-20\n\
             zz-kind\tzz-cover\t-\tzz.bin\tmemory\t20\t{sha}\thttp://a.example/zz.bin\thttp://archive.example/zz.bin\t2026-10-20\n\
             zz-other\tzz-device\tzz-app\tww.jar\tjar\t40\t{sha}\thttp://a.example/ww.jar\t-\t2026-10-20\n\
             zz-kind\tzz-cover\tno-vendor\tyy.jar\tjar\t30\t{sha}\thttp://a.example/yy.jar\t-\t2026-10-20\n\
             zz-kind\tzz-cover\tzz-app\tbad.jar\tjar\tmany\t{sha}\thttp://a.example/bad.jar\t-\t2026-10-20\n\
             zz-missing\tzz-cover\tzz-app\tvv.jar\tjar\t50\t{sha}\thttp://a.example/vv.jar\t-\t2026-10-20\n\
             zz-kind\t../zz-other\tzz-app\tuu.jar\tjar\t60\t{sha}\thttp://a.example/uu.jar\t-\t2026-10-20\n"
        );
        let mut vendor = |_: &str, _: &str, app: &str| (app == "zz-app").then(|| "Nokia".to_owned());
        let is_folder = |content: &str| matches!(content, "zz-kind" | "zz-other");
        let (rows, problems) = content_rows_of(&text, &mut vendor, &is_folder);
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert_eq!(
            rows[0].path,
            "device-content/zz-kind/zz-cover/apps/zz-app/original/zz.jar"
        );
        assert_eq!(
            (rows[0].rights_holder.as_str(), rows[0].archive_url.as_str()),
            ("Nokia", "")
        );
        assert_eq!(rows[0].kind, "device content (jar)");
        assert_eq!(rows[1].path, "device-content/zz-kind/zz-cover/memory/zz.bin");
        // the kind's folder is the row's, read from its `content`
        assert_eq!(
            rows[2].path,
            "device-content/zz-other/zz-device/apps/zz-app/original/ww.jar"
        );
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems[0].contains("names no `vendor`"), "{problems:?}");
        assert!(problems[1].contains("is not a number"), "{problems:?}");
        // a row naming a folder that is not there, and one whose place would leave its kind's folder
        assert!(
            problems[2].contains("its kind's folder `zz-missing/` is not there"),
            "{problems:?}"
        );
        assert!(
            problems[3].contains("`../zz-other` is not one folder's or file's name: its place would leave its kind's"),
            "{problems:?}"
        );
    }

    #[test]
    fn an_archived_file_outside_every_kinds_folder_is_said_so() {
        let kinds: BTreeSet<&str> = ["xpresson-shell-apps"].into_iter().collect();
        assert_eq!(
            outside_kinds("xpresson-shell-apps/zz-cover/apps/zz-app/original/zz.jar", &kinds),
            None
        );
        for rel in [
            "zz-cover/apps/zz-app/original/zz.jar",
            "zz-other/zz-cover/memory/zz.bin",
            "zz.jar",
        ] {
            let why = outside_kinds(rel, &kinds).unwrap_or_default();
            assert!(
                why.starts_with("outside every kind's folder catalogue.tsv names (xpresson-shell-apps/)"),
                "{rel}: {why}"
            );
        }
    }

    /// A package of one view and one light with its picture, as `skin.json` has it: the rows it makes.
    fn rows_of(picture: &str, lit: &str) -> Vec<Row> {
        let text = format!(
            r#"{{"schema": "ngfxe.skin/5", "id": "zz-1", "title": "t", "version": 1, "author": "a", "fits": ["ZZ-1"],
            "looks": [{{"kind": "picture", "id": "blue", "title": "Blue", "views": [{{"side": "front",
            "picture": {{"file": "blue-front.webp", {picture}, "original": {{"file": "blue-front-original.png"}},
            "cutout": {{}}}}, "frame": [0, 0, 40, 40], "lights": [{{"light": "keypad",
            "lit": {{"file": "blue-front-keypad-lit.webp", {lit}}},
            "outline": [[1, 1], [9, 1], [9, 9]]}}]}}]}}]}}"#
        );
        let files = BTreeMap::from([
            ("blue-front.webp".to_owned(), vec![1, 2, 3]),
            ("blue-front-keypad-lit.webp".to_owned(), vec![4, 5]),
        ]);
        let f = Folder::new(ngfxe_skin::v5::Package::parse(&text).expect("a manifest"), files);
        let (rows, problems) = skin_rows_of(&f);
        assert!(problems.is_empty(), "{problems:?}");
        rows
    }

    /// A picture under a licence: its maker's, its terms the licence's with its page, what its credit says was changed
    /// before what the recipe did; and its light's picture a row of its own under its own credit.
    #[test]
    fn a_licensed_skin_picture_and_its_lights_make_rows() {
        let source = r#""sources": [{"url": "https://example.org/a"}]"#;
        let rows = rows_of(
            &format!(
                r#""credit": "A. Person / A Museum, CC BY 4.0. The phone: A 1, 2001, by A Oy. Changed: straightened",
                "terms": "CC-BY: https://creativecommons.org/licenses/by/4.0/", "licence": "CC-BY-4.0", {source}"#
            ),
            &format!(r#""credit": "The light: B. Person, after Nokia's photo", "licence": "CC-BY-4.0", {source}"#),
        );
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(
            (rows[0].path.as_str(), rows[0].bytes),
            ("skins/zz-1/blue-front.webp", 3)
        );
        assert_eq!(rows[0].rights_holder, "A. Person / A Museum");
        assert_eq!(rows[0].terms, "CC-BY: https://creativecommons.org/licenses/by/4.0/");
        assert_eq!(
            rows[0].made,
            "straightened; cut out of its background into a lossless WebP with alpha"
        );
        assert_eq!(rows[0].source_url, "https://example.org/a");
        assert_eq!(
            (rows[1].path.as_str(), rows[1].bytes),
            ("skins/zz-1/blue-front-keypad-lit.webp", 2)
        );
        assert_eq!(rows[1].rights_holder, "The light: B. Person, after Nokia's photo");
        assert_eq!(
            rows[1].terms,
            "CC-BY-4.0 (https://creativecommons.org/licenses/by/4.0/)"
        );
        assert!(rows[1].made.contains("its light `keypad` on"), "{}", rows[1].made);
        // a press picture's as before: Nokia's, its terms word for word, nothing taken from its credit
        let press = r#""credit": "Nokia press image, 2003; a copy", "terms": "Press Use Only.""#;
        let rows = rows_of(press, press);
        assert_eq!(rows[0].rights_holder, "Nokia");
        assert_eq!(rows[0].terms, "Press Use Only.");
        assert_eq!(
            rows[0].made,
            "cut out of its background into a lossless WebP with alpha"
        );
    }

    #[test]
    fn the_sounds_the_project_made_are_its_own_and_no_row_names_them() {
        let root = crate::util::tree::repo_root();
        let (mut rows, mut problems) = (Vec::new(), Vec::new());
        let (n, own) = sound_rows(&root, &mut rows, &mut problems).expect("the sounds' rows");
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(n, rows.len());
        assert!(!own.is_empty() && !rows.is_empty());
        for r in &rows {
            assert!(!own.contains(&r.path), "{}", r.path);
            assert_ne!(r.rights_holder, "ngfxe", "{}", r.path);
        }
    }

    #[test]
    fn a_sound_makes_its_files_row_and_one_a_far_ends_frames_under_its_pieces_record() {
        let path = crate::util::tree::repo_root()
            .join(ASSETS)
            .join(SOUNDS)
            .join(SOUNDS_MANIFEST);
        let m = Sounds::parse(&std::fs::read_to_string(path).expect("the sounds' manifest")).expect("its text");
        let item = m
            .items
            .iter()
            .find(|i| !i.frames.is_empty())
            .expect("a sound with its frames");
        let piece = m.piece(&item.piece).expect("its piece");
        let rows = sound_rows_of(piece, item);
        assert_eq!(rows.len(), 1 + item.frames.len(), "{rows:?}");
        assert_eq!(rows[0].path, format!("sounds/{}", item.file));
        assert_eq!(
            (rows[0].bytes, rows[0].sha256.as_str()),
            (item.bytes, item.sha256.as_str())
        );
        assert_eq!(rows[1].path, format!("sounds/{}", item.frames[0].file));
        for r in &rows {
            assert_eq!(r.rights_holder, piece.author);
            assert!(r.terms.starts_with(&piece.licence.spdx), "{}", r.terms);
            assert!(r.made.starts_with(&item.changes), "{}", r.made);
        }
    }

    #[test]
    fn a_rows_cells_are_one_line_each_and_the_text_opens_with_its_columns() {
        let row = Row {
            path: "skins/zz/a.webp".to_owned(),
            terms: "Press use only.\tNot\nto be altered.".to_owned(),
            ..Row::default()
        };
        assert_eq!(row.line().split('\t').count(), COLUMNS.len());
        assert!(row.line().contains("Press use only. Not to be altered."));
        let text = text_of(ASSETS_HEAD, [row].iter());
        let columns = text.lines().find(|l| !l.starts_with('#')).unwrap();
        assert_eq!(columns, COLUMNS.join("\t"));
        assert_eq!(text.lines().filter(|l| !l.starts_with('#')).count(), 2);
    }
}
