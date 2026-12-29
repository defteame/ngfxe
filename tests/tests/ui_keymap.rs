// SPDX-License-Identifier: MPL-2.0

//! The key map (`ngfxe_app_model::keymap`), which the web app and the desktop app read through the core. Keys are named
//! by W3C `code` values by design; older names are aliases, and a map is written back in W3C names (`KeyA` where an
//! older map wrote `A`).

use ngfxe_app_model::keycode::{Code, KeySpec, Mods};
use ngfxe_app_model::keymap::{DEFAULT_TEXT, KeyMap, PhoneKeys, WEB_TEXT, parse, web_default_text};
use ngfxe_app_model::shortcuts::{SHORTCUTS, ShortcutCmd, Table};
use ngfxe_app_model::stroke::Stroke;
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::protocol::KeyChord;
use ngfxe_app_shell::face;

fn names(board_id: &str) -> Vec<&'static str> {
    face::catalogue_face(board_id).unwrap().keys
}

fn k(code: Code) -> KeySpec {
    KeySpec::new(code, Mods::NONE)
}

/// `keys` as a page's text has it: the built-in sections after it (`keymap-web.ini`: without its `[shortcuts.web]`,
/// Ctrl+T and Alt+F4 are the page's shortcuts, which a page never sees, and the text is refused).
fn in_page(keys: &str) -> String {
    format!("{keys}\n{WEB_TEXT}")
}

/// The built-in map is `ngfxe-app-model`'s `keymaps/keymap.ini`.
#[test]
fn the_builtin_map_is_the_shipped_file() {
    let shipped = std::fs::read_to_string(
        ngfxe_testkit::corpus::repo_root().join("src/emulator/libs/app/ngfxe-app-model/keymaps/keymap.ini"),
    )
    .unwrap();
    assert_eq!(
        DEFAULT_TEXT, shipped,
        "the built-in map is the app model's keymaps/keymap.ini, byte for byte"
    );
}

/// A phone's keys, as [`every_phone`] reads them.
struct Phone {
    product: String,
    names: Vec<String>,
    /// What it does with several of them.
    strokes: Vec<Stroke>,
    /// The keys a person presses or plugs in, by index: of a phone with positions a set for each, else all of them.
    reached: Vec<Vec<usize>>,
}

/// The keys of every phone ngfxe has, those of a family this build leaves out too: the file `cargo xtask gen ts` writes
/// for the page's tests (`ngfxe-catalogue`'s `tests/key_faces.rs`).
fn every_phone() -> Vec<Phone> {
    let text = ngfxe_testkit::golden::repo_file("src/emulator/libs/app/ngfxe-core/src/generated/key-faces.json");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&text.expect("the key faces")).expect("a list");
    let words = |v: &serde_json::Value| -> Vec<String> {
        let word = |v: &serde_json::Value| v.as_str().expect("a word").to_owned();
        v.as_array().expect("a list").iter().map(word).collect()
    };
    rows.iter()
        .map(|r| {
            let (names, kinds) = (words(&r["names"]), words(&r["kinds"]));
            let reached = match r.get("poses").and_then(|p| p.as_array()) {
                None => vec![(0..names.len()).collect()],
                // its plugs, whatever its position, and what a finger reaches in it
                Some(poses) => (poses.iter())
                    .map(|p| {
                        let keys: Vec<usize> = serde_json::from_value(p["keys"].clone()).expect("key numbers");
                        (0..names.len())
                            .filter(|k| kinds[*k] == "plug" || keys.contains(k))
                            .collect()
                    })
                    .collect(),
            };
            Phone {
                product: r["product"].as_str().expect("its product").to_owned(),
                names,
                strokes: r
                    .get("strokes")
                    .map_or_else(Vec::new, |s| serde_json::from_value(s.clone()).expect("strokes")),
                reached,
            }
        })
        .collect()
}

