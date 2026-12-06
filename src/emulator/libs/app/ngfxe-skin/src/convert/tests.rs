// SPDX-License-Identifier: MPL-2.0

use serde_json::json;

use super::*;
use crate::ring::Ring;

fn ring_of(v: serde_json::Value) -> Ring {
    Ring::read(&v).unwrap()
}

fn path(d: &str) -> Shape {
    let mut subs = parse_path(d).unwrap();
    assert_eq!(subs.len(), 1, "{d}");
    Shape::Path(subs.pop().unwrap())
}

/// The routes alone, every handle kept and no point merged: what each route writes of a shape, as it is.
const EXACT: Options = Options {
    tiny_handle: 0.0,
    merge: false,
    circles: false,
    ..Options::IMPORT
};

fn exact(s: &Shape) -> Converted {
    convert(s, &EXACT).unwrap()
}

#[test]
fn the_whole_path_grammar_reads_as_absolute_pieces() {
    let abs = parse_path("M 10 10 L 110 10 L 110 60 L 10 60 Z").unwrap();
    // relative h v z, the implicit line after m, separators of every kind
    for d in [
        "m10 10 h100 v50 h-100 z",
        "M10,10 110,10 110,60 10,60z",
        "M10 10H110V60H10Z",
        "m 10 10 100 0 0 50 -100 0 z",
    ] {
        let got = parse_path(d).unwrap();
        assert_eq!(got, abs, "{d}");
    }
    // S and T reflect the last control point; with none before them, the current point
    let s = parse_path("M 0 0 C 0 10 10 20 20 20 S 40 10 40 0 Z").unwrap();
    assert_eq!(
        s[0][1],
        Seg::Cubic {
            from: [20.0, 20.0],
            c1: [30.0, 20.0],
            c2: [40.0, 10.0],
            to: [40.0, 0.0]
        }
    );
    let t = parse_path("M 0 0 Q 10 20 20 0 t 20 0 Z").unwrap();
    assert_eq!(
        t[0][1],
        Seg::Quad {
            from: [20.0, 0.0],
            c: [30.0, -20.0],
            to: [40.0, 0.0]
        }
    );
    let lone = parse_path("M 0 0 S 10 10 20 0 Z").unwrap();
    assert!(matches!(lone[0][0], Seg::Cubic { c1: [0.0, 0.0], .. }));
    // compact arc flags, numbers run together, exponents, signs
    let a = parse_path("M0 0a10 10 0 0120 0z").unwrap();
    assert_eq!(
        a[0][0],
        Seg::Arc {
            from: [0.0, 0.0],
            r: [10.0, 10.0],
            rot: 0.0,
            large: false,
            sweep: true,
            to: [20.0, 0.0]
        }
    );
    let n = parse_path("M.5.5L1e1-2.5E-1l+1-1z").unwrap();
    assert_eq!(
        n[0][0],
        Seg::Line {
            from: [0.5, 0.5],
            to: [10.0, -0.25]
        }
    );
    assert_eq!(
        n[0][1],
        Seg::Line {
            from: [10.0, -0.25],
            to: [11.0, -1.25]
        }
    );
    // an open subpath is closed by a straight side; a closed one ending on its start adds none
    let open = parse_path("M 0 0 L 10 0 L 10 10").unwrap();
    assert_eq!(open[0].len(), 3);
    assert_eq!(
        open[0][2],
        Seg::Line {
            from: [10.0, 10.0],
            to: [0.0, 0.0]
        }
    );
    let closed = parse_path("M 0 0 L 10 0 L 10 10 L 0 0 Z").unwrap();
    assert_eq!(closed[0].len(), 3);
    // subpaths: each closed; a command after Z starts the next at the same start; an M alone draws nothing
    let two = parse_path("M 0 0 L 10 0 L 0 10 Z L 0 -10 L -10 0 Z M 5 5 M 50 50 L 60 50 L 50 60").unwrap();
    assert_eq!(two.len(), 3);
    assert_eq!(two[1][0].from(), [0.0, 0.0]);
    assert_eq!(two[2][0].from(), [50.0, 50.0]);
}

