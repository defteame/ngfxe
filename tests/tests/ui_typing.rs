// SPDX-License-Identifier: MPL-2.0

//! Typing on a phone's keyboard with the computer's (`ngfxe_app_model::typing`), whatever the computer's layout: texts
//! typed with a US, a UK, a German and a Ukrainian keyboard (`@ngfxe/core`'s `keyboard-layouts.json`, which its own
//! tests read too) go through the driver's translator with the built-in key map, and what the phone's keys then type is
//! read back from their edges by the phone's own table of signs (`key-faces.json`).
//!
//! A phone without a keyboard is told of no character: with the built-in map it takes each of the computer's keys as it
//! did with the last release's.

use std::collections::BTreeMap;

use ngfxe_app_model::input::{Input, KeyEdge, KeyKind, MIN_HOLD_MS, PRESS_APART_MS};
use ngfxe_app_model::keycode::{Code, KeySpec, Mods, W3C_NAMES};
use ngfxe_app_model::keymap::{self, KeyMap, PhoneKeys};
use ngfxe_app_model::stroke::Stroke;
use ngfxe_app_model::typing::{ACCENT, KeySigns, Typing};
use ngfxe_app_proto::face::Face;

/// The positions of the one phone with a keyboard.
const CLOSED: usize = 0;
const OPEN: usize = 1;

/// The phone repeats a key held this long, ms.
const REPEATS_AFTER_MS: u64 = 812;

fn file(rel: &str) -> serde_json::Value {
    let text = ngfxe_testkit::golden::repo_file(&format!("src/emulator/libs/app/ngfxe-core/{rel}"));
    serde_json::from_slice(&text.unwrap_or_else(|e| panic!("{rel}: {e}"))).expect("JSON")
}

/// A phone as its keys are, and what its keyboard types.
#[derive(Clone)]
struct Phone {
    product: String,
    names: Vec<String>,
    kinds: Vec<KeyKind>,
    typing: Option<Typing>,
    /// What it does with several of its keys.
    strokes: Vec<Stroke>,
    /// The keys a person reaches in each position; empty where they are all reached at once.
    poses: Vec<Vec<usize>>,
}

fn every_phone() -> Vec<Phone> {
    let rows = file("src/generated/key-faces.json");
    let phone = |r: &serde_json::Value| Phone {
        product: r["product"].as_str().expect("its product").to_owned(),
        names: serde_json::from_value(r["names"].clone()).expect("names"),
        kinds: (r["kinds"].as_array().expect("kinds").iter())
            .map(|k| if k == "plug" { KeyKind::Plug } else { KeyKind::Press })
            .collect(),
        typing: r
            .get("typing")
            .map(|t| serde_json::from_value(t.clone()).expect("the signs of its keys")),
        strokes: r
            .get("strokes")
            .map_or_else(Vec::new, |s| serde_json::from_value(s.clone()).expect("strokes")),
        poses: r.get("poses").map_or_else(Vec::new, |p| {
            let keys = |p: &serde_json::Value| serde_json::from_value(p["keys"].clone()).expect("key numbers");
            p.as_array().expect("positions").iter().map(keys).collect()
        }),
    };
    rows.as_array().expect("a list").iter().map(phone).collect()
}

/// The phone with a keyboard.
fn communicator() -> Phone {
    let mut with = every_phone().into_iter().filter(|p| p.typing.is_some());
    let phone = with.next().expect("a phone with a keyboard");
    assert!(
        with.next().is_none(),
        "one phone with a keyboard: hold each to these texts"
    );
    phone
}

impl Phone {
    /// The key map `text` as this phone's driver reads it.
    fn map(&self, text: &str) -> KeyMap {
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let built_in = KeyMap::builtin();
        let lines = built_in.entries.iter().chain(&built_in.keyboard);
        // the power key and the plugs, which only the menus have by the built-in map
        let others = ["power", "charger", "headset", "usb", "simout"]
            .into_iter()
            .chain(names.iter().copied());
        let known: Vec<&str> = lines.map(|e| e.target.as_str()).chain(others).collect();
        let face = Face {
            names: self.names.clone(),
            strokes: self.strokes.clone(),
            ..Face::default()
        };
        let targets = face.targets();
        let strokes: Vec<(&str, &str)> = (targets.strokes.iter())
            .map(|(name, presses)| (name.as_str(), presses.as_str()))
            .collect();
        let keys = PhoneKeys::among(&names, &known).that_does(&strokes);
        let parsed = keymap::parse(text, Some(keys), false);
        assert!(parsed.is_ok(), "{}: {:?}", self.product, parsed.errors);
        parsed.map
    }

    /// The translator of this phone in its position `pose`, with the key map `text`.
    fn input(&self, text: &str, pose: Option<usize>) -> Input {
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let mut input = Input::new(&names, &self.kinds, self.map(text))
            .typed_on(self.typing.clone())
            .that_does(self.strokes.clone());
        input.set_reached(pose.map(|p| self.poses[p].as_slice()));
        input
    }

    fn key(&self, name: &str) -> usize {
        self.names.iter().position(|n| n == name).expect("a key of the phone's")
    }
}

