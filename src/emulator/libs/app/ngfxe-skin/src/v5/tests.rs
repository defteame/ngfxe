// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::ring::Curve;

const EVERY_FIELD: &str = include_str!("../../tests/fixtures/v5/every-field.json");

/// A package of one generic look, as small as the format allows.
const SMALL: &str = r##"{
  "schema": "ngfxe.skin/5",
  "id": "my-palette",
  "title": "A drawn phone in my colours",
  "version": 1,
  "author": "A. Person",
  "fits": ["*"],
  "looks": [
    {
      "kind": "generic",
      "id": "grey",
      "title": "Grey",
      "colours": {
        "body_top": "#42474F",
        "key": "#d8dce2"
      }
    }
  ]
}
"##;

#[test]
fn the_fixture_of_every_field_is_read() {
    let p = Package::parse(EVERY_FIELD).unwrap();
    assert_eq!((p.id.as_str(), p.version, p.fits.len()), ("every-field", 1, 2));
    assert!(p.description.as_deref().is_some_and(|d| d.starts_with("A fixture")));
    assert_eq!(
        p.looks.iter().map(|l| l.kind.name()).collect::<Vec<_>>(),
        ["picture", "generic", "model"]
    );
    let photo = &p.looks[0];
    assert_eq!(
        (photo.swatch, photo.wears()),
        (Some(Rgb([0x2a, 0x3b, 0x4c])), &["cover".to_owned()][..])
    );
    let [front, back] = photo.views() else {
        panic!("two views")
    };
    assert_eq!(
        (front.side, front.poses.as_slice()),
        (Side::Front, &["open".to_owned()][..])
    );
    assert_eq!(back.poses, ["open", "closed"]);
    assert_eq!(
        (front.name(), back.name()),
        ("front@open".to_owned(), "back@open+closed".to_owned())
    );
    assert!(back.in_pose("closed") && !front.in_pose("closed"));
    assert_eq!(front.scale, Some(450));
    assert_eq!(front.frame, [0, 0, 400, 800]);
    assert_eq!(
        front.screens,
        [Screen {
            display: "main".into(),
            rect: [100, 100, 210, 120],
            rotate: 90
        }]
    );
    // the picture and its rights, its original and its cutout
    let pic = &front.picture;
    assert_eq!(pic.rights.licence.as_deref(), Some("CC-BY-4.0"));
    assert!(!pic.rights.is_press() && back.picture.rights.is_press());
    assert_eq!(
        pic.rights.sources[0].archive.as_deref(),
        Some("https://example.org/archive/every-field/front.jpg")
    );
    let o = pic.original.as_ref().unwrap();
    assert_eq!(
        (o.file.as_str(), o.size),
        ("photo-front-original.png", Some([800, 1600]))
    );
    let c = pic.cutout.as_ref().unwrap();
    assert_eq!(
        (c.reduce, c.ground, c.tolerance, c.band, c.holes.len()),
        (Some([400, 800]), Rgb([0xf0; 3]), 12, 4, 1)
    );
    assert_eq!(
        c.shade,
        Shade {
            top: vec![[0, 40], [12, 25], [60, 0]],
            right: vec![[0, 10], [30, 0]],
            bottom: vec![[0, 5], [9, 0]],
            left: vec![[0, 30], [80, 0]],
        }
    );
    assert!(!pic.is_svg());
    // the three points, in hundredths
    let up = &front.key("up").unwrap().outline;
    assert_eq!(
        up.points[0],
        Point::Rounded {
            at: [16_000, 28_500],
            r: 400
        }
    );
    assert_eq!(
        up.points[2],
        Point::Curve(Curve {
            at: [24_500, 31_500],
            in_: [0, 0],
            out: [-500, 100],
            smooth: false
        })
    );
    assert_eq!(
        up.points[3],
        Point::Curve(Curve {
            at: [20_000, 31_825],
            in_: [2_000, 0],
            out: [-2_000, 0],
            smooth: true
        })
    );
    assert_eq!(front.caps[0].keys, ["up", "down"]);
    assert!(front.caps[0].pinned && front.key("2").unwrap().pinned && !front.key("1").unwrap().pinned);
    assert!(front.caps[0].hole.is_some());
    assert_eq!((front.lights[0].light.as_str(), front.lights[0].glow), ("keypad", 6));
    // a light's lit picture: its file and its rights, no original and no cutout
    let lit = front.lights[0].lit.as_ref().unwrap();
    assert_eq!(
        (
            lit.file.as_str(),
            lit.rights.licence.as_deref(),
            lit.rights.sources.len()
        ),
        ("photo-front-lit.webp", Some("CC-BY-4.0"), 1)
    );
    assert!(lit.original.is_none() && lit.cutout.is_none());
    assert_eq!(front.moves[0].to, "closed");
    // the generic look's every colour, the model's rights
    let Kind::Generic { colours } = &p.looks[1].kind else {
        panic!("generic")
    };
    assert_eq!(colours.given().len(), Colours::NAMES.len());
    let Kind::Model { model, .. } = &p.looks[2].kind else {
        panic!("model")
    };
    assert_eq!(
        (model.file.as_str(), model.rights.licence.as_deref()),
        ("phone.glb", Some("CC0-1.0"))
    );
    // the files, an original never shipped
    assert_eq!(
        p.files(),
        [
            "photo-front.webp",
            "photo-front-original.png",
            "photo-front-lit.webp",
            "photo-back.webp",
            "phone.glb"
        ]
    );
    assert_eq!(
        p.shipped(),
        [
            "photo-front.webp",
            "photo-front-lit.webp",
            "photo-back.webp",
            "phone.glb"
        ]
    );
    // the pictures, each with its look and its view: a view's own, then its lights'
    assert_eq!(
        p.pictures()
            .map(|(l, v, p)| (l, v, p.file.as_str()))
            .collect::<Vec<_>>(),
        [
            (0, 0, "photo-front.webp"),
            (0, 0, "photo-front-lit.webp"),
            (0, 1, "photo-back.webp")
        ]
    );
}

