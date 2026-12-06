// SPDX-License-Identifier: MPL-2.0

//! `ngfxe skin …` for `ngfxe.skin/5` packages (`docs/formats/skin.md`, `docs/architecture/apps.md#phone-skins`); the
//! flags are each command's `--help`.
//!
//! - check: the package (a folder, its `skin.json`, or a `.ngfxe-skin`) checked by `ngfxe_skin::v5::Folder::check`
//!   (the manifest, every look, view and outline, each picture's kind and pixel size, an SVG picture held to the
//!   profile, each original present or its `sha256` and `size` given). Each raster picture whose original is at hand
//!   (in the package, or in `--originals` by name) is cut out again and compared pixel for pixel; else a note. The
//!   phones in `fits` are checked against this ngfxe's faces, and each look is fitted to every registered board the
//!   package names (keys, screen, lights: `ngfxe_app_shell::skin::device_of`). Exit 0 valid with a look fitting at
//!   least one board, 3 refused. `skin.toml` and `ngfxe.skin/4` packages are refused.
//! - cutout: makes each view's picture from its original (held to its `sha256` and `size`) by its `cutout` recipe
//!   (`ngfxe_skin::v5::cutout`; decoded by `ngfxe_skin::picture`), with transparency, as a lossless WebP (a built-in
//!   package's) or a PNG as its name says. A file that already holds those pixels is kept as it is, so an optimiser's
//!   lossless pass survives. The manifest is never changed (a picture's hash and size come from its file).
//! - pack: writes `<id>.ngfxe-skin` only when the package checks; `--no-originals` leaves the originals out (the
//!   manifest still names each with its `sha256` and `size`).
//! - unpack: `<DIR>/<id>/`, checked first.
//! - import-svg: reads a view's outlines from an SVG drawing by their shapes' names (`key-5`, `cap-up_down`,
//!   `screen-main`, …: `ngfxe_skin::v5::svg::import`) against the face of the first registered board the package names,
//!   prints a line per named shape and writes `skin.json` in its canonical text (not with `--dry-run`). Exit 1 when a
//!   named shape is refused or the drawing cannot be imported.
//! - export-svg: the view's outlines as an SVG drawing sized to its picture, each a `<path>` named as the import reads
//!   it (`ngfxe_skin::v5::svg::export`), written or printed; what it could not hold is reported.

use std::path::{Path, PathBuf};

use ngfxe_host::console::{Console, To};
use ngfxe_host::files;
use ngfxe_skin::picture;
use ngfxe_skin::v5::{self, EXTENSION, Folder, MANIFEST, Package, Report, svg};

use crate::exit;

