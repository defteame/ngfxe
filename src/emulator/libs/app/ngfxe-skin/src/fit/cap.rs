// SPDX-License-Identifier: MPL-2.0

//! One cap carrying several keys (a rocker, a navigation key's directions, a soft key and a call key on one piece, a
//! row of digits on one bar): the cap's own outline (and the hole a centre key sits in) is what the picture shows and
//! what is fitted; each key's outline is its part of the cap, cut from it along the gaps between the keys as they are
//! ([`cut_between`]): two keys along one line, three or more in a row each from its neighbours, three or more round a
//! centre along rays, each cut a gap wide ([`parts`]). [`union`] finds a cap's first outline from its keys' outlines
//! (their union, the gaps closed).

use super::centroid;
use super::curve::{Curve, P, Piece, Place};
use crate::geom::{add, cross, dot, mul, norm, seg_distance, seg_nearest, sub};

/// A cut between two keys of a cap: a point of its centre line, the line's direction, the gap's width (pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// A point on the gap's centre line.
    pub at: P,
    /// Its direction (unit).
    pub dir: P,
    /// The gap's width.
    pub gap: f64,
}

/// The nearest point of a ring to `p` and its distance.
fn nearest(ring: &[P], p: P) -> (P, f64) {
    let m = ring.len();
    let mut best = (p, f64::INFINITY);
    for j in 0..m {
        let (q, d) = seg_nearest(p, ring[j], ring[(j + 1) % m]);
        if d < best.1 {
            best = (q, d);
        }
    }
    best
}

/// The cut between two neighbouring keys of a cap: the line through the mid-points of their facing sides (where
/// they are at most `widest` apart), its gap their median distance there; `None` where they do not face each other
/// over at least 4 pixels.
#[must_use]
pub fn cut_between(a: &Curve, b: &Curve, widest: f64) -> Option<Cut> {
    let rb: Vec<P> = b.fine(0.5).iter().map(|s| s.p).collect();
    let mut mids = Vec::new();
    let mut gaps = Vec::new();
    let cw = a.area2() > 0.0;
    for s in a.samples(1.0) {
        let (q, d) = nearest(&rb, s.p);
        // a side that faces the other key: the nearest point of it straight out along the normal
        let facing = d > 1e-9 && dot(mul(sub(q, s.p), 1.0 / d), a.normal(s.seg, s.t, cw)) > 0.9;
        if d <= widest && facing {
            mids.push(mul(add(s.p, q), 0.5));
            gaps.push(d);
        }
    }
    if mids.len() < 4 {
        return None;
    }
    let n = mids.len() as f64;
    let c = mul(mids.iter().fold([0.0, 0.0], |s, p| add(s, *p)), 1.0 / n);
    // the principal direction of the mid-points
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in &mids {
        let d = sub(*p, c);
        sxx += d[0] * d[0];
        sxy += d[0] * d[1];
        syy += d[1] * d[1];
    }
    let th = 0.5 * libm::atan2(2.0 * sxy, sxx - syy);
    gaps.sort_by(f64::total_cmp);
    Some(Cut {
        at: c,
        dir: [libm::cos(th), libm::sin(th)],
        gap: gaps[gaps.len() / 2],
    })
}

/// The line of a cut moved half its gap toward `toward`'s side.
fn offset(c: &Cut, toward: P) -> (P, P) {
    let n = [-c.dir[1], c.dir[0]];
    let s = if dot(n, sub(toward, c.at)) >= 0.0 { 1.0 } else { -1.0 };
    (add(c.at, mul(n, s * c.gap / 2.0)), c.dir)
}

/// Which side of a line a point is on.
fn side(a: P, d: P, p: P) -> f64 {
    cross(d, sub(p, a))
}

/// A closed outline from a start and pieces (the last joined back to the start by a line where it ends elsewhere).
fn closed(start: P, pieces: Vec<Piece>) -> Curve {
    Curve::of_pieces(start, pieces)
}

