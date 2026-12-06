// SPDX-License-Identifier: MPL-2.0

//! The pieces an outline is drawn of before it is a ring ([`Seg`]: SVG's lines, quadratic and cubic Béziers and
//! elliptical arcs), their points, an arc's centre form, an outline flattened finely, and how far two outlines lie
//! apart ([`distance`]). Trigonometry is `libm`'s, pure Rust, so every build finds the same numbers.

use super::Xy;
use super::svgpath::gap;

/// One piece of an outline as SVG draws it, in absolute picture pixels, from where the piece before it ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    /// A straight line.
    Line {
        /// Where it starts.
        from: Xy,
        /// Where it ends.
        to: Xy,
    },
    /// A quadratic Bézier.
    Quad {
        /// Where it starts.
        from: Xy,
        /// Its control point.
        c: Xy,
        /// Where it ends.
        to: Xy,
    },
    /// A cubic Bézier.
    Cubic {
        /// Where it starts.
        from: Xy,
        /// Its first control point.
        c1: Xy,
        /// Its second control point.
        c2: Xy,
        /// Where it ends.
        to: Xy,
    },
    /// SVG's elliptical arc: its radii, its x axis turned by `rot` degrees, the flags.
    Arc {
        /// Where it starts.
        from: Xy,
        /// The radii, `[rx, ry]`, 0 or more (SVG scales up radii too short to join the ends).
        r: Xy,
        /// The ellipse's x axis turned by this, degrees.
        rot: f64,
        /// The larger of the two arcs that join the ends.
        large: bool,
        /// Turning the positive way: clockwise as the picture shows it.
        sweep: bool,
        /// Where it ends.
        to: Xy,
    },
}

impl Seg {
    /// Where it starts.
    #[must_use]
    pub fn from(&self) -> Xy {
        match self {
            Seg::Line { from, .. } | Seg::Quad { from, .. } | Seg::Cubic { from, .. } | Seg::Arc { from, .. } => *from,
        }
    }

    /// Where it ends.
    #[must_use]
    pub fn to(&self) -> Xy {
        match self {
            Seg::Line { to, .. } | Seg::Quad { to, .. } | Seg::Cubic { to, .. } | Seg::Arc { to, .. } => *to,
        }
    }
}

pub(crate) use crate::geom::{add, mul, norm as len, sub};

/// The angle between two directions, degrees (0 to 180); 180 where either is of no length.
pub(crate) fn angle(a: Xy, b: Xy) -> f64 {
    let (la, lb) = (len(a), len(b));
    if la == 0.0 || lb == 0.0 {
        return 180.0;
    }
    let c = ((a[0] * b[0] + a[1] * b[1]) / (la * lb)).clamp(-1.0, 1.0);
    libm::acos(c).to_degrees()
}

/// A quadratic Bézier's point at `t`.
pub(crate) fn quad_at(p0: Xy, c: Xy, p: Xy, t: f64) -> Xy {
    let u = 1.0 - t;
    [
        u * u * p0[0] + 2.0 * u * t * c[0] + t * t * p[0],
        u * u * p0[1] + 2.0 * u * t * c[1] + t * t * p[1],
    ]
}

/// A cubic Bézier's point at `t`.
pub(crate) fn cubic_at(p0: Xy, c1: Xy, c2: Xy, p: Xy, t: f64) -> Xy {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * p0[0] + b * c1[0] + c * c2[0] + d * p[0],
        a * p0[1] + b * c1[1] + c * c2[1] + d * p[1],
    ]
}

/// An elliptical arc in its centre form ([`arc_centre`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Centre {
    /// The ellipse's centre.
    pub(crate) c: Xy,
    /// Its x radius (scaled up where the radii given were too short to join the ends).
    pub(crate) rx: f64,
    /// Its y radius.
    pub(crate) ry: f64,
    /// The cosine of its x axis's turn.
    pub(crate) cos: f64,
    /// The sine of its x axis's turn.
    pub(crate) sin: f64,
    /// The angle it starts at, radians.
    pub(crate) t1: f64,
    /// The angle it sweeps, radians (negative: the other way round).
    pub(crate) dt: f64,
}

