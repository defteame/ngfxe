// SPDX-License-Identifier: MPL-2.0

//! SVG's `transform` (SVG 2, Coordinate Systems, the `transform` property's list): `matrix`, `translate`, `scale`,
//! `rotate`, `skewX` and `skewY`, read into one affine map ([`Affine`]), composed down a drawing's elements, and applied
//! to a shape's pieces ([`Affine::seg`], [`Affine::shape`]): lines, quadratics and cubics by their points, so they stay
//! exact; an elliptical arc to the arc of the image ellipse. Trigonometry is `libm`'s, so every build maps alike, and a
//! turn by a whole number of quarter turns is exact.

use crate::convert::{Seg, Shape, Xy};

/// An affine map of the plane, SVG's `matrix(a b c d e f)`: x′ = a·x + c·y + e, y′ = b·x + d·y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Affine(pub(crate) [f64; 6]);

impl Affine {
    /// The map that moves nothing.
    pub(crate) const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// This map after `inner`: `inner` applied first (an element's own transform inside its parent's).
    pub(crate) fn then_inner(self, inner: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = inner.0;
        Affine([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }

    /// A point mapped.
    pub(crate) fn apply(self, p: Xy) -> Xy {
        let [a, b, c, d, e, f] = self.0;
        [a * p[0] + c * p[1] + e, b * p[0] + d * p[1] + f]
    }

    /// Its determinant: negative where it mirrors.
    fn det(self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        a * d - b * c
    }

    /// Whether it keeps the axes: a scale (of either sign along either axis) and a move.
    fn axis_aligned(self) -> bool {
        self.0[1] == 0.0 && self.0[2] == 0.0
    }

    /// Its scale where it is a similarity (a turn, a mirror, one scale and a move), `None` for any other map.
    pub(crate) fn similarity(self) -> Option<f64> {
        let [a, b, c, d, ..] = self.0;
        let tol = 1e-12 * (a.abs() + b.abs() + c.abs() + d.abs());
        let turn = (a - d).abs() <= tol && (b + c).abs() <= tol;
        let mirror = (a + d).abs() <= tol && (b - c).abs() <= tol;
        let s = (a * a + b * b).sqrt();
        ((turn || mirror) && s > 0.0).then_some(s)
    }

    /// A piece of a shape mapped: its points; an arc's radii and turn those of the image ellipse, its sweep the other
    /// way where the map mirrors.
    pub(crate) fn seg(self, s: Seg) -> Seg {
        let m = |p: Xy| self.apply(p);
        match s {
            Seg::Line { from, to } => Seg::Line {
                from: m(from),
                to: m(to),
            },
            Seg::Quad { from, c, to } => Seg::Quad {
                from: m(from),
                c: m(c),
                to: m(to),
            },
            Seg::Cubic { from, c1, c2, to } => Seg::Cubic {
                from: m(from),
                c1: m(c1),
                c2: m(c2),
                to: m(to),
            },
            Seg::Arc {
                from,
                r,
                rot,
                large,
                sweep,
                to,
            } => {
                let (r, rot) = self.ellipse(r, rot);
                Seg::Arc {
                    from: m(from),
                    r,
                    rot,
                    large,
                    sweep: sweep != (self.det() < 0.0),
                    to: m(to),
                }
            }
        }
    }

    /// The image of an ellipse of radii `r` whose x axis is turned by `rot` degrees: its radii and turn, from the
    /// singular values of the map's linear part times the ellipse's (a 2 × 2 SVD in closed form). Under a similarity
    /// the radii are scaled exactly, so a circle stays one.
    fn ellipse(self, r: Xy, rot: f64) -> (Xy, f64) {
        let [a, b, c, d, ..] = self.0;
        let (cs, sn) = cos_sin(rot);
        let (rx, ry) = (r[0].abs(), r[1].abs());
        let n11 = (a * cs + c * sn) * rx;
        let n21 = (b * cs + d * sn) * rx;
        let n12 = (c * cs - a * sn) * ry;
        let n22 = (d * cs - b * sn) * ry;
        let (e, f, g, h) = (
            (n11 + n22) / 2.0,
            (n11 - n22) / 2.0,
            (n21 + n12) / 2.0,
            (n21 - n12) / 2.0,
        );
        let q = (e * e + h * h).sqrt();
        let w = (f * f + g * g).sqrt();
        let turn = (libm::atan2(h, e) + libm::atan2(g, f)) / 2.0;
        let radii = match self.similarity() {
            Some(s) => [rx * s, ry * s],
            None => [q + w, (q - w).abs()],
        };
        // the turn of the image's x axis, kept to (−180°, 180°]
        let mut deg = turn.to_degrees();
        if let Some(s) = self.similarity() {
            // under a similarity the image's x axis is the map's image of the ellipse's
            let x = self.linear([cs, sn]);
            deg = libm::atan2(x[1] / s, x[0] / s).to_degrees();
        }
        (radii, deg)
    }

    /// A vector mapped by the linear part alone.
    fn linear(self, v: Xy) -> Xy {
        let [a, b, c, d, ..] = self.0;
        [a * v[0] + c * v[1], b * v[0] + d * v[1]]
    }

    /// A shape mapped. A map that keeps the axes keeps a rectangle, an ellipse and a polygon each its own
    /// kind; a similarity keeps a circle a circle; under any other map a polygon stays one and the others become the
    /// path of their pieces mapped.
    pub(crate) fn shape(self, s: &Shape) -> Shape {
        if self == Affine::IDENTITY {
            return s.clone();
        }
        let [a, _, _, d, ..] = self.0;
        match s {
            Shape::Polygon(p) => Shape::Polygon(p.iter().map(|&q| self.apply(q)).collect()),
            Shape::Rect { x, y, w, h, rx, ry } if self.axis_aligned() => {
                let (p, q) = (self.apply([*x, *y]), self.apply([x + w, y + h]));
                Shape::Rect {
                    x: p[0].min(q[0]),
                    y: p[1].min(q[1]),
                    w: (q[0] - p[0]).abs(),
                    h: (q[1] - p[1]).abs(),
                    rx: rx * a.abs(),
                    ry: ry * d.abs(),
                }
            }
            Shape::Rect { x, y, w, h, rx, ry } if *rx <= 0.0 && *ry <= 0.0 => Shape::Polygon(
                [[*x, *y], [x + w, *y], [x + w, y + h], [*x, y + h]]
                    .into_iter()
                    .map(|q| self.apply(q))
                    .collect(),
            ),
            Shape::Ellipse { cx, cy, rx, ry } if self.axis_aligned() => {
                let c = self.apply([*cx, *cy]);
                Shape::Ellipse {
                    cx: c[0],
                    cy: c[1],
                    rx: rx * a.abs(),
                    ry: ry * d.abs(),
                }
            }
            Shape::Ellipse { cx, cy, rx, ry } if rx == ry && self.similarity().is_some() => {
                let c = self.apply([*cx, *cy]);
                let k = self.similarity().unwrap_or(1.0);
                Shape::Ellipse {
                    cx: c[0],
                    cy: c[1],
                    rx: rx * k,
                    ry: ry * k,
                }
            }
            other => Shape::Path(other.segments().into_iter().map(|g| self.seg(g)).collect()),
        }
    }
}

/// The cosine and sine of an angle in degrees, exact at whole quarter turns.
fn cos_sin(deg: f64) -> (f64, f64) {
    let q = deg / 90.0;
    if q.fract() == 0.0 && q.abs() < 1e15 {
        // whole quarter turns: exact
        return match (q.rem_euclid(4.0)) as u8 {
            0 => (1.0, 0.0),
            1 => (0.0, 1.0),
            2 => (-1.0, 0.0),
            _ => (0.0, -1.0),
        };
    }
    let t = deg.to_radians();
    (libm::cos(t), libm::sin(t))
}

/// The numbers of a transform function's arguments, as SVG spells them: separated by white space or a comma, or by a
/// sign or a second point that starts the next (`1-2`, `.5.5`).
pub(super) fn numbers(s: &str) -> Option<Vec<f64>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        if i >= b.len() {
            return Some(out);
        }
        let start = i;
        if b[i] == b'+' || b[i] == b'-' {
            i += 1;
        }
        let (mut digits, mut point) = (false, false);
        while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && !point)) {
            digits |= b[i].is_ascii_digit();
            point |= b[i] == b'.';
            i += 1;
        }
        if !digits {
            return None;
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let save = i;
            i += 1;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                i += 1;
            }
            let exp = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == exp {
                i = save;
            }
        }
        out.push(s[start..i].parse::<f64>().ok().filter(|x| x.is_finite())?);
    }
}

