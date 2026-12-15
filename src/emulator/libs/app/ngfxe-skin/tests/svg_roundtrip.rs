// SPDX-License-Identifier: MPL-2.0

//! The round trip through SVG on every built-in outline (`docs/formats/skin.md#outlines-from-svg`):
//! each view of each built-in package exported as an SVG drawing and imported back, every outline compared with its
//! own: every outline comes back as it was written (its points' count, forms, handles, `smooth` and every number), but
//! rh-37 blue's `left` and `right`, whose 4 handles under 0.05 px the import leaves out by its rule (other editors write
//! such handles as noise); and no drawing moves more than 0.0001 px.

use ngfxe_skin::convert;
use ngfxe_skin::device::{Device, DeviceDisplay, DeviceKey, DeviceLight, DevicePose};
use ngfxe_skin::ring::{Point, Ring};
use ngfxe_skin::v5::svg::{self, Outcome};
use ngfxe_skin::v5::{Package, View};

mod support;

/// A face holding every name the package uses: what the round trip needs (the names' check is not its subject).
fn face_of(p: &Package) -> Device {
    let mut d = Device {
        product: p.fits.first().cloned().unwrap_or_default(),
        ..Device::default()
    };
    let views = p.looks.iter().flat_map(|l| l.views());
    for v in views {
        let keys = v
            .keys
            .iter()
            .map(|k| k.key.clone())
            .chain(v.caps.iter().flat_map(|c| c.keys.clone()));
        for k in keys {
            if !d.keys.iter().any(|x| x.name == k) {
                d.keys.push(DeviceKey {
                    name: k,
                    functions: vec![],
                    switch: false,
                });
            }
        }
        for s in &v.screens {
            if !d.displays.iter().any(|x| x.id == s.display) {
                d.displays.push(DeviceDisplay {
                    id: s.display.clone(),
                    size: [1, 1],
                    cell: DeviceDisplay::SQUARE,
                });
            }
        }
        for l in &v.lights {
            if !d.lights.iter().any(|x| x.id == l.light) {
                d.lights.push(DeviceLight {
                    id: l.light.clone(),
                    group: None,
                    part: None,
                });
            }
        }
        for pose in v.poses.iter().chain(v.moves.iter().map(|m| &m.to)) {
            if !d.poses.iter().any(|x| x.id == *pose) {
                d.poses.push(DevicePose {
                    id: pose.clone(),
                    displays: vec![],
                    keys: vec![],
                });
            }
        }
    }
    d
}

/// A view's outlines, each with its place: keys, caps, caps' holes, lights, moves, the cutout's holes.
fn outlines(v: &View) -> Vec<(String, Ring)> {
    let mut out: Vec<(String, Ring)> = Vec::new();
    out.extend(v.keys.iter().map(|k| (format!("key:{}", k.key), k.outline.clone())));
    for c in &v.caps {
        out.push((format!("cap:{}", c.keys.join("_")), c.outline.clone()));
        out.extend(
            c.hole
                .iter()
                .map(|h| (format!("caphole:{}", c.keys.join("_")), h.clone())),
        );
    }
    out.extend(
        v.lights
            .iter()
            .map(|l| (format!("light:{}", l.light), l.outline.clone())),
    );
    out.extend(v.moves.iter().map(|m| (format!("move:{}", m.to), m.outline.clone())));
    out.extend(
        v.picture
            .cutout
            .iter()
            .flat_map(|c| c.holes.iter())
            .enumerate()
            .map(|(i, h)| (format!("hole:{}", i + 1), h.clone())),
    );
    out
}

/// A point's form: its kind, which handles it has, whether it is smooth.
fn form(p: &Point) -> (u8, bool, bool, bool) {
    match p {
        Point::Corner(_) => (0, false, false, false),
        Point::Rounded { .. } => (1, false, false, false),
        Point::Curve(_) => (2, p.has_in(), p.has_out(), p.smooth()),
    }
}

/// `b` turned to start where `a` does where that gives `a`'s structure (an exported ring may start at another point).
fn aligned(a: &Ring, b: &Ring) -> Ring {
    let n = b.len();
    for s in 0..n {
        let turned = Ring::new(b.points().iter().cycle().skip(s).take(n).copied().collect());
        if same_structure(a, &turned) {
            return turned;
        }
    }
    b.clone()
}

fn same_structure(a: &Ring, b: &Ring) -> bool {
    a.len() == b.len() && a.points().iter().zip(b.points()).all(|(p, q)| form(p) == form(q))
}

#[test]
fn every_built_in_outline_comes_back_from_svg_as_it_was_written() {
    let (mut total, mut same, mut identical, mut farthest) = (0usize, 0usize, 0usize, 0.0f64);
    let (mut changed, mut which): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for folder in support::built_in() {
        let p = &folder.package;
        let face = face_of(p);
        for look in &p.looks {
            for v in look.views() {
                let view = format!("{}/{}", look.id, v.name());
                let size = svg::picture_size(&folder, &view).unwrap_or_else(|e| panic!("{view}: {e}"));
                let e = svg::export(p, &view, size).unwrap();
                assert!(e.notes.is_empty(), "{}/{view}: {:?}", p.id, e.notes);
                let back = svg::import(p, &view, e.svg.as_bytes(), size, &face).unwrap();
                assert!(
                    back.rows.iter().all(|r| r.outcome == Outcome::Replaced) && back.unknown.is_empty(),
                    "{}/{view}: {:#?}",
                    p.id,
                    back.lines()
                );
                let (li, vi) = svg::find_view(&back.package, &view).unwrap();
                let after = outlines(&back.package.looks[li].views()[vi]);
                let before = outlines(v);
                assert_eq!(before.len(), after.len(), "{}/{view}", p.id);
                for ((what, a), (_, b)) in before.iter().zip(&after) {
                    total += 1;
                    let b = aligned(a, b);
                    let d = convert::distance(&convert::draw(a), &convert::draw(&b));
                    farthest = farthest.max(d);
                    if *a != b {
                        which.push(format!("{}/{view}/{what}", p.id));
                    }
                    if same_structure(a, &b) {
                        same += 1;
                        if *a == b {
                            identical += 1;
                        } else {
                            changed.push(format!("{}/{view}/{what}: numbers ({d:.4} px)", p.id));
                        }
                    } else {
                        changed.push(format!("{}/{view}/{what}: structure ({d:.4} px)", p.id));
                    }
                }
            }
        }
    }
    let summary = format!(
        "{total} outlines: {same} keep their structure, {identical} every number; the farthest drawing moved \
         {farthest:.9} px\n{}",
        changed.join("\n")
    );
    assert!(total > 0, "{summary}");
    assert_eq!(which, SHORT_HANDLES, "{summary}");
    let kept = total - SHORT_HANDLES.len();
    assert_eq!((same, identical), (kept, kept), "{summary}");
    assert!(farthest < 0.000_1, "{summary}");
}

/// The outlines whose handles under 0.05 px the import leaves out: by its rule, they come back without them.
const SHORT_HANDLES: [&str; 2] = ["rh-37/blue/front/key:left", "rh-37/blue/front/key:right"];
