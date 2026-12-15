// SPDX-License-Identifier: MPL-2.0

//! An outline in floating point ([`Curve`]): a ring of anchors ([`Anchor`]: the format's corners, rounded corners and
//! curve points in picture pixels, `crate::ring`'s points) and its drawing, lines and cubics ([`Piece`]), drawn by the
//! format's rules (`crate::ring`, Drawing): a side a cubic where the anchor it leaves has an out-handle or the one it
//! reaches an in-handle, else a line, shortened at a rounded end; a rounded corner one circular cubic in closed form.
//! It is evaluated at a piece's parameter, sampled along its length, mirrored, its numbers laid out as a parameter
//! vector the fit moves ([`Slot`]: each anchor's position, its handles' tips, a rounded corner's radius), and written
//! as a ring in hundredths of a pixel ([`Curve::ring`]).
//!
//! A curve cut from others (a cap's run, a spline) is made from its pieces ([`Curve::of_pieces`]): each piece's start
//! an anchor, a cubic's control points its handles, `smooth` where the drawn tangents meet within [`SMOOTH_DEG`]. Its
//! drawing is those pieces again.

use crate::geom::{add, cross, dot, mul, norm, ring_area2, sub};
use crate::ring::{self, Point, Ring};

/// A point, picture pixels.
pub type P = [f64; 2];

/// A join smoother than this (degrees) is smooth: a curve point made from pieces is `smooth` so, and a fit holds such
/// a join smooth.
pub const SMOOTH_DEG: f64 = 3.0;

/// Whether the tangents `a` and `b` meet within [`SMOOTH_DEG`].
pub(crate) fn smooth_join(a: P, b: P) -> bool {
    dot(a, b) > 0.0 && cross(a, b).abs() < libm::sin(SMOOTH_DEG.to_radians())
}

/// One piece of a drawing, from where the last one ended: a straight line or a cubic Bézier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    /// A straight line to the point.
    Line(P),
    /// A cubic Bézier: its two control points, its end.
    Cubic(P, P, P),
}

impl Piece {
    /// Where it ends.
    #[must_use]
    pub fn end(&self) -> P {
        match self {
            Piece::Line(p) | Piece::Cubic(_, _, p) => *p,
        }
    }
}

/// One anchor of a ring in floating point: a corner (no handle, no radius), a rounded corner (a radius more than 0, no
/// handle: both of its sides straight) or a curve point (a handle or two). Its handles are held as their tips, the
/// control points they reach, so that a fit moves each control point as a number of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Anchor {
    /// Where it is.
    pub at: P,
    /// Its in-handle's tip: the control point of the side arriving at it.
    pub tin: Option<P>,
    /// Its out-handle's tip: the control point of the side leaving it.
    pub tout: Option<P>,
    /// A rounded corner's radius; 0 for any other anchor.
    pub r: f64,
    /// A curve point an editor keeps its handles in line at (the format's `smooth`).
    pub smooth: bool,
}

impl Anchor {
    /// A corner.
    #[must_use]
    pub fn corner(at: P) -> Anchor {
        Anchor {
            at,
            ..Anchor::default()
        }
    }

    /// A corner rounded to `r`.
    #[must_use]
    pub fn rounded(at: P, r: f64) -> Anchor {
        Anchor {
            at,
            r,
            ..Anchor::default()
        }
    }

    /// Whether it is a rounded corner: a radius, and no handle.
    #[must_use]
    pub fn is_rounded(&self) -> bool {
        self.r > 0.0 && self.tin.is_none() && self.tout.is_none()
    }

    /// The anchor of a ring's point, in pixels.
    #[must_use]
    pub fn of(p: &Point) -> Anchor {
        let at = ring::px2(p.at());
        let tip = |h: ring::Xy| (h != [0, 0]).then(|| add(at, ring::px2(h)));
        Anchor {
            at,
            tin: tip(p.handle_in()),
            tout: tip(p.handle_out()),
            r: ring::px(p.r()),
            smooth: p.smooth(),
        }
    }

    /// The same anchor reflected by `m` (a point's map): its position and its handles' tips mapped, its radius kept.
    #[must_use]
    pub fn mapped(&self, m: impl Fn(P) -> P) -> Anchor {
        Anchor {
            at: m(self.at),
            tin: self.tin.map(&m),
            tout: self.tout.map(&m),
            ..*self
        }
    }
}

/// A closed outline in floating point: its anchors, and their drawing — where it starts and its pieces, the last ending
/// at the start. The drawing is read here (`start`, `segs`); a curve is made by its constructors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    /// Where the drawing starts: its first piece's start.
    pub start: P,
    /// The drawing's pieces; the last ends at `start`.
    pub segs: Vec<Piece>,
    anchors: Vec<Anchor>,
    /// Each piece's anchor, and whether it is that anchor's rounding (else the side leaving it).
    owner: Vec<(usize, bool)>,
}

/// A rounded corner's cubic (`crate::ring`'s Drawing, rule 2) between its neighbours `a` and `b`: from P − t·u through
/// P − (t − h)·u and P + (t − h)·v to P + t·v; `None` where its sides do not turn or fold straight back.
fn rounding(a: P, p: P, b: P, r: f64) -> Option<[P; 4]> {
    let u = unit_len(sub(p, a))?;
    let v = unit_len(sub(b, p))?;
    let c = dot(u, v);
    let s = cross(u, v).abs();
    if s == 0.0 {
        return None;
    }
    let t = r * s / (1.0 + c);
    let h = 4.0 / 3.0 * r * ((1.0 - c) / 2.0).sqrt() / (1.0 + ((1.0 + c) / 2.0).sqrt());
    if !t.is_finite() || !h.is_finite() {
        return None;
    }
    let k = t - h;
    Some([
        sub(p, mul(u, t)),
        sub(p, mul(u, k)),
        add(p, mul(v, k)),
        add(p, mul(v, t)),
    ])
}

