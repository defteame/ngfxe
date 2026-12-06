// SPDX-License-Identifier: MPL-2.0

//! An outline (`ngfxe.skin/5`): one closed ring of points in a view's picture pixels, x to the right and y down, as
//! SVG, fonts and drawing programs store curves (`docs/formats/skin.md`, Outlines). Keys, caps, a cap's hole, lights,
//! moves and the cutout's holes each have one.
//!
//! | Written | The point is |
//! |---|---|
//! | `[x, y]` | a corner ([`Point::Corner`]) |
//! | `[x, y, r]` | a corner rounded to radius `r`, more than 0 ([`Point::Rounded`]); both of its sides straight |
//! | `{"at": [x, y], "in": [dx, dy], "out": [dx, dy], "smooth": true}` | a curve point ([`Point::Curve`]): `in` and `out` are handles, offsets from `at`, each optional; `smooth` asks an editor to keep them in line and never changes the drawing |
//!
//! A ring is 3 to 256 points ([`MIN_POINTS`], [`MAX_POINTS`]), in order round the shape, either way round, from any
//! point; the last joins the first. A side is a cubic Bézier when the point it leaves has `out` or the point it reaches
//! has `in`, and a straight line otherwise.
//!
//! Numbers are whole hundredths of a pixel ([`Hundredths`]), under 65,536 px in size ([`LIMIT`]): a number read is
//! rounded to hundredths as it is read ([`hundredths`]), so an outline holds no finer number and two readers hold the
//! same ones. Handles and a rounded corner's position may lie off the picture, so numbers may be negative.
//!
//! Two spellings, one point. A handle of `[0, 0]` is no handle, and a curve point with no handle is a corner, its
//! `smooth` dropped; a radius that rounds to 0 is no rounding. A reader ([`Ring::read`]) takes either
//! spelling the same way, and a writer ([`Ring::text`], [`Point::text`], [`Ring::to_value`]) writes the canonical one:
//! a handle of `[0, 0]` left out, a point of no handle written `[x, y]` without `smooth`, `smooth` written only when
//! true, each number in its shortest form (`436`, `436.5`, `-2.25`; never `436.0` or `-0`), the fields in the order
//! `at`, `in`, `out`, `smooth`.
//!
//! Drawing ([`Ring::pieces`]). A point has a position P, an in-handle H⁻ and an out-handle H⁺ (`[0, 0]` where
//! absent; a corner and a rounded corner have none).
//! 1. A side from point A to the next point B (the last point's side going to the first) is the cubic Bézier A,
//!    A + H⁺(A), B + H⁻(B), B when A has `out` or B has `in`; otherwise the straight line from A to B, shortened at a
//!    rounded end as rule 2 says. A straight piece shorter than [`MIN_LENGTH`] (10⁻⁶ px) is left out.
//! 2. A rounded corner P of radius r, u the unit direction from the point before P to P and v from P to the point after
//!    it: it reaches t = r·|u × v| / (1 + u·v) along each side, its handles are h = (4/3)·r·√((1 − u·v)/2) /
//!    (1 + √((1 + u·v)/2)) long, and it is the one cubic from P − t·u through P − (t − h)·u and P + (t − h)·v to
//!    P + t·v ([`Rounding`]). The side arriving at P ends at P − t·u, and the side leaving it starts at P + t·v.
//!
//! These are the only constructions: lines and cubics, worked with +, −, ×, ÷ and √ alone (a length is √(x·x + y·y),
//! never `hypot`, and nothing is fused into a multiply-add), in hundredths, where every position and handle tip is a
//! whole number, and divided into pixels last. So every build of this module, and the editor's port that follows the
//! same steps in the same order, draws the same numbers. A ring that is not valid is drawn too, as an editor shows it
//! while it is dragged: a rounded corner beside a curve or whose sides do not turn is drawn as a corner.
//!
//! The chord ring ([`Ring::chords`]): each cubic cut into n chords of equal parameter steps, n =
//! ⌈√(6·max(|P₀ − 2P₁ + P₂|, |P₁ − 2P₂ + P₃|) / (8 · 1/16))⌉ from 1 to [`MAX_CHORDS`] (so no chord strays more than
//! [`TOLERANCE`], a sixteenth of a pixel, from its curve: Wang's bound), each straight piece one chord,
//! chords shorter than [`MIN_LENGTH`] dropped. The face carries it, with the drawing's SVG path data ([`Ring::d`],
//! `M L C Z`), so that the page parses no outline; the page's hit test is the even-odd rule over it
//! ([`chords_contain`]). `d`'s numbers are in thousandths of a pixel, each rounded as hundredths are (halves away
//! from zero, sign(x)·⌊|x|·1000 + 0.5⌋) and written in its shortest form, so the editor's port writes the same text; a
//! point of it moves at most 0.0005 px.
//!
//! Validity ([`Ring::fault`]). A ring is valid when all of these hold:
//! 1. It has 3 to 256 points.
//! 2. Two points in a row differ, in hundredths.
//! 3. A rounded corner has both of its sides straight: the point before it has no `out`, and the point after it no
//!    `in`.
//! 4. A rounded corner turns: its two sides are not parallel, tested in whole hundredths, exactly.
//! 5. On each straight side, its two ends' reaches t add up to no more than the side's length plus [`MIN_LENGTH`].
//! 6. The chord ring is simple and encloses at least 1 px²: no two chords cross or touch, other than neighbours at
//!    their shared end. Where a ring both crosses itself and encloses too little (a bow-tie, whose lobes cancel in
//!    its area), the crossing is what [`Ring::fault`] says.
//!
//! This module decides, alike for every build (native and WASM run this same code), what a ring is, how it is read,
//! written and drawn, and whether it is valid; nothing about mirroring is stored in it. The editor's port
//! (`src/emulator/apps/ngfxe-app-ui/src/model/skin/ring.ts`) draws a ring while a person drags, following the steps
//! above in the same order, and never decides validity; the ring cases (`tests/ring_cases.rs`, written to
//! `ngfxe-core`'s `generated/ring-cases.json` by `cargo xtask gen ts`) hold its control points and chord rings to these
//! within 10⁻⁹ px and its path data to this text, so a change to a step here is a change there.

use std::fmt::Write as _;

use serde_json::{Map, Value};

use crate::geom::{norm as len, ring_contains, sub};

/// A number of an outline: whole hundredths of a picture pixel (`436.5` px is `43650`).
pub type Hundredths = i32;

/// A position or a handle, `[x, y]`, in hundredths.
pub type Xy = [Hundredths; 2];

/// The size every number of an outline stays under, in hundredths: 65,536 px (`|n| < LIMIT`).
pub const LIMIT: Hundredths = 65_536 * 100;

/// The fewest points a ring has.
pub const MIN_POINTS: usize = 3;

/// The most points a ring has.
pub const MAX_POINTS: usize = 256;

/// The JSON fields of a curve point, in the order they are written.
pub const CURVE_FIELDS: [&str; 4] = ["at", "in", "out", "smooth"];

/// A number in pixels rounded to whole hundredths: n = sign(x)·⌊|x|·100 + 0.5⌋, halves away from zero. `None` when it
/// is not finite or is not under 65,536 px in size once rounded ([`LIMIT`]).
#[must_use]
pub fn hundredths(x: f64) -> Option<Hundredths> {
    if !x.is_finite() {
        return None;
    }
    let n = (x.abs() * 100.0 + 0.5).floor();
    if n >= f64::from(LIMIT) {
        return None;
    }
    // in range: 0 to LIMIT − 1, a whole number
    let n = n as Hundredths;
    Some(if x < 0.0 { -n } else { n })
}

/// A number of hundredths in pixels (`43650` is `436.5`).
#[must_use]
pub fn px(n: Hundredths) -> f64 {
    f64::from(n) / 100.0
}

