// SPDX-License-Identifier: MPL-2.0

//! The key map a core keeps ([`Keys`]): the text last read, the map in use and the bindings a page is told, one
//! implementation for both hosts (each reads and writes its own `keymap.ini`, posts what [`Keys`] answers and hands a
//! new map to its running phone).
//!
//! A text is read as the web reads it (`ngfxe_app_model::keymap::parse`), against the running phone's keys when one
//! runs and among the key vocabulary ([`vocabulary`]: every key of every registered board), so a line for a key this
//! phone lacks but another has is left out with a note, never an error (one key map serves phones with different key
//! sets; a name no board uses stays an error). A text with an error is not used: the previous map stays, and the
//! bindings carry the errors.

use ngfxe_app_model::keymap::{self, KeyMap, PhoneKeys};
use ngfxe_app_proto::protocol::KeyBindings;
use ngfxe_catalogue::CATALOGUE;

/// The key vocabulary: every name a registered board's keypad calls a key, each once, in the catalogue's order.
#[must_use]
pub fn vocabulary() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for b in CATALOGUE.boards() {
        let Some(pad) = ngfxe_catalogue::face::keypad(b) else {
            continue;
        };
        for k in pad.keys {
            if !out.contains(&k.name) {
                out.push(k.name);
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

    /// The phone's keys a text is judged against, among the vocabulary.
    fn parse(&self, text: &str, phone: Option<&[&str]>) -> keymap::Parsed {
        let known = vocabulary();
        keymap::parse(text, phone.map(|p| PhoneKeys::among(p, &known)), self.macos)
    }

    /// Reads key-map text as the web reads it (against `phone`, the running phone's keys, when one runs) and uses it
    /// when it has no error; `place` says where the map comes from, for people. The text is kept either way; a text
    /// with errors at the start leaves the built-in map in use.
    pub fn read(&mut self, text: String, phone: Option<&[&str]>, place: &str) -> Read {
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
    pub fn check(&self, text: &str, phone: Option<&[&str]>, place: &str) -> KeyBindings {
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

    /// A phone with every key of the vocabulary but `drop`.
    fn without(drop: &[&str]) -> Vec<&'static str> {
        vocabulary().into_iter().filter(|k| !drop.contains(k)).collect()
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

    /// The built-in map on a registered board's keys: no error, and a note for each line alone that binds a key the
    /// board lacks and another board has (most boards lack `select`, the 3220 the volume keys, the 6230 the plugs);
    /// every other line binds normally.
    #[test]
    fn the_built_in_map_reads_whole_on_the_registered_boards() {
        let built_in = KeyMap::builtin();
        for b in CATALOGUE.boards() {
            let pad = ngfxe_catalogue::face::keypad(b).expect("a keypad");
            let names: Vec<&str> = pad.keys.iter().map(|k| k.name).collect();
            let mut keys = Keys::new();
            let r = keys.read(keymap::web_default_text(), Some(&names), "the test");
            assert!(r.bindings.errors.is_empty(), "{}: {:?}", b.id, r.bindings.errors);
            // the keys the notes name, one note per line: a key can have two lines (the charger's `C`, and `F11`,
            // which the web's own section unbinds after), so each key once
            let mut noted: Vec<&str> = r
                .bindings
                .notes
                .iter()
                .map(|n| {
                    n.split_once(": '")
                        .and_then(|(_, rest)| rest.split_once("' is not a key of this phone"))
                        .map(|(key, _)| key)
                        .unwrap_or_else(|| panic!("{}: {n}", b.id))
                })
                .collect();
            noted.sort_unstable();
            noted.dedup();
            let mut lacking: Vec<&str> = built_in
                .entries
                .iter()
                .map(|e| e.target.as_str())
                .filter(|t| !names.contains(t))
                .collect();
            lacking.sort_unstable();
            lacking.dedup();
            assert_eq!(noted, lacking, "{}: {:?}", b.id, r.bindings.notes);
            let map = r.map.expect("the map is used");
            assert!(
                map.entries.iter().all(|e| names.contains(&e.target.as_str())),
                "{}",
                b.id
            );
        }
    }

    /// A phone whose keys are not a superset of the built-in map's (no volume keys: a smaller matrix) reads the
    /// built-in map with a note per line it lacks, and the map is used; a name no board has is still an error.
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
        let r = keys.read(keymap::web_default_text(), Some(&phone), "the test");
        assert!(r.bindings.errors.is_empty(), "{:?}", r.bindings.errors);
        let lines = built_in
            .entries
            .iter()
            .filter(|e| gone.contains(&e.target.as_str()))
            .count();
        assert_eq!(r.bindings.notes.len(), lines, "a note a line: {:?}", r.bindings.notes);
        assert!(
            r.bindings
                .notes
                .iter()
                .all(|n| n.contains("is not a key of this phone"))
        );
        let map = r.map.expect("the map is used");
        assert!(map.entries.iter().all(|e| !gone.contains(&e.target.as_str())));
        assert!(!map.is_empty());
        assert!(
            r.bindings.keys.iter().all(|k| !gone.contains(&k.target.as_str())),
            "the page is told no binding to a key the phone lacks"
        );
        // the check an editor asks for says the same
        let checked = keys.check(&keymap::web_default_text(), Some(&phone), "the test");
        assert!(checked.errors.is_empty() && checked.notes.len() == lines);
        // a name no board calls a key: an error, and the map before stays
        let bad = format!("{}\n[keys]\nKeyQ = warp\n", keymap::web_default_text());
        let r = keys.read(bad, Some(&phone), "the test");
        assert_eq!(r.bindings.errors.len(), 1, "{:?}", r.bindings.errors);
        assert!(r.bindings.errors[0].contains("'warp' is not a key of this phone"));
        assert!(r.map.is_none());
        assert_eq!(keys.map(), map, "the map before it stays in use");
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
