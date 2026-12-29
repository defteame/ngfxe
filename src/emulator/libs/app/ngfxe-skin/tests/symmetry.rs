// SPDX-License-Identifier: MPL-2.0

//! Every built-in picture view's keypad symmetric (`docs/architecture/apps.md#phone-skins`), in the frame the skin
//! editor mirrors in ([`frame_of`]): the one `cargo xtask skins fit` finds from the outlines the view stores
//! (`ngfxe_skin::fit::symmetry::view_frame`), else, on a keypad set all by hand, the one found from the boxes round its
//! pairs' and middle column's keys. A view with a pair and no frame fails. Each pair's right outline is its left's
//! mirror image there and each key of the middle column its own (about its own axis where the photo shows the middle
//! column off the pairs': `symmetry::middle_axis`); so is each pair of caps and each cap of the middle, and their holes.
//! Apart from the retained photo fits ([`photo_fit`]), one reflection matches all points, both handles, radii and
//! smooth joins ([`reflection`]). The drawing still has to agree in the frame the editor finds, within [`HAND_SET`].
//! The 7610's keypad is lopsided by design, as its photograph shows: its five-way key alone is held, by the same
//! measures, about its own centre ([`LOPSIDED`]). The closed 9500's pairs end differently where they run out to the
//! case, and are held but for those corners ([`OWN_ENDS`]). The 7710 has no two keys alike, and none is held to another
//! ([`UNLIKE`]).

use ngfxe_skin::fit::curve::{Axis, Curve, P};
use ngfxe_skin::fit::symmetry::{self, CENTRE, Frame, PAIRS, Part, Parts};
use ngfxe_skin::fit::{area_centroid, centroid};
use ngfxe_skin::ring::{Point, Ring, px2};
use ngfxe_skin::v5::{Cap, Key, Picture, Side, View};

mod support;

/// The farthest an outline may lie from its partner's mirror image (its own, a middle key's), reference pixels (a
/// view's [`per`]), drawn and point for point: half a pixel of a picture of 12 pixels a millimetre, where an eye sees
/// none.
const HAND_SET: f64 = 0.5;

/// Coordinates and handle lengths are written in hundredths of a pixel. Allow a rounding at both
/// ends of the reflection (at most √2 hundredths in all) and the line found from rounded points.
const ROUNDING: f64 = 0.02;

/// These three views retain the fit in the photograph's plane. The 3100 keeps the editor's point-for-point
/// check. On the 5140 only the pairs in [`photo_bound`] are checked by their drawn outline alone.
fn photo_fit(at: &str) -> bool {
    matches!(at, "npl-5/blue/front" | "npl-5/red/front" | "rh-19/blue/front")
}

/// The 5140's old fits with unequal control polygons. The first five are held to their measured
/// distances in picture pixels, the others to half a reference pixel as drawn.
fn photo_bound(at: &str, pair: &str, half: f64) -> Option<f64> {
    Some(match (at, pair) {
        ("npl-5/blue/front", "send|end") => 2.80,
        ("npl-5/blue/front", "lsk|rsk") => 3.15,
        ("npl-5/red/front", "send|end") => 1.95,
        ("npl-5/red/front", "lsk|rsk") => 2.38,
        ("npl-5/red/front", "2|2") => 0.99,
        ("npl-5/blue/front", "2|2") | ("npl-5/red/front", "1|3" | "7|9") => half,
        _ => return None,
    })
}

/// The packages whose keypad is lopsided by design, as the photograph shows (the 7610's sweeps round its five-way key
/// in arcs): no key of theirs mirrors another, and their five-way key alone is held, about its own centre
/// ([`five_way`]).
const LOPSIDED: [&str; 1] = ["rh-51"];

/// Whether the view `at` is of one of the [`LOPSIDED`] packages.
fn lopsided(at: &str) -> bool {
    at.split('/').next().is_some_and(|p| LOPSIDED.contains(&p))
}

/// The packages whose pairs end differently at their outer ends, as the phone's do: the closed 9500's keys run out to the
/// case, and its silver edge sweeps in from the right alone. Their outlines round those corners and no other point.
const OWN_ENDS: [&str; 1] = ["ra-2"];

/// The view `at` as its pairs mirror: the rounded outer corners of one of the [`OWN_ENDS`] packages' left out, on its
/// pairs' keys and on the caps they share. Any other view as it is.
fn inner(at: &str, v: &View) -> View {
    let mut v = v.clone();
    if at.split('/').next().is_some_and(|p| OWN_ENDS.contains(&p)) {
        let paired = |k: &str| PAIRS.iter().any(|(a, b)| *a == k || *b == k);
        let keys = v.keys.iter_mut().filter(|k| paired(&k.key)).map(|k| &mut k.outline);
        let caps = v.caps.iter_mut().filter(|c| c.keys.iter().all(|k| paired(k)));
        for ring in keys.chain(caps.map(|c| &mut c.outline)) {
            ring.points.retain(|p| p.r() == 0);
        }
    }
    v
}

/// The packages of phones with no two keys alike: the 7710's six tiles each follow the curve of its case beside its
/// display, and its other keys lie along the rim. [`the_7710_has_no_two_keys_alike`] holds that it is so.
const UNLIKE: [&str; 1] = ["rm-12"];

/// Whether the view `at` is of one of the [`UNLIKE`] packages.
fn unlike(at: &str) -> bool {
    at.split('/').next().is_some_and(|p| UNLIKE.contains(&p))
}

/// Each built-in picture view with keys: where it is (`<package>/<look>/<view>`), and the view.
fn built_in_views() -> Vec<(String, View)> {
    let mut out = Vec::new();
    for f in support::built_in() {
        for look in &f.package.looks {
            for v in look.views().iter().filter(|v| !v.keys.is_empty()) {
                out.push((format!("{}/{}/{}", f.package.id, look.id, v.name()), v.clone()));
            }
        }
    }
    out
}

/// A view's picture's pixels a reference picture's (its pixels a millimetre over 12, at least 1), as the fit takes
/// them.
fn per(v: &View) -> f64 {
    v.scale.map_or(1.0, |s| (f64::from(s) / 100.0 / 12.0).max(1.0))
}

/// The middle of the box round a ring's chord ring: where the skin editor takes a key to be when it finds a frame from
/// keys by their names.
fn box_middle(ring: &Ring) -> Option<P> {
    let c = ring.chords();
    let first = *c.first()?;
    let (lo, hi) = c.iter().fold((first, first), |(lo, hi), p| {
        ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
    });
    Some([f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])])
}

/// The frame the skin editor mirrors a view in: the one the fit finds from the outlines the view stores, else (a keypad
/// whose keys are all set by hand, which that leaves out) the one found from the middles of the boxes round the first
/// key of each name of the pairs and the middle column, keys set by hand among them.
fn frame_of(v: &View) -> Option<Frame> {
    symmetry::view_frame(v).or_else(|| {
        let at = |name: &str| {
            v.keys
                .iter()
                .find(|k| k.key == name)
                .and_then(|k| box_middle(&k.outline))
        };
        let pairs: Vec<(P, P)> = PAIRS.iter().filter_map(|(a, b)| Some((at(a)?, at(b)?))).collect();
        let centres: Vec<P> = CENTRE.iter().filter_map(|c| at(c)).collect();
        symmetry::frame(&pairs, &centres)
    })
}

/// Whether a view holds a pair: both keys of one of [`PAIRS`].
fn has_pair(v: &View) -> bool {
    let named = |n: &str| v.keys.iter().any(|k| k.key == n);
    PAIRS.iter().any(|(a, b)| named(a) && named(b))
}

