// SPDX-License-Identifier: MPL-2.0

//! Outlines brought into `ngfxe.skin/5`: SVG's path data and shapes made [rings](crate::ring) by closed-form routes,
//! with no fitting: what the import of outlines from an SVG drawing writes (`docs/formats/skin.md`, Outlines from
//! SVG).
//!
//! | Drawn | Written | Bound |
//! |---|---|---|
//! | a rectangle | 4 corners | exact |
//! | a rectangle with equal corner radii (or one given) | 4 rounded corners, r the least of the radius and half of each side | exact |
//! | a rectangle with unequal corner radii | its corners' elliptical quarters as curve points | as an arc below |
//! | a polygon | its corners, every one kept | exact |
//! | a circle, an ellipse of equal axes | a square of 4 rounded corners, r its radius | 2.8 × 10⁻⁴ · r + 0.005 px |
//! | an ellipse | 4 smooth curve points, handles 0.5523 of each half axis | 2.8 × 10⁻⁴ · a + 0.005 px, a the larger half axis |
//! | a path's line | a straight side; one of no length left out | exact |
//! | a cubic | `out` = c₁ − p₀ on its start, `in` = c₂ − p₃ on its end | exact |
//! | a quadratic | raised to its cubic: c₁ = p₀ + ⅔(q − p₀), c₂ = p + ⅔(q − p) | 0.0071 px (rounding) |
//! | a circular arc between two straight sides, tangent to both within [`Options::tangent_deg`] | a rounded corner `[x, y, r]` at the two sides' crossing, r the arc's radius | taken where the outline stays within [`Options::bound`]; else the next row |
//! | any other arc | ⌈turn / [`Options::split_deg`]⌉ circular (or elliptical) cubics, handles 4/3 · tan(turn/4) · r | 2.8 × 10⁻⁴ · r + 0.0071 px |
//!
//! Every number is written in whole hundredths ([`crate::ring::hundredths`]); a handle is its control point less the
//! rounded position, rounded, so a control point copied stays exact. A ring starts where the drawing did, or, where it
//! started on an arc that becomes a rounded corner, at that corner. Radii that do not fit their sides once rounded are
//! made smaller a hundredth at a time. `smooth` goes on a curve point whose drawn tangents meet within
//! [`Options::smooth_deg`]. Each arc's route is decided by that arc alone, so two outlines that mirror each other come
//! out with the same points.
//!
//! The import's own rules ([`Options::IMPORT`]): a handle shorter than [`Options::tiny_handle`] is left out, two points
//! in a row at the same hundredths are one, and a path of circular arcs about one centre closing one turn is a circle.
//!
//! [`distance`] says how far the ring's drawing lies from the drawing it was made from (each flattened to 1/256 px),
//! the route's bound held to it. Trigonometry is `libm`'s: every build converts alike.

pub mod curves;
mod svgpath;

use std::collections::BTreeMap;

pub use curves::{Seg, distance, flatten};
pub use svgpath::parse as parse_path;

use crate::ring::{Curve, Hundredths, Piece as Drawn, Point, Ring, hundredths, px2};
use curves::{Centre, angle, arc_centre};

/// A point or a vector in picture pixels, `[x, y]`.
pub type Xy = [f64; 2];

/// How the routes are taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// An arc becomes a rounded corner where both of its ends meet their straight sides within this many degrees.
    pub tangent_deg: f64,
    /// A curve point is `smooth` where its drawn tangents meet within this many degrees.
    pub smooth_deg: f64,
    /// An arc not made a rounded corner becomes one cubic per this many degrees of its turn, or part of it.
    pub split_deg: f64,
    /// An arc becomes a rounded corner only where the whole outline then stays within this many pixels of its
    /// drawing.
    pub bound: f64,
    /// A handle shorter than this many pixels is left out (0: every handle kept).
    pub tiny_handle: f64,
    /// Two points in a row at the same hundredths are made one.
    pub merge: bool,
    /// A path of circular arcs about one centre closing one turn is written as a circle (a square with `r`).
    pub circles: bool,
}

