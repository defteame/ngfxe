// SPDX-License-Identifier: MPL-2.0

//! Outlines imported from an SVG drawing and exported to one (`ngfxe_skin::v5::svg`): the drawing of every shape kind
//! (`fixtures/svg/import/outlines.svg`) imported into the open front of its package (`fixtures/svg/import/skin.json`),
//! its list and every outline written held to `fixtures/svg/import/expected.txt`; the other view and the items not
//! named kept; the same drawing imported again replacing what it added; and the view exported and imported back
//! unchanged.

#![allow(
    clippy::disallowed_methods,
    reason = "a test reads the repository's fixtures (the crate itself reads no file)"
)]

use std::path::{Path, PathBuf};

use ngfxe_skin::device::{Device, DeviceDisplay, DeviceKey, DeviceLight, DevicePose};
use ngfxe_skin::ring::Ring;
use ngfxe_skin::v5::svg::{self, Imported, Outcome};
use ngfxe_skin::v5::{Package, View};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/svg/import")
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(name)).unwrap()
}

/// The XY-1: a clamshell of two poses, its keypad open, its power key and sub display closed, its lid a switch.
fn xy1() -> Device {
    let keys = [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#", "up", "down", "select", "power",
    ];
    let mut d = Device {
        id: "xy1-0100".into(),
        product: "XY-1".into(),
        keys: keys
            .iter()
            .map(|k| DeviceKey {
                name: (*k).into(),
                functions: vec![],
                switch: false,
            })
            .collect(),
        displays: vec![
            DeviceDisplay {
                id: "main".into(),
                size: [128, 160],
                cell: DeviceDisplay::SQUARE,
            },
            DeviceDisplay {
                id: "sub".into(),
                size: [96, 64],
                cell: DeviceDisplay::SQUARE,
            },
        ],
        lights: ["display", "keypad", "torch"]
            .into_iter()
            .map(|id| DeviceLight {
                id: id.into(),
                group: None,
                part: None,
            })
            .collect(),
        poses: vec![
            DevicePose {
                id: "open".into(),
                displays: vec!["main".into()],
                keys: keys[..15].iter().map(|k| (*k).into()).collect(),
            },
            DevicePose {
                id: "closed".into(),
                displays: vec!["sub".into()],
                keys: vec!["power".into()],
            },
        ],
        ..Device::default()
    };
    d.keys.push(DeviceKey {
        name: "lid".into(),
        functions: vec![],
        switch: true,
    });
    d
}

fn package() -> Package {
    Package::parse(&String::from_utf8(read("skin.json")).unwrap()).unwrap()
}

/// The list and every outline (or box) written, as the golden file holds them.
fn golden(i: &Imported) -> String {
    let mut out = i.lines().join("\n");
    out.push_str("\n\n");
    for r in &i.rows {
        if let Some(o) = &r.outline {
            out.push_str(&format!("{} ({}): {}\n", r.name, r.item, o.text()));
        }
        if let Some(b) = r.rect {
            out.push_str(&format!("{} ({}): {b:?}\n", r.name, r.item));
        }
    }
    out
}

fn open_front(p: &Package) -> &View {
    &p.looks[0].views()[0]
}

#[test]
fn the_drawing_of_every_shape_kind_is_imported_as_its_list_says() {
    let p = package();
    let i = svg::import(&p, "plain/front@open", &read("outlines.svg"), [400, 800], &xy1()).unwrap();
    let got = golden(&i);
    let want = String::from_utf8(read("expected.txt")).unwrap().replace("\r\n", "\n");
    if got != want {
        let at = std::env::temp_dir().join("svg-import-expected.txt");
        std::fs::write(&at, &got).unwrap();
        panic!(
            "the import's list and outlines differ from expected.txt; this run's are in {}",
            at.display()
        );
    }
    assert!(i.refused());
    // the closed front, and everything of the open front no shape names, as they were
    assert_eq!(i.package.looks[0].views()[1], p.looks[0].views()[1]);
    let (old, new) = (open_front(&p), open_front(&i.package));
    for k in ["up", "down", "select"] {
        assert_eq!(new.key(k), old.key(k), "{k}");
    }
    assert!(new.key("2").unwrap().pinned, "a replaced key keeps its pin");
    assert_eq!(new.screens[0].rotate, old.screens[0].rotate);
    assert_eq!(new.lights[0].glow, 12, "a replaced placement keeps its glow");
    assert_eq!(new.lights[1].glow, 8, "an added one takes the default");
    // the package is written and read back as it is
    assert_eq!(Package::parse(&i.package.to_json()).unwrap(), i.package);
}