impl Centre {
    /// The ellipse's point at angle `a`.
    pub(crate) fn at(&self, a: f64) -> Xy {
        let (c, s) = (libm::cos(a), libm::sin(a));
        [
            self.c[0] + self.rx * c * self.cos - self.ry * s * self.sin,
            self.c[1] + self.rx * c * self.sin + self.ry * s * self.cos,
        ]
    }

    /// The ellipse's derivative at angle `a` (a tangent, in the direction of growing angle).
    pub(crate) fn d(&self, a: f64) -> Xy {
        let (c, s) = (libm::cos(a), libm::sin(a));
        [
            -self.rx * s * self.cos - self.ry * c * self.sin,
            -self.rx * s * self.sin + self.ry * c * self.cos,
        ]
    }

    /// Whether it is a circle's arc.
    pub(crate) fn circular(&self) -> bool {
        (self.rx - self.ry).abs() <= 1e-9 * self.rx.max(1.0)
    }
}

/// SVG's arc from `p0` to `p1` in its centre form (SVG's implementation notes, radii too short scaled up); `None`
/// where it is a straight line (a radius of 0) or nothing (its ends one point).
pub(crate) fn arc_centre(p0: Xy, r: Xy, rot: f64, large: bool, sweep: bool, p1: Xy) -> Option<Centre> {
    let (mut rx, mut ry) = (r[0].abs(), r[1].abs());
    if rx == 0.0 || ry == 0.0 || (p0[0] == p1[0] && p0[1] == p1[1]) {
        return None;
    }
    let phi = rot.to_radians();
    let (cp, sp) = (libm::cos(phi), libm::sin(phi));
    let (dx, dy) = ((p0[0] - p1[0]) / 2.0, (p0[1] - p1[1]) / 2.0);
    let x1 = cp * dx + sp * dy;
    let y1 = -sp * dx + cp * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut co = if den > 0.0 { (num / den).max(0.0).sqrt() } else { 0.0 };
    if large == sweep {
        co = -co;
    }
    let cxp = co * rx * y1 / ry;
    let cyp = -co * ry * x1 / rx;
    let cx = cp * cxp - sp * cyp + (p0[0] + p1[0]) / 2.0;
    let cy = sp * cxp + cp * cyp + (p0[1] + p1[1]) / 2.0;
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| libm::atan2(ux * vy - uy * vx, ux * vx + uy * vy);
    let (ux, uy) = ((x1 - cxp) / rx, (y1 - cyp) / ry);
    let (vx, vy) = ((-x1 - cxp) / rx, (-y1 - cyp) / ry);
    let t1 = ang(1.0, 0.0, ux, uy);
    let mut dt = ang(ux, uy, vx, vy);
    if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    }
    Some(Centre {
        c: [cx, cy],
        rx,
        ry,
        cos: cp,
        sin: sp,
        t1,
        dt,
    })
}

/// How finely [`distance`] flattens both outlines, picture pixels.
pub const FINE: f64 = 1.0 / 256.0;

/// How far apart [`distance`] samples each flattened outline, picture pixels.
pub const SAMPLE: f64 = 1.0 / 16.0;

/// The most chords a piece is flattened into by [`flatten`].
const MAX_FINE_CHORDS: f64 = 4096.0;

fn chords_for(bend: f64, tol: f64) -> u32 {
    if bend <= 0.0 {
        return 1;
    }
    let n = (bend / (8.0 * tol)).sqrt().ceil().clamp(1.0, MAX_FINE_CHORDS);
    // in range: 1 to 4096
    n as u32
}

fn bend(a: Xy, b: Xy, c: Xy) -> f64 {
    len([a[0] - 2.0 * b[0] + c[0], a[1] - 2.0 * b[1] + c[1]])
}

