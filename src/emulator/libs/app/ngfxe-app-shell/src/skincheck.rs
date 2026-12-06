// SPDX-License-Identifier: MPL-2.0

//! A skin manifest checked as an editor keeps it (`Command::SkinCheck`, both hosts' rule), neither written nor used:
//! read by the format's reader and checked as `ngfxe skin check` checks a manifest (its own faults, the phones its
//! `fits` lists against this ngfxe's faces, then each look fitted to every registered board the package names), each
//! finding where it points (`ngfxe_skin::check::Place`: the look by its index in `skin`); and each picture view's rows
//! against one board's face, the checklist an editor shows.

use ngfxe_app_proto::protocol::{
    SkinAbout, SkinAboutKind, SkinChecked, SkinFaceRow, SkinFinding, SkinRowKind, SkinRowState, SkinShapeAt,
    SkinShapeKind, SkinViewRows,
};
use ngfxe_catalogue::CATALOGUE;
use ngfxe_skin::Device;
use ngfxe_skin::v5::{About, Kind, Line, Package, Place, Report, ShapeKind, View};

/// The manifest `text` checked, its views' rows against the face of `board`, else of the running phone's board
/// `running` where the package names it, else of the first registered board it names. A text that is not a manifest of
/// this format is one error (the reader's) and no rows.
///
/// # Errors
/// `board` is given and not registered, or the catalogue gives it no face.
pub fn checked(text: &str, board: Option<&str>, running: Option<&str>) -> Result<SkinChecked, String> {
    let given = board.map(device_of).transpose()?;
    let p = match Package::parse(text) {
        Ok(p) => p,
        Err(words) => {
            return Ok(SkinChecked {
                findings: vec![SkinFinding {
                    words,
                    error: true,
                    ..SkinFinding::default()
                }],
                ..SkinChecked::default()
            });
        }
    };
    let registered = registered();
    let named: Vec<Device> = registered.iter().filter(|d| p.names(d)).cloned().collect();
    let mut errors: Vec<SkinFinding> = Vec::new();
    let mut notes: Vec<SkinFinding> = Vec::new();
    add(&mut errors, &mut notes, &p.check());
    add(&mut errors, &mut notes, &p.check_faces(|d| face_of(&registered, d)));
    // each look on every board the package names (a given board it does not name, too: why it does not fit)
    let given_apart = given.as_ref().filter(|g| !named.iter().any(|d| d.id == g.id));
    for d in named.iter().chain(given_apart) {
        for fit in p.fit(d) {
            add(&mut errors, &mut notes, &fit.report);
        }
    }
    let face = given
        .or_else(|| running.and_then(|r| named.iter().find(|d| d.id == r).cloned()))
        .or_else(|| named.into_iter().next());
    let views = face.as_ref().map(|d| rows_of(&p, d)).unwrap_or_default();
    errors.extend(notes);
    Ok(SkinChecked {
        findings: errors,
        board: face.map(|d| d.id),
        views,
    })
}

/// The registered boards with a face, in the catalogue's order, as a skin knows them.
#[must_use]
pub fn registered() -> Vec<Device> {
    CATALOGUE
        .boards()
        .filter_map(|b| ngfxe_catalogue::face::board_face(&CATALOGUE, b).ok())
        .map(|f| crate::skin::device_of(&f))
        .collect()
}

/// The face of the phone a package's `fits` names by `designator`: the first registered board of that product.
#[must_use]
pub fn face_of(registered: &[Device], designator: &str) -> Option<Device> {
    registered.iter().find(|d| d.product == designator).cloned()
}

/// The registered board `id` as a skin knows it.
fn device_of(id: &str) -> Result<Device, String> {
    crate::face::catalogue_face(id).map(|f| crate::skin::device_of(&f))
}

/// Appends a report's errors and notes, each where it points, after those already there (a line already reported at the
/// same place is not repeated).
fn add(errors: &mut Vec<SkinFinding>, notes: &mut Vec<SkinFinding>, r: &Report) {
    let lines = r.errors.iter().enumerate().map(|(i, w)| (w, Line::Error(i), true));
    let lines = lines.chain(r.notes.iter().enumerate().map(|(i, w)| (w, Line::Note(i), false)));
    for (words, line, error) in lines {
        let f = finding(words, error, r.place_of(line), r.about_of(line));
        let to = if error { &mut *errors } else { &mut *notes };
        if !to.contains(&f) {
            to.push(f);
        }
    }
}

