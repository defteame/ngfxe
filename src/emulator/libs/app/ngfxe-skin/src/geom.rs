// SPDX-License-Identifier: MPL-2.0

//! A skin's geometry in its picture's pixels: `(0, 0)` the top-left corner, `x` to the right, `y` down; a pixel
//! `(x, y)` covers `[x, x + 1) × [y, y + 1)`, so a box `[x, y, w, h]` covers pixels `x .. x + w`. The plane arithmetic
//! the format's check, the cutout and the fit share: boxes ([`rect_holds`], [`rects_meet`]), a point inside a ring of
//! points by the even-odd rule ([`ring_contains`]), a point's distance from a chord or a ring, a ring's area. An
//! outline's own drawing, chords and hit test are [`crate::ring`]'s.

/// A rectangle of a picture's pixels: `[x, y, w, h]`.
pub type Rect = [u16; 4];

/// One past a rectangle's last column and row.
#[must_use]
pub fn right_bottom(r: Rect) -> (u32, u32) {
    (u32::from(r[0]) + u32::from(r[2]), u32::from(r[1]) + u32::from(r[3]))
}

/// Whether `inner` lies wholly inside `outer`.
#[must_use]
pub fn rect_holds(outer: Rect, inner: Rect) -> bool {
    let (or, ob) = right_bottom(outer);
    let (ir, ib) = right_bottom(inner);
    inner[0] >= outer[0] && inner[1] >= outer[1] && ir <= or && ib <= ob
}

/// Whether two rectangles share a pixel.
#[must_use]
pub fn rects_meet(a: Rect, b: Rect) -> bool {
    let (ar, ab) = right_bottom(a);
    let (br, bb) = right_bottom(b);
    u32::from(a[0]) < br && u32::from(b[0]) < ar && u32::from(a[1]) < bb && u32::from(b[1]) < ab
}

/// Whether a point lies inside a ring of fractional points (the even-odd rule; the last joined to the first).
#[must_use]
pub fn ring_contains(pts: &[[f64; 2]], x: f64, y: f64) -> bool {
    let n = pts.len();
    let mut inside = false;
    for i in 0..n {
        let (Some(a), Some(b)) = (pts.get(i), pts.get((i + n - 1) % n)) else {
            continue;
        };
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

/// `a − b`, of fractional points or steps between them (the arithmetic below, the checks' and the fit's).
pub(crate) fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// `a + b`.
pub(crate) fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

/// `a` scaled by `k`.
pub(crate) fn mul(a: [f64; 2], k: f64) -> [f64; 2] {
    [a[0] * k, a[1] * k]
}

/// `a · b`.
pub(crate) fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// `a × b`: positive where `b` turns from `a` clockwise as the picture shows it (y down). The fit's (feature `make`).
#[cfg(any(feature = "make", test))]
pub(crate) fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// `a`'s length, √(x·x + y·y), not `hypot`: the same last bit on every build.
pub(crate) fn norm(a: [f64; 2]) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

/// The point of the chord `a`–`b` nearest `p` (`p` projected onto the chord's line, kept within the chord) and how far
/// `p` is from it.
pub(crate) fn seg_nearest(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> ([f64; 2], f64) {
    let ab = sub(b, a);
    let l = dot(ab, ab);
    let t = if l > 1e-12 {
        (dot(sub(p, a), ab) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = add(a, mul(ab, t));
    (q, norm(sub(p, q)))
}

/// How far a point is from the chord `a`–`b`.
pub(crate) fn seg_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    seg_nearest(p, a, b).1
}

/// How far a point is from a ring: from its nearest chord, the last point joined to the first (infinite for a ring of
/// no point).
pub(crate) fn ring_distance(ring: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| seg_distance(p, ring[i], ring[(i + 1) % n]))
        .fold(f64::INFINITY, f64::min)
}

/// Twice a ring's signed area (the shoelace sum): positive when it runs clockwise as the picture shows it. The fit's
/// (feature `make`).
#[cfg(any(feature = "make", test))]
pub(crate) fn ring_area2(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross(p[i], p[(i + 1) % n])).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_nest_and_meet() {
        let r = [10, 20, 30, 40];
        assert_eq!(right_bottom(r), (40, 60));
        assert!(rect_holds(r, [10, 20, 30, 40]));
        assert!(!rect_holds(r, [9, 20, 30, 40]));
        assert!(!rect_holds(r, [10, 20, 31, 40]));
        assert!(rects_meet(r, [39, 59, 5, 5]));
        assert!(!rects_meet(r, [40, 20, 5, 5]), "touching is not sharing a pixel");
    }

    #[test]
    fn a_points_distance_is_to_its_nearest_chord() {
        // across the chord, beyond its end, from a chord of no length
        assert_eq!(seg_nearest([5.0, 3.0], [0.0, 0.0], [10.0, 0.0]), ([5.0, 0.0], 3.0));
        assert_eq!(seg_nearest([13.0, 4.0], [0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], 5.0));
        assert_eq!(seg_distance([3.0, 4.0], [0.0, 0.0], [0.0, 0.0]), 5.0);
        // a square's ring: the nearest side, the closing one too; no ring is infinitely far
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(ring_distance(&square, [4.0, 2.0]), 2.0);
        assert_eq!(ring_distance(&square, [-1.0, 6.0]), 1.0);
        assert_eq!(ring_distance(&[], [0.0, 0.0]), f64::INFINITY);
        // clockwise as the picture shows it (y down): positive
        assert_eq!(ring_area2(&square), 200.0);
        let mut back = square;
        back.reverse();
        assert_eq!(ring_area2(&back), -200.0);
    }

    #[test]
    fn a_length_is_the_same_on_every_build() {
        // √(x·x + y·y) as IEEE 754 rounds each step; the WebAssembly build's `hypot` gave 28.458253284416458 here
        // (its last bit up), so a distance near a check's bound could pass on the desktop and fail on the page
        let l = norm([-27.942, 5.396]);
        assert_eq!(l.to_bits(), 0x403c_7550_1655_da6f, "{l:?}");
        assert_eq!(l, 28.458_253_284_416_454);
        assert_eq!(norm([3.0, 4.0]), 5.0);
    }

    #[test]
    fn a_point_is_inside_a_ring_by_the_even_odd_rule() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert!(ring_contains(&square, 5.0, 5.0) && !ring_contains(&square, 11.0, 5.0));
        assert!(!ring_contains(&[], 0.0, 0.0), "no ring holds a point");
    }
}
