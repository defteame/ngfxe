// SPDX-License-Identifier: MPL-2.0

//! The PC keyboard as the phone's keypad, by a file the user edits: lines `PC KEY = PHONE KEY` under `[keys]`, a PC key
//! with its modifiers ([`crate::keycode`]) and the board's name for the phone key it presses (a keypad key, the power
//! key, or an accessory: `charger`, `headset`, `simout`, `hook`).
//!
//! The built-in map is `keymaps/keymap.ini` followed by `keymaps/keymap-web.ini` ([`DEFAULT_TEXT`], [`WEB_TEXT`]:
//! [`web_default_text`], byte for byte but the line ends): what the app writes as `keymap.ini` the first time and reads
//! after, and what a phone opens with before any text is read ([`KeyMap::builtin`]).
//!
//! Errors are collected, one line each (`line 12: …`), and a text with any is not used at all: the core keeps the map
//! it had and the page shows them. Notes are not errors: a Win32 virtual-key number is read through a US layout, with a
//! note; a line for a key this phone lacks but another phone has ([`PhoneKeys::known`]) is left out with a note, so one
//! map serves phones with different key sets (a name no phone uses stays an error).
//!
//! One reader ([`parse`]), the page's, on both hosts: `[keys]`, then two sections for pages, `[keys.web]` (lines over
//! `[keys]`: `PC KEY = PHONE KEY` binds, `PC KEY =` unbinds) and `[shortcuts.web]` (the app's shortcuts,
//! [`crate::shortcuts`], moved to other keys: `PC KEY = COMMAND`, [`crate::shortcuts::ShortcutCmd::name`]). The
//! built-in map ships both ([`WEB_TEXT`]: Escape, F11 and F12 unbound; Ctrl+T, L, H, R, K, Pause and Alt+F4 replaced).
//! A map is refused, with the reason, when it binds a key the browser keeps ([`BROWSER_KEYS`]: a page never sees
//! Ctrl+N, Ctrl+T or Ctrl+W; Escape leaves full screen …) or one of the page's own shortcuts, so a key never does two
//! things.

use crate::ini::{IniNext, IniReader};
use crate::keycode::{Code, KeySpec, Mods, NameKind, parse_spec};
use crate::shortcuts::{Shortcut, ShortcutCmd, Table};

/// The built-in map: `keymaps/keymap.ini`, as the tree ships it (its line ends are the checkout's).
pub const DEFAULT_TEXT: &str = include_str!("../keymaps/keymap.ini");

/// The web build's sections (`keymaps/keymap-web.ini`): `[keys.web]` and `[shortcuts.web]`.
pub const WEB_TEXT: &str = include_str!("../keymaps/keymap-web.ini");

/// The web's built-in map: [`DEFAULT_TEXT`], then [`WEB_TEXT`]; what the page writes as its `keymap.ini` the first
/// time.
#[must_use]
pub fn web_default_text() -> String {
    let mut t = DEFAULT_TEXT.replace("\r\n", "\n");
    if !t.ends_with('\n') {
        t.push('\n');
    }
    t.push('\n');
    t.push_str(&WEB_TEXT.replace("\r\n", "\n"));
    t
}

/// The keys a browser keeps from a page (the web refuses a map that binds one, with the reason): those Chrome never
/// hands a page (its tab and window keys), the window's Alt+F4, and the three the web's `[keys.web]` unbinds.
pub const BROWSER_KEYS: [(Code, Mods, &str); 13] = [
    (Code::Escape, Mods::NONE, "leaves full screen, which a page cannot stop"),
    (Code::Escape, Mods::SHIFT, "opens the browser's task manager"),
    (Code::F11, Mods::NONE, "is the browser's full screen"),
    (Code::F12, Mods::NONE, "opens the browser's developer tools"),
    (Code::KeyN, Mods::CTRL, "opens a new window: a page never sees it"),
    (Code::KeyT, Mods::CTRL, "opens a new tab: a page never sees it"),
    (Code::KeyW, Mods::CTRL, "closes the tab: a page never sees it"),
    (
        Code::KeyN,
        Mods::CTRL.with(Mods::SHIFT),
        "opens a private window: a page never sees it",
    ),
    (
        Code::KeyT,
        Mods::CTRL.with(Mods::SHIFT),
        "reopens a closed tab: a page never sees it",
    ),
    (
        Code::KeyW,
        Mods::CTRL.with(Mods::SHIFT),
        "closes the window: a page never sees it",
    ),
    (Code::Tab, Mods::CTRL, "goes to the next tab: a page never sees it"),
    (
        Code::Tab,
        Mods::CTRL.with(Mods::SHIFT),
        "goes to the previous tab: a page never sees it",
    ),
    (Code::F4, Mods::ALT, "closes the window: a page never sees it"),
];

