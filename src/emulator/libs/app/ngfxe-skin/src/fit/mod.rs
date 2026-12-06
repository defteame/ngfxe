// SPDX-License-Identifier: MPL-2.0

//! Key outlines fitted to the edges of their picture (`docs/architecture/apps.md#phone-skins`): each outline scored
//! against the caps' visible edges and its numbers moved until it lies on them.
//!
//! - Edges ([`edges`]): the picture's luminance, a transparent pixel read as the white ground it was cut from,
//!   blurred by a Gaussian of σ [`edges::SIGMA`]; along each sample's outward normal (every half pixel of outline)
//!   the strongest change of the outline's own polarity — a cap brighter than its groove or darker, the median of its
//!   samples — within [`edges::REACH`] pixels, sub-pixel by a parabola, taken only when it is at least
//!   [`edges::FLOOR`] and [`edges::RELATIVE`] of the outline's median: elsewhere the picture shows no edge (a cut
//!   across one cap, a side key seen edge-on), and the sample neither helps nor counts. A key's or a cap's outline is
//!   fitted instead on where its cap ends ([`edges::Band`]): its face read from its own core, the edge the step into
//!   the darker gap round it (past a bevel or a shading band, a lit ridge no edge) or the place its colour gives way to
//!   the keymat's.
//! - Symmetry ([`symmetry`]): the keypad's plane found from the keys that mirror each other — a fitted axis and
//!   the plane's keystone across it — every pair's mirror image taken in that plane, and the gap between an outline
//!   and its partner's mirror image measured there.
//! - The score ([`edges::Score`]): the share of seen samples within [`edges::NEAR`] of their edge, the mean
//!   offset, the longest stretch of outline off its edge, and the wobbles — a side that bends back and forth
//!   ([`edges::wobbles`]). It passes at 85 % on, 0.8 px mean, 12 px worst, no wobble ([`edges::Score::passes`]): a
//!   lit bevel beside a groove takes a stretch of samples to its own edge, which the eye reads as the cap's.
//! - The fit ([`fit`]): rounds of finding each sample's edge along the current outline's normal (the reach
//!   shrinking from 4 to 2 pixels), each round a damped least-squares step ([`solve`]) over the outline's numbers:
//!   the distance of each sample to its edge along its normal (robustly weighted beyond a pixel), and what holds the
//!   shape — every join that was smooth stays smooth, a rounded corner (a fillet) keeps its radius, the points move
//!   together (a weak stiffness on the displacement's second difference along the outline), the mirror image's points
//!   tied to their partners' about the phone's axis. Two kinds of model ([`Model`]): the outline's own numbers (its
//!   ring's anchors — corners, rounded corners and curve points, each kept the kind it is: [`curve::Anchor`]), or a
//!   closed cubic spline of a few control points written as Béziers ([`Model::Spline`]: C2 by construction, so a
//!   traced outline whose many short curves wobble is redrawn fair). A fit is one master outline and its members: the
//!   master itself and its mirror image (a symmetric pair fitted as one shape on both caps' edges).

pub mod cap;
pub mod curve;
pub mod edges;
pub mod solve;
pub mod symmetry;

use curve::{Axis, Curve, P, Piece, Slot, smooth_join};
use edges::{Band, Luma, Probe};

use crate::geom::{add, cross, dot, mul, norm, ring_area2, ring_contains, ring_distance, sub};

pub use edges::score;

/// The keys at a phone's edges: a front or back view shows them only as a rim or a bump, and their outline is a target
/// placed over it, wider than the key for a pointer.
pub const SIDE: [&str; 5] = ["volup", "voldown", "ptt", "power", "camera"];

/// Whether a key's outline is placed rather than traced, so a fit never moves it: a side key's ([`SIDE`]), or one
/// pinned (set by hand from the photo where the fit finds no edge it can trust).
#[must_use]
pub fn placed(key: &str, pinned: bool) -> bool {
    pinned || SIDE.contains(&key)
}

