// SPDX-License-Identifier: MPL-2.0

//! Every built-in picture view's keypad symmetric (`docs/architecture/apps.md#phone-skins`), in the frame the skin
//! editor mirrors in ([`frame_of`]): the one `cargo xtask skins fit` finds from the outlines the view stores
//! (`ngfxe_skin::fit::symmetry::view_frame`), else, on a keypad set all by hand, the one found from the boxes round its
//! pairs' and middle column's keys. A view with a pair and no frame fails. Each pair's right outline is its left's
//! mirror image there and each key of the middle column its own (about its own axis where the photo shows the middle
//! column off the pairs': `symmetry::middle_axis`); so is each pair of caps and each cap of the middle, and their holes.
//! A package holds each within [`HAND_SET`] reference pixels, drawn and point for point (each point of the right the
//! left's mirrored, as the skin editor's mirror mode answers them); the packages drawn before that ([`EARLIER`]) hold a
//! fitted pair within [`TOLERANCE`] and one set by hand within [`HAND_SET`], drawn, each past it named at what it
//! measured ([`CEILINGS`]). Also the outlines a view's frame is found from, as the fit takes them (`symmetry::parts`),
//! and how far the frames sit from those found by the points' mean.

use ngfxe_skin::fit::curve::{Axis, Curve, P};
use ngfxe_skin::fit::symmetry::{self, CENTRE, Frame, PAIRS, Part, Parts};
use ngfxe_skin::fit::{area_centroid, centroid};
use ngfxe_skin::ring::{Ring, px2};
use ngfxe_skin::v5::{Cap, Key, Picture, Side, View};

mod support;

/// The farthest an outline may lie from its partner's mirror image (its own, a middle key's), reference pixels (a
/// view's [`per`]), drawn and point for point: half a pixel of a picture of 12 pixels a millimetre, where an eye sees
/// none.
const HAND_SET: f64 = 0.5;

/// The packages drawn before their outlines were held point for point: a fitted pair is held within [`TOLERANCE`], one
/// set by hand within [`HAND_SET`], drawn, and those past it at what they measured ([`CEILINGS`]).
const EARLIER: [&str; 5] = ["nhl-4jx", "npl-5", "rh-20", "rh-37", "rm-37"];

/// The farthest a fitted outline of an [`EARLIER`] package may lie from its partner's mirror image, picture pixels: a
/// fit ties them exactly in its frame, and a cap's keys are cut from a symmetric cap along the gaps between them.
const TOLERANCE: f64 = 1.0;