/// How far ring `a`'s points, mirrored about `axis`, lie from ring `b`'s, point for point as the skin editor's mirror
/// mode answers them: as many points, `b`'s in the same order or the other way round from any start (only the other
/// way for an outline that is its own partner), the farthest at the best answer, pixels; `None` where they have not as
/// many points.
fn point_for_point(a: &Ring, b: &Ring, axis: &Axis, own: bool) -> Option<f64> {
    let n = a.points().len();
    if n == 0 || n != b.points().len() {
        return None;
    }
    let shift = Axis {
        at: [0.0, 0.0],
        ..*axis
    };
    let distance = |a: P, b: P| {
        let (x, y) = (a[0] - b[0], a[1] - b[1]);
        (x * x + y * y).sqrt()
    };
    let ways: &[bool] = if own { &[true] } else { &[false, true] };
    let mut best = f64::INFINITY;
    for &back in ways {
        for start in 0..n {
            let mut far = 0.0f64;
            for (i, p) in a.points().iter().enumerate() {
                let q = b.points()[if back { (start + n - i) % n } else { (start + i) % n }];
                if p.r() != q.r() || p.smooth() != q.smooth() {
                    far = f64::INFINITY;
                    break;
                }
                let (inside, outside) = if back {
                    (q.handle_out(), q.handle_in())
                } else {
                    (q.handle_in(), q.handle_out())
                };
                far = far
                    .max(distance(axis.mirror(px2(p.at())), px2(q.at())))
                    .max(distance(shift.mirror(px2(p.handle_in())), px2(inside)))
                    .max(distance(shift.mirror(px2(p.handle_out())), px2(outside)));
                if far >= best {
                    break;
                }
            }
            best = best.min(far);
        }
    }
    Some(best)
}

/// A pair of a view's outlines (or an outline that is its own partner) measured against the mirror image.
struct Measured {
    /// The pair's words: `1|3`, `5|5`, `cap 1+4|3+6`, `cap 2+5`, `hole of cap up+right+down+left`.
    what: String,
    /// The farthest the drawing of either lies from the other's mirror image, pixels (`symmetry::gap`).
    gap: f64,
    /// The farthest a point lies from its answer's mirror image ([`point_for_point`]): `None`, not as many points.
    points: Option<f64>,
}

impl Measured {
    /// Two rings measured about `axis` (`own`: one ring, its own partner).
    fn of(what: String, a: &Ring, b: &Ring, axis: &Axis, own: bool) -> Measured {
        let (_, gap) = symmetry::gap(&Curve::of_ring(a), &Curve::of_ring(b), axis);
        Measured {
            what,
            gap,
            points: point_for_point(a, b, axis, own),
        }
    }
}

/// A view's pairs measured in its frame: its keys' by the face's names (the first key of each name), then its caps', a
/// pair of caps or a cap its own mirror image, each with its hole.
fn measured(v: &View, frame: &Frame, rh18: bool) -> Vec<Measured> {
    // an outline that is its own partner: about its own axis where its middle stands off the frame's
    let own_axis = |ring: &Ring| symmetry::middle_axis(&frame.axis, centroid(&Curve::of_ring(ring)), per(v));
    let mut out = Vec::new();
    for (a, b) in PAIRS
        .iter()
        .map(|(a, b)| (*a, *b))
        .chain(CENTRE.iter().map(|&c| match (rh18, c) {
            (true, "up") => ("power", "up"),
            (true, "down") => ("clear", "down"),
            _ => (c, c),
        }))
    {
        let key = |n: &str| v.keys.iter().find(|k| k.key == n);
        let (Some(ka), Some(kb)) = (key(a), key(b)) else {
            continue;
        };
        let own = a == b;
        let axis = if own { own_axis(&ka.outline) } else { frame.axis };
        out.push(Measured::of(format!("{a}|{b}"), &ka.outline, &kb.outline, &axis, own));
    }
    for (ci, c) in v.caps.iter().enumerate() {
        let (d, own) = if symmetry::self_cap(v, ci) {
            (c, true)
        } else {
            match symmetry::cap_partner(v, ci, |_| true) {
                Some(cj) if cj > ci => (&v.caps[cj], false),
                _ => continue,
            }
        };
        let words = if own {
            c.keys.join("+")
        } else {
            format!("{}|{}", c.keys.join("+"), d.keys.join("+"))
        };
        let axis = if own { own_axis(&c.outline) } else { frame.axis };
        out.push(Measured::of(format!("cap {words}"), &c.outline, &d.outline, &axis, own));
        match (&c.hole, &d.hole) {
            (Some(ha), Some(hb)) => out.push(Measured::of(format!("hole of cap {words}"), ha, hb, &axis, own)),
            (None, None) => {}
            _ => out.push(Measured {
                what: format!("hole of cap {words}"),
                gap: f64::INFINITY,
                points: None,
            }),
        }
    }
    out
}

/// A view's five-way key measured about its own centre, the middle of its directions' cap, and that centre: left and
/// right each other's mirror image about the upright line through it and up and down about the level one; each direction
/// its own about the line along it; the press, the cap and the cap's hole their own about the upright line. `None` for a
/// view with no such cap.
fn five_way(v: &View) -> Option<(Vec<Measured>, P)> {
    let cap = v.caps.iter().find(|c| c.keys.iter().any(|k| k == "up"))?;
    let centre = centroid(&Curve::of_ring(&cap.outline));
    let upright = Axis::upright(centre[0], 0.0);
    let level = Axis {
        at: centre,
        dir: [1.0, 0.0],
        keystone: 0.0,
        skew: 0.0,
    };
    let key = |n: &str| v.keys.iter().find(|k| k.key == n);
    let mut out = Vec::new();
    for (a, b, axis) in [
        ("left", "right", &upright),
        ("up", "down", &level),
        ("up", "up", &upright),
        ("down", "down", &upright),
        ("left", "left", &level),
        ("right", "right", &level),
        ("select", "select", &upright),
    ] {
        let (Some(ka), Some(kb)) = (key(a), key(b)) else {
            continue;
        };
        out.push(Measured::of(format!("{a}|{b}"), &ka.outline, &kb.outline, axis, a == b));
    }
    let what = format!("cap {}", cap.keys.join("+"));
    if let Some(hole) = &cap.hole {
        out.push(Measured::of(format!("hole of {what}"), hole, hole, &upright, true));
    }
    out.push(Measured::of(what, &cap.outline, &cap.outline, &upright, true));
    Some((out, centre))
}

/// A mirror line found without the photograph's perspective. The mean points of all left outlines
/// and all right outlines are themselves a pair. Their perpendicular bisector is the mirror line.
/// Pairing the outlines by name makes this independent of point order or where a ring starts.
fn reflection(v: &View) -> Option<Axis> {
    let key = |name: &str| v.keys.iter().find(|k| k.key == name);
    let (mut left, mut right) = ([0.0; 2], [0.0; 2]);
    let mut n = 0_u32;
    for &(a, b) in &PAIRS {
        let (Some(l), Some(r)) = (key(a), key(b)) else { continue };
        for (p, q) in l.outline.points().iter().zip(r.outline.points()) {
            for j in 0..2 {
                left[j] += px2(p.at())[j];
                right[j] += px2(q.at())[j];
            }
            n += 1;
        }
    }
    let (x, y) = (right[0] - left[0], right[1] - left[1]);
    let len = (x * x + y * y).sqrt();
    (len > 0.0).then(|| Axis {
        at: [0, 1].map(|j| f64::midpoint(left[j], right[j]) / f64::from(n)),
        dir: [-y / len, x / len],
        keystone: 0.0,
        skew: 0.0,
    })
}

/// The drawings in the editor's frame, a lopsided keypad's five-way key about its own centre. A view with pairs must
/// have a frame.
fn off_mirror(at: &str, v: &View) -> Option<Vec<String>> {
    let v = &inner(at, v);
    let half = HAND_SET * per(v);
    let mut off = Vec::new();
    let (all, words) = if lopsided(at) {
        let Some((all, [x, y])) = five_way(v) else {
            return Some(vec![format!("{at}: a lopsided keypad, and no five-way key to hold")]);
        };
        (all, format!("about the five-way key's own centre ({x:.2}, {y:.2})"))
    } else {
        let frame = frame_of(v)?;
        (
            measured(v, &frame, at == "rh-18/charcoal-light-grey/front"),
            frame.words(),
        )
    };
    for m in all {
        let points = m.points.unwrap_or(f64::INFINITY);
        if let Some(limit) = photo_bound(at, &m.what, half) {
            if m.gap > limit {
                off.push(format!(
                    "{at} {}: drawn {:.2} px, at most {limit:.2} ({words})",
                    m.what, m.gap
                ));
            } else if m.gap.max(points) <= half || (limit > half && m.gap <= half) {
                off.push(format!("{at} {}: tighten its limit", m.what));
            }
        } else if m.gap.max(points) > half {
            off.push(format!(
                "{at} {}: drawn {:.2} px, point for point {points:.2} px, at most {half:.2} ({words})",
                m.what, m.gap
            ));
        }
    }
    Some(off)
}

