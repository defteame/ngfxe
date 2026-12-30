// SPDX-License-Identifier: MPL-2.0

//! Random hands on every phone's keys: the computer's keyboard, the mouse and two fingers press the same few keys at
//! once, crosswise too, held and tapped, and now and then the browser's window loses the keyboard with keys down. The
//! translator (`ngfxe_app_model::input`) keeps one order for all of them: every press reaches the phone once, and in the
//! end no key is down and nothing waits.
//!
//! What a phone's keys are comes from `@ngfxe/core`'s `key-faces.json`, as in `ui_typing.rs`.

use ngfxe_app_model::input::{Input, KeyKind};
use ngfxe_app_model::keycode::{Code, Mods};
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::stroke::Stroke;
use ngfxe_app_model::typing::Typing;

/// How often the hands play on each phone, for each way its software may read keys. With one order for the computer's
/// keys and another for the pointers, every phone lost presses within these, and on most a key stayed down for good.
const ROUNDS: usize = 600;

/// Numbers that look random, the same in every run (a xorshift).
struct Dice(u64);

impl Dice {
    /// One below `n`.
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).expect("a small number")
    }

    /// One of `of`.
    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.roll(of.len())]
    }
}

/// A key of the computer's, what it types without and with Shift, and the phone's key for both.
type Typed = (Code, [char; 2], &'static str);

/// On number keys two of the computer's keys press each of the phone's.
const ON_NUMBERS: [Typed; 6] = [
    (Code::Digit2, ['2'; 2], "2"),
    (Code::Digit5, ['5'; 2], "5"),
    (Code::Digit9, ['9'; 2], "9"),
    (Code::Numpad2, ['2'; 2], "2"),
    (Code::Numpad5, ['5'; 2], "5"),
    (Code::Numpad9, ['9'; 2], "9"),
];

const ON_LETTERS: [Typed; 3] = [
    (Code::KeyG, ['g', 'G'], "kb-g"),
    (Code::KeyH, ['h', 'H'], "kb-h"),
    (Code::KeyL, ['l', 'L'], "kb-l"),
];

/// A phone, by its keys.
struct Phone {
    product: String,
    names: Vec<String>,
    kinds: Vec<KeyKind>,
    typing: Option<Typing>,
    strokes: Vec<Stroke>,
    /// The keys a person reaches with the keyboard open, on a phone that has one.
    open: Option<Vec<usize>>,
}

fn every_phone() -> Vec<Phone> {
    let file = ngfxe_testkit::golden::repo_file("src/emulator/libs/app/ngfxe-core/src/generated/key-faces.json");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&file.expect("key-faces.json")).expect("JSON");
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
        open: r
            .get("typing")
            .and_then(|_| r["poses"].as_array()?.last())
            .map(|p| serde_json::from_value(p["keys"].clone()).expect("key numbers")),
    };
    rows.iter().map(phone).collect()
}

impl Phone {
    /// Its translator, as the driver makes it.
    fn input(&self, one_at_a_time: Option<u32>) -> Input {
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let mut input = Input::new(&names, &self.kinds, KeyMap::builtin())
            .typed_on(self.typing.clone())
            .that_does(self.strokes.clone())
            .one_at_a_time(one_at_a_time);
        input.set_reached(self.open.as_deref());
        input
    }

    /// The computer's keys that the hands press, those with a key on this phone.
    fn typed(&self) -> Vec<Typed> {
        let all: &[Typed] = if self.open.is_some() { &ON_LETTERS } else { &ON_NUMBERS };
        all.iter().copied().filter(|t| self.key(t.2).is_some()).collect()
    }

    fn key(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }
}

/// Two people's hands on one phone.
struct Hands<'a> {
    phone: &'a Phone,
    input: Input,
    now: u64,
    /// The computer's keys down, each with the phone's key it presses (`None`: a modifier, an arrow or Home).
    pc: Vec<(Code, Option<usize>)>,
    /// The phone's key under each pointer that is down.
    pointers: Vec<usize>,
    /// Each phone key's presses: those that found nobody on the key, and all of them.
    fewest: Vec<usize>,
    most: Vec<usize>,
    /// How often the phone saw each key go down.
    seen: Vec<usize>,
    /// What the hands did, for a failure's text.
    story: String,
}