#[test]
fn defaults_are_read_where_a_field_is_left_out() {
    let p = Package::parse(SMALL).unwrap();
    assert!(p.fits_any());
    assert_eq!(p.look("grey").map(Look::is_generic), Some(true));
    let Kind::Generic { colours } = &p.looks[0].kind else {
        panic!("generic")
    };
    assert_eq!(
        colours.body_top,
        Some(Rgb([0x42, 0x47, 0x4f])),
        "a colour read in either case"
    );
    let light = EVERY_FIELD.replace("\"glow\": 6,\n", "");
    let p = Package::parse(&light).unwrap();
    assert_eq!(p.looks[0].views()[0].lights[0].glow, DEFAULT_GLOW);
    let bare = EVERY_FIELD.replace(
        r##""ground": "#f0f0f0",
              "tolerance": 12,
              "band": 4,"##,
        "",
    );
    let c = Package::parse(&bare).unwrap().looks[0].views()[0]
        .picture
        .cutout
        .clone()
        .unwrap();
    assert_eq!(
        (c.ground, c.tolerance, c.band),
        (Rgb::WHITE, DEFAULT_TOLERANCE, DEFAULT_BAND)
    );
}

#[test]
fn another_schema_is_refused_in_the_words_of_its_age() {
    let with = |schema: &str| Package::parse(&SMALL.replace("ngfxe.skin/5", schema)).unwrap_err();
    assert_eq!(
        with("ngfxe.skin/4"),
        "made for an older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only."
    );
    assert!(with("ngfxe.skin/1").starts_with("made for an older ngfxe (`ngfxe.skin/1`)"));
    assert_eq!(
        with("ngfxe.skin/6"),
        "made by a newer ngfxe (`ngfxe.skin/6`). This version reads `ngfxe.skin/5` only."
    );
    assert!(with("my.format").contains("its schema is `my.format`"));
    assert!(
        Package::parse("{\"id\": \"x\"}")
            .unwrap_err()
            .contains("names no schema")
    );
    assert!(Package::parse("{\"schema\": ").unwrap_err().contains("not JSON"));
    assert!(Package::parse("[1]").unwrap_err().contains("not a JSON object"));
    let big = format!("{SMALL}{}", " ".repeat(MAX_MANIFEST_BYTES));
    assert!(Package::parse(&big).unwrap_err().contains("1 MiB"));
}

#[test]
fn a_field_the_format_does_not_name_is_a_newer_ngfxes() {
    let e = Package::parse(&SMALL.replace("\"author\"", "\"writer\"")).unwrap_err();
    assert!(
        e.starts_with("made by a newer ngfxe: the field `writer` is unknown; a package's fields are `schema`"),
        "{e}"
    );
    let art = EVERY_FIELD.replace(
        "\"frame\": [0, 0, 400, 800],\n          \"scale\": 4.5,\n          \"screens\"",
        "\"frame\": [0, 0, 400, 800],\n          \"scale\": 4.5,\n          \"art\": [],\n          \"screens\"",
    );
    let e = Package::parse(&art).unwrap_err();
    assert!(
        e.starts_with("made by a newer ngfxe: the field `art` is unknown in `looks[0].views[0]`"),
        "{e}"
    );
    // a /4 field is no /5 field
    let ev = SMALL.replace(
        "\"title\": \"Grey\",",
        "\"title\": \"Grey\",\n      \"ev\": \"measured\",",
    );
    assert!(
        Package::parse(&ev)
            .unwrap_err()
            .contains("the field `ev` is unknown in `looks[0]`")
    );
    let colour = SMALL.replace("body_top", "body_bottom");
    assert!(
        Package::parse(&colour)
            .unwrap_err()
            .contains("`body_bottom` is unknown in `looks[0].colours`")
    );
    let kind = SMALL.replace("\"generic\"", "\"hologram\"");
    let e = Package::parse(&kind).unwrap_err();
    assert!(
        e.starts_with("made by a newer ngfxe: the look kind `hologram` of `looks[0]` is unknown"),
        "{e}"
    );
}

#[test]
fn what_is_wrong_is_said_where_it_is() {
    let e = |text: &str| Package::parse(text).unwrap_err();
    assert_eq!(
        e(&SMALL.replace("\"version\": 1", "\"version\": 1.5")),
        "`version` is a number with a fraction, not a whole number"
    );
    assert_eq!(
        e(&SMALL.replace("\"version\": 1", "\"version\": -1")),
        "`version` = -1 is out of range"
    );
    assert_eq!(
        e(&SMALL.replace("      \"title\": \"Grey\",\n", "")),
        "missing field `looks[0].title`"
    );
    assert_eq!(e(&SMALL.replace("\"fits\": [\"*\"],\n  ", "")), "missing field `fits`");
    assert!(
        e(&SMALL.replace("#d8dce2", "#d8dce")).contains("`looks[0].colours.key`: `#d8dce` is not a colour `#rrggbb`")
    );
    assert!(
        e(&EVERY_FIELD.replace("\"side\": \"back\"", "\"side\": \"under\""))
            .contains("`looks[0].views[1].side` = \"under\" is not one of \"front\"")
    );
    assert!(
        e(&EVERY_FIELD.replace("\"rect\": [100, 100, 210, 120]", "\"rect\": [100, 100, 210]"))
            .contains("`looks[0].views[0].screens[0].rect` has 3 numbers, not 4")
    );
    assert!(
        e(&EVERY_FIELD.replace(
            "\"frame\": [0, 0, 400, 800],\n          \"scale\": 4.5,\n          \"screens\"",
            "\"frame\": [0, 0, 400, 800],\n          \"scale\": 0,\n          \"screens\""
        ))
        .contains("`looks[0].views[0].scale` is 0")
    );
    assert!(
        e(&EVERY_FIELD.replace("\"pose\": \"open\"", "\"pose\": []"))
            .contains("`looks[0].views[0].pose` is an empty list")
    );
    // an outline's own words follow its place
    let two = EVERY_FIELD.replace(
        "[170, 420],\n                [230, 420],\n                [230, 460],\n                [170, 460]",
        "[170, 420],\n                [230, 420]",
    );
    let words = e(&two);
    assert!(words.starts_with("looks[0].views[0].keys[1].outline: "), "{words}");
    let hole = EVERY_FIELD.replace("[12, 14]\n                ]", "\"x\"\n                ]");
    let words = e(&hole);
    assert!(
        words.starts_with("looks[0].views[0].picture.cutout.holes[0]: "),
        "{words}"
    );
}

/// The schema, `schemas/ngfxe.skin-5.schema.json` at the repository's root, read as the test runs (a file of no package:
/// never compiled in).
#[allow(
    clippy::disallowed_methods,
    reason = "a test reads the repository's schema (the crate itself reads no file)"
)]
fn schema() -> serde_json::Value {
    let at = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../schemas/ngfxe.skin-5.schema.json"
    );
    let text = std::fs::read_to_string(at).unwrap_or_else(|e| panic!("{at}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{at}: {e}"))
}

