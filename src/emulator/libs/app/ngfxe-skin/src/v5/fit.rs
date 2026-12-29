// SPDX-License-Identifier: MPL-2.0

//! A package against a phone's face ([`Device`]): whether it names the phone ([`Package::names`]), whether each of its
//! looks fits it ([`Package::fit`]: the face's names, its poses, its displays' proportions; a look not offered for a
//! phone it does not fit), and whether the phones its `fits` lists are known and of one face
//! ([`Package::check_faces`]), in the check's words ([`Report`]).

use super::check::{ASPECT_TOLERANCE, aspect_off};
use super::{Kind, Look, Package, Side, View};
use crate::check::{About, Place, Report, ShapeKind};
use crate::device::{Device, DevicePose};

/// Whether one look fits a phone, and why not ([`Package::fit`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookFit {
    /// The look's id.
    pub look: String,
    /// Whether the phone is offered it: no error, and a kind this ngfxe draws (a model look is not, yet: it is skipped
    /// and named).
    pub offered: bool,
    /// Its errors (not offered for that phone) and notes.
    pub report: Report,
}

/// Whether two faces are one: the same keys, displays, lights, poses and parts (one body sold under two designators).
fn same_face(a: &Device, b: &Device) -> bool {
    a.keys == b.keys && a.displays == b.displays && a.lights == b.lights && a.poses == b.poses && a.parts == b.parts
}

/// The phone's name in a message: `the RH-20`.
fn phone(d: &Device) -> String {
    format!("the {}", d.product)
}

/// A look in a note: its title, else its id.
fn named(l: &Look) -> &str {
    if l.title.trim().is_empty() { &l.id } else { &l.title }
}

/// Names in a note: `a, b and c`.
fn and_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl Package {
    /// Whether the package names the phone `d`: its designator in `fits`, or `fits` is `["*"]`. An accessory is never
    /// named.
    #[must_use]
    pub fn names(&self, d: &Device) -> bool {
        !d.accessory && (self.fits_any() || self.fits.contains(&d.product))
    }

    /// Whether the phones `fits` lists are known to this ngfxe and of one face: `face_of` gives a designator's face,
    /// `None` for a phone this ngfxe does not know. `["*"]` names no phone and is not held here.
    #[must_use]
    pub fn check_faces(&self, face_of: impl Fn(&str) -> Option<Device>) -> Report {
        let mut r = Report::default();
        let mut faces: Vec<(&str, Device)> = Vec::new();
        for d in self.fits.iter().filter(|d| *d != "*") {
            match face_of(d) {
                None => r.error_at(
                    Place::package("fits"),
                    format!("`fits` names `{d}`, a phone this ngfxe does not know"),
                ),
                Some(face) => faces.push((d, face)),
            }
        }
        if let Some((first, a)) = faces.first() {
            for (d, b) in &faces[1..] {
                if !same_face(a, b) {
                    r.error_at(
                        Place::package("fits"),
                        format!(
                            "`fits` names {first} and {d}, which are not one phone: a package fits phones of one face"
                        ),
                    );
                }
            }
        }
        r
    }

    /// Whether each look fits the phone `d`, a [`LookFit`] per look in the package's order: its errors (the phone not
    /// named; a name the face lacks; a pose it lacks, or not given; a display of other proportions or not seen in the
    /// view's pose; a key not reached in it; a part it cannot wear) and its notes (what no view places).
    #[must_use]
    #[inline(never)]
    pub fn fit(&self, d: &Device) -> Vec<LookFit> {
        self.looks
            .iter()
            .enumerate()
            .map(|(li, l)| self.fit_look(li, l, d))
            .collect()
    }

    fn fit_look(&self, li: usize, l: &Look, d: &Device) -> LookFit {
        let mut r = Report::default();
        if !self.names(d) {
            r.error_at(
                Place::package("fits"),
                format!("it fits {}, not {}", self.fits.join(", "), phone(d)),
            );
            return LookFit {
                look: l.id.clone(),
                offered: false,
                report: r,
            };
        }
        for part in l.wears() {
            if !d.parts.iter().any(|p| p.id == *part) {
                r.error_at(
                    Place::skin(li).field("wears"),
                    format!("the look `{}` wears `{part}`, which {} cannot wear", l.id, phone(d)),
                );
            }
        }
        let mut drawn = true;
        match &l.kind {
            Kind::Picture { views, .. } => fit_picture(&mut r, li, l, views, d),
            Kind::Generic { .. } => {}
            Kind::Model { .. } => {
                drawn = false;
                r.note_about(
                    Place::skin(li),
                    About::Model,
                    format!(
                        "{} is a 3D model. This ngfxe does not draw 3D models, so it is left out.",
                        named(l)
                    ),
                );
            }
        }
        LookFit {
            look: l.id.clone(),
            offered: drawn && r.is_ok(),
            report: r,
        }
    }
}

