// SPDX-License-Identifier: MPL-2.0

//! The built-in outlines' uniform B-spline runs: stretches of curve points whose cubics are one uniform cubic B-spline
//! written as Béziers, which the skin editor shows as a control polygon and reshapes as one (the fitter's splines are
//! written so). A run is read off the ring, never marked: two neighbouring spans are of one B-spline when the control
//! point read from the first (2·c₂ − c₁) is the one read from the next (2·c₁ − c₂), within [`TOLERANCE`]. The built-in
//! packages hold 7,243 points inside runs over 819 outlines, the cutouts' holes among them: 2,693 on the fitter's
//! outlines of the 7250i, the 5140, the 6220, the 3220 and the 6610i; 2,278 on the 3100's blue front; 1,135 and
//! 1,067 on the 8310's two looks, their cutouts' holes among them; 21 and 15 on the 1600's two and 6 on the 2300's;
//! one on the 7610's; 2 in the holes of the 6600's cutout; and 25 in the holes of the cutouts of the 3220's three
//! fronts, the red 5140's and the 6220's two. Outlines drawn by hand, as the 1100's, the 6230's and the 6020's, by a
//! model of the keypad, as the 9500's two, or along the gaps round the keys, as the 7710's, have few such points or
//! none, where neighbours happen to meet this condition.

use ngfxe_skin::ring::{Ring, px2};

mod support;

/// How far apart the two readings of a run's control point may be, picture pixels.
const TOLERANCE: f64 = 0.05;

/// The points of a ring inside a run: each point whose arriving and leaving sides are both cubics that read the same
/// B-spline control point there.
fn run_points(ring: &Ring) -> usize {
    let p = ring.points();
    let n = p.len();
    // each side's two control points, where it is a cubic of a handle at each end
    let span = |i: usize| -> Option<([f64; 2], [f64; 2])> {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if !a.has_out() || !b.has_in() {
            return None;
        }
        let tip = |at, h| {
            let (q, d) = (px2(at), px2(h));
            [q[0] + d[0], q[1] + d[1]]
        };
        Some((tip(a.at(), a.handle_out()), tip(b.at(), b.handle_in())))
    };
    (0..n)
        .filter(|&i| {
            let (Some(s0), Some(s1)) = (span((i + n - 1) % n), span(i)) else {
                return false;
            };
            let d0 = [2.0 * s0.1[0] - s0.0[0], 2.0 * s0.1[1] - s0.0[1]];
            let d1 = [2.0 * s1.0[0] - s1.1[0], 2.0 * s1.0[1] - s1.1[1]];
            let (dx, dy) = (d0[0] - d1[0], d0[1] - d1[1]);
            (dx * dx + dy * dy).sqrt() <= TOLERANCE
        })
        .count()
}

#[test]
fn the_built_in_outlines_keep_their_spline_runs() {
    let mut points = 0;
    let mut outlines = 0;
    for f in support::built_in() {
        for look in &f.package.looks {
            for v in look.views() {
                let rings = v
                    .keys
                    .iter()
                    .map(|k| &k.outline)
                    .chain(
                        v.caps
                            .iter()
                            .flat_map(|c| std::iter::once(&c.outline).chain(c.hole.as_ref())),
                    )
                    .chain(v.lights.iter().map(|l| &l.outline))
                    .chain(v.moves.iter().map(|m| &m.outline))
                    .chain(v.picture.cutout.iter().flat_map(|c| c.holes.iter()));
                for r in rings {
                    points += run_points(r);
                    outlines += 1;
                }
            }
        }
    }
    assert!(outlines >= 819, "the built-in outlines: {outlines}");
    assert_eq!(
        points, 7_243,
        "points inside uniform B-spline runs over {outlines} built-in outlines"
    );
}

#[test]
fn a_run_is_read_off_a_ring() {
    // a closed uniform B-spline of four control points (a square's corners) written as Béziers: every point in its run
    let d = [[0.0, 0.0], [60.0, 0.0], [60.0, 60.0], [0.0, 60.0]];
    let k = d.len();
    let at = |i: usize| {
        let (a, b, c) = (d[(i + k - 1) % k], d[i], d[(i + 1) % k]);
        [(a[0] + 4.0 * b[0] + c[0]) / 6.0, (a[1] + 4.0 * b[1] + c[1]) / 6.0]
    };
    let text = (0..k)
        .map(|i| {
            let (p, b) = (at(i), d[i]);
            let (a, c) = (d[(i + k - 1) % k], d[(i + 1) % k]);
            let tin = [(a[0] + 2.0 * b[0]) / 3.0 - p[0], (a[1] + 2.0 * b[1]) / 3.0 - p[1]];
            let tout = [(2.0 * b[0] + c[0]) / 3.0 - p[0], (2.0 * b[1] + c[1]) / 3.0 - p[1]];
            format!(
                "{{\"at\": [{:.2}, {:.2}], \"in\": [{:.2}, {:.2}], \"out\": [{:.2}, {:.2}], \"smooth\": true}}",
                p[0], p[1], tin[0], tin[1], tout[0], tout[1]
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let ring = Ring::read(&serde_json::from_str(&format!("[{text}]")).expect("JSON")).expect("a ring");
    assert_eq!(run_points(&ring), 4, "{}", ring.text());
    // a point moved off the B-spline's rule, its handles with it: its two neighbours read their control points apart
    let mut off = ring.clone();
    off.points[1] = off.points[1].with_at([off.points[1].at()[0] + 50, off.points[1].at()[1]]);
    assert_eq!(run_points(&off), 2);
    // a polygon has none
    let poly = Ring::read(&serde_json::from_str("[[0, 0], [10, 0], [10, 10]]").expect("JSON")).expect("a ring");
    assert_eq!(run_points(&poly), 0);
}