#[test]
fn imported_again_the_drawing_replaces_what_it_added() {
    let p = package();
    let svg_bytes = read("outlines.svg");
    let once = svg::import(&p, "plain/front@open", &svg_bytes, [400, 800], &xy1()).unwrap();
    let twice = svg::import(&once.package, "plain/front@open", &svg_bytes, [400, 800], &xy1()).unwrap();
    assert_eq!(twice.package, once.package);
    for (a, b) in once.rows.iter().zip(&twice.rows) {
        assert_eq!((&a.name, &a.outline, &a.rect), (&b.name, &b.outline, &b.rect));
        let again = match a.outcome {
            Outcome::Added => Outcome::Replaced,
            o => o,
        };
        assert_eq!(b.outcome, again, "{}", a.name);
    }
}

#[test]
fn a_view_exported_and_imported_back_is_unchanged() {
    let p = svg::import(
        &package(),
        "plain/front@open",
        &read("outlines.svg"),
        [400, 800],
        &xy1(),
    )
    .unwrap()
    .package;
    let e = svg::export(&p, "plain/front@open", [400, 800]).unwrap();
    assert!(e.notes.is_empty(), "{:?}", e.notes);
    let back = svg::import(&p, "plain/front@open", e.svg.as_bytes(), [400, 800], &xy1()).unwrap();
    assert!(!back.refused(), "{:#?}", back.lines());
    assert!(back.unknown.is_empty());
    assert!(
        back.rows.iter().all(|r| r.outcome == Outcome::Replaced),
        "{:#?}",
        back.lines()
    );
    assert_eq!(back.package, p);
    // without a light placed twice the drawing needs no namespace of Inkscape's, and passes as a picture
    let mut one = p.clone();
    if let ngfxe_skin::v5::Kind::Picture { views, .. } = &mut one.looks[0].kind {
        views[0].lights.truncate(1);
    }
    let e = svg::export(&one, "plain/front@open", [400, 800]).unwrap();
    assert!(!e.svg.contains("inkscape"));
    assert_eq!(svg::profile(e.svg.as_bytes()), Ok([400, 800]));
}

#[test]
fn what_makes_the_whole_import_impossible_is_said() {
    let p = package();
    let e = |view: &str, svg_text: &str| svg::import(&p, view, svg_text.as_bytes(), [400, 800], &xy1()).unwrap_err();
    let ok = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 800\"/>";
    assert_eq!(
        e("plain", ok),
        "`plain` names no view: a view is `<look>/<side>`, or `<look>/<side>@<pose>`"
    );
    assert_eq!(
        e("grey/front", ok),
        "the package has no look `grey`; its looks are plain"
    );
    assert_eq!(
        e("plain/back", ok),
        "the look `plain` has no view back; its views are front@open, front@closed"
    );
    assert_eq!(
        e(
            "plain/front@open",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1200 1960\"/>"
        ),
        "the SVG is 1200 × 1960; the picture is 400 × 800"
    );
    assert!(svg::import(&p, "plain/front@closed", ok.as_bytes(), [400, 800], &xy1()).is_ok());
}

/// Key 1 of the open front given `outline` (its JSON), exported and imported back: what comes back.
fn round_trip(outline: &str) -> Ring {
    let mut p = package();
    let ring = Ring::read(&serde_json::from_str(outline).unwrap()).unwrap();
    assert_eq!(ring.fault(), None, "{outline}");
    if let ngfxe_skin::v5::Kind::Picture { views, .. } = &mut p.looks[0].kind {
        views[0].keys[0].outline = ring;
    }
    let e = svg::export(&p, "plain/front@open", [400, 800]).unwrap();
    let back = svg::import(&p, "plain/front@open", e.svg.as_bytes(), [400, 800], &xy1()).unwrap();
    assert!(!back.refused(), "{:#?}", back.lines());
    open_front(&back.package).keys[0].outline.clone()
}

