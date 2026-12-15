// SPDX-License-Identifier: MPL-2.0

//! A package's folder: its manifest and the files it names, read from a folder's files or a `.ngfxe-skin` zip, checked
//! against its files (each picture's kind, pixel size and bytes computed from it, never written), and zipped with its
//! originals or without them. `README.md` beside a package is a repository's note and never part of it.

use std::collections::BTreeMap;

use ngfxe_digest::sha256_hex;

use super::check::{Sizes, format_of};
use super::{
    Kind, MANIFEST, MAX_FILE_BYTES, MAX_MODEL_BYTES, MAX_PACKAGE_BYTES, MAX_SHIPPED_BYTES, MAX_SVG_BYTES, OLD_MANIFEST,
    Original, Package, README, not_read, svg,
};
use crate::check::{Place, Report, ShapeKind};
use crate::image::Format;

/// A package's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Its manifest.
    pub package: Package,
    /// The manifest's text as read, or as [`Folder::new`] wrote it.
    pub text: String,
    /// The folder's name, where the files were read in one (`rh-20` of `rh-20/skin.json`): the package's id is its
    /// folder's name.
    pub dir: Option<String>,
    /// The files the manifest names that the folder holds, by name.
    pub files: BTreeMap<String, Vec<u8>>,
}

/// Files an operating system leaves in a folder or a zip, never a package's: left out without a word.
fn litter(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    name.starts_with("__MACOSX/") || base.starts_with("._") || matches!(base, ".DS_Store" | "Thumbs.db" | "desktop.ini")
}

/// Whether a file is a GLB model: its header's magic, `glTF`.
fn is_glb(b: &[u8]) -> bool {
    b.starts_with(b"glTF")
}

impl Folder {
    /// A folder of `package` and its files, the manifest written as its canonical text.
    #[must_use]
    pub fn new(package: Package, files: BTreeMap<String, Vec<u8>>) -> Folder {
        Folder {
            text: package.to_json(),
            package,
            dir: None,
            files,
        }
    }