/// A position or handle in pixels.
#[must_use]
pub fn px2(p: Xy) -> [f64; 2] {
    [px(p[0]), px(p[1])]
}

/// One point of a ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Point {
    /// A corner, `[x, y]`: where two sides meet at an angle, or where a side leaves or reaches a curve with no handle of
    /// this point's.
    Corner(Xy),
    /// A corner rounded to radius `r` (more than 0), `[x, y, r]`: drawn as one circular cubic between its two straight
    /// sides, at `at` where they would meet.
    Rounded {
        /// Where its two sides would meet unrounded.
        at: Xy,
        /// The radius, more than 0.
        r: Hundredths,
    },
    /// A curve point, `{"at", "in"?, "out"?, "smooth"?}`.
    Curve(Curve),
}

/// A curve point: its position and its two handles, offsets from it ([`Point::Curve`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Curve {
    /// Its position.
    pub at: Xy,
    /// The handle of the side that arrives at it (the JSON's `in`), an offset from `at`; `[0, 0]` is none.
    pub in_: Xy,
    /// The handle of the side that leaves it (`out`), an offset from `at`; `[0, 0]` is none.
    pub out: Xy,
    /// An editor keeps its two handles in line as one is dragged. It never changes the drawing.
    pub smooth: bool,
}

/// No handle.
const NONE: Xy = [0, 0];

impl Point {
    /// A corner.
    #[must_use]
    pub fn corner(at: Xy) -> Point {
        Point::Corner(at)
    }

    /// A corner rounded to `r`; a radius of 0 or less is no rounding, a corner.
    #[must_use]
    pub fn rounded(at: Xy, r: Hundredths) -> Point {
        if r > 0 {
            Point::Rounded { at, r }
        } else {
            Point::Corner(at)
        }
    }

    /// A curve point with its handles (offsets from `at`, `[0, 0]` none); one of no handle is a corner.
    #[must_use]
    pub fn curve(at: Xy, in_: Xy, out: Xy, smooth: bool) -> Point {
        Point::Curve(Curve { at, in_, out, smooth }).canonical()
    }

    /// The same point in its one canonical form: a curve point of no handle a corner, a rounding of 0 or less none.
    #[must_use]
    pub fn canonical(self) -> Point {
        match self {
            Point::Curve(c) if c.in_ == NONE && c.out == NONE => Point::Corner(c.at),
            Point::Rounded { at, r } if r <= 0 => Point::Corner(at),
            p => p,
        }
    }

    /// Its position (`at`, or the first two numbers).
    #[must_use]
    pub fn at(&self) -> Xy {
        match self {
            Point::Corner(at) | Point::Rounded { at, .. } | Point::Curve(Curve { at, .. }) => *at,
        }
    }

    /// The same point at another position, its handles and radius kept.
    #[must_use]
    pub fn with_at(self, at: Xy) -> Point {
        match self {
            Point::Corner(_) => Point::Corner(at),
            Point::Rounded { r, .. } => Point::Rounded { at, r },
            Point::Curve(c) => Point::Curve(Curve { at, ..c }),
        }
    }

    /// Its radius: more than 0 for a rounded corner, 0 for any other point.
    #[must_use]
    pub fn r(&self) -> Hundredths {
        match self {
            Point::Rounded { r, .. } => *r,
            _ => 0,
        }
    }

    /// Its in-handle (H⁻), an offset from its position: `[0, 0]` where it has none (a corner, a rounded corner).
    #[must_use]
    pub fn handle_in(&self) -> Xy {
        match self {
            Point::Curve(c) => c.in_,
            _ => NONE,
        }
    }

    /// Its out-handle (H⁺), an offset from its position: `[0, 0]` where it has none.
    #[must_use]
    pub fn handle_out(&self) -> Xy {
        match self {
            Point::Curve(c) => c.out,
            _ => NONE,
        }
    }

    /// Whether it has an in-handle: the side arriving at it is a curve.
    #[must_use]
    pub fn has_in(&self) -> bool {
        self.handle_in() != NONE
    }

    /// Whether it has an out-handle: the side leaving it is a curve.
    #[must_use]
    pub fn has_out(&self) -> bool {
        self.handle_out() != NONE
    }

    /// Whether it asks an editor to keep its handles in line (a curve point of at least one handle, `smooth: true`).
    #[must_use]
    pub fn smooth(&self) -> bool {
        matches!(self.canonical(), Point::Curve(Curve { smooth: true, .. }))
    }

    /// The point's canonical JSON value.
    #[must_use]
    pub fn to_value(&self) -> Value {
        match self.canonical() {
            Point::Corner(at) => xy_value(at),
            Point::Rounded { at, r } => Value::Array(vec![number(at[0]), number(at[1]), number(r)]),
            Point::Curve(c) => {
                let mut o = Map::new();
                o.insert("at".to_owned(), xy_value(c.at));
                if c.in_ != NONE {
                    o.insert("in".to_owned(), xy_value(c.in_));
                }
                if c.out != NONE {
                    o.insert("out".to_owned(), xy_value(c.out));
                }
                if c.smooth {
                    o.insert("smooth".to_owned(), Value::Bool(true));
                }
                Value::Object(o)
            }
        }
    }

    /// The point's canonical text on one line: `[227.05, 490.25, 4.09]`,
    /// `{"at": [249.43, 496.05], "in": [-2.31, 0.99], "out": [5.12, -2.2], "smooth": true}`. A manifest's canonical
    /// text writes an outline's points one a line, each this.
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    /// [`Point::text`] written onto `out`.
    pub fn write(&self, out: &mut String) {
        match self.canonical() {
            Point::Corner(at) => write_xy(out, at),
            Point::Rounded { at, r } => {
                out.push('[');
                decimal(out, at[0]);
                out.push_str(", ");
                decimal(out, at[1]);
                out.push_str(", ");
                decimal(out, r);
                out.push(']');
            }
            Point::Curve(c) => {
                out.push_str("{\"at\": ");
                write_xy(out, c.at);
                if c.in_ != NONE {
                    out.push_str(", \"in\": ");
                    write_xy(out, c.in_);
                }
                if c.out != NONE {
                    out.push_str(", \"out\": ");
                    write_xy(out, c.out);
                }
                if c.smooth {
                    out.push_str(", \"smooth\": true");
                }
                out.push('}');
            }
        }
    }
}

/// One closed outline: its points in order, the last joined to the first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ring {
    /// The points, in order round the shape.
    pub points: Vec<Point>,
}

impl Ring {
    /// A ring of these points.
    #[must_use]
    pub fn new(points: Vec<Point>) -> Ring {
        Ring { points }
    }

    /// Its points.
    #[must_use]
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// How many points it has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Whether it has no point.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The point after the `i`th, round the ring (the first after the last).
    #[must_use]
    pub fn next(&self, i: usize) -> usize {
        if i + 1 >= self.points.len() { 0 } else { i + 1 }
    }

    /// The point before the `i`th, round the ring (the last before the first).
    #[must_use]
    pub fn prev(&self, i: usize) -> usize {
        if i == 0 {
            self.points.len().saturating_sub(1)
        } else {
            i - 1
        }
    }

    /// The same ring with each point in its canonical form ([`Point::canonical`]).
    #[must_use]
    pub fn canonical(&self) -> Ring {
        Ring::new(self.points.iter().map(|p| p.canonical()).collect())
    }