/// How an outline's shape is held while it is fitted.
#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    /// Its own numbers: each anchor keeps its kind, its smooth joins smooth, its fillets' radii.
    Own,
    /// A closed uniform cubic spline of this many control points, written as as many cubic Béziers.
    Spline(usize),
}

/// One outline fitted to one picture: its master's image (itself, or mirrored about an axis), the picture, and the
/// outlines it must keep clear of.
pub struct Member<'a> {
    /// The master mirrored about this axis (`None`: the master itself).
    pub mirror: Option<Axis>,
    /// Its picture's luminance.
    pub luma: &'a Luma,
    /// The neighbours it must not touch.
    pub clear: Vec<Curve>,
    /// The edge's direction where it is known (+1 the picture brighter outward, −1 darker: a hole's is its cap's
    /// outline's turned round), else found from the samples where the fit starts.
    pub polarity: Option<f64>,
    /// Take the outermost edge strong enough at each sample, not the strongest (a hole: the groove's outer wall).
    pub outer: bool,
    /// Its cap's face: each sample's edge where that cap ends ([`edges::Band`]), not the strongest change near it.
    pub band: Option<Band>,
}

/// A fit: the master outline, how its shape is held, its members, and the axis its own points are tied about (a key
/// that is its own mirror image).
pub struct Job<'a> {
    /// The outline it starts from.
    pub master: Curve,
    /// How its shape is held.
    pub model: Model,
    /// Its members (at least one).
    pub members: Vec<Member<'a>>,
    /// Its points tied to their mirror images about this axis.
    pub tie: Option<Axis>,
}

/// The weights of what holds a shape, against a sample's pixel.
const W_SMOOTH: f64 = 30.0;
const W_FILLET: f64 = 3.0;
const W_STIFF: f64 = 0.4;
const W_TIE: f64 = 10.0;
const W_FAIR: f64 = 0.5;
const W_SPACE: f64 = 0.5;
const W_CONVEX: f64 = 40.0;
const W_BARRIER: f64 = 4.0;
const W_TETHER: f64 = 0.3;

/// The largest radius of a rounded corner held as a fillet (its radius kept), pixels.
pub(crate) const FILLET: f64 = 12.0;

/// The rounds of the fit and each round's reach, pixels.
const ROUNDS: [f64; 8] = [4.0, 4.0, 3.5, 3.0, 3.0, 2.5, 2.0, 2.0];

/// A shape's parameters and how they make its curve.
#[derive(Clone)]
enum Shape {
    Own { template: Curve, slots: Vec<Slot> },
    Spline { k: usize },
}

impl Shape {
    fn curve(&self, x: &[f64]) -> Curve {
        match self {
            Shape::Own { template, slots } => template.set(slots, x),
            Shape::Spline { k } => spline_curve(x, *k),
        }
    }

    /// The pieces a parameter reaches.
    fn reach(&self, j: usize) -> Vec<usize> {
        match self {
            Shape::Own { template, slots } => slots.get(j).map_or_else(Vec::new, |s| template.reach(s.anchor())),
            Shape::Spline { k } => {
                let c = j / 2;
                // control point c reaches spans c-2 .. c+1
                (0..4).map(|d| (c + k + d).saturating_sub(2) % k).collect()
            }
        }
    }
}

/// The cubic Béziers of a closed uniform cubic spline of `k` control points (`x`: their coordinates in pairs).
fn spline_curve(x: &[f64], k: usize) -> Curve {
    let c = |i: usize| -> P { [x[2 * (i % k)], x[2 * (i % k) + 1]] };
    let start_of = |i: usize| -> P {
        let (a, b, d) = (c(i + k - 1), c(i), c(i + 1));
        mul(add(add(a, mul(b, 4.0)), d), 1.0 / 6.0)
    };
    let segs = (0..k)
        .map(|i| {
            let (b, d) = (c(i), c(i + 1));
            Piece::Cubic(
                mul(add(mul(b, 2.0), d), 1.0 / 3.0),
                mul(add(b, mul(d, 2.0)), 1.0 / 3.0),
                start_of(i + 1),
            )
        })
        .collect();
    Curve::of_pieces(start_of(0), segs)
}