/// A vector made a unit's length, √(x·x + y·y) as the ring's drawing takes it; `None` for one of no length.
fn unit_len(a: P) -> Option<P> {
    let l = (a[0] * a[0] + a[1] * a[1]).sqrt();
    (l > 0.0).then(|| [a[0] / l, a[1] / l])
}

pub(crate) fn unit(a: P) -> P {
    let n = norm(a);
    if n > 1e-12 { [a[0] / n, a[1] / n] } else { [1.0, 0.0] }
}

/// Where a cubic Bézier is at `t`.
#[must_use]
fn cubic_point(p0: P, c1: P, c2: P, p: P, t: f64) -> P {
    ring::cubic_at(&[p0, c1, c2, p], t)
}

/// Where a piece that starts at `p0` is at `t` (0 to 1).
#[must_use]
pub fn point(p0: P, seg: &Piece, t: f64) -> P {
    match seg {
        Piece::Line(p) => {
            let u = 1.0 - t;
            [u * p0[0] + t * p[0], u * p0[1] + t * p[1]]
        }
        Piece::Cubic(c1, c2, p) => cubic_point(p0, *c1, *c2, *p, t),
    }
}

/// The direction a piece that starts at `p0` runs in at `t` (its derivative; a degenerate Bézier end takes the next
/// control point's direction).
#[must_use]
pub fn direction(p0: P, seg: &Piece, t: f64) -> P {
    let u = 1.0 - t;
    let d = match seg {
        Piece::Line(p) => sub(*p, p0),
        Piece::Cubic(c1, c2, p) => add(
            add(mul(sub(*c1, p0), 3.0 * u * u), mul(sub(*c2, *c1), 6.0 * u * t)),
            mul(sub(*p, *c2), 3.0 * t * t),
        ),
    };
    if norm(d) > 1e-9 {
        return d;
    }
    // a Bézier whose control point sits on its end: the next one's direction
    match seg {
        Piece::Cubic(c1, c2, p) => {
            if t < 0.5 {
                if norm(sub(*c2, p0)) > 1e-9 {
                    sub(*c2, p0)
                } else {
                    sub(*p, p0)
                }
            } else if norm(sub(*p, *c1)) > 1e-9 {
                sub(*p, *c1)
            } else {
                sub(*p, p0)
            }
        }
        Piece::Line(_) => d,
    }
}

/// A point of the outline: its piece, the parameter there, where it is.
#[derive(Clone, Copy, Debug)]
pub struct At {
    /// The piece.
    pub seg: usize,
    /// The parameter, 0 to 1.
    pub t: f64,
    /// Where.
    pub p: P,
}

/// How a parameter of the fit is laid out: an anchor's number it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Anchor `k`'s position, coordinate `c` (0 or 1).
    At(usize, usize),
    /// Anchor `k`'s in-handle's tip, coordinate `c`.
    In(usize, usize),
    /// Anchor `k`'s out-handle's tip, coordinate `c`.
    Out(usize, usize),
    /// Rounded corner `k`'s radius.
    Radius(usize),
}

impl Slot {
    /// The anchor it moves.
    #[must_use]
    pub fn anchor(&self) -> usize {
        match self {
            Slot::At(k, _) | Slot::In(k, _) | Slot::Out(k, _) | Slot::Radius(k) => *k,
        }
    }
}

impl Curve {
    /// A ring of anchors, drawn. A rounded corner that cannot be drawn rounded (beside a curve, or whose
    /// sides do not turn) is drawn as a corner; every straight side is a piece, of no length too, so a curve moved by
    /// its parameters keeps its pieces.
    #[must_use]
    pub fn new(anchors: Vec<Anchor>) -> Curve {
        let n = anchors.len();
        let mut segs = Vec::with_capacity(2 * n);
        let mut owner = Vec::with_capacity(2 * n);
        let round = |i: usize| -> Option<[P; 4]> {
            let a = anchors.get(i)?;
            if !a.is_rounded() || n < 3 {
                return None;
            }
            let (before, after) = (&anchors[(i + n - 1) % n], &anchors[(i + 1) % n]);
            if before.tout.is_some() || after.tin.is_some() {
                return None;
            }
            rounding(before.at, a.at, after.at, a.r)
        };
        let corners: Vec<Option<[P; 4]>> = (0..n).map(round).collect();
        let start = match corners.first() {
            Some(Some(c)) => c[0],
            _ => anchors.first().map_or([0.0, 0.0], |a| a.at),
        };
        for (i, a) in anchors.iter().enumerate() {
            if let Some(c) = corners[i] {
                segs.push(Piece::Cubic(c[1], c[2], c[3]));
                owner.push((i, true));
            }
            let j = (i + 1) % n;
            let b = &anchors[j];
            if a.tout.is_some() || b.tin.is_some() {
                segs.push(Piece::Cubic(a.tout.unwrap_or(a.at), b.tin.unwrap_or(b.at), b.at));
            } else {
                let to = corners[j].map_or(b.at, |c| c[0]);
                segs.push(Piece::Line(to));
            }
            owner.push((i, false));
        }
        Curve {
            start,
            segs,
            anchors,
            owner,
        }
    }

