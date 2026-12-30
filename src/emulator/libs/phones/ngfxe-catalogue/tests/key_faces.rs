// SPDX-License-Identifier: MPL-2.0

//! `gen ts`, the key faces: the keys of every phone this repository holds, whatever the build's features and whether
//! its family is offered or being brought up, as the app's face gives them to a page
//! (`src/emulator/libs/app/ngfxe-core/src/generated/key-faces.json`). The page's tests draw each phone from it and find
//! every key once (`src/emulator/apps/ngfxe-app-ui/src/model/skin/keys.test.ts`), and `tests/tests/ui_keymap.rs` finds
//! a PC key for each. A new phone is in both by being in its family.
//!
//! A row is a phone, or a board of one whose keys or screen differ from the rows before it: its product's designator
//! and first name, then its keys' names, kinds, functions, titles, signs and places, how its navigation key moves, what its
//! keyboard types, its screen's size, and its positions where its board names any, spelled as the protocol's `Face`
//! spells them, which the protocol crate's test checks. `the_key_faces_are_current` runs with the crate's tests and
//! writes nothing; `write_the_key_faces`, ignored, writes the file. `cargo xtask gen ts [--check]` runs the pair with
//! the rest of `gen ts`.

use ngfxe_catalogue::Catalogue;
use ngfxe_catalogue::face::{FacePose, FaceStroke, FaceTyping, NavKey, board_face};
use ngfxe_desc::{Family, Hold};
use ngfxe_testkit::generated::Generator;
use serde_json::{Value, json};

/// Where the faces are written.
const FILE: &str = "src/emulator/libs/app/ngfxe-core/src/generated/key-faces.json";

/// Every family this repository holds, those a build leaves out by its features too: the file is the same whichever
/// features the test is built with.
const EVERY_FAMILY: [&Family; 4] = [
    &ngfxe_products_upp::FAMILY,
    &ngfxe_products_tiku::FAMILY,
    &ngfxe_products_wd2::FAMILY,
    &ngfxe_products_upp_omap1::FAMILY,
];

/// A position as the protocol's `FacePose` spells it: `unanswered` only where the software leaves a key unanswered.
fn pose(p: &FacePose) -> Value {
    let hold = match p.hold {
        Hold::Upright => "upright",
        Hold::Right => "right",
    };
    let mut v = json!({
        "id": p.id, "title": p.title, "sensed": p.sensed, "displays": p.displays, "keys": p.keys, "next": p.next,
        "hold": hold,
    });
    if !p.unanswered.is_empty() {
        v["unanswered"] = json!(p.unanswered);
    }
    v
}

/// What a keyboard types as the protocol's `Typing` spells it: a sign a key has not is left out, and so are a Ctrl and
/// program keys a keyboard has not.
fn typing(t: &FaceTyping) -> Value {
    let keys = t.keys.iter().map(|(key, signs)| {
        let mut v = json!({ "key": key, "alone": signs.alone });
        if let Some(sign) = signs.shift {
            v["shift"] = sign.to_string().into();
        }
        for (level, list) in [("third", signs.third), ("both", signs.both)] {
            if !list.is_empty() {
                v[level] = list.into();
            }
        }
        v
    });
    let mut v = json!({
        "shift": t.shift, "third": t.third, "third_apart_ms": t.third_apart_ms, "keys": keys.collect::<Vec<_>>(),
    });
    if let Some(key) = t.ctrl {
        v["ctrl"] = key.into();
    }
    if !t.programs.is_empty() {
        v["programs"] = json!(t.programs);
    }
    v
}

/// What a phone does with several of its keys, as its face in the app carries it: `held` left out where no key is
/// held, `times` where the key is pressed once and `lead_ms` where the phone needs no time between the two.
fn stroke(s: &FaceStroke) -> Value {
    let mut out = json!({ "name": s.name, "key": s.key });
    if !s.held.is_empty() {
        out["held"] = json!(s.held);
    }
    if s.times != 1 {
        out["times"] = json!(s.times);
    }
    if s.lead_ms != 0 {
        out["lead_ms"] = json!(s.lead_ms);
    }
    out
}

/// A phone's row, its fields in the file's order: `titles`, `marks` and `places` only where a key has one, `nav` only for a pad
/// or a stick, `typing` only for a keyboard, `strokes` only where the phone does something with several keys, `poses` only
/// for a board that names its positions.
fn rows() -> Vec<Vec<(&'static str, Value)>> {
    let catalogue = Catalogue {
        families: &EVERY_FAMILY,
    };
    let mut out: Vec<Vec<(&'static str, Value)>> = Vec::new();
    for p in EVERY_FAMILY.iter().flat_map(|f| f.products) {
        for b in p.boards {
            let f = board_face(&catalogue, b).unwrap_or_else(|why| panic!("{}: {why}", p.designator));
            let kinds: Vec<&str> = f.plugs.iter().map(|p| if *p { "plug" } else { "press" }).collect();
            let functions: Vec<Vec<&str>> = f
                .functions
                .iter()
                .map(|fs| fs.iter().map(|f| f.word()).collect())
                .collect();
            let mut row = vec![
                ("product", json!(p.designator)),
                ("title", json!(p.names.first())),
                ("names", json!(f.keys)),
                ("kinds", json!(kinds)),
                ("functions", json!(functions)),
            ];
            if f.titles.iter().any(Option::is_some) {
                row.push(("titles", json!(f.titles)));
            }
            if f.marks.iter().any(Option::is_some) {
                row.push(("marks", json!(f.marks)));
            }
            if f.places.iter().any(Option::is_some) {
                row.push(("places", json!(f.places)));
            }
            if f.nav != NavKey::Apart {
                row.push(("nav", json!(f.nav)));
            }
            if let Some(t) = &f.typing {
                row.push(("typing", typing(t)));
            }
            if !f.strokes.is_empty() {
                row.push(("strokes", f.strokes.iter().map(stroke).collect()));
            }
            row.extend([("lcd_w", json!(f.lcd[0])), ("lcd_h", json!(f.lcd[1]))]);
            if !f.poses.is_empty() {
                row.push(("poses", f.poses.iter().map(pose).collect()));
            }
            if !out.contains(&row) {
                out.push(row);
            }
        }
    }
    out
}

/// The file's text: a list, a phone's fields one a line.
fn text() -> String {
    let phones: Vec<String> = rows()
        .iter()
        .map(|row| {
            let fields: Vec<String> = row.iter().map(|(name, v)| format!("    \"{name}\": {v}")).collect();
            format!("  {{\n{}\n  }}", fields.join(",\n"))
        })
        .collect();
    format!("[\n{}\n]\n", phones.join(",\n"))
}

/// One run of the pair: the file held to what the catalogue makes.
fn run(mut g: Generator) {
    g.keep(FILE, &text(), "the catalogue makes");
    g.finish();
}

#[test]
fn the_key_faces_are_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/key-faces.json"]
fn write_the_key_faces() {
    run(Generator::write("ts"));
}

/// Every product of every family has a row, a phone being brought up like the others.
#[test]
fn every_phone_has_its_keys_in_the_file() {
    let all = rows();
    for p in EVERY_FAMILY.iter().flat_map(|f| f.products) {
        assert!(
            all.iter().any(|r| r[0].1 == p.designator),
            "{}: no row, for it has no board",
            p.designator
        );
    }
}