#[test]
fn every_pair_reflects_its_points_handles_and_radii_in_one_line() {
    let mut off = Vec::new();
    for (at, v) in built_in_views() {
        if !has_pair(&v) || photo_fit(&at) || unlike(&at) {
            continue;
        }
        let v = inner(&at, &v);
        let all = if lopsided(&at) {
            five_way(&v).expect("a five-way key").0
        } else {
            let mut frame = frame_of(&v).expect("a frame");
            frame.axis = reflection(&v).expect("two distinct halves");
            measured(&v, &frame, at == "rh-18/charcoal-light-grey/front")
        };
        for m in all {
            let far = m.points.unwrap_or(f64::INFINITY);
            if far > ROUNDING {
                off.push(format!("{at} {}: {far:.4} px", m.what));
            }
        }
    }
    assert!(off.is_empty(), "outlines do not mirror:\n{}", off.join("\n"));
}

/// The 6230's blue dot centres its keymat. The dark sides to the left of the lit faces belong
/// to the keys, just inside the chrome strip. The former outlines were symmetric but missed those sides.
#[test]
fn the_middle_column_tracks_the_blue_dot_and_includes_the_shadows() {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at == "rh-12/graphite/front")
        .expect("the 6230 front");
    let key = |name: &str| &v.keys.iter().find(|k| k.key == name).expect("a key").outline;
    let pad = &v
        .caps
        .iter()
        .find(|c| c.keys.iter().any(|k| k == "up"))
        .expect("five-way cap")
        .outline;
    // [C] Centre of the blue pixels in the photograph, in picture pixels.
    let [x, y] = box_middle(key("select")).expect("Select");
    assert!((x - 573.67).abs() < 0.01 && (y - 1204.30).abs() < 0.01, "{x} {y}");
    for (what, ring, edge) in [
        ("five-way", pad, 447.0),
        ("2", key("2"), 451.0),
        ("5", key("5"), 455.0),
        ("8", key("8"), 460.0),
        ("0", key("0"), 466.0),
    ] {
        let [mid, _] = box_middle(ring).expect("outline");
        let left = ring.chords().iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        assert!(
            (mid - x).abs() < 0.02 && (left - edge).abs() < 2.0,
            "{what}: middle {mid}, left {left}"
        );
    }
}

/// Each 3220 front's middle button stands at the height of its printed dash, on the keypad's axis: the photos show the
/// dash up to 1.7 pixels beside that axis, which every pair of keys mirrors in. The hole in the directions' cap has the
/// button's outline, and the directions keep one distance from it all round.
#[test]
fn the_3220_middle_buttons_stand_at_the_height_of_their_dashes() {
    let views = built_in_views();
    // [C] The middle of the dash's white pixels, each weighted by its brightness, in picture pixels; and how far beside
    // the axis it lies.
    for (look, dash, beside) in [
        ("nfc-shell", [1558.90, 934.95], 1.04),
        ("blue", [435.97, 733.72], 0.13),
        ("red", [437.92, 729.39], 1.72),
        ("fun-shell-red", [434.74, 741.30], 0.79),
    ] {
        let at = format!("rh-37/{look}/front");
        let (_, v) = views.iter().find(|(a, _)| *a == at).expect("a 3220 front");
        let key = |name: &str| v.keys.iter().find(|k| k.key == name).expect("a key");
        let select = &key("select").outline;
        let [x, y] = area_centroid(&select.chords());
        let axis = reflection(v).expect("the keypad's axis");
        let (dx, dy) = (x - dash[0], y - dash[1]);
        let along = dx * axis.dir[0] + dy * axis.dir[1];
        let across = (dx * axis.dir[1] - dy * axis.dir[0]).abs();
        assert!(along.abs() < 0.05, "{at}: {along:.2} px above or below its dash");
        assert!((across - beside).abs() < 0.05, "{at}: {across:.2} px beside its dash");
        let cap = v.caps.iter().find(|c| c.keys.iter().any(|k| k == "up")).expect("a cap");
        assert_eq!(cap.hole.as_ref(), Some(select), "{at}");
        let gaps = ["up", "right", "down", "left"].map(|n| {
            let near = |p: P| to_outline(p, &key(n).outline);
            select.chords().into_iter().map(near).fold(f64::INFINITY, f64::min)
        });
        let (least, most) = gaps
            .iter()
            .fold((f64::INFINITY, 0.0_f64), |(a, b), &g| (a.min(g), b.max(g)));
        assert!(least > 4.0 && most - least < 0.2, "{at}: {gaps:?}");
    }
}

/// The 1100's two arrows sit to the right of the blue dash. The rubber slopes from each arrow to the case
/// on one side and to the dash on the other. Their partners on the left are Power and Clear. The blue dash
/// and four keys below it reflect about x = 240.5, each its own partner.
const RH18_PAIRS: [(&str, &str); 11] = [
    ("power", "up"),
    ("clear", "down"),
    ("select", "select"),
    ("1", "3"),
    ("4", "6"),
    ("7", "9"),
    ("*", "#"),
    ("2", "2"),
    ("5", "5"),
    ("8", "8"),
    ("0", "0"),
];

/// Reflect eight smooth anchors about the dash to the hundredth of a pixel, including their handles.
/// Walking a reflected ring backwards exchanges the arriving and departing handles. Allow any starting point.
fn rh18_matches(left: &Ring, right: &Ring) -> bool {
    let (a, b) = (left.points(), right.points());
    a.len() == 8
        && b.len() == 8
        && (0..8).any(|start| {
            a.iter().enumerate().all(|(i, p)| {
                let [x, y] = p.at();
                let [dx, dy] = p.handle_in();
                let [ex, ey] = p.handle_out();
                p.smooth()
                    && p.has_in()
                    && p.has_out()
                    && Point::curve([48_100 - x, y], [-ex, ey], [-dx, dy], true) == b[(start + 8 - i) % 8]
            })
        })
}

fn rh18_mismatches(v: &View) -> Vec<(&'static str, &'static str)> {
    let ring = |name: &str| &v.keys.iter().find(|k| k.key == name).expect("a key").outline;
    RH18_PAIRS
        .into_iter()
        .filter(|(a, b)| !rh18_matches(ring(a), ring(b)))
        .collect()
}

#[test]
fn the_1100_reflects_the_grooves_and_their_tangents_about_the_dash() {
    let (at, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("rh-18/"))
        .expect("the 1100's view");
    assert_eq!(v.keys.len(), 17);
    assert!(rh18_mismatches(&v).is_empty(), "{:?}", rh18_mismatches(&v));
    // At 1.5 times its height the app would draw Power as a thin rim switch (sideMarks.ts).
    let power = v.keys.iter().find(|k| k.key == "power").expect("Power");
    let [l, t, r, b] = power.outline.bounds().expect("Power's bounds");
    assert!(r - l < 1.5 * (b - t), "Power belongs on the face");

    // A single hundredth on the outgoing handle alone, leaving all the anchors where they are.
    let mut changed = v.clone();
    let up = changed.keys.iter_mut().find(|k| k.key == "up").expect("Up");
    let Point::Curve(c) = &mut up.outline.points[0] else {
        panic!("expected the tangent on Up")
    };
    c.out[0] += 1;
    assert_eq!(rh18_mismatches(&changed), [("power", "up")]);

    // Clear two pixels out of place and the 5 key a hundredth off the dash. Each affects only its own pair.
    for (name, dx, pair) in [("clear", 200, ("clear", "down")), ("5", 1, ("5", "5"))] {
        let mut moved = v.clone();
        let key = moved.keys.iter_mut().find(|k| k.key == name).expect("a key");
        for p in &mut key.outline.points {
            let [x, y] = p.at();
            *p = p.with_at([x + dx, y]);
        }
        assert_eq!(rh18_mismatches(&moved), [pair]);
        if name == "clear" {
            let off = off_mirror(&at, &moved).expect("a frame");
            assert!(
                off.iter().any(|line| line.starts_with(&format!("{at} clear|down:"))),
                "{off:?}"
            );
        }
    }
}