    /// A ring of the format, in pixels.
    #[must_use]
    pub fn of_ring(ring: &Ring) -> Curve {
        Curve::new(ring.points().iter().map(Anchor::of).collect())
    }

    /// A curve of pieces from a start: each piece's start an anchor, a cubic's control points its
    /// handles' tips (a control point on its end no handle), `smooth` where an anchor with a handle has drawn tangents
    /// within [`SMOOTH_DEG`]; the last piece joined back to the start by a line where it ends elsewhere, and pieces of
    /// no length left out.
    #[must_use]
    pub fn of_pieces(start: P, pieces: Vec<Piece>) -> Curve {
        let mut kept: Vec<(P, Piece)> = Vec::with_capacity(pieces.len() + 1);
        let mut from = start;
        for p in pieces {
            let none = match p {
                Piece::Line(e) => norm(sub(e, from)) < 1e-9,
                Piece::Cubic(a, b, e) => {
                    norm(sub(e, from)) < 1e-9 && norm(sub(a, from)) < 1e-9 && norm(sub(b, e)) < 1e-9
                }
            };
            if !none {
                kept.push((from, p));
                from = p.end();
            }
        }
        if norm(sub(from, start)) > 0.004 || kept.is_empty() {
            kept.push((from, Piece::Line(start)));
        } else if let Some((_, last)) = kept.last_mut() {
            // the last piece ends on the start exactly
            match last {
                Piece::Line(e) | Piece::Cubic(_, _, e) => *e = start,
            }
        }
        let n = kept.len();
        let mut anchors: Vec<Anchor> = kept.iter().map(|(s, _)| Anchor::corner(*s)).collect();
        for (i, (s, p)) in kept.iter().enumerate() {
            if let Piece::Cubic(c1, c2, e) = p {
                if norm(sub(*c1, *s)) > 0.0 {
                    anchors[i].tout = Some(*c1);
                }
                if norm(sub(*c2, *e)) > 0.0 {
                    anchors[(i + 1) % n].tin = Some(*c2);
                }
            }
        }
        // smooth: an anchor with a handle whose two pieces' tangents meet within SMOOTH_DEG
        for i in 0..n {
            if anchors[i].tin.is_none() && anchors[i].tout.is_none() {
                continue;
            }
            let (s0, p0) = kept[(i + n - 1) % n];
            let (s1, p1) = kept[i];
            let (a, b) = (unit(direction(s0, &p0, 1.0)), unit(direction(s1, &p1, 0.0)));
            anchors[i].smooth = smooth_join(a, b);
        }
        Curve::new(anchors)
    }

    /// Its anchors.
    #[must_use]
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// Piece `i`'s anchor, and whether it is that anchor's rounding (else the side leaving it).
    #[must_use]
    pub fn owner(&self, i: usize) -> Option<(usize, bool)> {
        self.owner.get(i).copied()
    }

    /// The ring it is: each number rounded to hundredths, a handle its tip less the rounded position; a
    /// radius that no longer fits its sides once rounded made smaller a hundredth at a time. `None` where a number is
    /// beyond an outline's range.
    #[must_use]
    pub fn ring(&self) -> Option<Ring> {
        let h = |p: P| -> Option<ring::Xy> { Some([ring::hundredths(p[0])?, ring::hundredths(p[1])?]) };
        let mut points = Vec::with_capacity(self.anchors.len());
        for a in &self.anchors {
            let at = h(a.at)?;
            let handle = |tip: Option<P>| -> Option<ring::Xy> {
                tip.map_or(Some([0, 0]), |t| {
                    let t = h(t)?;
                    Some([t[0] - at[0], t[1] - at[1]])
                })
            };
            let p = if a.is_rounded() {
                Point::rounded(at, ring::hundredths(a.r)?)
            } else {
                Point::curve(at, handle(a.tin)?, handle(a.tout)?, a.smooth)
            };
            points.push(p);
        }
        let mut ring = Ring::new(points);
        fit_radii(&mut ring);
        Some(ring)
    }

    /// Where piece `i` starts.
    #[must_use]
    pub fn from(&self, i: usize) -> P {
        if i == 0 {
            self.start
        } else {
            self.segs.get(i - 1).map_or(self.start, Piece::end)
        }
    }

    /// Where piece `seg` is at `t`.
    #[must_use]
    pub fn at(&self, seg: usize, t: f64) -> P {
        self.segs.get(seg).map_or(self.start, |s| point(self.from(seg), s, t))
    }

    /// Whether piece `i` is a line of no length.
    fn none(&self, i: usize) -> bool {
        matches!(self.segs.get(i), Some(Piece::Line(p)) if norm(sub(*p, self.from(i))) < 1e-9)
    }

    /// Piece `seg`'s direction at `t` (unit); a line of no length takes the next piece's start (from its first half)
    /// or the last one's end.
    #[must_use]
    pub fn tangent(&self, seg: usize, t: f64) -> P {
        let n = self.segs.len();
        let mut i = seg;
        let mut tt = t;
        for _ in 0..n {
            if !self.none(i) {
                break;
            }
            (i, tt) = if t < 0.5 {
                ((i + n - 1) % n, 1.0)
            } else {
                ((i + 1) % n, 0.0)
            };
        }
        self.segs
            .get(i)
            .map_or([1.0, 0.0], |s| unit(direction(self.from(i), s, tt)))
    }