/// An outline's pieces flattened to a closed polyline whose chords stray at most `tol` from them (the closing chord
/// implied: the last point is not the first again; a point repeated is one point).
#[must_use]
pub fn flatten(segs: &[Seg], tol: f64) -> Vec<Xy> {
    let Some(first) = segs.first() else {
        return Vec::new();
    };
    let mut out = vec![first.from()];
    for s in segs {
        match *s {
            Seg::Line { to, .. } => out.push(to),
            Seg::Quad { from, c, to } => {
                let n = chords_for(2.0 * bend(from, c, to), tol);
                out.extend((1..=n).map(|i| quad_at(from, c, to, f64::from(i) / f64::from(n))));
            }
            Seg::Cubic { from, c1, c2, to } => {
                let n = chords_for(6.0 * bend(from, c1, c2).max(bend(c1, c2, to)), tol);
                out.extend((1..=n).map(|i| cubic_at(from, c1, c2, to, f64::from(i) / f64::from(n))));
            }
            Seg::Arc {
                from,
                r,
                rot,
                large,
                sweep,
                to,
            } => {
                let Some(e) = arc_centre(from, r, rot, large, sweep, to) else {
                    out.push(to);
                    continue;
                };
                let rmax = e.rx.max(e.ry);
                let step = if rmax > tol {
                    2.0 * libm::acos(1.0 - tol / rmax)
                } else {
                    e.dt.abs()
                };
                let n = (e.dt.abs() / step).ceil().clamp(1.0, MAX_FINE_CHORDS);
                // in range: 1 to 4096
                let n = n as u32;
                out.extend((1..n).map(|i| e.at(e.t1 + e.dt * f64::from(i) / f64::from(n))));
                out.push(to);
            }
        }
    }
    let mut dedup: Vec<Xy> = Vec::with_capacity(out.len());
    for q in out {
        if dedup.last().is_none_or(|l| gap(q, *l)) {
            dedup.push(q);
        }
    }
    if dedup.len() > 1 && dedup.first().zip(dedup.last()).is_some_and(|(a, b)| !gap(*a, *b)) {
        dedup.pop();
    }
    dedup
}

/// How far two outlines lie apart: the symmetric Hausdorff distance between them, each flattened to [`FINE`] and
/// sampled every [`SAMPLE`] px along its chords, each sample's distance taken to the other's nearest chord.
#[must_use]
pub fn distance(a: &[Seg], b: &[Seg]) -> f64 {
    let (pa, pb) = (flatten(a, FINE), flatten(b, FINE));
    if pa.is_empty() || pb.is_empty() {
        return f64::INFINITY;
    }
    one_way(&pa, &pb).max(one_way(&pb, &pa))
}

/// The farthest any sample of the closed polyline `a` lies from the closed polyline `b`.
fn one_way(a: &[Xy], b: &[Xy]) -> f64 {
    let grid = Grid::new(b);
    let mut worst = 0.0_f64;
    for (i, p) in a.iter().enumerate() {
        let q = a.get(i + 1).or(a.first()).copied().unwrap_or(*p);
        let m = (len(sub(q, *p)) / SAMPLE).ceil().max(1.0);
        // in range: whole, at least 1
        let m = m as u32;
        for k in 0..m {
            let x = add(*p, mul(sub(q, *p), f64::from(k) / f64::from(m)));
            worst = worst.max(grid.nearest(x));
        }
    }
    worst
}

fn seg_distance(x: Xy, a: Xy, b: Xy) -> f64 {
    let d = sub(b, a);
    let ll = d[0] * d[0] + d[1] * d[1];
    let t = if ll == 0.0 {
        0.0
    } else {
        (((x[0] - a[0]) * d[0] + (x[1] - a[1]) * d[1]) / ll).clamp(0.0, 1.0)
    };
    len(sub(add(a, mul(d, t)), x))
}

/// A closed polyline's chords bucketed by square cells, for the nearest chord to a point.
struct Grid<'a> {
    pts: &'a [Xy],
    x0: f64,
    y0: f64,
    w: i64,
    h: i64,
    cells: Vec<Vec<u32>>,
}

/// A cell's side, picture pixels.
const CELL: f64 = 2.0;