fn sorted<'a>(keys: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut v: Vec<&str> = keys.into_iter().collect();
    v.sort_unstable();
    v
}

#[test]
fn the_schema_holds_each_object_to_the_readers_fields() {
    use read::*;
    let schema = schema();
    let defs = schema["$defs"].as_object().unwrap();
    let objects: [(&str, &[&str]); 18] = [
        ("package", &PACKAGE_KEYS),
        ("pictureLook", &PICTURE_LOOK_KEYS),
        ("genericLook", &GENERIC_LOOK_KEYS),
        ("modelLook", &MODEL_LOOK_KEYS),
        ("view", &VIEW_KEYS),
        ("picture", &PICTURE_KEYS),
        ("credited", &CREDITED_KEYS),
        ("source", &SOURCE_KEYS),
        ("original", &ORIGINAL_KEYS),
        ("cutout", &CUTOUT_KEYS),
        ("shade", &SHADE_KEYS),
        ("screen", &SCREEN_KEYS),
        ("key", &KEY_KEYS),
        ("cap", &CAP_KEYS),
        ("light", &LIGHT_KEYS),
        ("move", &MOVE_KEYS),
        ("colours", Colours::NAMES),
        ("curvePoint", &crate::ring::CURVE_FIELDS),
    ];
    for (name, keys) in objects {
        let def = &defs[name];
        let props = def["properties"]
            .as_object()
            .unwrap_or_else(|| panic!("`$defs.{name}`"));
        assert_eq!(
            sorted(props.keys().map(String::as_str)),
            sorted(keys.iter().copied()),
            "`$defs.{name}`'s properties against the reader's fields"
        );
        assert_eq!(
            def["additionalProperties"], false,
            "`$defs.{name}` refuses a field it does not name"
        );
    }
    for (name, def) in defs {
        if def["type"] == "object" {
            assert!(
                objects.iter().any(|(n, _)| n == name),
                "`$defs.{name}` is an object the reader does not read"
            );
        }
    }
    assert_eq!(schema["$ref"], "#/$defs/package");
    assert_eq!(defs["package"]["properties"]["schema"]["const"], SCHEMA);
    let kinds: Vec<&str> = ["pictureLook", "genericLook", "modelLook"]
        .iter()
        .map(|l| defs[*l]["properties"]["kind"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, KINDS);
    let sides: Vec<&str> = defs["view"]["properties"]["side"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    assert_eq!(sides, Side::ALL.map(Side::name));
    assert_eq!(
        defs["screen"]["properties"]["rotate"]["enum"],
        serde_json::json!([0, 90, 180, 270])
    );
    assert_eq!(defs["light"]["properties"]["glow"]["maximum"], MAX_GLOW);
    assert_eq!(defs["cutout"]["properties"]["band"]["maximum"], MAX_BAND);
    assert_eq!(defs["shadeSide"]["maxItems"], MAX_SHADE_POINTS);
    assert_eq!(defs["outline"]["maxItems"], crate::ring::MAX_POINTS);
}

#[test]
fn the_fixture_of_every_field_names_each_field_the_schema_names() {
    fn keys_in<'a>(v: &'a serde_json::Value, out: &mut Vec<&'a str>) {
        match v {
            serde_json::Value::Object(o) => {
                for (k, x) in o {
                    out.push(k.as_str());
                    keys_in(x, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| keys_in(x, out)),
            _ => {}
        }
    }
    let fixture: serde_json::Value = serde_json::from_str(EVERY_FIELD).unwrap();
    let mut used = Vec::new();
    keys_in(&fixture, &mut used);
    let schema = schema();
    let mut missing = Vec::new();
    for (name, def) in schema["$defs"].as_object().unwrap() {
        for key in def["properties"].as_object().into_iter().flatten().map(|(k, _)| k) {
            if !used.contains(&key.as_str()) {
                missing.push(format!("{name}.{key}"));
            }
        }
    }
    assert!(missing.is_empty(), "the fixture names none of {missing:?}");
}

#[test]
fn a_value_out_of_the_schemas_range_is_refused_by_the_reader_too() {
    let e = |from: &str, to: &str| Package::parse(&EVERY_FIELD.replace(from, to)).unwrap_err();
    assert!(e("\"rotate\": 90", "\"rotate\": 45").contains("0, 90, 180 or 270"));
    assert!(
        e("\"glow\": 6", "\"glow\": 65").contains("`looks[0].views[0].lights[0].glow` = 65 is out of range: 0 to 64")
    );
    assert!(e("\"band\": 4", "\"band\": 0").contains("1 to 16"));
    assert!(e("\"tolerance\": 12", "\"tolerance\": 256").contains("out of range"));
    assert!(
        e("[12, 25]", "[12, 101]")
            .contains("`looks[0].views[0].picture.cutout.shade.top`: a cover of 101 is out of range: 0 to 100")
    );
    let many = (0..17).map(|n| format!("[{n}, 0]")).collect::<Vec<_>>().join(", ");
    assert!(e("[12, 25]", &many).contains("`looks[0].views[0].picture.cutout.shade.top` lists 19 pairs: 2 to 16"));
}

#[test]
fn the_canonical_text_is_written_back_as_it_was_read() {
    let p = Package::parse(EVERY_FIELD).unwrap();
    assert_eq!(
        p.to_json(),
        EVERY_FIELD,
        "the fixture of every field is its canonical text"
    );
    assert_eq!(Package::parse(&p.to_json()).unwrap(), p);
    // colours in lower case, the rest as it was
    let small = Package::parse(SMALL).unwrap().to_json();
    assert_eq!(small, SMALL.replace("#42474F", "#42474f"));
}

#[test]
fn defaults_and_other_spellings_are_written_the_one_way() {
    // every default given, a curve point of no handle, a smooth flag false, a handle of [0, 0], one pose as a list,
    // hand-typed on few lines
    let typed = r##"{"schema": "ngfxe.skin/5", "id": "typed", "title": "Typed", "version": 2, "author": "A. Person",
      "fits": ["XY-1"], "looks": [{"kind": "picture", "id": "silver", "title": "Silver", "wears": [], "views": [
        {"side": "front", "pose": ["open"], "picture": {"file": "front.webp", "credit": "A. Person, 2026",
          "licence": "CC-BY-4.0", "sources": [{"url": "https://example.org/front.jpg"}],
          "original": {"file": "front.png"}, "cutout": {"ground": "#FFFFFF", "tolerance": 8, "band": 3, "holes": []}},
         "frame": [0, 0, 640, 1040], "scale": 9.504, "screens": [{"display": "main", "rect": [130, 210, 380, 500], "rotate": 0}],
         "keys": [{"key": "1", "pinned": false, "outline": [[150.004, 1300, 8], {"at": [270, 1300], "smooth": false},
           {"at": [270, 1370], "in": [0, 0], "out": [-5, 0.5], "smooth": false}, [150, 1370.5]]}],
         "lights": [{"light": "keypad", "glow": 8, "outline": [[100, 1210], [540, 1210], [540, 1800]]}],
         "moves": [], "caps": []}]}]}"##;
    let want = r#"{
  "schema": "ngfxe.skin/5",
  "id": "typed",
  "title": "Typed",
  "version": 2,
  "author": "A. Person",
  "fits": ["XY-1"],
  "looks": [
    {
      "kind": "picture",
      "id": "silver",
      "title": "Silver",
      "views": [
        {
          "side": "front",
          "pose": "open",
          "picture": {
            "file": "front.webp",
            "credit": "A. Person, 2026",
            "licence": "CC-BY-4.0",
            "sources": [
              {
                "url": "https://example.org/front.jpg"
              }
            ],
            "original": {
              "file": "front.png"
            },
            "cutout": {}
          },
          "frame": [0, 0, 640, 1040],
          "scale": 9.5,
          "screens": [
            {
              "display": "main",
              "rect": [130, 210, 380, 500]
            }
          ],
          "keys": [
            {
              "key": "1",
              "outline": [
                [150, 1300, 8],
                [270, 1300],
                {"at": [270, 1370], "out": [-5, 0.5]},
                [150, 1370.5]
              ]
            }
          ],
          "lights": [
            {
              "light": "keypad",
              "outline": [
                [100, 1210],
                [540, 1210],
                [540, 1800]
              ]
            }
          ]
        }
      ]
    }
  ]
}
"#;
    let p = Package::parse(typed).unwrap();
    assert_eq!(p.to_json(), want);
    assert_eq!(
        Package::parse(want).unwrap(),
        p,
        "the canonical text reads as the typed one"
    );
}

/// The face the fixture of every field fits: AB-12, two poses (open shows the main display and reaches the keypad;
/// closed shows none), a keypad light and a cover it can wear.
fn ab12() -> crate::device::Device {
    use crate::device::{Device, DeviceLight, DevicePart, DevicePose};
    let keys = ["1", "2", "up", "down", "power"];
    let mut d = Device::board("ab12-0100", "AB-12", keys.map(|k| (k, vec![])), [96, 168]);
    d.lights = vec![
        DeviceLight {
            id: "display".into(),
            group: None,
            part: None,
        },
        DeviceLight {
            id: "keypad".into(),
            group: None,
            part: None,
        },
    ];
    d.poses = vec![
        DevicePose {
            id: "open".into(),
            displays: vec!["main".into()],
            keys: keys.map(String::from).to_vec(),
        },
        DevicePose {
            id: "closed".into(),
            displays: vec![],
            keys: vec!["power".into()],
        },
    ];
    d.parts = vec![DevicePart { id: "cover".into() }];
    d
}

/// The errors of a report, in one line.
fn errors(r: &Report) -> String {
    r.errors.join("; ")
}

#[test]
fn the_fixture_of_every_field_passes_the_check_and_fits_its_face() {
    let p = Package::parse(EVERY_FIELD).unwrap();
    let r = p.check();
    assert!(r.is_ok(), "{}", errors(&r));
    let fits = p.fit(&ab12());
    assert_eq!(
        fits.iter().map(|f| (f.look.as_str(), f.offered)).collect::<Vec<_>>(),
        [("photo", true), ("palette", true), ("model", false)],
        "{fits:?}"
    );
    // the notes in plain words, each with what it is about for an app to word it its own way
    let photo = &fits[0].report;
    assert_eq!(
        photo.notes,
        [
            "Photo has no front view of the pose closed. It is not offered while the phone is closed.",
            "Photo has no place for the key power. The phone's menu still offers it.",
        ],
    );
    assert_eq!(
        [Line::Note(0), Line::Note(1)].map(|n| photo.about_of(n).cloned()),
        [
            Some(About::Pose("closed".into())),
            Some(About::Keys(vec!["power".into()]))
        ],
    );
    let model = &fits[2].report;
    assert_eq!(
        model.notes,
        ["Model is a 3D model. This ngfxe does not draw 3D models, so it is left out."]
    );
    assert_eq!(model.about_of(Line::Note(0)), Some(&About::Model));
    // another phone is not named; an accessory never
    let mut other = ab12();
    other.product = "XY-1".into();
    assert!(!p.fit(&other)[0].offered && !p.names(&other));
    other.product = "AB-13".into();
    assert!(p.names(&other));
    // the phones of `fits`: known, and of one face
    let r = p.check_faces(|d| (d == "AB-12" || d == "AB-13").then(ab12));
    assert!(r.is_ok(), "{}", errors(&r));
    assert!(
        errors(&p.check_faces(|d| (d == "AB-12").then(ab12))).contains("`AB-13`, a phone this ngfxe does not know")
    );
    let r = p.check_faces(|d| {
        let mut f = ab12();
        if d == "AB-13" {
            f.parts.clear();
        }
        Some(f)
    });
    assert!(errors(&r).contains("not one phone"), "{}", errors(&r));
}

#[test]
fn a_parts_lights_are_noted_only_on_a_look_that_wears_the_part() {
    // the AB-12 with a cover's lights, a group of the part `cover`
    let mut d = ab12();
    d.lights.push(crate::device::DeviceLight {
        id: "cover-leds".into(),
        group: None,
        part: Some("cover".into()),
    });
    let told = |p: &Package| {
        p.fit(&d)[0]
            .report
            .abouts
            .iter()
            .any(|(_, a)| *a == About::Light("cover-leds".into()))
    };
    // the photo wears the cover and no view of it shows the cover's lights: said
    let worn = Package::parse(EVERY_FIELD).unwrap();
    assert!(told(&worn), "{:?}", worn.fit(&d)[0].report.notes);
    // a photo that does not wear it could not place them: not told of them
    let mut v: serde_json::Value = serde_json::from_str(EVERY_FIELD).unwrap();
    v["looks"][0]["wears"] = serde_json::json!([]);
    let bare = Package::parse(&v.to_string()).unwrap();
    assert!(!told(&bare), "{:?}", bare.fit(&d)[0].report.notes);
}

#[test]
fn the_licence_rule_says_what_leaves_the_app() {
    let p = Package::parse(EVERY_FIELD).unwrap();
    // to ship: the back is a press picture by its rights, the front and the model under licences with sources
    let r = p.check_to_ship();
    assert!(r.is_ok(), "{}", errors(&r));
    let unlicensed = EVERY_FIELD
        .replace("\"licence\": \"CC-BY-4.0\",\n", "")
        .replace("\"terms\": \"Made for the tests.\",\n", "");
    let words = errors(&Package::parse(&unlicensed).unwrap().check_to_ship());
    assert!(
        words.contains("view `front@open`: the picture `photo-front.webp` has no licence"),
        "{words}"
    );
    assert!(
        words.contains("view `front@open`: the picture `photo-front-lit.webp` has no licence"),
        "{words}"
    );
    let nc = EVERY_FIELD.replace("CC-BY-4.0", "CC-BY-NC-4.0");
    assert!(errors(&Package::parse(&nc).unwrap().check_to_ship()).contains("is under `CC-BY-NC-4.0`"));
    let sourceless = EVERY_FIELD.replace(
        r#""sources": [
          {
            "url": "https://example.org/every-field/phone.glb"
          }
        ]"#,
        r#""sources": []"#,
    );
    let words = errors(&Package::parse(&sourceless).unwrap().check_to_ship());
    assert!(
        words.contains("the model `phone.glb` is under CC0-1.0: give at least one of its `sources`"),
        "{words}"
    );
}