/// A closed spline's `k` control points first laid on an outline: its points every `1/k` of its length (from `at`
/// along it, pixels), each moved out so the spline through them passes near the outline.
fn spline_start(c: &Curve, k: usize, at: f64) -> Vec<f64> {
    let raw = c.samples(0.25);
    let n = raw.len();
    if n == 0 {
        return Vec::new();
    }
    // the outline smoothed along its length first (a Gaussian of 2 px): a notch or a step of where it started (a
    // union's closed gap, a traced region's stairs) is no shape to keep
    let span = 24usize;
    let weights: Vec<f64> = (0..=2 * span)
        .map(|i| {
            let d = (i as f64 - span as f64) * 0.25;
            libm::exp(-(d * d) / 8.0)
        })
        .collect();
    let wsum: f64 = weights.iter().sum();
    let s: Vec<P> = (0..n)
        .map(|i| {
            let mut acc = [0.0, 0.0];
            for (j, w) in weights.iter().enumerate() {
                let q = raw[(i + n + j - span) % n].p;
                acc = add(acc, mul(q, *w));
            }
            mul(acc, 1.0 / wsum)
        })
        .collect();
    let len = n as f64 * 0.25;
    let pts: Vec<P> = (0..k)
        .map(|i| {
            let d = (at + len * (i as f64 + 0.5) / k as f64).rem_euclid(len);
            // in range: within the samples
            let idx = ((d / 0.25) as usize).min(n - 1);
            s[idx]
        })
        .collect();
    // a uniform spline's point at a control point is (a + 4b + c) / 6: undo that once, so the curve starts on the
    // outline rather than inside it
    let fixed: Vec<P> = (0..k)
        .map(|i| {
            let (a, b, d) = (pts[(i + k - 1) % k], pts[i], pts[(i + 1) % k]);
            let lap = sub(mul(add(a, d), 0.5), b);
            sub(b, mul(lap, 1.0 / 3.0))
        })
        .collect();
    fixed.iter().flat_map(|p| [p[0], p[1]]).collect()
}

/// One sample's pull in a round: the member, its segment and parameter, where the edge is (along the normal from where
/// the sample was), the normal, and its weight.
#[derive(Clone, Copy)]
struct Pull {
    member: usize,
    seg: usize,
    t: f64,
    target: P,
    n: P,
    w: f64,
}

/// The pairs of a shape's points that are each other's mirror images about an axis (an index with itself: a point
/// on the axis), within `tol` pixels.
fn mirror_pairs(points: &[P], axis: &Axis, tol: f64) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, p) in points.iter().enumerate() {
        let m = axis.mirror(*p);
        let best = points
            .iter()
            .enumerate()
            .map(|(j, q)| (j, norm(sub(*q, m))))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((j, d)) = best
            && d <= tol
            && i <= j
        {
            out.push((i, j));
        }
    }
    out
}

/// The fixed part of a round: the shape, the pulls, and what holds it.
struct Round<'a> {
    shape: Shape,
    members: &'a [Member<'a>],
    pulls: Vec<Pull>,
    /// Each segment's pulls.
    by_seg: Vec<Vec<usize>>,
    /// The joins that stay smooth: the piece whose end is the join.
    smooth: Vec<usize>,
    /// Fillets: the rounded corner's anchor and its radius.
    fillets: Vec<(usize, f64)>,
    /// The points as they were (the stiffness's zero).
    points0: Vec<P>,
    /// Mirror ties: point pairs.
    ties: Vec<(usize, usize)>,
    tie: Option<Axis>,
    /// A convex shape's way round (+1 clockwise on the picture): its spline's control polygon kept convex, so the
    /// curve is (no side can wobble); `None` for a shape that is not convex.
    convex: Option<f64>,
}