    /// The outline finely flattened: each piece into chords of about `step` pixels, with their parameters (the closing
    /// point not repeated; a line of no length gives none).
    #[must_use]
    pub fn fine(&self, step: f64) -> Vec<At> {
        let mut out = Vec::new();
        for (i, s) in self.segs.iter().enumerate() {
            let p0 = self.from(i);
            // the piece's length, roughly: its control polygon's and its chord's mean
            let len = match s {
                Piece::Line(p) => norm(sub(*p, p0)),
                Piece::Cubic(a, b, p) => {
                    (norm(sub(*a, p0)) + norm(sub(*b, *a)) + norm(sub(*p, *b)) + norm(sub(*p, p0))) / 2.0
                }
            };
            if len < 1e-9 {
                continue;
            }
            let n = (len / step).ceil().clamp(1.0, 4096.0);
            // in range: 1 to 4096
            let n = n as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                out.push(At {
                    seg: i,
                    t,
                    p: point(p0, s, t),
                });
            }
        }
        out
    }

    /// Points every `step` pixels along the outline (by its length), each with its piece and parameter.
    #[must_use]
    pub fn samples(&self, step: f64) -> Vec<At> {
        let fine = self.fine(step / 8.0);
        let n = fine.len();
        if n < 2 {
            return fine;
        }
        let mut out = Vec::new();
        let mut next = 0.0;
        let mut walked = 0.0;
        for i in 0..n {
            let a = fine[i];
            let b = fine[(i + 1) % n];
            let l = norm(sub(b.p, a.p));
            while next <= walked + l {
                let f = if l > 1e-12 { (next - walked) / l } else { 0.0 };
                // the parameter between the two (within one piece, or at the next one's start)
                let (seg, t) = if b.seg == a.seg {
                    (a.seg, a.t + (b.t - a.t) * f)
                } else if f < 1.0 {
                    (a.seg, a.t + (1.0 - a.t) * f)
                } else {
                    (b.seg, b.t)
                };
                out.push(At {
                    seg,
                    t,
                    p: self.at(seg, t),
                });
                next += step;
            }
            walked += l;
        }
        out
    }

    /// Twice its signed area over its fine ring: positive when it runs clockwise on the picture (y down).
    #[must_use]
    pub fn area2(&self) -> f64 {
        let ring: Vec<P> = self.fine(1.0).iter().map(|a| a.p).collect();
        ring_area2(&ring)
    }

    /// Its outward normal at a point of piece `seg` (the tangent turned away from the inside).
    #[must_use]
    pub fn normal(&self, seg: usize, t: f64, clockwise: bool) -> P {
        let d = self.tangent(seg, t);
        // y down: a clockwise outline has its inside on the right of its direction
        if clockwise { [d[1], -d[0]] } else { [-d[1], d[0]] }
    }

    /// The parameter layout: every number the fit may move — each anchor's position, its handles' tips, a rounded
    /// corner's radius.
    #[must_use]
    pub fn slots(&self) -> Vec<Slot> {
        let mut out = Vec::new();
        for (k, a) in self.anchors.iter().enumerate() {
            out.extend([Slot::At(k, 0), Slot::At(k, 1)]);
            if a.tin.is_some() {
                out.extend([Slot::In(k, 0), Slot::In(k, 1)]);
            }
            if a.tout.is_some() {
                out.extend([Slot::Out(k, 0), Slot::Out(k, 1)]);
            }
            if a.is_rounded() {
                out.push(Slot::Radius(k));
            }
        }
        out
    }

    fn slot_mut(anchors: &mut [Anchor], s: Slot) -> Option<&mut f64> {
        match s {
            Slot::At(k, c) => anchors.get_mut(k)?.at.get_mut(c),
            Slot::In(k, c) => anchors.get_mut(k)?.tin.as_mut()?.get_mut(c),
            Slot::Out(k, c) => anchors.get_mut(k)?.tout.as_mut()?.get_mut(c),
            Slot::Radius(k) => Some(&mut anchors.get_mut(k)?.r),
        }
    }

    /// Its numbers in the layout's order.
    #[must_use]
    pub fn get(&self, slots: &[Slot]) -> Vec<f64> {
        let mut a = self.anchors.clone();
        slots
            .iter()
            .map(|s| Curve::slot_mut(&mut a, *s).map_or(0.0, |v| *v))
            .collect()
    }

    /// The same curve with its numbers set from the layout's order, drawn again.
    #[must_use]
    pub fn set(&self, slots: &[Slot], v: &[f64]) -> Curve {
        let mut a = self.anchors.clone();
        for (s, x) in slots.iter().zip(v) {
            if let Some(t) = Curve::slot_mut(&mut a, *s) {
                *t = *x;
            }
        }
        Curve::new(a)
    }

    /// The pieces a change of anchor `k`'s numbers redraws: its sides and rounding, and its neighbours' (a neighbour's
    /// rounding turns with it, and trims the side beyond).
    #[must_use]
    pub fn reach(&self, k: usize) -> Vec<usize> {
        let n = self.anchors.len();
        if n == 0 {
            return Vec::new();
        }
        let near = |a: usize| (0..4).any(|d| (k + n + d).saturating_sub(2) % n == a);
        self.owner
            .iter()
            .enumerate()
            .filter(|(_, (a, _))| near(*a))
            .map(|(i, _)| i)
            .collect()
    }

    /// Its mirror image about a line (each anchor and handle tip reflected, each radius kept).
    #[must_use]
    pub fn mirrored(&self, axis: &Axis) -> Curve {
        Curve::new(self.anchors.iter().map(|a| a.mapped(|p| axis.mirror(p))).collect())
    }

    /// Its points in order (each anchor's in-handle's tip, its position, its out-handle's tip), for the stiffness and
    /// the ties.
    #[must_use]
    pub fn points(&self) -> Vec<P> {
        let mut out = Vec::with_capacity(3 * self.anchors.len());
        for a in &self.anchors {
            out.extend(a.tin);
            out.push(a.at);
            out.extend(a.tout);
        }
        out
    }
}