/// A view's manifest built from the fixture with one change, checked; its errors.
fn faults(from: &str, to: &str) -> String {
    assert!(EVERY_FIELD.contains(from), "{from}");
    errors(&Package::parse(&EVERY_FIELD.replacen(from, to, 1)).unwrap().check())
}

#[test]
fn the_check_says_what_is_wrong_where_it_is() {
    let c = |from: &str, to: &str, words: &str| {
        let e = faults(from, to);
        assert!(e.contains(words), "`{from}` -> `{to}`: {e}");
    };
    c(
        "\"id\": \"every-field\"",
        "\"id\": \"Every_field\"",
        "the id `Every_field` is not lower-case",
    );
    c(
        "\"id\": \"every-field\"",
        "\"id\": \"generic\"",
        "the built-in Generic skin's",
    );
    c("\"version\": 1", "\"version\": 0", "`version` counts from 1");
    c(
        "\"fits\": [\"AB-12\", \"AB-13\"]",
        "\"fits\": [\"*\"]",
        "the look `photo` shows one phone",
    );
    c(
        "\"fits\": [\"AB-12\", \"AB-13\"]",
        "\"fits\": [\"ab-12\"]",
        "`ab-12` is not a type designator",
    );
    c(
        "\"fits\": [\"AB-12\", \"AB-13\"]",
        "\"fits\": [\"AB-12\", \"AB-12\"]",
        "lists `AB-12` twice",
    );
    c(
        "\"fits\": [\"AB-12\", \"AB-13\"]",
        "\"fits\": []",
        "`fits` lists 0 phones",
    );
    c(
        "\"id\": \"palette\"",
        "\"id\": \"photo\"",
        "the look `photo` is listed twice",
    );
    c(
        "\"title\": \"Palette\"",
        "\"title\": \"\"",
        "the look `palette`'s title is one line",
    );
    c("\"side\": \"front\"", "\"side\": \"left\"", "has no front view");
    c(
        "\"side\": \"back\"",
        "\"side\": \"front\"",
        "two views of one side and pose: `front@open` and `front@open+closed`",
    );
    c(
        "\"pose\": [\"open\", \"closed\"],\n",
        "",
        "some views name their pose and some do not",
    );
    c(
        "\"scale\": 4.5,\n          \"screens\"",
        "\"screens\"",
        "a view of a pose gives its `scale`",
    );
    c(
        "\"file\": \"photo-back.webp\"",
        "\"file\": \"photo-front.webp\"",
        "`photo-front.webp` is named twice",
    );
    c(
        "\"file\": \"photo-back.webp\"",
        "\"file\": \"photo-back.gif\"",
        "a WebP, PNG or JPEG picture or an SVG drawing",
    );
    c(
        "\"file\": \"photo-back.webp\"",
        "\"file\": \"../back.webp\"",
        "not a plain file name",
    );
    c(
        "\"file\": \"photo-front.webp\"",
        "\"file\": \"photo-front.svg\"",
        "an SVG picture is drawn, not cut from a photo",
    );
    c(
        "\"credit\": \"ngfxe, 2026\",\n            \"terms\"",
        "\"credit\": \" \",\n            \"terms\"",
        "`credit` is empty",
    );
    c(
        "\"licence\": \"CC-BY-4.0\"",
        "\"licence\": \"CC BY 4.0\"",
        "an SPDX identifier",
    );
    c(
        "\"url\": \"https://example.org/every-field/front.jpg\"",
        "\"url\": \"ftp://example.org/x\"",
        "http:// or https://",
    );
    c(
        "\"sha256\": \"1111",
        "\"sha256\": \"X111",
        "is not 64 lower-case hex digits",
    );
    c(
        "\"reduce\": [400, 800]",
        "\"reduce\": [400, 700]",
        "is not the 800 x 1600 original's proportions", // not-a-model-name: a picture's size
    );
    c(
        "\"reduce\": [400, 800]",
        "\"reduce\": [900, 1800]",
        "does not reduce the 800 x 1600 original", // not-a-model-name: a picture's size
    );
    c(
        "\"rect\": [100, 100, 210, 120]",
        "\"rect\": [300, 100, 210, 120]",
        "is not a box inside the frame",
    );
    c(
        "\"display\": \"main\"",
        "\"display\": \"\"",
        "a screen names no display",
    );
    c(
        "\"side\": \"front\"",
        "\"side\": \"angle\"",
        "a view of side `angle` shows no screen",
    );
    c(
        "\"side\": \"front\"",
        "\"side\": \"keyboard\"",
        "a view of side `keyboard` shows no screen",
    );
    c("\"key\": \"2\"", "\"key\": \"1\"", "the key `1` is placed twice");
    c(
        "[170, 420],\n                [230, 420]",
        "[170, 420],\n                [170, 420]",
        "the key `2`: [0] and [1] are one point",
    );
    c(
        "[170, 420],\n                [230, 420]",
        "[150, 420],\n                [230, 420]",
        "the keys `1` and `2` share the pixel",
    );
    c(
        "[170, 420],\n                [230, 420],\n                [230, 460],\n                [170, 460]",
        "[170, 420],\n                [172, 420],\n                [172, 460],\n                [170, 460]",
        "the key `2` is 2 x 40 pixels",
    );
    c(
        "[230, 420],\n                [230, 460]",
        "[430, 420],\n                [430, 460]",
        "the key `2` leaves the frame",
    );
    c(
        "[100, 420, 8],\n                [160, 420, 8],\n                [160, 460, 8],\n                [100, 460, 8]",
        "[100, 200, 8],\n                [160, 200, 8],\n                [160, 240, 8],\n                [100, 240, 8]",
        "the key `1` reaches onto a screen",
    );
    c(
        "\"keys\": [\"up\", \"down\"]",
        "\"keys\": [\"up\"]",
        "carries 1 key(s): a cap carries two at least",
    );
    c(
        "\"keys\": [\"up\", \"down\"]",
        "\"keys\": [\"up\", \"left\"]",
        "carries the key `left`, which the view does not place",
    );
    c(
        "[190, 322],\n                [210, 322]",
        "[190, 300],\n                [210, 300]",
        "the key `up` reaches into its cap's hole",
    );
    c(
        "[150, 280, 10],\n                [250, 280, 10]",
        "[150, 300, 10],\n                [250, 300, 10]",
        "the key `up` reaches outside its cap",
    );
    c(
        "[190, 322],\n                [210, 322],\n                [210, 338],\n                [190, 338]",
        "[190, 322],\n                [290, 322],\n                [290, 338],\n                [190, 338]",
        "the cap `up_down`'s hole is not inside it",
    );
    c(
        "\"light\": \"keypad\"",
        "\"light\": \"\"",
        "a light names no light of the face",
    );
    c(
        "\"file\": \"photo-front-lit.webp\"",
        "\"file\": \"photo-front.webp\"",
        "`photo-front.webp` is named twice: the picture of look `photo`, view `front@open` and the light `keypad` lit, \
         of look `photo`, view `front@open`",
    );
    c(
        "\"file\": \"photo-front-lit.webp\"",
        "\"file\": \"photo-front-lit.gif\"",
        "view `front@open`: the picture `photo-front-lit.gif` is a WebP, PNG or JPEG picture or an SVG drawing",
    );
    c(
        "\"file\": \"photo-front-lit.webp\",\n                \"credit\": \"ngfxe, 2026\"",
        "\"file\": \"photo-front-lit.webp\",\n                \"credit\": \" \"",
        "view `front@open`: the light `keypad`'s `lit`: `credit` is empty",
    );
    c(
        "\"to\": \"closed\"",
        "\"to\": \"open\"",
        "a move leads to `open`, a pose the view shows",
    );
    c(
        "[0, 0],\n                [400, 0],\n                [400, 40],\n                [0, 40]",
        "[0, 400],\n                [400, 400],\n                [400, 440],\n                [0, 440]",
        "the move to `closed` and the key `1` share the pixel",
    );
    c(
        "[10, 10],\n                  [14, 10],\n                  [12, 14]",
        "[10, 10],\n                  [14, 10],\n                  [18, 10]",
        "the cutout's hole 0: ",
    );
    c(
        "[0, 40],\n                  [12, 25]",
        "[2, 40],\n                  [12, 25]",
        "view `front@open`: the cutout's shade from the top begins at 2: its first distance is 0",
    );
    c(
        "[12, 25]",
        "[60, 25]",
        "view `front@open`: the cutout's shade from the top gives 60 after 60: its distances rise",
    );
    c(
        "[80, 0]",
        "[80, 1]",
        "view `front@open`: the cutout's shade from the left ends at a cover of 1: its last cover is 0",
    );
    c(
        "          \"screens\": [\n            {\n              \"display\": \"main\",\n              \"rect\": [100, 100, 210, \
         120],\n              \"rotate\": 90\n            }\n          ],\n",
        "",
        "view `front@open`: the cutout's shade lies on a screen's glass: the view has no screen",
    );
    c(
        "\"file\": \"phone.glb\"",
        "\"file\": \"phone.obj\"",
        "is a GLB file, `.glb`",
    );
}