impl Round<'_> {
    fn member_curve(&self, c: &Curve, m: usize) -> Curve {
        match self.members.get(m).and_then(|m| m.mirror) {
            Some(a) => c.mirrored(&a),
            None => c.clone(),
        }
    }

    fn pull_residual(&self, curves: &[Curve], p: &Pull) -> f64 {
        let x = curves[p.member].at(p.seg, p.t);
        p.w * dot(p.n, sub(x, p.target))
    }

    fn hold(&self, c: &Curve, x: &[f64]) -> Vec<f64> {
        let mut r = Vec::new();
        let n = c.segs.len();
        for &s in &self.smooth {
            let a = c.tangent(s, 1.0);
            let b = c.tangent((s + 1) % n, 0.0);
            r.push(W_SMOOTH * cross(a, b));
        }
        for &(k, r0) in &self.fillets {
            if let Some(a) = c.anchors().get(k) {
                r.push(W_FILLET * (a.r - r0));
            }
        }
        match &self.shape {
            Shape::Own { .. } => {
                let pts = c.points();
                let m = pts.len().min(self.points0.len());
                if m >= 3 {
                    for i in 0..m {
                        let d = |k: usize| sub(pts[k % m], self.points0[k % m]);
                        let lap = sub(add(d(i + m - 1), d(i + 1)), mul(d(i), 2.0));
                        r.push(W_STIFF * lap[0]);
                        r.push(W_STIFF * lap[1]);
                    }
                }
                if let Some(axis) = &self.tie {
                    for &(i, j) in &self.ties {
                        if let (Some(a), Some(b)) = (pts.get(i), pts.get(j)) {
                            let e = sub(*a, axis.mirror(*b));
                            r.push(W_TIE * e[0]);
                            r.push(W_TIE * e[1]);
                        }
                    }
                }
            }
            Shape::Spline { k } => {
                let k = *k;
                let cp = |i: usize| -> P { [x[2 * (i % k)], x[2 * (i % k) + 1]] };
                for i in 0..k {
                    let d3 = sub(add(cp(i + 3), mul(cp(i + 1), 3.0)), add(mul(cp(i + 2), 3.0), cp(i)));
                    r.push(W_FAIR * d3[0]);
                    r.push(W_FAIR * d3[1]);
                }
                // a convex shape's control polygon kept convex: the spline inside its hull is then convex too
                if let Some(way) = self.convex {
                    for i in 0..k {
                        let (e1, e2) = (sub(cp(i + k), cp(i + k - 1)), sub(cp(i + 1), cp(i)));
                        let t = way * cross(e1, e2) / (norm(e1) * norm(e2)).max(1e-9);
                        r.push(W_CONVEX * t.min(0.0));
                    }
                }
                // the control points kept evenly spaced, so none turns back over its neighbours (a hook)
                let lens: Vec<f64> = (0..k).map(|i| norm(sub(cp(i + 1), cp(i)))).collect();
                let mean = lens.iter().sum::<f64>() / k as f64;
                for l in lens {
                    r.push(W_SPACE * (l - mean));
                }
                if let Some(axis) = &self.tie {
                    for &(i, j) in &self.ties {
                        let e = sub(cp(i), axis.mirror(cp(j)));
                        r.push(W_TIE * e[0]);
                        r.push(W_TIE * e[1]);
                    }
                }
            }
        }
        r
    }
}

impl solve::Problem for Round<'_> {
    fn residuals(&self, x: &[f64]) -> Vec<f64> {
        let c = self.shape.curve(x);
        let curves: Vec<Curve> = (0..self.members.len()).map(|m| self.member_curve(&c, m)).collect();
        let mut r: Vec<f64> = self.pulls.iter().map(|p| self.pull_residual(&curves, p)).collect();
        r.extend(self.hold(&c, x));
        r
    }

    fn column(&self, x: &[f64], j: usize, r0: &[f64], h: f64) -> Vec<f64> {
        let mut y = x.to_vec();
        if let Some(v) = y.get_mut(j) {
            *v += h;
        }
        let c = self.shape.curve(&y);
        let curves: Vec<Curve> = (0..self.members.len()).map(|m| self.member_curve(&c, m)).collect();
        let mut col = vec![0.0; r0.len()];
        for s in self.shape.reach(j) {
            for &i in self.by_seg.get(s).map_or(&[][..], Vec::as_slice) {
                if let Some(p) = self.pulls.get(i) {
                    col[i] = (self.pull_residual(&curves, p) - r0[i]) / h;
                }
            }
        }
        let base = self.pulls.len();
        for (k, v) in self.hold(&c, &y).into_iter().enumerate() {
            if let (Some(c), Some(r)) = (col.get_mut(base + k), r0.get(base + k)) {
                *c = (v - r) / h;
            }
        }
        col
    }
}

