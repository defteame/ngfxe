// SPDX-License-Identifier: MPL-2.0

//! `skins check [--originals DIR]` (`docs/architecture/apps.md#phone-skins`; `docs/formats/skin.md`, The check; the
//! fast tier): every built-in skin package under `modules/ngfxe-assets/skins/<id>/`, read with `ngfxe-skin`'s opener,
//! is checked as a package that ships (`ngfxe_skin::v5::Folder::check_to_ship`: its canonical `ngfxe.skin/5` manifest,
//! looks, views, outlines, files and each picture's rights to ship). Its folder is named by its id and holds nothing
//! its manifest does not name but its `README.md`. Each look fits every registered board the package names with no
//! fault, and every board of a product it names has a face. Each product's default skin (`default_skin`, `package/look`
//! or a package id) is a built-in picture look offered on every board of it. Every built-in picture is allowed under
//! `repo-policy.toml`'s `[derived]` rules ([`crate::checks::derived_allow`]). Each outline is scored on its picture,
//! one below the threshold refused unless placed (a side key), pinned (set by hand) or listed `low` in the fit list
//! (`skins/fit-list.yaml`, [`fit`]). Each side key is where the catalog puts it, and a picture cut from a catalog
//! picture's original carries that picture's terms ([`twins`]).
//!
//! **A built-in picture view**: its picture is `<look>-<view>.webp` (`front-open` for the view `front@open`), a
//! **lossless WebP with alpha** whose long edge is at most [`MAX_EDGE`] pixels, made from its original by its recipe.
//! The original (`sha256` and `size` given) is kept in the originals folder ([`HELD`]) as
//! `skins/<package>/<look>-<view>-original.<ext>`, or under another name there (one a skin and the catalog share is
//! held with the catalog's), never in the package's folder.
//! A light's `lit` picture is `<look>-<view>-<light>-lit.webp`, a lossless WebP with alpha ([`lit_pictures`]).
//! The pixel check (`ngfxe_skin::v5::cutout::verify`) makes a view again only with `--originals DIR`: each original
//! read there ([`Originals`]), held to its `sha256` and `size`, and the picture to it pixel for pixel. Without it each
//! view says *not made again*, a note, never a failure.
//!
//! **A family this build leaves out**: a package that fits no registered board is refused, unless every product it
//! names is in the product catalog and of a family this build registers none of (the `tiku` packages without the
//! feature `tiku`, the `wd2` ones without `wd2`; a phone of several nodes is of the family they make, `upp-omap1`).
//! That package is noted, not fitted ([`left_out`]); `validate`'s steps `features-skins-with-tiku`,
//! `features-skins-with-wd2` and `features-skins-with-upp-omap1` run this check with the family on.
//!
//! **A built-in picture view's lights lie on the phone**: every pixel a light's outline covers is opaque in the cutout,
//! or within [`LIGHT_SLACK`] pixels of it on a picture [`SLACK_PER`] pixels long, in proportion on a longer one
//! ([`slack`]): a grip's outline is drawn 2 pixels past the picture's edge, and a polygon's straight sides cut a
//! curve's corners. An outline whose glow would light the ground beside the phone is refused ([`lights_on_phone`]).
//!
//! The web build's copies read the packages through [`builtin`] too, and `skins take` ([`crate::assets::take`]) holds a
//! package to this check before it writes it over a built-in one ([`check_these`]).

pub(crate) mod fit;
pub(crate) mod originals;
pub(crate) mod schema;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ngfxe_catalogue::face::{BoardFace, KeyFunction, board_face};
use ngfxe_skin::Device;
use ngfxe_skin::picture;
use ngfxe_skin::ring::chords_contain;
use ngfxe_skin::v5::{self, Folder, Kind, MANIFEST, Package, README, View};

use crate::checks::skins::originals::Originals;
use crate::util::report::{Print as _, Report};

/// A path of the built-in packages' folder, from the workspace's root: the one place xtask spells where they are (a
/// macro, since a `const` cannot join two `&str`s).
macro_rules! skins {
    ($rest:literal) => {
        concat!("modules/ngfxe-assets/skins", $rest)
    };
}
pub(crate) use skins;

/// The built-in packages' folder.
pub(crate) const DIR: &str = skins!("");

/// Where the skins' originals are in the originals folder: `skins/<package>/`.
pub(crate) const SKINS: &str = "skins";

/// Where a built-in view's original is kept, as the findings name it: outside the repository, in the originals
/// folder's `skins/<package>/` ([`SKINS`]).
pub(crate) const HELD: &str = "the originals folder";

/// The longest edge of a built-in cutout, pixels (`docs/decisions.md#skin-cutouts`). A lossless cutout that long is
/// about 7.7 MiB (scaled from a measured 2,480 × 3,508 cutout of 5.6 MiB), under the 8 MiB a frontend loads of one file
/// (`ngfxe_skin::v5::MAX_FILE_BYTES`) and the skins' size zone; a busier picture over it is refused by both. A longer
/// original is reduced by its recipe (`cutout.reduce`); a shorter one is never enlarged.
pub(crate) const MAX_EDGE: u16 = 4096;

/// How far past the phone's edge on its picture a light's outline may reach, pixels.
pub(crate) const LIGHT_SLACK: i64 = 3;
/// The picture's long edge [`LIGHT_SLACK`] is of: the built-in press pictures' (874 × 1,240).
pub(crate) const SLACK_PER: i64 = 1240;