#[test]
fn a_rounding_beside_a_curve_is_the_rings_fault_said_where_it_is() {
    let e = faults(
        "[160, 375, 4.5]",
        "[160, 375, 4.5],\n                {\"at\": [157, 360], \"in\": [0, 5]}",
    );
    assert!(
        e.contains("look `photo`, view `front@open`: the key `down`: [4] is a rounded corner beside a curve ([5] after it has `in`)"),
        "{e}"
    );
}

#[test]
fn a_shape_of_a_report_points_where_it_is_about() {
    let p = Package::parse(&EVERY_FIELD.replacen("\"key\": \"2\"", "\"key\": \"1\"", 1)).unwrap();
    let r = p.check();
    let place = r.place_of(Line::Error(0));
    assert_eq!(
        (place.skin, place.view, place.shape),
        (Some(0), Some(0), Some((ShapeKind::Key, 1)))
    );
}

#[test]
fn the_fit_says_what_the_face_lacks() {
    let p = Package::parse(EVERY_FIELD).unwrap();
    let words = |d: &crate::device::Device| errors(&p.fit(d)[0].report);
    let mut d = ab12();
    d.keys.retain(|k| k.name != "2");
    assert!(
        words(&d).contains("the AB-12 has no key `2`; its keys are 1, up, down, power"),
        "{}",
        words(&d)
    );
    let mut d = ab12();
    d.displays[0].size = [96, 96];
    assert!(
        words(&d).contains("the display `main` is 96 x 96 and its box 210 x 120"),
        "{}",
        words(&d)
    );
    let mut d = ab12();
    d.poses[0].keys.retain(|k| k != "up");
    assert!(
        words(&d).contains("the key `up` cannot be reached in the pose `open`"),
        "{}",
        words(&d)
    );
    let mut d = ab12();
    d.poses[0].displays.clear();
    assert!(
        words(&d).contains("the display `main` is not seen in the pose `open`"),
        "{}",
        words(&d)
    );
    let mut d = ab12();
    d.poses.truncate(1);
    assert!(
        words(&d).contains("the AB-12 has one pose: a view names none"),
        "{}",
        words(&d)
    );
    let mut d = ab12();
    d.poses[1].id = "shut".into();
    assert!(
        words(&d).contains("the AB-12 has no pose `closed`; its poses are open, shut"),
        "{}",
        words(&d)
    );
    assert!(words(&d).contains("a move leads to `closed`"), "{}", words(&d));
    let mut d = ab12();
    d.parts.clear();
    assert!(
        words(&d).contains("wears `cover`, which the AB-12 cannot wear"),
        "{}",
        words(&d)
    );
    let mut d = ab12();
    d.lights.retain(|l| l.id != "keypad");
    assert!(words(&d).contains("has no light `keypad`"), "{}", words(&d));
}