/// The raised round power button and its side wall are one target. The two finger rests on each
/// side are separated by the same narrow groove. Probe both edges of it and its empty centre.
#[test]
fn the_1100_fills_both_upper_rows_without_crossing_the_grooves() {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("rh-18/"))
        .expect("the 1100's view");
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    for (x, upper, lower) in [(176.5, "power", "clear"), (304.5, "up", "down")] {
        for dx in [-19.0, 0.0, 19.0] {
            assert_eq!(hits(x + dx, 374.5), [upper]);
            assert_eq!(hits(x + dx, 420.0), [lower]);
        }
        assert_eq!(hits(x, 395.0), [upper]);
        assert!(hits(x, 399.4).is_empty());
        assert_eq!(hits(x, 404.0), [lower]);
    }
    for (x, y) in [(240.5, 402.0), (212.0, 442.0), (269.0, 442.0)] {
        assert_eq!(hits(x, y), ["select"]);
    }
}

/// The white dot on the press picture locates the centre of the 7610's five-way key. On the four axes the
/// middle button's lip is 27.5 px out. Allow the directions 4 px beyond the visible rim at about 48 px, with
/// the dark surround beyond that clear of both the five-way key and the neighbouring faces.
#[test]
fn the_7610_keeps_the_five_way_key_on_its_dot_and_clear_of_its_neighbours() {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("rh-51/"))
        .expect("the 7610's view");
    let (_, [cx, cy]) = five_way(&v).expect("its five-way key");
    assert!(
        (cx - 256.69).abs() < 0.02 && (cy - 710.56).abs() < 0.02,
        "centre at {cx}, {cy}"
    );
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    let press = |name: &str, x: f64, y: f64| {
        assert_eq!(hits(cx + x, cy + y), [name], "at offset {x}, {y}");
    };
    // Six CSS pixels either side of the aim at the scale of the 176-pixel screen in its 303-pixel opening.
    let step = 6.0 * 303.0 / 176.0;
    let square = |name, dx: f64, dy: f64| {
        for x in [-step, 0.0, step] {
            for y in [-step, 0.0, step] {
                press(name, dx + x, dy + y);
            }
        }
    };
    square("select", 0.0, 0.0);
    for (name, dx, dy) in [
        ("up", 0.0, -1.0),
        ("right", 1.0, 0.0),
        ("down", 0.0, 1.0),
        ("left", -1.0, 0.0),
    ] {
        press("select", 27.0 * dx, 27.0 * dy);
        for r in [28.5, 48.0, 51.0] {
            press(name, r * dx, r * dy);
        }
        assert!(hits(cx + 53.0 * dx, cy + 53.0 * dy).is_empty(), "past the {name} rim");
        square(name, 39.25 * dx, 39.25 * dy);
    }
    // The edges of the adjacent keys facing the cap, about 5 px in from the nearest point along each key.
    for (name, x, y) in [
        ("lsk", 189.53, 703.45),
        ("rsk", 323.09, 703.96),
        ("menu", 193.54, 724.83),
        ("clear", 319.66, 727.81),
        ("1", 252.48, 776.07),
        ("2", 304.85, 767.99),
    ] {
        assert_eq!(hits(x, y), [name]);
    }
}

