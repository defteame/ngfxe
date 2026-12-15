// SPDX-License-Identifier: MPL-2.0

//! The `ngfxe.skin/5` manifest written as its canonical text ([`package`], [`Package::to_json`]'s): two spaces an
//! indent; each object's fields a line each, in the format's order (an item's name, then its short fields, then its
//! outline and hole); an outline's points one a line, each in its canonical spelling ([`Point::write`]), and a shade's
//! pairs likewise; every other list of numbers or words on its field's line; defaults left out (`rotate` 0, `glow` 8,
//! `pinned` false, a cutout's white ground, tolerance 8 and band 3; an empty list); colours in lower case; a newline at
//! the end. Each object is built as its members in order ([`Obj`]), then written out; the crate's reader reads it back.

use super::{
    Cap, Colours, Cutout, DEFAULT_BAND, DEFAULT_GLOW, DEFAULT_TOLERANCE, Key, Kind, Light, Look, Move, Original,
    Outline, Package, Picture, Rgb, Rights, SCHEMA, Screen, View,
};
use crate::ring::Point;

/// The manifest's canonical text ([`Package::to_json`]).
pub(crate) fn package(p: &Package) -> String {
    let mut o = Obj::default();
    o.str("schema", SCHEMA);
    o.str("id", &p.id);
    o.str("title", &p.title);
    o.raw("version", p.version.to_string());
    o.str("author", &p.author);
    o.opt_str("description", p.description.as_deref());
    o.raw("fits", strs(&p.fits));
    o.list("looks", p.looks.iter().map(look).collect());
    let mut out = String::new();
    o.write(&mut out, 0);
    out.push('\n');
    out
}

fn look(l: &Look) -> Obj {
    let mut o = Obj::default();
    o.str("kind", l.kind.name());
    o.str("id", &l.id);
    o.str("title", &l.title);
    o.opt_str("swatch", l.swatch.map(Rgb::text).as_deref());
    match &l.kind {
        Kind::Picture { wears, views } => {
            o.opt_strs("wears", wears);
            o.list("views", views.iter().map(view).collect());
        }
        Kind::Generic { colours: c } => o.obj("colours", colours(c)),
        Kind::Model { wears, model } => {
            o.opt_strs("wears", wears);
            let mut m = Obj::default();
            m.str("file", &model.file);
            rights(&mut m, &model.rights);
            o.obj("model", m);
        }
    }
    o
}

fn colours(c: &Colours) -> Obj {
    let mut o = Obj::default();
    for (name, rgb) in c.given() {
        o.str(name, &rgb.text());
    }
    o
}

fn view(v: &View) -> Obj {
    let mut o = Obj::default();
    o.str("side", v.side.name());
    match v.poses.as_slice() {
        [] => {}
        [one] => o.str("pose", one),
        several => o.raw("pose", strs(several)),
    }
    o.obj("picture", picture(&v.picture));
    o.raw("frame", ints(&v.frame));
    if let Some(s) = v.scale {
        // at most 4,294,967,295 hundredths; a scale read is under 65,536 px
        o.raw("scale", decimal(i64::from(s)));
    }
    o.opt_list("screens", v.screens.iter().map(screen).collect());
    o.opt_list("keys", v.keys.iter().map(key).collect());
    o.opt_list("caps", v.caps.iter().map(cap).collect());
    o.opt_list("lights", v.lights.iter().map(light).collect());
    o.opt_list("moves", v.moves.iter().map(move_).collect());
    o
}

fn picture(p: &Picture) -> Obj {
    let mut o = Obj::default();
    o.str("file", &p.file);
    rights(&mut o, &p.rights);
    if let Some(r) = &p.original {
        o.obj("original", original(r));
    }
    if let Some(c) = &p.cutout {
        o.obj("cutout", cutout(c));
    }
    o
}