/// A line of a report on the wire: its words, error or note, where it points, and what a note of the fit is about.
fn finding(words: &str, error: bool, p: Place, about: Option<&About>) -> SkinFinding {
    SkinFinding {
        words: words.to_owned(),
        error,
        skin: p.skin.map(index),
        view: p.view.map(index),
        shape: p.shape.map(|(kind, i)| SkinShapeAt {
            kind: match kind {
                ShapeKind::Key => SkinShapeKind::Key,
                ShapeKind::Cap => SkinShapeKind::Cap,
                ShapeKind::Light => SkinShapeKind::Light,
                ShapeKind::Move => SkinShapeKind::Move,
                ShapeKind::Screen => SkinShapeKind::Screen,
                ShapeKind::Hole => SkinShapeKind::Hole,
                ShapeKind::Frame => SkinShapeKind::Frame,
            },
            index: index(i),
        }),
        field: p.field.map(str::to_owned),
        about: about.map(about_of),
    }
}

/// What a note of the fit is about, on the wire.
fn about_of(a: &About) -> SkinAbout {
    let (kind, names) = match a {
        About::Keys(keys) => (SkinAboutKind::Keys, keys.clone()),
        About::Display(id) => (SkinAboutKind::Display, vec![id.clone()]),
        About::Light(id) => (SkinAboutKind::Light, vec![id.clone()]),
        About::Pose(id) => (SkinAboutKind::Pose, vec![id.clone()]),
        About::Model => (SkinAboutKind::Model, Vec::new()),
    };
    SkinAbout { kind, names }
}