/// The software's side: what the keys' edges type, a sign at each press by the modifiers down then. With Chr held each
/// more press of a key puts its next sign in the place of the one before. It takes no key sooner than
/// [`PRESS_APART_MS`] after the one before.
struct Paper {
    typing: Typing,
    ctrl: usize,
    down: Vec<usize>,
    text: String,
    /// The key pressed last since Chr went down, and how many times.
    pressed: Option<(usize, usize)>,
    /// When a key that is no modifier went down last, ms.
    last: Option<u64>,
    /// Since when each such key is down, and the longest that one was.
    since: BTreeMap<usize, u64>,
    longest: u64,
}

impl Paper {
    fn new(phone: &Phone) -> Paper {
        let typing = phone.typing.clone().expect("a keyboard");
        Paper {
            ctrl: typing.ctrl.expect("its Ctrl"),
            typing,
            down: Vec::new(),
            text: String::new(),
            pressed: None,
            last: None,
            since: BTreeMap::new(),
            longest: 0,
        }
    }

    fn take(&mut self, now: u64, edges: &[KeyEdge]) {
        for e in edges {
            let modifier = self.typing.is_modifier(e.key) || e.key == self.ctrl;
            if !e.down {
                assert!(self.down.contains(&e.key), "key {} comes up twice", e.key);
                self.down.retain(|k| *k != e.key);
                if let Some(at) = self.since.remove(&e.key) {
                    self.longest = self.longest.max(now - at);
                }
                continue;
            }
            assert!(!self.down.contains(&e.key), "key {} goes down twice", e.key);
            self.down.push(e.key);
            if !modifier {
                self.since.insert(e.key, now);
                if let Some(at) = self.last.replace(now) {
                    assert!(now >= at + PRESS_APART_MS, "lost: a key {} ms after another", now - at);
                }
            }
            if e.key == self.typing.third {
                self.pressed = None;
            }
            let Some(signs) = self.typing.keys.iter().find(|k| k.key == e.key) else {
                continue;
            };
            if self.down.contains(&self.ctrl) {
                self.text.push('^');
            }
            let shift = self.typing.shift.iter().any(|k| self.down.contains(k));
            let third = self.down.contains(&self.typing.third);
            if !third {
                self.text.extend(if shift { signs.shift } else { Some(signs.alone) });
                continue;
            }
            let times = self
                .pressed
                .filter(|(key, _)| *key == e.key)
                .map_or(0, |(_, times)| times);
            self.pressed = Some((e.key, times + 1));
            if times > 0 {
                self.text.pop();
            }
            let list = if shift { &signs.both } else { &signs.third };
            self.text.extend(list.chars().nth(times));
        }
    }
}

/// How the computer's keys are pressed one after another.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Pace {
    /// Each let go before the next.
    Apart,
    /// Each let go after the next is down, as a fast typist does.
    Over,
}

/// A layout of the computer's: what each key types alone, with Shift and with AltGr.
type Layout = BTreeMap<String, Vec<String>>;

fn layouts() -> BTreeMap<String, Layout> {
    serde_json::from_value(file("test/keyboard-layouts.json")).expect("layouts")
}

/// The key of `layout` that types `sign`, and the modifier held for it.
fn place(layout: &Layout, sign: char) -> (Code, Option<Code>) {
    let on = |(code, signs): (&String, &Vec<String>)| {
        let level = signs.iter().position(|s| s.chars().eq([sign]))?;
        let modifier = [None, Some(Code::ShiftLeft), Some(Code::AltRight)][level.min(2)];
        Some((code.parse::<Code>().expect("a key's name"), modifier))
    };
    let found = layout.iter().find_map(on);
    found.unwrap_or_else(|| panic!("no key types {sign}"))
}

/// The computer's keyboard at a phone.
struct Desk {
    input: Input,
    paper: Paper,
    /// The machine's time, ms.
    now: u64,
    /// The modifier keys held.
    held: Vec<Code>,
}

impl Desk {
    fn new(phone: &Phone) -> Desk {
        Desk {
            input: phone.input(&keymap::web_default_text(), Some(OPEN)),
            paper: Paper::new(phone),
            now: 0,
            held: Vec::new(),
        }
    }

    fn run(&mut self, ms: u64) {
        for _ in 0..ms.div_ceil(5) {
            self.now += 5;
            self.input.tick(self.now);
            self.gives();
        }
    }

    /// What the translator has for the phone goes to it.
    fn gives(&mut self) {
        let edges = self.input.take_edges();
        self.paper.take(self.now, &edges);
    }

    fn edge(&mut self, code: Code, typed: Option<char>, down: bool) {
        let _ = self.input.pc_key(code, Mods::NONE, typed, down, false);
        self.gives();
        self.run(5);
    }

    /// The modifier keys held become `want`.
    fn hold(&mut self, want: &[Code]) {
        for code in self.held.clone() {
            if !want.contains(&code) {
                self.edge(code, None, false);
            }
        }
        for &code in want {
            if !self.held.contains(&code) {
                self.edge(code, None, true);
            }
        }
        self.held = want.to_vec();
    }

    /// Types `text` with `layout`, Shift and AltGr held as long as the signs in a row need them.
    fn types(&mut self, layout: &Layout, text: &str, pace: Pace) {
        let mut before: Option<Code> = None;
        for sign in text.chars() {
            let (code, modifier) = place(layout, sign);
            // the same key again comes up first, whoever types
            if let Some(last) = before.take_if(|last| pace == Pace::Apart || *last == code) {
                self.edge(last, None, false);
            }
            self.hold(modifier.as_slice());
            self.edge(code, Some(sign), true);
            if let Some(last) = before.replace(code) {
                self.edge(last, None, false);
            }
        }
        if let Some(last) = before {
            self.edge(last, None, false);
        }
        self.hold(&[]);
        // an accented letter is up to eight presses
        self.run(1000 * text.chars().count() as u64);
    }