/// A file's rights after its `file`: its credit, terms, licence and sources.
fn rights(o: &mut Obj, r: &Rights) {
    o.str("credit", &r.credit);
    o.opt_str("terms", r.terms.as_deref());
    o.opt_str("licence", r.licence.as_deref());
    let sources = r
        .sources
        .iter()
        .map(|s| {
            let mut k = Obj::default();
            k.str("url", &s.url);
            k.opt_str("archive", s.archive.as_deref());
            k
        })
        .collect();
    o.opt_list("sources", sources);
}

fn original(r: &Original) -> Obj {
    let mut o = Obj::default();
    o.str("file", &r.file);
    o.opt_str("sha256", r.sha256.as_deref());
    if let Some(s) = &r.size {
        o.raw("size", ints(s));
    }
    o
}

fn cutout(c: &Cutout) -> Obj {
    let mut o = Obj::default();
    if let Some(r) = &c.reduce {
        o.raw("reduce", ints(r));
    }
    if c.ground != Rgb::WHITE {
        o.str("ground", &c.ground.text());
    }
    if c.tolerance != DEFAULT_TOLERANCE {
        o.raw("tolerance", c.tolerance.to_string());
    }
    if c.band != DEFAULT_BAND {
        o.raw("band", c.band.to_string());
    }
    if !c.holes.is_empty() {
        o.members
            .push(("holes", Member::Outlines(c.holes.iter().map(points).collect())));
    }
    if !c.shade.is_empty() {
        let mut s = Obj::default();
        for (side, pairs) in c.shade.sides() {
            if !pairs.is_empty() {
                s.members
                    .push((side, Member::Points(pairs.iter().map(|p| ints(p)).collect())));
            }
        }
        o.obj("shade", s);
    }
    o
}

fn screen(s: &Screen) -> Obj {
    let mut o = Obj::default();
    o.str("display", &s.display);
    o.raw("rect", ints(&s.rect));
    if s.rotate != 0 {
        o.raw("rotate", s.rotate.to_string());
    }
    o
}

fn key(k: &Key) -> Obj {
    let mut o = Obj::default();
    o.str("key", &k.key);
    if k.pinned {
        o.raw("pinned", "true".to_owned());
    }
    o.outline("outline", &k.outline);
    o
}

fn cap(c: &Cap) -> Obj {
    let mut o = Obj::default();
    o.raw("keys", strs(&c.keys));
    if c.pinned {
        o.raw("pinned", "true".to_owned());
    }
    o.outline("outline", &c.outline);
    if let Some(h) = &c.hole {
        o.outline("hole", h);
    }
    o
}

fn light(l: &Light) -> Obj {
    let mut o = Obj::default();
    o.str("light", &l.light);
    if l.glow != DEFAULT_GLOW {
        o.raw("glow", l.glow.to_string());
    }
    if let Some(p) = &l.lit {
        o.obj("lit", picture(p));
    }
    o.outline("outline", &l.outline);
    o
}

fn move_(m: &Move) -> Obj {
    let mut o = Obj::default();
    o.str("to", &m.to);
    o.outline("outline", &m.outline);
    o
}

/// An outline's points, each its canonical text on one line.
fn points(o: &Outline) -> Vec<String> {
    o.points.iter().map(Point::text).collect()
}

/// A JSON object of the canonical text: its members in order, each a value written on one line, an object, a list of
/// objects, an outline (its points a line each) or a list of outlines.
#[derive(Default)]
struct Obj {
    members: Vec<(&'static str, Member)>,
}

enum Member {
    Line(String),
    Obj(Obj),
    List(Vec<Obj>),
    Points(Vec<String>),
    Outlines(Vec<Vec<String>>),
}

impl Obj {
    fn raw(&mut self, k: &'static str, v: String) {
        self.members.push((k, Member::Line(v)));
    }

    fn str(&mut self, k: &'static str, v: &str) {
        self.raw(k, q(v));
    }

    fn opt_str(&mut self, k: &'static str, v: Option<&str>) {
        if let Some(v) = v {
            self.str(k, v);
        }
    }

    /// A list of words on one line, left out when empty.
    fn opt_strs(&mut self, k: &'static str, v: &[String]) {
        if !v.is_empty() {
            self.raw(k, strs(v));
        }
    }

    fn obj(&mut self, k: &'static str, o: Obj) {
        self.members.push((k, Member::Obj(o)));
    }