/// A key that only the keyboard by itself shows is on no picture of the whole phone.
#[test]
fn a_key_on_the_keyboard_view_alone_has_no_place_on_the_phone() {
    let mut p = Package::parse(EVERY_FIELD).unwrap();
    let views = p.looks[0].views_mut().unwrap();
    let mut keyboard = views[0].clone();
    keyboard.side = Side::Keyboard;
    keyboard.screens.clear();
    keyboard.caps.clear();
    keyboard.keys.retain(|k| k.key == "2");
    views[0].keys.retain(|k| k.key != "2");
    views.push(keyboard);
    let fit = &p.fit(&ab12())[0].report;
    assert_eq!(errors(fit), "");
    assert!(
        fit.notes
            .contains(&"Photo has no place for the keys 2 and power. The phone's menu still offers them.".to_owned()),
        "{:?}",
        fit.notes
    );
}

/// A monochrome display's cells are taller than wide: its box is held to the area they fill, upright or on its side.
#[test]
fn a_screen_is_held_to_the_shape_of_its_cells() {
    let mut p = Package::parse(EVERY_FIELD).unwrap();
    let mut square = ab12();
    square.displays[0].size = [84, 48];
    // 84 × 48 cells of 0.32 × 0.42 mm fill 4:3
    let tall = square.clone().with_cell([320, 420]);
    for (rotate, rect, box_words) in [
        (
            0,
            [100, 100, 200, 150],
            "84 x 48, its cells 320 wide and 420 high, and its box 210 x 120",
        ),
        (
            90,
            [100, 100, 150, 200],
            "48 x 84, its cells 320 wide and 420 high, and its box 120 x 210",
        ),
    ] {
        let screen = |p: &mut Package, rect| {
            p.looks[0].views_mut().unwrap()[0].screens[0] = Screen {
                display: "main".into(),
                rect,
                rotate,
            };
        };
        screen(&mut p, rect);
        let words = |p: &Package, d: &crate::device::Device| errors(&p.fit(d)[0].report);
        assert_eq!(words(&p, &tall), "", "turned {rotate}");
        assert!(words(&p, &square).contains("off its proportions"), "turned {rotate}");
        // a box of the square cells' proportions (7:4) is not the tall ones'
        screen(
            &mut p,
            if rotate == 0 {
                [100, 100, 210, 120]
            } else {
                [100, 100, 120, 210]
            },
        );
        assert_eq!(words(&p, &square), "", "turned {rotate}");
        assert!(words(&p, &tall).contains(box_words), "{}", words(&p, &tall));
    }
}