    /// Types `text` with `layout` as a fast typist does, a key each `apart` ms by the clock on the wall, each down until
    /// two more are, while the machine runs at `percent` of real time (0: paused), in slices of 10 ms of its own.
    fn types_ahead(&mut self, layout: &Layout, text: &str, percent: u64, apart: u64) {
        let mut hands = Vec::new();
        for (at, sign) in (1..).map(|n| n * apart).zip(text.chars()) {
            let (code, modifier) = place(layout, sign);
            hands.extend(modifier.map(|m| (at, m, None, true)));
            hands.push((at, code, Some(sign), true));
            hands.extend(modifier.map(|m| (at + 1, m, None, false)));
            // the same key again comes up first, whoever types
            let again = text.chars().skip((at / apart) as usize).take(2);
            let soon = again.zip(1..).find(|(next, _)| place(layout, *next).0 == code);
            let held = soon.map_or(2 * apart + apart / 2, |(_, n)| n * apart - apart / 4);
            hands.push((at + held, code, None, false));
        }
        hands.sort_by_key(|(at, ..)| *at);
        let start = self.now;
        for (at, code, typed, down) in hands {
            let slices = at * percent / 100 / 10;
            while self.now < start + slices * 10 {
                self.now += 10;
                self.input.tick(self.now);
                self.gives();
            }
            let _ = self.input.pc_key(code, Mods::NONE, typed, down, false);
            self.gives();
        }
    }

    /// What the phone has now, its keys all up.
    fn read(self) -> String {
        assert_eq!(self.paper.down, [0; 0], "a key stays down");
        self.paper.text
    }
}

/// `text` typed with the layout `name`, at either pace.
fn typed(name: &str, text: &str) -> String {
    let phone = communicator();
    let layouts = layouts();
    let [apart, over] = [Pace::Apart, Pace::Over].map(|pace| {
        let mut desk = Desk::new(&phone);
        desk.types(&layouts[name], text, pace);
        desk.read()
    });
    assert_eq!(apart, over, "{name}: typed slowly, and fast");
    apart
}

/// What a person types is what the phone has, wherever the computer's layout has each sign.
#[test]
fn a_text_is_typed_as_the_computer_types_it() {
    for (layout, text) in [
        (
            "US",
            "Dear Zoe, it's 10:30 - call me @ [home] or {work}? \"Yes\" & 50% off, #1 = $5 + 2*3; a_b|c\\d ~<x>/^!",
        ),
        (
            "UK",
            "Dear Zoe, it's 10:30 - call me @ [home] or {work}? \"Yes\" & 50% off, #1 = €5 + $2*3; a_b|c\\d ~<x>/^!",
        ),
        (
            "German",
            "Zypern, 10:30 Uhr - an max@web.de [jetzt] und {bald}? \"Ja\" & 50% = 5 € + 2*3; a_b|c\\d ~<x>/!#'",
        ),
        // the accents, by as many presses as each is far in its key's list
        ("German", "Größe: 3 Öfen, 2 Äpfel - für Übung, süß; ÄÖÜ ßääöüß"),
        ("Ukrainian", "10:30 - \"5\" = 2+3, 50%; 2*2_4 ('1')?!."),
    ] {
        assert_eq!(typed(layout, text), text, "{layout}");
    }
}

/// Text typed fast on a phone that is behind, or paused: each key goes down while the ones before are still held, and
/// many wait. All of it arrives, once and in its order, no faster than the phone takes it, and none is held so long that
/// the phone repeats it.
const HASTE: &str = "Die Kälte im März: 7 Grad, 3 € für Öl & Tee? Ja, bitte - so schnell es geht!";

#[test]
fn a_text_typed_ahead_of_the_phone_arrives_whole() {
    let phone = communicator();
    let layouts = layouts();
    for percent in [0, 20, 40, 70, 100] {
        for apart in [30, 60, 90, 150] {
            let mut desk = Desk::new(&phone);
            desk.types_ahead(&layouts["German"], HASTE, percent, apart);
            desk.run(60_000);
            let longest = desk.paper.longest;
            assert!(longest < REPEATS_AFTER_MS, "{percent} %, {apart} ms: held {longest} ms");
            assert_eq!(desk.read(), HASTE, "{percent} %, {apart} ms apart");
        }
    }
}

/// The window loses the keyboard while keys wait and are held: what was typed arrives, and nothing stays down.
#[test]
fn a_text_typed_ahead_arrives_when_the_keyboard_goes_elsewhere() {
    let phone = communicator();
    let layouts = layouts();
    for percent in [0, 20, 70] {
        let mut desk = Desk::new(&phone);
        desk.types_ahead(&layouts["German"], HASTE, percent, 60);
        for (code, typed) in [
            (Code::KeyX, Some('x')),
            (Code::ShiftLeft, None),
            (Code::KeyA, Some('A')),
        ] {
            let _ = desk.input.pc_key(code, Mods::NONE, typed, true, false);
        }
        desk.input.focus_lost();
        desk.gives();
        // these went elsewhere
        for code in [Code::KeyX, Code::ShiftLeft, Code::KeyA] {
            let _ = desk.input.pc_key(code, Mods::NONE, None, false, false);
        }
        desk.run(60_000);
        assert!(desk.paper.longest < REPEATS_AFTER_MS);
        assert_eq!(desk.read(), format!("{HASTE}xA"), "{percent} %");
    }
}