    fn list(&mut self, k: &'static str, v: Vec<Obj>) {
        self.members.push((k, Member::List(v)));
    }

    /// A list of objects, left out when empty.
    fn opt_list(&mut self, k: &'static str, v: Vec<Obj>) {
        if !v.is_empty() {
            self.list(k, v);
        }
    }

    fn outline(&mut self, k: &'static str, o: &Outline) {
        self.members.push((k, Member::Points(points(o))));
    }

    fn write(&self, out: &mut String, indent: usize) {
        if self.members.is_empty() {
            out.push_str("{}");
            return;
        }
        out.push_str("{\n");
        for (i, (k, v)) in self.members.iter().enumerate() {
            pad(out, indent + 2);
            out.push_str(&q(k));
            out.push_str(": ");
            match v {
                Member::Line(s) => out.push_str(s),
                Member::Obj(o) => o.write(out, indent + 2),
                Member::List(items) => {
                    lines(out, indent + 2, items.len(), |out, j| {
                        pad(out, indent + 4);
                        items[j].write(out, indent + 4);
                    });
                }
                Member::Points(p) => lines(out, indent + 2, p.len(), |out, j| {
                    pad(out, indent + 4);
                    out.push_str(&p[j]);
                }),
                Member::Outlines(outlines) => lines(out, indent + 2, outlines.len(), |out, j| {
                    pad(out, indent + 4);
                    let p = &outlines[j];
                    lines(out, indent + 4, p.len(), |out, m| {
                        pad(out, indent + 6);
                        out.push_str(&p[m]);
                    });
                }),
            }
            out.push_str(if i + 1 < self.members.len() { ",\n" } else { "\n" });
        }
        pad(out, indent);
        out.push('}');
    }
}

/// A list of `n` items a line each, between brackets, the closing one at `indent`; `[]` when empty.
fn lines(out: &mut String, indent: usize, n: usize, mut item: impl FnMut(&mut String, usize)) {
    if n == 0 {
        out.push_str("[]");
        return;
    }
    out.push_str("[\n");
    for j in 0..n {
        item(out, j);
        out.push_str(if j + 1 < n { ",\n" } else { "\n" });
    }
    pad(out, indent);
    out.push(']');
}

fn pad(out: &mut String, n: usize) {
    out.extend(std::iter::repeat_n(' ', n));
}

/// Whole numbers on one line: `[0, 0, 400, 800]`.
fn ints(v: &[u16]) -> String {
    let items: Vec<String> = v.iter().map(u16::to_string).collect();
    format!("[{}]", items.join(", "))
}

/// Words on one line: `["RH-20"]`.
fn strs(v: &[String]) -> String {
    let items: Vec<String> = v.iter().map(|s| q(s)).collect();
    format!("[{}]", items.join(", "))
}

/// A number of hundredths in its shortest decimal (`873` is `8.73`, `450` is `4.5`, `0` is `0`).
pub(crate) fn decimal(n: i64) -> String {
    let a = n.unsigned_abs();
    let sign = if n < 0 { "-" } else { "" };
    match a % 100 {
        0 => format!("{sign}{}", a / 100),
        f if f % 10 == 0 => format!("{sign}{}.{}", a / 100, f / 10),
        f => format!("{sign}{}.{f:02}", a / 100),
    }
}

/// A JSON string (`serde_json`'s escaping: `"`, `\`, the control characters; the rest as UTF-8).
fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| String::from("\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_strings_are_written_as_json_reads_them() {
        for (n, s) in [
            (873, "8.73"),
            (450, "4.5"),
            (0, "0"),
            (5, "0.05"),
            (-225, "-2.25"),
            (43_600, "436"),
        ] {
            assert_eq!(decimal(n), s);
        }
        let s = "Copyright © Nokia, 2003. \"quoted\" \\ and\ta tab\u{1}";
        let back: String = serde_json::from_str(&q(s)).unwrap();
        assert_eq!(back, s);
        assert!(q("©").contains('©'), "UTF-8 kept as it is");
    }
}