    /// A package's folder from its files, each path relative to what was picked or dropped (`skin.json`, or
    /// `rh-20/skin.json` when the folder itself was), with notes on the files it leaves out. The manifest is found at
    /// the root or in one folder; only the files it names are kept.
    ///
    /// # Errors
    /// No manifest (a `skin.toml` alone is an older format), more than one, more bytes than a package may hold, or a
    /// manifest that does not read ([`Package::parse`]).
    #[inline(never)]
    pub fn from_files(files: Vec<(String, Vec<u8>)>) -> Result<(Folder, Vec<String>), String> {
        let files: Vec<(String, Vec<u8>)> = files
            .into_iter()
            .map(|(n, b)| (n.replace('\\', "/").trim_start_matches("./").to_owned(), b))
            .filter(|(n, _)| !litter(n))
            .collect();
        let total: usize = files.iter().map(|(_, b)| b.len()).sum();
        if total > MAX_PACKAGE_BYTES {
            return Err(format!(
                "the files hold more than {} MiB: more than a skin package may",
                MAX_PACKAGE_BYTES >> 20
            ));
        }
        let manifests: Vec<&str> = files
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| {
                *n == MANIFEST
                    || n.strip_suffix(MANIFEST)
                        .is_some_and(|d| d.ends_with('/') && d.matches('/').count() == 1)
            })
            .collect();
        let manifest_path = match manifests.as_slice() {
            [one] => (*one).to_owned(),
            [] if files.iter().any(|(n, _)| n.rsplit('/').next() == Some(OLD_MANIFEST)) => {
                return Err(not_read("ngfxe.skin/1"));
            }
            [] => return Err(format!("no {MANIFEST}: a skin package has its manifest at its root")),
            _ => {
                return Err(format!(
                    "more than one {MANIFEST} ({}): one package at a time",
                    manifests.join(", ")
                ));
            }
        };
        let prefix = manifest_path.strip_suffix(MANIFEST).unwrap_or("").to_owned();
        let mut text = None;
        let mut rest = BTreeMap::new();
        let mut notes = Vec::new();
        for (name, bytes) in files {
            if name == manifest_path {
                text = Some(String::from_utf8(bytes).map_err(|_| format!("{MANIFEST} is not UTF-8 text"))?);
            } else if let Some(n) = name.strip_prefix(&prefix).filter(|n| !n.contains('/')) {
                rest.insert(n.to_owned(), bytes);
            } else {
                notes.push(format!("{name}: not in the package's folder, left out"));
            }
        }
        let text = text.unwrap_or_default();
        let package = Package::parse(&text)?;
        let named = package.files();
        let mut kept = BTreeMap::new();
        for (n, b) in rest {
            if named.contains(&n.as_str()) {
                kept.insert(n, b);
            } else if n != README {
                notes.push(format!("{n}: the manifest does not name it, left out"));
            }
        }
        let dir = prefix.strip_suffix('/').map(str::to_owned);
        Ok((
            Folder {
                package,
                text,
                dir,
                files: kept,
            },
            notes,
        ))
    }

    /// A package's folder from a `.ngfxe-skin`.
    ///
    /// # Errors
    /// An archive that does not read, or [`Folder::from_files`]' refusals.
    pub fn from_zip(bytes: &[u8]) -> Result<(Folder, Vec<String>), String> {
        Folder::from_files(crate::zip::read(bytes)?)
    }

    /// A folder of a manifest's text and its files.
    ///
    /// # Errors
    /// A manifest that does not read.
    pub fn from_parts(text: &str, files: BTreeMap<String, Vec<u8>>) -> Result<Folder, String> {
        Ok(Folder {
            package: Package::parse(text)?,
            text: text.to_owned(),
            dir: None,
            files,
        })
    }

    /// A file's bytes, where the folder holds it.
    #[must_use]
    pub fn file(&self, name: &str) -> Option<&[u8]> {
        self.files.get(name).map(Vec::as_slice)
    }

    /// A file's SHA-256 (64 lower-case hex digits), computed from its bytes where the folder holds it.
    #[must_use]
    pub fn sha256(&self, name: &str) -> Option<String> {
        self.file(name).map(|b| sha256_hex(b).to_string())
    }

    /// The pixel size of each picture and original the folder holds whose file reads as its kind: a raster picture's
    /// from its header, an SVG picture's from the profile ([`svg::profile`]).
    #[must_use]
    pub fn sizes(&self) -> BTreeMap<String, [u16; 2]> {
        let mut out = Sizes::new();
        for (_, _, pic) in self.package.pictures() {
            let mut files = vec![pic.file.as_str()];
            files.extend(pic.original.as_ref().map(|o| o.file.as_str()));
            for f in files {
                let Some(bytes) = self.file(f) else { continue };
                let size = if super::is_svg_name(f) {
                    svg::profile(bytes).ok()
                } else {
                    raster_size(f, bytes).ok()
                };
                if let Some(s) = size {
                    out.insert(f.to_owned(), s);
                }
            }
        }
        out
    }

    /// The folder with the originals the package keeps elsewhere put beside its files (the cutout's check remakes a
    /// picture only from its original): each one `find` gives, held to its `sha256` and `size`; what was wrong is in
    /// the report (an error each), and what was not found a note each.
    #[must_use]
    pub fn with_originals(&self, find: impl Fn(&Original) -> Option<Vec<u8>>) -> (Folder, Report) {
        let mut r = Report::default();
        let mut out = self.clone();
        for o in self.package.originals() {
            if self.files.contains_key(&o.file) {
                continue;
            }
            let Some(bytes) = find(o) else {
                r.note(format!("the original {} is not at hand", o.file));
                continue;
            };
            let mut found = Report::default();
            original_is(&mut found, Place::default(), o, &bytes);
            if found.is_ok() {
                out.files.insert(o.file.clone(), bytes);
            }
            r.extend(found);
        }
        (out, r)
    }

    /// What is wrong with the package (`docs/formats/skin.md`, The check): its manifest's check with its pictures'
    /// pixel sizes, and its files against it: the id its folder's name, each picture and model present and of its kind,
    /// each SVG picture held to the profile, each original present or its `sha256` and `size` given, what a page loads
    /// within its bounds.
    #[must_use]
    #[inline(never)]
    pub fn check(&self) -> Report {
        let p = &self.package;
        let mut r = Report::default();
        if let Some(d) = &self.dir
            && *d != p.id
        {
            r.error_at(
                Place::package("id"),
                format!("the package's id `{}` is not its folder's name, `{d}`", p.id),
            );
        }
        for (li, l) in p.looks.iter().enumerate() {
            for (vi, v) in l.views().iter().enumerate() {
                let view = Place::view(li, vi);
                self.check_picture(&mut r, view.field("picture"), &v.picture.file);
                if let Some(o) = &v.picture.original {
                    let at = view.field("original");
                    match self.file(&o.file) {
                        Some(bytes) => original_is(&mut r, at, o, bytes),
                        None if o.sha256.is_none() || o.size.is_none() => r.error_at(
                            at,
                            format!(
                                "the original {} is not in the package: it gives its `sha256` and `size`",
                                o.file
                            ),
                        ),
                        None => {}
                    }
                }
                for (i, light) in v.lights.iter().enumerate() {
                    if let Some(lit) = &light.lit {
                        let at = view.shape(ShapeKind::Light, i).field("lit");
                        self.check_picture(&mut r, at, &lit.file);
                    }
                }
            }
        }
        for (li, l) in p.looks.iter().enumerate() {
            let Kind::Model { model, .. } = &l.kind else { continue };
            let at = Place::skin(li).field("model");
            match self.file(&model.file) {
                None => r.error_at(at, format!("the model {} is not in the package", model.file)),
                Some(b) if !is_glb(b) => r.error_at(at, format!("the model {} is not a GLB file", model.file)),
                Some(b) if b.len() > MAX_MODEL_BYTES => r.error_at(
                    at,
                    format!(
                        "the model {} is {} bytes: a model is {} MiB at most",
                        model.file,
                        b.len(),
                        MAX_MODEL_BYTES >> 20
                    ),
                ),
                Some(_) => {}
            }
        }
        let mut shipped = 0usize;
        for (name, bytes) in self.shipped().into_iter().filter(|(n, _)| *n != MANIFEST) {
            shipped += bytes.len();
            let raster = format_of(name).is_some();
            if raster && bytes.len() > MAX_FILE_BYTES {
                r.error(format!(
                    "{name} is {} bytes: a picture a page loads is {} MiB at most",
                    bytes.len(),
                    MAX_FILE_BYTES >> 20
                ));
            }
        }
        if shipped > MAX_SHIPPED_BYTES {
            r.error(format!(
                "a page would load {shipped} bytes of the package: {} MiB at most",
                MAX_SHIPPED_BYTES >> 20
            ));
        }
        r.extend(p.check_sized(&self.sizes()));
        r
    }

    /// A picture's file in the folder: there, and of the kind its name says, an SVG picture within its size and the
    /// profile.
    fn check_picture(&self, r: &mut Report, at: Place, file: &str) {
        match self.file(file) {
            None => r.error_at(at, format!("the picture {file} is not in the package")),
            Some(bytes) if super::is_svg_name(file) => {
                if bytes.len() > MAX_SVG_BYTES {
                    r.error_at(
                        at,
                        format!(
                            "the picture {file} is {} bytes: an SVG picture is {} MiB at most",
                            bytes.len(),
                            MAX_SVG_BYTES >> 20
                        ),
                    );
                } else if let Err(e) = svg::profile(bytes) {
                    r.error_at(at, format!("the picture {file} {e}"));
                }
            }
            Some(bytes) => {
                if let Err(e) = raster_size(file, bytes) {
                    r.error_at(at, e);
                }
            }
        }
    }

    /// What is wrong with the package to ship it with the app: [`Folder::check`] and the licence rule for the
    /// built-in packages ([`Package::check_to_ship`]: a press picture told by its rights).
    #[must_use]
    pub fn check_to_ship(&self) -> Report {
        let mut r = self.check();
        r.extend(self.package.check_to_ship());
        r
    }

    /// What is wrong with the package to export it from the app: [`Folder::check`] and the licence rule, a press
    /// picture told by its bytes alone (its computed SHA-256 one of `press`, the built-in packages' pictures, and no
    /// licence). Terms typed on a person's own picture do not make it a press picture: it leaves under a licence like
    /// any other.
    #[must_use]
    pub fn check_to_export(&self, press: &[String]) -> Report {
        let mut r = self.check();
        r.extend(
            self.package.leaving(|file, rights| {
                rights.licence.is_none() && self.sha256(file).is_some_and(|h| press.contains(&h))
            }),
        );
        r
    }

    /// The package as a `.ngfxe-skin`: the manifest, then the files it names that the folder holds.
    ///
    /// # Errors
    /// [`crate::zip::write`]'s.
    pub fn to_zip(&self) -> Result<Vec<u8>, String> {
        crate::zip::write(&self.members(true))
    }

    /// The package as a `.ngfxe-skin` that travels: its originals left out, each still named by the manifest (which
    /// then gives its `sha256` and `size`).
    ///
    /// # Errors
    /// [`crate::zip::write`]'s.
    pub fn to_zip_without_originals(&self) -> Result<Vec<u8>, String> {
        crate::zip::write(&self.members(false))
    }

    /// The package as [`Folder::to_zip`] has it, every member stored: what the apps' library exports, so a module
    /// writing it carries no deflate compressor.
    ///
    /// # Errors
    /// [`crate::zip::write_stored`]'s.
    pub fn to_stored_zip(&self) -> Result<Vec<u8>, String> {
        crate::zip::write_stored(&self.members(true))
    }

    /// The archive's members: the manifest, then the files it names that the folder holds, each once (its originals
    /// left out unless `originals`).
    fn members(&self, originals: bool) -> Vec<(&str, &[u8])> {
        let left: Vec<&str> = if originals {
            Vec::new()
        } else {
            self.package.originals().iter().map(|o| o.file.as_str()).collect()
        };
        let mut files: Vec<(&str, &[u8])> = vec![(MANIFEST, self.text.as_bytes())];
        for n in self.package.files() {
            if left.contains(&n) {
                continue;
            }
            if let Some(b) = self.files.get(n) {
                files.push((n, b));
            }
        }
        files
    }

    /// The files a page loads, the manifest first: the pictures and models, never an original.
    #[must_use]
    pub fn shipped(&self) -> Vec<(&str, &[u8])> {
        let names = self.package.shipped();
        self.contents()
            .into_iter()
            .filter(|(n, _)| *n == MANIFEST || names.contains(n))
            .collect()
    }

    /// The folder's files by name, the manifest first: what an install writes into `skins/<id>/`.
    #[must_use]
    pub fn contents(&self) -> Vec<(&str, &[u8])> {
        let mut v: Vec<(&str, &[u8])> = vec![(MANIFEST, self.text.as_bytes())];
        v.extend(self.files.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        v
    }
}

