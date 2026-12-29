// SPDX-License-Identifier: MPL-2.0

//! PC keys as the key map names them: the W3C UI Events `code` values ([`Code`], `keyboard-types`), which the page
//! reads from `KeyboardEvent.code` in the browser and the desktop's web view alike, with older names accepted as
//! aliases (`A`, `5`, `Up`, `Equals`, `LeftBracket`, `Esc`, `PgDn` …) and a Win32 virtual-key number (`0x41`)
//! translated through a fixed US-layout table, with a note.
//!
//! Names compare without regard to ASCII case. A key is written back under its W3C name, so a map read with older names
//! and written again reads the same.
//!
//! Two W3C values are refused as keys: `Fn` and `FnLock` are handled inside the keyboard and never reach the host (UI
//! Events KeyboardEvent code values §3.1.4), and `Unidentified` names no key. The legacy values are left out, so a key
//! has one name: `Hyper`, `Super`, `Turbo`, `OSLeft` and `OSRight` (replaced by `MetaLeft` and `MetaRight`),
//! `LaunchMediaPlayer` (`MediaSelect`), `VolumeDown`, `VolumeMute` and `VolumeUp` (`AudioVolume…`).

use core::fmt;
use core::str::FromStr as _;

pub use keyboard_types::Code;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The modifiers' prefixes in a key's spelling, in order: Ctrl, Alt, Shift (`Ctrl+Alt+Shift+`), then a Mac's two, for
/// the key map and people alike.
const MOD_PREFIXES: [(Mods, &str); 5] = [
    (Mods::CTRL, "Ctrl+"),
    (Mods::ALT, "Alt+"),
    (Mods::SHIFT, "Shift+"),
    (Mods::OPTION, "Option+"),
    (Mods::META, "Command+"),
];

/// The modifiers held with a key: Shift, Ctrl and Alt, plus Meta (the Windows or Command key) and a Mac's Option, which
/// a key map's lines name for a Mac alone. There Alt in a line is Control and Option together ([`Mods::on_mac`]).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Mods(u8);

impl Mods {
    /// None held.
    pub const NONE: Mods = Mods(0);
    /// Shift.
    pub const SHIFT: Mods = Mods(1);
    /// The Control key.
    pub const CTRL: Mods = Mods(2);
    /// Alt.
    pub const ALT: Mods = Mods(4);
    /// Meta: the Windows key, the Command key on a Mac.
    pub const META: Mods = Mods(8);
    /// A Mac's Option key without its Control key, in a key map's line.
    pub const OPTION: Mods = Mods(16);

    /// The set of these bits ([`Mods::bits`]'s; any other bit is dropped): how the web core's protocol carries it.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Mods {
        Mods(bits & 0x1F)
    }

    /// What the keys held on a Mac are in a key map's line: Control with Option is Alt, since Option alone makes the
    /// layout's signs, and Option alone is Option.
    #[must_use]
    pub const fn on_mac(self) -> Mods {
        if !self.contains(Mods::ALT) {
            self
        } else if self.contains(Mods::CTRL) {
            self.without(Mods::CTRL)
        } else {
            self.without(Mods::ALT).with(Mods::OPTION)
        }
    }

    /// Whether a line with them is for a Mac alone.
    #[must_use]
    pub const fn for_mac(self) -> bool {
        self.contains(Mods::META) || self.contains(Mods::OPTION)
    }

    /// The bits.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether every modifier of `other` is held.
    #[must_use]
    pub const fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0
    }

    /// Nothing held.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Both sets.
    #[must_use]
    pub const fn with(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }

    /// This set without `other`.
    #[must_use]
    pub const fn without(self, other: Mods) -> Mods {
        Mods(self.0 & !other.0)
    }
}

impl core::ops::BitOr for Mods {
    type Output = Mods;

    fn bitor(self, rhs: Mods) -> Mods {
        self.with(rhs)
    }
}

/// A PC key with the modifiers held with it: the left side of a key-map line, a window shortcut.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeySpec {
    /// The key.
    pub code: Code,
    /// The modifiers.
    pub mods: Mods,
}

impl KeySpec {
    /// `code` with `mods`.
    #[must_use]
    pub const fn new(code: Code, mods: Mods) -> KeySpec {
        KeySpec { code, mods }
    }
}

impl Serialize for KeySpec {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (self.code.to_string(), self.mods).serialize(s)
    }
}

impl<'de> Deserialize<'de> for KeySpec {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<KeySpec, D::Error> {
        let (name, mods) = <(String, Mods)>::deserialize(d)?;
        Ok(KeySpec::new(Code::from_str(&name).unwrap_or(Code::Unidentified), mods))
    }
}