/// A PNG's first bytes, as far as its pixel size: what a folder's check reads of a picture.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([8, 6, 0, 0, 0]);
    b
}

/// The fixture of every field with PNG pictures, in its folder with its files: the pictures 400 x 800, the model, and
/// the repository's note; the original kept elsewhere.
fn every_folder() -> Vec<(String, Vec<u8>)> {
    let text = EVERY_FIELD
        .replace("photo-front.webp", "photo-front.png")
        .replace("photo-front-lit.webp", "photo-front-lit.png")
        .replace("photo-back.webp", "photo-back.png");
    vec![
        ("every-field/skin.json".into(), text.into_bytes()),
        ("every-field/photo-front.png".into(), png(400, 800)),
        ("every-field/photo-front-lit.png".into(), png(400, 800)),
        ("every-field/photo-back.png".into(), png(400, 800)),
        ("every-field/phone.glb".into(), b"glTF\x02\0\0\0".to_vec()),
        ("every-field/README.md".into(), b"# A note\n".to_vec()),
        ("every-field/.DS_Store".into(), Vec::new()),
    ]
}

/// The folder of [`every_folder`] with one file's bytes changed (`None`: taken out).
fn folder_with(name: &str, bytes: Option<Vec<u8>>) -> Folder {
    let mut files = every_folder();
    files.retain(|(n, _)| n != name);
    if let Some(b) = bytes {
        files.push((name.to_owned(), b));
    }
    Folder::from_files(files).unwrap().0
}

#[test]
fn a_folder_is_read_and_its_files_checked() {
    let (f, notes) = Folder::from_files(every_folder()).unwrap();
    assert!(
        notes.is_empty(),
        "the note and the litter left out without a word: {notes:?}"
    );
    assert_eq!(f.dir.as_deref(), Some("every-field"));
    assert_eq!(
        f.files.keys().collect::<Vec<_>>(),
        ["phone.glb", "photo-back.png", "photo-front-lit.png", "photo-front.png"]
    );
    assert_eq!(f.sizes().get("photo-front.png"), Some(&[400, 800]));
    let r = f.check();
    assert!(r.is_ok(), "{}", errors(&r));
    // a file the manifest does not name is left out, with a note
    let mut files = every_folder();
    files.push(("every-field/extra.png".into(), png(1, 1)));
    let (_, notes) = Folder::from_files(files).unwrap();
    assert_eq!(notes, ["extra.png: the manifest does not name it, left out"]);
}