/// The same on the drawn keyboard: two thumbs, each key pressed while the one before is held.
#[test]
fn keys_drawn_fast_arrive_whole() {
    let phone = communicator();
    for apart in [0, 5, 20, 40, 90] {
        let moves =
            "kb-t+; kb-h+; kb-t-; kb-e+; kb-h-; kb-space+; kb-e-; kb-e+; kb-space-; kb-n+; kb-e-; kb-d+ kb-n-; kb-d-";
        assert_eq!(drawn(&phone, moves, apart), "the end", "{apart} ms apart");
    }
}

/// A letter of another alphabet is what the phone's key at its place types, and a sign the phone lacks is left out: no
/// other stands in its stead.
#[test]
fn a_sign_the_phone_lacks_is_no_other_sign() {
    assert_eq!(typed("Ukrainian", "Привіт, світе №1"), "Ghbdsn, cdsnt 1");
    // the letters on the phone's keys for signs; ї and ґ are where it has none
    assert_eq!(typed("Ukrainian", "хжєбю їҐ ХЖЄБЮ"), "[;',.  ]:\"<>");
    assert_eq!(typed("German", "§1 für 90°"), "1 für 90");
    assert_eq!(typed("UK", "£5 ¬"), "5 ");
}

/// Every sign of each layout, one by one: the phone types it, or for another alphabet's letter and with AltGr what its
/// own key there has, or nothing.
#[test]
fn every_key_of_every_layout_types_its_sign_or_none() {
    let phone = communicator();
    let typing = phone.typing.clone().expect("a keyboard");
    let mut seen = 0;
    for (name, layout) in layouts() {
        for (code, signs) in &layout {
            for (level, sign) in signs.iter().enumerate().filter(|(_, s)| *s != "Dead") {
                let mut desk = Desk::new(&phone);
                desk.types(&BTreeMap::from([(code.clone(), signs.clone())]), sign, Pace::Apart);
                let got = desk.read();
                let c = sign.chars().next().expect("a sign");
                if typing.find(c).is_some() {
                    assert_eq!(&got, sign, "{name}: {code}");
                } else if !got.is_empty() {
                    let map = phone.input(&keymap::web_default_text(), Some(OPEN)).map().clone();
                    let key = KeySpec::new(code.parse().expect("a key's name"), Mods::NONE);
                    let there = map.lookup_reached(key, |_| true).map(|name| phone.key(name));
                    let own = typing
                        .keys
                        .iter()
                        .find(|k| Some(k.key) == there)
                        .expect("a key of signs");
                    let want = match level {
                        2 => own.third.chars().next(),
                        _ if c.is_uppercase() => own.shift,
                        _ => Some(own.alone),
                    };
                    let another = level == 2 || c.is_alphabetic() && c > '\u{36f}';
                    assert!(another && got.chars().eq(want), "{name}: {code} types {got} for {sign}");
                }
                seen += 1;
            }
        }
    }
    assert!(seen > 350, "{seen} signs");
}

/// Shift held through a word, and a sign in it that the phone has without Shift, or with Chr: the modifiers are down
/// for the signs that need them alone, and Shift is down again for the next letter.
#[test]
fn a_held_shift_is_the_phones_where_the_sign_needs_it() {
    let phone = communicator();
    let layouts = layouts();
    let mut desk = Desk::new(&phone);
    // German: Shift+7 types /, which the phone has alone; Shift+minus types ?, which it has with Shift
    desk.types(&layouts["German"], "AB/CD?_E", Pace::Over);
    assert_eq!(desk.read(), "AB/CD?_E");
}

/// A phone's keys as its edges name them: `name+` down, `name-` up.
fn spelt(phone: &Phone, edges: &[KeyEdge]) -> String {
    let edge = |e: &KeyEdge| format!("{}{}", phone.names[e.key], if e.down { '+' } else { '-' });
    edges.iter().map(edge).collect::<Vec<_>>().join(" ")
}