/// Why the browser keeps a key from a page ([`BROWSER_KEYS`]), or `None`.
#[must_use]
pub fn browser_keeps(key: KeySpec) -> Option<&'static str> {
    BROWSER_KEYS
        .iter()
        .find(|(c, m, _)| *c == key.code && *m == key.mods)
        .map(|(_, _, why)| *why)
}

/// The cap on a map's lines.
pub const MAX_LINES: usize = 160;
/// The cap on a phone key's name, bytes: a name must be shorter than 16.
pub const TARGET_MAX: usize = 15;

/// One line of a map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The PC key and its modifiers.
    pub key: KeySpec,
    /// The phone key: the board's spelling of its name.
    pub target: String,
    /// Where it was read (1-based).
    pub line: u32,
}

/// A key map: its lines in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyMap {
    /// The lines.
    pub entries: Vec<Entry>,
}

/// The text's lines as read, before `[keys.web]` is laid over `[keys]` ([`parse`] does): the `[keys]` lines that were
/// right, every error and note of the lines themselves, and the two sections' lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Lines {
    /// `[keys]`'s lines that were right (the map holds them even when others were wrong).
    map: KeyMap,
    /// One line each, `line N: …`.
    errors: Vec<String>,
    /// One line each, `line N: …`: what was read in a way worth saying.
    notes: Vec<String>,
    /// `[keys.web]`'s lines that were right: a key, the phone key it presses (`None`: unbound), the line.
    web_keys: Vec<(KeySpec, Option<String>, u32)>,
    /// `[shortcuts.web]`'s lines that were right, in order.
    web_shortcuts: Vec<Shortcut>,
}

/// The phone keys a map's lines are judged against.
#[derive(Clone, Copy, Debug)]
pub struct PhoneKeys<'a> {
    /// The phone's keys, by its board's names.
    pub phone: &'a [&'a str],
    /// The key vocabulary: every name a phone ngfxe knows calls a key (the hosts give the registered boards' keys). A
    /// line naming one of these that `phone` lacks is left out with a note; a name in neither is an error.
    pub known: &'a [&'a str],
}

impl<'a> PhoneKeys<'a> {
    /// The phone's keys and nothing else known: a line naming any other key is an error.
    #[must_use]
    pub const fn of(phone: &'a [&'a str]) -> PhoneKeys<'a> {
        PhoneKeys { phone, known: &[] }
    }

    /// The phone's keys among `known`, the key vocabulary.
    #[must_use]
    pub const fn among(phone: &'a [&'a str], known: &'a [&'a str]) -> PhoneKeys<'a> {
        PhoneKeys { phone, known }
    }
}

/// What a line's value names.
enum Target {
    /// A key of the phone: its board's spelling of the name.
    Key(String),
    /// A key of another phone, which this one lacks: the line is left out, and this is its note.
    Absent(String),
}

/// The phone key a line's value names, checked against `targets`; `Err` with the line's error.
fn target_of(n: u32, value: &str, targets: Option<PhoneKeys<'_>>) -> Result<Target, String> {
    let target = match targets {
        Some(t) => match t.phone.iter().find(|name| name.eq_ignore_ascii_case(value)) {
            Some(name) => (*name).to_owned(),
            None if t.known.iter().any(|name| name.eq_ignore_ascii_case(value)) => {
                return Ok(Target::Absent(format!(
                    "line {n}: '{value}' is not a key of this phone: the line is left out"
                )));
            }
            None => {
                return Err(format!(
                    "line {n}: '{value}' is not a key of this phone (its keys: {})",
                    t.phone.join(" ")
                ));
            }
        },
        None => value.to_owned(),
    };
    if target.len() > TARGET_MAX {
        return Err(format!("line {n}: '{target}' is too long for a phone key's name"));
    }
    Ok(Target::Key(target))
}