/// The [`EARLIER`] packages' pairs past their bound, each held a little above what it measured (within two hundredths),
/// picture pixels: `(view, pair, ceiling)`. A row may only be lowered or taken off, and one within its bound again fails
/// until it is.
const CEILINGS: [(&str, &str, f64); 10] = [
    ("nhl-4jx/green/front", "1|3", 0.89),
    ("nhl-4jx/green/front", "7|9", 0.72),
    ("nhl-4jx/green/front", "*|#", 0.91),
    ("npl-5/blue/front", "send|end", 2.80),
    ("npl-5/blue/front", "lsk|rsk", 3.15),
    ("npl-5/red/front", "send|end", 1.95),
    ("npl-5/red/front", "lsk|rsk", 2.38),
    ("npl-5/red/front", "2|2", 0.99),
    ("rh-37/nfc-shell/front", "cap 1+4|3+6", 0.82),
    ("rh-37/red/front", "cap 2+5", 0.71),
];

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
    let pa: Vec<P> = a.points().iter().map(|p| axis.mirror(px2(p.at()))).collect();
    let pb: Vec<P> = b.points().iter().map(|p| px2(p.at())).collect();
    let n = pa.len();
    if n == 0 || n != pb.len() {
        return None;
    }
    let ways: &[bool] = if own { &[true] } else { &[false, true] };
    let mut best = f64::INFINITY;
    for &back in ways {
        for start in 0..n {
            let mut far = 0.0f64;
            for (i, p) in pa.iter().enumerate() {
                let q = pb[if back { (start + n - i) % n } else { (start + i) % n }];
                let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
                far = far.max((dx * dx + dy * dy).sqrt());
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
    /// Whether one of the two is set by hand.
    by_hand: bool,
}

impl Measured {
    /// Two rings measured about `axis` (`own`: one ring, its own partner).
    fn of(what: String, a: &Ring, b: &Ring, axis: &Axis, own: bool, by_hand: bool) -> Measured {
        let (_, gap) = symmetry::gap(&Curve::of_ring(a), &Curve::of_ring(b), axis);
        Measured {
            what,
            gap,
            points: point_for_point(a, b, axis, own),
            by_hand,
        }
    }
}

/// A view's pairs measured in its frame: its keys' by the face's names (the first key of each name), then its caps', a
/// pair of caps or a cap its own mirror image, each with its hole.
fn measured(v: &View, frame: &Frame) -> Vec<Measured> {
    // an outline that is its own partner: about its own axis where its middle stands off the frame's
    let own_axis = |ring: &Ring| symmetry::middle_axis(&frame.axis, centroid(&Curve::of_ring(ring)), per(v));
    let mut out = Vec::new();
    for (a, b) in PAIRS
        .iter()
        .map(|(a, b)| (*a, *b))
        .chain(CENTRE.iter().map(|c| (*c, *c)))
    {
        let key = |n: &str| v.keys.iter().find(|k| k.key == n);
        let (Some(ka), Some(kb)) = (key(a), key(b)) else {
            continue;
        };
        let own = a == b;
        let axis = if own { own_axis(&ka.outline) } else { frame.axis };
        out.push(Measured::of(
            format!("{a}|{b}"),
            &ka.outline,
            &kb.outline,
            &axis,
            own,
            ka.pinned || kb.pinned,
        ));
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
        let by_hand = c.pinned || d.pinned;
        out.push(Measured::of(
            format!("cap {words}"),
            &c.outline,
            &d.outline,
            &axis,
            own,
            by_hand,
        ));
        match (&c.hole, &d.hole) {
            (Some(ha), Some(hb)) => out.push(Measured::of(
                format!("hole of cap {words}"),
                ha,
                hb,
                &axis,
                own,
                by_hand,
            )),
            (None, None) => {}
            _ => out.push(Measured {
                what: format!("hole of cap {words}"),
                gap: f64::INFINITY,
                points: None,
                by_hand,
            }),
        }
    }
    out
}

/// The pairs of the view `at` that are not mirror images within their bound (and the [`CEILINGS`] rows of it that no
/// longer hold or are no longer needed), a line each, with the rows it matched; `None` for a view with no frame.
fn off_mirror(at: &str, v: &View) -> Option<(Vec<String>, Vec<usize>)> {
    let frame = frame_of(v)?;
    let earlier = EARLIER.iter().any(|p| at.starts_with(&format!("{p}/")));
    let half = HAND_SET * per(v);
    let mut off = Vec::new();
    let mut rows = Vec::new();
    for m in measured(v, &frame) {
        let bound = if earlier && !m.by_hand { TOLERANCE } else { half };
        // an earlier package's drawing alone; any other's drawing and points
        let far = if earlier {
            m.gap
        } else {
            m.gap.max(m.points.unwrap_or(f64::INFINITY))
        };
        let measures = if earlier {
            format!("{:.2} px", m.gap)
        } else {
            let points = m
                .points
                .map_or_else(|| "not as many points".to_owned(), |p| format!("{p:.2} px"));
            format!("drawn {:.2} px, point for point {points}", m.gap)
        };
        let row = CEILINGS
            .iter()
            .position(|(view, what, _)| *view == at && *what == m.what);
        match row.map(|r| (r, CEILINGS[r].2)) {
            Some((r, c)) => {
                rows.push(r);
                if far <= bound {
                    off.push(format!(
                        "{at} {}: {measures}, within {bound:.2} now: take its ceiling off",
                        m.what
                    ));
                } else if far > c {
                    off.push(format!("{at} {}: {measures}, its ceiling {c:.2}", m.what));
                }
            }
            None if far > bound => off.push(format!(
                "{at} {}: {measures}, at most {bound:.2} ({})",
                m.what,
                frame.words()
            )),
            None => {}
        }
    }
    Some((off, rows))
}

#[test]
fn every_built_in_keypad_is_symmetric_in_its_plane() {
    let mut off = Vec::new();
    let mut rows = Vec::new();
    let mut views = 0;
    for (at, v) in built_in_views() {
        match off_mirror(&at, &v) {
            Some((lines, matched)) => {
                views += 1;
                off.extend(lines);
                rows.extend(matched);
            }
            None if has_pair(&v) => off.push(format!("{at}: a pair of keys, and no frame to mirror them in")),
            None => {}
        }
    }
    for (r, (view, what, _)) in CEILINGS.iter().enumerate() {
        if !EARLIER.iter().any(|p| view.starts_with(&format!("{p}/"))) {
            off.push(format!("{view} {what}: a ceiling for a package held without one"));
        } else if !rows.contains(&r) {
            off.push(format!("{view} {what}: a ceiling for no pair of the built-in packages"));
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
        off_mirror(at, &v).expect("a frame").0
    };
    assert_eq!(off("stub", 0.0, true), Vec::<String>::new());
    assert_eq!(off("stub", 0.4, true), Vec::<String>::new());
    let moved = off("stub", 2.0, true);
    assert!(
        moved.len() == 1 && moved[0].starts_with("stub 7|9: drawn 2.00 px, point for point 2.00 px, at most 0.50"),
        "{moved:?}"
    );
    // an earlier package: a fitted pair within a pixel, drawn; one set by hand within half a reference pixel
    assert_eq!(off("rh-37/stub/front", 0.8, false), Vec::<String>::new());
    let by_hand = off("rh-37/stub/front", 0.8, true);
    assert!(
        by_hand.len() == 1 && by_hand[0].starts_with("rh-37/stub/front 7|9: 0.80 px, at most 0.50"),
        "{by_hand:?}"
    );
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
    assert_eq!(off_mirror("stub", &v).expect("a frame").0, Vec::<String>::new());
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