    /// An outline read off its JSON value: a list of 3 to 256 points, each in either spelling, each number rounded to
    /// hundredths. What the JSON schema holds an outline to is refused here; whether the ring is valid
    /// (its points apart, its roundings fitting, its chords not crossing) is the check's.
    ///
    /// # Errors
    /// What is wrong, in words that follow where the outline is (`looks[0].views[0].keys[2].outline: [4] is a string,
    /// not a point …`): not a list, fewer than 3 or more than 256 points, a point that is none of the three, a number
    /// out of range, a radius not more than 0, an unknown field of a curve point.
    pub fn read(v: &Value) -> Result<Ring, String> {
        let Value::Array(items) = v else {
            return Err(format!("an outline is a list of points, not {}", kind_of(v)));
        };
        if !(MIN_POINTS..=MAX_POINTS).contains(&items.len()) {
            return Err(format!(
                "an outline of {} point{}: it has {MIN_POINTS} to {MAX_POINTS}",
                items.len(),
                if items.len() == 1 { "" } else { "s" }
            ));
        }
        let points = items
            .iter()
            .enumerate()
            .map(|(i, p)| read_point(&format!("[{i}]"), p))
            .collect::<Result<_, _>>()?;
        Ok(Ring { points })
    }

    /// The ring's canonical JSON value.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::Array(self.points.iter().map(Point::to_value).collect())
    }

    /// The ring's canonical text on one line: `[[376, 32], [446, 40], [452, 54, 6]]`. (A manifest's canonical text
    /// writes an outline's points one a line instead: [`Point::text`].)
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = String::from("[");
        for (i, p) in self.points.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            p.write(&mut out);
        }
        out.push(']');
        out
    }
}

/// How far a chord may stray from its cubic, picture pixels: a sixteenth of a pixel (module docs, Drawing).
pub const TOLERANCE: f64 = 1.0 / 16.0;

/// The most chords one cubic is cut into.
pub const MAX_CHORDS: u32 = 256;

/// The shortest straight piece drawn and the shortest chord kept, picture pixels; also the slack a rounding's fit is
/// allowed (module docs, Validity).
pub const MIN_LENGTH: f64 = 1e-6;

/// [`MIN_LENGTH`] in hundredths, the unit the drawing is worked in.
const MIN_LENGTH_H: f64 = 1e-4;

/// A rounded corner as drawn (module docs, Drawing, rule 2): its reach, its handles' length, its sides' directions
/// and its cubic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rounding {
    /// How far the rounding reaches along each of its sides from the point, t = r·|u × v| / (1 + u·v).
    pub t: f64,
    /// Its handles' length, h = (4/3)·r·√((1 − u·v)/2) / (1 + √((1 + u·v)/2)).
    pub h: f64,
    /// The unit direction of the side arriving at the point, from the point before it.
    pub u: [f64; 2],
    /// The unit direction of the side leaving it, to the point after it.
    pub v: [f64; 2],
    /// Its cubic: from P − t·u through P − (t − h)·u and P + (t − h)·v to P + t·v.
    pub cubic: [[f64; 2]; 4],
}

impl Rounding {
    /// The same, its lengths and points divided by `k` (hundredths to pixels).
    fn scaled(self, k: f64) -> Rounding {
        Rounding {
            t: self.t / k,
            h: self.h / k,
            cubic: self.cubic.map(|p| div(p, k)),
            ..self
        }
    }
}

/// One piece of a ring's drawing (module docs, Drawing), in picture pixels: a straight line or a cubic Bézier, each
/// naming the point or side it draws. The pieces run from point 0 round the ring: a rounded point's corner, then the
/// side that leaves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    /// The straight piece of the side leaving point `side`, from `a` to `b`: the whole side, or what is left of it
    /// between its ends' roundings (a piece shorter than [`MIN_LENGTH`] is not drawn).
    Line {
        /// The point whose side it is (the side from it to the next point).
        side: usize,
        /// Where it starts.
        a: [f64; 2],
        /// Where it ends.
        b: [f64; 2],
    },
    /// The curved side leaving point `side`: A, A + H⁺(A), B + H⁻(B), B.
    Cubic {
        /// The point whose side it is.
        side: usize,
        /// Its four control points.
        p: [[f64; 2]; 4],
    },
    /// The rounding of the rounded corner `point` ([`Rounding::cubic`]).
    Corner {
        /// The rounded point.
        point: usize,
        /// Its four control points.
        p: [[f64; 2]; 4],
    },
}

impl Piece {
    /// Where it starts.
    #[must_use]
    pub fn start(&self) -> [f64; 2] {
        match self {
            Piece::Line { a, .. } => *a,
            Piece::Cubic { p, .. } | Piece::Corner { p, .. } => p[0],
        }
    }

    /// Where it ends.
    #[must_use]
    pub fn end(&self) -> [f64; 2] {
        match self {
            Piece::Line { b, .. } => *b,
            Piece::Cubic { p, .. } | Piece::Corner { p, .. } => p[3],
        }
    }

    /// Its control points when it is a cubic.
    #[must_use]
    pub fn cubic(&self) -> Option<[[f64; 2]; 4]> {
        match self {
            Piece::Line { .. } => None,
            Piece::Cubic { p, .. } | Piece::Corner { p, .. } => Some(*p),
        }
    }

    /// The same piece, its points divided by `k` (hundredths to pixels).
    fn scaled(self, k: f64) -> Piece {
        match self {
            Piece::Line { side, a, b } => Piece::Line {
                side,
                a: div(a, k),
                b: div(b, k),
            },
            Piece::Cubic { side, p } => Piece::Cubic {
                side,
                p: p.map(|q| div(q, k)),
            },
            Piece::Corner { point, p } => Piece::Corner {
                point,
                p: p.map(|q| div(q, k)),
            },
        }
    }
}

impl Ring {
    /// Point `i`'s rounding as drawn, in picture pixels: `None` unless it is a rounded corner whose sides are both
    /// straight and turn (Validity, rules 3 and 4), with a finite reach. A rounded corner that is not drawn rounded is
    /// drawn as a corner.
    #[must_use]
    pub fn rounding(&self, i: usize) -> Option<Rounding> {
        self.rounding_h(i).map(|r| r.scaled(100.0))
    }

    /// [`Ring::rounding`] in hundredths.
    fn rounding_h(&self, i: usize) -> Option<Rounding> {
        let Some(Point::Rounded { at, r }) = self.points.get(i).copied() else {
            return None;
        };
        let (before, after) = (self.points.get(self.prev(i))?, self.points.get(self.next(i))?);
        if before.has_out() || after.has_in() || !turns(before.at(), at, after.at()) {
            return None;
        }
        let p = h2(at);
        let u = unit(sub(p, h2(before.at())));
        let v = unit(sub(h2(after.at()), p));
        let c = u[0] * v[0] + u[1] * v[1];
        let s = (u[0] * v[1] - u[1] * v[0]).abs();
        let r = f64::from(r);
        let t = r * s / (1.0 + c);
        let h = 4.0 / 3.0 * r * ((1.0 - c) / 2.0).sqrt() / (1.0 + ((1.0 + c) / 2.0).sqrt());
        if !t.is_finite() || !h.is_finite() {
            return None;
        }
        let k = t - h;
        Some(Rounding {
            t,
            h,
            u,
            v,
            cubic: [
                [p[0] - t * u[0], p[1] - t * u[1]],
                [p[0] - k * u[0], p[1] - k * u[1]],
                [p[0] + k * v[0], p[1] + k * v[1]],
                [p[0] + t * v[0], p[1] + t * v[1]],
            ],
        })
    }

    /// The drawing (module docs, Drawing): its pieces from point 0 round the ring, in picture pixels. Every ring is
    /// drawn, a valid one or not: a rounded corner beside a curve, or whose sides do not turn, is drawn as a corner, and
    /// roundings that do not fit their side are drawn as they reach.
    #[must_use]
    pub fn pieces(&self) -> Vec<Piece> {
        self.pieces_h().into_iter().map(|p| p.scaled(100.0)).collect()
    }