/// A Mac's Command key does the work of the phone's Ctrl with the letters that a page gives with it, whatever else is
/// held, and has lines of its own; Option with an arrow key goes on by a word. Each is let go of as it is pressed.
#[test]
fn a_macs_command_key_is_the_phones_ctrl() {
    let phone = communicator();
    let mut input = phone.input(&keymap::web_default_text(), Some(OPEN));
    input.set_map(KeyMap::builtin_on(true));
    let mut now = 0;
    let mut press = |held: Option<Code>, code: Code, mods: Mods, typed: Option<char>| {
        for down in [true, false] {
            if let Some(held) = held.filter(|_| down) {
                assert!(input.pc_key(held, Mods::NONE, None, true, false), "{held}");
            }
            let _ = input.pc_key(code, mods, typed.filter(|_| down), down, false);
        }
        for _ in 0..100 {
            now += 5;
            input.tick(now);
        }
        let _ = held.map(|c| input.pc_key(c, Mods::NONE, None, false, false));
        for _ in 0..100 {
            now += 5;
            input.tick(now);
        }
        assert!(!input.any_down(), "{code}: a key stays down");
        spelt(&phone, &input.take_edges())
    };
    let (command, option, shift) = (Mods::META, Mods::OPTION, Some(Code::ShiftLeft));
    let copy = "kb-ctrl+ kb-c+ kb-c- kb-ctrl-";
    for _ in 0..2 {
        assert_eq!(press(None, Code::KeyC, command, Some('c')), copy);
    }
    assert_eq!(press(None, Code::KeyC, command, Some('с')), copy, "Ukrainian");
    assert_eq!(
        press(shift, Code::KeyW, command, Some('Z')),
        "kb-ctrl+ kb-lshift+ kb-z+ kb-z- kb-ctrl- kb-lshift-",
        "French, with Shift"
    );
    assert_eq!(
        press(None, Code::Equal, command, Some('=')),
        "kb-func+ kb-up+ kb-up- kb-func-"
    );
    assert_eq!(
        press(None, Code::ArrowLeft, command, None),
        "kb-func+ kb-stick-left+ kb-stick-left- kb-func-"
    );
    assert_eq!(
        press(shift, Code::ArrowRight, option, None),
        "kb-lshift+ kb-ctrl+ kb-right+ kb-right- kb-ctrl- kb-lshift-"
    );
}

/// The keys that only a computer has press what does their work on the phone, by its own data: the modifiers for it go
/// down before the key and are up after it, those that the person holds stay with it, and a second one in a row is
/// pressed alike. With the phone's Ctrl plus and minus zoom, which is another key's work: Ctrl is up for it.
#[test]
fn home_delete_and_the_zoom_are_the_phones_own_strokes() {
    let phone = communicator();
    let press = |held: &[Code], code: Code, typed: Option<char>| {
        let mut input = phone.input(&keymap::web_default_text(), Some(OPEN));
        let mut now = 0;
        let mut edges = Vec::new();
        let mut step = |input: &mut Input, code: Code, typed: Option<char>, down: bool| {
            assert!(input.pc_key(code, Mods::NONE, typed, down, false), "{code}");
            for _ in 0..100 {
                now += 5;
                input.tick(now);
            }
            edges.extend(input.take_edges());
        };
        for &c in held {
            step(&mut input, c, None, true);
        }
        for _ in 0..2 {
            step(&mut input, code, typed, true);
            step(&mut input, code, None, false);
        }
        for &c in held {
            step(&mut input, c, None, false);
        }
        assert!(!input.any_down(), "{code}: a key stays down");
        spelt(&phone, &edges)
    };
    let twice = |once: &str| format!("{once} {once}");
    let (ctrl, shift) = (Code::ControlLeft, Code::ShiftLeft);
    for (code, key) in [
        (Code::Home, "kb-stick-left"),
        (Code::End, "kb-stick-right"),
        (Code::PageUp, "kb-stick-up"),
        (Code::PageDown, "kb-stick-down"),
    ] {
        let once = format!("kb-func+ {key}+ {key}- kb-func-");
        assert_eq!(press(&[], code, None), twice(&once), "{code}");
    }
    assert_eq!(
        press(&[], Code::Delete, None),
        twice("kb-lshift+ kb-backspace+ kb-backspace- kb-lshift-")
    );
    // the ends of a text, and a selection to one; the modifier held stays down between the two
    let ends = |held: &str| {
        let once = "kb-func+ kb-stick-left+ kb-stick-left- kb-func-";
        format!("{held}+ {once} {once} {held}-")
    };
    assert_eq!(press(&[ctrl], Code::Home, None), ends("kb-ctrl"));
    assert_eq!(press(&[shift], Code::Home, None), ends("kb-lshift"));
    for (code, sign, key) in [
        (Code::Equal, '+', "kb-up"),
        (Code::Equal, '=', "kb-up"),
        (Code::Slash, '-', "kb-down"),
        (Code::NumpadSubtract, '-', "kb-down"),
    ] {
        let once = format!("kb-func+ {key}+ {key}- kb-func-");
        assert_eq!(press(&[ctrl], code, Some(sign)), twice(&once), "{sign}");
    }
}

/// The right Alt is the phone's Chr whatever the computer's layout makes with it: a sign that the phone has is typed, and
/// for any other the phone's own key there gives what it has with Chr, with Shift too the sign over a figure. A layout
/// without AltGr gives no character with it.
#[test]
fn the_right_alt_reaches_the_signs_on_the_phones_keys() {
    let phone = communicator();
    let typed = |shift: bool, code: Code, sign: Option<char>| {
        let mut desk = Desk::new(&phone);
        desk.edge(Code::AltRight, None, true);
        if shift {
            desk.edge(Code::ShiftLeft, None, true);
        }
        desk.edge(code, sign, true);
        desk.edge(code, None, false);
        if shift {
            desk.edge(Code::ShiftLeft, None, false);
        }
        desk.edge(Code::AltRight, None, false);
        desk.run(1000);
        desk.read()
    };
    for (shift, code, signs, want) in [
        // Linux's Ukrainian and Russian layouts give these; none is a Russian layout's on Windows
        (false, Code::KeyE, ['ў', 'є'], "é"),
        (true, Code::KeyE, ['Ў', 'Є'], "É"),
        (true, Code::Digit2, ['’', '‟'], "@"),
        (true, Code::Digit3, ['§', '£'], "#"),
        (false, Code::Digit5, ['‰', '½'], "^"),
        (false, Code::Slash, ['…', '¿'], "\\"),
        (false, Code::Quote, ['э', '´'], "~"),
        (true, Code::BracketLeft, ['‘', '«'], "]"),
        (false, Code::Digit2, ['²', '@'], ""),
    ] {
        let [first, second] = signs;
        let none = typed(shift, code, None);
        assert_eq!(typed(shift, code, Some(first)), want, "{code} {first}");
        if second != '@' {
            assert_eq!(typed(shift, code, Some(second)), want, "{code} {second}");
        }
        // with no character the key goes with Chr all the same
        assert_eq!(none, want, "{code}");
    }
    let phone_edges = |typed: Option<char>| {
        let mut input = phone.input(&keymap::web_default_text(), Some(OPEN));
        let _ = input.pc_key(Code::AltRight, Mods::NONE, None, true, false);
        let _ = input.pc_key(Code::Space, Mods::NONE, typed, true, false);
        spelt(&phone, &input.take_edges())
    };
    // the display's light, by either kind of layout
    for sign in [None, Some(' ')] {
        assert_eq!(phone_edges(sign), "kb-func+ kb-space+");
    }
}

