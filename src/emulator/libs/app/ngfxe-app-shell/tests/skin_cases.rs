// SPDX-License-Identifier: MPL-2.0

//! `gen ts`'s skin cases (the tap cases per view), a file a product in
//! `src/emulator/libs/app/ngfxe-core/src/generated/skin-cases/`, to which the page's presenters are held by their
//! contract suite (`src/emulator/apps/ngfxe-app-ui/src/model/skin/presenter.contract.test.tsx`).
//! `the_skin_cases_are_current` runs with the crate's tests; `write_the_skin_cases`, ignored, writes the files and
//! removes one nothing makes any more; `cargo xtask gen ts [--check]` runs the pair with the others.
//!
//! **The files.** One for each built-in skin package that fits a product (`rh-20.json`), so a new phone or a new look
//! changes its own file alone: the faces that package gives looks to first (`faces`), each with its cases, and the
//! package's mirror frames (`frames`); one for the test phone (`test-fold.json`); and `rules.json`, what is no
//! product's: the fit's names and limits (`frames`) and the pictures' rules. The page's tests read them together
//! (`src/emulator/libs/app/ngfxe-core/src/skin-cases.ts`).
//!
//! The faces, as the shell makes them: a registered board's for each built-in picture look (the first board it is
//! offered on) with its built-in Generic phone, of the families every build registers (a family being brought up, which
//! a build with its feature registers too, joins when it is supported: the file is the same whatever the features); and a test phone that opens, with two poses and two displays (a fold:
//! `closed` shows the outer display `cover` and reaches the side keys, `open` shows both and reaches every key), its
//! picture look fitted by the shell (`skin_of`) from an `ngfxe.skin/5` manifest here (corners, rounded corners, smooth
//! curve points, a side bowed by its handles, a turned display), which `ngfxe_skin` checks and fits first. An outline
//! is carried as the crate draws it: its path data and its chord ring, each on one line.
//!
//! The cases: for every view of every picture look of each face, points of its picture and what the crate's hit test
//! finds there over the face's chord rings (`ngfxe_skin::ring::chords_contain`, the page's rule): a key (its index in
//! the face), a move (the pose it leads to), or nothing; the first of the view's keys, then of its moves, that holds
//! the point. The points: each outline's middle (its chord ring's extent's); a point half a pixel inside and one half a
//! pixel outside each of up to 16 of its chords, evenly along the ring, at the chord's middle along its normal; each
//! screen's middle; two ground points at the frame's corners. Every number is synthetic or the built-in packages' own:
//! no firmware, no picture.
//!
//! The frames: each built-in picture view's mirror frame, for each view with keys as the shell compiles the
//! built-ins in, found by the fit's rule over rings (`ngfxe_skin::fit::symmetry::view_frame`: a pinned key left out, a
//! pinned cap counted, each middle the area centroid of the outline's chord ring), to which the skin editor's frame
//! finder (`axis.ts`, `viewFrameOf`) is held, as it is to the fit's pairs, middle column, side keys and largest
//! keystone. A case per view: its look (`<package>/<look>`) and view (`front`, `front@open`), its keys and caps as the manifest
//! writes them, a line each; the parts its frame is found from (a key by its index in the view's keys, a cap in its
//! caps) with their middles; the frame, its words, and the mirrored points, kept to the places above.
//!
//! The pictures' rules (`export`, `svgSize`), to which the skin editor's `pictures.ts` is held: a picture's rights,
//! whether it is a built-in package's unchanged, and the fields the core faults as it leaves the app (its credit, then
//! `Package::leaving`); an SVG drawing's root size attributes, and the size `ngfxe_skin::v5::svg::profile` takes (null:
//! refused).

use std::collections::BTreeMap;

use ngfxe_app_model::input::KeyKind;
use ngfxe_app_proto::face::{
    Face, FaceAbilities, FaceForm, FaceHold, FacePose, KeyFunction, NavKey, PowerKey, SkinKind, SkinOutline, SkinView,
};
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