impl Options {
    /// The import of outlines from an SVG drawing: an arc tangent to its straight sides within 2.5° a rounded corner
    /// where the outline stays within 0.02 px, any other arc a cubic per 90° of its turn, a point smooth where its
    /// tangents meet within 3°; handles under 0.05 px left out (other editors write them as noise; the curve moves at
    /// most 0.022 px), points at one place merged, a full circle of arcs a circle.
    pub const IMPORT: Options = Options {
        tangent_deg: 2.5,
        smooth_deg: 3.0,
        split_deg: 90.0,
        bound: 0.02,
        tiny_handle: 0.05,
        merge: true,
        circles: true,
    };
}

/// One shape as an SVG drawing gives it, in picture pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A path's one subpath, closed ([`parse_path`]).
    Path(Vec<Seg>),
    /// A rectangle, its corners' radii as SVG resolves them (0: square corners).
    Rect {
        /// Its left edge.
        x: f64,
        /// Its top edge.
        y: f64,
        /// Its width.
        w: f64,
        /// Its height.
        h: f64,
        /// Its corners' x radius.
        rx: f64,
        /// Its corners' y radius.
        ry: f64,
    },
    /// An ellipse (a circle where its axes are equal).
    Ellipse {
        /// Its centre's x.
        cx: f64,
        /// Its centre's y.
        cy: f64,
        /// Its half axis along x.
        rx: f64,
        /// Its half axis along y.
        ry: f64,
    },
    /// A polygon (or a polyline, closed): its corners.
    Polygon(Vec<Xy>),
}

impl Shape {
    /// A rectangle of square corners.
    #[must_use]
    pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Shape {
        Shape::Rect {
            x,
            y,
            w,
            h,
            rx: 0.0,
            ry: 0.0,
        }
    }

    /// A circle.
    #[must_use]
    pub fn circle(cx: f64, cy: f64, r: f64) -> Shape {
        Shape::Ellipse { cx, cy, rx: r, ry: r }
    }

    /// The ellipse inscribed in the box `[x, y, w, h]`.
    #[must_use]
    pub fn ellipse_in(x: f64, y: f64, w: f64, h: f64) -> Shape {
        Shape::Ellipse {
            cx: x + w / 2.0,
            cy: y + h / 2.0,
            rx: w / 2.0,
            ry: h / 2.0,
        }
    }

    /// The shape drawn as SVG draws it: lines and arcs (an ellipse as four quarter arcs from its right, clockwise on
    /// the picture), a path's own pieces.
    #[must_use]
    pub fn segments(&self) -> Vec<Seg> {
        match self {
            Shape::Path(s) => s.clone(),
            Shape::Polygon(p) => lines(p),
            Shape::Rect { x, y, w, h, rx, ry } => {
                let (rx, ry) = rect_radii(*w, *h, *rx, *ry);
                if rx <= 0.0 || ry <= 0.0 {
                    return lines(&[[*x, *y], [x + w, *y], [x + w, y + h], [*x, y + h]]);
                }
                rounded_rect(*x, *y, *w, *h, rx, ry)
            }
            Shape::Ellipse { cx, cy, rx, ry } => {
                let q = [[cx + rx, *cy], [*cx, cy + ry], [cx - rx, *cy], [*cx, cy - ry]];
                (0..4)
                    .map(|i| Seg::Arc {
                        from: q[i],
                        r: [*rx, *ry],
                        rot: 0.0,
                        large: false,
                        sweep: true,
                        to: q[(i + 1) % 4],
                    })
                    .collect()
            }
        }
    }
}

fn lines(p: &[Xy]) -> Vec<Seg> {
    (0..p.len())
        .map(|i| Seg::Line {
            from: p[i],
            to: p[(i + 1) % p.len()],
        })
        .collect()
}

/// A rectangle's corner radii as drawn: SVG's (each at most half its side). Equal radii (or one given, the other
/// taken from it) are one radius, the least of it and half of each side — the format's rounded corner is circular.
fn rect_radii(w: f64, h: f64, rx: f64, ry: f64) -> (f64, f64) {
    let (rx, ry) = match (rx > 0.0, ry > 0.0) {
        (true, false) => (rx, rx),
        (false, true) => (ry, ry),
        _ => (rx, ry),
    };
    if rx == ry {
        let r = rx.min(w / 2.0).min(h / 2.0);
        return (r, r);
    }
    (rx.min(w / 2.0), ry.min(h / 2.0))
}