/// The key of a line, or its error.
fn key_of(n: u32, key: &str) -> Result<(KeySpec, NameKind), String> {
    parse_spec(key).ok_or_else(|| {
        format!(
            "line {n}: '{key}' is not a PC key (a W3C key code such as KeyA, Digit5, Numpad5 or ArrowUp, or a name \
             listed at the top of the built-in keymap.ini; modifiers are Ctrl, Alt, Shift)"
        )
    })
}

/// A `[shortcuts.web]` line read into `p`.
fn web_shortcut(p: &mut Lines, n: u32, key: &str, value: &str) {
    let key = match key_of(n, key) {
        Ok((k, _)) => k,
        Err(e) => {
            p.errors.push(e);
            return;
        }
    };
    let Some(cmd) = ShortcutCmd::from_name(value) else {
        let names: Vec<&str> = ShortcutCmd::ALL.iter().map(|c| c.name()).collect();
        p.errors.push(format!(
            "line {n}: '{value}' is not one of the window's commands ({})",
            names.join(" ")
        ));
        return;
    };
    if let Some(first) = p.web_shortcuts.iter().find(|s| s.key == key) {
        p.errors.push(format!(
            "line {n}: {key} is already the web's shortcut for {}",
            first.cmd.name()
        ));
        return;
    }
    p.web_shortcuts.push(Shortcut { key, cmd });
}

/// The text's lines read ([`Lines`]).
fn read(text: &str, targets: Option<PhoneKeys<'_>>) -> Lines {
    let mut p = Lines::default();
    for next in IniReader::new(text) {
        let ln = match next {
            IniNext::Pair(ln) => ln,
            IniNext::Bad { line, text } => {
                p.errors.push(format!(
                    "line {line}: '{text}' is not a line of the form PC KEY = PHONE KEY"
                ));
                continue;
            }
        };
        let n = ln.line;
        // a value's own "; comment"
        let value = ln.value.split(';').next().unwrap_or("").trim_end_matches([' ', '\t']);
        if ln.section.eq_ignore_ascii_case("shortcuts.web") {
            web_shortcut(&mut p, n, &ln.key, value);
            continue;
        }
        let web_keys = ln.section.eq_ignore_ascii_case("keys.web");
        if !ln.section.is_empty() && !ln.section.eq_ignore_ascii_case("keys") && !web_keys {
            p.errors.push(format!(
                "line {n}: [{}] is not a section of a keymap (only [keys] is, and on the web [keys.web] and \
                 [shortcuts.web])",
                ln.section
            ));
            continue;
        }
        if ln.key.is_empty() || (value.is_empty() && !web_keys) {
            p.errors.push(format!(
                "line {n}: '{} = {value}' needs a PC key on the left and a phone key on the right",
                ln.key
            ));
            continue;
        }
        let (key, kind) = match key_of(n, &ln.key) {
            Ok(k) => k,
            Err(e) => {
                p.errors.push(e);
                continue;
            }
        };
        if web_keys {
            // checked against the page's own shortcuts and the browser's keys once the map is laid ([`parse`])
            let target = if value.is_empty() {
                None
            } else {
                match target_of(n, value, targets) {
                    Ok(Target::Key(t)) => Some(t),
                    Ok(Target::Absent(note)) => {
                        p.notes.push(note);
                        continue;
                    }
                    Err(e) => {
                        p.errors.push(e);
                        continue;
                    }
                }
            };
            if p.web_keys.iter().any(|(k, _, _)| *k == key) {
                p.errors.push(format!("line {n}: {key} is already in [keys.web]"));
                continue;
            }
            p.web_keys.push((key, target, n));
            continue;
        }
        let target = match target_of(n, value, targets) {
            Ok(Target::Key(t)) => t,
            Ok(Target::Absent(note)) => {
                p.notes.push(note);
                continue;
            }
            Err(e) => {
                p.errors.push(e);
                continue;
            }
        };
        if let Some(first) = p.map.entries.iter().find(|e| e.key == key) {
            p.errors
                .push(format!("line {n}: {key} is already mapped, on line {}", first.line));
            continue;
        }
        if p.map.entries.len() >= MAX_LINES {
            p.errors.push(format!("line {n}: more than {MAX_LINES} lines"));
            continue;
        }
        if let NameKind::Vk(vk) = kind {
            p.notes.push(format!(
                "line {n}: 0x{vk:02X} is a Win32 virtual-key number, read as {} (where a US layout has it)",
                crate::keycode::name_of(key.code)
            ));
        }
        p.map.entries.push(Entry { key, target, line: n });
    }
    p
}