    /// [`Ring::pieces`] in hundredths: the drawing is worked in hundredths, where every position and handle tip is a
    /// whole number, so the chords of straight sides meet or miss exactly; it is divided into pixels last.
    fn pieces_h(&self) -> Vec<Piece> {
        let n = self.points.len();
        let rounds: Vec<Option<Rounding>> = (0..n).map(|i| self.rounding_h(i)).collect();
        let round = |i: usize| rounds.get(i).copied().flatten();
        let mut out = Vec::with_capacity(2 * n);
        for (i, a) in self.points.iter().enumerate() {
            if let Some(r) = round(i) {
                out.push(Piece::Corner { point: i, p: r.cubic });
            }
            let j = self.next(i);
            let Some(b) = self.points.get(j) else { continue };
            if a.has_out() || b.has_in() {
                let (pa, pb) = (a.at(), b.at());
                out.push(Piece::Cubic {
                    side: i,
                    p: [
                        h2(pa),
                        h2(plus(pa, a.handle_out())),
                        h2(plus(pb, b.handle_in())),
                        h2(pb),
                    ],
                });
            } else {
                let from = round(i).map_or_else(|| h2(a.at()), |r| r.cubic[3]);
                let to = round(j).map_or_else(|| h2(b.at()), |r| r.cubic[0]);
                if len(sub(to, from)) >= MIN_LENGTH_H {
                    out.push(Piece::Line {
                        side: i,
                        a: from,
                        b: to,
                    });
                }
            }
        }
        out
    }

    /// The drawing as SVG path data, `M L C Z` (module docs, Drawing): what the face carries for the page to draw. Its
    /// numbers are in thousandths of a pixel, each rounded by the rule numbers are rounded to hundredths by (halves
    /// away from zero) and written in its shortest form, so the editor's port writes the same text. Empty for a ring of
    /// no point.
    #[must_use]
    pub fn d(&self) -> String {
        let pieces = self.pieces();
        let start = match (pieces.first(), self.points.first()) {
            (Some(p), _) => p.start(),
            (None, Some(p)) => px2(p.at()),
            (None, None) => return String::new(),
        };
        let mut out = String::from("M ");
        write_milli(&mut out, start);
        let last = pieces.len().saturating_sub(1);
        for (k, piece) in pieces.iter().enumerate() {
            match piece {
                // the last piece, straight back to the start, is the `Z`
                Piece::Line { .. } if k == last => {}
                Piece::Line { b, .. } => {
                    out.push_str(" L ");
                    write_milli(&mut out, *b);
                }
                Piece::Cubic { p, .. } | Piece::Corner { p, .. } => {
                    out.push_str(" C ");
                    write_milli(&mut out, p[1]);
                    out.push(' ');
                    write_milli(&mut out, p[2]);
                    out.push(' ');
                    write_milli(&mut out, p[3]);
                }
            }
        }
        out.push_str(" Z");
        out
    }

    /// The chord ring (module docs, Drawing): the drawing cut into chords, its points in order from the start of the
    /// first piece, the last joined to the first (not repeated), in picture pixels. Validity is decided on it, and the
    /// face carries it for the page's hit test ([`chords_contain`]).
    #[must_use]
    pub fn chords(&self) -> Vec<[f64; 2]> {
        self.chords_h().into_iter().map(|p| div(p, 100.0)).collect()
    }

    /// [`Ring::chords`] in hundredths.
    fn chords_h(&self) -> Vec<[f64; 2]> {
        let pieces = self.pieces_h();
        let mut out: Vec<[f64; 2]> = Vec::new();
        let Some(first) = pieces.first() else {
            return self.points.first().map(|p| vec![h2(p.at())]).unwrap_or_default();
        };
        let mut push = |q: [f64; 2]| {
            if out.last().is_none_or(|l| len(sub(q, *l)) >= MIN_LENGTH_H) {
                out.push(q);
            }
        };
        push(first.start());
        for piece in &pieces {
            match piece {
                Piece::Line { b, .. } => push(*b),
                Piece::Cubic { p, .. } | Piece::Corner { p, .. } => {
                    let n = chord_count(p);
                    for i in 1..=n {
                        push(cubic_at(p, f64::from(i) / f64::from(n)));
                    }
                }
            }
        }
        while out.len() > 1
            && out
                .first()
                .zip(out.last())
                .is_some_and(|(f, l)| len(sub(*l, *f)) < MIN_LENGTH_H)
        {
            out.pop();
        }
        out
    }

    /// Whether a point of the picture (fractional: a window pixel's centre mapped into the picture) lies inside: the
    /// even-odd rule over the chord ring ([`chords_contain`]).
    #[must_use]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        chords_contain(&self.chords(), x, y)
    }

    /// The chord ring's extent, `[left, top, right, bottom]` in picture pixels; `None` for a ring of no point.
    #[must_use]
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let c = self.chords();
        let first = c.first()?;
        Some(c.iter().fold([first[0], first[1], first[0], first[1]], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        }))
    }

    /// What makes the ring not valid (module docs, Validity), the first rule broken; `None` when it is valid.
    /// Points are named by their place in the ring (`[4]`), as [`Ring::read`]'s words name them. This is the one test
    /// of validity: the format's check calls it, and the editor's port has none.
    #[must_use]
    pub fn fault(&self) -> Option<String> {
        let n = self.points.len();
        // 1: 3 to 256 points
        if !(MIN_POINTS..=MAX_POINTS).contains(&n) {
            return Some(format!(
                "an outline of {n} point{}: it has {MIN_POINTS} to {MAX_POINTS}",
                if n == 1 { "" } else { "s" }
            ));
        }
        // 2: two in a row differ
        for (i, a) in self.points.iter().enumerate() {
            let j = self.next(i);
            if self.points.get(j).is_some_and(|b| b.at() == a.at()) {
                return Some(format!(
                    "[{i}] and [{j}] are one point, {}: two points in a row differ",
                    place(h2(a.at()))
                ));
            }
        }
        // 3, 4: a rounded corner's sides are straight, and turn
        for (i, p) in self.points.iter().enumerate() {
            let Point::Rounded { at, .. } = *p else { continue };
            let (h, j) = (self.prev(i), self.next(i));
            let (before, after) = (self.points.get(h)?, self.points.get(j)?);
            if before.has_out() {
                return Some(format!(
                    "[{i}] is a rounded corner beside a curve ([{h}] before it has `out`): both of its sides are straight"
                ));
            }
            if after.has_in() {
                return Some(format!(
                    "[{i}] is a rounded corner beside a curve ([{j}] after it has `in`): both of its sides are straight"
                ));
            }
            if !turns(before.at(), at, after.at()) {
                return Some(format!(
                    "[{i}] is a rounded corner whose two sides are parallel: a rounded corner turns"
                ));
            }
        }
        // 5: the roundings at a straight side's ends fit on it (a reach that is not finite fits nowhere)
        let reach = |i: usize| match self.points.get(i) {
            Some(Point::Rounded { .. }) => self.rounding_h(i).map_or(f64::INFINITY, |r| r.t),
            _ => 0.0,
        };
        for (i, a) in self.points.iter().enumerate() {
            let j = self.next(i);
            let Some(b) = self.points.get(j) else { continue };
            let (ta, tb) = (reach(i), reach(j));
            if a.has_out() || b.has_in() || (ta == 0.0 && tb == 0.0) {
                continue;
            }
            let side = len(sub(h2(b.at()), h2(a.at())));
            if ta + tb > side + MIN_LENGTH_H {
                let whose = match (ta > 0.0, tb > 0.0) {
                    (true, true) => format!("the roundings at [{i}] and [{j}] do not fit on the side between them"),
                    (true, false) => format!("the rounding at [{i}] does not fit on its side to [{j}]"),
                    _ => format!("the rounding at [{j}] does not fit on its side from [{i}]"),
                };
                return Some(format!(
                    "{whose}: they reach {:.2} px along a side {:.2} px long",
                    (ta + tb) / 100.0,
                    side / 100.0
                ));
            }
        }
        // 6: the chord ring is simple and encloses at least 1 px²
        chords_fault(&self.chords_h())
    }
}