/// The keys' middles along one line: their order along it, where every middle lies within a quarter of the least
/// spacing between neighbours of the line through the two farthest apart; `None` where they lie round a centre.
fn in_a_row(centres: &[P]) -> Option<Vec<usize>> {
    let n = centres.len();
    let (mut a, mut b, mut far) = (0, 0, 0.0);
    for i in 0..n {
        for j in i + 1..n {
            let d = norm(sub(centres[j], centres[i]));
            if d > far {
                (a, b, far) = (i, j, d);
            }
        }
    }
    if far <= 0.0 {
        return None;
    }
    let dir = mul(sub(centres[b], centres[a]), 1.0 / far);
    let along = |p: P| dot(sub(p, centres[a]), dir);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|x, y| along(centres[*x]).total_cmp(&along(centres[*y])));
    let least = order
        .windows(2)
        .map(|w| along(centres[w[1]]) - along(centres[w[0]]))
        .fold(f64::INFINITY, f64::min);
    let off = centres
        .iter()
        .map(|p| cross(dir, sub(*p, centres[a])).abs())
        .fold(0.0, f64::max);
    (off <= least / 4.0).then_some(order)
}

/// The parts of a cap whose keys lie in a row (`order` along it): each key cut from each neighbour along the gap
/// between them, a gap wide; an end key's part is the cap's beyond its one cut, a middle key's the cap's between its
/// two ([`part_between`]).
fn row(cap: &Curve, keys: &[Curve], centres: &[P], order: &[usize]) -> Option<Vec<Curve>> {
    let cuts = order
        .windows(2)
        .map(|w| cut_between(&keys[w[0]], &keys[w[1]], 14.0))
        .collect::<Option<Vec<Cut>>>()?;
    let mut out = vec![Curve::default(); keys.len()];
    for (w, &k) in order.iter().enumerate() {
        let kc = centres[k];
        let lines: Vec<(P, P)> = [w.checked_sub(1).and_then(|i| cuts.get(i)), cuts.get(w)]
            .into_iter()
            .flatten()
            .map(|c| offset(c, kc))
            .collect();
        out[k] = part_between(cap, &lines, kc)?;
    }
    Some(out)
}

/// The part of `cap` on `kc`'s side of every line of `lines` (each `(point, direction)`, crossing the cap twice): the
/// cap's runs on that side, in its order, joined along the lines. `None` where a line does not cross it twice.
fn part_between(cap: &Curve, lines: &[(P, P)], kc: P) -> Option<Curve> {
    let ours = |p: P| {
        lines
            .iter()
            .all(|&(a, d)| side(a, d, p).signum() == side(a, d, kc).signum())
    };
    let mut xs: Vec<Place> = Vec::new();
    for &(a, d) in lines {
        let c = cap.crossings(a, d);
        if c.len() != 2 {
            return None;
        }
        xs.extend(c);
    }
    xs.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
    let m = xs.len();
    // between two crossings in a row the cap crosses no line: a run is on one side of each, its first piece's chord
    // too
    let mut runs: Vec<(Place, Vec<Piece>)> = Vec::new();
    for i in 0..m {
        let (x, y) = (xs[i], xs[(i + 1) % m]);
        let run = cap.run(x, y);
        let from = cap.place(x);
        if run.first().is_some_and(|p| ours(mul(add(from, p.end()), 0.5))) {
            runs.push((x, run));
        }
    }
    let mut runs = runs.into_iter();
    let (start, mut pieces) = runs.next()?;
    for (x, run) in runs {
        pieces.push(Piece::Line(cap.place(x)));
        pieces.extend(run);
    }
    Some(closed(cap.place(start), pieces))
}

