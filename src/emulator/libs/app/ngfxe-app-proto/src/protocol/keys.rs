// SPDX-License-Identifier: MPL-2.0

//! The key bindings the core sends a page ([`KeyBindings`]) and the tap's verdict over them, which the page decides at
//! once in its own key listener ([`KeyVerdict`]). The rule is the page's (`@ngfxe/core`'s `keyboard`); the reference
//! model here (`tap`: `verdict`, `table_of`) writes and reads the cases the page's twin is held to and is built only
//! for the generator and tests (`cfg(test)`, feature `ts`).

use serde::{Deserialize, Serialize};

use super::command::PhoneCommand;
use ngfxe_app_model::keymap::{Entry, KeyMap, Parsed};
use ngfxe_app_model::shortcuts::Table;

/// A PC key the key map binds to a phone key, as [`KeyBindings`] lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeyChord {
    /// The key: `KeyboardEvent.code`.
    pub code: String,
    /// The modifiers with it: Shift 1, Ctrl 2, Alt 4, Meta 8.
    pub mods: u8,
    /// The phone key it presses (the board's name).
    pub target: String,
    /// As people read it (`Ctrl+S`, `5`, `NumpadMultiply`).
    pub text: String,
    /// A line of `[keys.keyboard]`: it goes before the others while a person reaches its phone key. Left out of the
    /// rest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub keyboard: bool,
    /// Such a line that a person wrote (the built-in map has not): it goes before the character the key types. Left
    /// out of the rest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub own: bool,
}

/// A window shortcut, as [`KeyBindings`] lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ShortcutChord {
    /// The key: `KeyboardEvent.code`.
    pub code: String,
    /// The modifiers with it (Shift 1, Ctrl 2, Alt 4, Meta 8); on macOS its Ctrl is the Command key.
    pub mods: u8,
    /// The command's name (`pause`, `zoom-in`: `ngfxe_app_model::shortcuts::ShortcutCmd::name`).
    pub command: String,
    /// What it does, for people.
    pub what: String,
    /// As people read the key (`Ctrl+S`, `Alt+Shift+P`).
    pub text: String,
}

/// The key map as the page needs it: which keys to keep from the browser and which are the window's shortcuts; the map
/// in use, with the errors and notes of the text last read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeyBindings {
    /// The PC keys that press a phone key (a key held with Shift alone gets its own line).
    pub keys: Vec<KeyChord>,
    /// The window's shortcuts on the web (`[shortcuts.web]` applied).
    pub shortcuts: Vec<ShortcutChord>,
    /// macOS: a shortcut's Ctrl is the Command key.
    pub macos: bool,
    /// Where the map comes from, for people.
    pub source: String,
    /// The errors of the text last read: a text with any is refused, and the map before it stays in use.
    pub errors: Vec<String>,
    /// Its notes (a Win32 key number read through a US layout …).
    pub notes: Vec<String>,
}

impl KeyBindings {
    /// The bindings of `map` with the shortcut table `shortcuts` (the errors and notes of the text read after).
    #[must_use]
    pub fn of(map: &KeyMap, shortcuts: &Table, source: &str) -> KeyBindings {
        let built_in = if map.keyboard.is_empty() {
            Vec::new()
        } else {
            KeyMap::builtin().keyboard
        };
        let same = |a: &Entry, b: &Entry| a.key == b.key && a.target == b.target;
        let chord = |keyboard: bool| {
            let built_in = &built_in;
            move |e: &Entry| KeyChord {
                code: e.key.code.to_string(),
                mods: e.key.mods.bits(),
                target: e.target.clone(),
                text: e.key.friendly(),
                keyboard,
                own: keyboard && !built_in.iter().any(|b| same(b, e)),
            }
        };
        KeyBindings {
            keys: (map.entries.iter().map(chord(false)))
                .chain(map.keyboard.iter().map(chord(true)))
                .collect(),
            shortcuts: shortcuts
                .entries()
                .iter()
                .map(|s| ShortcutChord {
                    code: s.key.code.to_string(),
                    mods: s.key.mods.bits(),
                    command: s.cmd.name().to_owned(),
                    what: s.cmd.what().to_owned(),
                    text: s.key.friendly(),
                })
                .collect(),
            macos: shortcuts.macos(),
            source: source.to_owned(),
            errors: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// The web's built-in map (`keymap::web_default_text`, parsed as the web reads it) on a host that is (or is not)
    /// macOS.
    #[must_use]
    pub fn web_default(macos: bool) -> KeyBindings {
        let w = ngfxe_app_model::keymap::parse(&ngfxe_app_model::keymap::web_default_text(), None, macos);
        KeyBindings::of(
            &w.map,
            &w.shortcuts,
            "the built-in key map (keymap.ini and its web sections)",
        )
    }

    /// What a text parsed as the web reads it makes of the bindings: its map when it has no error, else `in_use`
    /// kept; its errors and notes either way.
    #[must_use]
    pub fn after(parsed: &Parsed, in_use: &KeyBindings, source: &str) -> (KeyBindings, bool) {
        if parsed.is_ok() {
            let mut b = KeyBindings::of(&parsed.map, &parsed.shortcuts, source);
            b.notes.clone_from(&parsed.notes);
            (b, true)
        } else {
            let mut b = in_use.clone();
            b.errors.clone_from(&parsed.errors);
            b.notes.clone_from(&parsed.notes);
            (b, false)
        }
    }
}

/// The key tap's rule as a page applies it over [`KeyBindings`] (the twin of `@ngfxe/core`'s `keyboard`): what one key
/// edge does. `held` is updated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeyVerdict {
    /// Keep the key from the browser (`preventDefault()`): a shortcut, a key the map binds pressed while the phone has
    /// the keyboard, or the release of such a press (no other release).
    pub prevent: bool,
    /// The window shortcut it is, by name.
    pub shortcut: Option<String>,
    /// The phone commands it sends, in order.
    pub send: Vec<PhoneCommand>,
    /// The character the key types, where the phone's keyboard lacks it; the combining acute for an accent key that
    /// types nothing there. Omitted for every other key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lacks: Option<char>,
    /// The letter the phone types in its stead, for a letter of another alphabet: the one at its place. Omitted where
    /// it types nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub instead: Option<char>,
}

#[cfg(any(test, feature = "ts"))]
pub(super) mod tap;