/// A raster file's pixel size, read from its header: its bytes of the kind its name says, and a size given. What is
/// wrong, in words naming it.
fn raster_size(file: &str, bytes: &[u8]) -> Result<[u16; 2], String> {
    let want = format_of(file).ok_or_else(|| format!("{file} is not a picture by its name"))?;
    match Format::sniff(bytes) {
        Some(f) if f == want => {}
        Some(f) => {
            return Err(format!(
                "{file} is a {} file, not the {} its name says",
                f.name(),
                want.name()
            ));
        }
        None => return Err(format!("{file} is not a JPEG, PNG, WebP or TIFF file")),
    }
    let [w, h] = want
        .size_of(bytes)
        .ok_or_else(|| format!("{file}'s header gives no pixel size"))?;
    match (u16::try_from(w), u16::try_from(h)) {
        (Ok(w), Ok(h)) => Ok([w, h]),
        _ => Err(format!(
            "{file} is {w} x {h} pixels: a picture is 16384 at most either way"
        )),
    }
}

/// An original's file against what the manifest says of it: of its kind, and its `sha256` and `size` where it gives
/// them.
fn original_is(r: &mut Report, at: Place, o: &Original, bytes: &[u8]) {
    match raster_size(&o.file, bytes) {
        Err(e) => r.error_at(at, e),
        Ok(got) => {
            if let Some(want) = o.size
                && want != got
            {
                r.error_at(
                    at,
                    format!(
                        "the original {} is {} x {} pixels, not the {} x {} its manifest says",
                        o.file, got[0], got[1], want[0], want[1]
                    ),
                );
            }
        }
    }
    if let Some(want) = &o.sha256 {
        let got = sha256_hex(bytes).to_string();
        if &got != want {
            r.error_at(
                at,
                format!(
                    "the original {}'s SHA-256 is {got}, not the {want} its manifest says",
                    o.file
                ),
            );
        }
    }
}
