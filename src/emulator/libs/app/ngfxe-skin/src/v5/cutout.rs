// SPDX-License-Identifier: MPL-2.0

//! The cutout of an `ngfxe.skin/5` package (`docs/formats/skin.md`, Pictures; the cutout itself: [`crate::cutout`]): a
//! view's raster picture made from its original by the picture's recipe ([`make`], what `ngfxe skin cutout` writes),
//! and each picture held to its recipe pixel for pixel where its original is at hand ([`verify`], what `ngfxe skin
//! check` and `cargo xtask skins check` say). The view's screens are always cut through; the recipe's holes are rings,
//! each cut through as its chord ring holds the picture's points; its shade lies on the screens' glass. An SVG picture
//! has no recipe.

use core::fmt::Display;

use super::{Cutout, Folder, View, format_of};
use crate::check::{Place, Report};
use crate::cutout::{Hole, Recipe, cut_with, reduce, same};
use crate::geom::Rect;
use crate::image::{Format, Picture};
use crate::ring::chords_contain;

/// The whole pixels round an extent `[left, top, right, bottom]`, held within a picture's numbers.
fn whole(b: [f64; 4]) -> Rect {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to u16")]
    let px = |v: f64| v.clamp(0.0, f64::from(u16::MAX)) as u16;
    let (l, t, r, b) = (px(b[0].floor()), px(b[1].floor()), px(b[2].ceil()), px(b[3].ceil()));
    [l, t, r - l, b - t]
}

/// The recipe as the cutout follows it: the screens always cut through, no screen needed; each hole a ring.
fn recipe(c: &Cutout) -> Recipe<'_> {
    let holes = c
        .holes
        .iter()
        .filter_map(|ring| {
            let bounds = whole(ring.bounds()?);
            let chords = ring.chords();
            Some(Hole {
                bounds,
                contains: Box::new(move |x, y| chords_contain(&chords, x, y)),
            })
        })
        .collect();
    Recipe {
        ground: c.ground.0,
        tolerance: c.tolerance,
        band: c.band,
        holes,
        shade: &c.shade,
    }
}

/// The picture `view`'s recipe makes of its original, the original decoded by `decode` from the folder's files (one
/// kept elsewhere put there by [`Folder::with_originals`]), reduced first where the recipe says so.
///
/// # Errors
/// No `cutout`, no `original`, the original not at hand or not decoded, the recipe refused.
pub fn make<E: Display>(
    f: &Folder,
    view: &View,
    decode: impl Fn(&[u8], Format) -> Result<Picture, E>,
) -> Result<Picture, String> {
    let pic = &view.picture;
    let c = pic
        .cutout
        .as_ref()
        .ok_or("the picture has no `cutout`: no recipe to follow")?;
    let o = pic
        .original
        .as_ref()
        .ok_or("the picture has no `original`: nothing to cut out")?;
    let bytes = f.file(&o.file).ok_or_else(|| {
        format!(
            "the original {} is not at hand: it is not in the package, nor given beside it",
            o.file
        )
    })?;
    let format = format_of(&o.file).ok_or_else(|| format!("the original {} is not a picture by its name", o.file))?;
    let px = decode(bytes, format).map_err(|e| format!("the original {}: {e}", o.file))?;
    let screens: Vec<Rect> = view.screens.iter().map(|s| s.rect).collect();
    let r = recipe(c);
    match c.reduce {
        Some([w, h]) => {
            let (w, h) = (usize::from(w), usize::from(h));
            let rgb = reduce(&px.rgb, px.width, px.height, w, h).map_err(|e| format!("the reduction: {e}"))?;
            cut_with(&rgb, w, h, &r, &screens)
        }
        None => cut_with(&px.rgb, px.width, px.height, &r, &screens),
    }
}

/// Whether each view's picture is its recipe's (a view at a time): the original cut out again and compared with the
/// picture, both decoded by `decode`; an error where they differ; a note where there is nothing to hold it to (its
/// original not at hand: *not made again*), and a note that it reproduces. Nothing for a picture without a recipe.
#[must_use]
pub fn verify<E: Display>(f: &Folder, decode: impl Fn(&[u8], Format) -> Result<Picture, E>) -> Report {
    let mut r = Report::default();
    for (li, l) in f.package.looks.iter().enumerate() {
        for (vi, v) in l.views().iter().enumerate() {
            verify_view(&mut r, f, Place::view(li, vi).field("picture"), v, &decode);
        }
    }
    r
}

