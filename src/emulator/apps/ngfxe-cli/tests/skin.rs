// SPDX-License-Identifier: MPL-2.0

//! `ngfxe skin …` on `ngfxe.skin/5` packages, in process over buffers (`ngfxe_cli::main_with`): a built-in package
//! checks and fits its boards, its pictures not made again (their originals live outside the repository); the tests'
//! drawn picture package (`ngfxe-skin`'s `tests/fixtures/drawn-phone/`, its original beside it) is made again with
//! `--originals` and matches pixel for pixel, is refused once a pixel of its WebP changes, and is made again by `cutout
//! --originals`. A home-made package (a synthetic PNG header) checks, packs, unpacks and checks again; broken ones
//! (`skin.toml`, `ngfxe.skin/4`, a `/3` folder) are refused; a home-made cutout (a synthetic original on a white
//! ground) is made, kept when made again, and refused once a pixel changes; a view is cut out by name; a package packed
//! without its original carries its `sha256` and `size` in the manifest.

use std::path::{Path, PathBuf};

use ngfxe_cli::exit;
use ngfxe_skin::v5::Folder;

mod support;
use ngfxe_testkit::scratch::TempDir;
use support::{ngfxe, s};

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../modules/ngfxe-assets/skins")
}

/// The tests' drawn picture package (`ngfxe-skin`'s fixture) and the folder its original is kept in.
fn drawn() -> (PathBuf, PathBuf) {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libs/app/ngfxe-skin/tests/fixtures");
    (f.join("drawn-phone"), f.join("drawn-phone-originals"))
}

/// The package in `dir` as `ngfxe.skin/5` in a folder of its name under `into`: read by the skin crate's opener and
/// written as its canonical text and the files it names.
fn as_five(dir: &Path, into: &Path) -> PathBuf {
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let files: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            (format!("{name}/{n}"), std::fs::read(e.path()).unwrap())
        })
        .collect();
    let (f, _) = Folder::from_files(files).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let out = into.join(&name);
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("skin.json"), f.package.to_json()).unwrap();
    for (n, b) in &f.files {
        std::fs::write(out.join(n), b).unwrap();
    }
    out
}

/// The files under `dir` a write left beside its file (`*.tmp`).
fn left_beside(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect()
}