/// How far a point lies from a ring's outline, pixels.
fn to_outline([x, y]: P, ring: &Ring) -> f64 {
    let chords = ring.chords();
    chords
        .iter()
        .zip(chords.iter().cycle().skip(1))
        .map(|(a, b)| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let long = dx * dx + dy * dy;
            let along = if long > 0.0 {
                (((x - a[0]) * dx + (y - a[1]) * dy) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (ex, ey) = (x - a[0] - along * dx, y - a[1] - along * dy);
            (ex * ex + ey * ey).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// The keys of a view that a press can't light an edge of, one a line. The app lights a cap's key along the cap's own
/// edge and draws none between two keys of one cap: a key no part of whose outline comes within [`HAND_SET`] of that
/// edge shows a press as a faint tint alone. So does a middle button inside its directions' cap where the cap has no
/// hole for it.
fn covered(at: &str, v: &View) -> Vec<String> {
    let half = HAND_SET * per(v);
    let mut out = Vec::new();
    for cap in &v.caps {
        for key in v.keys.iter().filter(|k| cap.keys.contains(&k.key)) {
            let near = key
                .outline
                .chords()
                .iter()
                .flat_map(|p| {
                    std::iter::once(&cap.outline)
                        .chain(&cap.hole)
                        .map(|r| to_outline(*p, r))
                })
                .fold(f64::INFINITY, f64::min);
            if near > half {
                out.push(format!(
                    "{at} {}: {near:.1} px inside the cap {}",
                    key.key,
                    cap.keys.join("+")
                ));
            }
        }
        let middle = v.keys.iter().find(|k| k.key == "select" && !cap.keys.contains(&k.key));
        if let Some([x, y]) = middle.and_then(|k| box_middle(&k.outline))
            && cap.outline.contains(x, y)
            && !cap.hole.as_ref().is_some_and(|h| h.contains(x, y))
        {
            out.push(format!("{at} select: no hole for it in the cap {}", cap.keys.join("+")));
        }
    }
    out
}

/// A held key shows its edge on every built-in picture: none lies covered inside a cap it shares.
#[test]
fn every_key_of_a_shared_cap_has_an_edge_to_light() {
    let views = built_in_views();
    let all: Vec<String> = views.iter().flat_map(|(at, v)| covered(at, v)).collect();
    assert_eq!(all, Vec::<String>::new());
    // the 6230's middle button put back into its directions' cap, and the cap's hole closed over it
    let (at, v) = views
        .iter()
        .find(|(at, _)| at == "rh-12/graphite/front")
        .expect("the 6230");
    let changed = |change: fn(&mut Cap)| {
        let mut v = v.clone();
        change(
            v.caps
                .iter_mut()
                .find(|c| c.keys.iter().any(|k| k == "up"))
                .expect("its directions' cap"),
        );
        covered(at, &v)
    };
    let shared = changed(|c| {
        c.keys.push("select".to_owned());
        c.hole = None;
    });
    assert_eq!(
        shared,
        ["rh-12/graphite/front select: 74.2 px inside the cap up+right+down+left+select"]
    );
    let closed = changed(|c| c.hole = None);
    assert_eq!(
        closed,
        ["rh-12/graphite/front select: no hole for it in the cap up+right+down+left"]
    );
}

/// The 7610's middle button is a key of its own, and its directions' cap has a hole with its outline.
#[test]
fn the_7610_lights_its_middle_button_with_an_edge_of_its_own() {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("rh-51/"))
        .expect("the 7610's view");
    let select = v.keys.iter().find(|k| k.key == "select").expect("its middle button");
    let [cap] = &v.caps[..] else {
        panic!("one cap, the directions': {}", v.caps.len());
    };
    assert_eq!(cap.keys, ["up", "right", "down", "left"]);
    assert_eq!(cap.hole.as_ref(), Some(&select.outline));
    // the button ends on the very edge where the directions begin: across it in steps of 0.005 px a press always finds
    // one key, from each axis to near the cuts along the diagonals (each angle a right triangle's sides over its
    // longest)
    let (_, [cx, cy]) = five_way(&v).expect("its five-way key");
    let hits = |radius: f64, x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(cx + radius * x, cy + radius * y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    for (a, b, c) in [
        (1.0, 0.0, 1.0),
        (24.0, 7.0, 25.0),
        (12.0, 5.0, 13.0),
        (15.0, 8.0, 17.0),
        (4.0, 3.0, 5.0),
        (21.0, 20.0, 29.0),
    ] {
        for (along, across) in [(a / c, b / c), (a / c, -b / c)] {
            for (name, x, y) in [
                ("right", along, across),
                ("down", across, along),
                ("left", -along, across),
                ("up", across, -along),
            ] {
                let mut found = Vec::new();
                for step in 0..=40 {
                    let radius = 27.55 + f64::from(step) * 0.005;
                    let hit = hits(radius, x, y);
                    assert_eq!(hit.len(), 1, "{hit:?} at {radius:.3} px towards {name}: {x}, {y}");
                    found.extend(hit);
                }
                found.dedup();
                assert_eq!(found, ["select", name], "outwards at {x}, {y}");
            }
        }
    }
}

#[test]
fn a_lopsided_keypad_holds_its_five_way_key_about_its_own_centre() {
    let (at, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("rh-51/"))
        .expect("the 7610's view");
    assert_eq!(off_mirror(&at, &v).expect("its measures"), Vec::<String>::new());
    let (all, _) = five_way(&v).expect("its five-way key");
    assert_eq!(all.len(), 9, "the five-way key's measures");
    // its right key moved 2 px to the right: no longer left's mirror image, still its own across the level line
    let mut moved = v.clone();
    let right = moved.keys.iter_mut().find(|k| k.key == "right").expect("its right key");
    for p in &mut right.outline.points {
        let [x, y] = p.at();
        *p = p.with_at([x + 200, y]);
    }
    let off = off_mirror(&at, &moved).expect("its measures");
    assert!(
        off.len() == 1 && off[0].starts_with(&format!("{at} left|right: drawn 2.00 px, point for point 2.00 px")),
        "{off:?}"
    );
}

/// The 6600 stands a third of a degree off the upright on its press photograph, and its outlines with it. The joystick
/// is small, so its directions take the recessed plate round it. Down has the least room, between the stick and the
/// groove above the 2 key: six CSS pixels either side of the aim still press each of the five.
#[test]
fn the_6600_gives_its_joystick_the_plate_round_it_down_to_the_groove() {
    let (at, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("nhl-10/"))
        .expect("the 6600's view");
    let axis = reflection(&v).expect("its pairs");
    let tilt = (axis.dir[0] / axis.dir[1]).abs();
    assert!((tilt - 0.006_15).abs() < 0.000_1, "{at}: the axis leans by {tilt}");
    let key = |name: &str| &v.keys.iter().find(|k| k.key == name).expect("a key").outline;
    let [cx, cy] = centroid(&Curve::of_ring(key("select")));
    assert!(
        (cx - 481.64).abs() < 0.02 && (cy - 1215.0).abs() < 0.02,
        "the stick at {cx}, {cy}"
    );
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    // Six CSS pixels at the scale of the 176-pixel screen in its 571-pixel opening.
    let step = 6.0 * 571.0 / 176.0;
    for (name, dx, dy) in [
        ("select", 0.0, 0.0),
        ("up", 0.0, -71.0),
        ("right", 71.0, 0.0),
        ("down", 0.0, 54.5),
        ("left", -71.0, 0.0),
    ] {
        for x in [-step, 0.0, step] {
            for y in [-step, 0.0, step] {
                assert_eq!(hits(cx + dx + x, cy + dy + y), [name], "{name} at {x}, {y}");
            }
        }
    }
    // past the plate's foot the groove is nobody's, and the 2 key begins on its far side
    assert_eq!(hits(cx, cy + 74.0), ["down"]);
    assert!(hits(cx, cy + 76.3).is_empty());
    assert_eq!(hits(cx, cy + 79.0), ["2"]);
    // the press is a key of its own with the directions' inner edges: across them there is always one key
    let [cap] = &v.caps[..] else {
        panic!("one cap, the directions': {}", v.caps.len());
    };
    assert_eq!(cap.keys, ["up", "right", "down", "left"]);
    assert_eq!(cap.hole.as_ref(), Some(key("select")));
    for (name, dx, dy) in [
        ("up", 0.0, -1.0),
        ("right", 1.0, 0.0),
        ("down", 0.0, 1.0),
        ("left", -1.0, 0.0),
    ] {
        let mut found = Vec::new();
        for i in 0..=40 {
            let r = 33.9 + f64::from(i) * 0.005;
            let hit = hits(cx + r * dx, cy + r * dy);
            assert_eq!(hit.len(), 1, "{hit:?} at {r:.3} px towards {name}");
            found.extend(hit);
        }
        found.dedup();
        assert_eq!(found, ["select", name]);
    }
}

/// The 6600's outlines run beside the grooves of its keypad: the middle of a groove is no key's, and the keys on its two
/// sides begin about 1.5 pixels from it. Menu and the pencil stand at the left and C at the right with no partner across
/// the phone, so none of the three is mirrored.
#[test]
fn the_6600_keeps_its_keys_beside_their_grooves() {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("nhl-10/"))
        .expect("the 6600's view");
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    // [C] The middle of each groove on the photograph, in picture pixels, the way across it, and the keys on its two
    // sides.
    for (x, y, (dx, dy), before, after) in [
        (281.4, 1266.6, (-0.23, 0.97), "lsk", "1"),
        (681.3, 1269.3, (0.22, 0.98), "rsk", "3"),
        (280.8, 1358.1, (-0.25, 0.97), "1", "4"),
        (680.8, 1360.7, (0.24, 0.97), "3", "6"),
        (280.2, 1449.3, (-0.28, 0.96), "4", "7"),
        (680.2, 1451.8, (0.27, 0.96), "6", "9"),
        (279.6, 1539.0, (-0.32, 0.95), "7", "*"),
        (679.6, 1541.4, (0.31, 0.95), "9", "#"),
        (480.6, 1386.1, (-0.01, 1.00), "2", "5"),
        (480.0, 1479.7, (-0.01, 1.00), "5", "8"),
        (479.4, 1573.4, (-0.01, 1.00), "8", "0"),
        (364.0, 1299.3, (1.00, 0.01), "1", "2"),
        (377.0, 1399.4, (1.00, 0.01), "4", "5"),
        (385.8, 1491.4, (1.00, 0.01), "7", "8"),
        (393.0, 1589.5, (1.00, 0.01), "*", "0"),
    ] {
        assert!(hits(x, y).is_empty(), "between {before} and {after}: {:?}", hits(x, y));
        assert_eq!(hits(x - 2.5 * dx, y - 2.5 * dy), [before]);
        assert_eq!(hits(x + 2.5 * dx, y + 2.5 * dy), [after]);
    }
    for name in ["menu", "edit", "clear"] {
        assert!(!PAIRS.iter().any(|(a, b)| *a == name || *b == name));
        assert!(v.keys.iter().any(|k| k.key == name), "{name}");
    }
}

/// The closed 9500 leans by a third of a degree on its press picture, and its keypad's mirror line with it. Every pair
/// ends on its own line at the case, the upper corner farther from its partner's mirror image than the lower one: were
/// they alike, the pair would be held whole.
#[test]
fn the_9500_ends_its_pairs_at_the_edges_of_its_case() {
    let (at, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at == "ra-2/silver/front@closed")
        .expect("the closed 9500");
    let axis = reflection(&inner(&at, &v)).expect("its pairs");
    let lean = axis.dir[0] / axis.dir[1];
    assert!((lean + 0.005_04).abs() < 0.000_1, "{at}: the axis leans by {lean}");
    // a key's two rounded corners, the upper one first
    let corners = |name: &str| {
        let key = v.keys.iter().find(|k| k.key == name).expect("a key");
        let mut out: Vec<P> = key
            .outline
            .points()
            .iter()
            .filter(|p| p.r() > 0)
            .map(|p| px2(p.at()))
            .collect();
        out.sort_by(|a, b| a[1].total_cmp(&b[1]));
        out
    };
    for (a, b) in PAIRS.into_iter().filter(|(a, _)| *a != "left") {
        let (left, right) = (corners(a), corners(b));
        assert_eq!([left.len(), right.len()], [2, 2], "{a}|{b}");
        let off: Vec<f64> = left
            .iter()
            .zip(&right)
            .map(|(p, q)| {
                let m = axis.mirror(*p);
                let d = [m[0] - q[0], m[1] - q[1]];
                (d[0] * d[0] + d[1] * d[1]).sqrt()
            })
            .collect();
        assert!(off[0] > off[1] && off[1] > 3.0, "{a}|{b}: {off:?}");
    }
}

/// The closed 9500's outlines run beside the grooves of its keypad: the dark line of each is no key's, and seven pixels
/// to either side of it are the keys beside it. A finger's six CSS pixels off the aim still press each key of the
/// five-way key.
#[test]
fn the_9500_keeps_its_phone_keys_beside_their_grooves() {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at == "ra-2/silver/front@closed")
        .expect("the closed 9500");
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    // [C] The dark line of each groove on the photograph, in picture pixels (its brightness averaged over nine pixels
    // along the groove), the way across it, and the keys on its two sides.
    for (x, y, (dx, dy), before, after) in [
        (290.0, 1019.9, (0.0, 1.0), "lsk", "send"),
        (290.0, 1137.6, (0.0, 1.0), "send", "1"),
        (290.0, 1252.4, (0.0, 1.0), "1", "4"),
        (290.0, 1366.5, (0.0, 1.0), "4", "7"),
        (300.0, 1484.1, (0.0, 1.0), "7", "*"),
        (640.0, 1022.1, (0.0, 1.0), "rsk", "end"),
        (640.0, 1139.6, (0.0, 1.0), "end", "3"),
        (640.0, 1253.9, (0.0, 1.0), "3", "6"),
        (630.0, 1369.4, (0.0, 1.0), "6", "9"),
        (620.0, 1486.0, (0.0, 1.0), "9", "#"),
        (400.2, 1206.7, (0.552, -0.834), "1", "2"),
        (515.5, 1207.7, (0.552, 0.834), "2", "3"),
        (400.8, 1319.3, (0.552, -0.834), "4", "5"),
        (513.1, 1319.1, (0.552, 0.834), "5", "6"),
        (403.5, 1436.7, (0.552, -0.834), "7", "8"),
        (510.0, 1435.9, (0.552, 0.834), "8", "9"),
        (406.1, 1547.9, (0.552, -0.834), "*", "0"),
        (506.8, 1549.2, (0.552, 0.834), "0", "#"),
    ] {
        assert!(hits(x, y).is_empty(), "between {before} and {after}: {:?}", hits(x, y));
        assert_eq!(hits(x - 7.0 * dx, y - 7.0 * dy), [before]);
        assert_eq!(hits(x + 7.0 * dx, y + 7.0 * dy), [after]);
    }
    let key = |name: &str| &v.keys.iter().find(|k| k.key == name).expect("a key").outline;
    let [cx, cy] = centroid(&Curve::of_ring(key("select")));
    // at the scale of the cover display's 130 pixels in their 354-pixel opening
    let step = 6.0 * 354.0 / 130.0;
    for (name, dx, dy) in [
        ("select", 0.0, 0.0),
        ("up", 0.0, -67.0),
        ("right", 67.0, 0.0),
        ("down", 0.0, 67.0),
        ("left", -67.0, 0.0),
    ] {
        for x in [-step, 0.0, step] {
            for y in [-step, 0.0, step] {
                assert_eq!(hits(cx + dx + x, cy + dy + y), [name], "{name} at {x}, {y}");
            }
        }
    }
}

/// The open 9500 shows 75 keys, no two of them over each other's middle, and its joystick's four directions take the
/// plate round its dish.
#[test]
fn the_open_9500_has_every_key_of_its_keyboard_and_a_joystick() {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at == "ra-2/silver/front@open")
        .expect("the open 9500");
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(v.keys.len(), 75);
    for k in v.keys.iter().filter(|k| !k.key.starts_with("kb-stick-")) {
        let [x, y] = area_centroid(&k.outline.chords());
        assert_eq!(hits(x, y), [k.key.as_str()]);
    }
    let [cap] = &v.caps[..] else {
        panic!("one cap, the directions': {}", v.caps.len());
    };
    let stick = v.keys.iter().find(|k| k.key == "kb-stick").expect("the joystick");
    assert_eq!(
        cap.keys,
        ["kb-stick-up", "kb-stick-right", "kb-stick-down", "kb-stick-left"]
    );
    let hole = cap.hole.as_ref().expect("the press's place in the directions' plate");
    for p in stick.outline.points() {
        assert!(
            to_outline(px2(p.at()), hole) < 1.0,
            "the press ends where the directions begin"
        );
    }
    let [cx, cy] = area_centroid(&stick.outline.chords());
    for (name, dx, dy) in [
        ("kb-stick-up", 0.0, -33.0),
        ("kb-stick-right", 90.0, 8.0),
        ("kb-stick-down", 0.0, 52.0),
        ("kb-stick-left", -90.0, 8.0),
    ] {
        assert_eq!(hits(cx + dx, cy + dy), [name]);
    }
}

/// The 7710's front, which its three tests below ask of.
fn the_7710() -> View {
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at == "rm-12/silver/front")
        .expect("the 7710");
    v
}

