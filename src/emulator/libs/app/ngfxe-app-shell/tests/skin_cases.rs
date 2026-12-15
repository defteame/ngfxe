// SPDX-License-Identifier: MPL-2.0

//! `gen ts`'s skin cases (the tap cases per view): `src/emulator/libs/app/ngfxe-core/src/generated/skin-cases.json`, to
//! which the page's presenters are held by their contract suite
//! (`src/emulator/apps/ngfxe-app-ui/src/model/skin/presenter.contract.test.tsx`). `the_skin_cases_are_current` runs
//! with the crate's tests; `write_the_skin_cases`, ignored, writes the file; `cargo xtask gen ts [--check]` runs the
//! pair with the others.
//!
//! The faces, as the shell makes them: a registered board's for each built-in picture look (the first board it is
//! offered on) with its built-in Generic phone; and a test phone that opens, with two poses and two displays (a fold:
//! `closed` shows the outer display `cover` and reaches the side keys, `open` shows both and reaches every key), its
//! picture look fitted by the shell (`skin_of`) from an `ngfxe.skin/5` manifest here (corners, rounded corners, smooth
//! curve points, a side bowed by its handles, a turned display), which `ngfxe_skin` checks and fits first. An outline
//! is carried as the crate draws it: its path data and its chord ring, each pair of numbers on one line.
//!
//! The cases: for every view of every picture look of each face, points of its picture and what the crate's hit test
//! finds there over the face's chord rings (`ngfxe_skin::ring::chords_contain`, the page's rule): a key (its index in
//! the face), a move (the pose it leads to), or nothing; the first of the view's keys, then of its moves, that holds
//! the point. The points: each outline's middle (its chord ring's extent's); a point half a pixel inside and one half a
//! pixel outside each of up to 16 of its chords, evenly along the ring, at the chord's middle along its normal; each
//! screen's middle; two ground points at the frame's corners. Every number is synthetic or the built-in packages' own:
//! no firmware, no picture.
//!
//! The frames (`frames5`): each built-in picture view's mirror frame, for each view with keys as the shell compiles the
//! built-ins in, found by the fit's rule over rings (`ngfxe_skin::fit::symmetry::view_frame`: a pinned key left out, a
//! pinned cap counted, each middle the area centroid of the outline's chord ring), to which the skin editor's frame
//! finder (`axis.ts`, `viewFrameOf`) is held: the fit's pairs, middle column, side keys and largest keystone; then a
//! case per view: its look (`<package>/<look>`) and view (`front`, `front@open`), its keys and caps as the manifest
//! writes them, a line each; the parts its frame is found from (a key by its index in the view's keys, a cap in its
//! caps) with their middles; the frame, its words, and the mirrored points, kept to the places above.
//!
//! The pictures' rules (`export`, `svgSize`), to which the skin editor's `pictures.ts` is held: a picture's rights,
//! whether it is a built-in package's unchanged, and the fields the core faults as it leaves the app (its credit, then
//! `Package::leaving`); an SVG drawing's root size attributes, and the size `ngfxe_skin::v5::svg::profile` takes (null:
//! refused).

use std::fmt::Write as _;

use ngfxe_app_model::input::KeyKind;
use ngfxe_app_proto::face::{Face, FaceAbilities, FaceForm, FacePose, KeyFunction, SkinKind, SkinOutline, SkinView};
use ngfxe_app_shell::face::face_of;
use ngfxe_app_shell::skin::{Listed, PictureFile, displays_of, generic, skin_of};
use ngfxe_catalogue::card::board_card;
use ngfxe_skin::device::{DeviceDisplay, DeviceKey, DeviceLight, DevicePose};
use ngfxe_skin::fit::curve::Axis;
use ngfxe_skin::fit::symmetry::{self, CENTRE, PAIRS, Part};
use ngfxe_skin::ring::chords_contain;
use ngfxe_skin::v5::{Line, Package, Report};
use ngfxe_skin::{Device, fit};
use ngfxe_testkit::generated::Generator;
use serde_json::{Value, json};

/// Where the cases go, from the repository's root.
const SKIN_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/skin-cases.json";

/// The test phone's keys: its keypad's (the names the Generic phone places), its side keys and the power key.
const FOLD_KEYS: &[&str] = &[
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#", "lsk", "rsk", "up", "down", "left", "right", "send",
    "end", "volup", "voldown", "power",
];

/// The keys the fold reaches closed.
const CLOSED_KEYS: &[&str] = &["volup", "voldown", "power"];