/// A pose of the phone by its name.
fn pose<'d>(d: &'d Device, name: &str) -> Option<&'d DevicePose> {
    d.poses.iter().find(|p| p.id == name)
}

/// The phone's poses (`closed, open`).
fn pose_words(d: &Device) -> String {
    d.poses.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")
}

fn fit_picture(r: &mut Report, li: usize, l: &Look, views: &[View], d: &Device) {
    let several = d.poses.len() > 1;
    let mut placed_keys: Vec<&str> = Vec::new();
    let mut placed_lights: Vec<&str> = Vec::new();
    let mut placed_displays: Vec<&str> = Vec::new();
    for (vi, v) in views.iter().enumerate() {
        let at = format!("look `{}`, view `{}`: ", l.id, v.name());
        let view = Place::view(li, vi);
        // the view's poses as the phone has them (none on a phone of one pose)
        let mut poses: Vec<&DevicePose> = Vec::new();
        if several {
            if v.poses.is_empty() {
                r.error_at(
                    view.field("pose"),
                    format!(
                        "{at}{} has the poses {}: the view names which it shows",
                        phone(d),
                        pose_words(d)
                    ),
                );
            }
            if v.scale.is_none() {
                r.error_at(
                    view.field("scale"),
                    format!(
                        "{at}{} has several poses: each view gives its `scale`, so that they line up",
                        phone(d)
                    ),
                );
            }
            for p in &v.poses {
                match pose(d, p) {
                    Some(dp) => poses.push(dp),
                    None => r.error_at(
                        view.field("pose"),
                        format!("{at}{} has no pose `{p}`; its poses are {}", phone(d), pose_words(d)),
                    ),
                }
            }
        } else if !v.poses.is_empty() {
            r.error_at(
                view.field("pose"),
                format!("{at}{} has one pose: a view names none", phone(d)),
            );
        }
        for (n, s) in v.screens.iter().enumerate() {
            let place = view.shape(ShapeKind::Screen, n);
            let Some(display) = d.displays.iter().find(|x| x.id == s.display) else {
                let all: Vec<&str> = d.displays.iter().map(|x| x.id.as_str()).collect();
                r.error_at(
                    place,
                    format!(
                        "{at}{} has no display `{}`; its displays are {}",
                        phone(d),
                        s.display,
                        all.join(", ")
                    ),
                );
                continue;
            };
            placed_displays.push(&display.id);
            // a quarter turn lays the display's columns down the picture
            let turned = s.rotate % 180 == 90;
            let [c, rows] = display.size;
            let [across, down] = display.area();
            let (shape, area) = if turned {
                ([rows, c], [down, across])
            } else {
                ([c, rows], [across, down])
            };
            let off = aspect_off(s.rect, area);
            if off > ASPECT_TOLERANCE {
                let [w, h] = display.cell;
                let cells = if w == h {
                    String::new()
                } else {
                    format!(", its cells {w} wide and {h} high,")
                };
                r.error_at(
                    place,
                    format!(
                        "{at}the display `{}` is {} x {}{cells} and its box {} x {} ({:.1} % off its proportions; \
                         {:.0} % at most)",
                        display.id,
                        shape[0],
                        shape[1],
                        s.rect[2],
                        s.rect[3],
                        off * 100.0,
                        ASPECT_TOLERANCE * 100.0
                    ),
                );
            }
            for p in &poses {
                if !p.displays.contains(&display.id) {
                    r.error_at(
                        place,
                        format!("{at}the display `{}` is not seen in the pose `{}`", display.id, p.id),
                    );
                }
            }
        }
        for (n, k) in v.keys.iter().enumerate() {
            let place = view.shape(ShapeKind::Key, n);
            match d.keys.iter().find(|x| x.name == k.key) {
                Some(x) if x.switch => r.error_at(
                    place,
                    format!("{at}`{}` is a switch: a view names a pose, not a switch", k.key),
                ),
                Some(x) => {
                    // a keyboard by itself is no part of the whole phone
                    if v.side != Side::Keyboard {
                        placed_keys.push(&x.name);
                    }
                    for p in &poses {
                        if !p.keys.contains(&x.name) {
                            r.error_at(
                                place,
                                format!("{at}the key `{}` cannot be reached in the pose `{}`", k.key, p.id),
                            );
                        }
                    }
                }
                None => {
                    let all: Vec<&str> = d.keys.iter().filter(|x| !x.switch).map(|x| x.name.as_str()).collect();
                    r.error_at(
                        place,
                        format!(
                            "{at}{} has no key `{}`; its keys are {}",
                            phone(d),
                            k.key,
                            all.join(", ")
                        ),
                    );
                }
            }
        }
        for (n, light) in v.lights.iter().enumerate() {
            let place = view.shape(ShapeKind::Light, n);
            let id = light.light.as_str();
            let Some(x) = d.lights.iter().find(|x| x.id == id) else {
                let all: Vec<&str> = d.lights.iter().map(|x| x.id.as_str()).collect();
                r.error_at(
                    place,
                    format!(
                        "{at}{} has no light `{id}`; its lights are {}",
                        phone(d),
                        all.join(", ")
                    ),
                );
                continue;
            };
            placed_lights.push(id);
            if let Some(group) = &x.group
                && v.lights.iter().any(|o| o.light == *group)
            {
                r.error_at(
                    place,
                    format!("{at}the light `{id}` is placed by itself and through its group `{group}`"),
                );
            }
            if let Some(part) = &x.part
                && !l.wears().contains(part)
            {
                r.error_at(
                    place,
                    format!("{at}the light `{id}` is the part `{part}`'s: the look does not wear it"),
                );
            }
        }
        for (n, m) in v.moves.iter().enumerate() {
            let place = view.shape(ShapeKind::Move, n);
            if !several {
                r.error_at(
                    place,
                    format!("{at}{} has one pose: there is no pose `{}` to move to", phone(d), m.to),
                );
            } else if pose(d, &m.to).is_none() {
                r.error_at(
                    place,
                    format!(
                        "{at}a move leads to `{}`; {} has the poses {}",
                        m.to,
                        phone(d),
                        pose_words(d)
                    ),
                );
            }
        }
    }
    fit_poses(r, li, l, views, d);
    // what no view places: said
    let skin = Place::skin(li);
    let loose: Vec<&str> = d
        .keys
        .iter()
        .filter(|k| !k.switch && !placed_keys.contains(&k.name.as_str()))
        .map(|k| k.name.as_str())
        .collect();
    if !loose.is_empty() {
        let (keys, them) = if loose.len() == 1 {
            ("key", "it")
        } else {
            ("keys", "them")
        };
        r.note_about(
            skin,
            About::Keys(loose.iter().copied().map(str::to_owned).collect()),
            format!(
                "{} has no place for the {keys} {}. The phone's menu still offers {them}.",
                named(l),
                and_list(&loose)
            ),
        );
    }
    for display in d.displays.iter().skip(1) {
        if !placed_displays.contains(&display.id.as_str()) {
            r.note_about(
                skin,
                About::Display(display.id.clone()),
                format!("No view of {} shows the display {}.", named(l), display.id),
            );
        }
    }
    for x in &d.lights {
        // the display's light needs no placing: the screen is dimmed by it; a part's lights only on a look that wears
        // the part (no other may place them)
        let worn = x.part.as_ref().is_none_or(|p| l.wears().contains(p));
        if x.id != "display" && x.group.is_none() && worn && !placed_lights.contains(&x.id.as_str()) {
            r.note_about(
                skin,
                About::Light(x.id.clone()),
                format!("No view of {} shows the light {}.", named(l), x.id),
            );
        }
    }
}