impl fmt::Display for KeySpec {
    /// The key map's spelling: the modifiers in the order Ctrl, Alt, Shift (then a Mac's), then the key's W3C name
    /// (`Ctrl+Alt+Shift+KeyA`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (m, s) in MOD_PREFIXES {
            if self.mods.contains(m) {
                f.write_str(s)?;
            }
        }
        write!(f, "{}", self.code)
    }
}

/// Every W3C `code` value a key-map line may name, in `keyboard-types`' order (module docs for the ones left out).
pub const W3C_NAMES: &[&str] = &[
    "Backquote",
    "Backslash",
    "BracketLeft",
    "BracketRight",
    "Comma",
    "Digit0",
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "Equal",
    "IntlBackslash",
    "IntlRo",
    "IntlYen",
    "KeyA",
    "KeyB",
    "KeyC",
    "KeyD",
    "KeyE",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyI",
    "KeyJ",
    "KeyK",
    "KeyL",
    "KeyM",
    "KeyN",
    "KeyO",
    "KeyP",
    "KeyQ",
    "KeyR",
    "KeyS",
    "KeyT",
    "KeyU",
    "KeyV",
    "KeyW",
    "KeyX",
    "KeyY",
    "KeyZ",
    "Minus",
    "Period",
    "Quote",
    "Semicolon",
    "Slash",
    "AltLeft",
    "AltRight",
    "Backspace",
    "CapsLock",
    "ContextMenu",
    "ControlLeft",
    "ControlRight",
    "Enter",
    "MetaLeft",
    "MetaRight",
    "ShiftLeft",
    "ShiftRight",
    "Space",
    "Tab",
    "Convert",
    "KanaMode",
    "Lang1",
    "Lang2",
    "Lang3",
    "Lang4",
    "Lang5",
    "NonConvert",
    "Delete",
    "End",
    "Help",
    "Home",
    "Insert",
    "PageDown",
    "PageUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "NumLock",
    "Numpad0",
    "Numpad1",
    "Numpad2",
    "Numpad3",
    "Numpad4",
    "Numpad5",
    "Numpad6",
    "Numpad7",
    "Numpad8",
    "Numpad9",
    "NumpadAdd",
    "NumpadBackspace",
    "NumpadClear",
    "NumpadClearEntry",
    "NumpadComma",
    "NumpadDecimal",
    "NumpadDivide",
    "NumpadEnter",
    "NumpadEqual",
    "NumpadHash",
    "NumpadMemoryAdd",
    "NumpadMemoryClear",
    "NumpadMemoryRecall",
    "NumpadMemoryStore",
    "NumpadMemorySubtract",
    "NumpadMultiply",
    "NumpadParenLeft",
    "NumpadParenRight",
    "NumpadStar",
    "NumpadSubtract",
    "Escape",
    "PrintScreen",
    "ScrollLock",
    "Pause",
    "BrowserBack",
    "BrowserFavorites",
    "BrowserForward",
    "BrowserHome",
    "BrowserRefresh",
    "BrowserSearch",
    "BrowserStop",
    "Eject",
    "LaunchApp1",
    "LaunchApp2",
    "LaunchMail",
    "MediaPlayPause",
    "MediaSelect",
    "MediaStop",
    "MediaTrackNext",
    "MediaTrackPrevious",
    "Power",
    "Sleep",
    "AudioVolumeDown",
    "AudioVolumeMute",
    "AudioVolumeUp",
    "WakeUp",
    "Abort",
    "Resume",
    "Suspend",
    "Again",
    "Copy",
    "Cut",
    "Find",
    "Open",
    "Paste",
    "Props",
    "Select",
    "Undo",
    "Hiragana",
    "Katakana",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
    "F25",
    "F26",
    "F27",
    "F28",
    "F29",
    "F30",
    "F31",
    "F32",
    "F33",
    "F34",
    "F35",
    "BrightnessDown",
    "BrightnessUp",
    "DisplayToggleIntExt",
    "KeyboardLayoutSelect",
    "LaunchAssistant",
    "LaunchControlPanel",
    "LaunchScreenSaver",
    "MailForward",
    "MailReply",
    "MailSend",
    "MediaFastForward",
    "MediaPause",
    "MediaPlay",
    "MediaRecord",
    "MediaRewind",
    "MicrophoneMuteToggle",
    "PrivacyScreenToggle",
    "KeyboardBacklightToggle",
    "SelectTask",
    "ShowAllWindows",
    "ZoomToggle",
];

