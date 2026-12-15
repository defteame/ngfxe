// SPDX-License-Identifier: MPL-2.0

//! Outlines imported from an SVG drawing into one view (`docs/formats/skin.md#outlines-from-svg`): what
//! `ngfxe skin import-svg` writes and the editor's *Import outlines from SVG* applies ([`import`]).
//!
//! The drawing's shapes are read ([`super::walk`]), each named by the face's names ([`super::names`]); each shape of a
//! known kind whose name is the face's is converted to a ring by the converter's import routes
//! ([`crate::convert::Options::IMPORT`]: lines and cubics copied, quadratics raised, an arc between two straight sides
//! it is tangent to a rounded corner, a full circle a square with `r`, other arcs cubics; handles under 0.05 px left
//! out, points at one place merged, `smooth` where the tangents meet within 3°, or as an export marked it at that place)
//! and checked as an outline (the ring's one test of validity). What passes replaces that item's outline in the view,
//! or is added; a screen takes the shape's box, each edge at the nearest whole pixel, its `rotate` kept (0 for a new
//! one).
//!
//! Nothing is guessed. A shape whose name starts with no kind is left alone and counted ([`Imported::unknown`]). A
//! shape of a known kind whose name is not the face's is refused and named (`key-11: the RH-20 has no key 11`), as are
//! two shapes of one name (a light's apart: several shapes of one light are its placements, in order), a shape that
//! does not read, and a ring that is not a valid outline, with its rule and place. The other shapes are still
//! imported. Only the named items change: every other item of the view, and every other view, stays as it was;
//! the view's items the drawing does not name are listed as left alone.

use super::names::{self, Item};
use super::walk::{self, Found};
use crate::convert::{self, Options};
use crate::device::Device;
use crate::ring::{Curve, Piece, Point, Ring, cubic_at, hundredths};
use crate::v5::{Box4, Cap, DEFAULT_GLOW, Folder, Key, Kind, Light, Move, Package, Screen, View};

/// What became of a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The item's outline (a screen's box) was replaced by the shape's.
    Replaced,
    /// The item was added to the view from the shape.
    Added,
    /// The item stays as it was: the drawing does not name it.
    LeftAlone,
    /// The shape was not imported: the reason says why.
    Refused,
}

impl Outcome {
    /// Its word in the list: `replaced`, `added`, `left alone`, `refused`.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Replaced => "replaced",
            Outcome::Added => "added",
            Outcome::LeftAlone => "left alone",
            Outcome::Refused => "refused",
        }
    }
}

/// One line of the import's list: a named shape of the drawing, or an item of the view the drawing does not name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The shape's name (`key-5`); for an item the drawing does not name, the name its shape would have (where its
    /// face's name can be written in one).
    pub name: String,
    /// The item it names (`key 5`, `the cap of up, right, down and left`); empty for a name that names
    /// nothing.
    pub item: String,
    /// What became of it.
    pub outcome: Outcome,
    /// Why it was refused or left alone; where it was read from, for one replaced or added (`from the path on line
    /// 12`, and where the name was its label, its id beside).
    pub reason: String,
    /// The line of the drawing its shape starts on; `None` for an item the drawing does not name.
    pub line: Option<u32>,
    /// Its new outline, for a key, cap, cap hole, light, move or cutout hole replaced or added.
    pub outline: Option<Ring>,
    /// Its new box, for a screen replaced or added.
    pub rect: Option<Box4>,
}

/// A shape left alone because its name names no part of the phone, or it has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unknown {
    /// Its name (its label, else its id); empty where it has none.
    pub name: String,
    /// Its element (`path`).
    pub element: String,
    /// The line it starts on.
    pub line: u32,
}

/// The import's result: the package with the view's named items replaced or added, and its list.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    /// The package with the import applied (only the view imported into changed).
    pub package: Package,
    /// One row a named shape, in the drawing's order, then one an item of the view the drawing does not name.
    pub rows: Vec<Row>,
    /// The shapes named for no part of the phone, or not named, in the drawing's order: left alone.
    pub unknown: Vec<Unknown>,
}

