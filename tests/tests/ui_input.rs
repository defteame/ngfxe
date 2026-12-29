// SPDX-License-Identifier: MPL-2.0

//! What a person does at the PC, as the phone's key edges (`ngfxe_app_model::input`, the core's driver's translator).
//! A synthetic stream of PC key, pointer, menu and focus events goes in; the edges the session would get come out as a
//! log (`lsk+ lsk- charger+ …`), checked against the rules on both boards' key sets with the built-in key map: an OS
//! auto-repeat or a second down is not a second press; a key held by several things goes down and up once; a release
//! goes where its press went, whatever the modifiers; a plug is one "down" per press, never an up; losing the keyboard
//! lets go of everything held; a menu's timed hold runs in machine time; a snapshot's "forget" tells the phone nothing.
//! Each pointer holds its own key, as the functions below check. Digits typed fast are all read, on every phone and
//! however far it is behind, also by software that reads one key at a time.

use std::collections::BTreeSet;

use ngfxe_app_model::input::{Input, KeyEdge, KeyKind, MIN_GAP_MS, MIN_HOLD_MS};
use ngfxe_app_model::keycode::{Code, KeySpec, Mods};
use ngfxe_app_model::keymap::{Entry, KeyMap, parse, web_default_text};
use ngfxe_app_proto::face::Face;
use ngfxe_app_shell::face;

struct Rig {
    input: Input,
    names: Vec<String>,
    map: KeyMap,
    /// The machine's time, milliseconds, as the translator was last told it.
    t: u64,
}

impl Rig {
    /// The window's view of a board: names, and which are plugs.
    fn new(board_id: &str) -> Rig {
        let facts = ngfxe_catalogue::card::board_card(board_id).unwrap();
        let face = face::face_of(&facts, None, "");
        // the built-in map with a person's lines for keys that the menus have
        let own = "[keys]\nC = charger\nP = power\nH = #\nNumpadSubtract = end\n";
        let map = parse(&format!("{}\n{own}", web_default_text()), None, false).map;
        let input = Input::new(&face.name_refs(), &face.kinds, map.clone());
        Rig {
            input,
            names: face.names,
            map,
            t: 0,
        }
    }

    /// The machine's time at `t` ms.
    fn at(&mut self, t: u64) {
        self.t = t;
        self.input.tick(t);
    }

    /// `ms` more of the machine's time.
    fn run(&mut self, ms: u64) {
        self.at(self.t + ms);
    }

    /// A slice long enough for the current minimum to pass.
    fn settle(&mut self) {
        self.run(MIN_HOLD_MS + MIN_GAP_MS);
    }

