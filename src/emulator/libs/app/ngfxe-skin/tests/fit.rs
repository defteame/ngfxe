// SPDX-License-Identifier: MPL-2.0

//! The fit on pictures made here: a circle, a rounded rectangle and a Bézier blob drawn as caps on a darker ground
//! (anti-aliased by 4 × 4 samples a pixel), each outline started off its edge and fitted back onto it; two keys side by
//! side fitted without sharing a pixel; a wobbly outline redrawn without its wobble; a cap of two keys cut back
//! along its gap; a cap's own edges found beyond a bevel and a lit streak on its face, and where its grey meets the
//! keymat's colour.

use ngfxe_skin::Picture;
use ngfxe_skin::fit::cap;
use ngfxe_skin::fit::curve::{Anchor, Curve, P, Piece};
use ngfxe_skin::fit::edges::{self, Band, Luma};
use ngfxe_skin::fit::{Job, Member, Model, fit, shared_pixel};
use ngfxe_skin::geom::ring_contains;
use ngfxe_skin::ring::Ring;

/// An outline from its ring's text.
fn curve(t: &str) -> Curve {
    Curve::of_ring(&Ring::read(&serde_json::from_str(t).expect("JSON")).expect("a ring"))
}

/// An outline from pieces written as path data (`M`, `L`, `C`, `Z`, absolute): each piece as it is.
fn pieces(t: &str) -> Curve {
    let mut it = t.split_whitespace();
    let mut start = [0.0, 0.0];
    let mut out = Vec::new();
    while let Some(w) = it.next() {
        let mut n = || -> f64 { it.next().and_then(|v| v.parse().ok()).expect("a number") };
        match w {
            "M" => start = [n(), n()],
            "L" => out.push(Piece::Line([n(), n()])),
            "C" => out.push(Piece::Cubic([n(), n()], [n(), n()], [n(), n()])),
            "Z" => {}
            other => panic!("{other}"),
        }
    }
    Curve::of_pieces(start, out)
}

/// A picture of `w × h` pixels: the ground at 60, each shape filled at 200, its edge anti-aliased.
fn draw(w: usize, h: usize, shapes: &[&Curve]) -> Picture {
    let rings: Vec<Vec<P>> = shapes
        .iter()
        .map(|c| c.fine(0.25).iter().map(|a| a.p).collect())
        .collect();
    let mut rgb = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let mut inside = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let (px, py) = (x as f64 + (sx as f64 + 0.5) / 4.0, y as f64 + (sy as f64 + 0.5) / 4.0);
                    if rings.iter().any(|r| ring_contains(r, px, py)) {
                        inside += 1;
                    }
                }
            }
            let v = (60.0 + 140.0 * f64::from(inside) / 16.0).round() as u8;
            let i = (y * w + x) * 3;
            rgb[i..i + 3].copy_from_slice(&[v, v, v]);
        }
    }
    Picture::new(w, h, rgb).expect("a picture")
}

fn alone(luma: &Luma, start: &Curve, model: Model) -> Curve {
    fit(&Job {
        master: start.clone(),
        model,
        members: vec![Member {
            mirror: None,
            luma,
            clear: Vec::new(),
            polarity: None,
            outer: false,
            band: None,
        }],
        tie: None,
    })
}

/// A curve moved and scaled about a point (a rounded corner's radius scaled with it), its numbers in hundredths as a
/// ring holds them.
fn moved(c: &Curve, by: P, scale: f64, about: P) -> Curve {
    let f = |p: P| {
        [
            about[0] + (p[0] - about[0]) * scale + by[0],
            about[1] + (p[1] - about[1]) * scale + by[1],
        ]
    };
    let anchors: Vec<Anchor> = c
        .anchors()
        .iter()
        .map(|a| Anchor {
            r: a.r * scale,
            ..a.mapped(f)
        })
        .collect();
    Curve::of_ring(&Curve::new(anchors).ring().expect("a ring"))
}

fn assert_fits(name: &str, truth: &Curve, start: &Curve, model: Model) {
    let pic = draw(120, 100, &[truth]);
    let luma = Luma::whole(&pic);
    let before = edges::score(&luma, start).0;
    let after = alone(&luma, start, model);
    let s = edges::score(&luma, &after).0;
    let d = edges::mean_distance(&after, truth);
    assert!(
        s.passes() && d < 0.3,
        "{name}: before {before:?}, after {s:?}, {d:.3} px from the truth"
    );
    assert!(!before.passes(), "{name}: the start already passed: {before:?}");
}

#[test]
fn a_circle_comes_back_onto_its_edge() {
    // a square whose corners are rounded to half its side
    let truth = curve("[[30, 20, 30], [90, 20, 30], [90, 80, 30], [30, 80, 30]]");
    let start = moved(&truth, [2.0, -1.5], 0.94, [60.0, 50.0]);
    assert_fits("circle", &truth, &start, Model::Own);
}

/// A rectangle whose corners are rounded to 8 px.
const ROUNDED: &str = "[[22, 20, 8], [98, 20, 8], [98, 80, 8], [22, 80, 8]]";