/// How far past the phone's edge a light's outline may reach on a picture whose long edge is `long` pixels (module
/// docs).
fn slack(long: i64) -> i64 {
    (long * LIGHT_SLACK / SLACK_PER).max(LIGHT_SLACK)
}

/// A view's name in the name of a file: `-` for its `@` and `+` (`front@open` is `front-open`), which a package's file
/// names do not take ([`v5::file_name_ok`]).
fn in_file(view: &str) -> String {
    view.replace(['@', '+'], "-")
}

/// A built-in view's names: its picture `<look>-<view>.webp`, its original's stem `<look>-<view>-original`.
fn names(look: &str, view: &str) -> (String, String) {
    let view = in_file(view);
    (format!("{look}-{view}.webp"), format!("{look}-{view}-original"))
}

/// The name of the picture a light brings in a built-in view: `<look>-<view>-<light>-lit.webp`.
fn lit_name(look: &str, view: &str, light: &str) -> String {
    format!("{look}-{}-{light}-lit.webp", in_file(view))
}

/// A built-in package as this check reads it: its folder, the package with its files, the names its folder holds
/// beside them, and its manifest's text as it is on disk.
#[derive(Clone)]
pub(crate) struct Builtin {
    /// Its folder.
    pub(crate) dir: PathBuf,
    /// The package and the files it names.
    pub(crate) folder: Folder,
    /// Every file's name in the folder.
    pub(crate) listed: Vec<String>,
    /// Its `skin.json` as it is on disk.
    pub(crate) text: String,
}

/// Every built-in package, by its folder, in the folders' order.
///
/// # Errors
/// A folder that cannot be listed, a file that cannot be read, a manifest that does not read.
pub(crate) fn builtin(root: &Path) -> Result<Vec<Builtin>> {
    let dir = root.join(DIR);
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("cannot list {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for d in dirs {
        out.push(*read_one(&d)?);
    }
    Ok(out)
}

/// One built-in package from its folder (boxed: a package with its files is large, and [`builtin`]'s frame holds
/// several), read by the skin crate's opener as `<id>/<file>`.
#[inline(never)]
fn read_one(d: &Path) -> Result<Box<Builtin>> {
    let id = d
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = std::fs::read_to_string(d.join(MANIFEST)).with_context(|| format!("{}: no {MANIFEST}", d.display()))?;
    let mut files = Vec::new();
    let mut listed = Vec::new();
    for e in std::fs::read_dir(d).with_context(|| format!("cannot list {}", d.display()))? {
        let p = e.with_context(|| format!("cannot list {}", d.display()))?.path();
        if p.is_file() {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            files.push((
                format!("{id}/{name}"),
                std::fs::read(&p).with_context(|| format!("cannot read {}", p.display()))?,
            ));
            listed.push(name);
        }
    }
    let (folder, _) = Folder::from_files(files).map_err(|e| anyhow::anyhow!("{}: {e}", d.display()))?;
    Ok(Box::new(Builtin {
        dir: d.to_path_buf(),
        folder,
        listed,
        text,
    }))
}

/// `repo-policy.toml`'s `[derived]` rules (its own frame: the policy is large, and `check`'s stays under clippy's
/// stack threshold).
#[inline(never)]
fn derived_rules(root: &Path) -> Result<crate::util::policy::Derived> {
    Ok(crate::util::policy::load(root)?.derived.clone())
}

/// A board's face as the skins see it, made as the app shell's `skin::device_of` makes it (`ngfxe_skin::Device::face`):
/// its keys with their functions in the skins' words, its screen as the display `main`, its other displays, its lights
/// and their groups (the board's: `display` and `keypad` on a board of today), its fitted accessories' drawn lights with
/// their parts and the parts it can wear, its poses. The gate does not link the shell: its build script refuses a
/// built-in package that is not right, so a broken package would stop this build too, and with it this check, which says
/// what is wrong.
fn device_of(f: &BoardFace) -> Device {
    let device = Device::face(
        f.id,
        f.product,
        f.keys
            .iter()
            .zip(&f.functions)
            .map(|(k, fs)| (*k, fs.iter().copied().map(KeyFunction::word).collect())),
        f.lcd,
        f.lights.iter().map(|l| (l.id, l.group)),
        f.drawn_lights.iter().map(|l| (l.id, l.group, l.part)),
        f.parts(),
    )
    .with_displays(f.displays.iter().skip(1).map(|d| (d.id, d.size)))
    .with_poses(f.poses.iter().map(|p| (p.id, &p.displays[..], &p.keys[..])));
    match f.glass {
        Some(glass) => device.with_cell(glass.pitch_um),
        None => device,
    }
}

/// `cargo xtask skins check [--originals DIR]`'s arguments: the originals folder, where the kept originals are read.
///
/// # Errors
/// An argument it does not take, or `--originals` without its folder.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if rest.first().map(String::as_str) == Some("fit") {
        return fit::command(root, rest);
    }
    if let [c] = rest
        && c == "schema"
    {
        return Ok(schema::check(root)?.print());
    }
    if let [c, which] = rest
        && c == "twins"
    {
        return list_twins(root, which);
    }
    const USAGE: &str = "usage: cargo xtask skins check [--originals <dir>] (the originals folder: each view made \
                         again from its kept original)";
    let assets = match rest {
        [c] if c == "check" => None,
        [c, flag, dir] if c == "check" && flag == "--originals" && !dir.starts_with("--") => Some(Path::new(dir)),
        _ => anyhow::bail!("{USAGE}"),
    };
    if let Some(d) = assets {
        anyhow::ensure!(d.is_dir(), "skins check: --originals {}: not a folder", d.display());
    }
    Ok(check(root, assets)?.print())
}