#[test]
fn what_the_grammar_refuses_is_said() {
    let e = |d: &str| parse_path(d).unwrap_err();
    assert!(e("L 0 0 Z").contains("starts with `M"));
    assert!(e("10 10").contains("starts with `M"));
    assert!(e("M 0 0 L 4").contains("ends where a number"));
    assert!(e("M 0 0 A 5 5 0 2 0 9 9 Z").contains("flag"));
    assert!(e("M 0 0 L 4 4 Z 5 5").contains("after `Z`"));
    assert!(e("M 0 0 L 4 x").contains("number was wanted"));
    assert!(e("M 0 0 B 4 4").contains("number was wanted"));
    assert_eq!(parse_path("").unwrap(), Vec::<Vec<Seg>>::new());
}

#[test]
fn a_polygon_and_a_rectangle_are_their_corners_exactly() {
    let p = exact(&Shape::Polygon(vec![
        [376.0, 32.0],
        [446.0, 40.0],
        [452.0, 54.0],
        [444.0, 65.0],
        [372.0, 54.0],
    ]));
    assert_eq!(
        p.ring,
        ring_of(json!([[376, 32], [446, 40], [452, 54], [444, 65], [372, 54]]))
    );
    assert_eq!((p.route, p.fault), (Route::Polygon, None));
    assert!(p.distance < 1e-9, "{}", p.distance);
    let r = exact(&Shape::rect(10.0, 10.0, 4.0, 4.0));
    assert_eq!(r.ring, ring_of(json!([[10, 10], [14, 10], [14, 14], [10, 14]])));
    assert_eq!(r.route.words(), "rect");
}

#[test]
fn a_rectangle_with_one_corner_radius_has_rounded_corners() {
    // equal radii, or one given: r the least of it and half of each side
    for (rx, ry) in [(6.0, 6.0), (6.0, 0.0), (0.0, 6.0)] {
        let c = exact(&Shape::Rect {
            x: 100.0,
            y: 80.0,
            w: 80.0,
            h: 40.0,
            rx,
            ry,
        });
        assert_eq!(
            c.ring,
            ring_of(json!([[100, 80, 6], [180, 80, 6], [180, 120, 6], [100, 120, 6]]))
        );
        assert!(c.distance < 2.8e-4 * 6.0 + 0.005, "{}", c.distance);
    }
    // a stadium: r half its height, its short sides all rounding
    let s = exact(&Shape::Rect {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 20.0,
        rx: 50.0,
        ry: 50.0,
    });
    assert_eq!(
        s.ring,
        ring_of(json!([[0, 0, 10], [100, 0, 10], [100, 20, 10], [0, 20, 10]]))
    );
    assert_eq!(s.fault, None);
    // unequal radii: elliptical corners, written as curve points at their ends
    let e = exact(&Shape::Rect {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 60.0,
        rx: 20.0,
        ry: 10.0,
    });
    assert_eq!(e.ring.len(), 8);
    assert!(e.ring.points.iter().all(|p| matches!(p, Point::Curve(_))));
    assert!(e.distance < 2.8e-4 * 20.0 + 0.0071, "{}", e.distance);
    assert_eq!(e.fault, None);
}