/// The pad's left and right directions are no mirror images about its middle, as the tile they share is none: were they
/// alike, the pad would be held as a lopsided keypad's is.
#[test]
fn the_7710_has_no_two_keys_alike() {
    let v = the_7710();
    assert_eq!(v.keys.len(), 14);
    let (pad, _) = five_way(&v).expect("its pad");
    let sides = pad.iter().find(|m| m.what == "left|right").expect("two directions");
    assert!(sides.gap > 10.0 * HAND_SET * per(&v), "{:.2} px", sides.gap);
}

/// The outlines of the 7710's six tiles run beside the dark gap round each: the middle of the gap on each side of a
/// tile is no key's, and seven pixels inside it are the tile's.
#[test]
fn the_7710_keeps_its_keys_beside_the_gaps_round_its_tiles() {
    let v = the_7710();
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    // [C] The middle of the dark gap on the photograph at the middle of each side, in picture pixels (its brightness
    // averaged over three pixels along the gap, a parabola through it), and the way out of the tile there.
    for (name, x, y, (dx, dy)) in [
        ("menu", 182.8, 690.1, (0.00, -1.00)),
        ("menu", 256.1, 770.3, (1.00, -0.03)),
        ("menu", 190.2, 858.1, (0.11, 0.99)),
        ("menu", 112.6, 777.6, (-1.00, 0.05)),
        ("home", 304.1, 845.6, (-0.12, -0.99)),
        ("home", 386.2, 915.1, (0.99, -0.16)),
        ("home", 330.3, 1009.6, (0.21, 0.98)),
        ("home", 243.5, 938.6, (-0.99, 0.16)),
        ("app1", 1848.2, 390.8, (-0.17, -0.99)),
        ("app1", 1909.9, 459.9, (0.99, -0.12)),
        ("app1", 1868.6, 545.0, (0.10, 1.00)),
        ("app1", 1807.8, 473.9, (-0.99, 0.14)),
        ("app2", 1797.1, 549.7, (-0.09, -1.00)),
        ("app2", 1853.3, 624.4, (1.00, -0.04)),
        ("app2", 1804.3, 704.4, (0.01, 1.00)),
        ("app2", 1749.8, 629.7, (-1.00, 0.05)),
        ("back", 1793.4, 863.8, (0.11, -0.99)),
        ("back", 1832.9, 948.4, (0.99, 0.16)),
        ("back", 1768.7, 1015.5, (-0.22, 0.98)),
        ("back", 1730.3, 931.0, (-0.99, -0.17)),
    ] {
        assert!(
            hits(x, y).is_empty(),
            "the gap beside {name} at {x}, {y}: {:?}",
            hits(x, y)
        );
        assert_eq!(hits(x - 7.0 * dx, y - 7.0 * dy), [name], "inside {name} at {x}, {y}");
    }
}