/// What a parse found: the map with `[keys.web]` over `[keys]`, the shortcut table (the built-in one with
/// `[shortcuts.web]`'s moves), every error and note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// The map (the lines that were right).
    pub map: KeyMap,
    /// The shortcuts.
    pub shortcuts: Table,
    /// One line each, `line N: …`: a text with any is refused (the map before it is kept).
    pub errors: Vec<String>,
    /// One line each, `line N: …`.
    pub notes: Vec<String>,
}

impl Parsed {
    /// No errors: the map may be used.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Parses key-map text: `[keys]`, then `[keys.web]` over it, the shortcuts moved by `[shortcuts.web]`, on a host that
/// is (or is not) macOS. `targets` are the phone's keys (`None`: not checked): a line naming a key the phone lacks is
/// left out with a note where another phone has the key ([`PhoneKeys::known`]), an error where none does. Also errors:
/// a line that is not `KEY = VALUE`, a section other than the three, an unknown PC key or modifier, a PC key given
/// twice, more than [`MAX_LINES`] lines, and a bound key the browser keeps ([`browser_keeps`]) or one of the page's
/// shortcuts, each with its line and reason. A `; comment` may follow a value.
#[must_use]
pub fn parse(text: &str, targets: Option<PhoneKeys<'_>>, macos: bool) -> Parsed {
    // `[keys]` may take a built-in shortcut that `[shortcuts.web]` moved away (Ctrl+T): only the table laid is refused
    let p = read(text, targets);
    let table = Table::with(macos, &p.web_shortcuts);
    let mut map = p.map.clone();
    for (key, target, line) in &p.web_keys {
        map.entries.retain(|e| e.key != *key);
        if let Some(t) = target {
            map.entries.push(Entry {
                key: *key,
                target: t.clone(),
                line: *line,
            });
        }
    }
    let mut errors = p.errors;
    for e in &map.entries {
        if let Some(why) = browser_keeps(e.key) {
            errors.push(format!(
                "line {}: {} {why}: the web cannot use it (unbind it in [keys.web]: {} =)",
                e.line,
                e.key.friendly(),
                e.key
            ));
        } else if let Some(cmd) = table.takes(e.key) {
            errors.push(format!(
                "line {}: {} is the web page's own shortcut ({}); choose another key, or unbind it in [keys.web]",
                e.line,
                e.key.friendly(),
                cmd.what()
            ));
        }
    }
    for s in table.entries() {
        if let Some(why) = browser_keeps(s.key) {
            errors.push(format!(
                "[shortcuts.web]: {} {why}: it cannot be the web's shortcut for {}",
                s.key.friendly(),
                s.cmd.name()
            ));
        }
    }
    // in their lines' order, stable: an insertion sort (a handful of errors; a stable sort of strings cost 24 KB of the
    // web core's module)
    for i in 1..errors.len() {
        let mut j = i;
        while j > 0 && line_number(&errors[j - 1]) > line_number(&errors[j]) {
            errors.swap(j - 1, j);
            j -= 1;
        }
    }
    Parsed {
        map,
        shortcuts: table,
        errors,
        notes: p.notes,
    }
}

/// The line an error names (`line N: …`), for their order; 0 for none.
fn line_number(e: &str) -> u32 {
    e.strip_prefix("line ")
        .and_then(|r| r.split(':').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

impl KeyMap {
    /// The built-in map: the web's ([`web_default_text`], as the web reads it), the one the page is told before any
    /// key-map text is read; it cannot fail (tested).
    #[must_use]
    pub fn builtin() -> KeyMap {
        parse(&web_default_text(), None, false).map
    }

    /// The phone key a PC key presses: the line for exactly these modifiers, or with Shift alone held the key's own
    /// line. `None` when neither exists.
    #[must_use]
    pub fn lookup(&self, key: KeySpec) -> Option<&str> {
        if let Some(e) = self.entries.iter().find(|e| e.key == key) {
            return Some(&e.target);
        }
        if key.mods == Mods::SHIFT {
            let own = KeySpec::new(key.code, Mods::NONE);
            return self.entries.iter().find(|e| e.key == own).map(|e| e.target.as_str());
        }
        None
    }

    /// The map as a `[keys]` section, one line per entry, in order, in W3C names: text that parses back to the same
    /// map.
    #[must_use]
    pub fn format(&self) -> String {
        let mut out = String::from("[keys]\n");
        for e in &self.entries {
            out.push_str(&format!("{} = {}\n", e.key, e.target));
        }
        out
    }

    /// Lines in the map.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// No lines.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keycode::Code;

    /// `keys` as a page's text has it: the built-in sections after it (a text without `[shortcuts.web]` leaves Ctrl+T
    /// and Alt+F4 as the page's shortcuts, which a page never sees, and is refused).
    fn in_page(keys: &str) -> String {
        format!("{keys}\n{WEB_TEXT}")
    }

    #[test]
    fn the_builtin_text_is_the_shipped_file_but_the_line_ends() {
        // `keymaps/keymap.ini` with LF line ends: the SHA-256 of that text, pinned, so the map a new user gets
        // changes only on purpose
        let lf = DEFAULT_TEXT.replace("\r\n", "\n");
        let hex = ngfxe_digest::sha256_hex(lf.as_bytes());
        assert_eq!(hex, "3e9d1f6776d74da6b6d578d819c19ee25e00518c9a4e66c813a79a7775d2cee9");
        let p = parse(&web_default_text(), None, false);
        assert!(p.is_ok() && p.notes.is_empty(), "{:?}", p.errors);
        // the words a person reads at the top of their first keymap.ini: the app's, on both hosts, and where the text is
        for words in [DEFAULT_TEXT, WEB_TEXT] {
            assert!(
                !words.contains("native window") && !words.contains("data/keymaps"),
                "{words}"
            );
        }
        assert!(p.map.len() >= 40);
    }

    /// A line for a key this phone lacks and another phone has ([`PhoneKeys::known`]) is left out with a note, and the
    /// map is used; a name no phone calls a key is an error, as every absent key is with no vocabulary.
    #[test]
    fn a_key_another_phone_has_is_a_note_and_a_name_no_phone_has_an_error() {
        let phone = ["1", "lsk"];
        let known = ["1", "lsk", "volup"];
        let text = "[keys]\nDigit1 = 1\nPageUp = VolUp\nKeyQ = warp\n";
        let p = parse(&in_page(text), Some(PhoneKeys::among(&phone, &known)), false);
        assert_eq!(
            p.errors,
            ["line 4: 'warp' is not a key of this phone (its keys: 1 lsk)"]
        );
        assert_eq!(
            p.notes,
            ["line 3: 'VolUp' is not a key of this phone: the line is left out"]
        );
        assert_eq!(p.map.len(), 1);
        let ok = parse(
            &in_page("[keys]\nDigit1 = 1\nPageUp = volup\n"),
            Some(PhoneKeys::among(&phone, &known)),
            false,
        );
        assert!(ok.is_ok() && ok.notes.len() == 1 && ok.map.lookup(KeySpec::new(Code::PageUp, Mods::NONE)).is_none());
        // the web's sections read by the same rule: a `[keys.web]` line for an absent key is left out too
        let web = parse(
            &format!("[keys]\nDigit1 = 1\n{WEB_TEXT}\n[keys.web]\nPageUp = volup\n"),
            Some(PhoneKeys::among(&phone, &known)),
            false,
        );
        assert!(web.is_ok(), "{:?}", web.errors);
        assert!(web.notes.len() == 1 && web.notes[0].contains("'volup' is not a key of this phone"));
        assert_eq!(web.map.len(), 1);
        // with nothing else known, every key the phone lacks is an error
        let strict = parse(&in_page(text), Some(PhoneKeys::of(&phone)), false);
        assert_eq!(strict.errors.len(), 2, "{:?}", strict.errors);
        assert!(strict.notes.is_empty());
    }

    #[test]
    fn a_win32_number_is_noted_not_refused() {
        let p = parse(&in_page("[keys]\n0x41 = 5\n"), None, false);
        assert!(p.is_ok());
        assert_eq!(p.map.lookup(KeySpec::new(Code::KeyA, Mods::NONE)), Some("5"));
        assert_eq!(
            p.notes,
            vec!["line 2: 0x41 is a Win32 virtual-key number, read as KeyA (where a US layout has it)".to_owned()]
        );
    }

    #[test]
    fn the_web_reads_its_sections_and_refuses_the_browsers_keys() {
        use crate::shortcuts::ShortcutCmd;
        let web = web_default_text();
        // the sections' lines as read: three keys over `[keys]`, eight shortcuts moved
        let lines = read(&web, None);
        assert!(lines.errors.is_empty(), "{:?}", lines.errors);
        assert_eq!((lines.web_keys.len(), lines.web_shortcuts.len()), (3, 8));
        // laid: Escape, F11 and F12 unbound, the rest as `[keys]` has them, the shortcuts moved
        let w = parse(&web, None, false);
        assert!(w.is_ok(), "{:?}", w.errors);
        assert_eq!(w.map, KeyMap::builtin(), "the built-in map is the web's");
        let spec = |c, m| KeySpec::new(c, m);
        assert_eq!(w.map.lookup(spec(Code::Escape, Mods::NONE)), None);
        assert_eq!(w.map.lookup(spec(Code::F12, Mods::NONE)), None);
        assert_eq!(w.map.lookup(spec(Code::F4, Mods::NONE)), Some("end"));
        assert_eq!(w.map.lookup(spec(Code::NumpadMultiply, Mods::NONE)), Some("*"));
        assert_eq!(w.map.len(), lines.map.len() - 3);
        let alt_shift = Mods::ALT.with(Mods::SHIFT);
        assert_eq!(w.shortcuts.command(spec(Code::KeyT, alt_shift)), Some(ShortcutCmd::Sms));
        assert_eq!(w.shortcuts.command(spec(Code::KeyT, Mods::CTRL)), None);
        assert_eq!(w.shortcuts.command(spec(Code::Pause, Mods::NONE)), None);
        assert_eq!(
            w.shortcuts.command(spec(Code::Space, Mods::CTRL)),
            Some(ShortcutCmd::Pause)
        );
        assert_eq!(
            w.shortcuts.command(spec(Code::KeyS, Mods::CTRL)),
            Some(ShortcutCmd::SnapSave)
        );
        assert_eq!(w.shortcuts.command(spec(Code::F4, Mods::ALT)), None);
        // `keymap.ini` alone is refused: its Escape, F11 and F12, and the built-in shortcuts a page never sees (Ctrl+T,
        // Alt+F4), each named with why
        let refused = parse(DEFAULT_TEXT, None, false);
        assert_eq!(refused.errors.len(), 5, "{:?}", refused.errors);
        assert!(
            refused
                .errors
                .iter()
                .any(|e| e.contains("F12 opens the browser's developer tools"))
        );
        assert!(refused.errors.iter().any(|e| e.contains("Ctrl+T opens a new tab")));
        assert_eq!(refused.errors.iter().filter(|e| e.starts_with("line ")).count(), 3);
        // a line taking a key the browser never hands a page, or one of the web's own shortcuts
        let with_web = |keys: &str| {
            format!(
                "{keys}
{WEB_TEXT}"
            )
        };
        let bad = parse(
            &with_web(
                "[keys]
Ctrl+W = 5
Alt+Shift+T = 6
",
            ),
            None,
            false,
        );
        assert_eq!(bad.errors.len(), 2, "{:?}", bad.errors);
        assert!(bad.errors[0].starts_with("line 2: Ctrl+W closes the tab"));
        assert!(bad.errors[1].starts_with("line 3: Alt+Shift+T is the web page's own shortcut"));
        // but a built-in shortcut `[shortcuts.web]` moved away is a phone key's
        assert!(
            parse(
                &with_web(
                    "[keys]
Ctrl+H = 5
"
                ),
                None,
                false
            )
            .is_ok()
        );
        // the sections' own errors
        let e = parse(
            "[shortcuts.web]
Alt+Q = fly
[keys.web]
Frob = 5
",
            None,
            false,
        );
        assert_eq!(
            e.errors.iter().filter(|x| x.starts_with("line ")).count(),
            2,
            "{:?}",
            e.errors
        );
        assert!(
            e.errors
                .iter()
                .any(|x| x.contains("'fly' is not one of the window's commands"))
        );
        assert!(
            parse(
                "[shortcuts.web]
Ctrl+T = sms
",
                None,
                false
            )
            .errors
            .iter()
            .any(|e| e.contains("Ctrl+T opens a new tab: a page never sees it: it cannot be the web's shortcut"))
        );
    }

    #[test]
    fn lines_before_any_section_count_as_keys() {
        let p = parse(&in_page("F1 = lsk\n[KEYS]\nF2 = rsk\n"), None, false);
        assert!(p.is_ok());
        assert_eq!(p.map.len(), 2);
    }
}