/// [`verify`] of one view.
fn verify_view<E: Display>(
    r: &mut Report,
    f: &Folder,
    at: Place,
    v: &View,
    decode: &impl Fn(&[u8], Format) -> Result<Picture, E>,
) {
    let pic = &v.picture;
    let (Some(_), Some(o)) = (&pic.cutout, &pic.original) else {
        return;
    };
    if f.file(&o.file).is_none() {
        r.note_at(
            at,
            format!(
                "{} not made again: its original {} is not at hand — given beside it, the picture is held to its \
                 recipe",
                pic.file, o.file
            ),
        );
        return;
    }
    let Some(bytes) = f.file(&pic.file) else {
        return; // the folder's own check says the picture is missing
    };
    let want = match make(f, v, decode) {
        Ok(w) => w,
        Err(e) => {
            r.error_at(at, format!("the cutout of {}: {e}", pic.file));
            return;
        }
    };
    let Some(format) = format_of(&pic.file) else {
        return; // not a raster picture: the folder's own check says so
    };
    let got = match decode(bytes, format) {
        Ok(g) => g,
        Err(e) => {
            r.error_at(at, format!("the picture {}: {e}", pic.file));
            return;
        }
    };
    match same(&want, &got) {
        None => r.note_at(
            at,
            format!(
                "{} is its original {} cut out by the recipe, pixel for pixel",
                pic.file, o.file
            ),
        ),
        Some(e) => r.error_at(
            at,
            format!(
                "{} is not its original {} cut out by the recipe (`ngfxe skin cutout` makes it): {e}",
                pic.file, o.file
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::v5::Package;

    /// A 40 × 60 original on a white ground: a grey body (5..35, 5..55), its display (10..30, 10..26) black.
    fn original() -> Picture {
        let (w, h) = (40usize, 60usize);
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let body = (5..35).contains(&x) && (5..55).contains(&y);
                let display = (10..30).contains(&x) && (10..26).contains(&y);
                rgb.extend_from_slice(if display {
                    &[0, 0, 0]
                } else if body {
                    &[90, 90, 100]
                } else {
                    &[255, 255, 255]
                });
            }
        }
        Picture::new(w, h, rgb).expect("its size")
    }

    /// A package of one view whose picture is cut out of `orig.png`, a hole (a square 4 px a side at 18, 40) cut too;
    /// the original's bytes are a token the decoder below knows.
    fn folder(picture: Option<Vec<u8>>) -> Folder {
        let text = r#"{
          "schema": "ngfxe.skin/5", "id": "cut", "title": "t", "version": 1, "author": "a", "fits": ["XX-1"],
          "looks": [{ "kind": "picture", "id": "main", "title": "Main", "views": [{
            "side": "front",
            "picture": { "file": "front.png", "credit": "a", "original": { "file": "orig.png" },
                         "cutout": { "holes": [[[18, 40], [22, 40], [22, 44], [18, 44]]] } },
            "frame": [0, 0, 40, 60],
            "screens": [{ "display": "main", "rect": [10, 10, 20, 16] }]
          }] }]
        }"#;
        let mut files = BTreeMap::from([("orig.png".to_owned(), b"original".to_vec())]);
        if let Some(p) = picture {
            files.insert("front.png".to_owned(), p);
        }
        Folder::new(Package::parse(text).expect("it reads"), files)
    }

    /// The tests' decoder: the original's token is [`original`]; any other bytes are a cutout's, kept as RGBA.
    fn decode(bytes: &[u8], _: Format) -> Result<Picture, String> {
        if bytes == b"original" {
            return Ok(original());
        }
        Picture::from_rgba(40, 60, bytes).ok_or_else(|| "not 40 x 60 RGBA".to_owned())
    }

    fn rgba(p: &Picture) -> Vec<u8> {
        (0..p.height)
            .flat_map(|y| (0..p.width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let i = (y * p.width + x) * 3;
                [p.rgb[i], p.rgb[i + 1], p.rgb[i + 2], p.alpha_at(x, y)]
            })
            .collect()
    }

    /// The ground goes, the body stays, the screen and the ring's hole are cut through; the picture so made is its
    /// recipe's, and one pixel changed is not.
    #[test]
    fn a_picture_is_made_from_its_original_and_held_to_its_recipe() {
        let f = folder(None);
        let view = &f.package.looks[0].views()[0];
        let made = make(&f, view, decode).expect("made");
        assert_eq!(
            (
                made.alpha_at(0, 0),
                made.alpha_at(20, 50),
                made.alpha_at(20, 15),
                made.alpha_at(20, 42)
            ),
            (0, 255, 0, 0),
            "the ground, the body, the screen, the hole"
        );
        let r = verify(&folder(Some(rgba(&made))), decode);
        assert!(r.is_ok(), "{:?}", r.errors);
        assert!(r.notes.iter().any(|n| n.contains("pixel for pixel")), "{:?}", r.notes);
        let mut changed = rgba(&made);
        changed[(50 * 40 + 20) * 4] ^= 0x10;
        let r = verify(&folder(Some(changed)), decode);
        assert!(r.errors.iter().any(|e| e.contains("(20, 50)")), "{:?}", r.errors);
        // its original not at hand: not made again, a note
        let mut away = folder(Some(rgba(&made)));
        away.files.remove("orig.png");
        let r = verify(&away, decode);
        assert!(
            r.is_ok() && r.notes.iter().any(|n| n.contains("not made again")),
            "{r:?}"
        );
    }

    /// A recipe's shade lies on the screen's glass and in no other hole, and the picture is held to it.
    #[test]
    fn a_shade_is_part_of_the_recipe() {
        let shaded = |picture: Option<Vec<u8>>| {
            let mut f = folder(picture);
            let crate::v5::Kind::Picture { views, .. } = &mut f.package.looks[0].kind else {
                panic!("a picture look");
            };
            let cutout = views[0].picture.cutout.as_mut().expect("a cutout");
            cutout.shade.top = vec![[0, 50], [8, 0]];
            f
        };
        let f = shaded(None);
        let made = make(&f, &f.package.looks[0].views()[0], decode).expect("made");
        assert_eq!(
            [10, 15, 18, 25, 42].map(|y| made.alpha_at(20, y)),
            [120, 40, 0, 0, 0],
            "the screen's first row, five below it, past the shade, its last row, the hole"
        );
        assert_eq!(made.alpha_at(20, 9), 255, "the body over the screen");
        let r = verify(&shaded(Some(rgba(&made))), decode);
        assert!(r.is_ok(), "{:?}", r.errors);
        let r = verify(&folder(Some(rgba(&made))), decode);
        assert!(r.errors.iter().any(|e| e.contains("(10, 10)")), "{:?}", r.errors);
    }
}