    fn log(&mut self) -> String {
        let edges = self.input.take_edges();
        edges
            .iter()
            .map(|e| format!("{}{}", self.names[e.key], if e.down { "+" } else { "-" }))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn kd(&mut self, c: Code, m: Mods) {
        let _ = self.input.pc_key(c, m, None, true, false);
    }

    fn kr(&mut self, c: Code, m: Mods) {
        let _ = self.input.pc_key(c, m, None, true, true);
    }

    fn ku(&mut self, c: Code, m: Mods) {
        let _ = self.input.pc_key(c, m, None, false, false);
    }

    fn key(&self, name: &str) -> usize {
        self.input.key(name).unwrap()
    }
}

const N: Mods = Mods::NONE;

fn repeat_is_one_press(r: &mut Rig) {
    let _ = r.log();
    r.kd(Code::F1, N);
    for _ in 0..25 {
        r.kr(Code::F1, N); // the OS repeating a held key
    }
    r.kd(Code::F1, N); // a down without the flag
    r.ku(Code::F1, N);
    assert!(r.input.is_down(r.key("lsk")));
    r.run(MIN_HOLD_MS);
    assert_eq!(r.log(), "lsk+ lsk-");
    assert_eq!(r.input.n_repeats_dropped, 26);
    r.run(MIN_GAP_MS);
}

fn many_holders(r: &mut Rig) {
    let _ = r.log();
    let lsk = r.key("lsk");
    r.kd(Code::Enter, N); // Enter and F1 are both lsk
    r.kd(Code::F1, N);
    r.input.pointer(Some(lsk), true); // and the mouse on it
    r.settle();
    r.ku(Code::Enter, N);
    r.ku(Code::F1, N);
    assert!(r.input.is_down(lsk));
    r.input.pointer(Some(lsk), false);
    assert_eq!(r.log(), "lsk+ lsk-");
    assert!(!r.input.is_down(lsk));
}

fn release_follows_press(r: &mut Rig) {
    // with Shift+F3 = rsk added: press Shift+F3, let Shift go, then F3 -- the release is rsk's, not send's
    let mut m = r.map.clone();
    m.entries.push(Entry {
        key: KeySpec::new(Code::F3, Mods::SHIFT),
        target: "rsk".into(),
        line: 999,
        own: false,
    });
    r.input.set_map(m);
    let _ = r.log();
    let _ = r.input.pc_key(Code::ShiftLeft, N, None, true, false); // Shift: no key
    r.kd(Code::F3, Mods::SHIFT);
    r.ku(Code::ShiftLeft, N);
    r.ku(Code::F3, N);
    // Shift alone falls back to the key's own line: Shift+5 is 5
    r.kd(Code::Digit5, Mods::SHIFT);
    r.ku(Code::Digit5, N);
    // Ctrl with a key that has no Ctrl+ line presses nothing
    assert!(!r.input.pc_key(Code::Digit5, Mods::CTRL, None, true, false));
    r.ku(Code::Digit5, Mods::CTRL);
    r.run(MIN_HOLD_MS);
    assert!(r.input.is_down(r.key("5")));
    r.run(MIN_HOLD_MS);
    assert_eq!(r.log(), "rsk+ rsk- 5+ 5-");
    r.input.set_map(r.map.clone());
}

fn plugs(r: &mut Rig) {
    let _ = r.log();
    r.kd(Code::KeyC, N); // the charger in
    r.kr(Code::KeyC, N);
    r.ku(Code::KeyC, N);
    r.kd(Code::KeyC, N); // and out: the session flips it
    r.ku(Code::KeyC, N);
    let sim = r.key("simout");
    r.input.pointer(Some(sim), true);
    r.input.pointer(Some(sim), false);
    let headset = r.key("headset");
    r.input.hold(headset, 1500);
    r.at(5000);
    assert_eq!(r.log(), "charger+ charger+ simout+ headset+");
    // the headset's button is a key, held while held
    r.kd(Code::KeyK, Mods::ALT);
    r.ku(Code::KeyK, Mods::ALT);
    r.run(MIN_HOLD_MS);
    assert_eq!(r.log(), "hook+ hook-");
}

fn focus_lost(r: &mut Rig) {
    let _ = r.log();
    r.kd(Code::Digit2, N);
    r.kd(Code::ArrowUp, N);
    let end = r.key("end");
    r.input.pointer(Some(end), true);
    r.input.focus_lost();
    // the releases went to another window: these are ignored
    r.ku(Code::Digit2, N);
    r.ku(Code::ArrowUp, N);
    // each was down for a moment alone: the phone still reads it
    assert_eq!(r.log(), "2+ up+ end+");
    r.settle();
    assert_eq!(
        r.log().split(' ').collect::<BTreeSet<_>>(),
        BTreeSet::from(["2-", "up-", "end-"])
    );
    assert!(!r.input.any_down());
    // back with the key still held: its repeats are not a press
    r.kr(Code::Digit2, N);
    r.kr(Code::Digit2, N);
    r.ku(Code::Digit2, N);
    assert_eq!(r.log(), "");
}

fn timed_hold(r: &mut Rig) {
    let _ = r.log();
    let pw = r.key("power");
    r.at(10_000);
    r.input.hold(pw, 1500); // Phone > Hold the power key
    r.at(10_500);
    r.at(10_500); // paused: time stands still
    r.at(11_499);
    assert!(r.input.is_down(pw));
    r.kd(Code::KeyP, N); // the P key too, meanwhile
    r.at(11_500); // the menu's hold ends ...
    assert!(r.input.is_down(pw)); // ... P still holds it
    r.ku(Code::KeyP, N);
    assert_eq!(r.log(), "power+ power-");
}

fn forget(r: &mut Rig) {
    let _ = r.log();
    r.kd(Code::Digit7, N);
    let pw = r.key("power");
    r.input.hold(pw, 1500);
    assert_eq!(r.log(), "7+ power+");
    r.input.forget(); // a snapshot was restored
    r.at(1 << 30);
    r.ku(Code::Digit7, N);
    assert_eq!(r.log(), "");
    assert!(!r.input.is_down(r.key("7")));
}

fn unmapped(r: &mut Rig) {
    let _ = r.log();
    assert!(!r.input.pc_key(Code::KeyQ, N, None, true, false)); // not the phone's
    assert!(!r.input.pc_key(Code::KeyQ, N, None, false, false));
    assert!(r.input.pc_key(Code::KeyH, N, None, true, false)); // #
    assert!(r.input.pc_key(Code::KeyH, N, None, false, false));
    r.input.pointer(Some(999), true); // off any key
    r.input.pointer(Some(999), false);
    r.input.pointer(None, false);
    r.run(MIN_HOLD_MS);
    assert_eq!(r.log(), "#+ #-");
}

/// Two fingers on two keys (2 and 9: another row and another column of the keypad) hold both; each lets go by its own
/// release, the last pressed first.
fn two_keys_by_two_pointers(r: &mut Rig) {
    let _ = r.log();
    let (two, nine) = (r.key("2"), r.key("9"));
    r.input.pointer(Some(two), true);
    r.input.pointer(Some(nine), true);
    assert!(r.input.is_down(two) && r.input.is_down(nine));
    assert_eq!(r.input.keys_down().len(), 2);
    r.settle();
    r.input.pointer(Some(nine), false);
    assert!(r.input.is_down(two));
    r.input.pointer(Some(two), false);
    assert_eq!(r.log(), "2+ 9+ 9- 2-");
    assert!(!r.input.any_down());
    r.settle();
}

/// Two pointers on one key (a finger and the mouse): one down edge, and the key held until the last lets go.
fn one_key_by_two_pointers(r: &mut Rig) {
    let _ = r.log();
    let five = r.key("5");
    r.input.pointer(Some(five), true); // a finger
    r.input.pointer(Some(five), true); // and the mouse
    r.settle();
    r.input.pointer(Some(five), false); // the finger lifts
    assert!(r.input.is_down(five));
    assert_eq!(r.log(), "5+");
    r.input.pointer(Some(five), false); // the mouse's button up
    r.input.pointer(Some(five), false); // a stray second release: nothing to let go
    assert_eq!(r.log(), "5-");
    r.settle();
}

/// The first pressed let go first: the other stays held.
fn release_out_of_order(r: &mut Rig) {
    let _ = r.log();
    let (up, select) = (r.key("up"), r.key("lsk"));
    r.input.pointer(Some(up), true);
    r.input.pointer(Some(select), true);
    r.settle();
    r.input.pointer(Some(up), false);
    assert!(!r.input.is_down(up));
    assert!(r.input.is_down(select));
    r.input.pointer(Some(select), false);
    assert_eq!(r.log(), "up+ lsk+ up- lsk-");
    r.settle();
}

/// The window loses the keyboard with a PC key and two pointers' keys held: the keyboard's key is let go, then the
/// pointers' (in the keys' order); the pointers' later releases do nothing.
fn focus_lost_with_two_held(r: &mut Rig) {
    let _ = r.log();
    let (two, nine) = (r.key("2"), r.key("9"));
    r.kd(Code::Digit5, N);
    r.input.pointer(Some(nine), true);
    r.input.pointer(Some(two), true);
    assert_eq!(r.log(), "5+ 9+ 2+");
    r.settle();
    r.input.focus_lost();
    assert_eq!(r.log(), "5- 2- 9-");
    r.input.pointer(Some(two), false);
    r.input.pointer(Some(nine), false);
    r.ku(Code::Digit5, N);
    r.settle();
    assert_eq!(r.log(), "");
}

/// A plug key under one finger while another holds a key: the plug is its one press, the held key stays down through
/// it and is let go by its own finger.
fn plug_under_a_finger_beside_a_held_key(r: &mut Rig) {
    let _ = r.log();
    let (end, charger) = (r.key("end"), r.key("charger"));
    r.input.pointer(Some(end), true);
    r.input.pointer(Some(charger), true);
    r.input.pointer(Some(charger), false);
    r.settle();
    assert!(r.input.is_down(end));
    r.input.pointer(Some(end), false);
    assert_eq!(r.log(), "end+ charger+ end-");
    r.settle();
}

/// A release naming no key (as a page holding one key at a time sends it) lets go of every pointer's key; a PC key
/// holding one of them keeps it down.
fn release_naming_no_key(r: &mut Rig) {
    let _ = r.log();
    let (two, nine) = (r.key("2"), r.key("9"));
    r.input.pointer(Some(nine), true);
    r.input.pointer(Some(two), true);
    r.kd(Code::Digit9, N);
    r.settle();
    r.input.pointer(None, false);
    assert!(r.input.is_down(nine));
    r.ku(Code::Digit9, N);
    assert_eq!(r.log(), "9+ 2+ 2- 9-");
    r.settle();
}

/// A quick pointer tap is held for the minimum machine time. A long press lasts as long as it is held.
fn quick_tap_held_its_minimum(r: &mut Rig) {
    r.settle();
    let _ = r.log();
    let five = r.key("5");
    r.input.pointer(Some(five), true);
    r.input.pointer(Some(five), false);
    r.run(MIN_HOLD_MS - 1);
    r.run(0); // paused: the machine's time stands still, and the key stays down
    assert!(r.input.is_down(five));
    assert_eq!(r.log(), "5+");
    r.run(1);
    assert_eq!(r.log(), "5-");
    r.settle();
    r.input.pointer(Some(five), true);
    r.run(3_000);
    assert!(r.input.is_down(five));
    r.input.pointer(Some(five), false);
    assert_eq!(r.log(), "5+ 5-");
    r.settle();
}

/// Multi-tap's 2-2 by two quick taps is two presses, the second after the first's minimum and the gap: never one press
/// held, never two down edges with no up between.
fn quick_double_tap_two_presses(r: &mut Rig) {
    r.settle();
    let _ = r.log();
    let two = r.key("2");
    let t0 = r.t;
    r.input.pointer(Some(two), true);
    r.run(10);
    r.input.pointer(Some(two), false);
    r.run(10);
    r.input.pointer(Some(two), true); // waits: the key is down for the first's minimum
    r.run(10);
    r.input.pointer(Some(two), false);
    assert_eq!(r.log(), "2+");
    r.at(t0 + MIN_HOLD_MS);
    assert_eq!(r.log(), "2-");
    r.at(t0 + MIN_HOLD_MS + MIN_GAP_MS);
    assert_eq!(r.log(), "2+");
    r.at(t0 + 2 * MIN_HOLD_MS + MIN_GAP_MS);
    assert_eq!(r.log(), "2-");
    r.settle();
}

/// A whole session's worth of input, as one stream: dial 5, 5, call, hang up, with the keyboard and the mouse mixed,
/// a repeat storm, and the charger.
fn stream(r: &mut Rig) {
    let _ = r.log();
    let send = r.key("send");
    r.kd(Code::Numpad5, N);
    r.ku(Code::Numpad5, N);
    r.kd(Code::Digit5, N);
    for _ in 0..10 {
        r.kr(Code::Digit5, N);
    }
    r.ku(Code::Digit5, N);
    r.run(MIN_HOLD_MS);
    r.run(MIN_GAP_MS);
    r.run(MIN_HOLD_MS);
    r.input.pointer(Some(send), true); // the green key, clicked
    r.input.pointer(Some(send), false);
    r.settle(); // held its minimum of the machine's time
    r.kd(Code::F4, N); // F4: end
    r.kd(Code::NumpadSubtract, N); // NumpadSubtract: end too, while F4 is held
    r.ku(Code::F4, N);
    r.ku(Code::NumpadSubtract, N);
    r.run(MIN_HOLD_MS);
    r.kd(Code::KeyC, N); // C: the charger
    r.ku(Code::KeyC, N);
    assert_eq!(r.log(), "5+ 5- 5+ 5- send+ send- end+ end- charger+");
}

#[test]
fn the_rules_on_both_boards() {
    for id in ["rh20-0901", "rm37"] {
        let mut r = Rig::new(id);
        assert!(r.names.len() >= 20);
        repeat_is_one_press(&mut r);
        many_holders(&mut r);
        release_follows_press(&mut r);
        plugs(&mut r);
        focus_lost(&mut r);
        timed_hold(&mut r);
        forget(&mut r);
        unmapped(&mut r);
        stream(&mut r);
        two_keys_by_two_pointers(&mut r);
        one_key_by_two_pointers(&mut r);
        release_out_of_order(&mut r);
        focus_lost_with_two_held(&mut r);
        plug_under_a_finger_beside_a_held_key(&mut r);
        release_naming_no_key(&mut r);
        quick_tap_held_its_minimum(&mut r);
        quick_double_tap_two_presses(&mut r);
    }
}

/// A synthetic `NumpadMultiply` press (the page names keys by their W3C `KeyboardEvent.code`) produces `*` through the
/// key map and the translator. The web app's own check is `web_app.rs`'s `numpad_multiply_presses_star_in_the_app`.
#[test]
fn numpad_multiply_is_star() {
    for id in ngfxe_catalogue::CATALOGUE.boards().map(|b| b.id) {
        let facts = ngfxe_catalogue::card::board_card(id).unwrap();
        let face = face::face_of(&facts, None, "");
        if face.key("*").is_none() {
            continue;
        }
        let mut input = Input::new(&face.name_refs(), &face.kinds, KeyMap::builtin());
        assert_eq!(
            ngfxe_app_model::keycode::code_named("NumpadMultiply").map(|(c, _)| c),
            Some(Code::NumpadMultiply)
        );
        assert!(input.pc_key(Code::NumpadMultiply, Mods::NONE, None, true, false));
        let edges = input.take_edges();
        assert_eq!(edges.len(), 1);
        assert_eq!(face.names[edges[0].key], "*", "{id}");
        assert!(edges[0].down);
        assert_eq!(face.kinds[edges[0].key], KeyKind::Press);
    }
}

/// Every board's face with a key for each digit, and its id.
fn faces_with_digits() -> Vec<(&'static str, Face)> {
    let mut faces = Vec::new();
    for id in ngfxe_catalogue::CATALOGUE.boards().map(|b| b.id) {
        let face = face::face_of(&ngfxe_catalogue::card::board_card(id).unwrap(), None, "");
        if DIGITS.iter().all(|(name, _)| face.key(name).is_some()) {
            faces.push((id, face));
        }
    }
    faces
}

const DIGITS: [(&str, Code); 9] = [
    ("1", Code::Digit1),
    ("2", Code::Digit2),
    ("3", Code::Digit3),
    ("4", Code::Digit4),
    ("5", Code::Digit5),
    ("6", Code::Digit6),
    ("7", Code::Digit7),
    ("8", Code::Digit8),
    ("9", Code::Digit9),
];

/// The translator as the driver makes it for a phone.
fn input_of(face: &Face) -> Input {
    Input::new(&face.name_refs(), &face.kinds, KeyMap::builtin()).one_at_a_time(face.one_at_a_time)
}

/// The phone's software: it reads each press, or where it reads one key at a time none that comes while another key is
/// down.
#[derive(Default)]
struct Software {
    one_at_a_time: bool,
    down: Vec<usize>,
    read: Vec<usize>,
}

impl Software {
    fn take(&mut self, edges: &[KeyEdge]) {
        for e in edges {
            if !e.down {
                self.down.retain(|k| *k != e.key);
                continue;
            }
            if !self.one_at_a_time || self.down.is_empty() {
                self.read.push(e.key);
            }
            self.down.push(e.key);
        }
    }
}

/// The digits 1 to 9 as a fast typist's hands give them, one each `apart` ms by the clock on the wall and each still
/// down when the next is pressed, on a phone that runs at `percent` of real time (0: paused): what its software reads.
fn typed_fast(face: &Face, by_finger: bool, percent: u64, apart: u64) -> String {
    let mut input = input_of(face);
    let mut software = Software {
        one_at_a_time: face.one_at_a_time.is_some(),
        ..Software::default()
    };
    let mut hands = Vec::new();
    for ((name, code), at) in DIGITS.iter().zip((1..).map(|n| n * apart)) {
        hands.extend([(at, name, *code, true), (at + apart * 4 / 3, name, *code, false)]);
    }
    hands.sort_by_key(|(at, ..)| *at);
    let mut now = 0;
    for (at, name, code, down) in hands {
        while now + 10 <= at * percent / 100 {
            now += 10;
            input.tick(now);
            software.take(&input.take_edges());
        }
        if by_finger {
            input.pointer(face.key(name), down);
        } else {
            let _ = input.pc_key(code, N, None, down, false);
        }
        software.take(&input.take_edges());
    }
    for _ in 0..200 {
        now += 10;
        input.tick(now);
        software.take(&input.take_edges());
    }
    assert!(!input.any_down() && software.down.is_empty(), "a key stays down");
    software.read.iter().map(|k| face.names[*k].as_str()).collect()
}

/// A number typed fast is read whole: by the PC's keys and by two thumbs on the drawn ones, in real time, on a slow
/// device and while the phone is paused.
#[test]
fn digits_typed_fast_are_all_read() {
    let faces = faces_with_digits();
    assert!(
        faces.iter().any(|(_, f)| f.one_at_a_time.is_some()) && faces.iter().any(|(_, f)| f.one_at_a_time.is_none())
    );
    for (id, face) in &faces {
        for by_finger in [false, true] {
            for percent in [0, 10, 40, 100] {
                for apart in [30, 60, 120, 200] {
                    let read = typed_fast(face, by_finger, percent, apart);
                    assert_eq!(
                        read, "123456789",
                        "{id}: {percent} %, {apart} ms, by finger: {by_finger}"
                    );
                }
            }
        }
    }
}

/// On a phone that reads one key at a time a key let go for the next is up for good, whoever still holds it, and one
/// held for longer than a short press stays down: the other is the phone's to leave unread. A phone that reads both
/// has both.
#[test]
fn a_held_key_stays_held() {
    for (id, face) in &faces_with_digits() {
        let (four, five) = (face.key("4").unwrap(), face.key("5").unwrap());
        for by_finger in [false, true] {
            let mut input = input_of(face);
            let mut now = 0;
            let mut give = |input: &mut Input, key: usize, down: bool, then_ms: u64| {
                if by_finger {
                    input.pointer(Some(key), down);
                } else {
                    let _ = input.pc_key(
                        if key == four { Code::Digit4 } else { Code::Digit5 },
                        N,
                        None,
                        down,
                        false,
                    );
                }
                now += then_ms;
                input.tick(now);
            };
            give(&mut input, four, true, 100);
            give(&mut input, five, true, 2_000);
            let one = face.one_at_a_time;
            assert_eq!(input.is_down(four), one.is_none(), "{id}");
            assert!(input.is_down(five), "{id}");
            give(&mut input, four, false, 100);
            assert!(!input.is_down(four) && input.is_down(five), "{id}");
            give(&mut input, five, false, 100);
            assert!(!input.any_down(), "{id}");
            // held: longer than a short press
            give(&mut input, four, true, one.map_or(2_000, u64::from));
            give(&mut input, five, true, 100);
            assert!(input.is_down(four) && input.is_down(five), "{id}");
            give(&mut input, five, false, 100);
            assert!(input.is_down(four) && !input.is_down(five), "{id}");
            give(&mut input, four, false, 100);
            assert!(!input.any_down(), "{id}");
        }
    }
}