/// A rectangle with rounded corners as SVG draws it: from the top left corner's end along the top, clockwise.
fn rounded_rect(x: f64, y: f64, w: f64, h: f64, rx: f64, ry: f64) -> Vec<Seg> {
    let arc = |from: Xy, to: Xy| Seg::Arc {
        from,
        r: [rx, ry],
        rot: 0.0,
        large: false,
        sweep: true,
        to,
    };
    let pts = [
        [x + rx, y],
        [x + w - rx, y],
        [x + w, y + ry],
        [x + w, y + h - ry],
        [x + w - rx, y + h],
        [x + rx, y + h],
        [x, y + h - ry],
        [x, y + ry],
    ];
    let mut out = Vec::new();
    for k in 0..4 {
        let (a, b, c) = (pts[2 * k], pts[2 * k + 1], pts[(2 * k + 2) % 8]);
        if svgpath::gap(a, b) {
            out.push(Seg::Line { from: a, to: b });
        }
        out.push(arc(b, c));
    }
    out
}

/// The route a shape took (the module's table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// A rectangle: 4 corners, or 4 rounded corners of one radius.
    Rect,
    /// A polygon: its corners.
    Polygon,
    /// A circle: a square of 4 rounded corners.
    Circle,
    /// An ellipse: 4 smooth curve points.
    Ellipse,
    /// A path, this many of its arcs made rounded corners (a rectangle of unequal corner radii takes it too).
    Path(usize),
}

impl Route {
    /// In a word: `rect`, `polygon`, `circle`, `ellipse`, `path`, `path r3`.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Route::Rect => "rect".to_owned(),
            Route::Polygon => "polygon".to_owned(),
            Route::Circle => "circle".to_owned(),
            Route::Ellipse => "ellipse".to_owned(),
            Route::Path(0) => "path".to_owned(),
            Route::Path(n) => format!("path r{n}"),
        }
    }
}

/// A shape converted: its ring, the route it took, how far its drawing lies from the shape's, and what is wrong with
/// it where it is not a valid outline.
#[derive(Clone, Debug, PartialEq)]
pub struct Converted {
    /// The ring.
    pub ring: Ring,
    /// The route it took.
    pub route: Route,
    /// How far its drawing lies from the shape's ([`distance`]), picture pixels.
    pub distance: f64,
    /// Why it is not a valid outline ([`Ring::fault`]); `None`: valid.
    pub fault: Option<String>,
}

/// A shape converted to a ring, with how far it lies from the shape and its fault.
///
/// # Errors
/// A number of the shape out of an outline's range (65,536 px), or a path of no piece.
pub fn convert(shape: &Shape, opts: &Options) -> Result<Converted, String> {
    let (ring, route) = ring_of(shape, opts)?;
    let distance = distance(&shape.segments(), &draw(&ring));
    let fault = ring.fault();
    Ok(Converted {
        ring,
        route,
        distance,
        fault,
    })
}

/// A shape converted to a ring and the route it took, nothing measured: [`convert`] without its
/// distance and fault, for a reader that converts on load.
///
/// # Errors
/// A number of the shape out of an outline's range (65,536 px), or a path of no piece.
pub fn ring_of(shape: &Shape, opts: &Options) -> Result<(Ring, Route), String> {
    let src = shape.segments();
    if src.is_empty() {
        return Err("a shape that draws nothing".to_owned());
    }
    let (ring, route) = match shape {
        Shape::Rect { x, y, w, h, rx, ry } => {
            let (rx, ry) = rect_radii(*w, *h, *rx, *ry);
            if rx == ry {
                let c = [[*x, *y], [x + w, *y], [x + w, y + h], [*x, y + h]];
                (corners(&c, rx)?, Route::Rect)
            } else {
                path_ring(&src, opts)?
            }
        }
        Shape::Polygon(p) => (corners(p, 0.0)?, Route::Polygon),
        Shape::Ellipse { cx, cy, rx, ry } if (rx - ry).abs() < 1e-9 => {
            let (x, y, w, h) = (cx - rx, cy - ry, 2.0 * rx, 2.0 * ry);
            (
                corners(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], w / 2.0)?,
                Route::Circle,
            )
        }
        Shape::Ellipse { cx, cy, rx, ry } => (ellipse(*cx, *cy, *rx, *ry)?, Route::Ellipse),
        Shape::Path(segs) => match circle_of(segs).filter(|_| opts.circles) {
            Some((cx, cy, r)) => {
                let (x, y, w) = (cx - r, cy - r, 2.0 * r);
                (
                    corners(&[[x, y], [x + w, y], [x + w, y + w], [x, y + w]], w / 2.0)?,
                    Route::Circle,
                )
            }
            None => path_ring(segs, opts)?,
        },
    };
    Ok((finish(ring, opts), route))
}