/// The phone's Ctrl with a letter is its command by the letter, and another alphabet's by its place.
#[test]
fn ctrl_with_a_letter_is_the_phones_command() {
    let phone = communicator();
    for (code, sign) in [(Code::KeyZ, 'z'), (Code::KeyY, 'z'), (Code::KeyZ, 'я')] {
        let mut desk = Desk::new(&phone);
        desk.edge(Code::ControlLeft, None, true);
        desk.edge(code, Some(sign), true);
        desk.edge(code, None, false);
        desk.edge(Code::ControlLeft, None, false);
        desk.run(500);
        assert_eq!(desk.read(), "^z", "{code} {sign}");
    }
}

/// A key held repeats in the phone, whose own keyboard does that: one press, down until it is let go, with the modifier
/// it was pressed with.
#[test]
fn a_held_key_is_one_press() {
    let phone = communicator();
    let mut desk = Desk::new(&phone);
    desk.edge(Code::Digit6, Some('-'), true);
    for _ in 0..20 {
        let _ = desk.input.pc_key(Code::Digit6, Mods::NONE, Some('-'), true, true);
        desk.run(35);
    }
    let mut down = desk.paper.down.clone();
    down.sort_unstable();
    let mut want = [phone.key("kb-6"), phone.key("kb-lshift")];
    want.sort_unstable();
    assert_eq!((down.as_slice(), desk.paper.text.as_str()), (want.as_slice(), "-"));
    desk.edge(Code::Digit6, None, false);
    desk.run(200);
    assert_eq!(desk.read(), "-");
}

/// A modifier that was held for nothing doesn't reach the phone, which would keep its Shift for the next letter; Chr
/// alone is a key of its own there and lists the signs.
#[test]
fn a_modifier_pressed_for_nothing_is_not_pressed() {
    let phone = communicator();
    let edges = |keys: &[(Code, Option<char>)]| {
        let mut input = phone.input(&keymap::web_default_text(), Some(OPEN));
        for down in [true, false] {
            for &(code, typed) in keys {
                let _ = input.pc_key(code, Mods::NONE, typed.filter(|_| down), down, false);
            }
        }
        input.tick(1000);
        let edges = input.take_edges();
        edges
            .iter()
            .map(|e| (phone.names[e.key].clone(), e.down))
            .collect::<Vec<_>>()
    };
    assert_eq!(edges(&[(Code::ShiftLeft, None)]), []);
    assert_eq!(edges(&[(Code::ControlLeft, None)]), []);
    assert_eq!(edges(&[(Code::ShiftLeft, None), (Code::Digit3, Some('№'))]), []);
    assert_eq!(edges(&[(Code::AltRight, None), (Code::KeyQ, Some('й'))]), []);
    let chr = "kb-func".to_owned();
    assert_eq!(
        edges(&[(Code::AltRight, None)]),
        [(chr.clone(), true), (chr.clone(), false)]
    );
    // down for Home already, it is let go with the right Alt and not tapped once more
    let stick = "kb-stick-left".to_owned();
    assert_eq!(
        edges(&[(Code::Home, None), (Code::AltRight, None)]),
        [(chr.clone(), true), (stick.clone(), true), (stick, false), (chr, false)]
    );
}