/// The keys' parts of a cap: `keys` the keys' outlines as they are (they set the cuts), `cap` the cap's
/// outline, `hole` the hole a centre key sits in. Two keys: cut along the gap between them; three or more in a row
/// (no hole, their middles along one line: `in_a_row`): each cut from its neighbours along the gaps between them
/// (`row`); three or more otherwise: round a centre (the hole's, else where the cuts meet), each cut a ray from it.
/// `None` where the cuts cannot be found or do not cross the cap where they should.
#[must_use]
pub fn parts(cap: &Curve, hole: Option<&Curve>, keys: &[Curve]) -> Option<Vec<Curve>> {
    match keys.len() {
        2 => {
            let c = cut_between(&keys[0], &keys[1], 14.0)?;
            let mut out = Vec::new();
            for k in keys {
                let kc = centroid(k);
                let (a, d) = offset(&c, kc);
                let xs = cap.crossings(a, d);
                if xs.len() != 2 {
                    return None;
                }
                let (x0, x1) = (xs[0], xs[1]);
                let ours = |p: P| side(a, d, p).signum() == side(a, d, kc).signum();
                // the run on the key's side
                let run01 = cap.run(x0, x1);
                let mid01 = run01.first().map_or(cap.place(x0), Piece::end);
                let (from, to, mut run) = if ours(mid01) {
                    (x0, x1, run01)
                } else {
                    (x1, x0, cap.run(x1, x0))
                };
                if let Some(h) = hole {
                    // across to the hole, round it on the key's side, and back
                    let hs = h.crossings(a, d);
                    if hs.len() != 2 {
                        return None;
                    }
                    let end = cap.place(to);
                    let (hb, ha) = if norm(sub(h.place(hs[0]), end)) <= norm(sub(h.place(hs[1]), end)) {
                        (hs[0], hs[1])
                    } else {
                        (hs[1], hs[0])
                    };
                    run.push(Piece::Line(h.place(hb)));
                    let r1 = h.run(hb, ha);
                    if r1.first().is_some_and(|p| ours(p.end())) {
                        run.extend(r1);
                    } else {
                        run.extend(Curve::backwards(h.place(ha), &h.run(ha, hb)));
                    }
                }
                out.push(closed(cap.place(from), run));
            }
            Some(out)
        }
        n if n >= 3 => {
            let centres: Vec<P> = keys.iter().map(centroid).collect();
            if hole.is_none()
                && let Some(order) = in_a_row(&centres)
            {
                return row(cap, keys, &centres, &order);
            }
            // the centre: the hole's, else the mean of the keys' centres
            let c0 = hole.map_or_else(
                || {
                    let k = n as f64;
                    mul(centres.iter().fold([0.0, 0.0], |a, b| add(a, *b)), 1.0 / k)
                },
                centroid,
            );
            // the keys in their order round the centre
            let mut order: Vec<usize> = (0..n).collect();
            let ang = |p: P| libm::atan2(p[1] - c0[1], p[0] - c0[0]);
            order.sort_by(|a, b| ang(centres[*a]).total_cmp(&ang(centres[*b])));
            // the cut between each key and the next round, as a ray from the centre
            let mut rays = Vec::new();
            for w in 0..n {
                let (i, j) = (order[w], order[(w + 1) % n]);
                let c = cut_between(&keys[i], &keys[j], 14.0)?;
                // pointing away from the centre
                let dir = if dot(c.dir, sub(c.at, c0)) >= 0.0 {
                    c.dir
                } else {
                    mul(c.dir, -1.0)
                };
                rays.push(Cut {
                    at: c.at,
                    dir,
                    gap: c.gap,
                });
            }
            let mut out = vec![Curve::default(); n];
            for w in 0..n {
                let k = order[w];
                let kc = centres[k];
                let (before, after) = (rays[(w + n - 1) % n], rays[w]);
                let (ab, db) = offset(&before, kc);
                let (aa, da) = offset(&after, kc);
                // where each ray crosses the cap: the crossing farthest out along it
                let out_cross = |c: &Curve, a: P, d: P| -> Option<Place> {
                    c.crossings(a, d)
                        .into_iter()
                        .max_by(|x, y| dot(sub(c.place(*x), a), d).total_cmp(&dot(sub(c.place(*y), a), d)))
                };
                let (cb, ca) = (out_cross(cap, ab, db)?, out_cross(cap, aa, da)?);
                // the cap's run from the ray before to the ray after, on the key's side of both
                let inside = |p: P| {
                    side(ab, db, p).signum() == side(ab, db, kc).signum()
                        && side(aa, da, p).signum() == side(aa, da, kc).signum()
                };
                let r1 = cap.run(cb, ca);
                let probe = |r: &[Piece], from: P| -> bool {
                    // a point a little along the run
                    r.first().is_some_and(|p| inside(mul(add(from, p.end()), 0.5)))
                };
                let (start, outer) = if probe(&r1, cap.place(cb)) {
                    (cap.place(cb), r1)
                } else {
                    // the other way round: from the ray after to the ray before, reversed
                    let r2 = cap.run(ca, cb);
                    (cap.place(cb), Curve::backwards(cap.place(ca), &r2))
                };
                let mut pieces = outer;
                match hole {
                    Some(h) => {
                        let first_cross = |a: P, d: P| -> Option<Place> {
                            h.crossings(a, d)
                                .into_iter()
                                .max_by(|x, y| dot(sub(h.place(*x), a), d).total_cmp(&dot(sub(h.place(*y), a), d)))
                        };
                        let (hb, ha) = (first_cross(ab, db)?, first_cross(aa, da)?);
                        pieces.push(Piece::Line(h.place(ha)));
                        // the hole's run from the ray after back to the ray before, on the key's side
                        let r1 = h.run(ha, hb);
                        if probe(&r1, h.place(ha)) {
                            pieces.extend(r1);
                        } else {
                            let r2 = h.run(hb, ha);
                            pieces.extend(Curve::backwards(h.place(hb), &r2));
                        }
                    }
                    None => {
                        // where the two rays' lines meet
                        let den = cross(db, da);
                        if den.abs() < 1e-9 {
                            return None;
                        }
                        let t = cross(sub(aa, ab), da) / den;
                        pieces.push(Piece::Line(add(ab, mul(db, t))));
                    }
                }
                out[k] = closed(start, pieces);
            }
            Some(out)
        }
        _ => None,
    }
}