/// A ring's rounded corners made smaller a hundredth at a time where two at the ends of one straight side no longer fit
/// on it (`crate::ring`'s Validity, rule 5), as a writer does once it has rounded its numbers.
fn fit_radii(ring: &mut Ring) {
    let n = ring.points.len();
    for _ in 0..4 * 65_536 {
        let reach = |r: &Ring, i: usize| r.rounding(i).map_or(0.0, |x| x.t);
        let mut over = None;
        for i in 0..n {
            let j = ring.next(i);
            let (a, b) = (ring.points[i], ring.points[j]);
            if a.has_out() || b.has_in() || (a.r() == 0 && b.r() == 0) {
                continue;
            }
            let side = norm(sub(ring::px2(b.at()), ring::px2(a.at())));
            if reach(ring, i) + reach(ring, j) > side + ring::MIN_LENGTH {
                over = Some((i, j));
                break;
            }
        }
        let Some((i, j)) = over else { return };
        for k in [i, j] {
            if let Point::Rounded { at, r } = ring.points[k] {
                ring.points[k] = Point::rounded(at, r - 1);
            }
        }
    }
}

/// The part of a piece that starts at `p0` between parameters `t0` and `t1` (it starts at the point of `t0`).
#[must_use]
pub fn split(p0: P, seg: &Piece, t0: f64, t1: f64) -> Piece {
    let lerp = |a: P, b: P, t: f64| add(a, mul(sub(b, a), t));
    // a Bézier's part [0, t] and, of that, the part from t0 / t1 on
    match seg {
        Piece::Line(_) => Piece::Line(point(p0, seg, t1)),
        Piece::Cubic(c1, c2, p) => {
            let (a, b, c) = (lerp(p0, *c1, t1), lerp(*c1, *c2, t1), lerp(*c2, *p, t1));
            let (d, e) = (lerp(a, b, t1), lerp(b, c, t1));
            let f = lerp(d, e, t1);
            // [0, t1] is p0, a, d, f; of it, the part [s, 1]
            let s = if t1 > 1e-12 { t0 / t1 } else { 0.0 };
            let (h, i) = (lerp(a, d, s), lerp(d, f, s));
            let k = lerp(h, i, s);
            Piece::Cubic(k, i, f)
        }
    }
}

/// A piece that starts at `p0` run backwards: the piece from its end back to `p0`.
#[must_use]
pub fn reversed(p0: P, seg: &Piece) -> Piece {
    match seg {
        Piece::Line(_) => Piece::Line(p0),
        Piece::Cubic(a, b, _) => Piece::Cubic(*b, *a, p0),
    }
}

/// A place on a curve: its piece and parameter.
pub type Place = (usize, f64);

impl Curve {
    /// The outline moved out (`w` > 0) or in along its normals by `w` pixels: a rounded corner's position where its two
    /// sides moved out meet, its radius grown (or shrunk) with them; any other anchor along the mean of its two pieces'
    /// normals there, its handles' tips with it (Tiller and Hanson's offset: near the true offset where `w` is small
    /// beside the curve's radii).
    #[must_use]
    pub fn offset(&self, w: f64) -> Curve {
        let n = self.anchors.len();
        let cw = self.area2() > 0.0;
        let normal = |d: P| -> P { if cw { [d[1], -d[0]] } else { [-d[1], d[0]] } };
        // each anchor's pieces: the one arriving at it (ending at it, or at its rounding's start) and the one leaving it
        let mut arriving = vec![None; n];
        let mut leaving = vec![None; n];
        for (i, (k, corner)) in self.owner.iter().enumerate() {
            if *corner {
                continue;
            }
            leaving[*k].get_or_insert(i);
            arriving[(*k + 1) % n] = Some(i);
        }
        let anchors = self
            .anchors
            .iter()
            .enumerate()
            .map(|(k, a)| {
                if a.is_rounded()
                    && let (Some(u), Some(v)) = (
                        unit_len(sub(a.at, self.anchors[(k + n - 1) % n].at)),
                        unit_len(sub(self.anchors[(k + 1) % n].at, a.at)),
                    )
                {
                    // the two sides moved out meet at P + w·(n₁ + n₂) / (1 + n₁·n₂); a corner turning the outline's own
                    // way round grows outward
                    let (n1, n2) = (normal(u), normal(v));
                    let k1 = 1.0 + dot(n1, n2);
                    let at = if k1 > 1e-9 {
                        add(a.at, mul(add(n1, n2), w / k1))
                    } else {
                        a.at
                    };
                    let convex = (cross(u, v) > 0.0) == cw;
                    let r = (a.r + if convex { w } else { -w }).max(0.0);
                    return Anchor { at, r, ..*a };
                }
                let before = arriving[k].map(|i| normal(self.tangent(i, 1.0)));
                let after = leaving[k].map(|i| normal(self.tangent(i, 0.0)));
                let j = match (before, after) {
                    (Some(b), Some(c)) => unit(add(b, c)),
                    (Some(b), None) | (None, Some(b)) => b,
                    (None, None) => [0.0, 0.0],
                };
                a.mapped(|p| add(p, mul(j, w)))
            })
            .collect();
        Curve::new(anchors)
    }