/// An index on the wire (a manifest's lists are far shorter than `u32::MAX`).
fn index(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

/// Each picture view's rows against `d`'s face, in the manifest's order.
fn rows_of(p: &Package, d: &Device) -> Vec<SkinViewRows> {
    let mut out = Vec::new();
    for (li, l) in p.looks.iter().enumerate() {
        let Kind::Picture { views, .. } = &l.kind else {
            continue;
        };
        for (vi, v) in views.iter().enumerate() {
            out.push(SkinViewRows {
                skin: index(li),
                view: index(vi),
                rows: rows(v, d),
            });
        }
    }
    out
}

/// A view's rows against `d`'s face: its displays, its keys (a switch is a pose, not a key), its lights by group (a
/// light alone is its own group; a light of a group gets its own row where the view places it by itself; the display's
/// light needs no entry since it dims the screen) and, where it has several, its poses, each with its state on the view
/// and the shapes that place it; then each name the view places that the face lacks (not on this phone).
fn rows(v: &View, d: &Device) -> Vec<SkinFaceRow> {
    let mut out = Vec::new();
    // the displays, each by the screens that name it
    let screens: Vec<&str> = v.screens.iter().map(|s| s.display.as_str()).collect();
    for x in &d.displays {
        let shapes = indices(&screens, |s| *s == x.id);
        out.push(row(SkinRowKind::Display, &x.id, None, shapes));
    }
    foreign(&mut out, SkinRowKind::Display, &screens, |s| {
        Some(*s).filter(|s| !d.displays.iter().any(|x| x.id == *s))
    });
    // the keys, each by the entries that name it
    let keys: Vec<&str> = v.keys.iter().map(|k| k.key.as_str()).collect();
    let placed: Vec<Option<usize>> = keys
        .iter()
        .map(|n| d.keys.iter().position(|k| k.name == *n && !k.switch))
        .collect();
    for (ki, k) in d.keys.iter().enumerate().filter(|(_, k)| !k.switch) {
        let shapes = indices(&placed, |p| *p == Some(ki));
        out.push(row(SkinRowKind::Key, &k.name, k.functions.first().cloned(), shapes));
    }
    let names: Vec<Option<&str>> = keys
        .iter()
        .zip(&placed)
        .map(|(n, p)| p.is_none().then_some(*n))
        .collect();
    foreign(&mut out, SkinRowKind::Key, &names, |n| *n);
    // the lights: each group (a light alone is its own), as the fit names what no view places; a light of a group gets
    // its own row only where the view places it by itself
    let lights: Vec<&str> = v.lights.iter().map(|l| l.light.as_str()).collect();
    for l in d.lights.iter().filter(|l| l.id != "display") {
        let shapes = indices(&lights, |id| *id == l.id);
        if l.group.is_none() || !shapes.is_empty() {
            out.push(row(SkinRowKind::Light, &l.id, None, shapes));
        }
    }
    foreign(&mut out, SkinRowKind::Light, &lights, |id| {
        Some(*id).filter(|id| !d.lights.iter().any(|l| l.id == *id))
    });
    // the poses, where the face has several: the view shows each or not
    if d.poses.len() > 1 {
        for p in &d.poses {
            let mut r = row(SkinRowKind::Pose, &p.id, None, Vec::new());
            if v.poses.contains(&p.id) {
                r.state = SkinRowState::Placed;
            }
            out.push(r);
        }
        let poses: Vec<&str> = v.poses.iter().map(String::as_str).collect();
        foreign(&mut out, SkinRowKind::Pose, &poses, |p| {
            Some(*p).filter(|p| !d.poses.iter().any(|x| x.id == *p))
        });
        for r in out.iter_mut().filter(|r| r.kind == SkinRowKind::Pose) {
            r.shapes.clear();
        }
    }
    out
}

/// The face's row of `name`, its state by how many shapes place it.
fn row(kind: SkinRowKind, name: &str, function: Option<String>, shapes: Vec<u32>) -> SkinFaceRow {
    SkinFaceRow {
        kind,
        name: name.to_owned(),
        function,
        state: match shapes.len() {
            0 => SkinRowState::Unplaced,
            1 => SkinRowState::Placed,
            _ => SkinRowState::Twice,
        },
        shapes,
    }
}

/// The indices of `items` that `f` holds for, on the wire.
fn indices<T>(items: &[T], f: impl Fn(&T) -> bool) -> Vec<u32> {
    items
        .iter()
        .enumerate()
        .filter(|(_, x)| f(x))
        .map(|(i, _)| index(i))
        .collect()
}

/// A row for each name the view places that the face lacks (`lacks` gives an item's name where the face lacks it), with
/// the shapes that place it.
fn foreign<T>(out: &mut Vec<SkinFaceRow>, kind: SkinRowKind, items: &[T], lacks: impl Fn(&T) -> Option<&str>) {
    for (i, item) in items.iter().enumerate() {
        let Some(name) = lacks(item) else { continue };
        match out
            .iter_mut()
            .find(|r| r.kind == kind && r.state == SkinRowState::NotOnPhone && r.name == name)
        {
            Some(r) => r.shapes.push(index(i)),
            None => out.push(SkinFaceRow {
                kind,
                name: name.to_owned(),
                function: None,
                state: SkinRowState::NotOnPhone,
                shapes: vec![index(i)],
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_proto::protocol::{SkinFaceRow, SkinFinding, SkinRowKind, SkinRowState, SkinShapeAt, SkinShapeKind};
    use serde_json::{Value, json};

    /// The registered boards with a face that `p` names, in the catalogue's order, as devices.
    fn named(p: &Package) -> Vec<Device> {
        registered().into_iter().filter(|d| p.names(d)).collect()
    }

    /// The built-in package the tests change, as JSON: the first that names more than one registered board and whose
    /// first view places the key `5`.
    fn package() -> Value {
        crate::skin::BUILTIN
            .iter()
            .map(|b| serde_json::from_str::<Value>(b.manifest).unwrap())
            .find(|v| {
                let places_5 = v["looks"][0]["views"][0]["keys"]
                    .as_array()
                    .is_some_and(|o| o.iter().any(|k| k["key"] == "5"));
                places_5 && named(&Package::parse(&v.to_string()).unwrap()).len() > 1
            })
            .expect("a built-in package that names several boards and places the key `5`")
    }

    /// What `ngfxe skin check` reports as `p`'s errors: its own, its phones', then each look's on every registered
    /// board it names (each line once).
    fn cli_errors(p: &Package) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let all = registered();
        let fits = named(p)
            .iter()
            .flat_map(|d| p.fit(d))
            .flat_map(|f| f.report.errors)
            .collect::<Vec<_>>();
        let lines = p
            .check()
            .errors
            .into_iter()
            .chain(p.check_faces(|d| face_of(&all, d)).errors)
            .chain(fits);
        for e in lines {
            if !out.contains(&e) {
                out.push(e);
            }
        }
        out
    }

    /// The board ids the package the tests change names.
    fn boards() -> Vec<String> {
        named(&Package::parse(&package().to_string()).unwrap())
            .into_iter()
            .map(|d| d.id)
            .collect()
    }

    fn check(v: &Value, board: Option<&str>, running: Option<&str>) -> SkinChecked {
        checked(&v.to_string(), board, running).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The finding whose words hold `words`.
    fn finding<'c>(c: &'c SkinChecked, words: &str) -> &'c SkinFinding {
        c.findings
            .iter()
            .find(|f| f.words.contains(words))
            .unwrap_or_else(|| panic!("{words:?} not among {:#?}", c.findings))
    }

    /// The first view's row of the key `name`.
    fn key_row<'c>(c: &'c SkinChecked, name: &str) -> &'c SkinFaceRow {
        c.views[0]
            .rows
            .iter()
            .find(|r| r.kind == SkinRowKind::Key && r.name == name)
            .unwrap_or_else(|| panic!("no row of the key {name} in {:#?}", c.views[0].rows))
    }

    /// The index of the first view's entry of the key `name`.
    fn key_at(v: &Value, name: &str) -> usize {
        v["looks"][0]["views"][0]["keys"]
            .as_array()
            .unwrap()
            .iter()
            .position(|o| o["key"] == name)
            .unwrap_or_else(|| panic!("no entry of {name}"))
    }

    #[test]
    fn a_built_in_package_checks_clean_with_a_row_for_each_of_its_faces_keys() {
        let c = check(&package(), None, None);
        assert!(c.findings.iter().all(|f| !f.error), "{:#?}", c.findings);
        assert_eq!(c.board, boards().first().cloned());
        let five = key_row(&c, "5");
        assert_eq!(five.state, SkinRowState::Placed);
        assert_eq!(five.shapes, [u32::try_from(key_at(&package(), "5")).unwrap()]);
        assert!(
            c.views[0]
                .rows
                .iter()
                .any(|r| r.kind == SkinRowKind::Display && r.name == "main")
        );
    }

    #[test]
    fn a_note_of_the_fit_carries_what_it_is_about_for_the_editor_to_word() {
        // a built-in picture places none of the plugs: one note for its look, the keys by name
        let c = check(&package(), None, None);
        let f = c
            .findings
            .iter()
            .find(|f| f.about.as_ref().is_some_and(|a| a.kind == SkinAboutKind::Keys))
            .unwrap_or_else(|| panic!("no note of keys among {:#?}", c.findings));
        assert!(!f.error && f.skin.is_some(), "{f:?}");
        assert!(
            f.about.as_ref().is_some_and(|a| a.names.iter().any(|n| n == "simout")),
            "{f:?}"
        );
        assert!(f.words.contains("has no place for the keys"), "{f:?}");
        // a line of the check's own is about nothing of the kind
        assert!(c.findings.iter().filter(|f| f.error).all(|f| f.about.is_none()));
    }

    #[test]
    fn a_fault_points_at_its_shape_and_a_row_says_what_the_view_lacks_or_the_phone_does() {
        let mut v = package();
        let five = key_at(&v, "5");
        // the key `5` renamed `x`: the board has no such key, and its own `5` is placed nowhere
        v["looks"][0]["views"][0]["keys"][five]["key"] = json!("x");
        let c = check(&v, None, None);
        let f = finding(&c, "has no key `x`");
        assert!(f.error);
        assert_eq!(
            (f.skin, f.view, f.shape),
            (
                Some(0),
                Some(0),
                Some(SkinShapeAt {
                    kind: SkinShapeKind::Key,
                    index: u32::try_from(five).unwrap()
                })
            )
        );
        assert_eq!(key_row(&c, "5").state, SkinRowState::Unplaced);
        let x = key_row(&c, "x");
        assert_eq!(
            (x.state, x.shapes.clone()),
            (SkinRowState::NotOnPhone, vec![u32::try_from(five).unwrap()])
        );
    }

    #[test]
    fn a_manifests_own_fault_points_at_its_field() {
        let mut v = package();
        v["title"] = json!(" ");
        let c = check(&v, None, None);
        let f = finding(&c, "the title is one line");
        assert!(
            f.error && f.skin.is_none() && f.field.as_deref() == Some("title"),
            "{f:?}"
        );
    }

    #[test]
    fn a_text_that_does_not_read_is_one_error_and_no_rows() {
        for schema in ["ngfxe.skin/3", "ngfxe.skin/4"] {
            let c = check(&json!({ "schema": schema }), None, None);
            assert_eq!(c.findings.len(), 1, "{:#?}", c.findings);
            assert!(c.findings[0].error && c.findings[0].words.contains(schema));
            assert!(c.board.is_none() && c.views.is_empty());
            // the reader's words, as `ngfxe skin check` says them
            let words = Package::parse(&json!({ "schema": schema }).to_string()).unwrap_err();
            assert_eq!(c.findings[0].words, words);
        }
    }

    #[test]
    fn the_rows_are_the_given_boards_else_the_running_phones_else_the_first_it_names() {
        let boards = boards();
        assert!(boards.len() > 1, "the package names several boards: {boards:?}");
        let (first, last) = (boards[0].as_str(), boards[boards.len() - 1].as_str());
        let v = package();
        // none given, no phone runs: the first board the package names
        assert_eq!(check(&v, None, None).board.as_deref(), Some(first));
        // a phone of another of its boards runs: that board's
        assert_eq!(check(&v, None, Some(last)).board.as_deref(), Some(last));
        // a phone of a board it does not name runs: the first it names
        let other = registered()
            .into_iter()
            .map(|d| d.id)
            .find(|id| !boards.contains(id))
            .expect("a registered board the package does not name");
        assert_eq!(check(&v, None, Some(&other)).board.as_deref(), Some(first));
        // a board given: its, whatever runs
        assert_eq!(check(&v, Some(last), Some(first)).board.as_deref(), Some(last));
        // a board given that is not registered: refused, in words
        let e = checked(&v.to_string(), Some("xx00-0000"), None).unwrap_err();
        assert!(e.contains("xx00-0000"), "{e}");
    }

    #[test]
    fn its_errors_are_those_ngfxe_skin_check_says_of_every_built_in_package_and_one_changed() {
        let mut changed = package();
        let five = key_at(&changed, "5");
        changed["looks"][0]["views"][0]["keys"][five]["key"] = json!("x");
        // a screen out of its display's proportions
        let rect = changed["looks"][0]["views"][0]["screens"][0]["rect"].clone();
        changed["looks"][0]["views"][0]["screens"][0]["rect"] = json!([rect[0], rect[1], 10, 100]);
        let texts: Vec<(String, String)> = crate::skin::BUILTIN
            .iter()
            .map(|b| (b.id.to_owned(), b.manifest.to_owned()))
            .chain([("the package changed".to_owned(), changed.to_string())])
            .collect();
        for (id, text) in &texts {
            let p = Package::parse(text).unwrap();
            let c = checked(text, None, None).unwrap();
            let got: Vec<String> = c.findings.iter().filter(|f| f.error).map(|f| f.words.clone()).collect();
            assert_eq!(got, cli_errors(&p), "{id}");
            // the rows are of a board where the package names one this build registers (a family built in)
            assert_eq!(c.board, named(&p).first().map(|d| d.id.clone()), "{id}");
            assert_eq!(c.views.is_empty(), c.board.is_none(), "{id}");
        }
        assert!(cli_errors(&Package::parse(&texts[texts.len() - 1].1).unwrap()).len() >= 2);
    }

    /// A front placing the lights `lights`, by their ids.
    fn front_with(lights: &[&str]) -> View {
        let lights: Vec<Value> = lights
            .iter()
            .map(|l| json!({ "light": l, "outline": [[10, 10], [20, 10], [20, 20], [10, 20]] }))
            .collect();
        let p = json!({
            "schema": "ngfxe.skin/5", "id": "t", "title": "t", "version": 1, "author": "a",
            "fits": ["TP-1"],
            "looks": [{ "kind": "picture", "id": "photo", "title": "Photo", "views": [{
                "side": "front",
                "picture": { "file": "f.png", "credit": "c" },
                "frame": [0, 0, 100, 100],
                "lights": lights
            }] }]
        });
        Package::parse(&p.to_string()).unwrap().looks[0].views()[0].clone()
    }

    #[test]
    fn a_face_s_lights_are_its_groups_a_member_a_row_where_the_view_places_it() {
        // the display's and the keypad's lights, a grip of a red and a green LED
        let light = |id: &str, group: Option<&str>| ngfxe_skin::device::DeviceLight {
            id: id.into(),
            group: group.map(Into::into),
            part: None,
        };
        let d = Device {
            id: "tp1-01".into(),
            product: "TP-1".into(),
            lights: vec![
                light("display", None),
                light("keypad", None),
                light("grip", None),
                light("grip.red", Some("grip")),
                light("grip.green", Some("grip")),
            ],
            ..Device::default()
        };
        let lights = |v: &View| -> Vec<(String, SkinRowState)> {
            rows(v, &d)
                .into_iter()
                .filter(|r| r.kind == SkinRowKind::Light)
                .map(|r| (r.name, r.state))
                .collect()
        };
        // the grip placed whole: its LEDs are its, no row of their own; the display's light needs no entry
        assert_eq!(
            lights(&front_with(&["grip"])),
            [
                ("keypad".to_owned(), SkinRowState::Unplaced),
                ("grip".to_owned(), SkinRowState::Placed)
            ]
        );
        // one LED placed alone: its row, the grip's own unplaced
        assert_eq!(
            lights(&front_with(&["keypad", "grip.red"])),
            [
                ("keypad".to_owned(), SkinRowState::Placed),
                ("grip".to_owned(), SkinRowState::Unplaced),
                ("grip.red".to_owned(), SkinRowState::Placed)
            ]
        );
    }
}