/// The test fold as a device of the skins: its keys (the power key by its function), the displays `main` (inside,
/// 128 × 160) and `cover` (outside, 96 × 65), the poses `closed` and `open`.
fn fold_device() -> Device {
    Device {
        id: "tf1-01".into(),
        product: "TF-1".into(),
        accessory: false,
        keys: FOLD_KEYS
            .iter()
            .map(|k| DeviceKey {
                name: (*k).into(),
                functions: if *k == "power" {
                    vec!["power".into()]
                } else {
                    Vec::new()
                },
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
                id: "cover".into(),
                size: [96, 65],
                cell: DeviceDisplay::SQUARE,
            },
        ],
        lights: vec![DeviceLight {
            id: "display".into(),
            group: None,
            part: None,
        }],
        poses: vec![
            DevicePose {
                id: "closed".into(),
                displays: vec!["cover".into()],
                keys: CLOSED_KEYS.iter().map(|k| (*k).into()).collect(),
            },
            DevicePose {
                id: "open".into(),
                displays: vec!["main".into(), "cover".into()],
                keys: FOLD_KEYS.iter().map(|k| (*k).into()).collect(),
            },
        ],
        parts: Vec::new(),
    }
}

/// The test fold's package: a closed front with the outer display, the volume keys (a rectangle, a rectangle of
/// rounded corners) and a move to `open`; an open front with the inner display, keys (a rectangle, an ellipse of four
/// smooth points, a polygon, a key with a side bowed by its handles and two rounded corners, the power key) and a move
/// to `closed`; an open back with the outer display turned half a turn.
const FOLD: &str = r#"{
  "schema": "ngfxe.skin/5",
  "id": "test-fold",
  "title": "a test phone that opens",
  "version": 1,
  "author": "a test",
  "fits": ["TF-1"],
  "looks": [{
    "kind": "picture",
    "id": "silver",
    "title": "Silver",
    "views": [
      {
        "side": "front",
        "pose": "closed",
        "picture": { "file": "closed-front.png", "credit": "the ngfxe project, 2026", "licence": "CC-BY-4.0",
                     "sources": [{ "url": "https://example.org/test-fold/closed-front.png" }] },
        "frame": [0, 0, 520, 700],
        "scale": 10,
        "screens": [{ "display": "cover", "rect": [150, 180, 192, 130] }],
        "keys": [
          { "key": "volup", "outline": [[2, 220], [26, 220], [26, 310], [2, 310]] },
          { "key": "voldown", "outline": [[2, 330, 6], [26, 330, 6], [26, 420, 6], [2, 420, 6]] }
        ],
        "moves": [{ "to": "open", "outline": [[60, 640], [460, 640], [440, 690], [80, 690]] }]
      },
      {
        "side": "front",
        "pose": "open",
        "picture": { "file": "open-front.png", "credit": "the ngfxe project, 2026", "licence": "CC-BY-4.0",
                     "sources": [{ "url": "https://example.org/test-fold/open-front.png" }] },
        "frame": [0, 0, 520, 1380],
        "scale": 10,
        "screens": [{ "display": "main", "rect": [90, 110, 340, 425] }],
        "keys": [
          { "key": "5", "outline": [[215, 1040], [305, 1040], [305, 1100], [215, 1100]] },
          { "key": "send", "outline": [
            { "at": [70, 888], "in": [0, 15.46], "out": [0, -15.46], "smooth": true },
            { "at": [125, 860], "in": [-30.38, 0], "out": [30.38, 0], "smooth": true },
            { "at": [180, 888], "in": [0, -15.46], "out": [0, 15.46], "smooth": true },
            { "at": [125, 916], "in": [30.38, 0], "out": [-30.38, 0], "smooth": true } ] },
          { "key": "lsk", "outline": [[70, 780], [180, 780], [175, 830], [75, 830]] },
          { "key": "power", "outline": [[470, 900], [510, 900], [510, 930], [470, 930]] },
          { "key": "end", "outline": [{ "at": [352, 860], "out": [28, -8] }, { "at": [444, 860], "in": [-24, -8] },
                                      [452, 916, 10], [350, 916, 10]] },
          { "key": "up", "outline": [{ "at": [236, 790], "out": [16, -9.33] }, { "at": [284, 790], "in": [-16, -9.33] },
                                     [274, 822, 14], [246, 822, 14]] }
        ],
        "moves": [{ "to": "closed", "outline": [[60, 20], [460, 20], [460, 70], [60, 70]] }]
      },
      {
        "side": "back",
        "pose": "open",
        "picture": { "file": "open-back.png", "credit": "the ngfxe project, 2026", "licence": "CC-BY-4.0",
                     "sources": [{ "url": "https://example.org/test-fold/open-back.png" }] },
        "frame": [0, 0, 520, 1380],
        "scale": 10,
        "screens": [{ "display": "cover", "rect": [150, 200, 192, 130], "rotate": 180 }]
      }
    ]
  }]
}"#;