#[test]
fn a_circle_is_a_square_with_r_and_an_ellipse_four_smooth_points() {
    // rh-37 fun-shell led-1: the format's example 3
    let c = exact(&Shape::ellipse_in(421.0, 552.0, 20.0, 20.0));
    assert_eq!(
        c.ring,
        ring_of(json!([[421, 552, 10], [441, 552, 10], [441, 572, 10], [421, 572, 10]]))
    );
    assert_eq!(c.route, Route::Circle);
    assert!(c.distance < 0.0043 + 1e-4, "{}", c.distance);
    assert_eq!(exact(&Shape::circle(431.0, 562.0, 10.0)).ring, c.ring);
    let e = exact(&Shape::Ellipse {
        cx: 200.0,
        cy: 420.0,
        rx: 30.0,
        ry: 20.0,
    });
    assert_eq!(e.route, Route::Ellipse);
    assert_eq!(
        e.ring,
        ring_of(json!([
            {"at": [230, 420], "in": [0, -11.05], "out": [0, 11.05], "smooth": true},
            {"at": [200, 440], "in": [16.57, 0], "out": [-16.57, 0], "smooth": true},
            {"at": [170, 420], "in": [0, 11.05], "out": [0, -11.05], "smooth": true},
            {"at": [200, 400], "in": [-16.57, 0], "out": [16.57, 0], "smooth": true}
        ]))
    );
    assert!(e.distance < 2.8e-4 * 30.0 + 0.005, "{}", e.distance);
}

#[test]
fn lines_and_cubics_are_copied_exactly_with_handles_from_their_points() {
    // rh-20 grey `up`, cut from its four-way cap: the format's example 5, copied exactly
    let up = exact(&path(
        "M 243.43 499.87 C 245.12 498.31 247.12 497.04 249.43 496.05 C 254.55 493.85 261.17 493.06 268.61 492.78 \
         C 276.04 492.5 284.28 492.75 292.75 492.91 C 301.22 493.07 309.92 493.15 318.38 493.14 \
         C 326.84 493.13 335.07 493.04 342.47 493.45 C 349.88 493.86 356.46 494.77 361.54 497.05 \
         C 363.82 498.07 365.8 499.38 367.46 500.96 L 305.23 560.68 Z",
    ));
    assert_eq!(
        up.ring,
        ring_of(json!([
            {"at": [243.43, 499.87], "out": [1.69, -1.56]},
            {"at": [249.43, 496.05], "in": [-2.31, 0.99], "out": [5.12, -2.2], "smooth": true},
            {"at": [268.61, 492.78], "in": [-7.44, 0.28], "out": [7.43, -0.28], "smooth": true},
            {"at": [292.75, 492.91], "in": [-8.47, -0.16], "out": [8.47, 0.16], "smooth": true},
            {"at": [318.38, 493.14], "in": [-8.46, 0.01], "out": [8.46, -0.01], "smooth": true},
            {"at": [342.47, 493.45], "in": [-7.4, -0.41], "out": [7.41, 0.41], "smooth": true},
            {"at": [361.54, 497.05], "in": [-5.08, -2.28], "out": [2.28, 1.02], "smooth": true},
            {"at": [367.46, 500.96], "in": [-1.66, -1.58]},
            [305.23, 560.68]
        ]))
    );
    assert_eq!((up.route, up.fault), (Route::Path(0), None));
    assert!(up.distance < 1e-9, "{}", up.distance);
    // a line of no length is left out
    let z = exact(&path("M 0 0 L 10 0 L 10 0 L 10 10 Z"));
    assert_eq!(z.ring, ring_of(json!([[0, 0], [10, 0], [10, 10]])));
}

#[test]
fn a_quadratic_is_raised_to_its_cubic() {
    let q = exact(&path("M 0 0 Q 30 30 60 0 Z"));
    assert_eq!(
        q.ring.points,
        [
            Point::curve([0, 0], [0, 0], [2000, 2000], false),
            Point::curve([6000, 0], [-2000, 2000], [0, 0], false)
        ]
    );
    // two points: drawn, but not a valid outline
    assert!(q.fault.is_some());
    let q = exact(&path("M 0 0 Q 30 30 60 0 L 60 40 L 0 40 Z"));
    assert!(q.distance < 1e-9, "{}", q.distance);
    assert_eq!(q.fault, None);
}