#[test]
fn the_built_in_packages_check_and_fit_their_boards() {
    let scratch = TempDir::new("cli-skin-builtin").expect("a scratch directory");
    let rh20 = as_five(&assets().join("rh-20"), scratch.path());
    let (code, out, err) = ngfxe(&["skin", "check", &s(&rh20)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(
        out.contains("fits rh20-0901, rh20-0910, rh20-0913") && out.contains("valid"),
        "{out}"
    );
    // its original is kept outside the repository: the picture is not made again here
    assert!(
        out.contains("grey-front.webp not made again: its original grey-front-original.jpg is not at hand"),
        "{out}"
    );
    // a package of generic looks (the built-in Generic phone is no package: a package of one, made here)
    let dir = scratch.path().join("my-palette");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("skin.json"), PALETTE).unwrap();
    let (code, out, _) = ngfxe(&["skin", "check", &s(&dir.join("skin.json"))]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("generic look"), "{out}");
}

/// The tests' drawn picture package: valid without its original (*not made again*); with `--originals` its picture is
/// its original cut out by the recipe, pixel for pixel; a pixel of the WebP changed is refused where it is; `cutout
/// --originals` makes it again; an original that is not the manifest's is refused.
#[test]
fn the_drawn_package_is_its_original_cut_out_pixel_for_pixel() {
    let (fixture, originals) = drawn();
    let scratch = TempDir::new("cli-skin-drawn").expect("a scratch directory");
    let d = scratch.path();
    let copy = as_five(&fixture, d);
    let (code, out, err) = ngfxe(&["skin", "check", &s(&copy)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(
        out.contains("main-front.webp not made again") && out.contains("valid"),
        "{out}"
    );
    let (code, out, err) = ngfxe(&["skin", "check", &s(&copy), "--originals", &s(&originals)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(
        out.contains("main-front.webp is its original main-front-original.png cut out by the recipe, pixel for pixel"),
        "{out}"
    );
    assert!(out.contains("fits rh20-0901, rh20-0910, rh20-0913"), "{out}");
    // a pixel of the body changed: refused where it is (the manifest names no hash of the picture)
    let webp = std::fs::read(copy.join("main-front.webp")).unwrap();
    let mut pic = ngfxe_skin::picture::decode(&webp, ngfxe_skin::Format::Webp).unwrap();
    pic.rgb[(470 * pic.width + 120) * 3] ^= 0x10;
    let changed = ngfxe_skin::picture::encode_webp(&pic).unwrap();
    std::fs::write(copy.join("main-front.webp"), &changed).unwrap();
    let (code, out, _) = ngfxe(&["skin", "check", &s(&copy), "--originals", &s(&originals)]);
    assert_eq!(code, exit::REJECTED, "{out}");
    assert!(
        out.contains("main-front.webp is not its original main-front-original.png cut out by the recipe")
            && out.contains("(120, 470)"),
        "{out}"
    );
    // made again from its kept original: the recipe's pixels; valid again, the manifest as it was
    let text = std::fs::read_to_string(copy.join("skin.json")).unwrap();
    let (code, out, err) = ngfxe(&["skin", "cutout", &s(&copy), "--originals", &s(&originals)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(out.contains("written:"), "{out}");
    assert_eq!(std::fs::read_to_string(copy.join("skin.json")).unwrap(), text);
    let (code, out, _) = ngfxe(&["skin", "check", &s(&copy), "--originals", &s(&originals)]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("pixel for pixel"), "{out}");
    // an original that is not the manifest's: refused by its digest, the picture not made from it
    let wrong = d.join("wrong");
    std::fs::create_dir_all(&wrong).unwrap();
    std::fs::write(
        wrong.join("main-front-original.png"),
        b"\x89PNG\r\n\x1a\n not the drawing",
    )
    .unwrap();
    let (code, out, _) = ngfxe(&["skin", "check", &s(&copy), "--originals", &s(&wrong)]);
    assert_eq!(code, exit::REJECTED, "{out}");
    assert!(out.contains("main-front-original.png"), "{out}");
    let (code, _, err) = ngfxe(&["skin", "cutout", &s(&copy), "--originals", &s(&wrong)]);
    assert_eq!(code, exit::REJECTED, "{err}");
}

/// A package of one generic look: two of the drawn phone's colours, for any phone.
const PALETTE: &str = r##"{
  "schema": "ngfxe.skin/5",
  "id": "my-palette",
  "title": "a palette of my own",
  "version": 1,
  "author": "A. Person",
  "fits": ["*"],
  "looks": [{ "kind": "generic", "id": "mine", "title": "Mine", "colours": { "body_top": "#202830", "key": "#e0e4ea" } }]
}
"##;

/// A PNG's signature and header for a `w × h` picture, and some bytes after.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut p = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    p.extend_from_slice(&w.to_be_bytes());
    p.extend_from_slice(&h.to_be_bytes());
    p.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
    p.extend((0u32..300).map(|i| (i * 13) as u8));
    p
}

const HOME_MADE: &str = r#"{
  "schema": "ngfxe.skin/5",
  "id": "my-6610i-silver",
  "title": "My silver 6610i",
  "version": 1,
  "author": "A. Person",
  "fits": ["RM-37"],
  "looks": [
    {
      "kind": "picture",
      "id": "silver",
      "title": "Silver",
      "views": [
        {
          "side": "front",
          "picture": { "file": "phone.png", "credit": "A. Person, 2026" },
          "frame": [0, 0, 800, 1600],
          "screens": [{ "display": "main", "rect": [212, 380, 360, 362] }],
          "keys": [
            { "key": "5", "outline": [
              { "at": [360, 1125], "in": [0, 13.81], "out": [0, -13.81], "smooth": true },
              { "at": [400, 1100], "in": [-22.09, 0], "out": [22.09, 0], "smooth": true },
              { "at": [440, 1125], "in": [0, -13.81], "out": [0, 13.81], "smooth": true },
              { "at": [400, 1150], "in": [22.09, 0], "out": [-22.09, 0], "smooth": true } ] },
            { "key": "lsk", "outline": [[200, 820], [310, 820], [310, 880], [200, 880]] }
          ]
        }
      ]
    }
  ]
}
"#;

#[test]
fn a_home_made_package_checks_packs_unpacks_and_checks() {
    let scratch = TempDir::new("cli-skin-home").expect("a scratch directory");
    let d = scratch.path();
    let src = d.join("my-6610i-silver");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("skin.json"), HOME_MADE).unwrap();
    std::fs::write(src.join("phone.png"), png(800, 1600)).unwrap();
    std::fs::write(src.join("notes.txt"), "mine").unwrap();
    // the folder as it is: its picture's size read from its file, nothing to fill in
    let (code, out, err) = ngfxe(&["skin", "check", &s(&src)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(out.contains("notes.txt"), "the file it leaves out is said: {out}");
    // packed: checked, written beside the folder; the folder untouched
    let (code, out, err) = ngfxe(&["skin", "pack", &s(&src)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(out.contains("fits rm37"), "{out}");
    let zip = d.join("my-6610i-silver.ngfxe-skin");
    assert!(zip.is_file());
    assert_eq!(std::fs::read_to_string(src.join("skin.json")).unwrap(), HOME_MADE);
    let (code, out, _) = ngfxe(&["skin", "check", &s(&zip)]);
    assert_eq!(code, exit::OK, "{out}");
    // unpacked into a folder of its id, which checks
    let into = d.join("unpacked");
    let (code, out, err) = ngfxe(&["skin", "unpack", &s(&zip), "--out", &s(&into)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    let (code, out, _) = ngfxe(&["skin", "check", &s(&into.join("my-6610i-silver"))]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(!into.join("my-6610i-silver").join("notes.txt").exists());
}

#[test]
fn unpack_takes_a_package_file_no_larger_than_a_package_may_be() {
    let scratch = TempDir::new("cli-skin-unpack").expect("a scratch directory");
    let d = scratch.path();
    let big = d.join("big.ngfxe-skin");
    std::fs::File::create(&big)
        .and_then(|f| f.set_len(ngfxe_skin::v5::MAX_PACKAGE_BYTES as u64 + 1))
        .unwrap();
    let (code, out, err) = ngfxe(&["skin", "unpack", &s(&big), "--out", &s(d)]);
    assert_eq!(code, exit::REJECTED, "{out}{err}");
    assert!(err.contains("more than a skin may hold"), "{err}");
    let (code, out, err) = ngfxe(&["skin", "unpack", &s(d), "--out", &s(d)]);
    assert_eq!(code, exit::REJECTED, "{out}{err}");
    assert!(err.contains("unpack takes a .ngfxe-skin file"), "{err}");
}

#[test]
fn a_broken_package_is_refused_with_its_words() {
    let scratch = TempDir::new("cli-skin-broken").expect("a scratch directory");
    let d = scratch.path();
    let src = d.join("bad");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("skin.json"),
        HOME_MADE.replace("\"key\": \"5\"", "\"key\": \"five\""),
    )
    .unwrap();
    std::fs::write(src.join("phone.png"), png(800, 1600)).unwrap();
    let (code, out, _) = ngfxe(&["skin", "pack", &s(&src)]);
    assert_eq!(code, exit::REJECTED, "{out}");
    assert!(out.contains("no key `five`"), "{out}");
    assert!(!d.join("my-6610i-silver.ngfxe-skin").exists(), "not written");
    std::fs::write(
        src.join("skin.json"),
        "{\"schema\": \"ngfxe.skin/5\", \"id\": \"x\", \"nonsense\": 1}\n",
    )
    .unwrap();
    let (code, _, err) = ngfxe(&["skin", "check", &s(&src)]);
    assert_eq!(code, exit::REJECTED);
    assert!(err.contains("nonsense"), "{err}");
    // a package of the format before: refused as any schema this ngfxe does not read
    std::fs::write(src.join("skin.json"), "{\"schema\": \"ngfxe.skin/4\", \"id\": \"x\"}\n").unwrap();
    let (code, _, err) = ngfxe(&["skin", "check", &s(&src)]);
    assert_eq!(code, exit::REJECTED);
    assert!(
        err.contains("made for an older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only."),
        "{err}"
    );
    // the first schema's TOML manifest: so too
    std::fs::remove_file(src.join("skin.json")).unwrap();
    std::fs::write(src.join("skin.toml"), "schema = \"ngfxe.skin/1\"\n").unwrap();
    let (code, _, err) = ngfxe(&["skin", "check", &s(&src)]);
    assert_eq!(code, exit::REJECTED);
    assert!(err.contains("made for an older ngfxe (`ngfxe.skin/1`)"), "{err}");
}

/// A 200 × 400 original on a white ground: a grey body, its display (68, 50, 64, 64) black — a PNG.
fn original_png() -> Vec<u8> {
    let mut rgb = Vec::with_capacity(200 * 400 * 3);
    for y in 0..400 {
        for x in 0..200 {
            let body = (20..180).contains(&x) && (20..380).contains(&y);
            let display = (68..132).contains(&x) && (50..114).contains(&y);
            rgb.extend_from_slice(if display {
                &[0, 0, 0]
            } else if body {
                &[90, 90, 100]
            } else {
                &[255, 255, 255]
            });
        }
    }
    let pic = ngfxe_skin::Picture::new(200, 400, rgb).expect("its size");
    ngfxe_skin::picture::encode_png(&pic).expect("a PNG")
}

const CUTOUT: &str = r##"{
  "schema": "ngfxe.skin/5",
  "id": "my-cutout",
  "title": "My phone, cut out",
  "version": 1,
  "author": "A. Person",
  "fits": ["RM-37"],
  "looks": [
    {
      "kind": "picture",
      "id": "main",
      "title": "Mine",
      "views": [
        {
          "side": "front",
          "picture": {
            "file": "front-cutout.png",
            "credit": "A. Person, 2026",
            "original": { "file": "front.png" },
            "cutout": {}
          },
          "frame": [10, 10, 180, 380],
          "screens": [{ "display": "main", "rect": [68, 50, 64, 64] }],
          "keys": [{ "key": "5", "outline": [[80, 200], [120, 200], [120, 230], [80, 230]] }]
        }
      ]
    }
  ]
}
"##;

#[test]
fn a_home_made_cutout_is_made_kept_and_held_to_its_recipe() {
    let scratch = TempDir::new("cli-skin-cutout").expect("a scratch directory");
    let d = scratch.path();
    let src = d.join("my-cutout");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("skin.json"), CUTOUT).unwrap();
    std::fs::write(src.join("front.png"), original_png()).unwrap();
    let (code, out, err) = ngfxe(&["skin", "cutout", &s(&src)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(out.contains("written:"), "{out}");
    assert!(left_beside(&src).is_empty(), "{:?}", left_beside(&src));
    assert_eq!(
        std::fs::read_to_string(src.join("skin.json")).unwrap(),
        CUTOUT,
        "the manifest as it was"
    );
    let made = std::fs::read(src.join("front-cutout.png")).unwrap();
    let pic = ngfxe_skin::picture::decode(&made, ngfxe_skin::Format::Png).unwrap();
    assert_eq!(
        (pic.alpha_at(0, 0), pic.alpha_at(100, 300), pic.alpha_at(100, 80)),
        (0, 255, 0),
        "the ground, the body, the display"
    );
    // its original in the package: the cutout reproduces; packed, too
    let (code, out, err) = ngfxe(&["skin", "check", &s(&src)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(out.contains("cut out by the recipe, pixel for pixel"), "{out}");
    let (code, out, err) = ngfxe(&["skin", "pack", &s(&src)]);
    assert_eq!(code, exit::OK, "{out}{err}");
    let (code, out, _) = ngfxe(&["skin", "check", &s(&d.join("my-cutout.ngfxe-skin"))]);
    assert_eq!(code, exit::OK, "{out}");
    // made again: the file kept
    let (code, out, _) = ngfxe(&["skin", "cutout", &s(&src)]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("kept:"), "{out}");
    // a pixel changed: refused
    let mut changed = pic.clone();
    changed.rgb[(300 * 200 + 100) * 3] ^= 0x10;
    std::fs::write(
        src.join("front-cutout.png"),
        ngfxe_skin::picture::encode_png(&changed).unwrap(),
    )
    .unwrap();
    std::fs::remove_file(d.join("my-cutout.ngfxe-skin")).unwrap();
    let (code, out, _) = ngfxe(&["skin", "pack", &s(&src)]);
    assert_eq!(code, exit::REJECTED, "{out}");
    assert!(
        out.contains("is not its original front.png cut out by the recipe") && out.contains("(100, 300)"),
        "{out}"
    );
}

/// A `/3` folder is refused in the words of any schema this ngfxe does not read; `cutout --view` names the view to make,
/// and refuses one the package has not; `pack --no-originals` leaves the originals out of a package that travels, its
/// manifest giving each one's `sha256` and `size`, which still checks.
#[test]
fn a_third_schema_refused_cutout_by_view_and_a_package_that_travels() {
    let scratch = TempDir::new("cli-skin-view").expect("a scratch directory");
    let d = scratch.path();
    let src = d.join("my-cutout");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("skin.json"), CUTOUT.replace("ngfxe.skin/5", "ngfxe.skin/3")).unwrap();
    std::fs::write(src.join("front.png"), original_png()).unwrap();
    let (code, _, err) = ngfxe(&["skin", "check", &s(&src)]);
    assert_eq!(code, exit::REJECTED);
    assert!(
        err.contains("made for an older ngfxe (`ngfxe.skin/3`). This version reads `ngfxe.skin/5` only."),
        "{err}"
    );
    std::fs::write(src.join("skin.json"), CUTOUT).unwrap();
    // the one view by its name; another refused
    let (code, _, err) = ngfxe(&["skin", "cutout", &s(&src), "--view", "back"]);
    assert_eq!(code, exit::REJECTED);
    assert!(err.contains("no look has a view `back`"), "{err}");
    let (code, out, err) = ngfxe(&["skin", "cutout", &s(&src), "--look", "main", "--view", "front"]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(out.contains("written:"), "{out}");
    // packed to travel: the original left out, its sha256 and size in the packed manifest, the package still valid
    let zip = d.join("travels.ngfxe-skin");
    let (code, out, err) = ngfxe(&["skin", "pack", &s(&src), "--out", &s(&zip), "--no-originals"]);
    assert_eq!(code, exit::OK, "{out}{err}");
    assert!(out.contains("its originals left out: front.png"), "{out}");
    let (f, _) = Folder::from_zip(&std::fs::read(&zip).unwrap()).unwrap();
    assert!(!f.files.contains_key("front.png") && f.files.contains_key("front-cutout.png"));
    let o = f.package.looks[0].views()[0].picture.original.clone().unwrap();
    assert_eq!(
        (o.sha256.as_deref(), o.size),
        (
            Some(ngfxe_digest::sha256_hex(&original_png()).to_string().as_str()),
            Some([200, 400])
        )
    );
    let (code, out, _) = ngfxe(&["skin", "check", &s(&zip)]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(
        out.contains("front-cutout.png not made again: its original front.png is not at hand"),
        "{out}"
    );
}

/// A view's outlines exported as an SVG drawing and imported back by their names: `--dry-run` writes nothing, the import
/// writes the package's manifest in its canonical text, byte for byte as it was, and the package still checks; a shape
/// that crosses itself, and a key the phone has not, refused (exit 1); the drawing printed without a file.
#[test]
fn a_views_outlines_go_out_as_svg_and_come_back_by_their_names() {
    let scratch = TempDir::new("cli-skin-svg").expect("a scratch directory");
    let d = scratch.path();
    let rh20 = as_five(&assets().join("rh-20"), d);
    let out = d.join("grey-front.svg");
    let (code, stdout, err) = ngfxe(&["skin", "export-svg", &s(&rh20), "grey/front", &s(&out)]);
    assert_eq!(code, exit::OK, "{stdout}{err}");
    let drawing = std::fs::read_to_string(&out).unwrap();
    assert!(drawing.starts_with("<svg") || drawing.contains("<svg"), "{drawing}");
    assert!(drawing.contains("\"key-5\""), "the key 5 named as the import reads it");
    // printed where no file is named
    let (code, printed, _) = ngfxe(&["skin", "export-svg", &s(&rh20), "grey/front"]);
    assert_eq!(code, exit::OK);
    assert_eq!(printed.trim_end(), drawing.trim_end());
    // back by their names: a dry run writes nothing
    let before = std::fs::read_to_string(rh20.join("skin.json")).unwrap();
    let (code, said, err) = ngfxe(&["skin", "import-svg", &s(&rh20), "grey/front", &s(&out), "--dry-run"]);
    assert_eq!(code, exit::OK, "{said}{err}");
    assert!(said.contains("key-5") && said.contains("0 refused"), "{said}");
    assert_eq!(std::fs::read_to_string(rh20.join("skin.json")).unwrap(), before);
    // the import writes the manifest in its canonical text, the outlines as they were, and the package checks
    let (code, said, err) = ngfxe(&["skin", "import-svg", &s(&rh20), "grey/front", &s(&out)]);
    assert_eq!(code, exit::OK, "{said}{err}");
    assert_eq!(std::fs::read_to_string(rh20.join("skin.json")).unwrap(), before);
    assert!(left_beside(&rh20).is_empty() && left_beside(d).is_empty());
    let (code, checked, _) = ngfxe(&["skin", "check", &s(&rh20)]);
    assert_eq!(code, exit::OK, "{checked}");
    // a shape that crosses itself is refused, and so is a key the phone has not
    let bad = d.join("bad.svg");
    // the picture's size, as the exported drawing's viewBox gives it
    let view_box = drawing
        .split("viewBox=\"0 0 ")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .expect("the drawing's viewBox");
    let (w, h) = view_box.split_once(' ').expect("its width and height");
    std::fs::write(
        &bad,
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\">\
             <path id=\"key-5\" d=\"M 300 600 L 360 660 L 360 600 L 300 660 Z\"/>\
             <path id=\"key-nothing\" d=\"M 10 10 L 20 10 L 20 20 Z\"/></svg>"
        ),
    )
    .unwrap();
    let (code, said, err) = ngfxe(&["skin", "import-svg", &s(&rh20), "grey/front", &s(&bad), "--dry-run"]);
    assert_eq!(code, exit::FAILURE, "{said}{err}");
    assert!(said.contains("refused") && said.contains("key-5"), "{said}");
    // a view the package has not: said, exit 1
    let (code, _, err) = ngfxe(&["skin", "export-svg", &s(&rh20), "grey/back"]);
    assert_eq!(code, exit::FAILURE);
    assert!(err.contains("grey/back") || err.contains("no view"), "{err}");
}