impl<'a> Hands<'a> {
    fn on(phone: &'a Phone, one_at_a_time: Option<u32>) -> Hands<'a> {
        let n = phone.names.len();
        Hands {
            phone,
            input: phone.input(one_at_a_time),
            now: 0,
            pc: Vec::new(),
            pointers: Vec::new(),
            fewest: vec![0; n],
            most: vec![0; n],
            seen: vec![0; n],
            story: format!("{}, one key at a time {one_at_a_time:?}:", phone.product),
        }
    }

    /// `ms` of the machine's time in slices of `slice`.
    fn run(&mut self, ms: u64, slice: u64) {
        let until = self.now + ms;
        while self.now < until {
            self.now = until.min(self.now + slice);
            self.input.tick(self.now);
        }
        self.look();
    }

    fn look(&mut self) {
        for e in self.input.take_edges() {
            self.seen[e.key] += usize::from(e.down);
        }
    }

    fn pressed(&mut self, k: usize) {
        let free = !self.pointers.contains(&k) && self.pc.iter().all(|p| p.1 != Some(k));
        self.fewest[k] += usize::from(free);
        self.most[k] += 1;
    }

    fn point(&mut self, k: usize) {
        self.pressed(k);
        self.input.pointer(Some(k), true);
        self.pointers.push(k);
        self.story += &format!(" [{}]+", self.phone.names[k]);
    }

    fn lift(&mut self, at: usize) {
        let k = self.pointers.swap_remove(at);
        self.input.pointer(Some(k), false);
        self.story += &format!(" [{}]-", self.phone.names[k]);
    }

    fn mods(&self) -> Mods {
        let shift = self.pc.iter().any(|p| p.0 == Code::ShiftLeft);
        if shift { Mods::SHIFT } else { Mods::NONE }
    }

    /// The computer's key `code` goes down; it types `sign`, and presses the phone's key `k`.
    fn press(&mut self, code: Code, sign: Option<char>, k: Option<usize>) {
        if self.pc.iter().any(|p| p.0 == code) {
            return;
        }
        if let Some(k) = k {
            self.pressed(k);
        }
        let taken = self.input.pc_key(code, self.mods(), sign, true, false);
        assert!(taken || k.is_none(), "{code:?} is not the phone's:{}", self.story);
        self.pc.push((code, k));
        self.story += &format!(" {code:?}+");
    }

    fn type_key(&mut self, (code, signs, name): Typed) {
        let sign = signs[usize::from(self.mods() == Mods::SHIFT)];
        self.press(code, Some(sign), self.phone.key(name));
    }

    fn let_go(&mut self, at: usize) {
        let (code, _) = self.pc.swap_remove(at);
        let _ = self.input.pc_key(code, self.mods(), None, false, false);
        self.story += &format!(" {code:?}-");
    }

    /// The window loses the keyboard. What was down is let go in another window, or here once this one is back.
    fn elsewhere(&mut self, late: bool) {
        self.input.focus_lost();
        self.story += if late { " elsewhere, back" } else { " elsewhere" };
        let (pc, pointers) = (std::mem::take(&mut self.pc), std::mem::take(&mut self.pointers));
        if late {
            for (code, _) in pc {
                let _ = self.input.pc_key(code, Mods::NONE, None, false, false);
            }
            for k in pointers {
                self.input.pointer(Some(k), false);
            }
        }
    }

    /// What the hands do next.
    fn act(&mut self, typed: &[Typed], dice: &mut Dice) {
        let key = dice.one(typed);
        match dice.roll(15) {
            0..3 if self.pointers.len() < 3 => self.point(self.phone.key(key.2).expect("a key of the phone's")),
            3 | 4 if !self.pointers.is_empty() => self.lift(dice.roll(self.pointers.len())),
            5..8 if self.pc.len() < 4 => self.type_key(key),
            8 | 9 if !self.pc.is_empty() => self.let_go(dice.roll(self.pc.len())),
            10 => self.press(dice.one(&[Code::ShiftLeft, Code::AltRight]), None, None),
            11 => self.press(dice.one(&[Code::ArrowLeft, Code::ArrowDown, Code::Home]), None, None),
            12 if dice.roll(3) == 0 => self.elsewhere(dice.roll(2) == 0),
            _ => {
                let ms = dice.one(&[5, 16, 30, 61, 200, 800]);
                self.run(ms, 10);
                self.story += &format!(" {ms}ms");
            }
        }
        self.look();
    }

    /// Everything is let go, and the phone gets the time for what waits.
    fn rest(&mut self) {
        while !self.pointers.is_empty() {
            self.lift(0);
        }
        while !self.pc.is_empty() {
            self.let_go(0);
        }
        self.run(15_000, 50);
        assert!(
            !self.input.any_down(),
            "down {:?}: {}",
            self.input.keys_down(),
            self.story
        );
    }

    /// No press of the keys `typed` was lost, and none came twice.
    fn count(&self, typed: &[Typed]) {
        for k in typed.iter().filter_map(|t| self.phone.key(t.2)) {
            let (seen, fewest, most) = (self.seen[k], self.fewest[k], self.most[k]);
            assert!(
                (fewest..=most).contains(&seen),
                "{} {seen} times of {fewest} to {most}: {}",
                self.phone.names[k],
                self.story
            );
        }
    }

    /// The next press of key `typed` arrives, by a pointer and by the computer's key.
    fn next(&mut self, typed: Typed) {
        let k = self.phone.key(typed.2).expect("a key of the phone's");
        for by_pointer in [true, false] {
            let before = self.seen.clone();
            if by_pointer {
                self.point(k);
            } else {
                self.type_key(typed);
            }
            self.run(100, 10);
            assert!(self.input.is_down(k), "not down: {}", self.story);
            if by_pointer {
                self.lift(0);
            } else {
                self.let_go(0);
            }
            self.run(100, 10);
            let others = (0..before.len()).filter(|j| self.seen[*j] != before[*j] + usize::from(*j == k));
            assert!(!self.input.any_down() && others.count() == 0, "{}", self.story);
        }
    }
}

#[test]
fn random_hands_lose_no_key() {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let phones = every_phone();
    assert!(phones.iter().any(|p| p.open.is_some()), "a phone with a keyboard");
    for phone in &phones {
        let typed = phone.typed();
        if typed.is_empty() {
            continue;
        }
        // the file doesn't say which software reads one key at a time; none with a keyboard does
        let ways: &[Option<u32>] = if phone.open.is_some() {
            &[None]
        } else {
            &[None, Some(700)]
        };
        for one_at_a_time in ways {
            for _ in 0..ROUNDS {
                let mut hands = Hands::on(phone, *one_at_a_time);
                for _ in 0..4 + dice.roll(24) {
                    hands.act(&typed, &mut dice);
                }
                hands.rest();
                hands.count(&typed);
                hands.next(typed[typed.len() - 1]);
            }
        }
    }
}