/// `ngfxe skin`'s commands.
#[derive(clap::Subcommand, Debug)]
pub(crate) enum Cmd {
    /// Check a skin package (a folder, its skin.json, or a .ngfxe-skin) and fit each look to the registered boards
    Check {
        /// The package
        #[arg(value_name = "DIR|FILE")]
        path: PathBuf,
        /// Folder of the package's external originals (by file name); each picture is re-cut and compared
        #[arg(long, value_name = "DIR")]
        originals: Option<PathBuf>,
    },
    /// Pack a package's folder into <id>.ngfxe-skin, checked first
    Pack {
        /// The package's folder
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        /// Where to write it (default: <id>.ngfxe-skin beside the folder)
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// Leave the originals out: a package that travels (the manifest still names each, with its sha256 and size)
        #[arg(long)]
        no_originals: bool,
    },
    /// Make each view's picture from its original by its cutout recipe: a WebP (or a PNG) with transparency
    Cutout {
        /// The package's folder
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        /// Only this look's views (its id)
        #[arg(long, value_name = "L")]
        look: Option<String>,
        /// Only this view (its name: front, front@open)
        #[arg(long, value_name = "V")]
        view: Option<String>,
        /// A folder of the originals the package keeps outside it, by their names
        #[arg(long, value_name = "DIR")]
        originals: Option<PathBuf>,
    },
    /// Unpack a .ngfxe-skin into <DIR>/<id>/, checked first
    Unpack {
        /// The .ngfxe-skin
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// The folder to unpack under (default: the current folder)
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
    },
    /// Read a view's outlines from an SVG drawing by their names, into the package's skin.json
    ImportSvg {
        /// The package's folder (or its skin.json)
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        /// The view: <look>/<side>, or <look>/<side>@<pose>
        #[arg(value_name = "VIEW")]
        view: String,
        /// The SVG drawing
        #[arg(value_name = "FILE.svg")]
        svg: PathBuf,
        /// Say what would change and write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Write a view's outlines as an SVG drawing sized to its picture, each a path named as the import reads it
    ExportSvg {
        /// The package (a folder, its skin.json, or a .ngfxe-skin)
        #[arg(value_name = "DIR|FILE")]
        path: PathBuf,
        /// The view: <look>/<side>, or <look>/<side>@<pose>
        #[arg(value_name = "VIEW")]
        view: String,
        /// Where to write the drawing (default: printed)
        #[arg(value_name = "OUT.svg")]
        out: Option<PathBuf>,
    },
}

/// The package at `path` (a `.ngfxe-skin`, a package's folder, or its `skin.json`), read by the app's reader
/// (`ngfxe_app_shell::skinfile`, which the desktop imports a dropped package with).
fn read(path: &Path) -> Result<(Folder, Vec<String>), String> {
    ngfxe_app_shell::skinfile::package_at(path)
}

/// What a package holds, in a few words: `picture look`, `3 looks: blue (picture), red (picture), plain (generic)`.
fn holds(p: &Package) -> String {
    match p.looks.as_slice() {
        [one] => format!("{} look", one.kind.name()),
        several => format!(
            "{} looks: {}",
            several.len(),
            several
                .iter()
                .map(|l| format!("{} ({})", l.id, l.kind.name()))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// The phones a package fits: its type designators, or every phone.
fn fits_words(p: &Package) -> String {
    if p.fits_any() {
        "every phone".to_owned()
    } else {
        p.fits.join(", ")
    }
}

/// The package with its external originals read from `dir` by name, each held to its `sha256` and `size`; what was
/// wrong or missing goes in the report.
fn with_originals(f: Folder, dir: Option<&Path>) -> (Folder, Report) {
    match dir {
        Some(d) => f.with_originals(|o| std::fs::read(d.join(&o.file)).ok()),
        None => (f, Report::default()),
    }
}

/// The registered boards with a face, in the catalogue's order, as the skins see them.
fn boards() -> Vec<(&'static str, ngfxe_skin::Device)> {
    ngfxe_catalogue::CATALOGUE
        .boards()
        .filter_map(|b| ngfxe_catalogue::face::board_face(&ngfxe_catalogue::CATALOGUE, b).ok())
        .map(|f| (f.id, ngfxe_app_shell::skin::device_of(&f)))
        .collect()
}

/// Prints the package's check, its phones and each look's fit to every registered board it names; returns whether it
/// is valid and a look fits a board.
fn report(con: &mut Console, f: &Folder, notes: &[String]) -> bool {
    let p = &f.package;
    con.line(
        To::Out,
        &format!(
            "{}: {} \u{201c}{}\u{201d}, version {}, by {}",
            p.id,
            holds(p),
            p.title,
            p.version,
            p.author
        ),
    );
    let mut r = f.check();
    r.notes.extend(notes.iter().cloned());
    let boards = boards();
    r.extend(p.check_faces(|d| boards.iter().find(|(_, x)| x.product == d).map(|(_, x)| x.clone())));
    if r.is_ok() {
        r.extend(v5::cutout::verify(f, picture::decode));
    }
    // each look: the boards it fits, and why not where it does not
    let mut fits: Vec<Vec<&str>> = vec![Vec::new(); p.looks.len()];
    let mut refused: Vec<String> = Vec::new();
    for (id, device) in &boards {
        if !p.names(device) {
            continue;
        }
        for (i, fit) in p.fit(device).into_iter().enumerate() {
            if fit.offered {
                fits[i].push(id);
            }
            for e in fit.report.errors {
                refused.push(format!("on {id}: {e}"));
            }
            for n in fit.report.notes {
                if !r.notes.contains(&n) {
                    r.notes.push(n);
                }
            }
        }
    }
    for e in &r.errors {
        con.line(To::Out, &format!("  error: {e}"));
    }
    for e in &refused {
        con.line(To::Out, &format!("  error {e}"));
    }
    for n in &r.notes {
        con.line(To::Out, &format!("  note: {n}"));
    }
    let several = p.looks.len() > 1;
    for (l, boards) in p.looks.iter().zip(&fits) {
        let who = if several { format!("`{}` ", l.id) } else { String::new() };
        if boards.is_empty() {
            con.line(
                To::Out,
                &format!(
                    "  {who}fits no registered board (it names {}): kept, and offered once a phone it fits is added",
                    fits_words(p)
                ),
            );
        } else {
            con.line(To::Out, &format!("  {who}fits {}", boards.join(", ")));
        }
    }
    let ok = r.is_ok() && fits.iter().any(|b| !b.is_empty());
    con.line(To::Out, if ok { "  valid" } else { "  NOT valid" });
    ok
}

/// `ngfxe skin …`: its exit code.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    let code = match cmd {
        Cmd::Check { path, originals } => match read(path) {
            Ok((f, mut notes)) => {
                let (f, found) = with_originals(f, originals.as_deref());
                for e in &found.errors {
                    con.line(To::Out, &format!("  error: {e}"));
                }
                notes.extend(found.notes.iter().cloned());
                if report(con, &f, &notes) && found.is_ok() {
                    exit::OK
                } else {
                    exit::REJECTED
                }
            }
            Err(e) => {
                con.line(To::Err, &format!("ngfxe skin: {e}"));
                exit::REJECTED
            }
        },
        Cmd::Pack { dir, out, no_originals } => pack(con, dir, out.as_deref(), *no_originals),
        Cmd::Unpack { file, out } => unpack(con, file, out.as_deref()),
        Cmd::Cutout {
            dir,
            look,
            view,
            originals,
        } => make_cutout(con, dir, look.as_deref(), view.as_deref(), originals.as_deref()),
        Cmd::ImportSvg {
            dir,
            view,
            svg,
            dry_run,
        } => import_svg(con, dir, view, svg, *dry_run),
        Cmd::ExportSvg { path, view, out } => export_svg(con, path, view, out.as_deref()),
    };
    con.flush();
    code
}

/// The package without its originals: each original the folder holds gets its `sha256` and `size` in the manifest,
/// computed from its file, as an external original has them (the folder is not changed).
fn travelling(f: &Folder) -> Folder {
    let sizes = f.sizes();
    let mut p = f.package.clone();
    for l in &mut p.looks {
        let Some(views) = l.views_mut() else { continue };
        for v in views {
            let Some(o) = &mut v.picture.original else { continue };
            if let (Some(sha), Some(size)) = (f.sha256(&o.file), sizes.get(&o.file)) {
                o.sha256 = Some(sha);
                o.size = Some(*size);
            }
        }
    }
    Folder::new(p, f.files.clone())
}

fn pack(con: &mut Console, dir: &Path, out: Option<&Path>, no_originals: bool) -> u8 {
    let (f, notes) = match read(dir) {
        Ok(p) => p,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::REJECTED;
        }
    };
    if !report(con, &f, &notes) {
        con.line(To::Err, "ngfxe skin: not packed: the package is not right");
        return exit::REJECTED;
    }
    let to = out.map_or_else(
        || {
            dir.parent()
                .unwrap_or(Path::new("."))
                .join(format!("{}.{EXTENSION}", f.package.id))
        },
        Path::to_path_buf,
    );
    let zip = if no_originals {
        travelling(&f).to_zip_without_originals()
    } else {
        f.to_zip()
    };
    match zip.and_then(|z| std::fs::write(&to, &z).map_err(|e| e.to_string()).map(|()| z.len())) {
        Ok(n) => {
            let left: Vec<&str> = f.package.originals().iter().map(|o| o.file.as_str()).collect();
            let without = if no_originals && !left.is_empty() {
                format!(", its originals left out: {}", left.join(", "))
            } else {
                String::new()
            };
            con.line(To::Out, &format!("packed: {} ({n} bytes{without})", to.display()));
            exit::OK
        }
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {}: {e}", to.display()));
            exit::FAILURE
        }
    }
}