/// [`FOLD`] as a host lists it: its pictures' facts synthetic (no file: the shell reads the manifest only).
fn fold_listed() -> Listed {
    let package = Package::parse(FOLD).unwrap_or_else(|e| panic!("the test fold's manifest: {e}"));
    let picture = |file: &str, size: [u16; 2]| PictureFile {
        file: file.to_owned(),
        sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
        bytes: 1000,
        size,
    };
    Listed {
        package,
        pictures: vec![
            picture("closed-front.png", [520, 700]),
            picture("open-front.png", [520, 1380]),
            picture("open-back.png", [520, 1380]),
        ],
    }
}

/// The test fold's face: its keys, displays and poses, its picture look as the shell fits it, the built-in Generic
/// skin.
fn fold_face() -> Face {
    let device = fold_device();
    let l = fold_listed();
    let own = l.package.check();
    assert!(own.is_ok(), "the test fold's manifest: {}", own.why());
    let fit = l.package.fit(&device);
    assert!(
        fit.iter().all(|f| f.offered),
        "the test fold's skin: {:?}",
        fit.iter().map(|f| f.report.why()).collect::<Vec<_>>()
    );
    let skin = skin_of(&l, &l.package.looks[0], &device, false).expect("the test fold's look, as the face carries it");
    let index = |k: &str| FOLD_KEYS.iter().position(|x| *x == k).expect("a key of the fold");
    Face {
        names: FOLD_KEYS.iter().map(|k| (*k).to_owned()).collect(),
        kinds: vec![KeyKind::Press; FOLD_KEYS.len()],
        functions: FOLD_KEYS
            .iter()
            .map(|k| {
                if *k == "power" {
                    vec![KeyFunction::Power]
                } else {
                    Vec::new()
                }
            })
            .collect(),
        lcd_w: 128,
        lcd_h: 160,
        title: "ngfxe -- a test phone that opens".into(),
        about: String::new(),
        displays: displays_of(&device, None),
        form: FaceForm::Fold,
        poses: vec![
            FacePose {
                id: "closed".into(),
                title: "Closed".into(),
                sensed: true,
                displays: vec![1],
                keys: CLOSED_KEYS.iter().map(|k| index(k)).collect(),
                next: vec![1],
            },
            FacePose {
                id: "open".into(),
                title: "Open".into(),
                sensed: true,
                displays: vec![0, 1],
                keys: (0..FOLD_KEYS.len()).collect(),
                next: vec![0],
            },
        ],
        skins: vec![skin, generic()],
        connectors: Vec::new(),
        lights: Vec::new(),
        drawn_lights: Vec::new(),
        sensors: Vec::new(),
        browser_home: None,
        send_ways: Vec::new(),
        files: false,
        buzzer: false,
        abilities: FaceAbilities::default(),
    }
}

/// The faces: a board's for each built-in photo skin, then the test fold's.
fn faces() -> Vec<(String, Face)> {
    let mut out: Vec<(String, Face)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for b in ngfxe_catalogue::CATALOGUE.boards() {
        let face = face_of(&board_card(b.id).expect("a registered board's card"), None, "synthetic");
        let new: Vec<String> = face
            .skins
            .iter()
            .filter(|s| s.kind == SkinKind::Picture && !s.installed)
            .map(|s| s.reference())
            .filter(|r| !seen.contains(r))
            .collect();
        if !new.is_empty() {
            seen.extend(new);
            out.push((b.id.to_owned(), face));
        }
    }
    out.push((
        "a test phone that opens: two poses, two displays".to_owned(),
        fold_face(),
    ));
    out
}

/// A point's coordinate, kept to a thousandth of a pixel (the case is what the hit test finds at the point written).
fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The most chords of an outline a case takes points beside.
const CHORDS_TAKEN: usize = 16;