/// A cap's first outline from its keys' outlines: their union with the gaps up to `close` pixels closed, traced on a
/// half-pixel grid and simplified to within a quarter pixel; and the largest hole it encloses (at least 30 square
/// pixels), if any.
#[must_use]
pub fn union(keys: &[Curve], close: f64) -> Option<(Curve, Option<Curve>)> {
    let rings: Vec<Vec<P>> = keys.iter().map(|k| k.fine(0.5).iter().map(|a| a.p).collect()).collect();
    let all: Vec<P> = rings.iter().flatten().copied().collect();
    let pad = close + 4.0;
    let x0 = all.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) - pad;
    let y0 = all.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) - pad;
    let x1 = all.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max) + pad;
    let y1 = all.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) + pad;
    let res = 0.5;
    // in range: a few hundred cells a side
    let (w, h) = (((x1 - x0) / res).ceil() as usize, ((y1 - y0) / res).ceil() as usize);
    if w == 0 || h == 0 || w * h > 16 << 20 {
        return None;
    }
    let mut grid = vec![false; w * h];
    // each ring filled by the even-odd rule, row by row
    for ring in &rings {
        let m = ring.len();
        for row in 0..h {
            let y = y0 + (row as f64 + 0.5) * res;
            let mut xs: Vec<f64> = (0..m)
                .filter_map(|i| {
                    let (a, b) = (ring[i], ring[(i + 1) % m]);
                    if (a[1] > y) == (b[1] > y) {
                        return None;
                    }
                    Some(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]))
                })
                .collect();
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks(2) {
                if let [a, b] = pair {
                    // in range: clamped to the row
                    let c0 = (((a - x0) / res - 0.5).ceil().max(0.0)) as usize;
                    let c1 = (((b - x0) / res - 0.5).floor().max(-1.0) + 1.0) as usize;
                    for c in c0..c1.min(w) {
                        grid[row * w + c] = true;
                    }
                }
            }
        }
    }
    // closed: dilated, then eroded, by the gap's half
    // in range: a few cells
    let r = ((close / 2.0 + 0.5) / res).ceil() as usize;
    let grow = |g: &[bool], val: bool| -> Vec<bool> {
        let mut out = g.to_vec();
        for y in 0..h {
            for x in 0..w {
                if g[y * w + x] == val {
                    continue;
                }
                'near: for dy in 0..=2 * r {
                    for dx in 0..=2 * r {
                        let (yy, xx) = ((y + dy).wrapping_sub(r), (x + dx).wrapping_sub(r));
                        let (ddx, ddy) = (dx.abs_diff(r), dy.abs_diff(r));
                        if ddx * ddx + ddy * ddy > r * r || yy >= h || xx >= w {
                            continue;
                        }
                        if g[yy * w + xx] == val {
                            out[y * w + x] = val;
                            break 'near;
                        }
                    }
                }
            }
        }
        out
    };
    let grid = grow(&grow(&grid, true), false);
    let to_pt = |x: f64, y: f64| -> P { [x0 + x * res, y0 + y * res] };
    let outer = trace(&grid, w, h)?;
    let outer = simplify(&outer.iter().map(|p| to_pt(p[0], p[1])).collect::<Vec<_>>(), 0.3);
    // the holes: ground not reached from the border
    let mut seen = vec![false; w * h];
    let mut stack = Vec::new();
    for x in 0..w {
        for y in [0, h - 1] {
            if !grid[y * w + x] {
                stack.push((x, y));
            }
        }
    }
    for y in 0..h {
        for x in [0, w - 1] {
            if !grid[y * w + x] {
                stack.push((x, y));
            }
        }
    }
    while let Some((x, y)) = stack.pop() {
        if seen[y * w + x] || grid[y * w + x] {
            continue;
        }
        seen[y * w + x] = true;
        if x > 0 {
            stack.push((x - 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if x + 1 < w {
            stack.push((x + 1, y));
        }
        if y + 1 < h {
            stack.push((x, y + 1));
        }
    }
    let hole_cells: Vec<bool> = (0..w * h).map(|i| !grid[i] && !seen[i]).collect();
    let hole_area = hole_cells.iter().filter(|c| **c).count() as f64 * res * res;
    let hole = if hole_area >= 30.0 {
        trace(&hole_cells, w, h).map(|r| simplify(&r.iter().map(|p| to_pt(p[0], p[1])).collect::<Vec<_>>(), 0.3))
    } else {
        None
    };
    let curve = |pts: Vec<P>| -> Option<Curve> {
        let (first, rest) = pts.split_first()?;
        Some(closed(*first, rest.iter().map(|p| Piece::Line(*p)).collect()))
    };
    Some((curve(outer)?, hole.and_then(curve)))
}

/// The boundary of the largest set of `true` cells reached from the first `true` cell in row order, traced through
/// the cells' corners (Moore's neighbourhood on the corner grid: the region's outline as pixel edges), as points in
/// cell units.
fn trace(grid: &[bool], w: usize, h: usize) -> Option<Vec<[f64; 2]>> {
    let at = |x: i64, y: i64| -> bool {
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && grid[y as usize * w + x as usize]
    };
    let first = grid.iter().position(|c| *c)?;
    let (sx, sy) = ((first % w) as i64, (first / w) as i64);
    // walk the pixel edges with the region on the right: start at the top-left corner of the first cell, heading right
    let (mut x, mut y) = (sx, sy);
    let (mut dx, mut dy) = (1i64, 0i64);
    let mut out = Vec::new();
    let limit = 4 * (w + h) * 8 + 64;
    for _ in 0..limit * 8 {
        out.push([x as f64, y as f64]);
        x += dx;
        y += dy;
        if x == sx && y == sy {
            break;
        }
        // the cells ahead-left and ahead-right of the corner (x, y) in the heading's frame
        let cell = |cx: i64, cy: i64| at(cx, cy);
        // the four cells round corner (x, y): tl (x-1,y-1), tr (x,y-1), bl (x-1,y), br (x,y)
        let (left, right) = match (dx, dy) {
            (1, 0) => (cell(x, y - 1), cell(x, y)),
            (0, 1) => (cell(x, y), cell(x - 1, y)),
            (-1, 0) => (cell(x - 1, y), cell(x - 1, y - 1)),
            _ => (cell(x - 1, y - 1), cell(x, y - 1)),
        };
        // the region on the right: turn left where the cell ahead-left is set, right where ahead-right is not
        if left {
            (dx, dy) = (dy, -dx);
        } else if !right {
            (dx, dy) = (-dy, dx);
        }
    }
    (out.len() >= 4).then_some(out)
}

/// A closed polyline simplified (Douglas–Peucker) to within `tol`.
fn simplify(pts: &[P], tol: f64) -> Vec<P> {
    fn rdp(pts: &[P], tol: f64, out: &mut Vec<P>) {
        let (Some(a), Some(b)) = (pts.first(), pts.last()) else {
            return;
        };
        let (mut idx, mut dmax) = (0, 0.0);
        for (i, p) in pts.iter().enumerate().skip(1).take(pts.len().saturating_sub(2)) {
            let d = seg_distance(*p, *a, *b);
            if d > dmax {
                (idx, dmax) = (i, d);
            }
        }
        if dmax > tol && idx > 0 {
            rdp(&pts[..=idx], tol, out);
            out.pop();
            rdp(&pts[idx..], tol, out);
        } else {
            out.push(*a);
            out.push(*b);
        }
    }
    if pts.len() < 4 {
        return pts.to_vec();
    }
    // split the ring at its farthest point from its first
    let far = pts
        .iter()
        .enumerate()
        .max_by(|x, y| norm(sub(*x.1, pts[0])).total_cmp(&norm(sub(*y.1, pts[0]))))
        .map_or(0, |(i, _)| i);
    let mut a = Vec::new();
    rdp(&pts[..=far], tol, &mut a);
    let mut b = Vec::new();
    let mut tail: Vec<P> = pts[far..].to_vec();
    tail.push(pts[0]);
    rdp(&tail, tol, &mut b);
    a.pop();
    b.pop();
    a.extend(b);
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ring::Ring;

    fn curve(t: &str) -> Curve {
        Curve::of_ring(&Ring::read(&serde_json::from_str(t).expect("JSON")).expect("a ring"))
    }

    #[test]
    fn two_halves_with_a_gap_are_one_cap_cut_again_along_it() {
        let a = curve("[[10, 10], [48, 10], [48, 40], [10, 40]]");
        let b = curve("[[52, 10], [90, 10], [90, 40], [52, 40]]");
        let c = cut_between(&a, &b, 10.0).expect("a cut");
        assert!((c.gap - 4.0).abs() < 0.01 && (c.at[0] - 50.0).abs() < 0.01, "{c:?}");
        let (cap, hole) = union(&[a.clone(), b.clone()], 6.0).expect("a union");
        assert!(hole.is_none());
        let s = cap.samples(1.0);
        let xs = s.iter().map(|a| a.p[0]);
        let (lo, hi) = xs
            .clone()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
        assert!((lo - 10.0).abs() <= 0.6 && (hi - 90.0).abs() <= 0.6, "{lo} {hi}");
        let p = parts(&cap, None, &[a, b]).expect("two parts");
        let bx = |c: &Curve| {
            c.fine(0.5).iter().fold([f64::INFINITY, f64::NEG_INFINITY], |m, a| {
                [m[0].min(a.p[0]), m[1].max(a.p[0])]
            })
        };
        let (l, r) = (bx(&p[0]), bx(&p[1]));
        assert!((l[1] - 48.0).abs() < 0.05 && (r[0] - 52.0).abs() < 0.05, "{l:?} {r:?}");
    }

    #[test]
    fn three_keys_in_a_row_are_cut_from_their_neighbours() {
        // a bar of three keys, 2 px gaps along two creases slanting in from its top edge
        let one = curve("[[0, 0], [39, 0], [44, 30], [0, 30]]");
        let two = curve("[[41, 0], [79, 0], [74, 30], [46, 30]]");
        let three = curve("[[81, 0], [120, 0], [120, 30], [76, 30]]");
        let cap = curve("[[0, 0], [120, 0], [120, 30], [0, 30]]");
        assert_eq!(
            in_a_row(&[one.clone(), two.clone(), three.clone()].map(|c| centroid(&c))),
            Some(vec![0, 1, 2])
        );
        let p = parts(&cap, None, &[two.clone(), one, three]).expect("three parts");
        let near = |c: &Curve, q: P| {
            c.fine(1.0)
                .iter()
                .map(|a| norm(sub(a.p, q)))
                .fold(f64::INFINITY, f64::min)
        };
        // the middle key between the creases, each end key out to the cap's end
        for q in [[41.0, 0.0], [79.0, 0.0], [74.0, 30.0], [46.0, 30.0]] {
            assert!(near(&p[0], q) < 0.6, "two {q:?}");
        }
        for q in [[0.0, 0.0], [39.0, 0.0], [44.0, 30.0], [0.0, 30.0]] {
            assert!(near(&p[1], q) < 0.6, "one {q:?}");
        }
        for q in [[81.0, 0.0], [120.0, 0.0], [120.0, 30.0], [76.0, 30.0]] {
            assert!(near(&p[2], q) < 0.6, "three {q:?}");
        }
        // four keys round a middle are no row
        let diamond = [[50.0, 10.0], [90.0, 50.0], [50.0, 90.0], [10.0, 50.0]];
        assert_eq!(in_a_row(&diamond), None);
    }

    #[test]
    fn four_directions_round_a_hole_are_cut_along_rays() {
        // a square ring of four quarter keys round a centre key, 4 px gaps along the diagonals
        let up = curve("[[2.83, 0], [97.17, 0], [67.17, 30], [32.83, 30]]");
        let right = curve("[[100, 2.83], [100, 97.17], [70, 67.17], [70, 32.83]]");
        let down = curve("[[97.17, 100], [2.83, 100], [32.83, 70], [67.17, 70]]");
        let left = curve("[[0, 97.17], [0, 2.83], [30, 32.83], [30, 67.17]]");
        let cap = curve("[[0, 0], [100, 0], [100, 100], [0, 100]]");
        let hole = curve("[[30, 30], [70, 30], [70, 70], [30, 70]]");
        let p = parts(&cap, Some(&hole), &[up.clone(), right, down, left]).expect("four parts");
        // the up key again, its corners where they were
        let s: Vec<P> = p[0].fine(1.0).iter().map(|a| a.p).collect();
        for q in [[2.83, 0.0], [97.17, 0.0], [67.17, 30.0], [32.83, 30.0]] {
            let d = s.iter().map(|x| norm(sub(*x, q))).fold(f64::INFINITY, f64::min);
            assert!(d < 0.6, "{q:?}: {d}");
        }
        let _ = up;
    }
}