fn make_cutout(con: &mut Console, dir: &Path, look: Option<&str>, view: Option<&str>, originals: Option<&Path>) -> u8 {
    let (f, _) = match read(dir) {
        Ok(p) => p,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::REJECTED;
        }
    };
    let (f, found) = with_originals(f, originals);
    if !found.is_ok() {
        con.line(To::Err, &format!("ngfxe skin: {}", found.why()));
        return exit::REJECTED;
    }
    let p = &f.package;
    // the views asked for: those of the look and the view named, else every view with a recipe
    let mut chosen: Vec<(usize, usize)> = Vec::new();
    for (i, l) in p.looks.iter().enumerate() {
        if look.is_some_and(|id| id != l.id) {
            continue;
        }
        for (j, v) in l.views().iter().enumerate() {
            if view.is_some_and(|name| name != v.name()) {
                continue;
            }
            if view.is_some() || v.picture.cutout.is_some() {
                chosen.push((i, j));
            }
        }
    }
    if chosen.is_empty() {
        let what = match (look, view) {
            (Some(l), Some(v)) => format!("the look `{l}` has no view `{v}`"),
            (Some(l), None) => format!("the look `{l}` has no view whose picture has a `cutout` recipe"),
            (None, Some(v)) => format!("no look has a view `{v}`"),
            (None, None) => "no picture has a `cutout` recipe (only raster pictures take one)".to_owned(),
        };
        con.line(To::Err, &format!("ngfxe skin: {what}"));
        return exit::REJECTED;
    }
    let several = p.looks.len() > 1 || p.looks.iter().any(|l| l.views().len() > 1);
    for (i, j) in chosen {
        let v = &p.looks[i].views()[j];
        let at = if several {
            format!("{}/{}: ", p.looks[i].id, v.name())
        } else {
            String::new()
        };
        let format = match v5::format_of(&v.picture.file) {
            Some(fm) if fm.has_transparency() => fm,
            _ => {
                con.line(
                    To::Err,
                    &format!(
                        "ngfxe skin: {at}a cutout's picture is a WebP or a PNG: name it `….webp` (it is `{}`)",
                        v.picture.file
                    ),
                );
                return exit::REJECTED;
            }
        };
        let made = match v5::cutout::make(&f, v, picture::decode) {
            Ok(m) => m,
            Err(e) => {
                con.line(To::Err, &format!("ngfxe skin: {at}{e}"));
                return exit::REJECTED;
            }
        };
        let path = dir.join(&v.picture.file);
        // a picture that already holds the recipe's pixels is kept: an optimiser may have made it smaller
        let kept = std::fs::read(&path)
            .ok()
            .is_some_and(|b| picture::decode(&b, format).is_ok_and(|p| ngfxe_skin::cutout::same(&made, &p).is_none()));
        if kept {
            con.line(To::Out, &format!("kept: {} holds the recipe's pixels", path.display()));
            continue;
        }
        // a lossless WebP or a PNG, 8 bits a sample, sRGB, deterministic
        let b = match picture::encode(&made, format) {
            Ok(b) => b,
            Err(e) => {
                con.line(To::Err, &format!("ngfxe skin: the picture: {e}"));
                return exit::FAILURE;
            }
        };
        if let Err(e) = write(&path, &b) {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::FAILURE;
        }
        con.line(
            To::Out,
            &format!(
                "written: {} ({} bytes, {} x {} pixels)",
                path.display(),
                b.len(),
                made.width,
                made.height
            ),
        );
    }
    con.flush();
    exit::OK
}