#[test]
fn a_rounded_rectangle_keeps_its_fillets() {
    let truth = curve(ROUNDED);
    let start = moved(&truth, [-2.0, 1.5], 1.04, [60.0, 50.0]);
    assert_fits("rounded rectangle", &truth, &start, Model::Own);
    // its rounded corners kept their radius, and are rounded corners still
    let pic = draw(120, 100, &[&truth]);
    let after = alone(&Luma::whole(&pic), &start, Model::Own);
    assert_eq!(after.anchors().len(), 4);
    for a in after.anchors() {
        assert!(a.is_rounded() && (a.r - 8.32).abs() < 0.2, "a fillet's radius: {a:?}");
    }
    let ring = after.ring().expect("a ring");
    assert_eq!(ring.fault(), None);
    assert!(ring.points().iter().all(|p| p.r() > 0), "{}", ring.text());
}

#[test]
fn a_bezier_blob_is_found_as_a_spline() {
    let truth = pieces("M 60 18 C 85 16 102 36 96 55 C 90 76 70 84 52 80 C 30 76 20 60 24 42 C 28 26 42 19 60 18 Z");
    let start = moved(&truth, [1.5, 2.0], 0.95, [60.0, 50.0]);
    assert_fits("blob, own", &truth, &start, Model::Own);
    assert_fits("blob, spline", &truth, &start, Model::Spline(12));
}

#[test]
fn a_wobbly_side_is_redrawn_smooth() {
    let truth = curve(ROUNDED);
    // the bottom side made of short curves that bend back and forth
    let wobbly = pieces(
        "M 30 20 L 90 20 C 95 20 98 23 98 28 L 98 72 C 98 77 95 80 90 80 C 80 78 72 82 62 79 C 52 76 45 82 38 79 \
         C 33 78 30 80 30 80 C 25 80 22 77 22 72 L 22 28 C 22 23 25 20 30 20 Z",
    );
    assert!(edges::wobbles(&wobbly) > 0, "the start wobbles");
    let pic = draw(120, 100, &[&truth]);
    let luma = Luma::whole(&pic);
    let after = alone(&luma, &wobbly, Model::Spline(16));
    let s = edges::score(&luma, &after).0;
    assert_eq!(s.wobbles, 0, "{s:?}");
    assert!(s.passes(), "{s:?}");
}

#[test]
fn two_neighbours_are_fitted_without_sharing_a_pixel() {
    // two caps 3 px apart, each started reaching over the gap into the other
    let a = curve("[[10, 20], [57, 20], [57, 80], [10, 80]]");
    let b = curve("[[60, 20], [107, 20], [107, 80], [60, 80]]");
    let pic = draw(120, 100, &[&a, &b]);
    let luma = Luma::whole(&pic);
    let sa = curve("[[12, 22], [60, 22], [60, 78], [12, 78]]");
    let fb = alone(&luma, &moved(&b, [-2.0, 0.0], 1.0, [0.0, 0.0]), Model::Own);
    let fa = fit(&Job {
        master: sa,
        model: Model::Own,
        members: vec![Member {
            mirror: None,
            luma: &luma,
            clear: vec![fb.clone()],
            polarity: None,
            outer: false,
            band: None,
        }],
        tie: None,
    });
    assert_eq!(shared_pixel(&fa, &fb), None);
    assert!(edges::mean_distance(&fa, &a) < 0.4 && edges::mean_distance(&fb, &b) < 0.4);
}

#[test]
fn a_cap_of_two_keys_is_cut_back_along_its_gap() {
    let truth = curve(ROUNDED);
    let pic = draw(120, 100, &[&truth]);
    let luma = Luma::whole(&pic);
    // the cap's two keys as they are: its upper and lower halves, a 4 px gap between, both a little off
    let up = curve("[[24, 21, 7], [96, 21, 7], [96, 48], [24, 48]]");
    let down = curve("[[24, 52], [96, 52], [96, 79, 7], [24, 79, 7]]");
    let (outer, hole) = cap::union(&[up.clone(), down.clone()], 8.0).expect("a union");
    assert!(hole.is_none());
    let fitted = alone(&luma, &outer, Model::Spline(16));
    assert!(edges::score(&luma, &fitted).0.passes());
    let parts = cap::parts(&fitted, None, &[up, down]).expect("two parts");
    assert_eq!(shared_pixel(&parts[0], &parts[1]), None);
    // each part on the cap's edge, the cut 4 px wide where it was
    let ya = parts[0]
        .fine(0.5)
        .iter()
        .map(|s| s.p[1])
        .fold(f64::NEG_INFINITY, f64::max);
    let yb = parts[1].fine(0.5).iter().map(|s| s.p[1]).fold(f64::INFINITY, f64::min);
    assert!((ya - 48.0).abs() < 0.1 && (yb - 52.0).abs() < 0.1, "{ya} {yb}");
}

