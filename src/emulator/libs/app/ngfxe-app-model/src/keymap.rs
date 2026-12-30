// SPDX-License-Identifier: MPL-2.0

//! The PC keyboard as the phone's keypad, by a file the user edits: lines `PC KEY = PHONE KEY` under `[keys]`, a PC key
//! with its modifiers ([`crate::keycode`]) and the board's name for the phone key it presses (a keypad key, the power
//! key, or an accessory: `charger`, `headset`, `simout`, `hook`).
//!
//! The built-in map is `keymaps/keymap.ini` followed by `keymaps/keymap-web.ini` ([`DEFAULT_TEXT`], [`WEB_TEXT`]:
//! [`web_default_text`], byte for byte but the line ends): what the app writes as `keymap.ini` the first time and reads
//! after, and what a phone opens with before any text is read ([`KeyMap::builtin`]). Of a kept `keymap.ini` that an
//! earlier version wrote only what the person changed is theirs ([`kept`]).
//!
//! A PC key that a section has no line for presses the phone's key of its own name, where the phone has one
//! (`namesake`): 5 is 5, Up is up, and a keyboard's A is A. So a new phone's keyboard needs no lines for them. A line
//! without a phone key, `PC KEY =`, takes that away.
//!
//! Errors are collected, one line each (`line 12: …`), and a text with any is not used at all: the core keeps the map
//! it had and the page shows them. Notes are not errors: a Win32 virtual-key number is read through a US layout, with a
//! note; a line for a key this phone lacks but another phone has ([`PhoneKeys::known`]) is left out, so one map serves
//! phones with different key sets (a name no phone uses stays an error), with a note where the line is the person's:
//! the built-in map's own lines are for every phone, and one a phone has no key for is nobody's slip. Where the phone
//! has a key that does the absent one's work ([`STAND_INS`]: the Navi key and C of a phone without soft keys), the line
//! presses that one.
//!
//! A phone with a keyboard has two sets of keys, one with its lid closed and one open. `[keys.keyboard]`'s lines press
//! the keyboard's, and go before `[keys]`'s while a person reaches the key they name ([`KeyMap::lookup_reached`]); a
//! text without that section has the built-in map's, so a map a person wrote for other phones types letters there too.
//!
//! No letter by itself presses a key of a phone without a keyboard, and none the power key or a plug, which the menus
//! have: a word typed by mistake would switch the phone off or take its SIM card out. The keys that only some phones have
//! are letters with Alt.
//!
//! One reader ([`parse`]), the page's, on both hosts: `[keys]` and `[keys.keyboard]`, then two sections for pages,
//! `[keys.web]` (lines over `[keys]`) and `[shortcuts.web]` (the app's
//! shortcuts, [`crate::shortcuts`], moved to other keys: `PC KEY = COMMAND`, [`crate::shortcuts::ShortcutCmd::name`]).
//! The built-in map ships both ([`WEB_TEXT`]: no line, and Ctrl+T, L, H, R, K, Pause and Alt+F4 replaced). A map is refused, with the reason, when it binds a key the browser keeps ([`BROWSER_KEYS`]: a page never
//! sees Ctrl+N, Ctrl+T or Ctrl+W; Escape leaves full screen …) or one of the page's own shortcuts, so a key never does
//! two things.

use crate::ini::{IniNext, IniReader};
use crate::keycode::{Code, KeySpec, Mods, NameKind, W3C_NAMES, parse_spec};
use crate::shortcuts::{Shortcut, ShortcutCmd, Table};

mod kept;

pub use kept::{is_earlier, kept};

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
/// hands a page (its tab and window keys), the window's Alt+F4, and the three that the browser needs itself.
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

/// Whether a key held with modifiers that no line names presses what it presses alone: with Shift, and an arrow with
/// Alt, which is still down from a key of the phone's that the arrow is held with (Alt+E, then an arrow marks text). A
/// browser would go back a page for it.
#[must_use]
pub fn takes_its_own_line(key: KeySpec) -> bool {
    let arrow = [Code::ArrowUp, Code::ArrowDown, Code::ArrowLeft, Code::ArrowRight].contains(&key.code);
    key.mods == Mods::SHIFT || (arrow && key.mods == Mods::ALT)
}

/// Why the browser keeps a key from a page ([`BROWSER_KEYS`]), or `None`.
#[must_use]
pub fn browser_keeps(key: KeySpec) -> Option<&'static str> {
    BROWSER_KEYS
        .iter()
        .find(|(c, m, _)| *c == key.code && *m == key.mods)
        .map(|(_, _, why)| *why)
}

/// The cap on a section's lines.
pub const MAX_LINES: usize = 160;
/// The cap on a phone key's name, bytes.
pub const TARGET_MAX: usize = 23;

/// One line of a map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The PC key and its modifiers.
    pub key: KeySpec,
    /// The phone key, or what the phone does with several ([`crate::stroke`]): the board's spelling of its name.
    pub target: String,
    /// Where it was read (1-based); 0 for a key that goes by its name (`namesake`).
    pub line: u32,
    /// A person wrote it: read for a phone, the built-in map has no line of the same key for the same name in its
    /// section.
    pub own: bool,
}

/// A key map: its lines in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyMap {
    /// `[keys]`'s lines, with `[keys.web]` over them.
    pub entries: Vec<Entry>,
    /// `[keys.keyboard]`'s lines: the keyboard's keys of a phone that has one.
    pub keyboard: Vec<Entry>,
}