/// The pulls of one round: each member's samples (every pixel), their edges within `reach` of the member's polarity,
/// robustly weighted (beyond a pixel, by the square root of a pixel over the distance); a sample within a pixel of a
/// neighbour pulled out of it instead.
fn pulls(c: &Curve, start: &Curve, members: &[Member<'_>], polarity: &[f64], reach: f64) -> Vec<Pull> {
    let mut out = Vec::new();
    for (mi, m) in members.iter().enumerate() {
        let (mc, ms) = match m.mirror {
            Some(a) => (c.mirrored(&a), start.mirrored(&a)),
            None => (c.clone(), start.clone()),
        };
        let tether: Vec<P> = ms.fine(1.0).iter().map(|a| a.p).collect();
        let clear: Vec<Vec<P>> = m
            .clear
            .iter()
            .map(|k| k.fine(1.0).iter().map(|a| a.p).collect())
            .collect();
        let probes = match &m.band {
            // from twice the round's reach inside (a cap's edge beyond a bevel the outline started on) to the gap's
            // reach outside
            Some(b) => edges::probes_band(
                m.luma,
                &mc,
                1.0,
                2.0 * reach * m.luma.unit(),
                edges::BAND_OUT * m.luma.unit(),
                b,
            ),
            None => {
                edges::probes_as(
                    m.luma,
                    &mc,
                    1.0,
                    reach * m.luma.unit(),
                    polarity.get(mi).copied(),
                    m.outer,
                )
                .0
            }
        };
        for Probe { at, n, edge } in probes {
            if let Some(push) = barrier(at.p, n, &clear) {
                out.push(Pull {
                    member: mi,
                    seg: at.seg,
                    t: at.t,
                    target: add(at.p, mul(n, push)),
                    n,
                    w: W_BARRIER,
                });
                continue;
            }
            if let Some((s, _)) = edge {
                let w = if s.abs() <= 1.0 { 1.0 } else { (1.0 / s.abs()).sqrt() };
                out.push(Pull {
                    member: mi,
                    seg: at.seg,
                    t: at.t,
                    target: add(at.p, mul(n, s)),
                    n,
                    w,
                });
            } else if let Some(s) = along(&tether, at.p, n, 12.0) {
                // no edge here: held where the outline started
                out.push(Pull {
                    member: mi,
                    seg: at.seg,
                    t: at.t,
                    target: add(at.p, mul(n, s)),
                    n,
                    w: W_TETHER,
                });
            }
        }
    }
    out
}

/// Where the line from `p` along `n` first meets a ring within `reach` either way: its offset along `n`.
fn along(ring: &[P], p: P, n: P, reach: f64) -> Option<f64> {
    let m = ring.len();
    let mut best: Option<f64> = None;
    for j in 0..m {
        let (a, b) = (ring[j], ring[(j + 1) % m]);
        let e = sub(b, a);
        let den = cross(n, e);
        if den.abs() < 1e-12 {
            continue;
        }
        let w = sub(a, p);
        let s = cross(w, e) / den;
        let u = cross(w, n) / den;
        if (0.0..=1.0).contains(&u) && s.abs() <= reach && best.is_none_or(|b| s.abs() < b.abs()) {
            best = Some(s);
        }
    }
    best
}

/// How far a sample must move along its normal to be a pixel clear of every neighbour (negative: inward), if it is
/// within a pixel of one or inside it.
fn barrier(p: P, n: P, clear: &[Vec<P>]) -> Option<f64> {
    for ring in clear {
        if ring.len() < 3 {
            continue;
        }
        let inside = ring_contains(ring, p[0], p[1]);
        if inside || ring_distance(ring, p) < 1.0 {
            // step inward along the normal until clear
            let mut s = 0.0;
            while s > -12.0 {
                s -= 0.25;
                let q = add(p, mul(n, s));
                if !ring_contains(ring, q[0], q[1]) && ring_distance(ring, q) >= 1.0 {
                    return Some(s);
                }
            }
            return Some(s);
        }
    }
    None
}

/// The joins of a curve that are smooth (the piece whose end is the join: a rounding's own joins are smooth as it is
/// drawn, and a line of no length joins nothing), and its fillets (rounded corners of a radius at most [`FILLET`]).
fn holds(c: &Curve) -> (Vec<usize>, Vec<(usize, f64)>) {
    let n = c.segs.len();
    let plain = |s: usize| {
        let corner = c.owner(s).is_some_and(|o| o.1);
        let none = matches!(c.segs.get(s), Some(Piece::Line(p)) if norm(sub(*p, c.from(s))) < 1e-9);
        !corner && !none
    };
    let smooth = (0..n)
        .filter(|&s| {
            let (a, b) = (c.tangent(s, 1.0), c.tangent((s + 1) % n, 0.0));
            plain(s) && plain((s + 1) % n) && smooth_join(a, b)
        })
        .collect();
    let fillets = c
        .anchors()
        .iter()
        .enumerate()
        .filter(|(_, a)| a.is_rounded() && a.r <= FILLET)
        .map(|(k, a)| (k, a.r))
        .collect();
    (smooth, fillets)
}

/// Whether an outline is valid as the format holds a ring ([`crate::ring::Ring::fault`]), once its numbers are rounded
/// to hundredths as it is written.
#[must_use]
pub fn valid(c: &Curve) -> bool {
    c.ring().is_some_and(|r| r.fault().is_none())
}

/// The first pixel whose centre two outlines both cover, if any: the even-odd rule over each one's chord ring as it is
/// written ([`crate::ring::Ring::chords`]), over their bounds' common part.
#[must_use]
pub fn shared_pixel(a: &Curve, b: &Curve) -> Option<(i64, i64)> {
    let (ra, rb) = (a.ring()?.chords(), b.ring()?.chords());
    let bounds = |r: &[P]| {
        r.iter().fold(
            [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
            |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])],
        )
    };
    let (ba, bb) = (bounds(&ra), bounds(&rb));
    let (x0, y0) = (ba[0].max(bb[0]), ba[1].max(bb[1]));
    let (x1, y1) = (ba[2].min(bb[2]), ba[3].min(bb[3]));
    if x0 > x1 || y0 > y1 {
        return None;
    }
    // in range: the pixels over a picture's bounds (under 65,536 a side)
    let (px0, py0, px1, py1) = (
        (x0 - 0.5).ceil() as i64,
        (y0 - 0.5).ceil() as i64,
        (x1 - 0.5).floor() as i64,
        (y1 - 0.5).floor() as i64,
    );
    for y in py0..=py1 {
        for x in px0..=px1 {
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            if crate::ring::chords_contain(&ra, cx, cy) && crate::ring::chords_contain(&rb, cx, cy) {
                return Some((x, y));
            }
        }
    }
    None
}