/// A `transform` attribute's list read into one map.
///
/// # Errors
/// What does not read: a function SVG does not name, its arguments of the wrong count, a number that is not one.
pub(crate) fn parse(text: &str) -> Result<Affine, String> {
    let mut m = Affine::IDENTITY;
    let mut rest = text.trim();
    let bad = || format!("the transform `{}` does not read", text.trim());
    while !rest.is_empty() {
        let open = rest.find('(').ok_or_else(bad)?;
        let close = rest[open..].find(')').map(|c| open + c).ok_or_else(bad)?;
        let name = rest[..open].trim();
        let n = numbers(&rest[open + 1..close]).ok_or_else(bad)?;
        let f = match (name, n.as_slice()) {
            ("matrix", &[a, b, c, d, e, f]) => Affine([a, b, c, d, e, f]),
            ("translate", &[x]) => Affine([1.0, 0.0, 0.0, 1.0, x, 0.0]),
            ("translate", &[x, y]) => Affine([1.0, 0.0, 0.0, 1.0, x, y]),
            ("scale", &[s]) => Affine([s, 0.0, 0.0, s, 0.0, 0.0]),
            ("scale", &[sx, sy]) => Affine([sx, 0.0, 0.0, sy, 0.0, 0.0]),
            ("rotate", &[deg]) => turn(deg),
            ("rotate", &[deg, cx, cy]) => Affine([1.0, 0.0, 0.0, 1.0, cx, cy])
                .then_inner(turn(deg))
                .then_inner(Affine([1.0, 0.0, 0.0, 1.0, -cx, -cy])),
            ("skewX", &[deg]) => Affine([1.0, 0.0, tan(deg), 1.0, 0.0, 0.0]),
            ("skewY", &[deg]) => Affine([1.0, tan(deg), 0.0, 1.0, 0.0, 0.0]),
            _ => return Err(bad()),
        };
        m = m.then_inner(f);
        rest = rest[close + 1..].trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    }
    Ok(m)
}