/// The folder a package's path names: the folder itself, or the one its `skin.json` is in; `None` for anything else
/// (a zipped package is not written in place).
fn folder_of(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return Some(path.to_path_buf());
    }
    (path.file_name().is_some_and(|n| n == MANIFEST)).then(|| path.parent().map(Path::to_path_buf).unwrap_or_default())
}

/// `import-svg`: its exit code.
fn import_svg(con: &mut Console, dir: &Path, view: &str, drawing: &Path, dry_run: bool) -> u8 {
    let Some(folder) = folder_of(dir) else {
        con.line(
            To::Err,
            &format!(
                "ngfxe skin: {}: import-svg needs a package folder or its skin.json",
                dir.display()
            ),
        );
        return exit::REJECTED;
    };
    let (f, _) = match read(&folder) {
        Ok(p) => p,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::REJECTED;
        }
    };
    let Some((_, face)) = boards().into_iter().find(|(_, d)| f.package.names(d)) else {
        con.line(
            To::Err,
            &format!(
                "ngfxe skin: {} names no registered phone ({}): import-svg checks shape names against that phone's keys",
                f.package.id,
                fits_words(&f.package)
            ),
        );
        return exit::FAILURE;
    };
    let bytes = match std::fs::read(drawing) {
        Ok(b) => b,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {}: {e}", drawing.display()));
            return exit::FAILURE;
        }
    };
    let imported = svg::picture_size(&f, view).and_then(|size| svg::import(&f.package, view, &bytes, size, &face));
    let imported = match imported {
        Ok(i) => i,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::FAILURE;
        }
    };
    for l in imported.lines() {
        con.line(To::Out, &l);
    }
    if !dry_run {
        let manifest = folder.join(MANIFEST);
        if let Err(e) = write(&manifest, imported.package.to_json().as_bytes()) {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::FAILURE;
        }
    }
    if imported.refused() { exit::FAILURE } else { exit::OK }
}

