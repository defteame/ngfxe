// SPDX-License-Identifier: MPL-2.0

//! The key map a core keeps ([`Keys`]): the text last read, the map in use and the bindings a page is told, one
//! implementation for both hosts (each reads and writes its own `keymap.ini`, posts what [`Keys`] answers and hands a
//! new map to its running phone).
//!
//! A text is read as the web reads it (`ngfxe_app_model::keymap::parse`), against the running phone's keys when one
//! runs and among the key vocabulary ([`vocabulary`]: every key of every registered board) with the names the built-in
//! map has besides (keys of phones this build leaves out), so a line for a key this phone lacks but another has is left
//! out, never an error (one key map serves phones with different key sets; a name no phone uses stays an error), and
//! with a note only where the line is the person's own, not the built-in map's. A text with an error is not used: the
//! previous map stays, and the bindings carry the errors.

use ngfxe_app_model::keymap::{self, KeyMap, PhoneKeys, Targets};
use ngfxe_app_proto::protocol::KeyBindings;
use ngfxe_catalogue::CATALOGUE;

/// The key vocabulary: every name a registered board's keypad calls a key, or what its phone does with several, each
/// once, in the catalogue's order.
#[must_use]
pub fn vocabulary() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for b in CATALOGUE.boards() {
        let Some(pad) = ngfxe_catalogue::face::keypad(b) else {
            continue;
        };
        for name in pad
            .keys
            .iter()
            .map(|k| k.name)
            .chain(pad.strokes.iter().map(|s| s.name))
        {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// What a text read made ([`Keys::read`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    /// The bindings a page is told: the new map's, or the map's in use with the text's errors.
    pub bindings: KeyBindings,
    /// The new map, when the text had no error: a running phone takes it.
    pub map: Option<KeyMap>,
}

/// The key map a core keeps.
#[derive(Clone, Debug)]
pub struct Keys {
    macos: bool,
    map: KeyMap,
    bindings: KeyBindings,
    text: Option<String>,
}

impl Default for Keys {
    fn default() -> Self {
        Keys::new()
    }
}

impl Keys {
    /// No text read yet: no map of its own, the web's built-in bindings.
    #[must_use]
    pub fn new() -> Keys {
        Keys {
            macos: false,
            map: KeyMap::default(),
            bindings: KeyBindings::web_default(false),
            text: None,
        }
    }

    /// The page runs on macOS (a shortcut's Ctrl is the Command key): what `hello` says.
    pub fn set_macos(&mut self, macos: bool) {
        self.macos = macos;
    }

    /// The text last read, else the web's built-in map's: what a phone's opening reads again against its keys.
    #[must_use]
    pub fn text(&self) -> String {
        self.text.clone().unwrap_or_else(keymap::web_default_text)
    }

    /// The map a phone opens with: the one in use, else the built-in one.
    #[must_use]
    pub fn map(&self) -> KeyMap {
        if self.map.is_empty() {
            KeyMap::builtin()
        } else {
            self.map.clone()
        }
    }

    /// The phone's keys a text is judged against, among the vocabulary and the built-in map's names: the map is one for
    /// every phone ngfxe has, those of a family this build leaves out too.
    fn parse(&self, text: &str, phone: Option<&Targets>) -> keymap::Parsed {
        let Some(phone) = phone else {
            return keymap::parse(text, None, self.macos);
        };
        let built_in = KeyMap::builtin();
        let mut known: Vec<&str> = vocabulary();
        let lines = built_in.entries.iter().chain(&built_in.keyboard);
        known.extend(lines.map(|e| e.target.as_str()));
        let names: Vec<&str> = phone.phone.iter().map(String::as_str).collect();
        let strokes: Vec<(&str, &str)> = phone.strokes.iter().map(|(n, k)| (n.as_str(), k.as_str())).collect();
        let keys = PhoneKeys::among(&names, &known).that_does(&strokes);
        keymap::parse(text, Some(keys), self.macos)
    }

    /// Reads key-map text as the web reads it (against `phone`, the running phone's keys, when one runs) and uses it
    /// when it has no error; `place` says where the map comes from, for people. The text is kept either way; a text
    /// with errors at the start leaves the built-in map in use.
    pub fn read(&mut self, text: String, phone: Option<&Targets>, place: &str) -> Read {
        let parsed = self.parse(&text, phone);
        let in_use = if self.map.is_empty() {
            KeyBindings::web_default(self.macos)
        } else {
            self.bindings.clone()
        };
        let (bindings, ok) = KeyBindings::after(&parsed, &in_use, place);
        if ok {
            self.map = parsed.map.clone();
        } else if self.map.is_empty() {
            self.map = keymap::parse(&keymap::web_default_text(), None, self.macos).map;
        }
        self.bindings = bindings.clone();
        self.text = Some(text);
        Read {
            bindings,
            map: ok.then_some(parsed.map),
        }
    }

    /// What a text would make, neither kept nor used (an editor as its text changes): its bindings (against `phone`'s
    /// keys when one runs, as a write would be) with its errors and notes.
    #[must_use]
    pub fn check(&self, text: &str, phone: Option<&Targets>, place: &str) -> KeyBindings {
        let parsed = self.parse(text, phone);
        let mut b = KeyBindings::of(&parsed.map, &parsed.shortcuts, place);
        b.errors.clone_from(&parsed.errors);
        b.notes.clone_from(&parsed.notes);
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_model::keycode::{KeySpec, Mods};

    /// A phone with these keys.
    fn phone_of(names: &[&str]) -> Targets {
        Targets {
            phone: names.iter().map(|n| (*n).to_owned()).collect(),
            strokes: Vec::new(),
        }
    }

    /// A phone with every key of the vocabulary but `drop`.
    fn without(drop: &[&str]) -> Targets {
        let left: Vec<&str> = vocabulary().into_iter().filter(|k| !drop.contains(k)).collect();
        phone_of(&left)
    }

    /// Before any key-map text is read, a phone opens with the map the page is told: the web's built-in map (Escape,
    /// F11 and F12 left to the browser), never a map with keys the page does not bind.
    #[test]
    fn before_any_text_a_phone_opens_with_the_map_the_page_is_told() {
        let keys = Keys::new();
        let told = keymap::parse(&keymap::web_default_text(), None, false);
        assert!(told.is_ok(), "{:?}", told.errors);
        assert_eq!(keys.map(), told.map);
    }

    #[test]
    fn the_vocabulary_is_the_registered_boards_keys() {
        let v = vocabulary();
        for name in ["1", "lsk", "power", "charger", "simout"] {
            assert!(v.contains(&name), "{name}: {v:?}");
        }
        let mut sorted = v.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), v.len(), "each name once");
    }

    /// The built-in map untouched, as the editor checks it and as a phone's opening reads it, on every registered
    /// board's keys: nothing to say, neither an error nor a note, though most boards lack a key it binds (`select`; the
    /// 3220's the volume keys, the 6230's the plugs); those lines alone are left out, but where the board has the key
    /// that stands in for one (the 2300's Navi key and C for the soft and call keys), which the line presses. On one
    /// without number keys (the 7710) a letter's line counts with Alt, and those of what the menus have go.
    #[test]
    fn the_built_in_map_has_nothing_to_say_on_the_registered_boards() {
        let built_in = KeyMap::builtin();
        let mut lacking = 0;
        let in_the_menus = ["power", "charger", "headset", "hook", "usb", "simout"];
        for b in CATALOGUE.boards() {
            let pad = ngfxe_catalogue::face::keypad(b).expect("a keypad");
            let names: Vec<&str> = pad.keys.iter().map(|k| k.name).collect();
            let card = ngfxe_catalogue::card::board_card(b.id).expect("a card");
            let phone = crate::face::face_of(&card, None, "").targets();
            let mut keys = Keys::new();
            let checked = keys.check(&keymap::web_default_text(), Some(&phone), "the test");
            let r = keys.read(keymap::web_default_text(), Some(&phone), "the test");
            for said in [&checked, &r.bindings] {
                assert!(said.errors.is_empty(), "{}: {:?}", b.id, said.errors);
                assert!(said.notes.is_empty(), "{}: {:?}", b.id, said.notes);
            }
            let kept: Vec<_> = built_in
                .entries
                .iter()
                .filter_map(|e| {
                    let t = e.target.as_str();
                    if names.contains(&t) {
                        return Some((e.key, t));
                    }
                    keymap::STAND_INS
                        .iter()
                        .find(|(absent, other)| absent.eq_ignore_ascii_case(t) && names.contains(other))
                        .map(|&(_, other)| (e.key, other))
                })
                .filter_map(|(key, t)| {
                    if keymap::has_figures(&names) || !key.code.to_string().starts_with("Key") {
                        return Some((key, t));
                    }
                    (!in_the_menus.contains(&t)).then(|| (KeySpec::new(key.code, Mods::ALT), t))
                })
                .collect();
            let map = r.map.expect("the map is used");
            let read: Vec<_> = map.entries.iter().map(|e| (e.key, e.target.as_str())).collect();
            assert_eq!(read, kept, "{}", b.id);
            lacking += usize::from(kept.len() < built_in.len());
        }
        assert!(lacking > 0, "a board that lacks a key of the map");
    }

    /// A phone whose keys are not a superset of the built-in map's (no volume keys: a smaller matrix) reads a person's
    /// map with a note for each line of theirs it has no key for, and the map is used; a name no board has is still an
    /// error.
    #[test]
    fn a_line_for_a_key_the_phone_lacks_is_a_note_and_the_map_is_used() {
        let v = vocabulary();
        // the keys the built-in map binds that are in the vocabulary: take the last two it names away
        let built_in = KeyMap::builtin();
        let mut bound: Vec<&str> = Vec::new();
        for e in &built_in.entries {
            if v.contains(&e.target.as_str()) && !bound.contains(&e.target.as_str()) {
                bound.push(e.target.as_str());
            }
        }
        assert!(bound.len() >= 4, "{bound:?}");
        let gone = [bound[bound.len() - 1], bound[bound.len() - 2]];
        let phone = without(&gone);
        let mut keys = Keys::new();
        // the built-in map with a line of the person's own for each of the two
        let theirs = format!(
            "{}\n[keys]\nKeyN = {}\nKeyL = {}\n",
            keymap::web_default_text(),
            gone[0],
            gone[1]
        );
        let r = keys.read(theirs.clone(), Some(&phone), "the test");
        assert!(r.bindings.errors.is_empty(), "{:?}", r.bindings.errors);
        let notes = &r.bindings.notes;
        assert_eq!(notes.len(), gone.len(), "a note for each line of theirs: {notes:?}");
        for (n, key) in notes.iter().zip(gone) {
            assert!(n.contains(&format!("'{key}' is not a key of this phone")), "{n}");
        }
        let map = r.map.expect("the map is used");
        assert!(map.entries.iter().all(|e| !gone.contains(&e.target.as_str())));
        assert!(!map.is_empty());
        assert!(
            r.bindings.keys.iter().all(|k| !gone.contains(&k.target.as_str())),
            "the page is told no binding to a key the phone lacks"
        );
        // the check an editor asks for says the same
        let checked = keys.check(&theirs, Some(&phone), "the test");
        assert!(checked.errors.is_empty() && checked.notes == r.bindings.notes);
        // a name no board calls a key: an error, and the map before stays
        let bad = format!("{}\n[keys]\nKeyQ = warp\n", keymap::web_default_text());
        let r = keys.read(bad, Some(&phone), "the test");
        assert_eq!(r.bindings.errors.len(), 1, "{:?}", r.bindings.errors);
        assert!(r.bindings.errors[0].contains("'warp' is not a key of this phone"));
        assert!(r.map.is_none());
        assert_eq!(keys.map(), map, "the map before it stays in use");
    }

    /// A key of the built-in map that no registered board has (a phone's of a family the build leaves out) is no error
    /// in it: the map is used, and a person's own line for that key is left out with a note.
    #[test]
    fn a_built_in_line_for_a_key_no_registered_board_has_is_no_error() {
        let phone = phone_of(&["1", "lsk"]);
        let mut keys = Keys::new();
        let own = KeyMap::builtin();
        let theirs = own
            .entries
            .iter()
            .find(|e| e.target == "menu")
            .expect("the Menu key's line");
        assert_eq!(theirs.key.to_string(), "KeyM");
        let text = format!("{}\n[keys]\nKeyN = menu\n", keymap::web_default_text());
        let r = keys.read(text, Some(&phone), "the test");
        assert!(r.bindings.errors.is_empty(), "{:?}", r.bindings.errors);
        assert_eq!(r.bindings.notes.len(), 1, "{:?}", r.bindings.notes);
        assert!(r.bindings.notes[0].contains("'menu' is not a key of this phone"));
        assert!(r.map.is_some());
    }

    #[test]
    fn a_text_with_errors_at_the_start_leaves_the_built_in_map() {
        let mut keys = Keys::new();
        let r = keys.read("[keys]\nnonsense\n".to_owned(), None, "the test");
        assert!(!r.bindings.errors.is_empty() && r.map.is_none());
        assert_eq!(keys.text(), "[keys]\nnonsense\n");
        assert!(!keys.map().is_empty());
    }
}
