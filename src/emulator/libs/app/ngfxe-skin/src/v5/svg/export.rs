// SPDX-License-Identifier: MPL-2.0

//! A view's outlines exported as an SVG drawing (`docs/formats/skin.md#outlines-from-svg`): what
//! `ngfxe skin export-svg` writes and the editor's *Export outlines as SVG* saves ([`export`]). The drawing is sized to
//! the view's picture (`viewBox="0 0 W H"`, one user unit one picture pixel) and holds no picture: a person adds the
//! picture as a layer in their own editor, traces or corrects, and imports again ([`super::import`](fn@super::import)).
//!
//! Each item is a shape named by the import's rule ([`super::names`]): its screens `rect`s, its keys, caps, caps' holes,
//! lights, moves and the cutout's holes `path`s, a group of each kind. A path is the ring's drawing in absolute
//! `M`, `L`, `C` and `Z`, each rounded corner an `L` to its first tangent point and an `A r r 0 0 sweep` to its second
//! (the circle its cubic stands for). Positions, handle tips and radii are whole hundredths of a pixel, written so;
//! tangent points are written to millionths, so the import finds each rounded corner's place again in hundredths.
//! Several placements of one light share their name as their `inkscape:label`, their ids kept apart.
//!
//! What path data cannot say: the import sets a curve point's `smooth` where its drawn tangents meet within 3°. A point
//! whose `smooth` the outline sets otherwise (smooth though its handles are apart, or not though they are in line) is
//! listed by its position on its path, in the format's own namespace: `ngfxe:smooth="x y …"` and
//! `ngfxe:not-smooth="x y …"`. The import keeps each listed point's `smooth` as listed; a point moved in another editor
//! is no longer listed, and its drawing decides.

use std::fmt::Write as _;

use super::import::find_view;
use super::names::Item;
use crate::convert::{Options, set_smooth};
use crate::ring::{Point, Ring, decimal, hundredths, px2};
use crate::v5::{Package, View};

/// The drawing, and what it could not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    /// The SVG drawing's text.
    pub svg: String,
    /// The items left out, each with why: a face's name that cannot be written in a shape's name.
    pub notes: Vec<String>,
}

/// A number in hundredths of a pixel, in its shortest form (`436`, `436.5`, `-2.25`; never `-0`).
fn num(out: &mut String, x: f64) {
    decimal(out, hundredths(x).unwrap_or(0));
}

fn xy(out: &mut String, p: [f64; 2]) {
    num(out, p[0]);
    out.push(' ');
    num(out, p[1]);
}

/// A tangent point, to millionths of a pixel, in its shortest form: a rounded corner's place is found again from it.
fn fine(out: &mut String, p: [f64; 2]) {
    for (k, x) in p.into_iter().enumerate() {
        if k > 0 {
            out.push(' ');
        }
        let s = format!("{x:.6}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        out.push_str(if s == "-0" { "0" } else { s });
    }
}

/// The points whose `smooth` the import would not find from the drawing: those smooth though their
/// tangents are more than 3° apart, and those not smooth though they meet within it.
fn smooth_marks(ring: &Ring) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let found = set_smooth(ring.clone(), Options::IMPORT.smooth_deg);
    let (mut smooth, mut not) = (Vec::new(), Vec::new());
    for (p, f) in ring.points().iter().zip(found.points()) {
        if !matches!(p, Point::Curve(_)) || !(p.has_in() || p.has_out()) {
            continue;
        }
        match (p.smooth(), f.smooth()) {
            (true, false) => smooth.push(px2(p.at())),
            (false, true) => not.push(px2(p.at())),
            _ => {}
        }
    }
    (smooth, not)
}

/// Positions as an attribute's list: `x y x y …`, in hundredths.
fn positions(ps: &[[f64; 2]]) -> String {
    let mut out = String::new();
    for (k, p) in ps.iter().enumerate() {
        if k > 0 {
            out.push(' ');
        }
        xy(&mut out, *p);
    }
    out
}

/// A ring as SVG path data: from point 0 (its second tangent point where it is drawn rounded), each side
/// a `C` where it is a curve, else an `L` to the next point, or to its first tangent point and an `A` round it.
#[must_use]
pub fn path_data(ring: &Ring) -> String {
    let pts = ring.points();
    let Some(first) = pts.first() else {
        return String::new();
    };
    let mut out = String::from("M ");
    match ring.rounding(0) {
        Some(r) => fine(&mut out, r.cubic[3]),
        None => xy(&mut out, px2(first.at())),
    }
    for (i, a) in pts.iter().enumerate() {
        let j = ring.next(i);
        let b = &pts[j];
        if a.has_out() || b.has_in() {
            let at = px2(a.at());
            let (ho, hi, bt) = (px2(a.handle_out()), px2(b.handle_in()), px2(b.at()));
            out.push_str(" C ");
            xy(&mut out, [at[0] + ho[0], at[1] + ho[1]]);
            out.push(' ');
            xy(&mut out, [bt[0] + hi[0], bt[1] + hi[1]]);
            out.push(' ');
            xy(&mut out, bt);
        } else if let (Some(r), Point::Rounded { r: radius, .. }) = (ring.rounding(j), b) {
            out.push_str(" L ");
            fine(&mut out, r.cubic[0]);
            let sweep = u8::from(r.u[0] * r.v[1] - r.u[1] * r.v[0] > 0.0);
            out.push_str(" A ");
            let rr = px2([*radius, *radius]);
            xy(&mut out, rr);
            let _ = write!(out, " 0 0 {sweep} ");
            fine(&mut out, r.cubic[3]);
        } else {
            out.push_str(" L ");
            xy(&mut out, px2(b.at()));
        }
    }
    out.push_str(" Z");
    out
}