/// Fits a job: the master outline found.
#[must_use]
pub fn fit(job: &Job<'_>) -> Curve {
    if job.members.is_empty() {
        return job.master.clone();
    }
    let (shape, mut x) = match job.model {
        Model::Own => {
            let slots = job.master.slots();
            let x = job.master.get(&slots);
            (
                Shape::Own {
                    template: job.master.clone(),
                    slots,
                },
                x,
            )
        }
        Model::Spline(k) => {
            let k = k.max(4);
            let at = job.tie.map_or(0.0, |a| spline_phase(&job.master, &a));
            let mut x = spline_start(&job.master, k, at);
            if let Some(axis) = &job.tie {
                symmetrise_spline(&mut x, k, axis);
            }
            (Shape::Spline { k }, x)
        }
    };
    let start = shape.curve(&x);
    let (smooth, fillets) = match shape {
        Shape::Own { .. } => holds(&start),
        Shape::Spline { .. } => (Vec::new(), Vec::new()),
    };
    let ties = match (&job.tie, &shape) {
        (Some(a), Shape::Own { .. }) => mirror_pairs(&start.points(), a, 1.0),
        (Some(_), Shape::Spline { k }) => (0..*k / 2).map(|i| (i, k - 1 - i)).collect(),
        (None, _) => Vec::new(),
    };
    // each member's polarity, once, from where it starts
    let polarity: Vec<f64> = job
        .members
        .iter()
        .map(|m| {
            let mc = match m.mirror {
                Some(a) => start.mirrored(&a),
                None => start.clone(),
            };
            m.polarity
                .unwrap_or_else(|| edges::probes(m.luma, &mc, 1.0, edges::REACH, None).1)
        })
        .collect();
    let points0 = start.points();
    let convex = match shape {
        Shape::Spline { .. } if convex_enough(&start) => Some(if start.area2() > 0.0 { 1.0 } else { -1.0 }),
        _ => None,
    };
    for reach in ROUNDS {
        let c = shape.curve(&x);
        let ps = pulls(&c, &start, &job.members, &polarity, reach);
        let mut by_seg = vec![Vec::new(); c.segs.len()];
        for (i, p) in ps.iter().enumerate() {
            if let Some(v) = by_seg.get_mut(p.seg) {
                v.push(i);
            }
        }
        let round = Round {
            shape: shape.clone(),
            members: &job.members,
            pulls: ps,
            by_seg,
            smooth: smooth.clone(),
            fillets: fillets.clone(),
            points0: points0.clone(),
            ties: ties.clone(),
            tie: job.tie,
            convex,
        };
        x = solve::minimise(&round, &x, 6);
    }
    // a spline tied to its own mirror image made exactly so (its ties hold it within a fraction of a pixel)
    if let (Some(axis), Shape::Spline { k }) = (&job.tie, &shape) {
        symmetrise_spline(&mut x, *k, axis);
    }
    shape.curve(&x)
}