/// The folder the cases go to, from the repository's root: `<product>.json` each, and [`RULES`].
const SKIN_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/skin-cases";

/// The file of what is no product's.
const RULES: &str = "rules";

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
        titles: Vec::new(),
        marks: Vec::new(),
        places: Vec::new(),
        nav: NavKey::Pad,
        power_key: PowerKey::Phone,
        typing: None,
        one_at_a_time: None,
        strokes: Vec::new(),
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
                hold: FaceHold::Upright,
                unanswered: Vec::new(),
            },
            FacePose {
                id: "open".into(),
                title: "Open".into(),
                sensed: true,
                displays: vec![0, 1],
                keys: (0..FOLD_KEYS.len()).collect(),
                next: vec![0],
                hold: FaceHold::Upright,
                unanswered: Vec::new(),
            },
        ],
        skins: vec![skin, generic()],
        connectors: Vec::new(),
        lights: Vec::new(),
        drawn_lights: Vec::new(),
        sensors: Vec::new(),
        browser_home: None,
        broadcast_menu: None,
        cache_menu: None,
        upload_menu: None,
        broadcast_topic_first: false,
        special_texts: None,
        flash_texts: false,
        send_ways: Vec::new(),
        sends: None,
        takes: None,
        sync_way: None,
        sync_also: Vec::new(),
        sync_quiet: false,
        sync_off: None,
        files: false,
        card_slot: false,
        card_drive: None,
        card_menu: None,
        card_apps_numbered: false,
        stream_menu: None,
        buzzer: false,
        bluetooth: false,
        abilities: FaceAbilities::default(),
    }
}

/// The registered products of the families every build registers: none of a family being brought up.
fn supported() -> impl Iterator<Item = &'static ngfxe_desc::Product> {
    ngfxe_catalogue::CATALOGUE
        .families
        .iter()
        .filter(|f| f.status == ngfxe_desc::FamilyStatus::Supported)
        .flat_map(|f| f.products.iter().copied())
}

/// A face of the cases.
struct Faced {
    /// The skin package whose file it goes to: the one that gives it a look no face before it has.
    package: String,
    /// The board it is, or what the test phone is.
    name: String,
    face: Face,
}