    /// Where the curve crosses the line through `a` along `d`, in the curve's order (each found to within a
    /// thousandth of a pixel).
    #[must_use]
    pub fn crossings(&self, a: P, d: P) -> Vec<Place> {
        let side = |p: P| cross(d, sub(p, a));
        let fine = self.fine(0.5);
        let n = fine.len();
        let mut out = Vec::new();
        for i in 0..n {
            let (u, v) = (fine[i], fine[(i + 1) % n]);
            let (su, sv) = (side(u.p), side(v.p));
            if su == 0.0 {
                out.push((u.seg, u.t));
                continue;
            }
            if (su < 0.0) == (sv < 0.0) || sv == 0.0 {
                continue;
            }
            // the bracket within one piece: from u to v, or to the end of u's piece
            let (seg, t0, t1) = if v.seg == u.seg {
                (u.seg, u.t, v.t)
            } else {
                (u.seg, u.t, 1.0)
            };
            let (mut lo, mut hi) = (t0, t1);
            let slo = su;
            if (side(self.at(seg, hi)) < 0.0) == (slo < 0.0) {
                // the crossing is at the joint itself
                out.push((v.seg, v.t));
                continue;
            }
            for _ in 0..48 {
                let mid = (lo + hi) / 2.0;
                if (side(self.at(seg, mid)) < 0.0) == (slo < 0.0) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            out.push((seg, (lo + hi) / 2.0));
        }
        out
    }

    /// The point of a place.
    #[must_use]
    pub fn place(&self, at: Place) -> P {
        self.at(at.0, at.1)
    }

    /// The curve's run from `from` forward to `to` (round the start where it must): its pieces, starting at the point
    /// of `from`.
    #[must_use]
    pub fn run(&self, from: Place, to: Place) -> Vec<Piece> {
        let n = self.segs.len();
        let mut out = Vec::new();
        let mut keep = |p0: P, piece: Piece| {
            if norm(sub(piece.end(), p0)) > 0.01 {
                out.push(piece);
            }
        };
        if from.0 == to.0 && to.1 >= from.1 {
            if let Some(s) = self.segs.get(from.0) {
                keep(self.place(from), split(self.from(from.0), s, from.1, to.1));
            }
            return out;
        }
        if let Some(s) = self.segs.get(from.0) {
            keep(self.place(from), split(self.from(from.0), s, from.1, 1.0));
        }
        let mut i = (from.0 + 1) % n;
        let mut guard = 0;
        while i != to.0 && guard <= n {
            if let Some(s) = self.segs.get(i) {
                keep(self.from(i), *s);
            }
            i = (i + 1) % n;
            guard += 1;
        }
        if let Some(s) = self.segs.get(to.0) {
            keep(self.from(to.0), split(self.from(to.0), s, 0.0, to.1));
        }
        out
    }

    /// Pieces that start at `p0`, run backwards: the pieces from their end back to `p0`.
    #[must_use]
    pub fn backwards(p0: P, pieces: &[Piece]) -> Vec<Piece> {
        let mut starts = vec![p0];
        for p in pieces {
            starts.push(p.end());
        }
        pieces
            .iter()
            .enumerate()
            .rev()
            .map(|(i, p)| reversed(starts[i], p))
            .collect()
    }
}

/// A line the picture is mirrored about: a point on it, its unit direction, and the keystone and skew of the plane it
/// lies in.
///
/// With neither the mirror is a plain reflection. A keypad photographed a little from one side is a plane seen in
/// perspective: across the axis one half is drawn larger than the other, and its mirror is the plane's reflection seen
/// so — a harmonic homology whose vertex lies `1 / keystone` pixels to the axis's left, and `skew / (2·keystone)`
/// pixels back along it from `at`. In the axis's own frame (`x` across it, positive on the picture's right, `y` along
/// it from `at`) the plane's upright frame is `(x, y − skew·x / 2) / (1 + keystone·x)`, where the mirror is `x → −x`.
///
/// The skew is the oblique reflection's: how far along the axis a point's image moves per pixel it lies across. It
/// keeps the vertex's place along the axis finite as the keystone goes to 0 (a keypad seen square on, its photo a
/// little sheared), where an anchor at the vertex's own foot would run off the picture; so `at` is the axis's point
/// across from the keys' middle ([`super::symmetry::frame`]), and a frame read anywhere near the keypad is well
/// conditioned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    /// A point on it: across from the keys' middle, where the frame found it.
    pub at: P,
    /// Its direction (unit).
    pub dir: P,
    /// The plane's keystone across it, per pixel (0: a plain reflection).
    pub keystone: f64,
    /// The oblique reflection's skew: how far along the axis a point's image moves per pixel across (0: square on).
    pub skew: f64,
}

impl Axis {
    /// The line `x = a + b y` (a phone's axis as the picture shows it: near upright).
    #[must_use]
    pub fn upright(a: f64, b: f64) -> Axis {
        Axis {
            at: [a, 0.0],
            dir: unit([b, 1.0]),
            keystone: 0.0,
            skew: 0.0,
        }
    }

    /// The direction across it, toward the picture's right of an upright axis.
    #[must_use]
    pub fn across(&self) -> P {
        [self.dir[1], -self.dir[0]]
    }