/// Every number of `p` in hundredths, or why one is out of range.
fn h(x: f64) -> Result<Hundredths, String> {
    hundredths(x).ok_or_else(|| format!("{x} is out of an outline's range (under 65536 px)"))
}

fn h2(p: Xy) -> Result<[Hundredths; 2], String> {
    Ok([h(p[0])?, h(p[1])?])
}

/// Corners at `p`, each rounded to `r` (0: none).
fn corners(p: &[Xy], r: f64) -> Result<Ring, String> {
    let r = h(r)?;
    Ok(Ring::new(
        p.iter()
            .map(|q| Ok(Point::rounded(h2(*q)?, r)))
            .collect::<Result<_, String>>()?,
    ))
}

/// An ellipse as 4 curve points from its right, clockwise on the picture, handles 4/3 · tan(π/8) of each half axis.
fn ellipse(cx: f64, cy: f64, a: f64, b: f64) -> Result<Ring, String> {
    let k = 4.0 / 3.0 * libm::tan(std::f64::consts::PI / 8.0);
    let (ka, kb) = (h(k * a)?, h(k * b)?);
    let c = |at: Xy, in_: [Hundredths; 2], out: [Hundredths; 2]| -> Result<Point, String> {
        Ok(Point::curve(h2(at)?, in_, out, false))
    };
    Ok(Ring::new(vec![
        c([cx + a, cy], [0, -kb], [0, kb])?,
        c([cx, cy + b], [ka, 0], [-ka, 0])?,
        c([cx - a, cy], [0, kb], [0, -kb])?,
        c([cx, cy - b], [-ka, 0], [ka, 0])?,
    ]))
}

/// A path of circular arcs about one centre (within 0.006 px), of one radius, closing one turn: its centre and radius.
fn circle_of(segs: &[Seg]) -> Option<(f64, f64, f64)> {
    let mut es: Vec<Centre> = Vec::new();
    for s in segs {
        match *s {
            Seg::Line { from, to } if !svgpath::gap(from, to) => {}
            Seg::Arc {
                from,
                r,
                rot,
                large,
                sweep,
                to,
            } => es.push(arc_centre(from, r, rot, large, sweep, to)?),
            _ => return None,
        }
    }
    let c0 = *es.first()?;
    if es.iter().any(|e| {
        (e.c[0] - c0.c[0]).abs() > 0.006
            || (e.c[1] - c0.c[1]).abs() > 0.006
            || (e.rx - c0.rx).abs() > 0.006
            || (e.rx - e.ry).abs() > 1e-9
    }) {
        return None;
    }
    let turn: f64 = es.iter().map(|e| e.dt.abs()).sum();
    ((turn - std::f64::consts::TAU).abs() <= 1e-6).then_some((c0.c[0], c0.c[1], c0.rx))
}

/// One piece of a path as the routes see it.
#[derive(Clone, Copy, Debug)]
enum Piece {
    Line {
        p0: Xy,
        p: Xy,
    },
    Cubic {
        p0: Xy,
        c1: Xy,
        c2: Xy,
    },
    Arc {
        p0: Xy,
        p: Xy,
        e: Centre,
    },
    /// An arc made a rounded corner: at `at`, of radius `r`.
    Fillet {
        at: Xy,
        r: f64,
        p0: Xy,
    },
    /// A straight side of no length between two arcs that meet at a tangent: where they meet, and along what.
    Side {
        at: Xy,
        dir: Xy,
    },
}

impl Piece {
    fn p0(&self) -> Xy {
        match self {
            Piece::Line { p0, .. }
            | Piece::Cubic { p0, .. }
            | Piece::Arc { p0, .. }
            | Piece::Fillet { p0, .. }
            | Piece::Side { at: p0, .. } => *p0,
        }
    }

    /// A straight piece's point and direction: a line's start and its vector, a side's.
    fn straight(&self) -> Option<(Xy, Xy)> {
        match *self {
            Piece::Line { p0, p } => Some((p0, curves::sub(p, p0))),
            Piece::Side { at, dir } => Some((at, dir)),
            _ => None,
        }
    }
}

