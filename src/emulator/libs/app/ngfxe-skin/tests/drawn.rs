// SPDX-License-Identifier: MPL-2.0

//! The project's own picture package, drawn, so every test of a picture look runs without any Nokia picture or the
//! originals folder. `tests/fixtures/drawn-phone/` is `drawn-phone` (`ngfxe.skin/5`): one picture look, `main`, of one
//! front view, fitting the RH-20: a fictitious phone drawn here on a white ground (a body with a soft edge, a square
//! screen of 128 × 128 picture pixels for the RH-20's 130 × 130 glass, keys in three colours). Its picture
//! `main-front.webp` is the drawing cut out by the picture's recipe (a lossless WebP with an alpha channel, as a
//! built-in package's is), and its original `main-front-original.png` is kept outside the package, as a built-in
//! package's is in the originals folder: in `tests/fixtures/drawn-phone-originals/`, the manifest giving its SHA-256
//! and size. Its users: this file (the original is the drawing, pixel for pixel; the package checks; its picture is its
//! original cut out by its recipe, pixel for pixel), `ngfxe skin check --originals` (the CLI's pixel-for-pixel case),
//! the desktop core's imported-package cases (`tests/tests/desktop_core.rs`) and the desktop smoke test
//! (`src/emulator/apps/ngfxe-app-ui/test/desktop-smoke.mjs`), which import it on an RH-20.
//!
//! `write_the_drawn_package` (ignored) writes the three files again (the original as a PNG, the picture as
//! `ngfxe-skin`'s own lossless WebP, the manifest in canonical text with the original's SHA-256 and size); the tests
//! below hold the committed files to the drawing, the package this file makes and the recipe, pixel for pixel (an
//! encoder's other bytes pass; other pixels do not).

#![allow(
    clippy::disallowed_methods,
    reason = "a test reads the crate's fixture, and its ignored writer writes it (the crate itself reads no file)"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_digest::sha256_hex;
use ngfxe_skin::ring::Point;
use ngfxe_skin::v5::{
    self, Folder, Key, Kind, Look, Original, Package, Picture as Pic, Rights, Ring, Screen, Side, View,
};
use ngfxe_skin::{Format, Picture, picture};

/// The package's folder and the folder its original is held in.
fn fixtures() -> (PathBuf, PathBuf) {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures");
    (f.join("drawn-phone"), f.join("drawn-phone-originals"))
}

/// The drawing's size.
const W: usize = 240;
const H: usize = 560;
/// The body: a rounded rectangle `[x0, y0, x1, y1)` with corners of this radius, its colour.
const BODY: [usize; 4] = [30, 20, 210, 540];
const RADIUS: usize = 30;
const SLATE: [u8; 3] = [72, 78, 88];
/// The screen's bezel and the display (a square of 128 × 128 picture pixels for the RH-20's 130 × 130 glass).
const BEZEL: [usize; 4] = [48, 56, 192, 204];
const DISPLAY: [usize; 4] = [56, 66, 184, 194];
/// The keys: each one's name, its rectangle `[x0, y0, x1, y1)` and its colour.
const KEY: [u8; 3] = [205, 208, 214];
const SEND: [u8; 3] = [60, 140, 80];
const END: [u8; 3] = [170, 60, 60];
const NAV: [u8; 3] = [52, 92, 160];
const KEYS: &[(&str, [usize; 4], [u8; 3])] = &[
    ("lsk", [48, 216, 98, 238], KEY),
    ("rsk", [142, 216, 192, 238], KEY),
    ("up", [104, 214, 136, 232], NAV),
    ("down", [104, 238, 136, 256], NAV),
    ("send", [48, 244, 92, 266], SEND),
    ("end", [148, 244, 192, 266], END),
    ("1", [52, 284, 92, 314], KEY),
    ("2", [100, 284, 140, 314], KEY),
    ("3", [148, 284, 188, 314], KEY),
    ("4", [52, 324, 92, 354], KEY),
    ("5", [100, 324, 140, 354], KEY),
    ("6", [148, 324, 188, 354], KEY),
    ("7", [52, 364, 92, 394], KEY),
    ("8", [100, 364, 140, 394], KEY),
    ("9", [148, 364, 188, 394], KEY),
    ("*", [52, 404, 92, 434], KEY),
    ("0", [100, 404, 140, 434], KEY),
    ("#", [148, 404, 188, 434], KEY),
];