impl Imported {
    /// Whether any named shape was refused (the command then exits 1).
    #[must_use]
    pub fn refused(&self) -> bool {
        self.rows.iter().any(|r| r.outcome == Outcome::Refused)
    }

    /// How many rows have the outcome `o`.
    #[must_use]
    pub fn count(&self, o: Outcome) -> usize {
        self.rows.iter().filter(|r| r.outcome == o).count()
    }

    /// The list as `ngfxe skin import-svg` prints it: a line a row (`replaced    key-5: from the path on line 12`),
    /// a line of the shapes named for no part of the phone, and the counts.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .rows
            .iter()
            .map(|r| format!("{:<10}  {}: {}", r.outcome.word(), r.name, r.reason))
            .collect();
        let named: Vec<String> = self
            .unknown
            .iter()
            .filter(|u| !u.name.is_empty())
            .map(|u| format!("{} (line {})", u.name, u.line))
            .collect();
        if !named.is_empty() {
            out.push(format!(
                "named for no part of the phone, left alone: {}",
                named.join(", ")
            ));
        }
        let unnamed: Vec<String> = self
            .unknown
            .iter()
            .filter(|u| u.name.is_empty())
            .map(|u| format!("{} (line {})", u.element, u.line))
            .collect();
        if !unnamed.is_empty() {
            out.push(format!("with no name, left alone: {}", unnamed.join(", ")));
        }
        let n = self.unknown.len();
        out.push(format!(
            "{} replaced, {} added, {} refused, {} left alone, and {n} shape{} that name{} no part of the phone",
            self.count(Outcome::Replaced),
            self.count(Outcome::Added),
            self.count(Outcome::Refused),
            self.count(Outcome::LeftAlone),
            if n == 1 { "" } else { "s" },
            if n == 1 { "s" } else { "" }
        ));
        out
    }
}

/// The view `view` names (`<look>/<side>`, `<look>/<side>@<pose>`): its look's index and its own.
///
/// # Errors
/// No such look, a look of no views, no such view or more than one.
pub fn find_view(package: &Package, view: &str) -> Result<(usize, usize), String> {
    let Some((look, rest)) = view.split_once('/') else {
        return Err(format!(
            "`{view}` names no view: a view is `<look>/<side>`, or `<look>/<side>@<pose>`"
        ));
    };
    let Some(li) = package.looks.iter().position(|l| l.id == look) else {
        let ids: Vec<&str> = package.looks.iter().map(|l| l.id.as_str()).collect();
        return Err(format!(
            "the package has no look `{look}`; its looks are {}",
            ids.join(", ")
        ));
    };
    let views = package.looks[li].views();
    if views.is_empty() {
        return Err(format!(
            "the look `{look}` is {}: it has no views",
            package.looks[li].kind.name()
        ));
    }
    if let Some(vi) = views.iter().position(|v| v.name() == rest) {
        return Ok((li, vi));
    }
    // `side@pose` of a view that shows that pose among others
    if let Some((side, pose)) = rest.split_once('@') {
        let hits: Vec<usize> = (0..views.len())
            .filter(|&i| views[i].side.name() == side && views[i].poses.iter().any(|p| p == pose))
            .collect();
        if let [one] = hits.as_slice() {
            return Ok((li, *one));
        }
    }
    let names: Vec<String> = views.iter().map(View::name).collect();
    Err(format!(
        "the look `{look}` has no view {rest}; its views are {}",
        names.join(", ")
    ))
}

/// The size in pixels of the picture of the view `view` names, from the folder's file (a raster picture's header, an
/// SVG picture's profile): what [`import`] and [`super::export`](fn@super::export) take as `size`.
///
/// # Errors
/// No such view, or a picture the folder does not hold or that does not read.
pub fn picture_size(folder: &Folder, view: &str) -> Result<[u16; 2], String> {
    let (li, vi) = find_view(&folder.package, view)?;
    let file = &folder.package.looks[li].views()[vi].picture.file;
    folder
        .sizes()
        .get(file)
        .copied()
        .ok_or_else(|| format!("the picture {file} is not in the package, or does not read"))
}

/// A candidate: a named shape of a known kind, its item, and what is known of it.
struct Named<'a> {
    found: &'a Found,
    name: String,
    item: Item,
}