#[test]
fn a_folders_files_are_held_to_the_manifest() {
    let e = |f: &Folder| errors(&f.check());
    let mut f = Folder::from_files(every_folder()).unwrap().0;
    f.dir = Some("other".into());
    assert!(e(&f).contains("the package's id `every-field` is not its folder's name, `other`"));
    assert!(
        e(&folder_with("every-field/photo-back.png", None))
            .contains("the picture photo-back.png is not in the package")
    );
    let jpeg = b"\xff\xd8\xff\xe0".to_vec();
    assert!(
        e(&folder_with("every-field/photo-back.png", Some(jpeg)))
            .contains("photo-back.png is a jpeg file, not the png")
    );
    // the cutout keeps the reduced size; the frame and the lights stay on the picture
    let small = e(&folder_with("every-field/photo-front.png", Some(png(400, 700))));
    assert!(
        small.contains("the cutout makes a 400 x 800 picture and the picture is 400 x 700"),
        "{small}"
    );
    assert!(
        small.contains("the frame [0, 0, 400, 800] leaves the 400 x 700 picture"),
        "{small}"
    );
    let narrow = e(&folder_with("every-field/photo-back.png", Some(png(200, 800))));
    assert!(
        narrow.contains("view `back@open+closed`: the frame [0, 0, 400, 800] leaves the 200 x 800 picture"),
        "{narrow}"
    );
    assert!(
        e(&folder_with("every-field/phone.glb", Some(b"OBJ".to_vec())))
            .contains("the model phone.glb is not a GLB file")
    );
    // a light's lit picture lies over the view's, pixel for pixel
    let other = folder_with("every-field/photo-front-lit.png", Some(png(400, 799)));
    assert_eq!(
        e(&other),
        "look `photo`, view `front@open`: the light `keypad`'s `lit` is 400 x 799 pixels and the view's picture \
         400 x 800: it lies over it, pixel for pixel"
    );
    assert_eq!(other.check().errors.len(), 1);
    assert!(
        e(&folder_with("every-field/photo-front-lit.png", None))
            .contains("the picture photo-front-lit.png is not in the package")
    );
    // an original not in the package gives its identity
    let mut f = Folder::from_files(every_folder()).unwrap().0;
    let Kind::Picture { views, .. } = &mut f.package.looks[0].kind else {
        panic!()
    };
    views[0].picture.original.as_mut().unwrap().sha256 = None;
    assert!(
        e(&f).contains("the original photo-front-original.png is not in the package: it gives its `sha256` and `size`")
    );
}

#[test]
fn an_original_in_the_folder_is_held_to_its_identity() {
    let mut files = every_folder();
    files.push(("every-field/photo-front-original.png".into(), png(800, 1600)));
    let f = Folder::from_files(files.clone()).unwrap().0;
    let words = errors(&f.check());
    assert!(
        words.contains("photo-front-original.png's SHA-256 is"),
        "the fixture's made-up hash: {words}"
    );
    files.pop();
    files.push(("every-field/photo-front-original.png".into(), png(800, 1500)));
    let words = errors(&Folder::from_files(files).unwrap().0.check());
    assert!(
        words.contains("is 800 x 1500 pixels, not the 800 x 1600 its manifest says"), // not-a-model-name: a size
        "{words}"
    );
    // the originals kept elsewhere put beside the files, held to their identity
    let f = Folder::from_files(every_folder()).unwrap().0;
    let (with, r) = f.with_originals(|_| Some(png(800, 1600)));
    assert!(
        !r.is_ok() && !with.files.contains_key("photo-front-original.png"),
        "its hash is not the fixture's"
    );
    let (_, r) = f.with_originals(|_| None);
    assert_eq!(r.notes, ["the original photo-front-original.png is not at hand"]);
}

#[test]
fn an_svg_picture_goes_to_the_profile() {
    let text = EVERY_FIELD
        .replace("photo-back.webp", "photo-back.svg")
        .replace("photo-front.webp", "photo-front.png");
    let files = vec![
        ("skin.json".into(), text.into_bytes()),
        ("photo-front.png".into(), png(400, 800)),
        (
            "photo-back.svg".into(),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 800\"/>".to_vec(),
        ),
        ("phone.glb".into(), b"glTF".to_vec()),
    ];
    let f = Folder::from_files(files).unwrap().0;
    assert!(f.package.looks[0].views()[1].picture.is_svg());
    let words = errors(&f.check());
    assert!(words.contains("the picture photo-back.svg "), "{words}");
}

#[test]
fn a_folder_is_zipped_and_read_back() {
    let f = Folder::from_files(every_folder()).unwrap().0;
    let (back, notes) = Folder::from_zip(&f.to_zip().unwrap()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        (&back.package, &back.files, back.dir.as_deref()),
        (&f.package, &f.files, None)
    );
    assert_eq!(Folder::from_zip(&f.to_stored_zip().unwrap()).unwrap().0.files, f.files);
    // an original in the folder travels without it
    let mut files = every_folder();
    files.push(("every-field/photo-front-original.png".into(), png(800, 1600)));
    let f = Folder::from_files(files).unwrap().0;
    assert!(f.files.contains_key("photo-front-original.png"));
    let travels = Folder::from_zip(&f.to_zip_without_originals().unwrap()).unwrap().0;
    assert!(!travels.files.contains_key("photo-front-original.png"));
    assert_eq!(
        f.shipped().iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        [
            "skin.json",
            "phone.glb",
            "photo-back.png",
            "photo-front-lit.png",
            "photo-front.png"
        ]
    );
    // a canonical folder of a package and its files
    let made = Folder::new(f.package.clone(), f.files.clone());
    assert_eq!(made.text, f.package.to_json());
}

#[test]
fn a_folder_of_an_older_ngfxe_is_refused_in_words() {
    let toml = vec![("skin.toml".to_owned(), b"schema = \"ngfxe.skin/1\"".to_vec())];
    assert_eq!(
        Folder::from_files(toml).unwrap_err(),
        "made for an older ngfxe (`ngfxe.skin/1`). This version reads `ngfxe.skin/5` only."
    );
    let four = vec![(
        "skin.json".to_owned(),
        SMALL.replace("ngfxe.skin/5", "ngfxe.skin/4").into_bytes(),
    )];
    assert!(
        Folder::from_files(four)
            .unwrap_err()
            .starts_with("made for an older ngfxe (`ngfxe.skin/4`)")
    );
    assert!(Folder::from_files(vec![]).unwrap_err().starts_with("no skin.json"));
}

#[test]
fn an_export_tells_a_press_picture_by_its_bytes() {
    let f = Folder::from_files(every_folder()).unwrap().0;
    let back = f.sha256("photo-back.png").unwrap();
    let r = f.check_to_export(std::slice::from_ref(&back));
    assert!(r.is_ok(), "{}", errors(&r));
    let words = errors(&f.check_to_export(&[]));
    assert!(
        words.contains("the picture `photo-back.png` has terms and no licence: a press picture is exported only"),
        "{words}"
    );
    assert!(f.check_to_ship().is_ok(), "{}", errors(&f.check_to_ship()));
}