#[test]
fn a_fillet_between_straight_sides_is_a_rounded_corner_and_the_ring_starts_there() {
    // rh-20 grey `lsk`: the format's example 2, its path starting on a fillet
    let lsk = exact(&path(
        "M 223.73 489.77 A 4.09 4.09 0 0 1 227.23 493.61 L 230.34 552.9 A 3.91 3.91 0 0 1 225.9 556.98 \
         L 164.34 548.33 A 4.32 4.32 0 0 1 160.63 544.33 L 156.79 484.68 A 3.75 3.75 0 0 1 161.07 480.73 Z",
    ));
    assert_eq!(
        lsk.ring,
        ring_of(json!([
            [227.05, 490.25, 4.09],
            [230.59, 557.64, 3.91],
            [160.86, 547.84, 4.32],
            [156.49, 480.07, 3.75]
        ]))
    );
    assert_eq!((lsk.route, lsk.fault), (Route::Path(4), None));
    assert!(lsk.distance <= 0.0070 + 1e-4, "{}", lsk.distance);
    // a path ending on a fillet: its ring starts at that corner
    let end = exact(&path(
        "M 4 0 L 96 0 A 4 4 0 0 1 100 4 L 100 50 L 0 50 L 0 4 A 4 4 0 0 1 4 0 Z",
    ));
    assert_eq!(end.ring, ring_of(json!([[0, 0, 4], [100, 0, 4], [100, 50], [0, 50]])));
}

#[test]
fn any_other_arc_is_cubics_a_quarter_turn_each() {
    // a lid of 120 degrees on a box meets its sides at an angle: two cubics, the lid's middle alone smooth
    let lid = exact(&path("M 0 50 L 0 20 A 23.094 23.094 0 0 1 40 20 L 40 50 Z"));
    assert_eq!((lid.route, lid.fault), (Route::Path(0), None));
    let smooth: Vec<bool> = lid.ring.points.iter().map(Point::smooth).collect();
    assert_eq!((lid.ring.len(), smooth), (5, vec![false, false, true, false, false]));
    assert!(lid.distance < 2.8e-4 * 23.1 + 0.0071, "{}", lid.distance);
    // a quarter turn whose side leaves it 10 degrees off its tangent stays a cubic
    let off = exact(&path("M 0 0 L 40 0 A 10 10 0 0 1 50 10 L 43 50 L 0 50 Z"));
    assert_eq!((off.route, off.fault), (Route::Path(0), None));
    // an ellipse's arc is never a rounded corner
    let oval = exact(&path("M 0 0 L 40 0 A 10 5 0 0 1 50 5 L 50 50 L 0 50 Z"));
    assert_eq!((oval.route, oval.ring.len()), (Route::Path(0), 5));
}

#[test]
fn a_stadium_is_four_rounded_corners_however_its_arcs_are_written() {
    let stadium = ring_of(json!([[0, 0, 10], [100, 0, 10], [100, 20, 10], [0, 20, 10]]));
    for d in [
        // four quarter arcs, the straight pieces between them of no length
        "M 10 0 L 90 0 A 10 10 0 0 1 100 10 L 100 10 A 10 10 0 0 1 90 20 L 10 20 A 10 10 0 0 1 0 10 L 0 10 \
         A 10 10 0 0 1 10 0 Z",
        // four quarter arcs meeting with nothing between them
        "M 10 0 L 90 0 A 10 10 0 0 1 100 10 A 10 10 0 0 1 90 20 L 10 20 A 10 10 0 0 1 0 10 A 10 10 0 0 1 10 0 Z",
        // two half circles joined by lines
        "M 10 0 L 90 0 A 10 10 0 0 1 90 20 L 10 20 A 10 10 0 0 1 10 0 Z",
    ] {
        for opts in [EXACT, Options::IMPORT] {
            let c = convert(&path(d), &opts).unwrap();
            assert_eq!(c.ring, stadium, "{d}");
            assert_eq!((c.route, c.fault.as_deref()), (Route::Path(4), None), "{d}");
            assert!(c.distance < 2.8e-4 * 10.0 + 0.0071, "{d}: {}", c.distance);
        }
    }
    // a half circle on a box: its two quarters rounded corners at the box's top
    let lid = exact(&path("M 0 50 L 0 20 A 20 20 0 0 1 40 20 L 40 50 Z"));
    assert_eq!(lid.ring, ring_of(json!([[0, 50], [0, 0, 20], [40, 0, 20], [40, 50]])));
    assert_eq!(lid.fault, None);
    // a rectangle drawn with its corners' radius half its height, as a path
    let r = Shape::Rect {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 20.0,
        rx: 10.0,
        ry: 10.0,
    };
    let p = convert(&Shape::Path(r.segments()), &Options::IMPORT).unwrap();
    assert_eq!((p.ring.len(), p.route, p.fault), (4, Route::Path(4), None));
    assert_eq!(p.ring, exact(&r).ring);
}