/// The faces: a board's for each built-in photo skin, then the test fold's.
fn faces() -> Vec<Faced> {
    let mut out: Vec<Faced> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for b in supported().flat_map(|p| p.boards.iter().copied()) {
        let face = face_of(&board_card(b.id).expect("a registered board's card"), None, "synthetic");
        let new: Vec<(String, String)> = face
            .skins
            .iter()
            .filter(|s| s.kind == SkinKind::Picture && !s.installed && !seen.contains(&s.reference()))
            .map(|s| (s.package.clone(), s.reference()))
            .collect();
        if let Some((package, _)) = new.first().cloned() {
            seen.extend(new.into_iter().map(|(_, reference)| reference));
            out.push(Faced {
                package,
                name: b.id.to_owned(),
                face,
            });
        }
    }
    out.push(Faced {
        package: "test-fold".to_owned(),
        name: "a test phone that opens: two poses, two displays".to_owned(),
        face: fold_face(),
    });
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

/// A point of a view and what the crate's hit test finds at it: over each outline's chord ring as the face carries it,
/// as the page's test is.
fn hit(v: &SkinView, x: f64, y: f64) -> Value {
    let holds = |o: &SkinOutline| chords_contain(&o.chords, x, y);
    if let Some(k) = v.keys.iter().find(|k| holds(&k.outline)) {
        return json!({ "at": [x, y], "key": k.key });
    }
    if let Some(m) = v.moves.iter().find(|m| holds(&m.outline)) {
        return json!({ "at": [x, y], "move": m.to });
    }
    json!({ "at": [x, y] })
}

/// The points of a view.
fn points_in(v: &SkinView) -> Vec<(f64, f64)> {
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

/// A value on one line.
fn line(v: &Value) -> String {
    v.to_string()
}

/// An object's text, its fields in this order, one a line.
fn object(indent: usize, fields: &[(&str, String)]) -> String {
    let rows: Vec<String> = fields.iter().map(|(k, v)| format!("\"{k}\": {v}")).collect();
    rows_between(indent, "{", &rows, "}")
}

/// A list's text, its elements one a line.
fn list(indent: usize, rows: &[String]) -> String {
    rows_between(indent, "[", rows, "]")
}

fn rows_between(indent: usize, open: &str, rows: &[String], close: &str) -> String {
    if rows.is_empty() {
        return format!("{open}{close}");
    }
    let pad = " ".repeat(indent);
    format!("{open}\n{pad}  {}\n{pad}{close}", rows.join(&format!(",\n{pad}  ")))
}

/// A value laid out for a file: a field, or an element, a line, but what is numbers, words and points alone on one: an
/// outline's ring, a case's point.
fn laid_out(indent: usize, v: &Value) -> String {
    let plain = |v: &Value| !matches!(v, Value::Array(_) | Value::Object(_));
    let row = |v: &Value| plain(v) || v.as_array().is_some_and(|a| a.iter().all(plain));
    match v {
        Value::Array(a) if !a.iter().all(row) => {
            let rows: Vec<String> = a.iter().map(|x| laid_out(indent + 2, x)).collect();
            list(indent, &rows)
        }
        Value::Object(o) if !o.values().all(row) => {
            let fields: Vec<(&str, String)> = o.iter().map(|(k, x)| (k.as_str(), laid_out(indent + 2, x))).collect();
            object(indent, &fields)
        }
        _ => line(v),
    }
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

/// One view's frame case: its keys and caps as the manifest writes them, the parts its frame is found from
/// (`symmetry::view_parts`: a key by its index in the view's keys, a cap in its caps) with their middles
/// (`symmetry::middle`), the frame from those middles as written, its words, and points mirrored by its axis as written.
fn frame_case(reference: &str, view: &ngfxe_skin::v5::View, written: &Value) -> String {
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
    // a list of the view's, a part a line
    let part_rows = |v: &Value| list(6, &v.as_array().map_or_else(Vec::new, |a| a.iter().map(line).collect()));
    let pair_rows: Vec<String> = pairs
        .iter()
        .map(|(a, b, ma, mb)| line(&json!({ "parts": [part_json(*a), part_json(*b)], "middles": [ma, mb] })))
        .collect();
    let centre_rows: Vec<String> = centres
        .iter()
        .map(|(c, m)| line(&json!({ "part": part_json(*c), "middle": m })))
        .collect();
    let mut fields = vec![
        ("look", line(&json!(reference))),
        ("view", line(&json!(view.name()))),
        ("keys", part_rows(&written["keys"])),
        ("caps", part_rows(&written["caps"])),
        ("pairs", list(6, &pair_rows)),
        ("centres", list(6, &centre_rows)),
    ];
    match frame {
        None => fields.push(("frame", "null".to_owned())),
        Some(f) => {
            let axis = Axis {
                at: kept_point(f.axis.at, 1e8),
                dir: kept_point(f.axis.dir, 1e11),
                keystone: kept(f.axis.keystone, 1e14),
                skew: kept(f.axis.skew, 1e14),
            };
            fields.push((
                "frame",
                line(&json!({
                    "at": axis.at,
                    "dir": axis.dir,
                    "keystone": axis.keystone,
                    "skew": axis.skew,
                    "plane": f.plane,
                    "pairs": f.pairs,
                    "centres": f.centres,
                    "misfit": kept(f.misfit, 1e7),
                })),
            ));
            fields.push(("words", line(&json!(f.words()))));
            let [x, y, w, h] = view.frame.map(f64::from);
            let points: Vec<String> = pairs
                .iter()
                .flat_map(|(_, _, a, b)| [*a, *b])
                .chain(centres.iter().map(|(_, m)| *m))
                .chain([[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
                .map(|q| {
                    line(&json!({
                        "at": q,
                        "mirror": kept_point(axis.mirror(q), 1e9),
                        "rectified": kept_point(axis.rectified(q), 1e9),
                        "frame": kept_point(axis.frame(q), 1e9),
                        "side": kept(axis.side(q), 1e9),
                    }))
                })
                .collect();
            fields.push(("points", list(6, &points)));
        }
    }
    object(4, &fields)
}

/// The frames of a built-in package: a case for each of its picture views with keys.
fn frames_of(p: &Package) -> Vec<String> {
    let canonical: Value = serde_json::from_str(&p.to_json()).expect("a manifest's canonical text is JSON");
    let mut out = Vec::new();
    for (li, look) in p.looks.iter().enumerate() {
        let reference = format!("{}/{}", p.id, look.id);
        for (vi, v) in look.views().iter().enumerate().filter(|(_, v)| !v.keys.is_empty()) {
            out.push(frame_case(&reference, v, &canonical["looks"][li]["views"][vi]));
        }
    }
    out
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

/// The export cases.
fn export_cases() -> Vec<String> {
    EXPORT
        .iter()
        .map(|(case, rights, builtin)| {
            let rights: Value = serde_json::from_str(rights).expect("a case's rights are JSON");
            let fields = export_fields(&rights, *builtin);
            line(&json!({ "case": case, "picture": rights, "builtin": builtin, "fields": fields }))
        })
        .collect()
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
fn svg_size_cases() -> Vec<String> {
    SVG_SIZE
        .iter()
        .map(|attrs| {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attrs}><rect width="1" height="1"/></svg>"#);
            let size = ngfxe_skin::v5::svg::profile(svg.as_bytes()).ok();
            line(&json!({ "svg": svg, "size": size }))
        })
        .collect()
}

/// A face and its cases: one for every view of every picture look of it, a point a line.
fn face_case(f: &Faced) -> String {
    let mut cases = Vec::new();
    for skin in f.face.skins.iter().filter(|s| s.kind == SkinKind::Picture) {
        for v in &skin.views {
            let points: Vec<String> = points_in(v).into_iter().map(|(x, y)| line(&hit(v, x, y))).collect();
            cases.push(object(
                8,
                &[
                    ("skin", line(&json!(skin.reference()))),
                    ("view", line(&json!(v.id))),
                    ("points", list(10, &points)),
                ],
            ));
        }
    }
    object(
        4,
        &[
            ("name", line(&json!(f.name))),
            ("cases", list(6, &cases)),
            ("face", laid_out(6, &json!(f.face))),
        ],
    )
}

/// A file's head line.
fn note(holds: &str) -> String {
    line(&json!(format!(
        "@generated by cargo xtask gen ts from ngfxe-app-shell's tests/skin_cases.rs, whose head says more; do not \
         edit. {holds}"
    )))
}

/// The files by name: each product's, and [`RULES`].
fn files() -> BTreeMap<String, String> {
    // a product's faces and frames
    let mut products: BTreeMap<String, [Vec<String>; 2]> = BTreeMap::new();
    for f in faces() {
        products.entry(f.package.clone()).or_default()[0].push(face_case(&f));
    }
    for l in ngfxe_app_shell::skin::builtin() {
        let frames = frames_of(&l.package);
        if !frames.is_empty() {
            products.entry(l.package.id.clone()).or_default()[1].extend(frames);
        }
    }
    let mut out: BTreeMap<String, String> = products
        .into_iter()
        .map(|(name, [faces, frames])| {
            let holds = "Faces as the shell makes them, each with points of its picture looks' views and what \
                         ngfxe_skin's hit test finds there (a key's index in the face, a move's pose, or nothing); and \
                         the mirror frame ngfxe_skin's fit finds for each view of the package.";
            let fields = [
                ("note", note(holds)),
                ("faces", list(2, &faces)),
                ("frames", list(2, &frames)),
            ];
            (name, format!("{}\n", object(0, &fields)))
        })
        .collect();
    let frames = [
        ("pairs", line(&json!(PAIRS))),
        ("centre", line(&json!(CENTRE))),
        ("side", line(&json!(fit::SIDE))),
        ("keystone_max", line(&json!(symmetry::KEYSTONE_MAX))),
    ];
    let holds = "What is no product's: the keys the fit ties and its largest keystone; the fields ngfxe_skin's export \
                 rule faults in a picture's rights; the size its SVG profile takes from a drawing's root (null: refused).";
    let fields = [
        ("note", note(holds)),
        ("frames", object(2, &frames)),
        ("export", list(2, &export_cases())),
        ("svgSize", list(2, &svg_size_cases())),
    ];
    let before = out.insert(RULES.to_owned(), format!("{}\n", object(0, &fields)));
    assert!(before.is_none(), "a skin package is named {RULES}");
    out
}

fn run(mut g: Generator) {
    let files = files();
    for (name, text) in &files {
        g.keep(
            &format!("{SKIN_CASES}/{name}.json"),
            text,
            "the shell's faces and ngfxe_skin's hit test make",
        );
    }
    g.only(SKIN_CASES, &files.keys().map(|name| format!("{name}.json")).collect());
    g.finish();
}

#[test]
fn the_skin_cases_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/skin-cases/"]
fn write_the_skin_cases() {
    run(Generator::write("ts"));
}

/// The files read back: each product's by name, and the rules'.
fn read_back() -> (BTreeMap<String, Value>, Value) {
    let mut files: BTreeMap<String, Value> = files()
        .into_iter()
        .map(|(name, text)| {
            let v = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}.json: {e}"));
            (name, v)
        })
        .collect();
    let rules = files.remove(RULES).expect("the rules' file");
    (files, rules)
}

/// A list of a file's.
fn rows<'a>(v: &'a Value, field: &str) -> &'a [Value] {
    v[field].as_array().unwrap_or_else(|| panic!("{field}: a list"))
}

/// The cases are what they say: every built-in picture look a board of a supported family offers has its face (one of
/// another product, such as the 6230's, has none, with its family's feature or without), in the file of its package;
/// every view of the test fold has its points, and each kind of answer occurs: a key, a move, nothing.
#[test]
fn the_cases_cover_every_built_in_photo_skin_and_the_fold() {
    let (files, _) = read_back();
    let listed: Vec<&Value> = files.values().flat_map(|v| rows(v, "faces")).collect();
    assert!(listed.len() >= 3, "{}", listed.len());
    let offered: Vec<String> = faces()
        .iter()
        .flat_map(|f| f.face.skins.iter().filter(|s| s.kind == SkinKind::Picture))
        .map(|s| s.reference())
        .collect();
    let registered: Vec<&str> = supported().map(|p| p.designator).collect();
    for l in ngfxe_app_shell::skin::builtin() {
        let p = &l.package;
        for look in p.looks.iter().filter(|look| !look.views().is_empty()) {
            let reference = format!("{}/{}", p.id, look.id);
            if !offered.contains(&reference) {
                assert!(
                    !p.fits.is_empty() && p.fits.iter().all(|d| !registered.contains(&d.as_str())),
                    "{reference}: no supported board offers it, yet its package names a supported product"
                );
                continue;
            }
            assert!(
                listed
                    .iter()
                    .flat_map(|f| rows(f, "cases"))
                    .any(|c| c["skin"] == reference.as_str()),
                "{reference}"
            );
        }
    }
    // a file holds its own package's: each face a case of it, each frame its
    for (name, v) in &files {
        let own = |v: &Value| v.as_str().is_some_and(|r| r.split('/').next() == Some(name.as_str()));
        for f in rows(v, "faces") {
            assert!(
                rows(f, "cases").iter().any(|c| own(&c["skin"])),
                "{name}: {}",
                f["name"]
            );
        }
        assert!(rows(v, "frames").iter().all(|f| own(&f["look"])), "{name}: its frames");
    }
    let fold = &files["test-fold"]["faces"][0];
    let views: Vec<&str> = rows(fold, "cases")
        .iter()
        .map(|c| c["view"].as_str().unwrap())
        .collect();
    assert_eq!(views, ["front@closed", "front@open", "back@open"]);
    let points: Vec<&Value> = listed
        .iter()
        .flat_map(|f| rows(f, "cases"))
        .flat_map(|c| rows(c, "points"))
        .collect();
    assert!(points.iter().any(|p| p.get("key").is_some()));
    assert!(points.iter().any(|p| p.get("move").is_some()));
    assert!(points.iter().any(|p| p.get("key").is_none() && p.get("move").is_none()));
    // the fold's face: two poses, two displays; its photo skin's views each in one pose; the Generic skin built in
    let f = &fold["face"];
    assert_eq!(f["poses"].as_array().unwrap().len(), 2);
    assert_eq!(f["displays"].as_array().unwrap().len(), 2);
    assert_eq!(f["skins"][1]["id"], "generic");
    assert_eq!(f["skins"][0]["views"][2]["screens"][0]["rotate"], 180);
    // the faces' own outlines, the page's to draw and hit-test as they are: each a closed path and a ring of chords
    let mut outlined = 0;
    for Faced { face, .. } in faces() {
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

/// The frames are what they say: a case for each built-in picture view with keys, in its package's order, each middle
/// its part's as the fit takes it, a plane found on most views with a frame (a view with no mirrored pair, as an
/// asymmetric keypad's, has none).
#[test]
fn the_frames_are_every_built_in_picture_views_own() {
    let (files, _) = read_back();
    let (mut planes, mut framed) = (0, 0);
    for l in ngfxe_app_shell::skin::builtin() {
        let mut cases = files.get(&l.package.id).map_or(&[][..], |v| rows(v, "frames")).iter();
        for look in &l.package.looks {
            for view in look.views().iter().filter(|v| !v.keys.is_empty()) {
                let what = format!("{}/{} {}", l.package.id, look.id, view.name());
                let case = cases.next().unwrap_or_else(|| panic!("{what}: no case"));
                assert_eq!(
                    format!("{} {}", case["look"].as_str().unwrap(), case["view"].as_str().unwrap()),
                    what
                );
                framed += usize::from(!case["frame"].is_null());
                planes += usize::from(case["frame"]["plane"] == true);
                for p in rows(case, "pairs") {
                    for (part, at) in rows(p, "parts").iter().zip(rows(p, "middles")) {
                        let part = match (part["key"].as_u64(), part["cap"].as_u64()) {
                            (Some(i), _) => Part::Key(i as usize),
                            (_, Some(i)) => Part::Cap(i as usize),
                            _ => panic!("a key or a cap: {part}"),
                        };
                        let m = symmetry::middle(view, part).expect("its middle");
                        let got = point_of(at);
                        assert!(
                            (got[0] - m[0]).abs() <= 1e-6 && (got[1] - m[1]).abs() <= 1e-6,
                            "{what}: {part:?}"
                        );
                    }
                }
            }
        }
        assert!(cases.next().is_none(), "{}: a case of no view of its", l.package.id);
    }
    assert!(planes * 2 > framed, "{planes} of {framed}");
}

/// A case's point, `[x, y]`.
fn point_of(v: &Value) -> [f64; 2] {
    [v[0].as_f64().expect("a number"), v[1].as_f64().expect("a number")]
}