    /// A point in the axis's frame: across it (signed, as [`Axis::side`]) and along it from `at`.
    #[must_use]
    pub fn frame(&self, p: P) -> P {
        let v = sub(p, self.at);
        [dot(v, self.across()), dot(v, self.dir)]
    }

    /// A point of the axis's frame on the picture.
    #[must_use]
    pub fn unframe(&self, f: P) -> P {
        add(self.at, add(mul(self.across(), f[0]), mul(self.dir, f[1])))
    }

    /// A point in the plane's upright frame: the axis's frame with the keystone and the skew taken out (the mirror there
    /// `x → −x`).
    #[must_use]
    pub fn rectified(&self, p: P) -> P {
        let f = self.frame(p);
        let w = 1.0 + self.keystone * f[0];
        [f[0] / w, (f[1] - 0.5 * self.skew * f[0]) / w]
    }

    /// A point reflected (in the plane, where it has a keystone or a skew).
    #[must_use]
    pub fn mirror(&self, p: P) -> P {
        if self.keystone == 0.0 && self.skew == 0.0 {
            let v = sub(p, self.at);
            let along = mul(self.dir, dot(v, self.dir));
            return add(self.at, sub(mul(along, 2.0), v));
        }
        let f = self.frame(p);
        let w = 1.0 + 2.0 * self.keystone * f[0];
        self.unframe([-f[0] / w, (f[1] - self.skew * f[0]) / w])
    }