/// Chr moves a while after the press of another key, both ways, and the next key waits for that: a phone slow to take
/// its keys reads Chr as it stands by then.
#[test]
fn chr_moves_apart_from_the_presses() {
    let phone = communicator();
    let [chr, four, x] = ["kb-func", "kb-4", "kb-x"].map(|name| phone.key(name));
    let moves = |press: &dyn Fn(&mut Input)| {
        let mut input = phone.input(&keymap::web_default_text(), Some(OPEN));
        press(&mut input);
        let mut moves = Vec::new();
        for now in 0..1000 {
            input.tick(now);
            moves.extend(input.take_edges().iter().map(|e| (now, e.key, e.down)));
        }
        moves
    };
    let typed = |input: &mut Input, code, sign| {
        for down in [true, false] {
            let _ = input.pc_key(code, Mods::NONE, down.then_some(sign), down, false);
        }
    };
    let drawn = |input: &mut Input, keys: &[(usize, bool)]| {
        for &(key, down) in keys {
            input.pointer(Some(key), down);
        }
    };
    let euro = [(chr, true), (four, true), (four, false), (chr, false)];
    // "€x€": Chr is up before x and down again after it
    let apart = u64::from(phone.typing.as_ref().expect("a keyboard").third_apart_ms);
    let [chr_up, chr_again, end] = [1, 2, 3].map(|n| n * apart);
    let want = [
        (0, chr, true),
        (0, four, true),
        (MIN_HOLD_MS, four, false),
        (chr_up, chr, false),
        (chr_up, x, true),
        (chr_up + MIN_HOLD_MS, x, false),
        (chr_again, chr, true),
        (chr_again, four, true),
        (chr_again + MIN_HOLD_MS, four, false),
        (end, chr, false),
    ];
    let on_the_pc = moves(&|input| {
        for (code, sign) in [(Code::Digit4, '€'), (Code::KeyX, 'x'), (Code::Digit4, '€')] {
            typed(input, code, sign);
        }
    });
    assert_eq!(on_the_pc, want, "typed on the PC");
    let on_the_phone = moves(&|input| {
        drawn(input, &euro);
        drawn(input, &[(x, true), (x, false)]);
        drawn(input, &euro);
    });
    assert_eq!(on_the_phone, want, "pressed on the drawn keyboard");
    // a sign on the one and a letter on the other: the letter waits for the sign's Chr
    let pc_first = moves(&|input| {
        typed(input, Code::Digit4, '€');
        drawn(input, &[(x, true), (x, false)]);
    });
    let phone_first = moves(&|input| {
        drawn(input, &euro);
        typed(input, Code::KeyX, 'x');
    });
    for both in [pc_first, phone_first] {
        let same = both
            .iter()
            .zip(&want)
            .all(|(a, b)| (a.1, a.2) == (b.1, b.2) && a.0.abs_diff(b.0) <= 1);
        assert!(both.len() == 6 && same, "on both: {both:?}");
    }
}

/// What the phone types when a person does `moves` on the drawn keyboard: the keys go down (`+`) and up (`-`), `;`
/// between one moment and the next. The page's commands come `apart` ms after each other, all at once on a slow
/// computer.
fn drawn(phone: &Phone, moves: &str, apart: u64) -> String {
    let mut desk = Desk::new(phone);
    for moment in moves.split(';') {
        for step in moment.split_whitespace() {
            let (name, down) = step.split_at(step.len() - 1);
            desk.input.pointer(Some(phone.key(name)), down == "+");
            desk.gives();
        }
        desk.run(apart);
    }
    desk.run(2000);
    desk.read()
}

/// A tapped Shift, Ctrl or Chr of the drawn keyboard is let go of with the key it was tapped for. Where that key still
/// waits behind quick taps, or for its minimum, the modifier stays down for it, and for no key after it.
#[test]
fn a_drawn_modifier_let_go_with_its_key_is_down_for_it() {
    let phone = communicator();
    let abc = "kb-a+; kb-a-; kb-b+; kb-b-; kb-c+; kb-c-";
    // what the key types with the modifier, and pressed twice while that is held: Chr walks through the signs of a key
    for (modifier, key, sign, twice) in [
        ("kb-lshift", "kb-9", "(", "(("),
        ("kb-func", "kb-s", "š", "ś"),
        ("kb-ctrl", "kb-s", "^s", "^s^s"),
    ] {
        let once = format!("{modifier}+; {key}+; {key}- {modifier}-");
        for apart in [0, 5, 15, 40, 80, 200] {
            let one = drawn(&phone, &format!("{abc}; {once}; kb-d+; kb-d-"), apart);
            assert_eq!(one, format!("abc{sign}d"), "{modifier}, {apart} ms apart");
            // the same again at once: each time down for its own key
            let two = drawn(&phone, &format!("{abc}; {once}; {once}; kb-d+; kb-d-"), apart);
            assert_eq!(two, format!("abc{sign}{sign}d"), "{modifier} twice, {apart} ms apart");
            // two fingers on it: down until the last lets go
            let fingers = format!("{modifier}+; {modifier}+; {key}+; {key}- {modifier}-; {key}+; {key}-; {modifier}-");
            let both = drawn(&phone, &format!("{abc}; {fingers}; kb-d+; kb-d-"), apart);
            assert_eq!(
                both,
                format!("abc{twice}d"),
                "{modifier}, two fingers, {apart} ms apart"
            );
        }
    }
}

/// A drawn key pressed while the PC holds the phone's Shift is a capital, also where it waits behind a quick tap.
#[test]
fn a_drawn_key_is_a_capital_while_the_pc_holds_shift() {
    let phone = communicator();
    for apart in [0, 5, 30, 80, 200] {
        let mut desk = Desk::new(&phone);
        for (name, shift) in [("kb-a", false), ("kb-b", true), ("kb-c", true)] {
            if shift && desk.held.is_empty() {
                desk.hold(&[Code::ShiftLeft]);
            }
            for down in [true, false] {
                desk.input.pointer(Some(phone.key(name)), down);
                desk.gives();
                desk.run(apart);
            }
        }
        desk.run(500);
        desk.hold(&[]);
        desk.run(500);
        assert_eq!(desk.read(), "aBC", "{apart} ms apart");
    }
}