/// In each pose: a front view of it, and the main display placed by a view of it where the pose shows the display.
fn fit_poses(r: &mut Report, li: usize, l: &Look, views: &[View], d: &Device) {
    let Some(main) = d.displays.first() else { return };
    let skin = Place::skin(li).field("views");
    let poses: Vec<(&str, bool)> = if d.poses.len() > 1 {
        d.poses
            .iter()
            .map(|p| (p.id.as_str(), p.displays.contains(&main.id)))
            .collect()
    } else {
        vec![("", true)]
    };
    for (p, shows) in poses {
        let of: Vec<&View> = views.iter().filter(|v| p.is_empty() || v.in_pose(p)).collect();
        if !p.is_empty() && !of.iter().any(|v| v.side == Side::Front) {
            r.note_about(
                skin,
                About::Pose(p.to_owned()),
                format!(
                    "{} has no front view of the pose {p}. It is not offered while the phone is {p}.",
                    named(l)
                ),
            );
        }
        let placed = of.iter().any(|v| v.screens.iter().any(|s| s.display == main.id));
        if shows && !placed {
            r.error_at(
                skin,
                if p.is_empty() {
                    format!("the look `{}` shows the display `{}` in no view", l.id, main.id)
                } else {
                    format!(
                        "the look `{}` shows the display `{}` in no view of the pose `{p}`",
                        l.id, main.id
                    )
                },
            );
        }
    }
}