/// `cargo xtask skins check`: `assets`, the originals folder where the kept originals are read (none:
/// every view *not made again*).
///
/// # Errors
/// The packages cannot be read, or `repo-policy.toml` cannot.
pub(crate) fn check(root: &Path, assets: Option<&Path>) -> Result<Report> {
    let packages = builtin(root)?;
    // the fit list's outlines held below the threshold, read once
    let low = fit::low_list(root)?;
    let mut r = check_these(root, &packages, &[], &low, assets)?;
    for p in fit::fit_list_problems(root)? {
        r.fail(p);
    }
    r.note(format!("{} built-in packages", packages.len()));
    if assets.is_none() {
        r.note(format!(
            "the built-in views' originals are kept outside the repository, in {HELD}: `cargo xtask skins check \
             --originals <dir>` makes each view again from its own, pixel for pixel"
        ));
    }
    Ok(r)
}

/// The check of `packages`, the built-in packages as they are or would be, with `low` the fit list's
/// outlines held below the threshold: every package's own rules held for those `only` names (every one where it names
/// none), each product's default held across them all. `skins take` ([`crate::assets::take`]) holds a package it
/// would write to it with the others as they are.
///
/// # Errors
/// `repo-policy.toml` cannot be read, or a picture's records cannot.
pub(crate) fn check_these(
    root: &Path,
    packages: &[Builtin],
    only: &[&str],
    low: &fit::Low,
    assets: Option<&Path>,
) -> Result<Report> {
    let mut r = Report::new("skins check");
    let rules = derived_rules(root)?;
    // each outline once in the fit list
    for (i, n) in low.names.iter().enumerate() {
        if low.names[..i].contains(n) {
            r.fail(format!("{n}: listed twice in {}: each outline once", fit::FIT_LIST));
        }
    }
    // the catalog's facts, read once for every package: its side keys, its pictures, its products' families
    let facts = ngfxe_catalog_facts::read(root)?;
    let sides = fit::catalog_sides(&facts);
    let catalog = facts.pictures();
    let originals = assets.map(Originals::new);
    for b in packages {
        if !only.is_empty() && !only.contains(&b.folder.package.id.as_str()) {
            continue;
        }
        check_one(&mut r, root, &facts, &rules, b, originals.as_ref())?;
        // each outline scored on its own picture; each side key where the catalog puts it
        fit::check_scores(&mut r, &b.folder, low);
        fit::check_sides(&mut r, &sides, &b.folder);
        twins(&mut r, &catalog, &b.folder);
    }
    check_defaults(&mut r, packages);
    Ok(r)
}

/// Terms as a finding says them.
fn terms_words(t: Option<&str>) -> String {
    t.map_or_else(|| "none".to_owned(), |t| format!("`{t}`"))
}

/// A built-in picture cut from the original of a picture of the product catalog (by the original's SHA-256) carries
/// that picture's terms: the two are one picture.
fn twins(r: &mut Report, catalog: &[ngfxe_catalog_facts::Picture], f: &Folder) {
    let p = &f.package;
    for (li, vi, pic) in p.pictures() {
        let Some(sha) = pic.original.as_ref().and_then(|o| o.sha256.as_deref()) else {
            continue;
        };
        for c in catalog.iter().filter(|c| c.original_sha256 == sha) {
            if c.terms != pic.rights.terms {
                let look = &p.looks[li];
                r.fail(format!(
                    "{}/{}/{}: cut from the original of the product catalog's picture {}, whose terms are {}; the \
                     package records {}",
                    p.id,
                    look.id,
                    look.views()[vi].name(),
                    c.file,
                    terms_words(c.terms.as_deref()),
                    terms_words(pic.rights.terms.as_deref())
                ));
            }
        }
    }
}

/// `skins twins <sha256|picture>`: the built-in pictures cut from one original, named by its SHA-256 or by a picture of
/// the product catalog (its path in the assets' `product-catalog/`), and the catalog's pictures of it.
fn list_twins(root: &Path, which: &str) -> Result<bool> {
    let catalog = ngfxe_catalog_facts::read(root)?.pictures();
    let picture = which
        .strip_prefix(&format!("{}/", crate::util::repos::CATALOG_PICTURES))
        .unwrap_or(which);
    let sha = if which.len() == 64 && which.bytes().all(|b| b.is_ascii_hexdigit()) {
        which.to_ascii_lowercase()
    } else {
        let Some(c) = catalog.iter().find(|c| c.file == picture) else {
            anyhow::bail!("skins twins: `{which}` is neither a SHA-256 nor a picture the product catalog records");
        };
        c.original_sha256.clone()
    };
    let mut found = 0;
    for c in catalog.iter().filter(|c| c.original_sha256 == sha) {
        println!("{}/{}", crate::util::repos::CATALOG_PICTURES, c.file);
        found += 1;
    }
    for b in builtin(root)? {
        let p = &b.folder.package;
        for (li, vi, pic) in p.pictures() {
            if pic.original.as_ref().and_then(|o| o.sha256.as_deref()) == Some(sha.as_str()) {
                let look = &p.looks[li];
                println!("{DIR}/{}/{} ({}/{})", p.id, pic.file, look.id, look.views()[vi].name());
                found += 1;
            }
        }
    }
    println!("skins twins: {found} pictures of the original {sha}");
    Ok(true)
}