/// The keys that type nothing press the phone's by their place.
#[test]
fn a_key_that_types_nothing_goes_by_its_place() {
    let phone = communicator();
    for (code, typed, name) in [
        (Code::Escape, None, "kb-esc"),
        (Code::Enter, None, "kb-enter"),
        (Code::Tab, None, "kb-tab"),
        (Code::Backspace, None, "kb-backspace"),
        (Code::ArrowLeft, None, "kb-left"),
    ] {
        let mut desk = Desk::new(&phone);
        desk.edge(code, typed, true);
        assert_eq!(desk.paper.down, [phone.key(name)], "{code}");
        desk.edge(code, None, false);
        desk.run(200);
        assert_eq!(desk.read(), "");
    }
}

/// The edges of one press of `code` with `mods`, and whether it was the phone's.
fn press(input: &mut Input, code: Code, mods: Mods, typed: Option<char>) -> (bool, Vec<KeyEdge>) {
    let taken = input.pc_key(code, mods, typed, true, false);
    let _ = input.pc_key(code, mods, None, false, false);
    for ms in 1..=4 {
        input.tick(ms * 100);
    }
    (taken, input.take_edges())
}

/// The phones with number keys, the communicator closed among them. A key of the computer's that types nothing does, with
/// each modifier, what it did with the last release's map, but for the letters, which press nothing by themselves, and
/// the keys that some phones' further keys have now. One that types a figure, `*`, `#` or `+` presses that sign's key
/// wherever it is, and any other sign nothing.
#[test]
fn number_keys_go_by_the_sign_and_every_other_key_as_it_did() {
    let released = "src/emulator/libs/app/ngfxe-app-model/tests/fixtures/keymap-0.4.9.ini";
    let released = ngfxe_testkit::golden::repo_file(released).expect("the last release's key map");
    let released = String::from_utf8(released).expect("text").replace("\r\n", "\n");
    let today = keymap::web_default_text();
    let mods = [
        Mods::NONE,
        Mods::SHIFT,
        Mods::CTRL,
        Mods::ALT,
        Mods::ALT | Mods::SHIFT,
        Mods::CTRL | Mods::ALT,
    ];
    let mut held = 0;
    for phone in every_phone() {
        // a phone without number keys is one of those that came with the keyboard
        if !phone.names.iter().any(|name| name == "5") {
            continue;
        }
        let pose = (phone.poses.len() > 1).then_some(CLOSED);
        let [then, now] = [released.as_str(), today.as_str()].map(|text| phone.input(text, pose));
        let one = |input: &Input, code, mods, typed| press(&mut input.clone(), code, mods, typed);
        for code in W3C_NAMES.iter().map(|n| n.parse::<Code>().expect("a key's name")) {
            let letter = code.to_string().starts_with("Key");
            let arrow = code.to_string().starts_with("Arrow");
            let marks = arrow || [Code::F1, Code::F2].contains(&code);
            let moved = [Code::NumpadAdd, Code::NumpadSubtract, Code::F10, Code::ContextMenu].contains(&code);
            for mods in mods {
                let key = KeySpec::new(code, mods);
                let place = one(&now, code, mods, None);
                let edit = phone.names.iter().position(|name| name == "edit");
                if arrow && mods == Mods::ALT {
                    assert_eq!(place, one(&now, code, Mods::NONE, None), "{}: {key}", phone.product);
                } else if let Some(edit) = edit.filter(|_| marks && mods == Mods::SHIFT) {
                    let down = |k: &KeyEdge| k.key == edit && k.down;
                    assert!(place.0 && place.1.first().is_some_and(down), "{}: {key}", phone.product);
                } else if letter && mods != Mods::ALT {
                    assert_eq!(place, (false, Vec::new()), "{}: {key}", phone.product);
                } else if !letter && !moved {
                    assert_eq!(place, one(&then, code, mods, None), "{}: {key}", phone.product);
                }
                for sign in "0123456789*#".chars() {
                    let (taken, edges) = one(&now, code, mods, Some(sign));
                    let k = phone.key(&sign.to_string());
                    let press = [true, false].map(|down| KeyEdge { key: k, down });
                    assert_eq!(
                        (taken, edges.as_slice()),
                        (true, press.as_slice()),
                        "{}: {sign}",
                        phone.product
                    );
                }
                let (taken, edges) = one(&now, code, mods, Some('+'));
                let plus = phone.strokes.iter().find(|s| s.name == "plus");
                assert_eq!(taken, plus.is_some());
                assert_eq!(
                    edges.len(),
                    plus.map_or(0, |s| 2 * usize::from(s.times)),
                    "{}",
                    phone.product
                );
                for sign in ['a', '@', 'й', ACCENT] {
                    assert_eq!(
                        one(&now, code, mods, Some(sign)),
                        (false, Vec::new()),
                        "{}: {sign}",
                        phone.product
                    );
                }
            }
        }
        held += 1;
    }
    assert!(held >= 15, "{held} phones");
}

/// The phone's table is a keyboard: its modifiers type nothing, and each sign is on one key.
#[test]
fn the_table_has_each_sign_once() {
    let typing = communicator().typing.expect("a keyboard");
    let signs = |k: &KeySigns| {
        let one = [Some(k.alone), k.shift].into_iter().flatten();
        one.chain(k.third.chars()).chain(k.both.chars()).collect::<Vec<_>>()
    };
    let mut all: Vec<char> = typing.keys.iter().flat_map(signs).collect();
    let count = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), count);
    assert!(!typing.keys.iter().any(|k| typing.is_modifier(k.key)));
}
