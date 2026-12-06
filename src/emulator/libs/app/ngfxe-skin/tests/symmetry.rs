// SPDX-License-Identifier: MPL-2.0

//! Every built-in picture view's keypad symmetric (`docs/architecture/apps.md#phone-skins`): its frame found from the
//! keys that mirror each other as `cargo xtask skins fit` finds it (`ngfxe_skin::fit::symmetry::view_frame`, from the
//! outlines the view stores), each pair's right outline its left's mirror image there and each key of the middle column
//! its own (about its own axis where the photo shows the middle column off the pairs': `symmetry::middle_axis`), within
//! [`TOLERANCE`], or [`PINNED_TOLERANCE_MM`] where a key of the pair is set by hand. Also the outlines a view's frame
//! is found from, as the fit takes them (`symmetry::parts`), and how far the frames sit from those found by the points'
//! mean.

use ngfxe_skin::fit::curve::{Axis, Curve, P};
use ngfxe_skin::fit::symmetry::{self, CENTRE, PAIRS, Part, Parts};
use ngfxe_skin::fit::{area_centroid, centroid};
use ngfxe_skin::ring::Ring;
use ngfxe_skin::v5::{Cap, Key, Picture, Side, View};

mod support;

/// The farthest an outline may lie from its partner's mirror image (its own, a middle key's), picture pixels: a fit
/// ties them exactly, and a cap's keys are cut from a symmetric cap along the gaps between them.
const TOLERANCE: f64 = 1.0;

/// The same for a pair with a key set by hand (`pinned`), millimetres of the phone: no fit ties it, so the drawing is
/// held to what an eye sees on the photo, not to the fit's pixel.
const PINNED_TOLERANCE_MM: f64 = 0.3;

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

/// A key's outline by its name.
fn outline(v: &View, name: &str) -> Option<Curve> {
    v.keys
        .iter()
        .find(|k| k.key == name)
        .map(|k| Curve::of_ring(&k.outline))
}

/// Whether a key's outline is set by hand.
fn pinned(v: &View, name: &str) -> bool {
    v.keys.iter().any(|k| k.key == name && k.pinned)
}

/// The pairs and middle keys of the view `at` that are not mirror images within their bound, a line each; `None` for a
/// view with no frame.
fn off_mirror(at: &str, v: &View) -> Option<Vec<String>> {
    let frame = symmetry::view_frame(v)?;
    let mut off = Vec::new();
    for (a, b) in PAIRS
        .iter()
        .map(|(a, b)| (*a, *b))
        .chain(CENTRE.iter().map(|c| (*c, *c)))
    {
        let (Some(ca), Some(cb)) = (outline(v, a), outline(v, b)) else {
            continue;
        };
        // a key of the middle column the photo shows off the pairs' axis: about its own
        let axis = if a == b {
            symmetry::middle_axis(&frame.axis, centroid(&ca), per(v))
        } else {
            frame.axis
        };
        let bound = if pinned(v, a) || pinned(v, b) {
            v.scale
                .map_or(TOLERANCE, |s| PINNED_TOLERANCE_MM * f64::from(s) / 100.0)
        } else {
            TOLERANCE
        };
        let (_, worst) = symmetry::gap(&ca, &cb, &axis);
        if worst > bound {
            off.push(format!(
                "{at} {a}|{b}: {worst:.2} px, at most {bound:.2} ({})",
                frame.words()
            ));
        }
    }
    Some(off)
}

#[test]
fn every_built_in_keypad_is_symmetric_in_its_plane() {
    let mut off = Vec::new();
    let mut views = 0;
    for (at, v) in built_in_views() {
        if let Some(lines) = off_mirror(&at, &v) {
            views += 1;
            off.extend(lines);
        }
    }
    assert!(views >= 11, "the picture views with a keypad: {views}");
    assert!(
        off.is_empty(),
        "not mirror images within {TOLERANCE} px:\n{}",
        off.join("\n")
    );
}

#[test]
fn a_pair_set_by_hand_is_held_in_millimetres() {
    let key = |name: &str, x: f64, y: f64, pinned: bool| Key {
        key: name.to_owned(),
        pinned,
        outline: boxed(x, y, 40.0, 30.0),
    };
    // a keypad mirrored about x = 200 at 10 px a millimetre, its right `9` moved down `dy`
    let off = |dy: f64, pinned: bool| {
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
        off_mirror("stub", &v).expect("a frame")
    };
    assert_eq!(off(0.0, true), Vec::<String>::new());
    assert_eq!(off(2.0, true), Vec::<String>::new());
    let half_mm = off(5.0, true);
    assert!(
        half_mm.len() == 1 && half_mm[0].starts_with("stub 7|9: 5.00 px, at most 3.00"),
        "{half_mm:?}"
    );
    assert!(off(2.0, false).iter().any(|l| l.starts_with("stub 7|9:")));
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