/// The points of an outline as the face carries it: the middle of its chord ring's extent, then, for up to
/// [`CHORDS_TAKEN`] of its chords evenly along the ring, a point half a pixel either side of each one's middle.
fn points_of(o: &SkinOutline) -> Vec<(f64, f64)> {
    let ring = &o.chords;
    let n = ring.len();
    let mut out = Vec::new();
    if n == 0 {
        return out;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in ring {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    out.push(((x0 + x1) / 2.0, (y0 + y1) / 2.0));
    let k = n.min(CHORDS_TAKEN);
    for j in 0..k {
        let i = j * n / k;
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let (mx, my) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            continue;
        }
        let (nx, ny) = ((b[1] - a[1]) / len, (a[0] - b[0]) / len);
        out.extend([(mx + nx / 2.0, my + ny / 2.0), (mx - nx / 2.0, my - ny / 2.0)]);
    }
    out.into_iter().map(|(x, y)| (round(x), round(y))).collect()
}

/// What the crate's hit test finds at a point of a view, as the case writes it: over each outline's chord ring as the
/// face carries it, as the page's test is.
fn hit(v: &SkinView, x: f64, y: f64) -> String {
    let holds = |o: &SkinOutline| chords_contain(&o.chords, x, y);
    if let Some(k) = v.keys.iter().find(|k| holds(&k.outline)) {
        return format!(", \"key\": {}", k.key);
    }
    if let Some(m) = v.moves.iter().find(|m| holds(&m.outline)) {
        return format!(", \"move\": {}", m.to);
    }
    String::new()
}

/// The points of a view and what is at each.
fn cases_of(v: &SkinView) -> Vec<(f64, f64)> {
    let mut pts = Vec::new();
    for o in v
        .keys
        .iter()
        .map(|k| &k.outline)
        .chain(v.moves.iter().map(|m| &m.outline))
    {
        pts.extend(points_of(o));
    }
    for s in &v.screens {
        let [x, y, w, h] = s.rect.map(f64::from);
        pts.push((x + w / 2.0, y + h / 2.0));
    }
    let [x, y, w, h] = v.frame.map(f64::from);
    pts.extend([(x + 0.5, y + 0.5), (x + w - 0.5, y + h - 0.5)]);
    pts
}

fn number(v: f64) -> String {
    serde_json::to_string(&v).unwrap_or_default()
}

/// A frame case's number kept to the nearest `1 / per`: the text is the same on every host (a host's `hypot` or `cos`
/// differing in the last place never moves it), and close enough to hold the page's port to a millionth of a pixel.
fn kept(v: f64, per: f64) -> f64 {
    (v * per).round() / per
}

fn kept_point(p: [f64; 2], per: f64) -> [f64; 2] {
    [kept(p[0], per), kept(p[1], per)]
}

/// A part as a frame case names it: `{"key": i}`, its index in the view's key outlines, or `{"cap": i}`, in its caps.
fn part_json(p: Part) -> Value {
    match p {
        Part::Key(i) => json!({ "key": i }),
        Part::Cap(i) => json!({ "cap": i }),
    }
}

/// One frame case of an `ngfxe.skin/5` view (`frames5`), its lines indented for the file: its keys and caps as the
/// manifest writes them, the parts its frame is found from (`symmetry::view_parts`: a key by its index in the view's
/// keys, a cap in its caps) with their middles (`symmetry::middle`), the frame from those middles as written, its
/// words, and points mirrored by its axis as written.
fn frame_case5(reference: &str, view: &ngfxe_skin::v5::View, written: &Value) -> String {
    let parts = symmetry::view_parts(view);
    let middle = |p: Part| kept_point(symmetry::middle(view, p).expect("a part of the view"), 1e6);
    let pairs: Vec<(Part, Part, [f64; 2], [f64; 2])> = parts
        .pairs
        .iter()
        .map(|(a, b)| (*a, *b, middle(*a), middle(*b)))
        .collect();
    let centres: Vec<(Part, [f64; 2])> = parts.centres.iter().map(|c| (*c, middle(*c))).collect();
    let frame = symmetry::frame(
        &pairs.iter().map(|(_, _, a, b)| (*a, *b)).collect::<Vec<_>>(),
        &centres.iter().map(|(_, m)| *m).collect::<Vec<_>>(),
    );
    let line = |v: Value| serde_json::to_string(&v).unwrap_or_default();
    let list = |rows: Vec<String>, indent: &str| {
        if rows.is_empty() {
            "[]".to_owned()
        } else {
            format!("[\n{indent}  {}\n{indent}]", rows.join(&format!(",\n{indent}  ")))
        }
    };
    let rows = |v: &Value| {
        v.as_array()
            .map_or_else(Vec::new, |a| a.iter().map(|x| line(x.clone())).collect())
    };
    let pair_rows: Vec<String> = pairs
        .iter()
        .map(|(a, b, ma, mb)| line(json!({ "parts": [part_json(*a), part_json(*b)], "middles": [ma, mb] })))
        .collect();
    let centre_rows: Vec<String> = centres
        .iter()
        .map(|(c, m)| line(json!({ "part": part_json(*c), "middle": m })))
        .collect();
    let mut body = vec![
        format!("\"look\": {}", line(json!(reference))),
        format!("\"view\": {}", line(json!(view.name()))),
        format!("\"keys\": {}", list(rows(&written["keys"]), "        ")),
        format!("\"caps\": {}", list(rows(&written["caps"]), "        ")),
        format!("\"pairs\": {}", list(pair_rows, "        ")),
        format!("\"centres\": {}", list(centre_rows, "        ")),
    ];
    match frame {
        None => body.push("\"frame\": null".to_owned()),
        Some(f) => {
            let axis = Axis {
                at: kept_point(f.axis.at, 1e8),
                dir: kept_point(f.axis.dir, 1e11),
                keystone: kept(f.axis.keystone, 1e14),
                skew: kept(f.axis.skew, 1e14),
            };
            body.push(format!(
                "\"frame\": {}",
                line(json!({
                    "at": axis.at,
                    "dir": axis.dir,
                    "keystone": axis.keystone,
                    "skew": axis.skew,
                    "plane": f.plane,
                    "pairs": f.pairs,
                    "centres": f.centres,
                    "misfit": kept(f.misfit, 1e7),
                }))
            ));
            body.push(format!("\"words\": {}", line(json!(f.words()))));
            let [x, y, w, h] = view.frame.map(f64::from);
            let points: Vec<[f64; 2]> = pairs
                .iter()
                .flat_map(|(_, _, a, b)| [*a, *b])
                .chain(centres.iter().map(|(_, m)| *m))
                .chain([[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
                .collect();
            let point_rows: Vec<String> = points
                .iter()
                .map(|q| {
                    line(json!({
                        "at": q,
                        "mirror": kept_point(axis.mirror(*q), 1e9),
                        "rectified": kept_point(axis.rectified(*q), 1e9),
                        "frame": kept_point(axis.frame(*q), 1e9),
                        "side": kept(axis.side(*q), 1e9),
                    }))
                })
                .collect();
            body.push(format!("\"points\": {}", list(point_rows, "        ")));
        }
    }
    format!("      {{\n        {}\n      }}", body.join(",\n        "))
}

/// The frames of `ngfxe.skin/5` (`frames5`): the fit's pairs, middle column, side keys and largest keystone; then a
/// case for each built-in picture view with keys, as the shell compiles the built-ins in.
fn frames5() -> String {
    let mut views = Vec::new();
    for l in ngfxe_app_shell::skin::builtin() {
        let p = &l.package;
        let canonical: Value = serde_json::from_str(&p.to_json()).expect("a manifest's canonical text is JSON");
        for (li, look) in p.looks.iter().enumerate() {
            for (vi, v) in look.views().iter().enumerate().filter(|(_, v)| !v.keys.is_empty()) {
                let reference = format!("{}/{}", p.id, look.id);
                views.push(frame_case5(&reference, v, &canonical["looks"][li]["views"][vi]));
            }
        }
    }
    let pairs: Vec<[&str; 2]> = PAIRS.iter().map(|(a, b)| [*a, *b]).collect();
    let line = |v: Value| serde_json::to_string(&v).unwrap_or_default();
    format!(
        "{{\n    \"pairs\": {},\n    \"centre\": {},\n    \"side\": {},\n    \"keystone_max\": {},\n    \"views\": [\n{}\n    \
         ]\n  }}",
        line(json!(pairs)),
        line(json!(CENTRE)),
        line(json!(fit::SIDE)),
        line(json!(symmetry::KEYSTONE_MAX)),
        views.join(",\n")
    )
}

/// The export rule's cases (`export`): what each is, a picture's rights, and whether the picture is a built-in
/// package's unchanged.
const EXPORT: &[(&str, &str, bool)] = &[
    (
        "credited, under CC0-1.0 with a source",
        r#"{"credit": "A. Person, 2026", "licence": "CC0-1.0", "sources": [{"url": "https://example.org/a"}]}"#,
        false,
    ),
    (
        "its credit blank",
        r#"{"credit": " ", "licence": "CC-BY-4.0", "sources": [{"url": "https://example.org/a"}]}"#,
        false,
    ),
    (
        "a press picture",
        r#"{"credit": "Maker press picture, 2003", "terms": "Press use only."}"#,
        false,
    ),
    (
        "a press picture, a built-in package's as it was",
        r#"{"credit": "Maker press picture, 2003", "terms": "Press use only."}"#,
        true,
    ),
    (
        "a built-in package's picture with neither terms nor licence",
        r#"{"credit": "Maker, 2003"}"#,
        true,
    ),
    ("no licence", r#"{"credit": "A. Person, 2026"}"#, false),
    (
        "under CC-BY-2.0",
        r#"{"credit": "A. Person, 2026", "licence": "CC-BY-2.0", "sources": [{"url": "https://example.org/a"}]}"#,
        false,
    ),
    (
        "under CC-BY-4.0 with no source",
        r#"{"credit": "A. Person, 2026", "licence": "CC-BY-4.0"}"#,
        false,
    ),
    (
        "under CC-BY-SA-3.0 with a source",
        r#"{"credit": "A. Person, 2026", "licence": "CC-BY-SA-3.0", "sources": [{"url": "https://example.org/a"}]}"#,
        false,
    ),
    (
        "a built-in package's picture under CC-BY-4.0 with no source",
        r#"{"credit": "Maker, 2003", "licence": "CC-BY-4.0"}"#,
        true,
    ),
    ("its credit blank and no licence", r#"{"credit": ""}"#, false),
];

/// The fields the core faults in a picture with `rights` as it leaves the app: its credit ([`Package::check`]'s), then
/// the licence rule ([`Package::leaving`], a press picture told as an export tells it: no licence, a built-in's bytes).
fn export_fields(rights: &Value, builtin: bool) -> Vec<&'static str> {
    let mut picture = rights.clone();
    picture["file"] = json!("front.webp");
    let manifest = json!({
        "schema": "ngfxe.skin/5", "id": "p", "title": "P", "version": 1, "author": "a", "fits": ["XY-1"],
        "looks": [{ "kind": "picture", "id": "a", "title": "A",
                    "views": [{ "side": "front", "picture": picture, "frame": [0, 0, 100, 200] }] }]
    });
    let p = Package::parse(&manifest.to_string()).expect("the case's manifest reads");
    let faulted = |r: &Report| -> Vec<&'static str> {
        r.places
            .iter()
            .filter(|(l, _)| matches!(l, Line::Error(_)))
            .filter_map(|(_, place)| place.field)
            .collect()
    };
    let mut fields: Vec<&str> = faulted(&p.check()).into_iter().filter(|f| *f == "credit").collect();
    fields.extend(faulted(&p.leaving(|_, r| builtin && r.licence.is_none())));
    fields
}

/// The export cases, a case a line.
fn export_cases() -> String {
    let rows: Vec<String> = EXPORT
        .iter()
        .map(|(case, rights, builtin)| {
            let rights: Value = serde_json::from_str(rights).expect("a case's rights are JSON");
            let fields = export_fields(&rights, *builtin);
            format!(
                "    {}",
                json!({ "case": case, "picture": rights, "builtin": builtin, "fields": fields })
            )
        })
        .collect();
    format!("[\n{}\n  ]", rows.join(",\n"))
}

/// The SVG picture size's cases (`svgSize`): a drawing's root's size attributes.
const SVG_SIZE: &[&str] = &[
    r#"viewBox="0 0 624 1020" width="624" height="1020""#,
    r#"viewBox="0,0,624,1020" width="624px" height="1020px""#,
    r#"viewBox="0.0.0 624 1020" width="624" height="1020""#,
    r#"viewBox=" 0 0 16384 1 " width="16384" height="1""#,
    r#"width="624" height="1020""#,
    r#"viewBox="10 0 624 1020" width="624" height="1020""#,
    r#"viewBox="0 0 0 1020" width="0" height="1020""#,
    r#"viewBox="0 0 16385 1020" width="16385" height="1020""#,
    r#"viewBox="0 0 624.5 1020" width="624.5" height="1020""#,
    r#"viewBox="0 0 624 1020 5" width="624" height="1020""#,
    r#"viewBox="0 0 624" width="624" height="1020""#,
    r#"viewBox="0 0 624 1020" height="1020""#,
    r#"viewBox="0 0 624 1020" width="624""#,
    r#"viewBox="0 0 624 1020" width="625" height="1020""#,
    r#"viewBox="0 0 624 1020" width="624 px" height="1020""#,
    r#"viewBox="0 0 624 1020" width="6.24e2" height="1020""#,
];

/// The SVG size cases: each drawing, and its size where the core's profile takes it (null: refused).
fn svg_size_cases() -> String {
    let rows: Vec<String> = SVG_SIZE
        .iter()
        .map(|attrs| {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attrs}><rect width="1" height="1"/></svg>"#);
            let size = ngfxe_skin::v5::svg::profile(svg.as_bytes()).ok();
            format!("    {}", json!({ "svg": svg, "size": size }))
        })
        .collect();
    format!("[\n{}\n  ]", rows.join(",\n"))
}

/// Pretty-printed JSON with each pair of numbers on one line (`[227.05, 490.25]`): a chord ring a point a line.
fn compact_pairs(text: &str) -> String {
    fn number(l: &str) -> Option<&str> {
        let t = l.trim().trim_end_matches(',');
        t.parse::<f64>().is_ok().then_some(t)
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if i + 3 < lines.len()
            && lines[i].ends_with('[')
            && lines[i + 3].trim_start().starts_with(']')
            && let (Some(a), Some(b)) = (number(lines[i + 1]), number(lines[i + 2]))
        {
            out.push(format!("{}{a}, {b}{}", lines[i], lines[i + 3].trim_start()));
            i += 4;
            continue;
        }
        out.push(lines[i].to_owned());
        i += 1;
    }
    out.join("\n")
}

/// The file: the faces pretty-printed, a case a view, a point a line; the frames, a part, a point a line.
fn skin_cases() -> String {
    let faces = faces();
    let mut s = String::from("{\n");
    let note = "@generated by cargo xtask gen ts from ngfxe-app-shell's tests/skin_cases.rs; do not edit. Faces as the \
                shell makes them, and for every view of every picture look of each, points of its picture with \
                what ngfxe_skin's hit test finds there over the chord rings the face carries (a key's index in the \
                face, a move's pose, or nothing). The page's presenters must find the same. Then each built-in \
                picture view's mirror frame, its keys and caps as its manifest writes them, as ngfxe_skin's fit finds \
                it over rings (its parts, their middles, the frame, its words, points mirrored): the skin editor's \
                frame finder must find the same. Then the fields ngfxe_skin's export rule faults in a picture's \
                rights, and the size its SVG profile takes from a drawing's root (null: refused): the editor's \
                pictures module must judge the same.";
    let _ = writeln!(s, "  \"note\": {},", serde_json::to_string(note).unwrap_or_default());
    s.push_str("  \"faces\": [\n");
    for (i, (name, face)) in faces.iter().enumerate() {
        let body = serde_json::to_string_pretty(&json!({ "name": name, "face": face })).unwrap_or_default();
        let body = compact_pairs(&body).replace('\n', "\n    ");
        let _ = writeln!(s, "    {body}{}", if i + 1 < faces.len() { "," } else { "" });
    }
    s.push_str("  ],\n  \"cases\": [\n");
    let mut cases = Vec::new();
    for (i, (_, face)) in faces.iter().enumerate() {
        for skin in face.skins.iter().filter(|s| s.kind == SkinKind::Picture) {
            for v in &skin.views {
                let points: Vec<String> = cases_of(v)
                    .into_iter()
                    .map(|(x, y)| format!("        {{ \"at\": [{}, {}]{} }}", number(x), number(y), hit(v, x, y)))
                    .collect();
                cases.push(format!(
                    "    {{\n      \"face\": {i},\n      \"skin\": {},\n      \"view\": {},\n      \"points\": [\n{}\n      \
                     ]\n    }}",
                    serde_json::to_string(&skin.reference()).unwrap_or_default(),
                    serde_json::to_string(&v.id).unwrap_or_default(),
                    points.join(",\n")
                ));
            }
        }
    }
    s.push_str(&cases.join(",\n"));
    s.push_str("\n  ],\n  \"frames5\": ");
    s.push_str(&frames5());
    s.push_str(",\n  \"export\": ");
    s.push_str(&export_cases());
    s.push_str(",\n  \"svgSize\": ");
    s.push_str(&svg_size_cases());
    s.push_str("\n}\n");
    s
}

fn run(mut g: Generator) {
    g.keep(
        SKIN_CASES,
        &skin_cases(),
        "the shell's faces and ngfxe_skin's hit test make",
    );
    g.finish();
}

#[test]
fn the_skin_cases_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/skin-cases.json"]
fn write_the_skin_cases() {
    run(Generator::write("ts"));
}

/// The cases are what they say: every built-in picture look a registered board offers has its face (one of a product
/// the build does not register, such as the 6230's without `tiku`, has none), every view of the test fold has its
/// points, and each kind of answer occurs: a key, a move, nothing.
#[test]
fn the_cases_cover_every_built_in_photo_skin_and_the_fold() {
    let text = skin_cases();
    let v: Value = serde_json::from_str(&text).expect("the cases are JSON");
    let faces = v["faces"].as_array().expect("faces");
    assert!(faces.len() >= 3, "{}", faces.len());
    let offered: Vec<String> = self::faces()
        .iter()
        .flat_map(|(_, f)| {
            f.skins
                .iter()
                .filter(|s| s.kind == SkinKind::Picture)
                .map(|s| s.reference())
        })
        .collect();
    let registered: Vec<&str> = ngfxe_catalogue::CATALOGUE.products().map(|p| p.designator).collect();
    for l in ngfxe_app_shell::skin::builtin() {
        let p = &l.package;
        for look in p.looks.iter().filter(|look| !look.views().is_empty()) {
            let reference = format!("{}/{}", p.id, look.id);
            if !offered.contains(&reference) {
                assert!(
                    !p.fits.is_empty() && p.fits.iter().all(|d| !registered.contains(&d.as_str())),
                    "{reference}: no registered board offers it, yet its package names a product this build registers"
                );
                continue;
            }
            assert!(
                v["cases"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c["skin"] == reference.as_str()),
                "{reference}"
            );
        }
    }
    let fold = faces.len() - 1;
    let views: Vec<&str> = v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["face"] == fold)
        .map(|c| c["view"].as_str().unwrap())
        .collect();
    assert_eq!(views, ["front@closed", "front@open", "back@open"]);
    let points: Vec<&Value> = v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["points"].as_array().unwrap())
        .collect();
    assert!(points.iter().any(|p| p.get("key").is_some()));
    assert!(points.iter().any(|p| p.get("move").is_some()));
    assert!(points.iter().any(|p| p.get("key").is_none() && p.get("move").is_none()));
    // the fold's face: two poses, two displays; its photo skin's views each in one pose; the Generic skin built in
    let f = &faces[fold]["face"];
    assert_eq!(f["poses"].as_array().unwrap().len(), 2);
    assert_eq!(f["displays"].as_array().unwrap().len(), 2);
    assert_eq!(f["skins"][1]["id"], "generic");
    assert_eq!(f["skins"][0]["views"][2]["screens"][0]["rotate"], 180);
    // the faces' own outlines, the page's to draw and hit-test as they are: each a closed path and a ring of chords
    let mut outlined = 0;
    for (_, face) in self::faces() {
        for skin in &face.skins {
            for view in &skin.views {
                for o in view
                    .keys
                    .iter()
                    .map(|k| &k.outline)
                    .chain(view.moves.iter().map(|m| &m.outline))
                {
                    assert!(o.d.starts_with("M ") && o.d.ends_with(" Z"), "{}", o.d);
                    assert!(o.chords.len() >= 3, "{}", o.d);
                    outlined += 1;
                }
            }
        }
    }
    assert!(outlined >= 30, "{outlined}");
}

/// The frames of `ngfxe.skin/5` are what they say: a case for each built-in picture view with keys, in the built-in
/// packages' order, each middle its part's as the fit takes it, a plane found on most views.
#[test]
fn the_frames_of_five_are_every_built_in_picture_views_own() {
    let v: Value = serde_json::from_str(&skin_cases()).expect("the cases are JSON");
    let views = v["frames5"]["views"].as_array().expect("the frames' views");
    let mut want = Vec::new();
    for l in ngfxe_app_shell::skin::builtin() {
        for look in &l.package.looks {
            for view in look.views().iter().filter(|v| !v.keys.is_empty()) {
                want.push(format!("{}/{} {}", l.package.id, look.id, view.name()));
                let case = views
                    .iter()
                    .find(|c| {
                        c["look"] == format!("{}/{}", l.package.id, look.id).as_str()
                            && c["view"] == view.name().as_str()
                    })
                    .expect("its case");
                for p in case["pairs"].as_array().expect("pairs") {
                    for (part, at) in p["parts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .zip(p["middles"].as_array().unwrap())
                    {
                        let part = match (part["key"].as_u64(), part["cap"].as_u64()) {
                            (Some(i), _) => Part::Key(i as usize),
                            (_, Some(i)) => Part::Cap(i as usize),
                            _ => panic!("a key or a cap: {part}"),
                        };
                        let m = symmetry::middle(view, part).expect("its middle");
                        let got = point_of(at);
                        assert!(
                            (got[0] - m[0]).abs() <= 1e-6 && (got[1] - m[1]).abs() <= 1e-6,
                            "{part:?}"
                        );
                    }
                }
            }
        }
    }
    let have: Vec<String> = views
        .iter()
        .map(|c| {
            format!(
                "{} {}",
                c["look"].as_str().unwrap_or(""),
                c["view"].as_str().unwrap_or("")
            )
        })
        .collect();
    assert_eq!(have, want);
    let planes = views.iter().filter(|c| c["frame"]["plane"] == true).count();
    assert!(planes * 2 > views.len(), "{planes} of {}", views.len());
}

/// A case's point, `[x, y]`.
fn point_of(v: &Value) -> [f64; 2] {
    [v[0].as_f64().expect("a number"), v[1].as_f64().expect("a number")]
}