/// The older names (digits, letters, arrows …) that differ from the W3C name of the same key: the name, then the W3C
/// value. An older name equal to the W3C value (`Enter`, `F1`, `Numpad5`, `PageUp` …) needs no line. These are what a
/// person reads in the menus and help ([`friendly_name`]).
pub const FRIENDLY_NAMES: &[(&str, &str)] = &[
    ("0", "Digit0"),
    ("1", "Digit1"),
    ("2", "Digit2"),
    ("3", "Digit3"),
    ("4", "Digit4"),
    ("5", "Digit5"),
    ("6", "Digit6"),
    ("7", "Digit7"),
    ("8", "Digit8"),
    ("9", "Digit9"),
    ("A", "KeyA"),
    ("B", "KeyB"),
    ("C", "KeyC"),
    ("D", "KeyD"),
    ("E", "KeyE"),
    ("F", "KeyF"),
    ("G", "KeyG"),
    ("H", "KeyH"),
    ("I", "KeyI"),
    ("J", "KeyJ"),
    ("K", "KeyK"),
    ("L", "KeyL"),
    ("M", "KeyM"),
    ("N", "KeyN"),
    ("O", "KeyO"),
    ("P", "KeyP"),
    ("Q", "KeyQ"),
    ("R", "KeyR"),
    ("S", "KeyS"),
    ("T", "KeyT"),
    ("U", "KeyU"),
    ("V", "KeyV"),
    ("W", "KeyW"),
    ("X", "KeyX"),
    ("Y", "KeyY"),
    ("Z", "KeyZ"),
    ("Up", "ArrowUp"),
    ("Down", "ArrowDown"),
    ("Left", "ArrowLeft"),
    ("Right", "ArrowRight"),
    ("Equals", "Equal"),
    ("LeftBracket", "BracketLeft"),
    ("RightBracket", "BracketRight"),
];

/// Other spellings a person may write, never produced.
pub const FRIENDLY_ALIASES: &[(&str, &str)] = &[
    ("Esc", "Escape"),
    ("Return", "Enter"),
    ("PgUp", "PageUp"),
    ("PgDn", "PageDown"),
    ("Del", "Delete"),
    ("Ins", "Insert"),
    ("Back", "Backspace"),
    ("Plus", "Equal"),
];

/// Win32 virtual-key numbers as older maps wrote them (`0x30..0x39` the digits, `0x41..0x5A` the letters, `0x60..0x69`
/// the numeric keypad's digits, `0x70..0x87` F1..F24, the named keys; the OEM keys where a US layout has them; `0x10D`
/// for the numeric keypad's Enter, Win32's `VK_RETURN` with the extended flag): the number, then the W3C value.
const VK_NAMED: &[(u16, &str)] = &[
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x13, "Pause"),
    (0x1B, "Escape"),
    (0x20, "Space"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "ArrowLeft"),
    (0x26, "ArrowUp"),
    (0x27, "ArrowRight"),
    (0x28, "ArrowDown"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x6A, "NumpadMultiply"),
    (0x6B, "NumpadAdd"),
    (0x6D, "NumpadSubtract"),
    (0x6E, "NumpadDecimal"),
    (0x6F, "NumpadDivide"),
    (0x10D, "NumpadEnter"),
    (0xBA, "Semicolon"),
    (0xBB, "Equal"),
    (0xBC, "Comma"),
    (0xBD, "Minus"),
    (0xBE, "Period"),
    (0xBF, "Slash"),
    (0xC0, "Backquote"),
    (0xDB, "BracketLeft"),
    (0xDC, "Backslash"),
    (0xDD, "BracketRight"),
    (0xDE, "Quote"),
];

/// A W3C value's [`Code`] (exact spelling).
fn code(name: &str) -> Option<Code> {
    Code::from_str(name).ok().filter(|c| *c != Code::Unidentified)
}

/// The W3C value a Win32 virtual-key number means on a US layout (`VK_NAMED` and the ranges), or `None`.
#[must_use]
pub fn code_of_vk(vk: u16) -> Option<Code> {
    let name = match vk {
        0x30..=0x39 => format!("Digit{}", vk - 0x30),
        0x41..=0x5A => format!("Key{}", char::from(u8::try_from(vk).unwrap_or(b'A'))),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => String::from(VK_NAMED.iter().find(|(n, _)| *n == vk)?.1),
    };
    code(&name)
}

/// How a PC key's name was read.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NameKind {
    /// A W3C `code` value.
    W3c,
    /// One of the older names.
    Friendly,
    /// A Win32 virtual-key number, through the US layout (worth a note: a layout is assumed).
    Vk(u16),
}