/// The built-in map reads clean on every phone, with nothing to say, and every key a person reaches on the phone has a
/// PC key that presses it, of a communicator closed and open: a key that a new phone brings needs its line in
/// `keymap.ini`. A keyboard's lines take the PC keys of the plugs, which the menu puts in and pulls out too; on a phone
/// without number keys the menu alone has them and the power key.
#[test]
fn every_key_of_every_phone_has_a_pc_key() {
    let phones = every_phone();
    assert!(phones.len() >= 13, "{} phones", phones.len());
    assert!(phones.iter().any(|p| p.reached.len() == 2), "a communicator");
    for Phone {
        product: phone,
        names,
        strokes,
        reached,
    } in &phones
    {
        let n: Vec<&str> = names.iter().map(String::as_str).collect();
        let face = Face {
            names: names.clone(),
            strokes: strokes.clone(),
            ..Face::default()
        };
        let b = ngfxe_app_shell::keys::Keys::new().check(&web_default_text(), Some(&face.targets()), "the test");
        assert!(
            b.errors.is_empty() && b.notes.is_empty(),
            "{phone}: {:?} {:?}",
            b.errors,
            b.notes
        );
        for keys in reached {
            let at = |target: &str| keys.iter().any(|&k| n[k] == target);
            // the PC keys the keyboard's lines take while a person reaches it
            let taken = |c: &KeyChord| {
                (b.keys.iter()).any(|k| k.keyboard && at(&k.target) && (&k.code, k.mods) == (&c.code, c.mods))
            };
            let figures = ngfxe_app_model::keymap::has_figures(&n);
            let plug = |name: &str| ["charger", "headset", "hook", "usb", "simout"].contains(&name);
            let in_the_menu = |name: &str| !figures && (plug(name) || name == "power");
            for name in keys.iter().map(|&k| n[k]) {
                let mut lines = b.keys.iter().filter(|k| k.target == name);
                assert!(
                    lines.any(|k| k.keyboard || !taken(k) || plug(name)) || in_the_menu(name),
                    "{phone}: no PC key presses '{name}': give it a line in keymaps/keymap.ini"
                );
            }
        }
    }
}

/// `keymap.ini` keeps every line of the hard-coded table it replaced; the web's map leaves Escape, F11 and F12 to the
/// browser (`keymap-web.ini`'s `[keys.web]`).
#[test]
fn the_default_keeps_the_old_table() {
    let m = parse(DEFAULT_TEXT, None, false).map;
    let old: [(Code, &str); 29] = [
        (Code::Digit0, "0"),
        (Code::Digit5, "5"),
        (Code::Digit9, "9"),
        (Code::Numpad0, "0"),
        (Code::Numpad5, "5"),
        (Code::Numpad9, "9"),
        (Code::ArrowUp, "up"),
        (Code::ArrowDown, "down"),
        (Code::ArrowLeft, "left"),
        (Code::ArrowRight, "right"),
        (Code::Enter, "lsk"),
        (Code::F1, "lsk"),
        (Code::Backspace, "rsk"),
        (Code::F2, "rsk"),
        (Code::F3, "send"),
        (Code::F4, "end"),
        (Code::Escape, "end"),
        (Code::NumpadMultiply, "*"),
        (Code::KeyS, "*"),
        (Code::NumpadDivide, "#"),
        (Code::KeyH, "#"),
        (Code::PageUp, "volup"),
        (Code::PageDown, "voldown"),
        (Code::KeyP, "power"),
        (Code::F12, "power"),
        (Code::KeyC, "charger"),
        (Code::F11, "charger"),
        (Code::KeyJ, "headset"),
        (Code::KeyK, "hook"),
    ];
    for (code, key) in old {
        assert_eq!(m.lookup(k(code)), Some(key), "{code}");
    }
    // and the lines beyond it: the SIM holder, the keypad's Enter, + and -, the keys some phones have
    assert_eq!(m.lookup(k(Code::KeyI)), Some("simout"));
    assert_eq!(m.lookup(k(Code::NumpadEnter)), Some("lsk"));
    assert_eq!(m.lookup(k(Code::NumpadAdd)), Some("send"));
    assert_eq!(m.lookup(k(Code::NumpadSubtract)), Some("end"));
    for (code, key) in [
        (Code::Space, "select"),
        (Code::KeyM, "menu"),
        (Code::KeyE, "edit"),
        (Code::Delete, "clear"),
        (Code::KeyT, "ptt"),
        (Code::KeyU, "usb"),
    ] {
        assert_eq!(m.lookup(k(code)), Some(key), "{code}");
    }
}

/// Lookups take exact modifiers first; Shift alone falls back to the key's own line, Ctrl or Alt never do.
#[test]
fn lookup_modifiers() {
    let p = parse(&in_page("[keys]\n5 = 5\nShift+F1 = rsk\nF1 = lsk\n"), None, false);
    assert!(p.is_ok());
    let m = p.map;
    assert_eq!(m.lookup(k(Code::F1)), Some("lsk"));
    assert_eq!(m.lookup(KeySpec::new(Code::F1, Mods::SHIFT)), Some("rsk"));
    // Shift alone, no Shift+ line: the key's own
    assert_eq!(m.lookup(KeySpec::new(Code::Digit5, Mods::SHIFT)), Some("5"));
    // Ctrl, Alt, or Shift with them: only an exact line
    assert_eq!(m.lookup(KeySpec::new(Code::Digit5, Mods::CTRL)), None);
    assert_eq!(m.lookup(KeySpec::new(Code::Digit5, Mods::ALT)), None);
    assert_eq!(m.lookup(KeySpec::new(Code::Digit5, Mods::CTRL | Mods::SHIFT)), None);
    assert_eq!(m.lookup(k(Code::KeyQ)), None);
}