impl<'a> Grid<'a> {
    fn new(pts: &'a [Xy]) -> Grid<'a> {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in pts {
            x0 = x0.min(p[0]);
            y0 = y0.min(p[1]);
            x1 = x1.max(p[0]);
            y1 = y1.max(p[1]);
        }
        // in range: a picture's few thousand pixels over cells of 2
        let w = ((x1 - x0) / CELL).floor() as i64 + 1;
        let h = ((y1 - y0) / CELL).floor() as i64 + 1;
        let mut g = Grid {
            pts,
            x0,
            y0,
            w,
            h,
            cells: vec![Vec::new(); usize::try_from(w * h).unwrap_or(0)],
        };
        let n = pts.len();
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            // a long chord in pieces of at most a cell, each piece's cells holding it
            let pieces = (len(sub(b, a)) / CELL).ceil().max(1.0);
            // in range: whole, at least 1
            let pieces = pieces as u32;
            for k in 0..pieces {
                let p = add(a, mul(sub(b, a), f64::from(k) / f64::from(pieces)));
                let q = add(a, mul(sub(b, a), f64::from(k + 1) / f64::from(pieces)));
                let (ca, cb) = (g.cell(p), g.cell(q));
                for cy in ca.1.min(cb.1)..=ca.1.max(cb.1) {
                    for cx in ca.0.min(cb.0)..=ca.0.max(cb.0) {
                        if let Some(c) = g.index(cx, cy).and_then(|ix| g.cells.get_mut(ix)) {
                            // in range: a ring's chords are far fewer than 2³²
                            let i = i as u32;
                            if c.last() != Some(&i) {
                                c.push(i);
                            }
                        }
                    }
                }
            }
        }
        g
    }

    fn cell(&self, p: Xy) -> (i64, i64) {
        // in range: a point near the picture
        (
            ((p[0] - self.x0) / CELL).floor() as i64,
            ((p[1] - self.y0) / CELL).floor() as i64,
        )
    }

    fn index(&self, cx: i64, cy: i64) -> Option<usize> {
        (cx >= 0 && cy >= 0 && cx < self.w && cy < self.h).then(|| usize::try_from(cy * self.w + cx).unwrap_or(0))
    }

    /// The distance from `x` to the polyline's nearest chord: the cells searched in rings round `x`'s, until no
    /// chord left unseen can be nearer.
    fn nearest(&self, x: Xy) -> f64 {
        let n = self.pts.len();
        let (cx, cy) = self.cell(x);
        let mut best = f64::INFINITY;
        let look = |xx: i64, yy: i64| -> f64 {
            let Some(ix) = self.index(xx, yy) else {
                return f64::INFINITY;
            };
            self.cells
                .get(ix)
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .fold(f64::INFINITY, |b, &i| {
                    let i = i as usize;
                    b.min(seg_distance(x, self.pts[i], self.pts[(i + 1) % n]))
                })
        };
        // the rings of cells round `x`'s, from the first that reaches the grid to the last that holds any of it
        let off = |c: i64, size: i64| {
            if c < 0 {
                -c
            } else if c >= size {
                c - size + 1
            } else {
                0
            }
        };
        let first = off(cx, self.w).max(off(cy, self.h));
        let reach = (cx.abs().max((cx - self.w).abs())).max(cy.abs().max((cy - self.h).abs())) + 1;
        for k in first..=reach {
            let (x0, x1) = ((cx - k).max(0), (cx + k).min(self.w - 1));
            let (y0, y1) = ((cy - k + 1).max(0), (cy + k - 1).min(self.h - 1));
            for xx in x0..=x1 {
                best = best.min(look(xx, cy - k));
                if k > 0 {
                    best = best.min(look(xx, cy + k));
                }
            }
            if k > 0 {
                for yy in y0..=y1 {
                    best = best.min(look(cx - k, yy)).min(look(cx + k, yy));
                }
            }
            // every chord not yet seen lies in cells at least k cells off `x`'s: k · CELL away at least
            // in range: small
            if best <= k as f64 * CELL {
                break;
            }
        }
        best
    }
}