/// A picture of `w × h` pixels painted in layers, each region its colour over those before (anti-aliased by 4 × 4
/// samples a pixel).
fn paint(w: usize, h: usize, ground: [u8; 3], layers: &[(&Curve, [u8; 3])]) -> Picture {
    let rings: Vec<(Vec<P>, [u8; 3])> = layers
        .iter()
        .map(|(c, rgb)| (c.fine(0.25).iter().map(|a| a.p).collect(), *rgb))
        .collect();
    let mut rgb = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f64; 3];
            for sy in 0..4 {
                for sx in 0..4 {
                    let (px, py) = (x as f64 + (sx as f64 + 0.5) / 4.0, y as f64 + (sy as f64 + 0.5) / 4.0);
                    let c = rings
                        .iter()
                        .rev()
                        .find(|(r, _)| ring_contains(r, px, py))
                        .map_or(ground, |(_, c)| *c);
                    for k in 0..3 {
                        acc[k] += f64::from(c[k]) / 16.0;
                    }
                }
            }
            let i = (y * w + x) * 3;
            for k in 0..3 {
                rgb[i + k] = acc[k].round() as u8;
            }
        }
    }
    Picture::new(w, h, rgb).expect("a picture")
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Curve {
    curve(&format!("[[{x0}, {y0}], [{x1}, {y0}], [{x1}, {y1}], [{x0}, {y1}]]"))
}

/// A fit on its cap's edges ([`Band`]) from a start, the band read where it starts.
fn on_band(luma: &Luma, start: &Curve) -> Curve {
    let band = Band::of(luma, start).expect("a band");
    fit(&Job {
        master: start.clone(),
        model: Model::Own,
        members: vec![Member {
            mirror: None,
            luma,
            clear: Vec::new(),
            polarity: None,
            outer: false,
            band: Some(band),
        }],
        tie: None,
    })
}

fn lowest(c: &Curve) -> f64 {
    c.fine(0.5).iter().map(|s| s.p[1]).fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn a_bevel_below_the_face_is_the_caps_and_the_gap_its_edge() {
    // a light face, a mid-grey bevel 5 px tall below it, a dark gap 3 px round the cap, the keymat beyond
    let cap = rect(30.0, 20.0, 90.0, 70.0);
    let face = rect(30.0, 20.0, 90.0, 65.0);
    let gap = rect(27.0, 17.0, 93.0, 73.0);
    let pic = paint(
        120,
        100,
        [50, 50, 50],
        &[(&gap, [18, 18, 18]), (&cap, [95, 95, 95]), (&face, [232, 232, 232])],
    );
    let luma = Luma::whole(&pic);
    // started on the face's own edge: the strongest change takes the face's lower edge, the cap's edges the bevel's
    let strongest = alone(&luma, &face, Model::Own);
    assert!((lowest(&strongest) - 65.0).abs() < 0.6, "{}", lowest(&strongest));
    let banded = on_band(&luma, &face);
    assert!((lowest(&banded) - 70.0).abs() < 0.6, "{}", lowest(&banded));
    assert!(
        edges::mean_distance(&banded, &cap) < 0.4,
        "{}",
        edges::mean_distance(&banded, &cap)
    );
    let band = Band::of(&luma, &face).expect("a band");
    assert!(edges::score_with(&luma, &banded, None, false, Some(&band)).0.passes());
    assert!(!edges::score_with(&luma, &face, None, false, Some(&band)).0.passes());
}

#[test]
fn the_keymats_colour_beyond_a_bevel_ends_the_cap_before_a_darker_line() {
    // the same cap on a blue keymat with no gap round it, a dark line 6 px below it: the cap ends where its grey meets
    // the blue, not at the line
    let cap = rect(30.0, 20.0, 90.0, 70.0);
    let face = rect(30.0, 20.0, 90.0, 65.0);
    let line = rect(20.0, 76.0, 100.0, 78.0);
    let pic = paint(
        120,
        100,
        [40, 60, 150],
        &[(&line, [12, 12, 12]), (&cap, [95, 95, 95]), (&face, [232, 232, 232])],
    );
    let luma = Luma::whole(&pic);
    let banded = on_band(&luma, &face);
    assert!((lowest(&banded) - 70.0).abs() < 0.8, "{}", lowest(&banded));
}

#[test]
fn a_lit_ridge_inside_a_dark_cap_is_no_edge() {
    // a dark cap with a lit streak 3 px wide inside its right side, a black gap round it, started on the streak: the
    // streak is no edge
    let cap = rect(30.0, 20.0, 90.0, 70.0);
    let streak = rect(80.0, 25.0, 83.0, 65.0);
    let gap = rect(27.0, 17.0, 93.0, 73.0);
    let pic = paint(
        120,
        100,
        [140, 160, 160],
        &[(&gap, [4, 4, 4]), (&cap, [36, 40, 40]), (&streak, [150, 165, 165])],
    );
    let luma = Luma::whole(&pic);
    let start = rect(34.0, 24.0, 83.0, 66.0);
    let banded = on_band(&luma, &start);
    assert!(
        edges::mean_distance(&banded, &cap) < 0.5,
        "{}",
        edges::mean_distance(&banded, &cap)
    );
}