/// The text's lines as read, before `[keys.web]` is laid over `[keys]` ([`parse`] does): the `[keys]` lines that were
/// right, every error and note of the lines themselves, and the two sections' lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Lines {
    /// `[keys]`'s and `[keys.keyboard]`'s lines that were right (the map holds them even when others were wrong).
    map: KeyMap,
    /// The text has a line in `[keys.keyboard]`, right or wrong.
    keyboard: bool,
    /// The keys with a line that presses nothing here, of `[keys]` or (true) of `[keys.keyboard]`: `PC KEY =`, and a line
    /// for a key the phone lacks. They don't go by their names either.
    silent: Vec<(bool, KeySpec)>,
    /// One line each, `line N: …`.
    errors: Vec<String>,
    /// One line each, `line N: …`: what was read in a way worth saying.
    notes: Vec<String>,
    /// `[keys.web]`'s lines that were right: a key, and the line it has (`None`: unbound).
    web_keys: Vec<(KeySpec, Option<Entry>)>,
    /// `[shortcuts.web]`'s lines that were right, in order.
    web_shortcuts: Vec<Shortcut>,
}

/// What a map's lines may name on a phone, as a host keeps it to read a text again ([`PhoneKeys`] borrows it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Targets {
    /// The phone's keys, by its board's names.
    pub phone: Vec<String>,
    /// What it does with several of them, as [`PhoneKeys::strokes`].
    pub strokes: Vec<(String, String)>,
}

/// The phone keys a map's lines are judged against.
#[derive(Clone, Copy, Debug)]
pub struct PhoneKeys<'a> {
    /// The phone's keys, by its board's names.
    pub phone: &'a [&'a str],
    /// The names of what it does with several of its keys ([`crate::stroke`]), each with what a line that names it
    /// presses: itself, or the key that it is a second name of.
    pub strokes: &'a [(&'a str, &'a str)],
    /// The key vocabulary: every name a phone ngfxe knows calls a key (the hosts give the registered boards' keys). A
    /// line naming one of these that `phone` lacks is left out, with a note unless the built-in map has the same line;
    /// a name in neither is an error.
    pub known: &'a [&'a str],
}

impl<'a> PhoneKeys<'a> {
    /// The phone's keys and nothing else known: a line naming any other key is an error.
    #[must_use]
    pub const fn of(phone: &'a [&'a str]) -> PhoneKeys<'a> {
        PhoneKeys::among(phone, &[])
    }

    /// The phone's keys among `known`, the key vocabulary.
    #[must_use]
    pub const fn among(phone: &'a [&'a str], known: &'a [&'a str]) -> PhoneKeys<'a> {
        PhoneKeys {
            phone,
            strokes: &[],
            known,
        }
    }

    /// The same for a phone that does `strokes` with several of its keys.
    #[must_use]
    pub const fn that_does(self, strokes: &'a [(&'a str, &'a str)]) -> PhoneKeys<'a> {
        PhoneKeys { strokes, ..self }
    }

    /// What a line that names `value` presses on the phone, in its board's spelling: a key, a stroke, or the key that
    /// stands in for one it lacks.
    fn find(&self, value: &str) -> Option<&'a str> {
        self.named(value).or_else(|| stand_in(value, self.phone))
    }

    /// The key or the stroke of the name `value`, as [`PhoneKeys::find`] has it.
    fn named(&self, value: &str) -> Option<&'a str> {
        let same = |name: &str| name.eq_ignore_ascii_case(value);
        let key = self.phone.iter().copied().find(|name| same(name));
        let stroke = || self.strokes.iter().find(|(name, _)| same(name));
        key.or_else(|| stroke().map(|(_, presses)| *presses))
    }
}

/// The keys that do another key's work on a phone without it, each `(absent, the one that stands in)`; of a key's pairs
/// the first whose stand-in the phone has. A phone with one key under its display (the Nokia 2300's Navi key) confirms,
/// calls and answers with it, and clears, goes back and, held, returns to the idle screen with C; one without soft keys
/// that has a Back key goes back with that.
pub const STAND_INS: [(&str, &str); 5] = [
    ("lsk", "select"),
    ("send", "select"),
    ("rsk", "clear"),
    ("rsk", "back"),
    ("end", "clear"),
];

/// The key of `phone` that stands in for `name`, which it lacks ([`STAND_INS`]): its board's spelling.
fn stand_in<'a>(name: &str, phone: &[&'a str]) -> Option<&'a str> {
    let mut others = STAND_INS.iter().filter(|(absent, _)| absent.eq_ignore_ascii_case(name));
    others.find_map(|(_, other)| phone.iter().find(|k| k.eq_ignore_ascii_case(other)).copied())
}

/// What a line's value names.
enum Target {
    /// A key of the phone: its board's spelling of the name.
    Key(String),
    /// A key of another phone, which this one lacks: the line is left out.
    Absent,
}