/// Each of the 7710's keys is pressed in its middle, alone. Its press fills the hole in the directions' tile, and a
/// finger's six CSS pixels off the aim still press each part of the pad.
#[test]
fn the_7710_has_a_pad_a_finger_finds() {
    let v = the_7710();
    let hits = |x: f64, y: f64| {
        v.keys
            .iter()
            .filter(|k| k.outline.contains(x, y))
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>()
    };
    for k in &v.keys {
        let [x, y] = area_centroid(&k.outline.chords());
        assert_eq!(hits(x, y), [k.key.as_str()]);
    }
    let [cap] = &v.caps[..] else {
        panic!("one cap, the directions': {}", v.caps.len());
    };
    assert_eq!(cap.keys, ["up", "right", "down", "left"]);
    let select = &v.keys.iter().find(|k| k.key == "select").expect("the press").outline;
    let hole = cap.hole.as_ref().expect("the press's place in the directions' tile");
    for p in select.points() {
        assert!(
            to_outline(px2(p.at()), hole) < 1.0,
            "the press ends where the directions begin"
        );
    }
    let [cx, cy] = area_centroid(&select.chords());
    // at the scale of the display's 640 pixels in their 1,200-pixel opening
    let step = 6.0 * 1200.0 / 640.0;
    for (name, dx, dy) in [
        ("select", 0.0, 0.0),
        ("up", 0.0, -84.0),
        ("right", 84.0, 0.0),
        ("down", 0.0, 84.0),
        ("left", -84.0, 0.0),
    ] {
        for x in [-step, 0.0, step] {
            for y in [-step, 0.0, step] {
                assert_eq!(hits(cx + dx + x, cy + dy + y), [name], "{name} at {x}, {y}");
            }
        }
    }
}

#[test]
fn a_radius_or_handle_moving_alone_breaks_the_reflection() {
    let axis = Axis::upright(50.0, 0.0);
    let ring = |text: &str| Ring::read(&serde_json::from_str(text).expect("JSON")).expect("a ring");
    let a = ring(r#"[[0, 0, 1], [20, 0], {"at":[20, 30],"out":[-3, 4]}, [0, 30]]"#);
    let changed = |r, h| {
        let b = ring(&format!(
            r#"[[100, 0, {r}], [80, 0], {{"at":[80, 30],"out":[{h}, 4]}}, [100, 30]]"#
        ));
        point_for_point(&a, &b, &axis, false).expect("same point count") > ROUNDING
    };
    assert!(!changed(1, 3));
    assert!(changed(2, 3));
    assert!(changed(1, 4));
}

#[test]
fn every_built_in_keypad_is_symmetric_in_its_plane() {
    let mut off = Vec::new();
    let mut views = 0;
    for (at, v) in built_in_views().into_iter().filter(|(at, _)| !unlike(at)) {
        match off_mirror(&at, &v) {
            Some(lines) => {
                views += 1;
                off.extend(lines);
            }
            None if has_pair(&v) => off.push(format!("{at}: a pair of keys, and no frame to mirror them in")),
            None => {}
        }
    }
    assert!(views >= 19, "the picture views with a keypad: {views}");
    assert!(
        off.is_empty(),
        "not mirror images within their bound:\n{}",
        off.join("\n")
    );
}

#[test]
fn a_pair_is_held_to_half_a_reference_pixel() {
    let key = |name: &str, x: f64, y: f64, pinned: bool| Key {
        key: name.to_owned(),
        pinned,
        outline: boxed(x, y, 40.0, 30.0),
    };
    // a keypad mirrored about x = 200 at 10 px a millimetre (a reference pixel a pixel), its right `9` moved down `dy`
    let off = |at: &str, dy: f64, pinned: bool| {
        let mut v = View::new(Side::Front, Picture::default(), [0, 0, 400, 600]);
        v.scale = Some(1000);
        v.keys = vec![
            key("1", 100.0, 300.0, false),
            key("3", 260.0, 300.0, false),
            key("4", 100.0, 340.0, false),
            key("6", 260.0, 340.0, false),
            key("2", 180.0, 300.0, false),
            key("5", 180.0, 340.0, false),
            key("8", 180.0, 380.0, false),
            key("7", 100.0, 380.0, pinned),
            key("9", 260.0, 380.0 + dy, pinned),
        ];
        off_mirror(at, &v).expect("a frame")
    };
    assert_eq!(off("stub", 0.0, true), Vec::<String>::new());
    assert_eq!(off("stub", 0.4, true), Vec::<String>::new());
    let moved = off("stub", 2.0, true);
    assert!(
        moved.len() == 1 && moved[0].starts_with("stub 7|9: drawn 2.00 px, point for point 2.00 px, at most 0.50"),
        "{moved:?}"
    );
    assert!(off("stub", 0.8, false).iter().any(|s| s.starts_with("stub 7|9:")));
}

#[test]
fn a_keypad_set_all_by_hand_is_mirrored_in_the_frame_of_its_keys_boxes() {
    let key = |name: &str, x: f64, y: f64| Key {
        key: name.to_owned(),
        pinned: true,
        outline: boxed(x, y, 40.0, 30.0),
    };
    let mut v = View::new(Side::Front, Picture::default(), [0, 0, 400, 600]);
    v.keys = vec![
        key("1", 100.0, 300.0),
        key("3", 260.0, 300.0),
        key("4", 100.0, 340.0),
        key("6", 260.0, 340.0),
        key("2", 180.0, 300.0),
        key("5", 180.0, 340.0),
    ];
    // the fit leaves keys set by hand out: no frame of its own; the boxes' middles mirror about x = 200
    assert_eq!(symmetry::view_frame(&v), None);
    let f = frame_of(&v).expect("a frame from the keys' boxes");
    assert!((f.axis.side([200.0, 320.0])).abs() < 1e-6, "{f:?}");
    assert_eq!(off_mirror("stub", &v).expect("a frame"), Vec::<String>::new());
    // a ring and its mirror image answer point for point, one less point does not
    let (a, b) = (boxed(100.0, 300.0, 40.0, 30.0), boxed(260.0, 300.0, 40.0, 30.0));
    let p = point_for_point(&a, &b, &f.axis, false).expect("as many points");
    assert!(p < 1e-6, "{p}");
    let three =
        Ring::read(&serde_json::from_str("[[260, 300], [300, 300], [300, 330]]").expect("JSON")).expect("a ring");
    assert_eq!(point_for_point(&a, &three, &f.axis, false), None);
}

/// The farthest the mirror image of any point of a view's outlines moves from one axis to another, pixels: over its
/// keypad (the pairs' and middle column's keys, and the caps) and over its other keys, each with the outline's name.
fn mirror_moves(v: &View, a: &Axis, b: &Axis) -> [(f64, String); 2] {
    let pad = |n: &str| PAIRS.iter().any(|(x, y)| *x == n || *y == n) || CENTRE.contains(&n);
    let mut worst = [(0.0, String::new()), (0.0, String::new())];
    let named = v
        .keys
        .iter()
        .map(|k| (k.key.clone(), &k.outline))
        .chain(v.caps.iter().map(|c| (format!("cap {}", c.keys.join("+")), &c.outline)));
    for (name, ring) in named {
        let w = &mut worst[usize::from(!(name.starts_with("cap ") || pad(&name)))];
        for q in ring.chords() {
            let (x, y) = (a.mirror(q), b.mirror(q));
            let (dx, dy) = (x[0] - y[0], x[1] - y[1]);
            let d = (dx * dx + dy * dy).sqrt();
            if d > w.0 {
                *w = (d, name.clone());
            }
        }
    }
    worst
}

/// A view's frame's middles are the area centroids of the outlines' chord rings (`symmetry::middle`), which do not move
/// with where an outline starts or how its points are laid out; against the mean of points a pixel apart along each
/// outline, each built-in view's frame (and so the mirror image of its outlines) moves by an amount reported here
/// (`--nocapture`), keypad and other keys apart, and held to what was measured (0.303 px on a keypad, rh-37 nfc-shell's
/// `lsk`; 0.749 px elsewhere, npl-5 blue's `volup`).
#[test]
#[allow(
    clippy::print_stderr,
    clippy::disallowed_macros,
    reason = "the test reports how far each view's frame moved"
)]
fn the_frames_moved_once_with_their_middles_rule_as_reported() {
    let once = |ring: &Ring| -> P {
        let s = Curve::of_ring(ring).samples(1.0);
        let n = s.len().max(1) as f64;
        let sum = s.iter().fold([0.0, 0.0], |a, b| [a[0] + b.p[0], a[1] + b.p[1]]);
        [sum[0] / n, sum[1] / n]
    };
    let mut worst = [0.0f64; 2];
    let mut views = 0;
    for (at, v) in built_in_views() {
        let Some(now) = symmetry::view_frame(&v) else {
            continue;
        };
        let parts = symmetry::view_parts(&v);
        let mid = |p: Part| {
            once(match p {
                Part::Key(i) => &v.keys[i].outline,
                Part::Cap(i) => &v.caps[i].outline,
            })
        };
        let pairs: Vec<(P, P)> = parts.pairs.iter().map(|(a, b)| (mid(*a), mid(*b))).collect();
        let centres: Vec<P> = parts.centres.iter().map(|c| mid(*c)).collect();
        let was = symmetry::frame(&pairs, &centres).expect("the frame of the middles as they were");
        let [(k, kn), (o, on)] = mirror_moves(&v, &was.axis, &now.axis);
        eprintln!("{at}: mirror images moved {k:.4} px on its keypad ({kn}), {o:.4} px elsewhere ({on})");
        worst = [worst[0].max(k), worst[1].max(o)];
        views += 1;
    }
    eprintln!("at most {:.4} px on a keypad, {:.4} px elsewhere", worst[0], worst[1]);
    assert!(views >= 11, "the picture views with a frame: {views}");
    assert!(worst[0] <= 0.31 && worst[1] <= 0.76, "{worst:?}");
}