#[test]
fn the_import_leaves_out_tiny_handles_merges_points_and_finds_circles() {
    let d = "M 0 0 C 0.01 0.02 30 0 40 0 L 40 40 L 0 40 Z";
    let m = exact(&path(d));
    assert_eq!(m.ring.points[0].handle_out(), [1, 2]);
    let i = convert(&path(d), &Options::IMPORT).unwrap();
    assert_eq!(i.ring.points[0], Point::corner([0, 0]));
    assert!(i.distance < 0.022, "{}", i.distance);
    // four arcs closing one circle: a square with r
    let circle = path("M 20 10 A 10 10 0 0 1 10 20 A 10 10 0 0 1 0 10 A 10 10 0 0 1 10 0 A 10 10 0 0 1 20 10 Z");
    let c = convert(&circle, &Options::IMPORT).unwrap();
    assert_eq!(
        c.ring,
        ring_of(json!([[0, 0, 10], [20, 0, 10], [20, 20, 10], [0, 20, 10]]))
    );
    assert_eq!(c.route, Route::Circle);
    assert_eq!(exact(&circle).ring.len(), 4);
    // points at one place, in hundredths: one point
    let dup = convert(&path("M 0 0 L 10 0 L 10.001 0 L 10 10 Z"), &Options::IMPORT).unwrap();
    assert_eq!(dup.ring, ring_of(json!([[0, 0], [10, 0], [10, 10]])));
    assert!(exact(&path("M 0 0 L 10 0 L 10.001 0 L 10 10 Z")).fault.is_some());
}

#[test]
fn a_shape_that_cannot_be_an_outline_says_why() {
    let bow = exact(&Shape::Polygon(vec![
        [0.0, 0.0],
        [20.0, 20.0],
        [20.0, 0.0],
        [0.0, 10.0],
    ]));
    assert!(
        bow.fault.as_deref().is_some_and(|f| f.contains("cross")),
        "{:?}",
        bow.fault
    );
    assert!(convert(&Shape::Polygon(vec![[1e6, 0.0], [0.0, 1.0], [1.0, 1.0]]), &EXACT).is_err());
    assert!(convert(&Shape::Path(Vec::new()), &EXACT).is_err());
}

#[test]
fn every_ring_reads_back_as_written() {
    for s in [
        Shape::ellipse_in(10.0, 10.0, 30.0, 20.0),
        path("M 0 50 L 0 20 A 20 20 0 0 1 40 20 L 40 50 Z"),
        Shape::Rect {
            x: 0.0,
            y: 0.0,
            w: 30.0,
            h: 30.0,
            rx: 5.0,
            ry: 5.0,
        },
    ] {
        let r = exact(&s).ring;
        assert_eq!(Ring::read(&r.to_value()).unwrap(), r);
    }
}

#[test]
fn distance_is_symmetric_and_measures_a_shift() {
    let a = Shape::rect(10.0, 10.0, 100.0, 50.0).segments();
    let b = Shape::rect(10.3, 10.4, 100.0, 50.0).segments();
    assert!((distance(&a, &b) - 0.5).abs() < 1e-9);
    assert!((distance(&b, &a) - 0.5).abs() < 1e-9);
    assert_eq!(distance(&a, &a), 0.0);
    // a far-off outline: every cell searched
    let far = Shape::rect(500.0, 10.0, 100.0, 50.0).segments();
    assert!((distance(&a, &far) - 490.0).abs() < 1e-9);
}