/// The key a name means, without regard to ASCII case: a W3C value, an older name, or `0x..`, a Win32 virtual-key
/// number. `None` for anything else.
#[must_use]
pub fn code_named(name: &str) -> Option<(Code, NameKind)> {
    if name.is_empty() {
        return None;
    }
    if let Some(n) = W3C_NAMES.iter().find(|n| n.eq_ignore_ascii_case(name)) {
        return code(n).map(|c| (c, NameKind::W3c));
    }
    if let Some((_, w)) = FRIENDLY_NAMES
        .iter()
        .chain(FRIENDLY_ALIASES)
        .find(|(a, _)| a.eq_ignore_ascii_case(name))
    {
        return code(w).map(|c| (c, NameKind::Friendly));
    }
    let hex = name.strip_prefix("0x").or_else(|| name.strip_prefix("0X"))?;
    if hex.is_empty() || hex.len() > 4 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let vk = u16::from_str_radix(hex, 16).ok()?;
    code_of_vk(vk).map(|c| (c, NameKind::Vk(vk)))
}

/// The modifiers' names in a line, without regard to case.
const MOD_NAMES: [(&str, Mods); 6] = [
    ("Shift", Mods::SHIFT),
    ("Ctrl", Mods::CTRL),
    ("Control", Mods::CTRL),
    ("Alt", Mods::ALT),
    ("Option", Mods::OPTION),
    ("Command", Mods::META),
];

/// The modifier of a name ([`MOD_NAMES`]).
fn mod_named(name: &str) -> Option<Mods> {
    let named = MOD_NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
    named.map(|(_, m)| *m)
}

/// `Ctrl+Shift+F1` → the key and its modifiers: `+`-separated parts, each trimmed, the modifiers first and each at most
/// once, the key last. `None` on anything else. The [`NameKind`] says how the key's name was read.
#[must_use]
pub fn parse_spec(spec: &str) -> Option<(KeySpec, NameKind)> {
    let mut mods = Mods::NONE;
    let mut parts = spec.split('+').peekable();
    while let Some(part) = parts.next() {
        let part = part.trim_matches([' ', '\t']);
        if parts.peek().is_none() {
            let (code, kind) = code_named(part)?;
            return Some((KeySpec::new(code, mods), kind));
        }
        let m = mod_named(part)?;
        if mods.contains(m) {
            return None; // said twice
        }
        mods = mods.with(m);
    }
    None
}

/// The W3C name of a key.
#[must_use]
pub fn name_of(code: Code) -> String {
    code.to_string()
}

/// How a person reads a key: its older name where it has one of its own (`A`, `5`, `Up`, `Equals`), else the W3C value
/// (`F1`, `Numpad5`, `NumpadMultiply`).
#[must_use]
pub fn friendly_name(code: Code) -> String {
    let w = name_of(code);
    FRIENDLY_NAMES
        .iter()
        .find(|(_, x)| *x == w)
        .map_or(w, |(a, _)| (*a).to_owned())
}