/// One built-in package (module docs; a frame of its own: clippy's stack threshold).
#[inline(never)]
fn check_one(
    r: &mut Report,
    root: &Path,
    facts: &ngfxe_catalog_facts::Facts,
    rules: &crate::util::policy::Derived,
    b: &Builtin,
    originals: Option<&Originals<'_>>,
) -> Result<()> {
    let registered: Vec<_> = ngfxe_catalogue::CATALOGUE.products().collect();
    let products = registered.as_slice();
    let f = &b.folder;
    let p = &f.package;
    let folder = b
        .dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // a built-in picture is in the repository by the rules' exceptions: its records allow it, under its rule (the
    // guard and the size check read them the same way) — judged as the worktree holds it
    let pictures: Vec<(String, Vec<u8>)> = p
        .files()
        .into_iter()
        .filter_map(|n| Some((format!("{DIR}/{folder}/{n}"), f.file(n)?.to_vec())))
        .collect();
    let entries: Vec<(&str, &[u8])> = pictures.iter().map(|(p, d)| (p.as_str(), d.as_slice())).collect();
    let verdicts =
        crate::checks::derived_allow::judge(&crate::checks::derived_allow::View::Worktree(root), rules, &entries)?;
    for ((path, _), v) in entries.iter().zip(verdicts) {
        if !matches!(v, crate::checks::derived_allow::Verdict::Allowed(_)) {
            r.fail(format!(
                "{path}: its records do not allow it (repo-policy.toml [derived]: the file, its bytes and its SHA-256 \
                 as a record gives them; {v:?})"
            ));
        }
    }
    if folder != p.id {
        r.fail(format!("{DIR}/{folder}: the package's id is {}", p.id));
    }
    // the manifest in its canonical text
    if p.to_json() != b.text {
        r.fail(format!(
            "{}: its {MANIFEST} is not {}'s canonical text (ngfxe_skin::v5::Package::to_json's)",
            p.id,
            v5::SCHEMA
        ));
    }
    // held as a package that leaves this ngfxe: its own check, its files, its pictures' rights to ship
    let mut dated = f.clone();
    dated.dir = Some(folder.clone());
    for e in &dated.check_to_ship().errors {
        r.fail(format!("{}: {e}", p.id));
    }
    // nothing in the folder the manifest does not name, but the repository's note
    let named = p.files();
    for n in &b.listed {
        if n != MANIFEST && n != README && !named.contains(&n.as_str()) {
            r.fail(format!("{}: {n} is in its folder but not named by its manifest", p.id));
        }
    }

    let boards = fit_boards(r, facts, p, products);
    // a built-in picture view: its picture a lossless WebP with alpha, at most 4K long, its original's
    // cutout by a recipe; its original kept in the originals folder by the rule's name
    let sizes = f.sizes();
    for l in &p.looks {
        for v in l.views() {
            photo_view(r, f, &l.id, v, sizes.get(&v.picture.file).copied());
            lit_pictures(r, f, &l.id, v);
            lights_on_phone(r, f, &l.id, v);
        }
    }
    let held = match originals {
        Some(folder) => {
            let unread = RefCell::new(None);
            let (with, found) = f.with_originals(|o| {
                folder.read(&p.id, o).unwrap_or_else(|e| {
                    unread.borrow_mut().get_or_insert(e);
                    None
                })
            });
            if let Some(e) = unread.into_inner() {
                return Err(e);
            }
            for e in found
                .errors
                .iter()
                .map(ToString::to_string)
                .chain(found.notes.iter().map(ToString::to_string))
            {
                r.fail(format!("{}: in {HELD}: {e}", p.id));
            }
            with
        }
        None => f.clone(),
    };
    let v = v5::cutout::verify(&held, picture::decode);
    for e in &v.errors {
        r.fail(format!("{}: {e}", p.id));
    }
    for n in &v.notes {
        r.note(format!("{}: {n}", p.id));
    }
    let keys: usize = p.looks.iter().flat_map(|l| l.views()).map(|v| v.keys.len()).sum();
    let views: usize = p.looks.iter().map(|l| l.views().len()).sum();
    r.note(format!(
        "{}: {} look(s) ({}), {views} view(s), {boards} board(s), {keys} key outline(s)",
        p.id,
        p.looks.len(),
        p.looks
            .iter()
            .map(|l| format!("{} {}", l.id, l.kind.name()))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    Ok(())
}

/// The phones a package fits, in words: its designators, or every phone.
fn fits_words(p: &Package) -> String {
    if p.fits_any() {
        "every phone".to_owned()
    } else {
        p.fits.join(", ")
    }
}

/// Every look fitted to every registered board the package names, and a registered product it names having a face on
/// every board; a package that fits no registered board refused, or noted where its products' family is one this build
/// leaves out ([`left_out`]); the number of boards fitted (a frame of its own: clippy's stack threshold).
#[inline(never)]
fn fit_boards(
    r: &mut Report,
    facts: &ngfxe_catalog_facts::Facts,
    p: &Package,
    products: &[&ngfxe_desc::Product],
) -> usize {
    // every look fits every board the package names; a registered product it names has a face on every board
    let mut boards = 0;
    for product in products {
        let named = p.fits.iter().any(|d| d == product.designator);
        for b in product.boards {
            let f = match board_face(&ngfxe_catalogue::CATALOGUE, b) {
                Ok(f) => f,
                Err(why) => {
                    if named {
                        r.fail(format!("{}: it names {}, and {why}", p.id, product.designator));
                    }
                    continue;
                }
            };
            let device = device_of(&f);
            if !p.names(&device) {
                continue;
            }
            boards += 1;
            for fit in p.fit(&device) {
                for e in &fit.report.errors {
                    r.fail(format!("{}/{} on {}: {e}", p.id, fit.look, b.id));
                }
            }
        }
    }
    if boards == 0 {
        let built: Vec<&str> = ngfxe_catalogue::CATALOGUE.families.iter().map(|f| f.name).collect();
        match left_out(facts, p, &built) {
            Some(families) => r.note(format!(
                "{}: it fits {}, of the family {} this build does not register: fitted where the family is on \
                 (`validate`'s step features-skins-with-{})",
                p.id,
                fits_words(p),
                families.join(", "),
                families.join(", features-skins-with-")
            )),
            None => r.fail(format!("{}: it fits no registered board ({})", p.id, fits_words(p))),
        }
    }
    boards
}

/// The families a package's products are of, where every product it names is one the product catalog holds and of a
/// family `built` — the families this build registers — does not hold; `None` otherwise: a product the
/// catalog does not hold, one of a family `built` holds, `["*"]`, or no product.
fn left_out(facts: &ngfxe_catalog_facts::Facts, p: &Package, built: &[&str]) -> Option<Vec<String>> {
    if p.fits.is_empty() || p.fits_any() {
        return None;
    }
    let mut families: Vec<String> = Vec::new();
    for d in &p.fits {
        let family = family_of(facts.folder_of(d)?.facts.get("summary")?);
        if family.is_empty() || family == "unknown" || built.contains(&family.as_str()) {
            return None;
        }
        if !families.contains(&family) {
            families.push(family);
        }
    }
    Some(families)
}

/// The family a product is of, by its catalog summary: a product of several nodes is of the family they make, named by
/// them in their order as the registry names it (`upp-omap1`); any other is of its `family`.
fn family_of(summary: &ngfxe_yaml::Value) -> String {
    let nodes = summary.texts("nodes");
    if nodes.len() > 1 {
        nodes.join("-")
    } else {
        summary.text("family").to_owned()
    }
}

/// A built-in picture view's rules: its picture `<look>-<view>.webp`, a lossless WebP whose long edge is
/// [`MAX_EDGE`] at most (`size`, read from its file), made from its original by a recipe; its original kept in
/// the originals folder ([`HELD`]) — not in the package — by the name `<look>-<view>-original.<ext>`.
fn photo_view(r: &mut Report, f: &Folder, look: &str, v: &View, size: Option<[u16; 2]>) {
    let at = format!("{}/{look}: the view {}", f.package.id, v.name());
    let (picture, stem) = names(look, &v.name());
    let p = &v.picture;
    if p.file != picture {
        r.fail(format!("{at}: its picture is named `{picture}`, not `{}`", p.file));
    }
    if !lossless_webp(f, &p.file) {
        r.fail(format!(
            "{at}: its picture is a lossless WebP with an alpha channel (a `.webp`, a VP8L image: \
             `docs/decisions.md#skin-cutouts`)"
        ));
    }
    if let Some(size) = size
        && size.iter().any(|&n| n > MAX_EDGE)
    {
        r.fail(format!(
            "{at}: its picture is {} x {} pixels: a built-in cutout is {MAX_EDGE} pixels long at most (reduce the \
             original: `cutout.reduce`)",
            size[0], size[1]
        ));
    }
    if p.cutout.is_none() {
        r.fail(format!(
            "{at}: its picture is cut out of its original by a recipe (`cutout`: `docs/decisions.md#skin-cutouts`)"
        ));
    }
    match &p.original {
        None => r.fail(format!("{at}: its original is recorded (`original`, kept in {HELD})")),
        Some(o) => {
            if f.files.contains_key(&o.file) {
                r.fail(format!(
                    "{at}: its original {} is kept outside the repository, in {HELD} (skins/{}/), its `sha256` and \
                     `size` given: not in the package's folder",
                    o.file, f.package.id
                ));
            }
            let named = o
                .file
                .rsplit_once('.')
                .is_some_and(|(s, ext)| s == stem && !ext.is_empty());
            if !named {
                r.fail(format!(
                    "{at}: its original is named `{stem}.<ext>` in {HELD}, not `{}`",
                    o.file
                ));
            }
        }
    }
}

/// Whether a picture of a package is a lossless WebP with an alpha channel (a `.webp`, a VP8L image).
fn lossless_webp(f: &Folder, file: &str) -> bool {
    v5::format_of(file) == Some(ngfxe_skin::Format::Webp)
        && f.file(file).and_then(ngfxe_skin::image::webp_lossless) == Some(true)
}

/// A picture of a package, decoded; none where it is not in the package or does not decode.
fn decoded(f: &Folder, file: &str) -> Option<ngfxe_skin::image::Picture> {
    picture::decode(f.file(file)?, v5::format_of(file)?).ok()
}

/// A built-in picture view's lights that bring a picture ([`v5::Light::lit`]): it has the rule's name ([`lit_name`]),
/// it is a lossless WebP with alpha, and it paints on the phone alone: no pixel of it more opaque than the view's
/// picture there, so nothing of it lies over a screen or beside the phone.
fn lit_pictures(r: &mut Report, f: &Folder, look: &str, v: &View) {
    for l in &v.lights {
        let Some(lit) = &l.lit else { continue };
        let at = format!("{}/{look}: the view {}: the light {}", f.package.id, v.name(), l.light);
        let name = lit_name(look, &v.name(), &l.light);
        if lit.file != name {
            r.fail(format!("{at}: its picture is named `{name}`, not `{}`", lit.file));
        }
        if !lossless_webp(f, &lit.file) {
            r.fail(format!(
                "{at}: its picture is a lossless WebP with an alpha channel (a `.webp`, a VP8L image)"
            ));
        }
        let (Some(phone), Some(over)) = (decoded(f, &v.picture.file), decoded(f, &lit.file)) else {
            continue;
        };
        // another size than the view's picture is the package's own check's to say
        if (phone.width, phone.height) != (over.width, over.height) {
            continue;
        }
        let off = over.alpha.iter().zip(&phone.alpha).filter(|(o, p)| o > p).count();
        if off > 0 {
            r.fail(format!(
                "{at}: its picture paints off the phone: {off} of its pixels are more opaque than the view's picture \
                 {} there",
                v.picture.file
            ));
        }
    }
}

/// A built-in picture view's lights on the phone: each light's outline, pixel by pixel, on the
/// picture's opaque pixels or within [`slack`] of one; the pixels past it counted and refused. A picture that does not
/// decode is `photo_view`'s and the cutout check's to say.
fn lights_on_phone(r: &mut Report, f: &Folder, look: &str, v: &View) {
    if v.lights.is_empty() {
        return;
    }
    let Some(pic) = decoded(f, &v.picture.file) else { return };
    let (w, h) = (pic.width as i64, pic.height as i64);
    let k = slack(w.max(h));
    let opaque = |x: i64, y: i64| {
        (0..w).contains(&x)
            && (0..h).contains(&y)
            && usize::try_from(y * w + x)
                .ok()
                .and_then(|i| pic.alpha.get(i))
                .is_none_or(|a| *a >= 128)
    };
    let near =
        |x: i64, y: i64| (-k..=k).any(|dy| (-k..=k).any(|dx| dx * dx + dy * dy <= k * k && opaque(x + dx, y + dy)));
    for light in &v.lights {
        let Some([l, t, rr, b]) = light.outline.bounds() else {
            continue;
        };
        let chords = light.outline.chords();
        #[allow(clippy::cast_possible_truncation, reason = "a picture's pixels: within i64")]
        let (x0, y0, x1, y1) = (l.floor() as i64, t.floor() as i64, rr.ceil() as i64, b.ceil() as i64);
        let (mut covered, mut off) = (0u64, 0u64);
        for y in y0..y1 {
            for x in x0..x1 {
                #[allow(clippy::cast_precision_loss, reason = "a picture's pixels: within f64's integers")]
                if chords_contain(&chords, x as f64 + 0.5, y as f64 + 0.5) {
                    covered += 1;
                    off += u64::from(!near(x, y));
                }
            }
        }
        if off > 0 {
            r.fail(format!(
                "{}/{look}: the view {}: the light {}'s outline lies off the phone on its picture: {off} of its \
                 {covered} pixels farther than {k} pixels from the phone (trace it on the picture's own {})",
                f.package.id,
                v.name(),
                light.light,
                v.picture.file
            ));
        }
    }
}

/// Each product's default: a built-in picture look offered on every board of it.
#[inline(never)]
fn check_defaults(r: &mut Report, packages: &[Builtin]) {
    let registered: Vec<_> = ngfxe_catalogue::CATALOGUE.products().collect();
    let products = registered.as_slice();
    // each product's default: a built-in picture look offered on every board of it (none: the Generic phone)
    for product in products {
        let Some(reference) = product.default_skin else {
            r.note(format!("{}: the Generic phone by default", product.designator));
            continue;
        };
        let (package, look) = reference
            .split_once('/')
            .map_or((reference, None), |(a, b)| (a, Some(b)));
        let Some(b) = packages.iter().find(|b| b.folder.package.id == package) else {
            r.fail(format!(
                "{}: its default skin {reference} is no built-in package's",
                product.designator
            ));
            continue;
        };
        let p = &b.folder.package;
        let Some(l) = (match look {
            Some(id) => p.look(id),
            None => p.looks.first(),
        }) else {
            r.fail(format!(
                "{}: its default skin {reference}: {package} has no such look",
                product.designator
            ));
            continue;
        };
        if !matches!(l.kind, Kind::Picture { .. }) {
            r.fail(format!(
                "{}: its default skin {reference} is not a picture look",
                product.designator
            ));
            continue;
        }
        for board in product.boards {
            let Ok(f) = board_face(&ngfxe_catalogue::CATALOGUE, board) else {
                continue;
            };
            let device = device_of(&f);
            let offered = p
                .fit(&device)
                .into_iter()
                .find(|fit| fit.look == l.id)
                .is_some_and(|fit| fit.offered);
            if !offered {
                r.fail(format!(
                    "{}: its default skin {reference} does not fit {}",
                    product.designator, board.id
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An outline the fit list holds twice is refused, as each outline is listed once.
    #[test]
    fn the_fit_list_holds_each_outline_once() {
        let root = crate::util::tree::repo_root();
        let packages = builtin(&root).unwrap();
        let mut low = fit::low_list(&root).unwrap();
        let first = low.names[0].clone();
        low.names.push(first.clone());
        let only = first.split('/').next().unwrap();
        let r = check_these(&root, &packages, &[only], &low, None).unwrap();
        assert!(
            r.failures.iter().any(|f| f.contains(&format!("{first}: listed twice"))),
            "{:?}",
            r.failures
        );
    }

    /// A built-in picture cut from the original of a catalog picture carries that picture's terms: the built-in ones
    /// do, and the same picture with other terms in the catalog is refused.
    #[test]
    fn a_picture_of_a_catalog_original_carries_its_terms() {
        let root = crate::util::tree::repo_root();
        let packages = builtin(&root).unwrap();
        let catalog = ngfxe_catalog_facts::read(&root).unwrap().pictures();
        let (b, sha) = packages
            .iter()
            .find_map(|b| {
                b.folder.package.pictures().find_map(|(_, _, p)| {
                    let sha = p.original.as_ref()?.sha256.clone()?;
                    catalog.iter().any(|c| c.original_sha256 == sha).then_some((b, sha))
                })
            })
            .expect("a built-in picture of a catalog original");
        let mut r = Report::new("t");
        twins(&mut r, &catalog, &b.folder);
        assert!(r.ok(), "{:?}", r.failures);
        let changed: Vec<ngfxe_catalog_facts::Picture> = catalog
            .iter()
            .map(|c| {
                let mut c = c.clone();
                if c.original_sha256 == sha {
                    c.terms = Some("other words".to_owned());
                }
                c
            })
            .collect();
        twins(&mut r, &changed, &b.folder);
        assert!(
            r.failures.iter().any(|f| f.contains("`other words`")),
            "{:?}",
            r.failures
        );
    }

    #[test]
    fn the_built_in_packages_check() {
        let r = check(&crate::util::tree::repo_root(), None).unwrap();
        assert!(r.ok(), "{:?}", r.failures);
        assert!(
            r.notes.iter().any(|n| n.contains("not made again")),
            "without the originals folder each view says so: {:?}",
            r.notes
        );
    }

    /// The first product the catalog holds (its folders in order) whose family is a known one `built` does not hold:
    /// its designator and its family.
    fn a_product_outside(facts: &ngfxe_catalog_facts::Facts, built: &[&str]) -> (String, String) {
        for f in &facts.folders {
            let sum = f.facts.get("summary").expect("a summary");
            let family = family_of(sum);
            if !family.is_empty() && family != "unknown" && !built.contains(&family.as_str()) {
                return (sum.text("designator").to_owned(), family);
            }
        }
        panic!("the catalog holds no product outside the build's families");
    }

    /// A package fitted nowhere is noted only where every product it names is the catalog's and of a family the
    /// build leaves out — not once that family is built; never a product of a family the build registers, a designator
    /// the catalog does not hold, or a package for every phone. The products are found, not named: a catalog
    /// product of a family this build lacks, and the catalog's first registered product.
    #[test]
    fn a_family_left_out_is_noted_and_nothing_else() {
        let facts = ngfxe_catalog_facts::read(&crate::util::tree::repo_root()).unwrap();
        let built: Vec<&str> = ngfxe_catalogue::CATALOGUE.families.iter().map(|f| f.name).collect();
        let package = |fits: &[&str]| {
            let list = fits.iter().map(|d| format!("\"{d}\"")).collect::<Vec<_>>().join(", ");
            let text = format!(
                r#"{{"schema": "ngfxe.skin/5", "id": "zz-1", "title": "t", "version": 1, "author": "a",
                "fits": [{list}], "looks": [{{"kind": "generic", "id": "g", "title": "G", "colours": {{}}}}]}}"#
            );
            Package::parse(&text).unwrap()
        };
        let (outside, family) = a_product_outside(&facts, &built);
        let left = package(&[&outside]);
        assert_eq!(left_out(&facts, &left, &built), Some(vec![family.clone()]), "{outside}");
        let mut with = built.clone();
        with.push(&family);
        assert_eq!(left_out(&facts, &left, &with), None, "its family built: refused");
        let registered = ngfxe_catalogue::CATALOGUE
            .products()
            .next()
            .expect("a product")
            .designator;
        let ours = package(&[registered]);
        assert_eq!(left_out(&facts, &ours, &built), None, "a registered family's product");
        let unknown = package(&["ZZ-99"]);
        assert_eq!(
            left_out(&facts, &unknown, &[]),
            None,
            "a designator the catalog does not hold"
        );
        let mixed = package(&[&outside, "ZZ-99"]);
        assert_eq!(
            left_out(&facts, &mixed, &built),
            None,
            "one product the catalog does not hold"
        );
        let any = package(&["*"]);
        assert_eq!(left_out(&facts, &any, &built), None, "every phone");
        // a phone of several nodes: left out by a build that has its first node's family alone
        let (joined, nodes) = facts
            .folders
            .iter()
            .find_map(|f| {
                let sum = f.facts.get("summary")?;
                let nodes = sum.texts("nodes");
                (nodes.len() > 1).then(|| (sum.text("designator"), nodes))
            })
            .expect("a phone of several nodes");
        let (joined, family) = (package(&[joined]), nodes.join("-"));
        assert_eq!(left_out(&facts, &joined, &nodes[..1]), Some(vec![family.clone()]));
        assert_eq!(
            left_out(&facts, &joined, &[&family]),
            None,
            "the family they make is built"
        );
    }

    #[test]
    fn a_built_in_cutout_is_4096_pixels_long_at_most() {
        // 4,096 px passes the rule, one more does not
        assert_eq!(MAX_EDGE, 4096);
        let words = |size: [u16; 2]| {
            let text = r#"{"schema": "ngfxe.skin/5", "id": "zz-1", "title": "t", "version": 1, "author": "a",
                "fits": ["ZZ-1"], "looks": [{"kind": "picture", "id": "main", "title": "Main", "views": [{
                "side": "front", "picture": {"file": "main-front.webp", "credit": "c"},
                "frame": [0, 0, 1, 1]}]}]}"#;
            let f = Folder::new(Package::parse(text).unwrap(), std::collections::BTreeMap::new());
            let mut r = Report::new("t");
            photo_view(&mut r, &f, "main", &f.package.looks[0].views()[0], Some(size));
            r.failures.join("\n")
        };
        assert!(!words([4096, 2896]).contains("pixels long at most"));
        assert!(!words([2896, 4096]).contains("pixels long at most"));
        assert!(words([4097, 2896]).contains("is 4096 pixels long at most"));
        assert!(words([2896, 4097]).contains("is 4096 pixels long at most"));
    }

    #[test]
    fn a_light_off_the_phone_on_its_picture_is_refused() {
        // a 40 x 40 picture whose phone is its columns 10 to 29
        let (w, h) = (40usize, 40usize);
        let alpha: Vec<u8> = (0..w * h)
            .map(|i| if (10..30).contains(&(i % w)) { 255 } else { 0 })
            .collect();
        let pic = ngfxe_skin::image::Picture {
            width: w,
            height: h,
            rgb: vec![200; w * h * 3],
            alpha,
        };
        let webp = picture::encode_webp(&pic).unwrap();
        let words = |outline: &str| {
            let text = format!(
                r#"{{"schema": "ngfxe.skin/5", "id": "zz-1", "title": "t", "version": 1, "author": "a",
                "fits": ["ZZ-1"], "looks": [{{"kind": "picture", "id": "main", "title": "Main", "views": [{{
                "side": "front", "picture": {{"file": "main-front.webp", "credit": "c"}},
                "frame": [0, 0, 40, 40], "lights": [{{"light": "grip.left", "outline": {outline}}}]}}]}}]}}"#
            );
            let files = std::collections::BTreeMap::from([("main-front.webp".to_owned(), webp.clone())]);
            let f = Folder::new(Package::parse(&text).unwrap(), files);
            let mut r = Report::new("t");
            lights_on_phone(&mut r, &f, "main", &f.package.looks[0].views()[0]);
            r.failures.join("\n")
        };
        // on the phone, and 2 pixels past its edge as a grip's outline is drawn: no word
        assert_eq!(words("[[12, 5], [18, 5], [18, 35], [12, 35]]"), "");
        assert_eq!(words("[[8, 5], [14, 5], [14, 35], [8, 35]]"), "");
        // its half on the ground beside the phone: refused, the pixels counted
        let off = words("[[2, 5], [14, 5], [14, 35], [2, 35]]");
        assert!(
            off.contains("the light grip.left's outline lies off the phone"),
            "{off}"
        );
        assert!(off.contains("150 of its 360 pixels"), "{off}");
    }

    /// A light's picture has the rule's name, is a lossless WebP with alpha and paints on the phone alone.
    #[test]
    fn a_lights_picture_is_named_lossless_and_on_the_phone() {
        // a 40 x 40 picture whose phone is its columns 10 to 29; a light's picture opaque in the columns given
        let picture = |cols: std::ops::Range<usize>| ngfxe_skin::image::Picture {
            width: 40,
            height: 40,
            rgb: vec![200; 40 * 40 * 3],
            alpha: (0..40 * 40).map(|i| u8::from(cols.contains(&(i % 40))) * 255).collect(),
        };
        let words = |file: &str, lit: &[u8]| {
            let text = format!(
                r#"{{"schema": "ngfxe.skin/5", "id": "zz-1", "title": "t", "version": 1, "author": "a",
                "fits": ["ZZ-1"], "looks": [{{"kind": "picture", "id": "main", "title": "Main", "views": [{{
                "side": "front", "picture": {{"file": "main-front.webp", "credit": "c"}},
                "frame": [0, 0, 40, 40], "lights": [{{"light": "keypad", "lit": {{"file": "{file}", "credit": "c"}},
                "outline": [[12, 5], [18, 5], [18, 35]]}}]}}]}}]}}"#
            );
            let files = std::collections::BTreeMap::from([
                (
                    "main-front.webp".to_owned(),
                    picture::encode_webp(&picture(10..30)).unwrap(),
                ),
                (file.to_owned(), lit.to_vec()),
            ]);
            let f = Folder::new(Package::parse(&text).unwrap(), files);
            let mut r = Report::new("t");
            lit_pictures(&mut r, &f, "main", &f.package.looks[0].views()[0]);
            r.failures.join("\n")
        };
        let on = picture::encode_webp(&picture(12..20)).unwrap();
        assert_eq!(words("main-front-keypad-lit.webp", &on), "");
        assert!(words("lit.webp", &on).contains("is named `main-front-keypad-lit.webp`, not `lit.webp`"));
        assert!(words("main-front-keypad-lit.webp", b"RIFF").contains("is a lossless WebP"));
        // ten columns beside the phone: refused, the pixels counted
        let off = words(
            "main-front-keypad-lit.webp",
            &picture::encode_webp(&picture(0..20)).unwrap(),
        );
        assert!(off.contains("paints off the phone: 400 of its pixels"), "{off}");
    }

    #[test]
    fn a_built_in_views_names_are_the_rules() {
        assert_eq!(
            names("grey", "front"),
            ("grey-front.webp".to_owned(), "grey-front-original".to_owned())
        );
        assert_eq!(lit_name("grey", "front", "keypad"), "grey-front-keypad-lit.webp");
        // a view of some of a phone's positions: names a package may hold
        assert_eq!(names("grey", "front@open").0, "grey-front-open.webp");
        for view in ["front@open", "back@closed+open"] {
            let (picture, stem) = names("grey", view);
            for file in [picture, format!("{stem}.jpg"), lit_name("grey", view, "keypad")] {
                assert!(v5::file_name_ok(&file), "{file}");
            }
        }
    }
}