/// The phone key a line's value names, checked against `targets`; `Err` with the line's error.
fn target_of(n: u32, value: &str, targets: Option<PhoneKeys<'_>>) -> Result<Target, String> {
    let target = match targets {
        Some(t) => match t.find(value) {
            Some(name) => name.to_owned(),
            None if t.known.iter().any(|name| name.eq_ignore_ascii_case(value)) => return Ok(Target::Absent),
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

/// The note of a line left out ([`Target::Absent`]), where it is a person's `own`: the built-in map's are for every
/// phone.
fn left_out(n: u32, value: &str, own: bool) -> Option<String> {
    own.then(|| format!("line {n}: '{value}' is not a key of this phone: the line is left out"))
}

/// The key of a line, or its error.
fn key_of(n: u32, key: &str) -> Result<(KeySpec, NameKind), String> {
    parse_spec(key).ok_or_else(|| {
        format!(
            "line {n}: '{key}' is not a PC key (a W3C key code such as KeyA, Digit5, Numpad5 or ArrowUp, or a name \
             listed at the top of the built-in keymap.ini; modifiers are Ctrl, Alt, Shift, on a Mac also Command, Option)"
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

/// The text's lines read ([`Lines`]), on a host that is (or is not) macOS: Option and Command are a Mac's alone, so
/// another host leaves lines with them be.
fn read(text: &str, targets: Option<PhoneKeys<'_>>, macos: bool) -> Lines {
    let mut p = Lines::default();
    // with no phone's keys to judge by, no line is a person's: this reading of the built-in map ends here
    let built_in = targets.map(|_| {
        let Lines { mut map, silent, .. } = read(DEFAULT_TEXT, None, macos);
        map.by_name(&silent, None, |_| false);
        map
    });
    let own = |key: KeySpec, value: &str, keyboard: bool| {
        let same = |e: &Entry| e.key == key && e.target.eq_ignore_ascii_case(value);
        built_in.as_ref().is_some_and(|b| !b.section(keyboard).iter().any(same))
    };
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
        let keyboard = ln.section.eq_ignore_ascii_case("keys.keyboard");
        p.keyboard |= keyboard;
        if !ln.section.is_empty() && !ln.section.eq_ignore_ascii_case("keys") && !web_keys && !keyboard {
            p.errors.push(format!(
                "line {n}: [{}] is not a section of a keymap (only [keys] and [keys.keyboard] are, and on the web \
                 [keys.web] and [shortcuts.web])",
                ln.section
            ));
            continue;
        }
        if ln.key.is_empty() {
            p.errors.push(format!(
                "line {n}: '= {value}' needs a PC key on the left and a phone key on the right"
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
        if key.mods.for_mac() && !macos {
            continue;
        }
        if web_keys {
            // checked against the page's own shortcuts and the browser's keys once the map is laid ([`parse`])
            let target = if value.is_empty() {
                None
            } else {
                match target_of(n, value, targets) {
                    Ok(Target::Key(t)) => Some(t),
                    Ok(Target::Absent) => {
                        p.notes.extend(left_out(n, value, own(key, value, false)));
                        continue;
                    }
                    Err(e) => {
                        p.errors.push(e);
                        continue;
                    }
                }
            };
            if p.web_keys.iter().any(|(k, _)| *k == key) {
                p.errors.push(format!("line {n}: {key} is already in [keys.web]"));
                continue;
            }
            let line = target.map(|target| Entry {
                key,
                target,
                line: n,
                own: own(key, value, false),
            });
            p.web_keys.push((key, line));
            continue;
        }
        if value.is_empty() {
            p.silent.push((keyboard, key));
            continue;
        }
        let target = match target_of(n, value, targets) {
            Ok(Target::Key(t)) => t,
            Ok(Target::Absent) => {
                p.notes.extend(left_out(n, value, own(key, value, keyboard)));
                p.silent.push((keyboard, key));
                continue;
            }
            Err(e) => {
                p.errors.push(e);
                continue;
            }
        };
        let lines = if keyboard {
            &mut p.map.keyboard
        } else {
            &mut p.map.entries
        };
        if let Some(first) = lines.iter().find(|e| e.key == key) {
            p.errors
                .push(format!("line {n}: {key} is already mapped, on line {}", first.line));
            continue;
        }
        if lines.len() >= MAX_LINES {
            p.errors.push(format!("line {n}: more than {MAX_LINES} lines"));
            continue;
        }
        if let NameKind::Vk(vk) = kind {
            p.notes.push(format!(
                "line {n}: 0x{vk:02X} is a Win32 virtual-key number, read as {} (where a US layout has it)",
                crate::keycode::name_of(key.code)
            ));
        }
        lines.push(Entry {
            key,
            target,
            line: n,
            own: own(key, value, keyboard),
        });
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

/// Parses key-map text: `[keys]`, then `[keys.web]` over it, `[keys.keyboard]` (for a phone, the built-in map's where
/// the text has no line of it), the keys that go by their names (`namesake`), the shortcuts moved by
/// `[shortcuts.web]`, on a host that is (or is not) macOS.
/// `targets` are the phone's keys (`None`: not checked): a line naming a key the phone lacks is left out where another
/// phone has the key ([`PhoneKeys::known`]), with a note unless the built-in map has the same line, and an error where
/// none does. Also errors: a line that is not `KEY = VALUE`, a section other than the four, an unknown PC key or
/// modifier, a PC key given twice in a section, more than [`MAX_LINES`] lines, and a bound key the browser keeps
/// ([`browser_keeps`]) or one of the page's shortcuts, each with its line and reason. A `; comment` may follow a value.
#[must_use]
pub fn parse(text: &str, targets: Option<PhoneKeys<'_>>, macos: bool) -> Parsed {
    // `[keys]` may take a built-in shortcut that `[shortcuts.web]` moved away (Ctrl+T): only the table laid is refused
    let mut p = read(text, targets, macos);
    let table = Table::with(macos, &p.web_shortcuts);
    let mut map = p.map.clone();
    for (key, line) in &p.web_keys {
        map.entries.retain(|e| e.key != *key);
        map.entries.extend(line.clone());
        p.silent.push((false, *key));
    }
    // the person's own shortcuts go before a line they never wrote
    if !p.keyboard && targets.is_some() {
        let built_in = read(DEFAULT_TEXT, targets, macos);
        map.keyboard = built_in.map.keyboard;
        map.keyboard.retain(|e| table.takes(e.key).is_none());
        p.silent
            .extend(built_in.silent.iter().filter(|(keyboard, _)| *keyboard));
    }
    map.by_name(&p.silent, targets, |key| table.takes(key).is_some());
    let mut errors = p.errors;
    // a browser keeps Escape for its full screen alone, and there a keyboard's Esc has another key
    let keeps = |e: &Entry, keyboard: bool| {
        let escape = keyboard && e.key == KeySpec::new(Code::Escape, Mods::NONE);
        browser_keeps(e.key).filter(|_| !escape)
    };
    // a Mac's shortcuts have Command where the table says Ctrl
    let taken = |key: KeySpec| table.takes(key).or_else(|| table.command(key));
    let keys = map.entries.iter().map(|e| (e, false));
    for (e, keyboard) in keys.chain(map.keyboard.iter().map(|e| (e, true))) {
        if let Some(why) = keeps(e, keyboard) {
            errors.push(format!(
                "line {}: {} {why}: the web cannot use it (unbind it in [keys.web]: {} =)",
                e.line,
                e.key.friendly(),
                e.key
            ));
        } else if let Some(cmd) = taken(e.key) {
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

/// The phone key with a PC key's own name, by `[keys]` or (`keyboard`) by `[keys.keyboard]`, whose keys' names begin with
/// `kb-`: what the PC key presses where no line says otherwise and the phone has it. Under `[keys]` those are the
/// figures, `*`, the arrows and Home; End is not, since the phone's `end` is its red key.
fn namesake(code: Code, keyboard: bool) -> Option<String> {
    let name = code.to_string();
    let short = ["Key", "Digit", "Numpad", "Arrow"]
        .iter()
        .find_map(|p| name.strip_prefix(p));
    let base = match (name.as_str(), short) {
        ("NumpadMultiply", _) => "*".to_owned(),
        ("NumpadEnter", _) => "enter".to_owned(),
        ("Escape", _) => "esc".to_owned(),
        ("Equal", _) => "equals".to_owned(),
        ("PageUp", _) => "page-up".to_owned(),
        ("PageDown", _) => "page-down".to_owned(),
        ("ShiftLeft", _) => "lshift".to_owned(),
        ("ShiftRight", _) => "rshift".to_owned(),
        ("ControlLeft" | "ControlRight", _) => "ctrl".to_owned(),
        (
            "Home" | "End" | "Delete" | "Tab" | "Enter" | "Backspace" | "Space" | "Semicolon" | "Quote" | "Comma"
            | "Slash",
            _,
        ) => name.to_ascii_lowercase(),
        (_, Some(short)) if short.len() == 1 || name.starts_with("Arrow") => short.to_ascii_lowercase(),
        _ => return None,
    };
    let telephone = base == "*" || base.starts_with(|c: char| c.is_ascii_digit());
    let telephone = telephone || ["up", "down", "left", "right", "home"].contains(&base.as_str());
    match keyboard {
        true => (base != "*").then(|| format!("kb-{base}")),
        false => telephone.then_some(base),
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
        KeyMap::builtin_on(false)
    }

    /// The same on a host that is (or is not) macOS, whose map has the lines for a Mac too.
    #[must_use]
    pub fn builtin_on(macos: bool) -> KeyMap {
        parse(&web_default_text(), None, macos).map
    }

    /// Adds the keys that go by their names ([`namesake`]): those of `targets` (`None`: all) that the PC key of the name
    /// has no line for, but for the `silent` ones and those `taken` by a shortcut.
    fn by_name(&mut self, silent: &[(bool, KeySpec)], targets: Option<PhoneKeys<'_>>, taken: impl Fn(KeySpec) -> bool) {
        for keyboard in [false, true] {
            for (key, _) in W3C_NAMES.iter().filter_map(|name| parse_spec(name)) {
                let Some(name) = namesake(key.code, keyboard) else {
                    continue;
                };
                let target = match targets {
                    Some(t) => t.named(&name).map(str::to_owned),
                    None => Some(name),
                };
                let Some(target) = target else { continue };
                let lines = if keyboard {
                    &mut self.keyboard
                } else {
                    &mut self.entries
                };
                if !lines.iter().any(|e| e.key == key) && !silent.contains(&(keyboard, key)) && !taken(key) {
                    lines.push(Entry {
                        key,
                        target,
                        line: 0,
                        own: false,
                    });
                }
            }
        }
    }

    /// A section's lines: `[keys.keyboard]`'s, or `[keys]`'s.
    fn section(&self, keyboard: bool) -> &[Entry] {
        if keyboard { &self.keyboard } else { &self.entries }
    }

    /// The phone key a PC key presses by `[keys]`: the line for exactly these modifiers, or the key's own line where
    /// they leave it that ([`takes_its_own_line`]). `None` when neither exists.
    #[must_use]
    pub fn lookup(&self, key: KeySpec) -> Option<&str> {
        self.line(false, key)
    }

    /// The phone key a PC key presses on a phone some of whose keys a person reaches only in one of its positions:
    /// `[keys.keyboard]`'s line where `reached` says that a person reaches its key now, else `[keys]`'s
    /// ([`KeyMap::lookup`]).
    #[must_use]
    pub fn lookup_reached(&self, key: KeySpec, reached: impl Fn(&str) -> bool) -> Option<&str> {
        self.line(true, key).filter(|t| reached(t)).or_else(|| self.lookup(key))
    }

    /// A section's line for a PC key: for exactly these modifiers, or the key's own ([`takes_its_own_line`]).
    fn line(&self, keyboard: bool, key: KeySpec) -> Option<&str> {
        let find = |key: KeySpec| self.section(keyboard).iter().find(|e| e.key == key);
        let own = || find(KeySpec::new(key.code, Mods::NONE)).filter(|_| takes_its_own_line(key));
        find(key).or_else(own).map(|e| e.target.as_str())
    }

    /// The map as text, one line per entry, in order, in W3C names: `[keys]`, then `[keys.keyboard]` where it has
    /// lines; the keys that go by their names have none. Its lines parse back to the same lines. What a text took away
    /// (`PC KEY =`, a shortcut on the key) is in no map: read back, such a key goes by its name again.
    #[must_use]
    pub fn format(&self) -> String {
        let mut out = String::from("[keys]\n");
        for keyboard in [false, true] {
            let written = |e: &&Entry| e.line > 0;
            if keyboard && self.keyboard.iter().any(|e| written(&e)) {
                out.push_str("\n[keys.keyboard]\n");
            }
            for e in self.section(keyboard).iter().filter(written) {
                out.push_str(&format!("{} = {}\n", e.key, e.target));
            }
        }
        out
    }

    /// `[keys]`'s lines, counted.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// No line in `[keys]`.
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
        // the text a page writes as its `keymap.ini`, LF line ends: its SHA-256, pinned, so the map a new user gets
        // changes only on purpose, and the lines a release had go to `keymaps/earlier/` as they leave here
        let hex = ngfxe_digest::sha256_hex(web_default_text().as_bytes());
        assert_eq!(hex, "f96304317f6da73502fd6e05bb0232fb1edadc3a8464676b3d271d259129d0d7");
        let lf = DEFAULT_TEXT.replace("\r\n", "\n");
        let p = parse(&web_default_text(), None, false);
        assert!(p.is_ok() && p.notes.is_empty(), "{:?}", p.errors);
        // the words a person reads at the top of their first keymap.ini: the app's, on both hosts, and where the text
        // is kept on each, never where it is in ngfxe's source
        for words in [DEFAULT_TEXT, WEB_TEXT] {
            assert!(
                !words.contains("native window") && !words.contains("data/keymaps") && !words.contains("source tree"),
                "{words}"
            );
        }
        let head: Vec<&str> = lf.lines().take_while(|l| !l.starts_with("; Each line")).collect();
        assert!(
            head.contains(&";   the desktop app on Windows:  %APPDATA%\\ngfxe\\keymap.ini"),
            "{head:?}"
        );
        assert!(head.iter().all(|l| l.chars().count() <= 80), "{head:?}");
        assert!(written(&p.map) >= 20);
    }

    /// The lines of a text in a map, without the keys that go by their names.
    fn written(map: &KeyMap) -> usize {
        map.entries.iter().filter(|e| e.line > 0).count()
    }

    /// A PC key without a line presses the phone's key of its name, where the phone has one; `PC KEY =`, another line for
    /// the key and a shortcut on it take that away, and a line for a key that the phone lacks too. PC End is no name of
    /// the red key's.
    #[test]
    fn a_key_without_a_line_presses_the_phones_key_of_its_name() {
        let phone = [
            "1",
            "2",
            "3",
            "*",
            "up",
            "home",
            "end",
            "clear",
            "kb-1",
            "kb-a",
            "kb-tab",
            "kb-lshift",
            "kb-ctrl",
        ];
        let strokes = [("kb-home", "kb-home"), ("kb-page-up", "kb-page-up")];
        let known = ["volup"];
        let judged = |text: &str| {
            let p = parse(
                &in_page(text),
                Some(PhoneKeys::among(&phone, &known).that_does(&strokes)),
                false,
            );
            assert!(p.is_ok() && p.notes.len() <= 1, "{:?} {:?}", p.errors, p.notes);
            p.map
        };
        let map = judged("[keys]\n2 = 1\nUp =\n3 = volup\n[keys.keyboard]\nTab =\n");
        let press = |code: Code, open: bool| {
            let open = |name: &str| open && name.starts_with("kb-");
            map.lookup_reached(KeySpec::new(code, Mods::NONE), open)
                .unwrap_or("")
                .to_owned()
        };
        for (code, closed, open) in [
            (Code::Digit1, "1", "kb-1"),
            (Code::Numpad1, "1", "kb-1"),
            (Code::Digit2, "1", "1"),
            (Code::Numpad2, "2", "2"),
            (Code::Digit3, "", ""),
            (Code::Digit4, "", ""),
            (Code::NumpadMultiply, "*", "*"),
            (Code::ArrowUp, "", ""),
            (Code::Home, "home", "kb-home"),
            (Code::End, "", ""),
            (Code::PageUp, "", "kb-page-up"),
            (Code::KeyA, "", "kb-a"),
            (Code::Tab, "", ""),
            (Code::ShiftLeft, "", "kb-lshift"),
            (Code::ControlRight, "", "kb-ctrl"),
        ] {
            assert_eq!(
                (press(code, false), press(code, true)),
                (closed.to_owned(), open.to_owned()),
                "{code}"
            );
        }
        // a shortcut of the person's own goes before a name
        let moved = judged("[shortcuts.web]\n1 = save\n[keys]\n");
        assert_eq!(moved.lookup(KeySpec::new(Code::Digit1, Mods::NONE)), None);
        assert_eq!(moved.lookup(KeySpec::new(Code::Numpad1, Mods::NONE)), Some("1"));
        // with no phone's keys to judge by every name counts, once for each key
        let all = KeyMap::builtin();
        for section in [&all.entries, &all.keyboard] {
            assert!(
                section
                    .iter()
                    .enumerate()
                    .all(|(i, e)| section[..i].iter().all(|x| x.key != e.key))
            );
        }
        assert_eq!(
            all.lookup_reached(KeySpec::new(Code::KeyQ, Mods::NONE), |_| true),
            Some("kb-q")
        );
    }

    /// On a phone without soft keys a line for one presses the key that does its work, with no note; on a phone that
    /// has the key itself, and on one that has neither, nothing stands in. The lines are the built-in map's own, so
    /// where they are left out they say nothing.
    #[test]
    fn the_key_under_the_display_stands_in_for_the_soft_keys() {
        let known = ["lsk", "rsk", "send", "end", "select", "clear", "up", "back"];
        let text = in_page("[keys]\nEnter = lsk\nF2 = rsk\nF3 = Send\nF4 = end\nSpace = select\n");
        let pressed = |phone: &[&str]| {
            let p = parse(&text, Some(PhoneKeys::among(phone, &known)), false);
            assert!(p.is_ok(), "{:?}", p.errors);
            let at = |c: Code| p.map.lookup(KeySpec::new(c, Mods::NONE)).map(str::to_owned);
            let keys = [Code::Enter, Code::F2, Code::F3, Code::F4, Code::Space].map(at);
            (keys.map(|k| k.unwrap_or_default()), p.notes.len())
        };
        let navi = ["select", "clear", "select", "clear", "select"].map(str::to_owned);
        assert_eq!(pressed(&["select", "clear", "up"]), (navi, 0));
        let all = ["lsk", "rsk", "send", "end", "select"].map(str::to_owned);
        assert_eq!(pressed(&known), (all, 0));
        assert_eq!(pressed(&["up"]), ([const { String::new() }; 5], 0));
        // a Back key does the right soft key's work where there is no C
        let back = ["select", "back", "send", "end", "select"].map(str::to_owned);
        assert_eq!(pressed(&["select", "back", "send", "end"]), (back, 0));
        assert_eq!(pressed(&["clear", "back"]).0[1], "clear");
    }

    /// A line for a key this phone lacks and another phone has ([`PhoneKeys::known`]) is left out with a note, and the
    /// map is used; a name no phone calls a key is an error, as every absent key is with no vocabulary.
    #[test]
    fn a_key_another_phone_has_is_a_note_and_a_name_no_phone_has_an_error() {
        let phone = ["1", "lsk"];
        let known = ["1", "lsk", "volup"];
        let text = "[keys]\nDigit1 = 1\nKeyV = VolUp\nKeyQ = warp\n";
        let p = parse(&in_page(text), Some(PhoneKeys::among(&phone, &known)), false);
        assert_eq!(
            p.errors,
            ["line 4: 'warp' is not a key of this phone (its keys: 1 lsk)"]
        );
        assert_eq!(
            p.notes,
            ["line 3: 'VolUp' is not a key of this phone: the line is left out"]
        );
        assert_eq!(written(&p.map), 1);
        let ok = parse(
            &in_page("[keys]\nDigit1 = 1\nKeyV = volup\n"),
            Some(PhoneKeys::among(&phone, &known)),
            false,
        );
        assert!(ok.is_ok() && ok.notes.len() == 1 && ok.map.lookup(KeySpec::new(Code::KeyV, Mods::NONE)).is_none());
        // the web's sections read by the same rule: a `[keys.web]` line for an absent key is left out too
        let web = parse(
            &format!("[keys]\nDigit1 = 1\n{WEB_TEXT}\n[keys.web]\nKeyV = volup\n"),
            Some(PhoneKeys::among(&phone, &known)),
            false,
        );
        assert!(web.is_ok(), "{:?}", web.errors);
        assert!(web.notes.len() == 1 && web.notes[0].contains("'volup' is not a key of this phone"));
        assert_eq!(written(&web.map), 1);
        // with nothing else known, every key the phone lacks is an error
        let strict = parse(&in_page(text), Some(PhoneKeys::of(&phone)), false);
        assert_eq!(strict.errors.len(), 2, "{:?}", strict.errors);
        assert!(strict.notes.is_empty());
    }

    /// A line the built-in map has too (the same key for the same phone key, however either is written) is left out
    /// without a note on a phone that lacks the key: the map is for every phone, and nobody typed a wrong name.
    #[test]
    fn the_built_in_maps_own_line_for_a_key_the_phone_lacks_is_left_out_without_a_note() {
        let phone = ["1", "lsk"];
        let known = ["1", "lsk", "select", "volup"];
        let judged = |keys: &str| parse(&in_page(keys), Some(PhoneKeys::among(&phone, &known)), false);
        let own = judged("[keys]\n1 = 1\nSpace = select\nPAGEUP = VolUp ; the side\n");
        assert!(own.is_ok() && own.notes.is_empty(), "{:?} {:?}", own.errors, own.notes);
        assert_eq!(written(&own.map), 1, "both are left out");
        // the same phone key on another PC key, or on that key with a modifier, is the person's own line
        let theirs = judged("[keys]\nSpace = select\nKeyV = select\nAlt+PageUp = volup\n");
        assert_eq!(
            theirs.notes,
            [
                "line 3: 'select' is not a key of this phone: the line is left out",
                "line 4: 'volup' is not a key of this phone: the line is left out"
            ]
        );
    }

    /// A phone with a keyboard: the keyboard's lines go before `[keys]`'s while a person reaches the keys they name, by
    /// themselves and with Shift, and the phone's other keys keep theirs.
    #[test]
    fn a_keyboards_lines_count_while_its_keys_are_reached() {
        let phone = [
            "5",
            "lsk",
            "menu",
            "charger",
            "kb-5",
            "kb-c",
            "kb-lshift",
            "cba1",
            "kb-program-1",
        ];
        let all = KeyMap::builtin();
        let known: Vec<&str> = all
            .entries
            .iter()
            .chain(&all.keyboard)
            .map(|e| e.target.as_str())
            .collect();
        let p = parse(&web_default_text(), Some(PhoneKeys::among(&phone, &known)), false);
        assert!(p.is_ok() && p.notes.is_empty(), "{:?} {:?}", p.errors, p.notes);
        let at = |c, m, open: bool| {
            p.map
                .lookup_reached(KeySpec::new(c, m), |t| open == !matches!(t, "5" | "lsk"))
        };
        for (code, mods, open, closed) in [
            (Code::Digit5, Mods::NONE, Some("kb-5"), Some("5")),
            (Code::Digit5, Mods::SHIFT, Some("kb-5"), Some("5")),
            (Code::F1, Mods::NONE, Some("cba1"), Some("lsk")),
            (Code::KeyC, Mods::NONE, Some("kb-c"), None),
            (Code::Digit1, Mods::ALT, Some("kb-program-1"), None),
            (Code::KeyM, Mods::ALT, Some("menu"), Some("menu")),
            (Code::KeyS, Mods::ALT, None, None),
        ] {
            assert_eq!(at(code, mods, true), open, "{code}, open");
            assert_eq!(at(code, mods, false), closed, "{code}, closed");
            assert_eq!(
                p.map.lookup(KeySpec::new(code, mods)),
                closed,
                "{code}, by [keys] alone"
            );
        }
    }

    /// Lines with Option or Command are read on a Mac alone, and one that a Mac's shortcut has is refused there.
    #[test]
    fn a_macs_lines_are_read_on_a_mac() {
        let word = KeySpec::new(Code::ArrowLeft, Mods::OPTION);
        let on = |macos| {
            KeyMap::builtin_on(macos)
                .lookup_reached(word, |_| true)
                .map(str::to_owned)
        };
        assert_eq!([on(false), on(true)], [None, Some("kb-word-left".to_owned())]);
        let own = in_page("[keys]\nCommand+5 = 5\nCommand+S = 6\n");
        let pc = parse(&own, None, false);
        assert!(
            pc.is_ok() && pc.map.entries.iter().all(|e| !e.key.mods.for_mac()),
            "{:?}",
            pc.errors
        );
        let mac = parse(&own, None, true);
        assert_eq!(mac.map.lookup(KeySpec::new(Code::Digit5, Mods::META)), Some("5"));
        assert_eq!(mac.errors.len(), 1, "{:?}", mac.errors);
        assert!(mac.errors[0].starts_with("line 3: Command+S is the web page's own shortcut"));
    }

    /// Escape is a keyboard's Esc, which a browser keeps from a page in full screen alone; under `[keys]` it's refused.
    #[test]
    fn escape_may_press_a_keyboards_key() {
        let keyboard = parse(&in_page("[keys.keyboard]\nEscape = kb-esc\n"), None, false);
        assert!(keyboard.is_ok(), "{:?}", keyboard.errors);
        let escape = KeySpec::new(Code::Escape, Mods::NONE);
        assert_eq!(keyboard.map.lookup_reached(escape, |_| true), Some("kb-esc"));
        assert_eq!(keyboard.map.lookup_reached(escape, |_| false), None);
        let bad = parse("[keys]\nEscape = kb-esc\n", None, false);
        assert!(
            bad.errors.iter().any(|e| e.contains("leaves full screen")),
            "{:?}",
            bad.errors
        );
    }

    /// No letter presses a key of a phone without a keyboard by itself, with number keys or without them (the Nokia 7710),
    /// and none the power key or a plug, which the menus have; with Alt a letter presses a key that only some phones have.
    /// A person's own line for a letter counts.
    #[test]
    fn letters_press_nothing_by_themselves() {
        let phone = [
            "1", "power", "charger", "headset", "hook", "simout", "menu", "app1", "up", "select",
        ];
        let all = KeyMap::builtin();
        let lines = all.entries.iter().chain(&all.keyboard);
        let known: Vec<&str> = lines.map(|e| e.target.as_str()).collect();
        let letters = |text: &str, mods| -> Vec<String> {
            let p = parse(text, Some(PhoneKeys::among(&phone, &known)), false);
            assert!(p.is_ok(), "{:?}", p.errors);
            let codes = (b'A'..=b'Z').map(|c| format!("Key{}", char::from(c)).parse::<Code>().expect("a letter"));
            let lines = codes.filter_map(|c| Some(format!("{c} {}", p.map.lookup(KeySpec::new(c, mods))?)));
            lines.collect()
        };
        let today = web_default_text();
        assert!(letters(&today, Mods::NONE).is_empty());
        assert!(letters(&today, Mods::SHIFT).is_empty());
        assert_eq!(letters(&today, Mods::ALT), ["KeyA app1", "KeyK hook", "KeyM menu"]);
        let mapped = |name: &str| all.entries.iter().any(|e| e.target == name);
        assert_eq!(
            ["power", "charger", "headset", "usb", "simout", "hook"].map(mapped),
            [false, false, false, false, false, true]
        );
        let own = format!("{today}\n[keys]\nO = power\n");
        assert_eq!(letters(&own, Mods::NONE), ["KeyO power"]);
    }

    /// On a phone without a keyboard the section has no line left and says nothing. A person's map without it has the
    /// built-in one's lines, but for a key their own shortcuts take; one with a line of it has that line alone.
    #[test]
    fn a_map_without_the_keyboards_lines_has_the_built_in_ones() {
        let own = "[keys]\n1 = 1\n";
        let known = ["1", "kb-1", "kb-program-1"];
        let plain = parse(&in_page(own), Some(PhoneKeys::among(&["1"], &known)), false);
        assert!(plain.is_ok() && plain.notes.is_empty() && plain.map.keyboard.is_empty());
        let judged = |text: &str| {
            let p = parse(text, Some(PhoneKeys::among(&known, &known)), false);
            assert!(p.is_ok() && p.notes.is_empty(), "{:?} {:?}", p.errors, p.notes);
            let lines = p.map.keyboard.iter().map(|e| format!("{} = {}", e.key, e.target));
            lines.collect::<Vec<_>>()
        };
        let all = ["Alt+Digit1 = kb-program-1", "Digit1 = kb-1", "Numpad1 = kb-1"];
        assert_eq!(judged(&in_page(own)), all);
        assert_eq!(judged(&format!("{}\nAlt+1 = save\n", in_page(own))), all[1..]);
        assert_eq!(
            judged(&in_page(&format!("{own}[keys.keyboard]\nQ = kb-1\n"))),
            ["KeyQ = kb-1", "Digit1 = kb-1", "Numpad1 = kb-1"]
        );
        // the section's own errors
        let bad = "[keys]\nQ = 1\n[keys.keyboard]\nQ = 1\nQ = kb-1\nCtrl+W = kb-1\n";
        let p = parse(&in_page(bad), Some(PhoneKeys::among(&known, &known)), false);
        assert_eq!(p.errors.len(), 2, "{:?}", p.errors);
        assert!(p.errors[0].starts_with("line 5: KeyQ is already mapped, on line 4"));
        assert!(p.errors[1].starts_with("line 6: Ctrl+W closes the tab"));
        let format = parse(&web_default_text(), None, false).map.format();
        let again = parse(&in_page(&format), None, false);
        assert_eq!(
            again.map.format(),
            format,
            "the text of a map with both sections reads as it was"
        );
        // a key taken away is in no line of the map, so its text has the other lines alone
        let away = parse(
            &in_page("[keys]\n8 =\nF1 = 1\n"),
            Some(PhoneKeys::of(&["1", "8"])),
            false,
        )
        .map;
        assert_eq!(away.lookup(KeySpec::new(Code::Digit8, Mods::NONE)), None);
        assert_eq!(away.format(), "[keys]\nF1 = 1\n");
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
        // the sections' lines as read: no key over `[keys]`, eight shortcuts moved
        let lines = read(&web, None, false);
        assert!(lines.errors.is_empty(), "{:?}", lines.errors);
        assert_eq!((lines.web_keys.len(), lines.web_shortcuts.len()), (0, 8));
        // laid: the keys as `[keys]` has them, the shortcuts moved
        let w = parse(&web, None, false);
        assert!(w.is_ok(), "{:?}", w.errors);
        assert_eq!(w.map, KeyMap::builtin(), "the built-in map is the web's");
        let spec = |c, m| KeySpec::new(c, m);
        assert_eq!(w.map.lookup(spec(Code::Escape, Mods::NONE)), None);
        assert_eq!(w.map.lookup(spec(Code::F12, Mods::NONE)), None);
        assert_eq!(w.map.lookup(spec(Code::F4, Mods::NONE)), Some("end"));
        assert_eq!(w.map.lookup(spec(Code::NumpadMultiply, Mods::NONE)), Some("*"));
        assert_eq!(written(&w.map), lines.map.len());
        // a line over `[keys]`: a key bound, and one unbound
        let over = parse(&format!("{web}\n[keys.web]\nF1 =\nF9 = lsk\n"), None, false).map;
        assert_eq!(over.lookup(spec(Code::F1, Mods::NONE)), None);
        assert_eq!(over.lookup(spec(Code::F9, Mods::NONE)), Some("lsk"));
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
        // `keymap.ini` alone is refused: the built-in shortcuts that a page never sees (Ctrl+T, Alt+F4), each named with
        // why, and with them a key of its own that the browser keeps
        let refused = parse(&format!("{DEFAULT_TEXT}\n[keys]\nF12 = power\n"), None, false);
        assert_eq!(refused.errors.len(), 3, "{:?}", refused.errors);
        let said = |words: &str| refused.errors.iter().any(|e| e.contains(words));
        assert!(said("F12 opens the browser's developer tools") && said("Ctrl+T opens a new tab"));
        assert_eq!(refused.errors.iter().filter(|e| e.starts_with("line ")).count(), 1);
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
        assert_eq!(written(&p.map), 2);
    }
}