/// How much of pixel `(x, y)` the body covers, in sixteenths (4 × 4 samples): its rounded corners give the silhouette
/// a soft edge, which the recipe's `band` frees of the ground.
fn body_cover(x: usize, y: usize) -> u32 {
    let [x0, y0, x1, y1] = BODY;
    let r = RADIUS as i64;
    let mut n = 0;
    for sy in 0..4i64 {
        for sx in 0..4i64 {
            // a sample's place in eighths of a pixel
            let (px, py) = (8 * x as i64 + 2 * sx + 1, 8 * y as i64 + 2 * sy + 1);
            let (l, t, rr, b) = (8 * x0 as i64, 8 * y0 as i64, 8 * x1 as i64, 8 * y1 as i64);
            if px < l || px >= rr || py < t || py >= b {
                continue;
            }
            // the corner's centre nearest the sample, where it is in a corner's square
            let cx = if px < l + 8 * r {
                l + 8 * r
            } else if px >= rr - 8 * r {
                rr - 8 * r
            } else {
                px
            };
            let cy = if py < t + 8 * r {
                t + 8 * r
            } else if py >= b - 8 * r {
                b - 8 * r
            } else {
                py
            };
            if (px - cx).pow(2) + (py - cy).pow(2) <= (8 * r).pow(2) {
                n += 1;
            }
        }
    }
    n
}

fn inside([x0, y0, x1, y1]: [usize; 4], x: usize, y: usize) -> bool {
    (x0..x1).contains(&x) && (y0..y1).contains(&y)
}

/// The drawing: the original's pixels.
#[must_use]
fn drawing() -> Picture {
    let mut rgb = Vec::with_capacity(W * H * 3);
    for y in 0..H {
        for x in 0..W {
            let c = if inside(DISPLAY, x, y) {
                // the display: dark, a faint gradient the emulated screen covers
                let v = 8 + u8::try_from((x - DISPLAY[0]) / 16).unwrap_or(0);
                [v, v, v + 2]
            } else if inside(BEZEL, x, y) {
                [30, 32, 36]
            } else if let Some((_, _, c)) = KEYS.iter().find(|(_, r, _)| inside(*r, x, y)) {
                *c
            } else {
                let n = body_cover(x, y);
                let mix = |k: usize| u8::try_from((n * u32::from(SLATE[k]) + (16 - n) * 255 + 8) / 16).unwrap_or(255);
                [mix(0), mix(1), mix(2)]
            };
            rgb.extend_from_slice(&c);
        }
    }
    Picture::new(W, H, rgb).expect("its size")
}

/// A corner of a key's outline, whole pixels.
fn corner(x: usize, y: usize) -> Point {
    let h = |v: usize| i32::try_from(v * 100).expect("a picture's pixel");
    Point::corner([h(x), h(y)])
}

/// The package, its original's SHA-256 and size those of `original`, the PNG the drawing is written as.
fn package(original: &[u8]) -> Package {
    let keys = KEYS
        .iter()
        .map(|(k, [x0, y0, x1, y1], _)| Key {
            key: (*k).to_owned(),
            pinned: false,
            outline: Ring::new(vec![
                corner(*x0, *y0),
                corner(*x1, *y0),
                corner(*x1, *y1),
                corner(*x0, *y1),
            ]),
        })
        .collect();
    let [dx, dy, dx1, dy1] = DISPLAY.map(|v| u16::try_from(v).expect("a picture's pixel"));
    let mut view = View::new(
        Side::Front,
        Pic {
            file: "main-front.webp".to_owned(),
            rights: Rights {
                credit: "the ngfxe project, 2026".to_owned(),
                licence: Some("MPL-2.0".to_owned()),
                ..Rights::default()
            },
            original: Some(Original {
                file: "main-front-original.png".to_owned(),
                sha256: Some(sha256_hex(original).to_string()),
                size: Some([W, H].map(|n| u16::try_from(n).expect("its size"))),
            }),
            cutout: Some(v5::Cutout::default()),
        },
        [14, 4, 212, 552],
    );
    view.screens = vec![Screen {
        display: "main".to_owned(),
        rect: [dx, dy, dx1 - dx, dy1 - dy],
        rotate: 0,
    }];
    view.keys = keys;
    Package {
        id: "drawn-phone".to_owned(),
        title: "a phone the ngfxe project drew: the tests' picture package".to_owned(),
        version: 1,
        author: "ngfxe (src/emulator/libs/app/ngfxe-skin/tests/drawn.rs draws it)".to_owned(),
        description: Some(
            "The tests' own picture package: a fictitious phone drawn by a script on a white ground, cut out by its \
             recipe; its original held outside the package as a built-in package's is."
                .to_owned(),
        ),
        fits: vec!["RH-20".to_owned()],
        looks: vec![Look {
            id: "main".to_owned(),
            title: "Main".to_owned(),
            swatch: None,
            kind: Kind::Picture {
                wears: Vec::new(),
                views: vec![view],
            },
        }],
    }
}