/// Whether a point lies inside a chord ring (a ring's [`Ring::chords`], as the face carries it): the even-odd rule,
/// the last point joined to the first.
#[must_use]
pub fn chords_contain(chords: &[[f64; 2]], x: f64, y: f64) -> bool {
    ring_contains(chords, x, y)
}

/// A cubic Bézier's point at `t` (0 to 1): its Bernstein form, (1 − t)³·P₀ + 3(1 − t)²t·P₁ + 3(1 − t)t²·P₂ + t³·P₃.
#[must_use]
pub fn cubic_at(p: &[[f64; 2]; 4], t: f64) -> [f64; 2] {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0],
        a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1],
    ]
}

/// How many chords a cubic in hundredths is cut into: n = ⌈√(6·max(|P₀ − 2P₁ + P₂|, |P₁ − 2P₂ + P₃|) / (8 · 1/16))⌉ of
/// its control points in pixels, from 1 to [`MAX_CHORDS`]; no chord then strays more than [`TOLERANCE`] from it.
fn chord_count(p: &[[f64; 2]; 4]) -> u32 {
    let m = bend(p[0], p[1], p[2]).max(bend(p[1], p[2], p[3])) / 100.0;
    let n = (6.0 * m / (8.0 * TOLERANCE)).sqrt().ceil();
    if n.is_nan() || n < 1.0 {
        1
    } else if n > f64::from(MAX_CHORDS) {
        MAX_CHORDS
    } else {
        // in range: 1 to MAX_CHORDS
        n as u32
    }
}

/// |a − 2b + c|.
fn bend(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    len([a[0] - 2.0 * b[0] + c[0], a[1] - 2.0 * b[1] + c[1]])
}

/// Whether the corner at `p` between the points `a` before it and `b` after it turns: its sides are not parallel,
/// tested in whole hundredths, exactly.
fn turns(a: Xy, p: Xy, b: Xy) -> bool {
    let (d1, d2) = (
        [i64::from(p[0]) - i64::from(a[0]), i64::from(p[1]) - i64::from(a[1])],
        [i64::from(b[0]) - i64::from(p[0]), i64::from(b[1]) - i64::from(p[1])],
    );
    d1[0] * d2[1] - d1[1] * d2[0] != 0
}

/// A position or handle in hundredths, as the drawing's number.
fn h2(p: Xy) -> [f64; 2] {
    [f64::from(p[0]), f64::from(p[1])]
}

/// A position plus a handle, in hundredths (exact: each is under 65,536 px).
fn plus(p: Xy, h: Xy) -> Xy {
    [p[0] + h[0], p[1] + h[1]]
}

fn div(a: [f64; 2], k: f64) -> [f64; 2] {
    [a[0] / k, a[1] / k]
}

fn unit(a: [f64; 2]) -> [f64; 2] {
    let l = len(a);
    [a[0] / l, a[1] / l]
}

/// A place in hundredths, in pixels for the words: `(12.50, 40.00)`.
fn place(p: [f64; 2]) -> String {
    format!("({:.2}, {:.2})", p[0] / 100.0, p[1] / 100.0)
}

fn orient(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Where the closed chords `a`–`b` and `c`–`d` meet, if they do: an end of one that touches the other, or where they
/// cross.
fn chords_meet(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<[f64; 2]> {
    let (d1, d2) = (orient(c, d, a), orient(c, d, b));
    let (d3, d4) = (orient(a, b, c), orient(a, b, d));
    let within = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        r[0] >= p[0].min(q[0]) && r[0] <= p[0].max(q[0]) && r[1] >= p[1].min(q[1]) && r[1] <= p[1].max(q[1])
    };
    if d1 == 0.0 && within(c, d, a) {
        Some(a)
    } else if d2 == 0.0 && within(c, d, b) {
        Some(b)
    } else if d3 == 0.0 && within(a, b, c) {
        Some(c)
    } else if d4 == 0.0 && within(a, b, d) {
        Some(d)
    } else if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0)) {
        let s = d1 / (d1 - d2);
        Some([a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s])
    } else {
        None
    }
}

/// What is wrong with a chord ring in hundredths (Validity, rule 6): two of its chords cross or touch other than
/// neighbours at their shared end, or, simple, it encloses less than 1 px². A crossing is reported first where both
/// hold: a ring that crosses itself (a bow-tie) may enclose nothing by the shoelace sum, its lobes cancelling, and its
/// crossing is the cause. The chords are sorted by their left ends and swept, so the test takes about linear time in
/// the ring's length.
fn chords_fault(p: &[[f64; 2]]) -> Option<String> {
    let n = p.len();
    let at = |i: usize| p.get(i % n).copied().unwrap_or([0.0, 0.0]);
    // twice the area, in hundredths² (each chord taken from the first point, for its precision)
    let o = at(0);
    let area2: f64 = (0..n).map(|i| orient(o, at(i), at(i + 1))).sum();
    let small = || {
        Some(format!(
            "it encloses {:.2} px², less than 1 px²",
            area2.abs() / 2.0 / 10_000.0
        ))
    };
    if n < 3 {
        return small();
    }
    let mut chords: Vec<(f64, f64, usize)> = (0..n)
        .map(|i| {
            let (a, b) = (at(i), at(i + 1));
            (a[0].min(b[0]), a[0].max(b[0]), i)
        })
        .collect();
    chords.sort_by(|x, y| x.0.total_cmp(&y.0));
    for (k, &(_, right, i)) in chords.iter().enumerate() {
        let (a, b) = (at(i), at(i + 1));
        for &(left, _, j) in chords.iter().skip(k + 1) {
            if left > right {
                break;
            }
            let (c, d) = (at(j), at(j + 1));
            // neighbours, joined at a point: a fault only where one folds back over the other
            let joined = if (i + 1) % n == j {
                Some((b, a, d))
            } else if (j + 1) % n == i {
                Some((a, b, c))
            } else {
                None
            };
            if let Some((o, x, y)) = joined {
                let dot = (x[0] - o[0]) * (y[0] - o[0]) + (x[1] - o[1]) * (y[1] - o[1]);
                if orient(o, x, y) == 0.0 && dot > 0.0 {
                    return Some(format!("it folds back on itself at {}", place(o)));
                }
                continue;
            }
            if let Some(m) = chords_meet(a, b, c, d) {
                return Some(format!("it crosses or touches itself at {}", place(m)));
            }
        }
    }
    if area2.abs() < 2.0 * 100.0 * 100.0 {
        return small();
    }
    None
}

/// A number of pixels in thousandths, rounded halves away from zero (sign(x)·⌊|x|·1000 + 0.5⌋), in its shortest form
/// (`436`, `436.5`, `-0.125`); a number that is not finite is written 0.
fn milli(out: &mut String, x: f64) {
    let q = if x.is_finite() {
        (x.abs() * 1000.0 + 0.5).floor()
    } else {
        0.0
    };
    // 0 or more and whole: a drawing's numbers are far under u64's
    let q = q as u64;
    if x < 0.0 && q != 0 {
        out.push('-');
    }
    let _ = write!(out, "{}", q / 1000);
    let f = q % 1000;
    if f != 0 {
        let digits = format!("{f:03}");
        let _ = write!(out, ".{}", digits.trim_end_matches('0'));
    }
}

fn write_milli(out: &mut String, p: [f64; 2]) {
    milli(out, p[0]);
    out.push(' ');
    milli(out, p[1]);
}

fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::String(_) => "a string",
        Value::Number(_) => "a number",
        Value::Bool(_) => "a boolean",
        Value::Null => "null",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// A number read and rounded to hundredths; `what` names it for the words (`[4][0]`, `[4].in[1]`).
fn read_number(at: &str, v: &Value) -> Result<Hundredths, String> {
    let Value::Number(n) = v else {
        return Err(format!("{at} is {}, not a number", kind_of(v)));
    };
    n.as_f64()
        .and_then(hundredths)
        .ok_or_else(|| format!("{at} = {n} is not under 65536 px in size"))
}

/// `[x, y]` read.
fn read_xy(at: &str, v: &Value, want: &str) -> Result<Xy, String> {
    let Value::Array(a) = v else {
        return Err(format!("{at} is {}, not {want}", kind_of(v)));
    };
    let [x, y] = a.as_slice() else {
        return Err(format!("{at} has {} numbers, not 2 ({want})", a.len()));
    };
    Ok([
        read_number(&format!("{at}[0]"), x)?,
        read_number(&format!("{at}[1]"), y)?,
    ])
}

const POINT_FORMS: &str =
    "[x, y], [x, y, r] or {\"at\": [x, y], \"in\": [dx, dy], \"out\": [dx, dy], \"smooth\": true}";

fn read_point(at: &str, v: &Value) -> Result<Point, String> {
    match v {
        Value::Array(a) => {
            let (x, y, r) = match a.as_slice() {
                [x, y] => (x, y, None),
                [x, y, r] => (x, y, Some(r)),
                _ => return Err(format!("{at} has {} numbers: a point is [x, y] or [x, y, r]", a.len())),
            };
            let p = [
                read_number(&format!("{at}[0]"), x)?,
                read_number(&format!("{at}[1]"), y)?,
            ];
            match r {
                None => Ok(Point::Corner(p)),
                Some(r) => {
                    let ra = format!("{at}[2]");
                    let Value::Number(n) = r else {
                        return Err(format!("{ra} is {}, not a radius", kind_of(r)));
                    };
                    if n.as_f64().is_none_or(|f| f <= 0.0) {
                        return Err(format!("{ra} = {n}: a radius is more than 0"));
                    }
                    Ok(Point::rounded(p, read_number(&ra, r)?))
                }
            }
        }
        Value::Object(o) => {
            if let Some(k) = o.keys().find(|k| !CURVE_FIELDS.contains(&k.as_str())) {
                // a field a later format adds, worded as every unknown field of a package is
                return Err(format!(
                    "made by a newer ngfxe: the field `{k}` is unknown in {at}, whose fields are {}",
                    CURVE_FIELDS.join(", ")
                ));
            }
            let Some(pos) = o.get("at") else {
                return Err(format!("{at} is a curve point with no `at`: {POINT_FORMS}"));
            };
            let pos = read_xy(&format!("{at}.at"), pos, "[x, y]")?;
            let handle = |key: &str| {
                o.get(key)
                    .map_or(Ok(NONE), |h| read_xy(&format!("{at}.{key}"), h, "[dx, dy]"))
            };
            let (in_, out) = (handle("in")?, handle("out")?);
            let smooth = match o.get("smooth") {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(s) => return Err(format!("{at}.smooth is {}, not a boolean", kind_of(s))),
            };
            Ok(Point::curve(pos, in_, out, smooth))
        }
        _ => Err(format!("{at} is {}, not a point: {POINT_FORMS}", kind_of(v))),
    }
}

/// A number of hundredths in its shortest decimal (`436`, `436.5`, `-2.25`).
pub(crate) fn decimal(out: &mut String, n: Hundredths) {
    if n < 0 {
        out.push('-');
    }
    let m = n.unsigned_abs();
    let _ = write!(out, "{}", m / 100);
    let f = m % 100;
    if f != 0 {
        if f.is_multiple_of(10) {
            let _ = write!(out, ".{}", f / 10);
        } else {
            let _ = write!(out, ".{f:02}");
        }
    }
}

fn write_xy(out: &mut String, p: Xy) {
    out.push('[');
    decimal(out, p[0]);
    out.push_str(", ");
    decimal(out, p[1]);
    out.push(']');
}

/// A number of hundredths as a JSON number: whole pixels an integer, others the nearest double to the decimal (whose
/// shortest form is that decimal).
fn number(n: Hundredths) -> Value {
    if n % 100 == 0 {
        Value::from(n / 100)
    } else {
        Value::from(px(n))
    }
}

fn xy_value(p: Xy) -> Value {
    Value::Array(vec![number(p[0]), number(p[1])])
}