/// Every error is found, counted and named by line, and a file with one is refused.
#[test]
fn errors_are_found_counted_and_named_by_line() {
    let n = names("rh20-0901");
    let bad = "; a comment\n\
               [keys]\n\
               F1 = lsk\n\
               Fn = lsk\n\
               F2 = select\n\
               F1 = rsk\n\
               Ctrl+S = 5\n\
               this line has no equals\n\
               Shift+Shift+A = 1\n\
               Hyper+A = 1\n\
               F3 =\n\
               [mouse]\n\
               F4 = end\n\
               [keys]\n\
               Pause = end\n\
               F5 = send ; a comment after\n";
    let p = parse(&in_page(bad), Some(PhoneKeys::of(&n)), false);
    assert!(!p.is_ok());
    assert_eq!(p.errors.len(), 9, "{:?}", p.errors);
    let text = p.errors.join("\n");
    for want in [
        "line 4: 'Fn' is not a PC key",
        "line 5: 'select' is not a key of this phone",
        "line 6: F1 is already mapped, on line 3",
        "line 7: Ctrl+S is the web page's own shortcut",
        "line 8: 'this line has no equals' is not a line",
        "line 9: 'Shift+Shift+A'",
        "line 10: 'Hyper+A'",
        "line 11:",
        "line 13: [mouse] is not a section",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    // the lines the reader took are in the map (Pause is no shortcut in a page: `keymap-web.ini` moves pause to
    // Alt+Shift+P and Ctrl+Space; Ctrl+S's line is read, then refused as the page's own shortcut); the file as a whole
    // is refused
    assert_eq!(p.map.len(), 4);
    assert_eq!(p.map.lookup(k(Code::F5)), Some("send"));
    assert_eq!(p.map.lookup(k(Code::Pause)), Some("end"));
    // a phone key's name is the board's spelling, whatever the case written
    let p = parse(&in_page("f6 = LSK\n"), Some(PhoneKeys::of(&n)), false);
    assert!(p.is_ok());
    assert_eq!(p.map.lookup(k(Code::F6)), Some("lsk"));
}

/// Format then parse gives the same map, in order, and format is then stable; modifiers survive, and older key names
/// are written back as W3C names.
#[test]
fn format_then_parse_is_the_same_map() {
    let a = KeyMap::builtin();
    let t1 = a.format();
    let p = parse(&in_page(&t1), None, false);
    assert!(p.is_ok());
    assert_eq!(p.map.len(), a.len());
    for (x, y) in a.entries.iter().zip(&p.map.entries) {
        assert_eq!(
            (x.key, &x.target),
            (y.key, &y.target),
            "format -> parse gives the same map, in order"
        );
    }
    assert_eq!(p.map.format(), t1);
    // modifiers survive the trip
    let p = parse(&in_page("Ctrl+Alt+Shift+F9 = 1\nAlt+Numpad3 = 3\n"), None, false);
    assert!(p.is_ok());
    assert_eq!(p.map.format(), "[keys]\nCtrl+Alt+Shift+F9 = 1\nAlt+Numpad3 = 3\n");
    // older names are read, and written back as W3C names
    let p = parse(&in_page("A = 1\nUp = up\nEquals = 2\nLeftBracket = 3\n"), None, false);
    assert_eq!(
        p.map.format(),
        "[keys]\nKeyA = 1\nArrowUp = up\nEqual = 2\nBracketLeft = 3\n"
    );
}

/// The window's shortcuts are each described, none twice, and the built-in map takes none of them.
#[test]
fn the_shortcuts() {
    assert!(SHORTCUTS.len() >= 15);
    let m = KeyMap::builtin();
    for (i, s) in SHORTCUTS.iter().enumerate() {
        assert!(!s.cmd.what().is_empty());
        for t in &SHORTCUTS[i + 1..] {
            assert_ne!(s.key, t.key);
        }
        assert!(m.lookup(s.key).is_none() || s.key.mods == Mods::SHIFT);
        // the built-in map takes none of them, even through Shift's fallback
        assert!(m.entries.iter().all(|e| e.key != s.key));
    }
    let native = Table::builtin(false);
    for c in ShortcutCmd::ALL {
        assert!(
            native
                .entries()
                .iter()
                .any(|s| s.cmd == c && !s.key.friendly().is_empty()),
            "{}",
            c.what()
        );
    }
    assert_eq!(
        native.takes(KeySpec::new(Code::KeyS, Mods::CTRL)),
        Some(ShortcutCmd::SnapSave)
    );
    assert_eq!(native.takes(k(Code::KeyS)), None);
}