/// Text escaped for an XML attribute or element.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The groups of a drawing: each kind's name and its shapes' colour.
const GROUPS: [(&str, &str); 6] = [
    ("screens", "#2f7d32"),
    ("keys", "#1565c0"),
    ("caps", "#6a1b9a"),
    ("lights", "#ef6c00"),
    ("moves", "#00838f"),
    ("holes", "#c62828"),
];

/// The view's drawing: `view` names it (`<look>/<side>`, `<look>/<side>@<pose>`), `size` is its
/// picture's size in pixels.
///
/// # Errors
/// A view the package does not have.
pub fn export(package: &Package, view: &str, size: [u16; 2]) -> Result<Exported, String> {
    let (li, vi) = find_view(package, view)?;
    let v = &package.looks[li].views()[vi];
    Ok(drawing(package, view, v, size))
}

/// One shape of the drawing.
struct Shape {
    name: String,
    label: bool,
    body: String,
}

fn drawing(package: &Package, view: &str, v: &View, size: [u16; 2]) -> Exported {
    let mut notes = Vec::new();
    let mut groups: Vec<Vec<Shape>> = (0..GROUPS.len()).map(|_| Vec::new()).collect();
    let mut add = |g: usize, item: Item, body: String, notes: &mut Vec<String>| match item.name() {
        Some(name) => groups[g].push(Shape {
            name,
            label: false,
            body,
        }),
        None => notes.push(format!(
            "{} is left out: its name, {}, holds a character a shape's name cannot (letters, digits, `.` and `-` \
             alone)",
            item.words(),
            item.unwritable().join(", ")
        )),
    };
    let path = |r: &Ring| {
        let mut body = format!("<path d=\"{}\"", path_data(r));
        let (smooth, not) = smooth_marks(r);
        if !smooth.is_empty() {
            let _ = write!(body, " ngfxe:smooth=\"{}\"", positions(&smooth));
        }
        if !not.is_empty() {
            let _ = write!(body, " ngfxe:not-smooth=\"{}\"", positions(&not));
        }
        body
    };
    for s in &v.screens {
        let [x, y, w, h] = s.rect;
        add(
            0,
            Item::Screen(s.display.clone()),
            format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\""),
            &mut notes,
        );
    }
    for k in &v.keys {
        add(1, Item::Key(k.key.clone()), path(&k.outline), &mut notes);
    }
    for c in &v.caps {
        add(2, Item::Cap(c.keys.clone()), path(&c.outline), &mut notes);
        if let Some(h) = &c.hole {
            add(2, Item::CapHole(c.keys.clone()), path(h), &mut notes);
        }
    }
    for l in &v.lights {
        add(3, Item::Light(l.light.clone()), path(&l.outline), &mut notes);
    }
    for m in &v.moves {
        add(4, Item::Move(m.to.clone()), path(&m.outline), &mut notes);
    }
    for (n, h) in v.picture.cutout.iter().flat_map(|c| c.holes.iter()).enumerate() {
        add(5, Item::Hole(n + 1), path(h), &mut notes);
    }
    // a light placed more than once: its name its shapes' label, their ids apart
    let lights = &mut groups[3];
    for i in 0..lights.len() {
        let name = lights[i].name.clone();
        if lights.iter().filter(|s| s.name == name).count() > 1 {
            lights[i].label = true;
        }
    }
    let labels = groups.iter().flatten().any(|s| s.label);
    let marks = groups.iter().flatten().any(|s| s.body.contains(" ngfxe:"));
    let [w, h] = size;
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = write!(out, "<svg xmlns=\"http://www.w3.org/2000/svg\"");
    if labels {
        let _ = write!(out, " xmlns:inkscape=\"{}\"", super::xml::INKSCAPE);
    }
    if marks {
        let _ = write!(out, " xmlns:ngfxe=\"{}\"", super::xml::NGFXE);
    }
    let _ = writeln!(out, " width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">");
    let _ = writeln!(
        out,
        "  <title>{}</title>",
        escape(&format!("{} {}: outlines", package.id, view))
    );
    for ((group, colour), shapes) in GROUPS.iter().zip(&groups) {
        if shapes.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "  <g id=\"{group}\" fill=\"{colour}\" fill-opacity=\"0.2\" stroke=\"{colour}\" stroke-width=\"1\">"
        );
        let mut used: Vec<String> = Vec::new();
        for s in shapes {
            let mut id = s.name.clone();
            let mut k = 1;
            while used.contains(&id) {
                k += 1;
                id = format!("{}_{k}", s.name);
            }
            used.push(id.clone());
            let label = if s.label {
                format!(" inkscape:label=\"{}\"", escape(&s.name))
            } else {
                String::new()
            };
            let _ = writeln!(out, "    {} id=\"{}\"{label}/>", s.body, escape(&id));
        }
        let _ = writeln!(out, "  </g>");
    }
    out.push_str("</svg>\n");
    Exported { svg: out, notes }
}