    /// How far a point is from the line, signed (positive on the picture's right of an upright axis).
    #[must_use]
    pub fn side(&self, p: P) -> f64 {
        -cross(self.dir, sub(p, self.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(text: &str) -> Ring {
        Ring::read(&serde_json::from_str(text).expect("JSON")).expect("a ring")
    }

    fn curve(text: &str) -> Curve {
        Curve::of_ring(&ring(text))
    }

    #[test]
    fn a_curve_draws_its_ring_as_the_format_does_and_writes_it_back() {
        for text in [
            "[[10, 10], [50, 10, 5], [55, 40, 3], {\"at\": [30, 55], \"in\": [15, 0], \"out\": [-20, 0], \"smooth\": true}, \
             {\"at\": [10, 40], \"in\": [0, 10]}]",
            "[[0, 0], [10, 0], [10, 10]]",
            "[[421, 552, 10], [441, 552, 10], [441, 572, 10], [421, 572, 10]]",
            "[[227.05, 490.25, 4.09], [230.59, 557.64, 3.91], [160.86, 547.84, 4.32], [156.49, 480.07, 3.75]]",
        ] {
            let r = ring(text);
            let c = Curve::of_ring(&r);
            assert_eq!(c.ring(), Some(r.clone()), "{text}");
            // the format's drawing: each of its pieces is one of the curve's, within a billionth of a pixel (a line of no
            // length the format leaves out)
            let drawn = r.pieces();
            let mine: Vec<(P, Piece)> = (0..c.segs.len())
                .map(|i| (c.from(i), c.segs[i]))
                .filter(|(p0, s)| !matches!(s, Piece::Line(e) if norm(sub(*e, *p0)) < 1e-6))
                .collect();
            assert_eq!(mine.len(), drawn.len(), "{text}");
            for ((p0, s), d) in mine.iter().zip(&drawn) {
                let near = |a: P, b: P| norm(sub(a, b)) < 1e-9;
                assert!(near(*p0, d.start()) && near(s.end(), d.end()), "{text}: {s:?} {d:?}");
                if let (Piece::Cubic(a, b, _), Some(q)) = (s, d.cubic()) {
                    assert!(near(*a, q[1]) && near(*b, q[2]), "{text}: {s:?} {d:?}");
                }
            }
        }
    }

    #[test]
    fn a_curve_of_pieces_is_those_pieces_again() {
        let c = Curve::of_pieces(
            [10.0, 10.0],
            vec![
                Piece::Line([50.0, 10.0]),
                Piece::Cubic([55.0, 10.0], [60.0, 15.0], [60.0, 20.0]),
                Piece::Cubic([60.0, 30.0], [40.0, 45.0], [30.0, 40.0]),
                Piece::Line([10.0, 40.0]),
            ],
        );
        assert_eq!(c.segs.len(), 5, "the closing line made a piece");
        assert_eq!(c.segs[2], Piece::Cubic([60.0, 30.0], [40.0, 45.0], [30.0, 40.0]));
        let a = c.anchors();
        assert!(a[1].tout.is_some() && a[1].tin.is_none() && a[1].smooth, "{:?}", a[1]);
        // a corner where the curve meets the line at an angle: a handle, not smooth
        assert!(a[2].smooth && a[3].tin.is_some() && !a[3].smooth, "{a:?}");
        let r = c.ring().expect("a ring");
        assert_eq!(r.fault(), None);
        assert_eq!(
            r.text(),
            "[[10, 10], {\"at\": [50, 10], \"out\": [5, 0], \"smooth\": true}, {\"at\": [60, 20], \"in\": [0, -5], \
             \"out\": [0, 10], \"smooth\": true}, {\"at\": [30, 40], \"in\": [10, 5]}, [10, 40]]"
        );
    }

    #[test]
    fn samples_are_evenly_spaced() {
        let c = curve("[[10, 10], [110, 10], [110, 60], [10, 60]]");
        let s = c.samples(0.5);
        assert!((s.len() as f64 - 600.0).abs() <= 1.0, "{}", s.len());
        for w in s.windows(2) {
            assert!((norm(sub(w[1].p, w[0].p)) - 0.5).abs() < 1e-6);
        }
        assert!(c.area2() > 0.0, "clockwise on the picture");
        // the outward normal of the top side points up
        let n = c.normal(0, 0.5, true);
        assert!((n[1] + 1.0).abs() < 1e-9, "{n:?}");
    }

    #[test]
    fn the_parameters_move_the_anchors_and_redraw_them() {
        let c = curve("[[10, 10], [50, 10, 5], [55, 40], [40, 60], [20, 60], [10, 40]]");
        let slots = c.slots();
        assert!(slots.contains(&Slot::Radius(1)));
        let mut v = c.get(&slots);
        assert_eq!(v.first(), Some(&10.0));
        for x in &mut v {
            *x += 1.0;
        }
        let d = c.set(&slots, &v);
        assert_eq!(d.anchors()[0].at, [11.0, 11.0]);
        assert_eq!(d.anchors()[1].r, 6.0);
        assert_eq!(d.segs.len(), c.segs.len());
        assert_eq!(d.segs.last().map(Piece::end), Some(d.start));
        // a change of anchor 0 redraws its sides, its neighbours' and the rounding beside it, not the sides across
        assert_eq!(c.reach(0), [0, 1, 2, 5, 6]);
    }

    #[test]
    fn a_mirror_image_is_the_same_shape_reflected() {
        let c = curve("[[10, 10], [50, 10, 5], [55, 40], [10, 40]]");
        let axis = Axis::upright(100.0, 0.0);
        let m = c.mirrored(&axis);
        assert_eq!(m.anchors()[0].at, [190.0, 10.0]);
        assert_eq!(m.anchors()[1].r, 5.0);
        // the rounding's middle reflected
        let a = c.at(1, 0.5);
        let b = m.at(1, 0.5);
        assert!(
            (b[0] - (200.0 - a[0])).abs() < 1e-9 && (b[1] - a[1]).abs() < 1e-9,
            "{a:?} {b:?}"
        );
        assert!(axis.side([120.0, 0.0]) > 0.0);
    }

    #[test]
    fn an_offset_moves_the_sides_out_and_grows_the_roundings() {
        let c = curve("[[20, 20, 5], [80, 20, 5], [80, 60, 5], [20, 60, 5]]");
        let o = c.offset(2.0);
        assert_eq!(o.anchors()[0].at, [18.0, 18.0]);
        assert_eq!(o.anchors()[0].r, 7.0);
        let i = c.offset(-1.0);
        assert_eq!(i.anchors()[2].at, [79.0, 59.0]);
        assert_eq!(i.anchors()[2].r, 4.0);
    }

    #[test]
    fn a_radius_that_no_longer_fits_once_rounded_is_made_smaller() {
        // two roundings that fill a side exactly, then a hair more
        let c = Curve::new(vec![
            Anchor::rounded([0.0, 0.0], 5.0),
            Anchor::rounded([10.0, 0.0], 5.004),
            Anchor::corner([10.0, 30.0]),
            Anchor::corner([0.0, 30.0]),
        ]);
        let r = c.ring().expect("a ring");
        assert_eq!(r.fault(), None, "{}", r.text());
    }

    #[test]
    fn a_keystoned_mirror_is_the_planes_reflection_and_its_own_inverse() {
        let axis = Axis {
            at: [100.0, 50.0],
            dir: unit([0.05, 1.0]),
            keystone: 4e-4,
            skew: 0.0,
        };
        for a in [
            axis,
            Axis { skew: 3e-3, ..axis },
            Axis {
                keystone: 0.0,
                skew: -2e-3,
                ..axis
            },
        ] {
            for p in [[60.0, 20.0], [140.0, 90.0], [101.0, 300.0]] {
                let m = a.mirror(p);
                // in the plane's upright frame, the mirror is x -> -x
                let (r, s) = (a.rectified(p), a.rectified(m));
                assert!((r[0] + s[0]).abs() < 1e-9 && (r[1] - s[1]).abs() < 1e-9, "{r:?} {s:?}");
                let back = a.mirror(m);
                assert!(norm(sub(back, p)) < 1e-9, "{p:?} {back:?}");
            }
        }
        // the same homology anchored anywhere on its line: its vertex's offset along the axis carried as the skew
        let moved = |by: f64| Axis {
            at: add(axis.at, mul(axis.dir, by)),
            skew: 2.0 * axis.keystone * by,
            ..axis
        };
        for by in [-300.0, 40.0, 150_000.0] {
            for p in [[60.0, 20.0], [140.0, 90.0], [101.0, 300.0]] {
                let (m, n) = (axis.mirror(p), moved(by).mirror(p));
                assert!(norm(sub(m, n)) < 1e-6, "{by} {p:?} {m:?} {n:?}");
            }
        }
        // the half on the keystone's near side (left, toward the vertex) is drawn smaller: a point 40 px right mirrors
        // nearer than 40 px left
        let m = axis.mirror(axis.unframe([40.0, 0.0]));
        assert!(
            axis.frame(m)[0] > -40.0 && axis.frame(m)[0] < -38.0,
            "{:?}",
            axis.frame(m)
        );
        // no keystone: the plain reflection
        let plain = Axis { keystone: 0.0, ..axis };
        let p = [60.0, 20.0];
        let f = plain.frame(plain.mirror(p));
        assert!((f[0] + plain.frame(p)[0]).abs() < 1e-9);
    }
}