/// An arc's directions of travel where it starts and where it ends.
fn arc_tangents(e: &Centre) -> (Xy, Xy) {
    let sg = if e.dt > 0.0 { 1.0 } else { -1.0 };
    (curves::mul(e.d(e.t1), sg), curves::mul(e.d(e.t1 + e.dt), sg))
}

/// Whether two arcs are of one circle: their centres and radii within 0.006 px.
fn one_circle(a: &Centre, b: &Centre) -> bool {
    a.circular()
        && b.circular()
        && (a.c[0] - b.c[0]).abs() <= 0.006
        && (a.c[1] - b.c[1]).abs() <= 0.006
        && (a.rx - b.rx).abs() <= 0.006
}

/// The straight sides of no length a path's arcs meet at a tangent across ([`Piece::Side`]), so that a stadium's or a
/// round-ended key's arcs become rounded corners between straight sides: a line under 10⁻⁶ px between two arcs
/// that meet within the tangent tolerance; two arcs of one circle that meet with nothing between them; and the middle
/// of a half turn (179° or more) of a circle between two straight sides it meets within the tolerance, the arc cut
/// there in two.
fn sides(pcs: Vec<Piece>, tangent_deg: f64) -> Vec<Piece> {
    let n = pcs.len();
    let arc = |k: usize| match pcs.get(k % n) {
        Some(Piece::Arc { e, .. }) => Some(*e),
        _ => None,
    };
    let mut out: Vec<Piece> = Vec::with_capacity(n + 4);
    for (k, p) in pcs.iter().enumerate() {
        match *p {
            Piece::Line { p0, p: p1 } if curves::len(curves::sub(p1, p0)) < 1e-6 => {
                if let (Some(a), Some(b)) = (arc(k + n - 1), arc(k + 1)) {
                    let (ta, tb) = (arc_tangents(&a).1, arc_tangents(&b).0);
                    if angle(ta, tb) <= tangent_deg {
                        out.push(Piece::Side {
                            at: p0,
                            dir: curves::add(ta, tb),
                        });
                        continue;
                    }
                }
                if svgpath::gap(p0, p1) {
                    out.push(*p);
                }
            }
            Piece::Arc { p0, e, .. } => {
                if let Some(a) = arc(k + n - 1)
                    && one_circle(&a, &e)
                    && angle(arc_tangents(&a).1, arc_tangents(&e).0) <= tangent_deg
                {
                    out.push(Piece::Side {
                        at: p0,
                        dir: curves::add(arc_tangents(&a).1, arc_tangents(&e).0),
                    });
                }
                out.push(*p);
            }
            q => out.push(q),
        }
    }
    // a half turn between two straight sides it meets at their tangents: cut in two at its middle
    let n = out.len();
    let mut cut: Vec<Piece> = Vec::with_capacity(n + 2);
    for k in 0..n {
        let p = out[k];
        let Piece::Arc { p0, p: p1, e } = p else {
            cut.push(p);
            continue;
        };
        let (ts, te) = arc_tangents(&e);
        let straight = |q: &Piece, t: Xy| q.straight().is_some_and(|(_, d)| angle(d, t) <= tangent_deg);
        if n >= 3
            && e.circular()
            && e.dt.abs().to_degrees() >= 179.0
            && straight(&out[(k + n - 1) % n], ts)
            && straight(&out[(k + 1) % n], te)
        {
            let half = e.dt / 2.0;
            let mid = e.at(e.t1 + half);
            let first = Centre { dt: half, ..e };
            let second = Centre {
                t1: e.t1 + half,
                dt: half,
                ..e
            };
            cut.push(Piece::Arc { p0, p: mid, e: first });
            cut.push(Piece::Side {
                at: mid,
                dir: arc_tangents(&second).0,
            });
            cut.push(Piece::Arc {
                p0: mid,
                p: p1,
                e: second,
            });
        } else {
            cut.push(p);
        }
    }
    cut
}