impl KeySpec {
    /// How a person reads the key and its modifiers: the older names' spelling (`Ctrl+S`, `Ctrl+Equals`, `Alt+F4`),
    /// which the menus, the help and the hints show; a key map is written with [`fmt::Display`]'s W3C names.
    #[must_use]
    pub fn friendly(&self) -> String {
        let mut s = String::new();
        for (m, t) in MOD_PREFIXES {
            if self.mods.contains(m) {
                s.push_str(t);
            }
        }
        s.push_str(&friendly_name(self.code));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(s: &str) -> KeySpec {
        parse_spec(s).unwrap().0
    }

    /// Key specs in W3C names, numbers recorded and refusals; a key is written back under its W3C name (`KeyA` for
    /// `A`), and the function key past the set is `F36` because the W3C set runs to F35 (the older names stopped at
    /// F24).
    #[test]
    fn keyspecs_parse_and_format_both_ways() {
        let s = spec("Ctrl+Shift+F12");
        assert_eq!(s.code, Code::F12);
        assert_eq!(s.mods, Mods::CTRL | Mods::SHIFT);
        let s = spec(" control + esc ");
        assert_eq!((s.code, s.mods), (Code::Escape, Mods::CTRL));
        assert_eq!(spec("numpadenter").code, Code::NumpadEnter);
        assert_eq!(spec("PgDn").code, Code::PageDown);
        let mac = spec("command+Shift+option+left");
        assert_eq!(
            (mac.code, mac.mods),
            (Code::ArrowLeft, Mods::META | Mods::SHIFT | Mods::OPTION)
        );
        assert_eq!(mac.to_string(), "Shift+Option+Command+ArrowLeft");
        assert_eq!(spec("Command+C").friendly(), "Command+C");
        for bad in [
            "",
            "Ctrl+",
            "F36",
            "Fn",
            "Unidentified",
            "Shift+Shift+A",
            "Hyper+A",
            "OSLeft",
        ] {
            assert!(parse_spec(bad).is_none(), "{bad:?}");
        }
        assert_eq!(
            KeySpec::new(Code::KeyA, Mods::SHIFT | Mods::ALT | Mods::CTRL).to_string(),
            "Ctrl+Alt+Shift+KeyA"
        );
        // every W3C name the parser takes formats back to itself, and each is one key
        let mut seen = std::collections::BTreeSet::new();
        for n in W3C_NAMES {
            let (c, kind) = code_named(n).unwrap_or_else(|| panic!("{n}"));
            assert_eq!(kind, NameKind::W3c);
            assert_eq!(name_of(c), *n);
            assert!(seen.insert(c), "{n} twice");
            assert_eq!(code_named(&n.to_ascii_lowercase()).map(|x| x.0), Some(c));
        }
        // the older names are the keys their Win32 numbers name (through the US table)
        for (alias, w3c) in FRIENDLY_NAMES.iter().chain(FRIENDLY_ALIASES) {
            let (c, kind) = code_named(alias).unwrap();
            assert_eq!((name_of(c).as_str(), kind), (*w3c, NameKind::Friendly));
        }
        for (name, _) in FRIENDLY_NAMES {
            assert_eq!(friendly_name(code_named(name).unwrap().0), *name);
        }
        assert_eq!(friendly_name(Code::NumpadMultiply), "NumpadMultiply");
        assert_eq!(
            KeySpec::new(Code::KeyS, Mods::CTRL | Mods::SHIFT).friendly(),
            "Ctrl+Shift+S"
        );
        assert_eq!(code_named("A").unwrap().0, code_of_vk(0x41).unwrap());
        assert_eq!(code_named("Plus").unwrap().0, code_of_vk(0xBB).unwrap());
        assert_eq!(code_named("NumpadEnter").unwrap().0, code_of_vk(0x10D).unwrap());
    }

    #[test]
    fn a_win32_number_is_read_through_the_us_table() {
        assert_eq!(code_named("0x41"), Some((Code::KeyA, NameKind::Vk(0x41))));
        assert_eq!(code_named("0x6a"), Some((Code::NumpadMultiply, NameKind::Vk(0x6A))));
        assert_eq!(code_named("0X87"), Some((Code::F24, NameKind::Vk(0x87))));
        assert_eq!(code_named("0x10D"), Some((Code::NumpadEnter, NameKind::Vk(0x10D))));
        for bad in ["0x", "0xFFFFF", "0x07", "0xZZ", "65"] {
            assert!(code_named(bad).is_none(), "{bad}");
        }
        // every number the older maps named has a W3C key
        for vk in (0x30..=0x39).chain(0x41..=0x5A).chain(0x60..=0x69).chain(0x70..=0x87) {
            assert!(code_of_vk(vk).is_some(), "{vk:#x}");
        }
        for (vk, _) in VK_NAMED {
            assert!(code_of_vk(*vk).is_some(), "{vk:#x}");
        }
    }

    #[test]
    fn mods_are_bits() {
        let m = Mods::CTRL | Mods::SHIFT;
        assert!(m.contains(Mods::CTRL) && !m.contains(Mods::ALT));
        assert_eq!(m.without(Mods::CTRL), Mods::SHIFT);
        assert_eq!(m.bits(), 3);
        assert!(Mods::NONE.is_empty());
    }

    /// Option alone makes signs on a Mac, so a line's Alt is the two keys together there.
    #[test]
    fn a_macs_control_with_option_is_alt() {
        let (ctrl, alt, shift) = (Mods::CTRL, Mods::ALT, Mods::SHIFT);
        let on = |m: Mods| m.on_mac();
        assert_eq!([on(ctrl | alt), on(ctrl | alt | shift)], [alt, alt | shift]);
        assert_eq!([on(alt), on(alt | shift)], [Mods::OPTION, Mods::OPTION | shift]);
        assert_eq!(
            [Mods::NONE, ctrl, shift, Mods::META].map(on),
            [Mods::NONE, ctrl, shift, Mods::META]
        );
        assert_eq!(
            [Mods::OPTION, Mods::META, ctrl | alt].map(Mods::for_mac),
            [true, true, false]
        );
        assert_eq!(Mods::from_bits((Mods::OPTION | shift).bits()), Mods::OPTION | shift);
    }
}