#[cfg(test)]
mod fuzz;

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(text: &str) -> Result<Ring, String> {
        Ring::read(&serde_json::from_str::<Value>(text).unwrap())
    }

    #[test]
    fn the_three_points_read_and_write_back_in_their_canonical_text() {
        // the format's examples: a polygon, a tilted rounded key, an LED, an arched key, a cut cap's run
        for text in [
            "[[376, 32], [446, 40], [452, 54], [444, 65], [372, 54]]",
            "[[227.05, 490.25, 4.09], [230.59, 557.64, 3.91], [160.86, 547.84, 4.32], [156.49, 480.07, 3.75]]",
            "[[421, 552, 10], [441, 552, 10], [441, 572, 10], [421, 572, 10]]",
            "[{\"at\": [100, 40], \"out\": [26.67, -8]}, {\"at\": [180, 40], \"in\": [-26.67, -8]}, [180, 80, 6], \
             [100, 80, 6]]",
            "[{\"at\": [243.43, 499.87], \"out\": [1.69, -1.56]}, \
             {\"at\": [249.43, 496.05], \"in\": [-2.31, 0.99], \"out\": [5.12, -2.2], \"smooth\": true}, \
             {\"at\": [367.46, 500.96], \"in\": [-1.66, -1.58]}, [305.23, 560.68]]",
        ] {
            let r = ring(text).unwrap();
            assert_eq!(r.text(), text);
            // the JSON value is the same text's
            assert_eq!(
                serde_json::to_string(&r.to_value()).unwrap(),
                text.replace(", ", ",").replace(": ", ":")
            );
            assert_eq!(Ring::read(&r.to_value()).unwrap(), r);
        }
        let r = ring("[[227.05, 490.25, 4.09], [230.59, 557.64, 3.91], [160.86, 547.84, 4.32]]").unwrap();
        assert_eq!(
            r.points[0],
            Point::Rounded {
                at: [22705, 49025],
                r: 409
            }
        );
        let c = ring("[{\"at\": [243.43, 499.87], \"out\": [1.69, -1.56], \"smooth\": true}, [1, 2], [3, 4]]").unwrap();
        assert_eq!(
            c.points[0],
            Point::Curve(Curve {
                at: [24343, 49987],
                in_: [0, 0],
                out: [169, -156],
                smooth: true
            })
        );
        assert!(c.points[0].smooth() && c.points[0].has_out() && !c.points[0].has_in());
        assert_eq!(c.points[0].handle_out(), [169, -156]);
    }

    #[test]
    fn either_spelling_reads_the_same() {
        let canonical = ring("[[0, 0], [10, 0], [10, 10]]").unwrap();
        // a curve point of no handle, or of handles [0, 0], is a corner, its smooth dropped
        for text in [
            "[{\"at\": [0, 0]}, [10, 0], [10, 10]]",
            "[{\"at\": [0, 0], \"in\": [0, 0], \"out\": [0, 0], \"smooth\": true}, [10, 0], [10, 10]]",
            "[{\"at\": [0, 0], \"smooth\": false}, [10.0, 0.00], [10, 10.001]]",
            // a radius that rounds to 0 is no rounding
            "[[0, 0, 0.004], [10, 0], [10, 10]]",
        ] {
            let r = ring(text).unwrap();
            assert_eq!(r, canonical, "{text}");
            assert_eq!(r.text(), "[[0, 0], [10, 0], [10, 10]]");
        }
        // one handle [0, 0] is left out, the other kept
        let r = ring("[{\"at\": [0, 0], \"in\": [0, 0], \"out\": [1, 0]}, [10, 0], [10, 10]]").unwrap();
        assert_eq!(r.points[0].text(), "{\"at\": [0, 0], \"out\": [1, 0]}");
    }

    #[test]
    fn numbers_are_rounded_to_hundredths_halves_away_from_zero() {
        assert_eq!(hundredths(436.5), Some(43650));
        assert_eq!(hundredths(0.004), Some(0));
        assert_eq!(hundredths(0.125), Some(13));
        assert_eq!(hundredths(-0.125), Some(-13));
        assert_eq!(hundredths(-2.25), Some(-225));
        assert_eq!(hundredths(-0.0), Some(0));
        assert_eq!(hundredths(65_535.99), Some(6_553_599));
        assert_eq!(hundredths(-65_535.994), Some(-6_553_599));
        assert_eq!(hundredths(65_535.996), None);
        assert_eq!(hundredths(f64::NAN), None);
        assert_eq!(hundredths(f64::INFINITY), None);
        // every hundredth written reads back as itself
        for n in [-6_553_599, -100_001, -5, -1, 0, 1, 5, 10, 99, 101, 43_629, 6_553_599] {
            assert_eq!(hundredths(px(n)), Some(n));
            let mut s = String::new();
            decimal(&mut s, n);
            assert_eq!(hundredths(s.parse().unwrap()), Some(n), "{s}");
        }
        let mut s = String::new();
        for n in [0, 43_600, 43_650, 43_625, -225, -5, -100] {
            decimal(&mut s, n);
            s.push(' ');
        }
        assert_eq!(s, "0 436 436.5 436.25 -2.25 -0.05 -1 ");
        // a finer number read is rounded
        let r = ring("[[0.004, 0.005], [-1.006, 2], [3, 4, 0.015]]").unwrap();
        assert_eq!(r.text(), "[[0, 0.01], [-1.01, 2], [3, 4, 0.02]]");
    }

    #[test]
    fn what_an_outline_may_not_be_is_said() {
        let e = |t: &str| ring(t).unwrap_err();
        assert_eq!(e("{\"at\": [0, 0]}"), "an outline is a list of points, not an object");
        assert_eq!(e("[[0, 0], [1, 1]]"), "an outline of 2 points: it has 3 to 256");
        let many = format!("[{}]", vec!["[1, 1]"; MAX_POINTS + 1].join(", "));
        assert_eq!(e(&many), "an outline of 257 points: it has 3 to 256");
        assert!(ring(&format!("[{}]", vec!["[1, 1]"; MAX_POINTS].join(", "))).is_ok());
        assert_eq!(
            e("[[0, 0], [1, 1], \"x\"]"),
            format!("[2] is a string, not a point: {POINT_FORMS}")
        );
        assert_eq!(
            e("[[0, 0], [1, 1], [1, 2, 3, 4]]"),
            "[2] has 4 numbers: a point is [x, y] or [x, y, r]"
        );
        assert_eq!(e("[[0, 0], [1, \"1\"], [1, 2]]"), "[1][1] is a string, not a number");
        assert_eq!(
            e("[[0, 0], [70000, 1], [1, 2]]"),
            "[1][0] = 70000 is not under 65536 px in size"
        );
        assert_eq!(
            e("[[0, 0], [1, -65536], [1, 2]]"),
            "[1][1] = -65536 is not under 65536 px in size"
        );
        assert_eq!(e("[[0, 0], [1, 1, 0], [1, 2]]"), "[1][2] = 0: a radius is more than 0");
        assert_eq!(
            e("[[0, 0], [1, 1, -2], [1, 2]]"),
            "[1][2] = -2: a radius is more than 0"
        );
        assert_eq!(e("[[0, 0], [1, 1, true], [1, 2]]"), "[1][2] is a boolean, not a radius");
        assert_eq!(
            e("[[0, 0], {\"at\": [1, 1], \"bow\": 2}, [1, 2]]"),
            "made by a newer ngfxe: the field `bow` is unknown in [1], whose fields are at, in, out, smooth"
        );
        assert!(e("[[0, 0], {\"out\": [1, 1]}, [1, 2]]").starts_with("[1] is a curve point with no `at`"));
        assert_eq!(
            e("[[0, 0], {\"at\": [1, 1, 3]}, [1, 2]]"),
            "[1].at has 3 numbers, not 2 ([x, y])"
        );
        assert_eq!(
            e("[[0, 0], {\"at\": [1, 1], \"in\": 4}, [1, 2]]"),
            "[1].in is a number, not [dx, dy]"
        );
        assert_eq!(
            e("[[0, 0], {\"at\": [1, 1], \"out\": [1, null]}, [1, 2]]"),
            "[1].out[1] is null, not a number"
        );
        assert_eq!(
            e("[[0, 0], {\"at\": [1, 1], \"smooth\": 1}, [1, 2]]"),
            "[1].smooth is a number, not a boolean"
        );
    }

    #[test]
    fn a_points_parts_and_its_neighbours() {
        let r = Ring::new(vec![
            Point::corner([0, 0]),
            Point::rounded([1000, 0], 200),
            Point::curve([1000, 1000], [0, -300], [-300, 0], true),
            Point::rounded([0, 1000], 0),
        ]);
        assert_eq!(r.points[3], Point::Corner([0, 1000]));
        assert_eq!((r.points[1].r(), r.points[0].r()), (200, 0));
        assert_eq!(r.points[2].at(), [1000, 1000]);
        assert_eq!(r.points[2].handle_in(), [0, -300]);
        assert_eq!(r.points[1].handle_out(), [0, 0]);
        assert_eq!(r.points[2].with_at([5, 5]).handle_out(), [-300, 0]);
        assert_eq!(Point::curve([1, 1], [0, 0], [0, 0], true), Point::Corner([1, 1]));
        assert_eq!((r.next(3), r.next(0), r.prev(0), r.prev(2)), (0, 1, 3, 1));
        assert_eq!(px2([43_650, -225]), [436.5, -2.25]);
        // a point built off its canonical form writes its canonical text
        let odd = Point::Curve(Curve {
            at: [100, 200],
            smooth: true,
            ..Curve::default()
        });
        assert_eq!(odd.text(), "[1, 2]");
        assert!(!odd.smooth());
        assert_eq!(odd.canonical(), Point::Corner([100, 200]));
    }

    #[test]
    fn a_polygon_draws_its_sides_and_its_d_closes_with_z() {
        let r = ring("[[376, 32], [446, 40], [452, 54], [444, 65], [372, 54]]").unwrap();
        let pieces = r.pieces();
        assert_eq!(pieces.len(), 5);
        assert_eq!(
            pieces[0],
            Piece::Line {
                side: 0,
                a: [376.0, 32.0],
                b: [446.0, 40.0]
            }
        );
        assert_eq!(pieces[4].end(), [376.0, 32.0]);
        assert_eq!(r.d(), "M 376 32 L 446 40 L 452 54 L 444 65 L 372 54 Z");
        assert_eq!(
            r.chords(),
            vec![
                [376.0, 32.0],
                [446.0, 40.0],
                [452.0, 54.0],
                [444.0, 65.0],
                [372.0, 54.0]
            ]
        );
        assert_eq!(r.fault(), None);
        assert!(r.contains(410.0, 50.0) && !r.contains(370.0, 50.0) && !r.contains(450.0, 30.0));
        assert_eq!(r.bounds(), Some([372.0, 32.0, 452.0, 65.0]));
    }

    #[test]
    fn a_square_rounded_at_half_its_side_is_a_circle() {
        // rh-37's LED: four corners rounded at half the side, no straight piece left
        let r = ring("[[421, 552, 10], [441, 552, 10], [441, 572, 10], [421, 572, 10]]").unwrap();
        let pieces = r.pieces();
        assert_eq!(pieces.len(), 4);
        assert!(pieces.iter().all(|p| matches!(p, Piece::Corner { .. })));
        let k = r.rounding(0).unwrap();
        assert_eq!((k.t, k.u, k.v), (10.0, [0.0, -1.0], [1.0, 0.0]));
        assert!((k.h - 40.0 / 3.0 * libm::tan(std::f64::consts::FRAC_PI_8)).abs() < 1e-12);
        assert_eq!(
            r.d(),
            "M 421 562 C 421 556.477 425.477 552 431 552 C 436.523 552 441 556.477 441 562 \
             C 441 567.523 436.523 572 431 572 C 425.477 572 421 567.523 421 562 Z"
        );
        assert_eq!(r.fault(), None);
        // every chord point on the circle within the circular cubic's 0.027 % of r
        let c = r.chords();
        assert!(c.len() > 8, "{}", c.len());
        for p in &c {
            let d = len(sub(*p, [431.0, 562.0]));
            assert!((d - 10.0).abs() < 0.003, "{p:?} {d}");
        }
        assert!(r.contains(431.0, 562.0) && r.contains(422.0, 562.0) && !r.contains(422.0, 553.0));
        assert_eq!(r.bounds(), Some([421.0, 552.0, 441.0, 572.0]));
    }

    #[test]
    fn a_curved_side_and_rounded_corners_draw_as_the_format_says() {
        let r = ring(
            "[{\"at\": [100, 40], \"out\": [26.67, -8]}, {\"at\": [180, 40], \"in\": [-26.67, -8]}, [180, 80, 6], \
             [100, 80, 6]]",
        )
        .unwrap();
        assert_eq!(
            r.pieces()[0],
            Piece::Cubic {
                side: 0,
                p: [[100.0, 40.0], [126.67, 32.0], [153.33, 32.0], [180.0, 40.0]]
            }
        );
        assert_eq!(
            r.d(),
            "M 100 40 C 126.67 32 153.33 32 180 40 L 180 74 C 180 77.314 177.314 80 174 80 L 106 80 \
             C 102.686 80 100 77.314 100 74 Z"
        );
        assert_eq!(r.fault(), None);
        // the arch is above the chord: its middle, 6 px up, inside; the corner's cut outside
        assert!(r.contains(140.0, 35.0) && !r.contains(140.0, 33.0) && !r.contains(179.5, 79.5));
        // the arch's cubic is cut by its bend; the straight sides are one chord each
        let n = chord_count(&[
            [10000.0, 4000.0],
            [12667.0, 3200.0],
            [15333.0, 3200.0],
            [18000.0, 4000.0],
        ]);
        assert!(n > 1);
        assert_eq!(r.chords().first(), Some(&[100.0, 40.0]));
    }

    #[test]
    fn what_makes_a_ring_not_valid_is_said() {
        let f = |t: &str| ring(t).unwrap().fault().unwrap();
        // 1, for a ring built in code
        assert_eq!(
            Ring::new(vec![Point::corner([0, 0]), Point::corner([100, 0])])
                .fault()
                .unwrap(),
            "an outline of 2 points: it has 3 to 256"
        );
        // 2
        assert_eq!(
            f("[[0, 0], [0, 0], [10, 10]]"),
            "[0] and [1] are one point, (0.00, 0.00): two points in a row differ"
        );
        assert!(f("[[5, 5], [10, 0], [0, 10], [5, 5]]").starts_with("[3] and [0] are one point"));
        // 3
        assert_eq!(
            f("[{\"at\": [0, 0], \"out\": [5, 0]}, [10, 0, 2], [10, 10]]"),
            "[1] is a rounded corner beside a curve ([0] before it has `out`): both of its sides are straight"
        );
        assert!(f("[[0, 0], [10, 0, 2], {\"at\": [10, 10], \"in\": [0, -3]}]").contains("([2] after it has `in`)"));
        // 4: straight on, and straight back
        assert_eq!(
            f("[[0, 0], [10, 0, 2], [20, 0], [10, 10]]"),
            "[1] is a rounded corner whose two sides are parallel: a rounded corner turns"
        );
        assert!(f("[[0, 0], [10, 0, 2], [5, 0], [5, 5]]").contains("parallel"));
        // 5: the roundings must fit; equal fits (the circle above)
        assert_eq!(
            f("[[0, 0, 10], [15, 0, 10], [15, 30], [0, 30]]"),
            "the roundings at [0] and [1] do not fit on the side between them: they reach 20.00 px along a side 15.00 px long"
        );
        assert!(
            f("[[0, 0], [15, 0, 16], [15, 30], [0, 30]]")
                .starts_with("the rounding at [1] does not fit on its side from [0]")
        );
        assert!(
            f("[[0, 0, 16], [15, 0], [15, 30], [0, 30]]")
                .starts_with("the rounding at [0] does not fit on its side to [1]")
        );
        assert_eq!(
            ring("[[0, 0, 7.5], [15, 0, 7.5], [15, 30], [0, 30]]").unwrap().fault(),
            None
        );
        // 6
        assert_eq!(
            f("[[0, 0], [20, 20], [20, 0], [0, 10]]"),
            "it crosses or touches itself at (6.67, 6.67)"
        );
        // a bow-tie of equal lobes encloses nothing by the shoelace sum, but its crossing is what is said
        assert_eq!(
            f("[[0, 0], [10, 10], [10, 0], [0, 10]]"),
            "it crosses or touches itself at (5.00, 5.00)"
        );
        // and a bow-tie of tiny lobes, under 1 px² either way, likewise
        assert_eq!(
            f("[[0, 0], [0.5, 0.5], [0.5, 0], [0, 0.5]]"),
            "it crosses or touches itself at (0.25, 0.25)"
        );
        // a curved bow-tie: its sides cross where its two lobes meet
        assert!(
            f("[{\"at\": [0, 0], \"out\": [5, 0]}, {\"at\": [20, 20], \"in\": [0, -5]}, [20, 0], [0, 20]]")
                .starts_with("it crosses or touches itself at")
        );
        assert_eq!(
            f("[[0, 0], [20, 0], [20, 10], [10, 0], [0, 10]]"),
            "it crosses or touches itself at (10.00, 0.00)"
        );
        assert_eq!(f("[[0, 0], [1, 0], [0, 1]]"), "it encloses 0.50 px², less than 1 px²");
        assert_eq!(
            f("[[0, 0], [10, 0], [5, 0], [5, 5]]"),
            "it folds back on itself at (10.00, 0.00)"
        );
        // a ring that is not valid is still drawn: the rounded corner beside a curve as a corner
        let bad = ring("[{\"at\": [0, 0], \"out\": [5, 0]}, [10, 0, 2], [10, 10]]").unwrap();
        assert_eq!(bad.rounding(1), None);
        assert_eq!(
            bad.pieces()[1],
            Piece::Line {
                side: 1,
                a: [10.0, 0.0],
                b: [10.0, 10.0]
            }
        );
        assert_eq!(bad.d(), "M 0 0 C 5 0 10 0 10 0 L 10 10 Z");
    }

    #[test]
    fn d_writes_thousandths_halves_away_from_zero() {
        let mut s = String::new();
        for x in [
            0.0,
            -0.0,
            436.0,
            436.5,
            -0.125,
            0.0625,
            -0.0625,
            0.0004999,
            1.0005,
            2.25,
            f64::NAN,
        ] {
            milli(&mut s, x);
            s.push(' ');
        }
        assert_eq!(s, "0 0 436 436.5 -0.125 0.063 -0.063 0 1.001 2.25 0 ");
    }
}