/// The package with its original kept beside it, as the CLI's `--originals` and `skins check --originals` give it.
fn with_original(f: &Folder, originals: &Path) -> Folder {
    let (with, found) = f.with_originals(|o| std::fs::read(originals.join(&o.file)).ok());
    assert!(found.is_ok() && found.notes.is_empty(), "{found:?}");
    with
}

/// The committed package, read as a folder.
fn read_package(dir: &Path) -> Folder {
    let mut files = Vec::new();
    for e in std::fs::read_dir(dir).expect("the drawn package's folder") {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        files.push((name, std::fs::read(&p).unwrap()));
    }
    let (f, notes) = Folder::from_files(files).expect("the drawn package");
    assert!(notes.is_empty(), "nothing in its folder it does not name: {notes:?}");
    f
}

#[test]
fn the_drawn_original_is_the_drawing() {
    let (_, originals) = fixtures();
    let bytes = std::fs::read(originals.join("main-front-original.png")).expect("the drawn original");
    let got = picture::decode(&bytes, Format::Png).unwrap();
    assert_eq!(got, drawing(), "the committed original is the drawing, pixel for pixel");
}

#[test]
fn the_drawn_package_checks_and_its_picture_is_its_original_cut_out() {
    let (dir, originals) = fixtures();
    let f = read_package(&dir);
    assert_eq!(f.text, f.package.to_json(), "its manifest in its canonical text");
    let original = std::fs::read(originals.join("main-front-original.png")).expect("the drawn original");
    assert_eq!(
        f.package,
        package(&original),
        "the package this file makes of the drawing"
    );
    assert_eq!(f.package.shipped(), ["main-front.webp"], "its original kept outside it");
    let r = f.check();
    assert!(r.is_ok(), "{r:?}");
    // the picture: a lossless WebP with an alpha channel, the drawing's size
    let file = &f.package.looks[0].views()[0].picture.file;
    let bytes = f.file(file).unwrap();
    assert_eq!(ngfxe_skin::image::webp_lossless(bytes), Some(true));
    let pic = picture::decode(bytes, Format::Webp).unwrap();
    assert!(pic.has_alpha() && (pic.width, pic.height) == (W, H));
    // without its original: not made again; with it: made again, pixel for pixel
    let r = v5::cutout::verify(&f, picture::decode);
    assert!(
        r.is_ok() && r.notes.iter().any(|n| n.contains("not made again")),
        "{r:?}"
    );
    let r = v5::cutout::verify(&with_original(&f, &originals), picture::decode);
    assert!(
        r.is_ok()
            && r.notes.iter().any(|n| {
                n.contains(
                    "main-front.webp is its original main-front-original.png cut out by the recipe, pixel for pixel",
                )
            }),
        "{r:?}"
    );
    // the ground, the body, the display, a key: transparent, opaque, cut through, opaque
    assert_eq!(
        (
            pic.alpha_at(2, 2),
            pic.alpha_at(120, 470),
            pic.alpha_at(120, 130),
            pic.alpha_at(120, 339)
        ),
        (0, 255, 0, 255)
    );
    // the rounded corners' soft edge, given its opacity
    let edge = (BODY[1]..BODY[1] + RADIUS)
        .flat_map(|y| (0..W).map(move |x| (x, y)))
        .filter(|&(x, y)| (1..255).contains(&pic.alpha_at(x, y)))
        .count();
    assert!(edge > 20, "the body's soft edge given its opacity: {edge} pixels");
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-skin/tests/fixtures/drawn-phone/ and drawn-phone-originals/"]
fn write_the_drawn_package() {
    let (dir, originals) = fixtures();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&originals).unwrap();
    let original = picture::encode_png(&drawing()).unwrap();
    std::fs::write(originals.join("main-front-original.png"), &original).unwrap();
    let mut files = BTreeMap::new();
    files.insert("main-front-original.png".to_owned(), original.clone());
    let f = Folder::new(package(&original), files);
    let made = v5::cutout::make(&f, &f.package.looks[0].views()[0], picture::decode).unwrap();
    let webp = picture::encode_webp(&made).unwrap();
    std::fs::write(dir.join("main-front.webp"), &webp).unwrap();
    std::fs::write(dir.join(v5::MANIFEST), &f.text).unwrap();
}