/// Whether an outline is convex but for a little (its hull at most 4 % larger than itself): a key cap of today.
#[must_use]
pub(crate) fn convex_enough(c: &Curve) -> bool {
    let pts: Vec<P> = c.fine(1.0).iter().map(|a| a.p).collect();
    let area = |p: &[P]| -> f64 { ring_area2(p).abs() / 2.0 };
    let mut h = pts.clone();
    h.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    // Andrew's monotone chain
    let mut lower: Vec<P> = Vec::new();
    for p in &h {
        while lower.len() >= 2
            && cross(
                sub(lower[lower.len() - 1], lower[lower.len() - 2]),
                sub(*p, lower[lower.len() - 2]),
            ) <= 0.0
        {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<P> = Vec::new();
    for p in h.iter().rev() {
        while upper.len() >= 2
            && cross(
                sub(upper[upper.len() - 1], upper[upper.len() - 2]),
                sub(*p, upper[upper.len() - 2]),
            ) <= 0.0
        {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    let (a, ha) = (area(&pts), area(&lower));
    a > 0.0 && ha <= a * 1.04
}

/// Where along an outline (pixels from its start) a symmetric spline's first control point is laid: half a step
/// after the outline's top crossing of the axis, so the points come in mirror pairs (`i` and `k − 1 − i`). The offset
/// returned is the top crossing's.
fn spline_phase(c: &Curve, axis: &Axis) -> f64 {
    let s = c.samples(0.25);
    let n = s.len();
    let mut best: Option<(usize, f64)> = None;
    for i in 0..n {
        let (a, b) = (axis.side(s[i].p), axis.side(s[(i + 1) % n].p));
        if a == 0.0 || (a < 0.0) != (b < 0.0) {
            let y = s[i].p[1];
            if best.is_none_or(|(_, by)| y < by) {
                best = Some((i, y));
            }
        }
    }
    best.map_or(0.0, |(i, _)| i as f64 * 0.25)
}

/// An outline made its own mirror image about an axis, without a picture: a closed spline of `k` control points laid
/// on it, its points made mirror pairs (a cap's middle key, or the keys it is cut round, made symmetric).
#[must_use]
pub fn symmetric(c: &Curve, k: usize, axis: &Axis) -> Curve {
    let k = k.max(4);
    let mut x = spline_start(c, k, spline_phase(c, axis));
    symmetrise_spline(&mut x, k, axis);
    spline_curve(&x, k)
}

/// A spline's control points made mirror pairs (`i` and `k − 1 − i`) about an axis: each pair's mean.
fn symmetrise_spline(x: &mut [f64], k: usize, axis: &Axis) {
    for i in 0..k / 2 {
        let j = k - 1 - i;
        let (a, b) = ([x[2 * i], x[2 * i + 1]], [x[2 * j], x[2 * j + 1]]);
        let m = mul(add(a, axis.mirror(b)), 0.5);
        let mb = axis.mirror(m);
        x[2 * i] = m[0];
        x[2 * i + 1] = m[1];
        x[2 * j] = mb[0];
        x[2 * j + 1] = mb[1];
    }
}

/// How many control points a spline redraw of an outline starts with: one every 14 pixels of its length, a multiple of
/// four, 8 to 32.
#[must_use]
pub fn spline_points(c: &Curve) -> usize {
    let len = c.samples(1.0).len() as f64;
    // in range: 8 to 32
    ((len / 14.0 / 4.0).round() * 4.0).clamp(8.0, 32.0) as usize
}

/// An outline's middle: the area centroid of its ring finely flattened ([`area_centroid`]), so that where it starts and
/// how its points are laid out along it do not move it.
#[must_use]
pub fn centroid(c: &Curve) -> P {
    let ring: Vec<P> = c.fine(0.25).iter().map(|a| a.p).collect();
    area_centroid(&ring)
}

/// The area centroid of a ring of points, the last joined to the first, either way round: the shoelace sums taken about
/// its first point, so they stay small beside a picture's coordinates. A ring that encloses nothing gives its points'
/// mean. The rule the mirror frame's middles follow ([`symmetry::middle`]), and the skin editor's port with it.
#[must_use]
pub fn area_centroid(ring: &[P]) -> P {
    let Some(&o) = ring.first() else {
        return [0.0, 0.0];
    };
    let n = ring.len();
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let p = sub(ring[i], o);
        let q = sub(ring[(i + 1) % n], o);
        let c = p[0] * q[1] - q[0] * p[1];
        a += c;
        cx += (p[0] + q[0]) * c;
        cy += (p[1] + q[1]) * c;
    }
    if a.abs() < 1e-12 {
        let sum = ring.iter().fold([0.0, 0.0], |s, p| add(s, *p));
        return mul(sum, 1.0 / n as f64);
    }
    [o[0] + cx / (3.0 * a), o[1] + cy / (3.0 * a)]
}

/// The line `x = a + b y` that best passes through points (least squares in x); vertical through their mean x with
/// fewer than two distinct rows.
#[must_use]
pub fn upright_through(points: &[P]) -> Axis {
    let n = points.len().max(1) as f64;
    let my = points.iter().map(|p| p[1]).sum::<f64>() / n;
    let mx = points.iter().map(|p| p[0]).sum::<f64>() / n;
    let syy: f64 = points.iter().map(|p| (p[1] - my) * (p[1] - my)).sum();
    let sxy: f64 = points.iter().map(|p| (p[0] - mx) * (p[1] - my)).sum();
    let b = if syy > 1.0 { sxy / syy } else { 0.0 };
    Axis::upright(mx - b * my, b)
}