/// The drawing's shapes imported into one view of the package. `size` is the view's picture's size in
/// pixels, `face` the phone's.
///
/// # Errors
/// What makes the whole import impossible: a view the package does not have, a drawing that does not read
/// or whose units are not the picture's pixels.
pub fn import(package: &Package, view: &str, svg: &[u8], size: [u16; 2], face: &Device) -> Result<Imported, String> {
    let (li, vi) = find_view(package, view)?;
    let found = walk::shapes(svg, size)?;
    let old = package.looks[li].views()[vi].clone();
    let mut v = old.clone();
    let mut rows: Vec<(usize, Row)> = Vec::new();
    let mut unknown = Vec::new();
    let mut named: Vec<Named<'_>> = Vec::new();
    for (k, f) in found.iter().enumerate() {
        let Some(name) = f.name.clone() else {
            unknown.push(Unknown {
                name: String::new(),
                element: f.element.clone(),
                line: f.line,
            });
            continue;
        };
        match names::parse(&name) {
            None => unknown.push(Unknown {
                name,
                element: f.element.clone(),
                line: f.line,
            }),
            Some(Err(why)) => rows.push((k, refused(f, &name, "", why))),
            Some(Ok(item)) => named.push(Named { found: f, name, item }),
        }
    }
    // two shapes of one name, a light's apart, are both refused
    let mut accepted: Vec<(usize, Named<'_>)> = Vec::new();
    for n in named {
        let k = found.iter().position(|f| std::ptr::eq(f, n.found)).unwrap_or(0);
        let same: Vec<u32> = found
            .iter()
            .filter(|f| f.name.as_deref() == Some(n.name.as_str()))
            .map(|f| f.line)
            .collect();
        if same.len() > 1 && !matches!(n.item, Item::Light(_)) {
            let others: Vec<String> = same
                .iter()
                .filter(|&&l| l != n.found.line)
                .map(u32::to_string)
                .collect();
            let why = match others.as_slice() {
                [one] => format!("the shape on line {one} has this name too: an item's outline comes from one"),
                more => format!(
                    "the shapes on lines {} have this name too: an item's outline comes from one",
                    and(more)
                ),
            };
            rows.push((k, refused(n.found, &n.name, &n.item.words(), why)));
            continue;
        }
        if let Err(why) = on_face(&n.item, face) {
            rows.push((k, refused(n.found, &n.name, &n.item.words(), why)));
            continue;
        }
        accepted.push((k, n));
    }
    // each shape's ring (a screen's box), or why not
    let mut ready: Vec<(usize, Named<'_>, Ring)> = Vec::new();
    for (k, n) in accepted {
        match ring_of(n.found, &n.item) {
            Ok(r) => ready.push((k, n, r)),
            Err(why) => rows.push((k, refused(n.found, &n.name, &n.item.words(), why))),
        }
    }
    // applied in the drawing's order: caps before their holes, holes by their numbers
    ready.sort_by_key(|(k, n, _)| match n.item {
        Item::CapHole(_) => (1, 0, *k),
        Item::Hole(h) => (2, h, *k),
        _ => (0, 0, *k),
    });
    let mut light_seen: Vec<(String, usize)> = Vec::new();
    for (k, n, ring) in ready {
        let row = apply(
            &mut v,
            &n,
            ring,
            &mut light_seen,
            package.looks[li].views()[vi].picture.is_svg(),
        );
        rows.push((k, row));
    }
    rows.sort_by_key(|(k, _)| *k);
    let mut rows: Vec<Row> = rows.into_iter().map(|(_, r)| r).collect();
    rows.extend(left_alone(&old, &rows, &light_seen));
    let mut out = package.clone();
    if let Kind::Picture { views, .. } = &mut out.looks[li].kind {
        views[vi] = v;
    }
    Ok(Imported {
        package: out,
        rows,
        unknown,
    })
}

/// "a, b and c".
fn and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// A refused row.
fn refused(f: &Found, name: &str, item: &str, why: String) -> Row {
    Row {
        name: name.to_owned(),
        item: item.to_owned(),
        outcome: Outcome::Refused,
        reason: format!("{why} (line {})", f.line),
        line: Some(f.line),
        outline: None,
        rect: None,
    }
}

/// Whether the item's names are the face's: `Err` says which is not.
fn on_face(item: &Item, face: &Device) -> Result<(), String> {
    let phone = if face.product.is_empty() {
        "the phone".to_owned()
    } else {
        format!("the {}", face.product)
    };
    let key = |k: &String| match face.keys.iter().find(|x| x.name == *k) {
        None => Err(format!("{phone} has no key {k}")),
        Some(x) if x.switch => Err(format!("{k} is a switch of {phone}: a view names a pose, not a switch")),
        Some(_) => Ok(()),
    };
    match item {
        Item::Key(k) => key(k),
        Item::Cap(ks) | Item::CapHole(ks) => ks.iter().try_for_each(key),
        Item::Screen(d) if face.displays.iter().any(|x| x.id == *d) => Ok(()),
        Item::Screen(d) => Err(format!("{phone} has no display {d}")),
        Item::Light(l) if face.lights.iter().any(|x| x.id == *l) => Ok(()),
        Item::Light(l) => Err(format!("{phone} has no light {l}")),
        Item::Move(p) if face.poses.iter().any(|x| x.id == *p) => Ok(()),
        Item::Move(p) if face.poses.is_empty() => Err(format!("{phone} has one pose: it has no pose {p} to move to")),
        Item::Move(p) => Err(format!("{phone} has no pose {p}")),
        Item::Hole(_) => Ok(()),
    }
}

/// The shape's ring by the import's routes, held to the ring's test (a screen's only to its drawing).
fn ring_of(f: &Found, item: &Item) -> Result<Ring, String> {
    let shape = f.shape.clone()?;
    let c = convert::convert(&shape, &Options::IMPORT)?;
    match (item, c.fault) {
        (Item::Screen(_), _) | (_, None) => Ok(marked(c.ring, f)),
        (_, Some(why)) => Err(why),
    }
}

/// The ring with each curve point an export marked at its place (`ngfxe:smooth`, `ngfxe:not-smooth`) given its
/// `smooth` as marked: what the drawing's tangents cannot say. Places are compared in hundredths.
fn marked(mut ring: Ring, f: &Found) -> Ring {
    let at = |p: [f64; 2]| hundredths(p[0]).zip(hundredths(p[1])).map(|(x, y)| [x, y]);
    let smooth: Vec<_> = f.smooth.iter().filter_map(|&p| at(p)).collect();
    let not: Vec<_> = f.not_smooth.iter().filter_map(|&p| at(p)).collect();
    for p in &mut ring.points {
        if let Point::Curve(c) = *p {
            if smooth.contains(&c.at) {
                *p = Point::Curve(Curve { smooth: true, ..c });
            } else if not.contains(&c.at) {
                *p = Point::Curve(Curve { smooth: false, ..c });
            }
        }
    }
    ring
}

/// A ring's drawing's extent, `[left, top, right, bottom]`, to its curves' turning points.
fn extent(ring: &Ring) -> Option<[f64; 4]> {
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for p in ring.pieces() {
        match p {
            Piece::Line { a, b, .. } => pts.extend([a, b]),
            Piece::Cubic { p, .. } | Piece::Corner { p, .. } => {
                pts.extend([p[0], p[3]]);
                for axis in 0..2 {
                    let (d0, d1, d2) = (
                        p[1][axis] - p[0][axis],
                        p[2][axis] - p[1][axis],
                        p[3][axis] - p[2][axis],
                    );
                    // B′(t)/3 = a·t² + b·t + c
                    let (a, b, c) = (d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0);
                    let mut ts = Vec::new();
                    if a.abs() < 1e-12 {
                        if b.abs() > 1e-12 {
                            ts.push(-c / b);
                        }
                    } else {
                        let disc = b * b - 4.0 * a * c;
                        if disc >= 0.0 {
                            let s = disc.sqrt();
                            ts.extend([(-b + s) / (2.0 * a), (-b - s) / (2.0 * a)]);
                        }
                    }
                    pts.extend(ts.into_iter().filter(|t| *t > 0.0 && *t < 1.0).map(|t| cubic_at(&p, t)));
                }
            }
        }
    }
    let first = *pts.first()?;
    Some(pts.iter().fold([first[0], first[1], first[0], first[1]], |e, q| {
        [e[0].min(q[0]), e[1].min(q[1]), e[2].max(q[0]), e[3].max(q[1])]
    }))
}

/// A screen's box from its shape: its extent, each edge at the nearest whole pixel.
fn screen_box(ring: &Ring) -> Result<Box4, String> {
    let e = extent(ring).ok_or_else(|| "it draws nothing".to_owned())?;
    let r = |x: f64| (x + 0.5).floor();
    let [l, t, rt, b] = e.map(r);
    if l < 0.0 || t < 0.0 || rt > f64::from(u16::MAX) || b > f64::from(u16::MAX) {
        return Err(format!(
            "its box, ({}, {}) to ({}, {}), lies off the picture",
            l, t, rt, b
        ));
    }
    if rt - l < 1.0 || b - t < 1.0 {
        return Err("its box is less than a pixel across".to_owned());
    }
    // whole and in range: exact
    let n = |x: f64| x as u16;
    Ok([n(l), n(t), n(rt - l), n(b - t)])
}

/// Where a replaced or added item was read from.
fn source(f: &Found) -> String {
    match &f.id {
        Some(id) => format!(
            "from the {} on line {}, named by its label (its id is {id})",
            f.element, f.line
        ),
        None => format!("from the {} on line {}", f.element, f.line),
    }
}

/// One accepted shape applied to the view: its row.
fn apply(v: &mut View, n: &Named<'_>, ring: Ring, lights: &mut Vec<(String, usize)>, svg_picture: bool) -> Row {
    let f = n.found;
    let mut row = Row {
        name: n.name.clone(),
        item: n.item.words(),
        outcome: Outcome::Added,
        reason: source(f),
        line: Some(f.line),
        outline: Some(ring.clone()),
        rect: None,
    };
    let replaced = |row: &mut Row| row.outcome = Outcome::Replaced;
    match &n.item {
        Item::Key(k) => match v.keys.iter_mut().find(|x| x.key == *k) {
            Some(x) => {
                x.outline = ring;
                replaced(&mut row);
            }
            None => v.keys.push(Key {
                key: k.clone(),
                pinned: false,
                outline: ring,
            }),
        },
        Item::Cap(ks) => match v.caps.iter_mut().find(|c| c.keys == *ks) {
            Some(c) => {
                c.outline = ring;
                replaced(&mut row);
            }
            None => v.caps.push(Cap {
                keys: ks.clone(),
                pinned: false,
                outline: ring,
                hole: None,
            }),
        },
        Item::CapHole(ks) => match v.caps.iter_mut().find(|c| c.keys == *ks) {
            Some(c) => {
                if c.hole.is_some() {
                    replaced(&mut row);
                }
                c.hole = Some(ring);
            }
            None => {
                return refused(f, &n.name, &row.item, format!("the view has no cap of {}", and(ks)));
            }
        },
        Item::Screen(d) => {
            let rect = match screen_box(&ring) {
                Ok(b) => b,
                Err(why) => return refused(f, &n.name, &row.item, why),
            };
            row.outline = None;
            row.rect = Some(rect);
            match v.screens.iter_mut().find(|s| s.display == *d) {
                Some(s) => {
                    s.rect = rect;
                    replaced(&mut row);
                }
                None => v.screens.push(Screen {
                    display: d.clone(),
                    rect,
                    rotate: 0,
                }),
            }
        }
        Item::Light(l) => {
            // the k-th shape of a light replaces its k-th placement, or adds one after its last
            let k = match lights.iter_mut().find(|(id, _)| id == l) {
                Some((_, c)) => {
                    *c += 1;
                    *c - 1
                }
                None => {
                    lights.push((l.clone(), 1));
                    0
                }
            };
            let at: Vec<usize> = (0..v.lights.len()).filter(|&i| v.lights[i].light == *l).collect();
            if let Some(&i) = at.get(k) {
                v.lights[i].outline = ring;
                replaced(&mut row);
            } else {
                let place = at.last().map_or(v.lights.len(), |&i| i + 1);
                v.lights.insert(
                    place,
                    Light {
                        light: l.clone(),
                        glow: DEFAULT_GLOW,
                        lit: None,
                        outline: ring,
                    },
                );
            }
        }
        Item::Move(p) => match v.moves.iter_mut().find(|m| m.to == *p) {
            Some(m) => {
                m.outline = ring;
                replaced(&mut row);
            }
            None => v.moves.push(Move {
                to: p.clone(),
                outline: ring,
            }),
        },
        Item::Hole(h) => {
            if svg_picture {
                return refused(
                    f,
                    &n.name,
                    &row.item,
                    "an SVG picture has no cutout to cut it in".to_owned(),
                );
            }
            let Some(cut) = v.picture.cutout.as_mut() else {
                return refused(
                    f,
                    &n.name,
                    &row.item,
                    "the picture has no cutout to cut it in".to_owned(),
                );
            };
            let have = cut.holes.len();
            if *h <= have {
                cut.holes[h - 1] = ring;
                replaced(&mut row);
            } else if *h == have + 1 {
                cut.holes.push(ring);
            } else {
                return refused(
                    f,
                    &n.name,
                    &row.item,
                    format!(
                        "the cutout has {have} hole{}: the next is hole-{}",
                        if have == 1 { "" } else { "s" },
                        have + 1
                    ),
                );
            }
        }
    }
    row
}

/// The view's items the drawing does not name: each a row left alone.
fn left_alone(v: &View, rows: &[Row], lights: &[(String, usize)]) -> Vec<Row> {
    let mut items: Vec<Item> = Vec::new();
    items.extend(v.screens.iter().map(|s| Item::Screen(s.display.clone())));
    items.extend(v.keys.iter().map(|k| Item::Key(k.key.clone())));
    for c in &v.caps {
        items.push(Item::Cap(c.keys.clone()));
        if c.hole.is_some() {
            items.push(Item::CapHole(c.keys.clone()));
        }
    }
    let mut out = Vec::new();
    let named = |name: &str| rows.iter().any(|r| r.name == name);
    let row = |item: &Item, why: &str| Row {
        name: item.name().unwrap_or_default(),
        item: item.words(),
        outcome: Outcome::LeftAlone,
        reason: why.to_owned(),
        line: None,
        outline: None,
        rect: None,
    };
    let unwritable = |item: &Item| {
        format!(
            "its name, {}, holds a character a shape's name cannot (letters, digits, `.` and `-` alone), so it is \
             neither imported nor exported",
            item.unwritable().join(", ")
        )
    };
    let push = |item: Item, out: &mut Vec<Row>| match item.name() {
        None => out.push(row(&item, &unwritable(&item))),
        Some(n) if !named(&n) => out.push(row(&item, "not in the drawing: kept as it was")),
        Some(_) => {}
    };
    for item in items {
        push(item, &mut out);
    }
    // a light's placements past those the drawing gives
    let mut seen: Vec<(String, usize)> = Vec::new();
    for l in &v.lights {
        let k = match seen.iter_mut().find(|(id, _)| *id == l.light) {
            Some((_, c)) => {
                *c += 1;
                *c
            }
            None => {
                seen.push((l.light.clone(), 1));
                1
            }
        };
        let item = Item::Light(l.light.clone());
        let given = lights.iter().find(|(id, _)| *id == l.light).map_or(0, |(_, c)| *c);
        if item.name().is_none() {
            out.push(row(&item, &unwritable(&item)));
        } else if k > given {
            let why = if given == 0 {
                "not in the drawing: kept as it was".to_owned()
            } else {
                format!("placement {k} of the light, past the drawing's {given}: kept as it was")
            };
            out.push(row(&item, &why));
        }
    }
    for m in &v.moves {
        push(Item::Move(m.to.clone()), &mut out);
    }
    let holes = v.picture.cutout.as_ref().map_or(0, |c| c.holes.len());
    for h in 1..=holes {
        push(Item::Hole(h), &mut out);
    }
    out
}