/// A path's pieces: lines of no length left out but between two arcs that meet at a tangent ([`sides`]), quadratics
/// raised, arcs kept whole in their centre form (an arc of no radius a line).
fn pieces_of(segs: &[Seg], tangent_deg: f64) -> Vec<Piece> {
    let mut out = Vec::new();
    for s in segs {
        match *s {
            Seg::Line { from, to } => out.push(Piece::Line { p0: from, p: to }),
            Seg::Cubic { from, c1, c2, .. } => out.push(Piece::Cubic { p0: from, c1, c2 }),
            Seg::Quad { from, c, to } => out.push(Piece::Cubic {
                p0: from,
                c1: [
                    from[0] + 2.0 / 3.0 * (c[0] - from[0]),
                    from[1] + 2.0 / 3.0 * (c[1] - from[1]),
                ],
                c2: [to[0] + 2.0 / 3.0 * (c[0] - to[0]), to[1] + 2.0 / 3.0 * (c[1] - to[1])],
            }),
            Seg::Arc {
                from,
                r,
                rot,
                large,
                sweep,
                to,
            } => match arc_centre(from, r, rot, large, sweep, to) {
                Some(e) => out.push(Piece::Arc { p0: from, p: to, e }),
                None => {
                    if svgpath::gap(from, to) {
                        out.push(Piece::Line { p0: from, p: to });
                    }
                }
            },
        }
    }
    sides(out, tangent_deg)
}

/// An arc as ⌈turn / split⌉ cubics, handles 4/3 · tan(step / 4) along the ellipse's derivative.
fn arc_cubics(p0: Xy, p: Xy, e: &Centre, split_deg: f64, out: &mut Vec<Piece>) {
    let n = (e.dt.abs().to_degrees() / split_deg - 1e-9).ceil().max(1.0);
    // in range: a turn of at most 360 degrees in steps of `split_deg`
    let n = n as u32;
    for j in 0..n {
        let a0 = e.t1 + e.dt * f64::from(j) / f64::from(n);
        let a1 = e.t1 + e.dt * f64::from(j + 1) / f64::from(n);
        let al = 4.0 / 3.0 * libm::tan((a1 - a0) / 4.0);
        let q0 = if j == 0 { p0 } else { e.at(a0) };
        let q3 = if j == n - 1 { p } else { e.at(a1) };
        let (d0, d1) = (e.d(a0), e.d(a1));
        out.push(Piece::Cubic {
            p0: q0,
            c1: [q0[0] + al * d0[0], q0[1] + al * d0[1]],
            c2: [q3[0] - al * d1[0], q3[1] - al * d1[1]],
        });
    }
}