/// A turn by `deg` degrees, clockwise on the picture.
fn turn(deg: f64) -> Affine {
    let (c, s) = cos_sin(deg);
    Affine([c, s, -s, c, 0.0, 0.0])
}

/// The tangent of an angle in degrees.
fn tan(deg: f64) -> f64 {
    let (c, s) = cos_sin(deg);
    if c == 0.0 { f64::INFINITY } else { s / c }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Xy, b: Xy) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn transform_lists_read_and_compose() {
        let m = parse("translate(10, 20) scale(2)").unwrap();
        assert_eq!(m.apply([1.0, 1.0]), [12.0, 22.0]);
        // a whole quarter turn is exact
        assert_eq!(parse("rotate(90)").unwrap().apply([1.0, 0.0]), [0.0, 1.0]);
        assert_eq!(parse("rotate(-270 10 10)").unwrap().apply([20.0, 10.0]), [10.0, 20.0]);
        assert!(close(
            parse("rotate(30)").unwrap().apply([2.0, 0.0]),
            [3f64.sqrt(), 1.0]
        ));
        assert_eq!(parse("matrix(1 0 0 1 5 -6)").unwrap().apply([0.0, 0.0]), [5.0, -6.0]);
        assert_eq!(parse("translate(1-2)").unwrap().apply([0.0, 0.0]), [1.0, -2.0]);
        assert_eq!(parse("scale(.5.5)").unwrap().apply([2.0, 4.0]), [1.0, 2.0]);
        assert!((parse("skewX(45)").unwrap().apply([0.0, 2.0])[0] - 2.0).abs() < 1e-12);
        assert_eq!(parse("  ").unwrap(), Affine::IDENTITY);
        assert_eq!(parse("translate(1e1,2E-1)").unwrap().apply([0.0, 0.0]), [10.0, 0.2]);
        for bad in [
            "rotate(1 2)",
            "matrix(1 2 3)",
            "spin(4)",
            "translate(1",
            "scale(a)",
            "translate(--1)",
        ] {
            assert_eq!(parse(bad), Err(format!("the transform `{bad}` does not read")), "{bad}");
        }
    }

    #[test]
    fn similarities_are_known_and_keep_circles() {
        assert_eq!(
            parse("rotate(30) scale(2)")
                .unwrap()
                .similarity()
                .map(|s| (s * 1e9).round()),
            Some(2e9)
        );
        assert_eq!(parse("scale(-3 3)").unwrap().similarity(), Some(3.0));
        assert_eq!(parse("scale(2 3)").unwrap().similarity(), None);
        assert_eq!(parse("skewX(10)").unwrap().similarity(), None);
        let m = parse("rotate(30) translate(5 5) scale(2)").unwrap();
        assert_eq!(
            m.shape(&Shape::circle(0.0, 0.0, 4.0)),
            Shape::Ellipse {
                cx: m.apply([0.0, 0.0])[0],
                cy: m.apply([0.0, 0.0])[1],
                rx: 8.0 * m.similarity().unwrap() / 2.0,
                ry: 8.0 * m.similarity().unwrap() / 2.0,
            }
        );
    }

    #[test]
    fn an_arc_maps_to_the_arc_of_the_image_ellipse() {
        // a circle's quarter, scaled 2 by 1: an ellipse's quarter of radii 20 and 10
        let arc = Seg::Arc {
            from: [10.0, 0.0],
            r: [10.0, 10.0],
            rot: 0.0,
            large: false,
            sweep: true,
            to: [0.0, 10.0],
        };
        let Seg::Arc { r, rot, sweep, .. } = parse("scale(2 1)").unwrap().seg(arc) else {
            panic!()
        };
        assert!(
            (r[0] - 20.0).abs() < 1e-12 && (r[1] - 10.0).abs() < 1e-12 && rot.abs() < 1e-9,
            "{r:?} {rot}"
        );
        assert!(sweep);
        // mirrored: the sweep turns the other way
        let Seg::Arc { sweep, to, .. } = parse("scale(-1 1)").unwrap().seg(arc) else {
            panic!()
        };
        assert!(!sweep);
        assert_eq!(to, [0.0, 10.0]);
        // an ellipse turned 90 degrees: its radii swap ends
        let Seg::Arc { r, rot, .. } = parse("rotate(90)").unwrap().seg(Seg::Arc {
            from: [20.0, 0.0],
            r: [20.0, 10.0],
            rot: 0.0,
            large: false,
            sweep: true,
            to: [0.0, 10.0],
        }) else {
            panic!()
        };
        assert_eq!(r, [20.0, 10.0]);
        assert!((rot - 90.0).abs() < 1e-9, "{rot}");
        // a skew: the image's radii are the singular values (the area kept: rx·ry = 100)
        let Seg::Arc { r, .. } = parse("skewX(30)").unwrap().seg(arc) else {
            panic!()
        };
        assert!((r[0] * r[1] - 100.0).abs() < 1e-9, "{r:?}");
        assert!(r[0] > 10.0 && r[1] < 10.0);
    }

    #[test]
    fn shapes_keep_their_kind_where_the_map_lets_them() {
        let rect = Shape::Rect {
            x: 1.0,
            y: 2.0,
            w: 10.0,
            h: 20.0,
            rx: 2.0,
            ry: 0.0,
        };
        assert_eq!(
            parse("scale(-2 1) translate(3 0)").unwrap().shape(&rect),
            Shape::Rect {
                x: -28.0,
                y: 2.0,
                w: 20.0,
                h: 20.0,
                rx: 4.0,
                ry: 0.0
            }
        );
        assert!(matches!(parse("rotate(10)").unwrap().shape(&rect), Shape::Path(_)));
        assert!(matches!(
            parse("rotate(10)").unwrap().shape(&Shape::rect(0.0, 0.0, 1.0, 1.0)),
            Shape::Polygon(_)
        ));
        assert_eq!(Affine::IDENTITY.shape(&rect), rect);
    }
}