/// The outline comes back as it was written: every point, form, handle and `smooth`.
fn comes_back(outline: &str) {
    let ring = Ring::read(&serde_json::from_str(outline).unwrap()).unwrap();
    assert_eq!(round_trip(outline).text(), ring.text());
}

#[test]
fn a_smooth_point_whose_handles_are_not_in_line_comes_back_smooth() {
    // the editor keeps `smooth` as it was set; the drawing's tangents here meet at 25°
    comes_back(
        r#"[[100, 420], {"at": [130, 400], "in": [-10, 0], "out": [8, -4], "smooth": true}, [160, 420], [130, 460]]"#,
    );
}

#[test]
fn a_smooth_point_of_one_handle_beside_a_straight_side_comes_back_smooth() {
    // its handle 9° off the straight side it meets (nhl-4jx green's keys 1, 3, 4 and 6, npl-5's soft keys)
    comes_back(
        r#"[{"at": [100, 420], "out": [2, 0.3], "smooth": true}, {"at": [130, 425], "in": [-2, 0], "smooth": true},
            [130, 460], [100, 460]]"#,
    );
}

#[test]
fn a_point_not_smooth_whose_handles_are_in_line_comes_back_not_smooth() {
    // its tangents meet within 3° (2.9°), and it was left a corner of handles
    comes_back(r#"[[100, 420], {"at": [130, 400], "in": [-10, 0], "out": [10, 0.5]}, [160, 420], [130, 460]]"#);
}

#[test]
fn a_rounded_corner_of_a_large_radius_comes_back_where_it_was() {
    // corners barely turning, of radii of 170 and 260 px (npl-5's call key, moved up 800 px): each place is found again from its
    // tangent points, so they are written finely enough to give it back in hundredths
    comes_back(
        r#"[[149.38, 365.31], [160.68, 480.22], [162.92, 499.58], [192.84, 517.32], [230.02, 535.27],
            [268.82, 552.07], [299.88, 564.33], [318.31, 570.65], [299.76, 530.11], [271, 468.46, 259.66],
            [238.5, 424.6, 1.54], [193.77, 379.25, 171.25]]"#,
    );
}

#[test]
fn two_close_points_with_short_handles_come_back_as_they_are() {
    // 0.29 px apart, their handles 0.1 px (nhl-4jx green's left and right keys): above the import's 0.05 px, so kept
    comes_back(
        r#"[[100, 420], {"at": [189.59, 380.2], "in": [-6.02, 3.92], "out": [0.09, -0.05]},
            {"at": [189.82, 380.03], "in": [-0.08, 0.06]}, [200, 460], [100, 460]]"#,
    );
}

#[test]
fn smooth_marks_move_with_their_drawing_and_leave_a_point_moved_alone() {
    let marked =
        r#"[[100, 420], {"at": [130, 400], "in": [-10, 0], "out": [8, -4], "smooth": true}, [160, 420], [130, 460]]"#;
    let mut p = package();
    if let ngfxe_skin::v5::Kind::Picture { views, .. } = &mut p.looks[0].kind {
        views[0].keys[0].outline = Ring::read(&serde_json::from_str(marked).unwrap()).unwrap();
    }
    let svg_text = svg::export(&p, "plain/front@open", [400, 800]).unwrap().svg;
    assert!(svg_text.contains(" ngfxe:smooth=\"130 400\""), "{svg_text}");
    let back = |text: &str| {
        let i = svg::import(&p, "plain/front@open", text.as_bytes(), [400, 800], &xy1()).unwrap();
        open_front(&i.package).keys[0].outline.points()[1]
    };
    // the keys moved as a group in another editor: the mark moves with them
    let moved = svg_text.replace("<g id=\"keys\"", "<g id=\"keys\" transform=\"translate(10 0)\"");
    let p1 = back(&moved);
    assert_eq!((p1.at(), p1.smooth()), ([14000, 40000], true));
    // the point itself moved: its drawing decides, its tangents 25° apart
    let point = svg_text.replace("120 400 130 400 C 138 396", "120 400 131 400 C 138 396");
    assert_ne!(point, svg_text);
    let p1 = back(&point);
    assert_eq!((p1.at(), p1.smooth()), ([13100, 40000], false));
}