/// The rounded corner the `i`th piece, an arc, can become: its corner and radius. It is a circle's arc of less than
/// 179°, between two straight sides each of which it meets within the tangent tolerance.
fn fillet_of(pcs: &[Piece], i: usize, tangent_deg: f64) -> Option<(Xy, f64)> {
    let n = pcs.len();
    if n < 3 {
        return None;
    }
    let Piece::Arc { e, .. } = pcs[i] else { return None };
    let (Some((a0, du)), Some((b0, dv))) = (pcs[(i + n - 1) % n].straight(), pcs[(i + 1) % n].straight()) else {
        return None;
    };
    if !e.circular() || e.dt.abs().to_degrees() >= 179.0 {
        return None;
    }
    let (ts, te) = arc_tangents(&e);
    if angle(du, ts) > tangent_deg || angle(dv, te) > tangent_deg {
        return None;
    }
    let den = du[0] * dv[1] - du[1] * dv[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((b0[0] - a0[0]) * dv[1] - (b0[1] - a0[1]) * dv[0]) / den;
    Some(([a0[0] + t * du[0], a0[1] + t * du[1]], e.rx))
}

/// The ring of a path's pieces, the arcs in `fillets` made rounded corners and the others cubics.
fn assemble(pcs: &[Piece], fillets: &BTreeMap<usize, (Xy, f64)>, split_deg: f64) -> Result<Ring, String> {
    let mut exp: Vec<Piece> = Vec::new();
    let m = pcs.len();
    for (i, p) in pcs.iter().enumerate() {
        match (*p, fillets.get(&i)) {
            (Piece::Arc { p0, .. }, Some(&(at, r))) => exp.push(Piece::Fillet { at, r, p0 }),
            (Piece::Arc { p0, p, e }, None) => arc_cubics(p0, p, &e, split_deg, &mut exp),
            // a side of no length is a side between two rounded corners; else the arcs it joins simply meet
            (Piece::Side { .. }, _) => {
                if fillets.contains_key(&((i + m - 1) % m)) && fillets.contains_key(&((i + 1) % m)) {
                    exp.push(*p);
                }
            }
            (q, _) => exp.push(q),
        }
    }
    let n = exp.len();
    let fillet = |k: usize| matches!(exp[k], Piece::Fillet { .. });
    // boundary k is where piece k starts; a rounded corner's two boundaries are its one point
    let mut order: Vec<usize> = (0..n).filter(|&k| !fillet((k + n - 1) % n)).collect();
    let mut node_of: Vec<Option<usize>> = vec![None; n];
    for &k in &order {
        node_of[k] = Some(k);
    }
    for _ in 0..2 {
        for k in 0..n {
            if node_of[k].is_none() {
                node_of[k] = node_of[(k + n - 1) % n];
            }
        }
    }
    if n > 0 && fillet(n - 1) {
        // the path ended on an arc made a rounded corner: the ring starts at that corner
        order.retain(|&k| k != n - 1);
        order.insert(0, n - 1);
    }
    let index: BTreeMap<usize, usize> = order.iter().enumerate().map(|(i, &k)| (k, i)).collect();
    let node = |k: usize| node_of[k].and_then(|b| index.get(&b).copied()).unwrap_or(0);
    #[derive(Clone, Copy, Default)]
    struct Node {
        at: Option<[Hundredths; 2]>,
        r: Option<Hundredths>,
        in_: [Hundredths; 2],
        out: [Hundredths; 2],
    }
    let mut nodes = vec![Node::default(); order.len()];
    for (k, p) in exp.iter().enumerate() {
        let nd = &mut nodes[node(k)];
        if let Piece::Fillet { at, r, .. } = *p {
            nd.at = Some(h2(at)?);
            nd.r = Some(h(r)?);
        } else if nd.at.is_none() {
            nd.at = Some(h2(p.p0())?);
        }
    }
    for (k, p) in exp.iter().enumerate() {
        let Piece::Cubic { c1, c2, .. } = *p else { continue };
        let (a, b) = (node(k), node((k + 1) % n));
        let at_a = px2(nodes[a].at.unwrap_or_default());
        let at_b = px2(nodes[b].at.unwrap_or_default());
        nodes[a].out = h2(curves::sub(c1, at_a))?;
        nodes[b].in_ = h2(curves::sub(c2, at_b))?;
    }
    Ok(Ring::new(
        nodes
            .iter()
            .map(|nd| {
                let at = nd.at.unwrap_or_default();
                match nd.r {
                    Some(r) => Point::rounded(at, r),
                    None => Point::curve(at, nd.in_, nd.out, false),
                }
            })
            .collect(),
    ))
}

/// The first straight side whose two ends' roundings do not fit on it (more than its length and 10⁻⁶ px), by the
/// point it leaves.
fn unfit(ring: &Ring) -> Option<usize> {
    let n = ring.len();
    let reach = |i: usize| ring.rounding(i).map_or(0.0, |r| r.t);
    (0..n).find(|&i| {
        let j = (i + 1) % n;
        let (a, b) = (&ring.points[i], &ring.points[j]);
        let (ta, tb) = (reach(i), reach(j));
        !a.has_out()
            && !b.has_in()
            && (ta > 0.0 || tb > 0.0)
            && ta + tb > curves::len(curves::sub(px2(b.at()), px2(a.at()))) + 1e-6
    })
}

/// Each radius made smaller a hundredth at a time until the ring's straight sides hold their roundings.
fn fit_radii(mut ring: Ring) -> Ring {
    for _ in 0..200 {
        let Some(i) = unfit(&ring) else {
            return ring;
        };
        let j = (i + 1) % ring.len();
        for k in [i, j] {
            if let Point::Rounded { at, r } = ring.points[k] {
                ring.points[k] = Point::rounded(at, r - 1);
            }
        }
    }
    ring
}

/// A path's ring (the module's path rows): the arcs that can become rounded corners made so where the outline stays
/// within the bound and is valid; else those that cost the most given up, one at a time, in their order.
fn path_ring(segs: &[Seg], opts: &Options) -> Result<(Ring, Route), String> {
    let pcs = pieces_of(segs, opts.tangent_deg);
    if pcs.is_empty() {
        return Err("a path that draws nothing".to_owned());
    }
    let cands: BTreeMap<usize, (Xy, f64)> = (0..pcs.len())
        .filter_map(|i| Some((i, fillet_of(&pcs, i, opts.tangent_deg)?)))
        .collect();
    let mut ring = fit_radii(assemble(&pcs, &cands, opts.split_deg)?);
    if cands.is_empty() {
        // lines and cubics alone: nothing to decide
        return Ok((ring, Route::Path(0)));
    }
    let mut d = distance(segs, &draw(&ring));
    let mut keep = cands.clone();
    if d > opts.bound || ring.fault().is_some() {
        for i in cands.keys() {
            let mut trial = keep.clone();
            trial.remove(i);
            let ring_t = fit_radii(assemble(&pcs, &trial, opts.split_deg)?);
            let d_t = distance(segs, &draw(&ring_t));
            if d_t < d - 1e-6 || (ring.fault().is_some() && ring_t.fault().is_none()) {
                keep = trial;
                ring = ring_t;
                d = d_t;
            }
            if d <= opts.bound && ring.fault().is_none() {
                break;
            }
        }
    }
    Ok((ring, Route::Path(keep.len())))
}

/// The import's rules (handles too short left out, points at one place merged), then `smooth` set where the drawn
/// tangents meet within the tolerance.
fn finish(ring: Ring, opts: &Options) -> Ring {
    let mut pts: Vec<Point> = ring.points;
    if opts.tiny_handle > 0.0 {
        let tiny = |v: [Hundredths; 2]| curves::len(px2(v)) < opts.tiny_handle;
        pts = pts
            .into_iter()
            .map(|p| match p {
                Point::Curve(c) => Point::curve(
                    c.at,
                    if tiny(c.in_) { [0, 0] } else { c.in_ },
                    if tiny(c.out) { [0, 0] } else { c.out },
                    false,
                ),
                q => q,
            })
            .collect();
    }
    if opts.merge {
        let mut merged: Vec<Point> = Vec::with_capacity(pts.len());
        for p in pts {
            match merged.last_mut() {
                Some(last) if last.at() == p.at() => {
                    *last = if last.has_in() || p.has_out() {
                        Point::curve(p.at(), last.handle_in(), p.handle_out(), false)
                    } else if last.r() > 0 {
                        *last
                    } else {
                        p
                    };
                }
                _ => merged.push(p),
            }
        }
        while merged.len() > 1 && merged.first().map(Point::at) == merged.last().map(Point::at) {
            let last = merged.pop().unwrap_or(Point::Corner([0, 0]));
            if let Some(first) = merged.first_mut()
                && (last.has_in() || first.has_out())
            {
                *first = Point::curve(first.at(), last.handle_in(), first.handle_out(), false);
            }
        }
        pts = merged;
    }
    set_smooth(Ring::new(pts), opts.smooth_deg)
}

/// `smooth` on each curve point whose two tangents, as drawn, meet within `deg` degrees; off on every other.
pub(crate) fn set_smooth(mut ring: Ring, deg: f64) -> Ring {
    let n = ring.len();
    let pts = ring.points.clone();
    for (i, p) in ring.points.iter_mut().enumerate() {
        let Point::Curve(c) = *p else { continue };
        let (prev, next) = (&pts[(i + n - 1) % n], &pts[(i + 1) % n]);
        let at = px2(c.at);
        let tin = if c.in_ == [0, 0] {
            let src = curves::add(px2(prev.at()), px2(prev.handle_out()));
            curves::sub(at, src)
        } else {
            curves::mul(px2(c.in_), -1.0)
        };
        let tout = if c.out == [0, 0] {
            let dst = curves::add(px2(next.at()), px2(next.handle_in()));
            curves::sub(dst, at)
        } else {
            px2(c.out)
        };
        *p = Point::Curve(Curve {
            smooth: angle(tin, tout) <= deg,
            ..c
        });
    }
    ring
}

/// A ring's drawing ([`Ring::pieces`]) as segments, for [`distance`].
#[must_use]
pub fn draw(ring: &Ring) -> Vec<Seg> {
    ring.pieces()
        .iter()
        .map(|p| match *p {
            Drawn::Line { a, b, .. } => Seg::Line { from: a, to: b },
            Drawn::Cubic { p, .. } | Drawn::Corner { p, .. } => Seg::Cubic {
                from: p[0],
                c1: p[1],
                c2: p[2],
                to: p[3],
            },
        })
        .collect()
}

#[cfg(test)]
mod tests;