/// `export-svg`: its exit code.
fn export_svg(con: &mut Console, path: &Path, view: &str, out: Option<&Path>) -> u8 {
    let (f, _) = match read(path) {
        Ok(p) => p,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::REJECTED;
        }
    };
    let exported = svg::picture_size(&f, view).and_then(|size| svg::export(&f.package, view, size));
    let exported = match exported {
        Ok(x) => x,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::FAILURE;
        }
    };
    match out {
        Some(to) => {
            if let Err(e) = write(to, exported.svg.as_bytes()) {
                con.line(To::Err, &format!("ngfxe skin: {e}"));
                return exit::FAILURE;
            }
            con.line(To::Out, &format!("written: {}", to.display()));
        }
        None => con.raw(To::Out, exported.svg.as_bytes()),
    }
    for n in &exported.notes {
        con.line(To::Err, &format!("  note: {n}"));
    }
    exit::OK
}

/// Writes `bytes` as the whole of a person's file: the file as it was, or all new.
fn write(path: &Path, bytes: &[u8]) -> Result<(), files::AtomicError> {
    files::write_atomic(path, &files::sibling(path, ".tmp"), bytes)
}

fn unpack(con: &mut Console, file: &Path, out: Option<&Path>) -> u8 {
    let package = if file.is_file() {
        read(file)
    } else {
        Err(format!("{}: unpack takes a .{EXTENSION} file", file.display()))
    };
    let (f, notes) = match package {
        Ok(p) => p,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {e}"));
            return exit::REJECTED;
        }
    };
    if !report(con, &f, &notes) {
        con.line(To::Err, "ngfxe skin: not unpacked: the package is not right");
        return exit::REJECTED;
    }
    let dir = out.unwrap_or(Path::new(".")).join(&f.package.id);
    let written = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| {
        f.contents()
            .into_iter()
            .try_for_each(|(n, b)| std::fs::write(dir.join(n), b).map_err(|e| format!("{n}: {e}")))
    });
    match written {
        Ok(()) => {
            con.line(To::Out, &format!("unpacked: {}", dir.display()));
            exit::OK
        }
        Err(e) => {
            con.line(To::Err, &format!("ngfxe skin: {}: {e}", dir.display()));
            exit::FAILURE
        }
    }
}