/// A rectangle's ring.
fn boxed(x: f64, y: f64, w: f64, h: f64) -> Ring {
    let text = format!(
        "[[{x}, {y}], [{}, {y}], [{}, {}], [{x}, {}]]",
        x + w,
        x + w,
        y + h,
        y + h
    );
    Ring::read(&serde_json::from_str(&text).expect("JSON")).expect("a ring")
}

/// A view of every kind of key and cap the frame's rule tells apart: its keys, then its caps.
fn rule_view() -> View {
    let key = |name: &str, x: f64, y: f64, pinned: bool| Key {
        key: name.to_owned(),
        pinned,
        outline: boxed(x, y, 40.0, 30.0),
    };
    let keys = vec![
        key("1", 100.0, 300.0, false),      // 0: a pair's left
        key("3", 260.0, 302.0, false),      // 1: its right
        key("4", 100.0, 340.0, false),      // 2
        key("7", 100.0, 380.0, false),      // 3: its partner pinned
        key("9", 260.0, 380.0, true),       // 4: pinned
        key("*", 100.0, 420.0, false),      // 5: no partner
        key("2", 180.0, 300.0, false),      // 6: a middle key
        key("0", 180.0, 420.0, true),       // 7: pinned
        key("0", 180.0, 421.0, false),      // 8: its name's first not pinned
        key("lsk", 100.0, 200.0, false),    // 9
        key("send", 100.0, 240.0, false),   // 10
        key("rsk", 260.0, 200.0, false),    // 11
        key("end", 260.0, 240.0, false),    // 12
        key("up", 180.0, 200.0, false),     // 13
        key("right", 220.0, 220.0, false),  // 14
        key("down", 180.0, 240.0, false),   // 15
        key("left", 140.0, 220.0, false),   // 16
        key("select", 180.0, 220.0, false), // 17: alone, in the cap's hole
        key("volup", 20.0, 100.0, false),   // 18: a side key
        key("voldown", 20.0, 140.0, false), // 19
        key("8", 180.0, 340.0, false),      // 20
        key("5", 180.0, 380.0, false),      // 21
    ];
    let cap = |names: &[&str], (x, y, w, h): (f64, f64, f64, f64), pinned: bool| Cap {
        keys: names.iter().map(|k| (*k).to_owned()).collect(),
        pinned,
        outline: boxed(x, y, w, h),
        hole: None,
    };
    let caps = vec![
        cap(&["lsk", "send"], (98.0, 198.0, 44.0, 74.0), false), // 0: a pair's left cap
        cap(&["rsk", "end"], (258.0, 198.0, 44.0, 74.0), false), // 1: its right
        cap(&["up", "right", "down", "left"], (138.0, 198.0, 124.0, 74.0), false), // 2: its own mirror
        cap(&["volup", "voldown"], (18.0, 98.0, 44.0, 74.0), false), // 3: no partner
        cap(&["8", "5"], (178.0, 338.0, 44.0, 74.0), true),      // 4: its own mirror, pinned: counted
    ];
    let mut v = View::new(Side::Front, Picture::default(), [0, 0, 400, 600]);
    v.keys = keys;
    v.caps = caps;
    v
}

/// A part's middle as the fit takes it: the area centroid of its outline's chord ring.
fn middle_of(v: &View, p: Part) -> P {
    area_centroid(
        &match p {
            Part::Key(i) => &v.keys[i].outline,
            Part::Cap(i) => &v.caps[i].outline,
        }
        .chords(),
    )
}

/// A part's name: a key's, or a cap's keys joined.
fn name_of(v: &View, p: Part) -> String {
    match p {
        Part::Key(i) => v.keys[i].key.clone(),
        Part::Cap(i) => format!("cap {}", v.caps[i].keys.join("+")),
    }
}

#[test]
fn view_frame_takes_each_views_pairs_and_middle_keys_as_the_fit_does() {
    let v = rule_view();
    // the pairs' keys alone (each the first of its name neither placed, pinned, nor of a cap), then the caps whose keys
    // are each other's partners; the middle column's keys alone, then each cap that is its own mirror image, a pinned
    // one too
    let want = Parts {
        pairs: vec![(Part::Key(0), Part::Key(1)), (Part::Cap(0), Part::Cap(1))],
        centres: vec![Part::Key(6), Part::Key(8), Part::Key(17), Part::Cap(2), Part::Cap(4)],
    };
    assert_eq!(symmetry::view_parts(&v), want);
    // the fit takes the caps it fits: one it leaves out is no part
    let some = symmetry::parts(&v, |ci| ci != 1);
    assert_eq!(some.pairs, [(Part::Key(0), Part::Key(1))]);
    // the frame is found from those parts' middles: the area centroids of their outlines' chord rings
    let pairs: Vec<(P, P)> = want
        .pairs
        .iter()
        .map(|(a, b)| (middle_of(&v, *a), middle_of(&v, *b)))
        .collect();
    let centres: Vec<P> = want.centres.iter().map(|c| middle_of(&v, *c)).collect();
    for p in want
        .pairs
        .iter()
        .flat_map(|(a, b)| [*a, *b])
        .chain(want.centres.iter().copied())
    {
        assert_eq!(symmetry::middle(&v, p), Some(middle_of(&v, p)), "{p:?}");
    }
    assert_eq!(symmetry::view_frame(&v), symmetry::frame(&pairs, &centres));
    assert!(symmetry::view_frame(&v).is_some());
    // a box's middle is its middle
    let m = middle_of(&v, Part::Key(0));
    assert!((m[0] - 120.0).abs() < 1e-9 && (m[1] - 315.0).abs() < 1e-9, "{m:?}");
    // a view with no keys has none
    let mut bare = v.clone();
    bare.keys.clear();
    bare.caps.clear();
    assert_eq!(symmetry::view_parts(&bare), Parts::default());
    assert_eq!(symmetry::view_frame(&bare), None);

    // the 6220's front: its pairs and middle keys alone, its four-way cap its own mirror image, its plane found
    let (_, v) = built_in_views()
        .into_iter()
        .find(|(at, _)| at.starts_with("rh-20/") && at.ends_with("/front"))
        .expect("the built-in rh-20's front");
    let parts = symmetry::view_parts(&v);
    let pairs: Vec<String> = parts
        .pairs
        .iter()
        .map(|(a, b)| format!("{}|{}", name_of(&v, *a), name_of(&v, *b)))
        .collect();
    let centres: Vec<String> = parts.centres.iter().map(|c| name_of(&v, *c)).collect();
    assert_eq!(pairs, ["1|3", "4|6", "7|9", "*|#", "send|end", "lsk|rsk"]);
    assert_eq!(centres, ["2", "5", "8", "0", "cap up+right+down+left"]);
    let f = symmetry::view_frame(&v).expect("its frame");
    assert!(f.plane && f.pairs == 6 && f.centres == 5, "{}", f.words());
    assert!(
        f.axis.keystone != 0.0 && f.axis.keystone.abs() <= symmetry::KEYSTONE_MAX,
        "{f:?}"
    );
}
