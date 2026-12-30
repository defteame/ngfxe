// SPDX-License-Identifier: MPL-2.0

//! From what a person does at the PC to the phone's key edges. The phone window gets keys from the PC keyboard (through
//! the key map, [`crate::keymap`]), the pointers on the drawn keypad (the mouse, each finger) and its own menus
//! (*Switch on or off*), and this turns all three into one stream of phone key edges by the board's key index, which
//! the session driver hands the session as `Command::Key` (a plug as `Command::Plug`).
//!
//! The rules, each tested headless against its expected log (`tests/tests/ui_input.rs`):
//!
//! - a PC key held down is one press, held. The phone repeats a held key itself (its key server rescans every 10 OS
//!   ticks), so an OS repeat is dropped, and so is a second down for a key already down;
//! - a phone key is down while anything holds it (one or more PC keys, pointers, a menu's timed hold) and goes up when
//!   the last one lets go: one down edge and one up edge however many hold it;
//! - every pointer holds its own key: two fingers on two keys hold both, and each pointer's release names the key its
//!   press went to (a release naming none releases every key a pointer holds);
//! - a PC key's release goes to the phone key its press went to, whatever the modifiers and the phone's position are by
//!   then;
//! - a phone with a keyboard has keys a person reaches in one of its positions alone: the driver says which are reached
//!   now ([`Input::set_reached`]), and the key map's lines for the keyboard count while theirs are
//!   ([`KeyMap::lookup_reached`]);
//! - on number keys a PC key that types a figure, `*`, `#` or `+` presses the key of that sign, wherever the PC's layout
//!   has it ([`by_sign`]); the page says which key types a character and which one goes by its place;
//! - on a keyboard a PC key that types a character presses the keys that make it there ([`crate::typing`]). The
//!   phone's own Shift, Ctrl and Chr, held on the PC, wait for the key they are held with, and go down only where that
//!   key needs them: pressed for nothing they would change the next character, as the phone's software keeps a Shift
//!   that was tapped. Chr tapped alone is tapped on the phone, which lists its signs then. A modifier that the person
//!   doesn't hold is down as long as the key it was pressed for. Chr goes down and comes up no sooner than the phone's
//!   [`Typing::third_apart_ms`] after another key's press, whoever holds it, and the keys after it wait for that;
//! - a PC key may name what the phone does with several of its keys ([`crate::stroke`]: Home, `+`): the keys held for it
//!   are down with those that the person holds, but for one that a sign names, which is made with its own alone;
//! - on number keys a line with a modifier of the PC's may name such keys (Shift with an arrow: the phone's Edit key
//!   with the navigation key). The keys held for it go down with the first press and stay for those after it, until the
//!   modifier comes up or another key is pressed. A phone that counts a press only once they were down for a while
//!   ([`Stroke::lead_ms`]) gets the first one then;
//! - a phone with a keyboard gets its keys no faster than it takes them: a key goes down [`PRESS_APART_MS`] after the
//!   one before it at the soonest. On a slow phone a person is far ahead of it: what waits is never dropped, and each
//!   key that waits is let go before the next is pressed, so that none is held longer than the person held it;
//! - some phones' software reads no key pressed while another is down ([`Input::one_at_a_time`]), and whoever types
//!   fast presses the next key before the last one is up. There a press lets go of the key before it, which has its
//!   minimum first, as long as that is a short press yet. A key held for longer is held: the phone reads no other
//!   until it comes up, as when its own keys are pressed;
//! - a plug (the charger, a headset, the SIM out of its holder) is not held: each press is one down edge, which the
//!   session resolves against the machine's own state (plug in or pull out);
//! - a keyboard or pointer press holds for at least [`MIN_HOLD_MS`] of machine time. The next press of that key
//!   waits until [`MIN_GAP_MS`] after the up the phone saw. Even when several commands arrive between slices, a
//!   double tap stays two presses. A long press lasts as long as it is held. Menu holds keep their own duration;
//! - what waits keeps the order it was done in, the PC's keys and the pointers alike: a click comes after what was
//!   typed before it. Two downs before the first up still form a chord. Two taps one after the other stay separate even
//!   on different keys: the firmware reads no second key while the first is down;
//! - a pointer's release of the phone's Shift, Ctrl or Chr keeps its place among the presses: it comes after the keys
//!   pressed while it was held;
//! - when the window loses the keyboard, every PC key it held is released, and so is every pointer's key, each as by
//!   its own release: what was pressed before and still waits reaches the phone, and nothing stays held;
//! - a timed hold ends after machine time, not wall time: paused, the key stays down.
//!
//! The translator runs beside the session (on the native session thread; in the web worker), so the machine time it
//! ticks with is exact at every slice; the window only forwards what the person did.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::keycode::{Code, KeySpec, Mods};
use crate::keymap::KeyMap;
use crate::stroke::{Stroke, by_sign};
use crate::tap::modifier_of;
use crate::typing::{Holds, Level, Typing};

/// The PC keys held at once that it follows.
pub const MAX_DOWN: usize = 16;

/// The least a press holds its key, milliseconds of machine time: twice the shortest press the firmware takes
/// \[C:run\] (`ngfxe run --keys` on RH-20 04.08 and RM-37 03.10, a digit typed on the idle screen): a press of 26.2 ms
/// is never read (the UIF counts it missed), one of 26.9 ms is; a fixed debounce after the press, whatever the keypad's
/// scan phase.
pub const MIN_HOLD_MS: u64 = 60;

/// The least a key stays up between presses, milliseconds of machine time \[C:run\] (`ngfxe run --keys`, one digit
/// pressed twelve times on the idle screen, presses of 60 to 200 ms, on RH-20 06.34, RH-12 05.50 and RH-18 08.11): 40
/// and 45 ms apart half of the presses or more are lost where the press has a certain length (80 ms on RH-20 and RH-12)
/// and none where it has another; 50 ms apart two of 150 runs lose one; from 55 ms on none does. RH-51 and NHL-10 lose
/// one of two equal digits at times 40 ms apart, and none from 50 ms on.
pub const MIN_GAP_MS: u64 = 60;

/// The least between the presses of two keys of a phone's keyboard, milliseconds of machine time: as far apart as
/// [`MIN_HOLD_MS`] sets keys that are let go before the next is pressed. The phone repeats a held key every 62.5 ms
/// itself, so its software takes keys at that pace for as long as they come. Faster, its queue fills and keys are lost
/// in lumps \[C:run\] (9500 05.22, two texts of 104 letters typed into a document, each key down until after the next
/// one's press, three runs of each): 60, 50 and 40 ms apart all arrive, 30 ms apart some thirty are lost.
pub const PRESS_APART_MS: u64 = 60;

/// The least between the end of a press and the next one while a key is held for both ([`Stroke::lead_ms`]),
/// milliseconds of machine time \[C:run\] (7610 and 6600, twelve presses of the navigation key in one hold of the Edit
/// key, each 60 to 80 ms long): 40 ms apart one to three of the twelve are lost, 50, 60 and 80 ms apart none.
pub const HELD_APART_MS: u64 = 60;

/// How a phone key is pressed.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    /// Down while held.
    Press,
    /// Each press plugs in or pulls out.
    Plug,
}

/// A phone key edge: the key's index in the board's key set, and whether it went down (a plug: always down).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyEdge {
    /// The key's index in the board's key set.
    pub key: usize,
    /// Down or up.
    pub down: bool,
}

/// A PC key that is down.
#[derive(Copy, Clone, Debug)]
struct Pc {
    code: Code,
    /// The phone key its press went to; `None`: to none, or to one that another PC key has pressed again since.
    key: Option<usize>,
    /// Where that is one of the keyboard's modifiers: it goes down with the keys pressed while it is held.
    modifier: Option<Modifier>,
}

/// A modifier of the phone's keyboard, held on the PC.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Modifier {
    /// No key was pressed with it yet.
    Alone,
    /// One was.
    With,
}

/// What a line of the key map names on this phone, by its index.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Place {
    /// A key.
    Key(usize),
    /// A stroke ([`Input::strokes`]).
    Stroke(usize),
}

/// What a PC key presses.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Press {
    /// The key.
    key: usize,
    /// The keyboard's modifiers down with it, in the order they go down.
    with: Vec<usize>,
    /// How often.
    times: usize,
    /// The key for the third signs goes down for it, even where it is down already: the phone counts a key's presses
    /// from there.
    anew: bool,
}

/// What a pointer did that waits for its turn.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Turn {
    /// A press of a key, and whether its pointer still holds it (`false`: a quick tap, down for the minimum when its
    /// turn comes).
    Press(usize, bool),
    /// The release of one of the keyboard's modifiers, after the keys pressed while it was held.
    Release(usize),
}

impl Turn {
    /// Its key.
    const fn key(self) -> usize {
        match self {
            Turn::Press(k, _) | Turn::Release(k) => k,
        }
    }
}

/// The translator.
#[derive(Clone, Debug)]
pub struct Input {
    names: Vec<String>,
    kinds: Vec<KeyKind>,
    map: KeyMap,
    /// What the phone's keyboard types; `None` on a phone without one.
    typing: Option<Typing>,
    /// What the phone does with several of its keys.
    strokes: Vec<Stroke>,
    /// How long a press is a short one, machine milliseconds, on a phone that reads one key at a time; `None`: it reads
    /// a key pressed while another is down.
    short_for: Option<u64>,
    /// The keyboard's modifiers that are down with the PC's keys.
    modifiers: Vec<usize>,
    /// Machine milliseconds a key that is no modifier of the keyboard went down last; `None`: none yet.
    pressed_at: Option<u64>,
    /// The PC key pressed on the keyboard last, while it is down: its release lets go of the modifiers that nobody
    /// holds.
    last: Option<Code>,
    /// The PC's modifiers in the last line that named keys to hold ([`Stroke::held`]) on number keys: while one of them
    /// is down, those keys stay down.
    line: Mods,
    /// The keys a person reaches in the phone's position; `None`: every one.
    reached: Option<Vec<usize>>,
    /// PC keys holding each phone key.
    kbd: Vec<u8>,
    /// Pointers (the mouse, fingers) holding each phone key.
    ptr: Vec<u8>,
    /// Machine milliseconds a press holds each key until ([`MIN_HOLD_MS`]). Zero means none.
    min_until: Vec<u64>,
    /// Machine milliseconds each key that is down went down at, as the phone was told.
    down_at: Vec<u64>,
    /// Machine milliseconds each key went up at, as the phone was told; `None`: not since the start.
    up_at: Vec<Option<u64>>,
    /// The key's minimum is a pointer's press's, not a PC key's.
    min_by_ptr: Vec<bool>,
    /// Pointers' presses waiting for an earlier tap's minimum or their key's gap to pass, and among them the releases
    /// of the keyboard's modifiers, in order, each with its number ([`Input::number`]).
    waiting: VecDeque<(u64, Turn)>,
    /// Machine milliseconds a timed hold lets go at; 0: none.
    timed_until: Vec<u64>,
    /// A timed hold waiting to begin: when (machine milliseconds; 0: none) and for how long.
    timed_from: Vec<u64>,
    timed_for: Vec<u64>,
    /// The phone has it down, as it was last told.
    down: Vec<bool>,
    /// The PC keys down now.
    pc: Vec<Pc>,
    /// Mapped keyboard actions behind a release or a gap, each with its number. The front up may already have let go of
    /// its holder while the minimum alone still keeps the key down.
    pending: VecDeque<(u64, KeyEdge)>,
    /// The number of the last thing that the PC's keys or a pointer did.
    n_done: u64,
    now_ms: u64,
    out: Vec<KeyEdge>,
    /// Edges given so far.
    pub n_edges: u64,
    /// OS repeats (and seconds downs) dropped.
    pub n_repeats_dropped: u64,
}

impl Input {
    /// A translator for the phone's keys (`names` in the board's order, each with its kind) and a key map.
    #[must_use]
    pub fn new(names: &[&str], kinds: &[KeyKind], map: KeyMap) -> Input {
        let n = names.len();
        Input {
            names: names.iter().map(|s| (*s).to_owned()).collect(),
            kinds: (0..n)
                .map(|i| kinds.get(i).copied().unwrap_or(KeyKind::Press))
                .collect(),
            map,
            typing: None,
            strokes: Vec::new(),
            short_for: None,
            modifiers: Vec::new(),
            pressed_at: None,
            last: None,
            line: Mods::NONE,
            reached: None,
            kbd: vec![0; n],
            ptr: vec![0; n],
            min_until: vec![0; n],
            down_at: vec![0; n],
            up_at: vec![None; n],
            min_by_ptr: vec![false; n],
            waiting: VecDeque::new(),
            timed_until: vec![0; n],
            timed_from: vec![0; n],
            timed_for: vec![0; n],
            down: vec![false; n],
            pc: Vec::with_capacity(MAX_DOWN),
            pending: VecDeque::new(),
            n_done: 0,
            now_ms: 0,
            out: Vec::new(),
            n_edges: 0,
            n_repeats_dropped: 0,
        }
    }

    /// The same for a phone whose keyboard types `typing`: characters are typed on it.
    #[must_use]
    pub fn typed_on(mut self, typing: Option<Typing>) -> Input {
        self.typing = typing;
        self
    }

    /// The same for a phone that does `strokes` with several of its keys: a line of the key map may name one.
    #[must_use]
    pub fn that_does(mut self, strokes: Vec<Stroke>) -> Input {
        self.strokes = strokes;
        self
    }

    /// The same for a phone whose software reads no key pressed while another is down: `short_ms` is how long it takes a
    /// press for a short one. `None` for a phone that reads both.
    #[must_use]
    pub fn one_at_a_time(mut self, short_ms: Option<u32>) -> Input {
        self.short_for = short_ms.map(u64::from);
        self
    }

    /// A new key map; keys it held stay held until their PC keys come up.
    pub fn set_map(&mut self, map: KeyMap) {
        self.map = map;
    }

    /// The keys a person reaches in the position the phone is in now, by their index in the board's key set, its plugs
    /// aside; `None` on a phone of one position. Keys held stay held until their PC keys come up.
    pub fn set_reached(&mut self, keys: Option<&[usize]>) {
        if self.reached.as_deref() != keys {
            self.reached = keys.map(<[usize]>::to_vec);
        }
    }

    /// The key map in use.
    #[must_use]
    pub fn map(&self) -> &KeyMap {
        &self.map
    }

    /// A key's kind.
    #[must_use]
    pub fn kind(&self, key: usize) -> Option<KeyKind> {
        self.kinds.get(key).copied()
    }

    /// The index of a phone key by name (exact), or `None`.
    #[must_use]
    pub fn key(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// The edges given since the last call, in order.
    pub fn take_edges(&mut self) -> Vec<KeyEdge> {
        core::mem::take(&mut self.out)
    }

    /// Tells the phone when a key's holders change it: one edge per change.
    fn settle(&mut self, k: usize) {
        if k >= self.names.len() || self.kinds[k] == KeyKind::Plug {
            return;
        }
        let held = self.kbd[k] != 0 || self.ptr[k] != 0 || self.timed_until[k] != 0 || self.min_until[k] != 0;
        if held == self.down[k] {
            return;
        }
        self.down[k] = held;
        if held {
            self.down_at[k] = self.now_ms;
        } else {
            self.up_at[k] = Some(self.now_ms);
        }
        if held && !self.is_modifier(k) {
            self.pressed_at = Some(self.now_ms);
        }
        self.n_edges += 1;
        self.out.push(KeyEdge { key: k, down: held });
    }

    /// A plug: one press, nothing held.
    fn plug(&mut self, k: usize) {
        self.n_edges += 1;
        self.out.push(KeyEdge { key: k, down: true });
    }

    /// Whether a person reaches a key in the phone's position.
    fn reaches(&self, k: usize) -> bool {
        self.kinds[k] == KeyKind::Plug || self.reached.as_ref().is_none_or(|now| now.contains(&k))
    }

    /// What a name of the key map is on this phone.
    fn place(&self, name: &str) -> Option<Place> {
        let stroke = || self.strokes.iter().position(|s| s.name == name).map(Place::Stroke);
        self.key(name).map(Place::Key).or_else(stroke)
    }

    /// Whether a person reaches a key, or every key of a stroke, in the phone's position.
    fn reaches_place(&self, place: Place) -> bool {
        match place {
            Place::Key(k) => self.reaches(k),
            Place::Stroke(s) => self.strokes[s].keys().all(|k| k < self.names.len() && self.reaches(k)),
        }
    }

    fn lookup(&self, key: KeySpec) -> Option<Place> {
        let reached = |name: &str| self.place(name).is_some_and(|p| self.reaches_place(p));
        let t = self.map.lookup_reached(key, reached)?;
        self.place(t)
    }

    /// What the keyboard types, while a person reaches it.
    fn keyboard_now(&self) -> Option<&Typing> {
        let reached = |t: &&Typing| {
            t.keys
                .first()
                .is_some_and(|k| k.key < self.names.len() && self.reaches(k.key))
        };
        self.typing.as_ref().filter(reached)
    }

    /// Whether a key is the keyboard's Shift, Ctrl or Chr.
    fn is_modifier(&self, k: usize) -> bool {
        self.typing.as_ref().is_some_and(|t| t.is_modifier(k))
    }

    /// Whether key `k` is the keyboard's Chr and another key was pressed too short a while ago for it to move.
    fn too_soon(&self, k: usize) -> bool {
        let Some(third) = self.typing.as_ref().filter(|t| t.third == k) else {
            return false;
        };
        let apart = u64::from(third.third_apart_ms);
        self.pressed_at.is_some_and(|at| self.now_ms < at + apart)
    }

    /// Whether key `k` is up, and another went down too short a while ago for it to go down.
    fn press_too_soon(&self, k: usize) -> bool {
        let on_keyboard = self.typing.is_some() && !self.is_modifier(k);
        let apart = |at: u64| self.now_ms < at + PRESS_APART_MS;
        !self.down[k] && (self.too_soon(k) || on_keyboard && self.pressed_at.is_some_and(apart))
    }

    /// Whether key `k` would be lost now: the keys it is held with went down too short a while ago
    /// ([`Stroke::lead_ms`]), or the press before it has just ended ([`HELD_APART_MS`]).
    fn leads(&self, k: usize) -> bool {
        let just = self.up_at.iter().flatten().any(|t| self.now_ms < t + HELD_APART_MS);
        self.strokes.iter().filter(|s| s.key == k && s.lead_ms > 0).any(|s| {
            let new = |h: &usize| self.now_ms < self.down_at[*h] + u64::from(s.lead_ms);
            s.held.iter().all(|h| self.down[*h]) && (just || s.held.iter().any(new))
        })
    }

    /// Whether the PC still holds a modifier of the line that named the keys held now.
    fn line_holds(&self) -> bool {
        let named = |p: &Pc| modifier_of(p.code).is_some_and(|m| self.line.contains(m));
        self.pc.iter().any(named)
    }

    /// Whether the keyboard's Chr was let go before the `nth` thing done and is still down for the key pressed with it:
    /// a key pressed now would be one more.
    fn third_leaves(&self, nth: u64) -> bool {
        let Some(third) = self.typing.as_ref().map(|t| t.third).filter(|&k| self.is_down(k)) else {
            return false;
        };
        let mut ups = self.pending.iter().take_while(|(_, e)| !e.down);
        ups.any(|(n, e)| *n < nth && e.key == third)
            || (self.waiting.front()).is_some_and(|(n, w)| *n < nth && *w == Turn::Release(third))
    }

    /// Which of the keyboard's modifiers the PC holds.
    fn holds(&self, t: &Typing) -> Holds {
        let held = self.held_modifiers();
        Holds {
            shift: held.iter().any(|k| t.shift.contains(k)),
            ctrl: t.ctrl.is_some_and(|k| held.contains(&k)),
            third: held.contains(&t.third),
        }
    }

    /// What a PC key presses: by the character `typed` where there is one, else what the key map gives it (`place`);
    /// `command`: with the phone's Ctrl, which the PC doesn't hold.
    fn aim(&self, typed: Option<char>, place: Option<Place>, command: bool) -> Option<Press> {
        if let (Some(sign), Some(t)) = (typed, self.keyboard_now()) {
            let mut holds = self.holds(t);
            holds.ctrl |= command;
            let named = by_sign(sign, Some(holds)).and_then(|name| self.place(name));
            if let Some(Place::Stroke(s)) = named.filter(|p| self.reaches_place(*p)) {
                return Some(self.press_stroke(s, Vec::new()));
            }
            let key = match place {
                Some(Place::Key(k)) => Some(k),
                _ => None,
            };
            let aim = t.aim(sign, key, holds)?;
            let mut press = self.press_key(t, aim.key, aim.level);
            if let Some(ctrl) = t.ctrl.filter(|k| command && !press.with.contains(k)) {
                press.with.insert(0, ctrl);
            }
            return Some(press);
        }
        // on number keys the key of the sign, whatever key of the PC's types it
        if let Some(sign) = typed {
            let place = by_sign(sign, None).and_then(|name| self.place(name))?;
            return self.reaches_place(place).then(|| self.press_at(place, Vec::new()));
        }
        let held = self.held_modifiers();
        // a layout without AltGr gives no character with the key for the third signs held
        if let (Some(Place::Key(key)), Some(t)) = (place, self.keyboard_now())
            && let Holds { shift, third: true, .. } = self.holds(t)
            && let Some(a) = t.third_at(key, shift)
        {
            return Some(self.press_key(t, a.key, a.level));
        }
        Some(self.press_at(place?, held))
    }

    /// The press of a key or a stroke by itself, with the keys `held`.
    fn press_at(&self, place: Place, held: Vec<usize>) -> Press {
        match place {
            Place::Key(key) => Press {
                key,
                with: held,
                times: 1,
                anew: false,
            },
            Place::Stroke(s) => self.press_stroke(s, held),
        }
    }

    /// The press of key `key` of the keyboard `t` with its modifiers of `level`.
    fn press_key(&self, t: &Typing, key: usize, level: Level) -> Press {
        let mut with = self.held_modifiers();
        let (shift, third) = match level {
            Level::Held => {
                return Press {
                    key,
                    with,
                    times: 1,
                    anew: false,
                };
            }
            Level::Alone => (false, None),
            Level::Shift => (true, None),
            Level::Third(n) => (false, Some(n)),
            Level::Both(n) => (true, Some(n)),
        };
        // the Shift that the person holds, where there is one
        let own = t.shift.iter().find(|k| with.contains(k)).or(t.shift.first()).copied();
        with.retain(|k| !t.is_modifier(*k));
        with.extend(own.filter(|_| shift));
        with.extend(third.map(|_| t.third));
        Press {
            key,
            with,
            times: third.unwrap_or(1),
            anew: third.is_some(),
        }
    }

    /// The press of stroke `s` with the keyboard's modifiers `held` besides its own.
    fn press_stroke(&self, s: usize, mut held: Vec<usize>) -> Press {
        let stroke = &self.strokes[s];
        for &k in &stroke.held {
            if !held.contains(&k) {
                held.push(k);
            }
        }
        Press {
            key: stroke.key,
            with: held,
            times: usize::from(stroke.times),
            anew: false,
        }
    }

    /// A PC key went down or up, with the modifiers held, the character a press types on a phone's keyboard
    /// ([`crate::typing`]; `None`: the key counts by its place) and the OS's auto-repeat flag. Returns true when it is
    /// the phone's, so the window keeps it from the rest of the system.
    pub fn pc_key(&mut self, code: Code, mods: Mods, typed: Option<char>, down: bool, repeat: bool) -> bool {
        let slot = self.pc.iter().position(|p| p.code == code);
        if down {
            if let Some(s) = slot {
                // already down: an OS repeat, or a second down without the flag
                self.n_repeats_dropped += 1;
                return self.pc[s].key.is_some();
            }
            if repeat {
                // a repeat of a press it never saw
                self.n_repeats_dropped += 1;
                return false;
            }
            if self.pc.len() == MAX_DOWN {
                // one more than it follows: its release would let go of nothing
                return self.lookup(KeySpec::new(code, mods)).is_some();
            }
            self.modifiers_used();
            // a page gives a character with a Mac's Command key where that is the phone's Ctrl
            let command = typed.is_some() && mods.contains(Mods::META);
            let line = if command { mods.without(Mods::META) } else { mods };
            let place = self.lookup(KeySpec::new(code, line));
            let on_keyboard = self.keyboard_now().is_some();
            let modifier = on_keyboard && matches!(place, Some(Place::Key(k)) if self.is_modifier(k));
            let press = self.aim(typed.filter(|_| !modifier), place, command);
            self.pc.push(Pc {
                code,
                key: press.as_ref().map(|p| p.key),
                modifier: modifier.then_some(Modifier::Alone),
            });
            let Some(press) = press else { return false };
            if matches!(place, Some(Place::Stroke(_))) && typed.is_none() && !on_keyboard {
                self.line = mods;
            }
            if self.kinds[press.key] == KeyKind::Plug {
                self.plug(press.key);
            } else if !modifier {
                self.press(code, &press, on_keyboard);
            }
            return true;
        }
        let Some(s) = slot else {
            // up with no down seen (pressed before the window had the keyboard): it presses nothing now, but is the
            // phone's if the map says so
            return self.lookup(KeySpec::new(code, mods)).is_some();
        };
        let pc = self.pc.swap_remove(s);
        match (pc.key, pc.modifier) {
            (Some(k), Some(modifier)) => self.modifier_up(k, modifier),
            (Some(k), None) if self.kinds[k] != KeyKind::Plug => self.keyboard(KeyEdge { key: k, down: false }),
            _ => {}
        }
        // another press may have ended this one's before: the keys held for it are let go here all the same
        let last = self.last == Some(code);
        if last {
            self.last = None;
        }
        if last || pc.key.is_none() {
            self.let_go();
        }
        pc.key.is_some()
    }

    /// Of the keys held for the last press, those that nobody holds any more come up once that press has ended.
    fn let_go(&mut self) {
        if self.last.is_none() && !self.line_holds() {
            let held = self.held_modifiers();
            let stay: Vec<usize> = self.modifiers.iter().copied().filter(|k| held.contains(k)).collect();
            self.with(&stay);
        }
    }

    /// Key `k` is pressed. A phone that reads one key at a time doesn't see it while another is down: whatever holds
    /// another for a short press lets go of it, and that key's own release does nothing then. A key that the phone has
    /// held for others ([`Input::strokes`]) stays down.
    fn make_way(&mut self, k: usize) {
        let Some(short) = self.short_for else { return };
        let for_others: Vec<usize> = self.strokes.iter().flat_map(|s| s.held.iter().copied()).collect();
        let ends = |i: &Input, j: usize| {
            let long = i.down[j] && i.now_ms >= i.down_at[j] + short;
            j != k && i.kinds[j] == KeyKind::Press && !long && !for_others.contains(&j)
        };
        for p in 0..self.pc.len() {
            if let Some(key) = self.pc[p].key.filter(|j| ends(self, *j)) {
                self.pc[p].key = None;
                self.keyboard(KeyEdge { key, down: false });
            }
        }
        for j in 0..self.names.len() {
            if self.ptr[j] != 0 && ends(self, j) {
                self.ptr[j] = 0;
                self.settle(j);
            }
        }
        for (_, turn) in &mut self.waiting {
            if let Turn::Press(j, held) = turn {
                *held &= *j == k || for_others.contains(j);
            }
        }
    }

    /// The keyboard's modifiers that the PC holds.
    fn held_modifiers(&self) -> Vec<usize> {
        let mut held = Vec::new();
        for k in self.pc.iter().filter(|p| p.modifier.is_some()).filter_map(|p| p.key) {
            if !held.contains(&k) {
                held.push(k);
            }
        }
        held
    }

    /// Another key was pressed while the PC holds the keyboard's modifiers.
    fn modifiers_used(&mut self) {
        for p in &mut self.pc {
            p.modifier = p.modifier.map(|_| Modifier::With);
        }
    }

    /// Presses what the PC key `code` presses. Where another PC key still holds the same key of the keyboard (two signs
    /// of one key, typed fast), or it is pressed several times, that press ends first; on number keys two PC keys hold
    /// one key together. The last press of several stays down with the PC key.
    fn press(&mut self, code: Code, press: &Press, on_keyboard: bool) {
        let key = press.key;
        if on_keyboard {
            if let Some(third) = self.typing.as_ref().map(|t| t.third).filter(|_| press.anew) {
                let others: Vec<usize> = self.modifiers.iter().copied().filter(|k| *k != third).collect();
                self.with(&others);
            }
        } else {
            self.make_way(key);
        }
        self.with(&press.with);
        self.last = Some(code);
        let alone = on_keyboard || press.times > 1;
        let another = self.pc.iter_mut().find(|p| p.code != code && p.key == Some(key));
        if let Some(other) = another.filter(|_| alone) {
            other.key = None;
            self.keyboard(KeyEdge { key, down: false });
        }
        for _ in 1..press.times {
            self.keyboard(KeyEdge { key, down: true });
            self.keyboard(KeyEdge { key, down: false });
        }
        self.keyboard(KeyEdge { key, down: true });
    }

    /// The keyboard's modifiers that are down become `want`: the others let go, then those that lack go down.
    fn with(&mut self, want: &[usize]) {
        let (stay, go): (Vec<usize>, Vec<usize>) = self.modifiers.iter().copied().partition(|k| want.contains(k));
        self.modifiers = stay;
        for key in go {
            self.keyboard(KeyEdge { key, down: false });
        }
        for &key in want {
            if !self.modifiers.contains(&key) {
                self.modifiers.push(key);
                self.keyboard(KeyEdge { key, down: true });
            }
        }
    }

    /// The PC let go of the keyboard's modifier `k`: it comes up where it went down, unless another PC key holds it.
    /// The key for the third signs, `Alone` since it went down, is tapped, unless it is down for another key already.
    fn modifier_up(&mut self, k: usize, was: Modifier) {
        if self.pc.iter().any(|p| p.modifier.is_some() && p.key == Some(k)) {
            return;
        }
        let third = self.typing.as_ref().is_some_and(|t| t.third == k);
        if was == Modifier::Alone && third && !self.modifiers.contains(&k) {
            for down in [true, false] {
                self.keyboard(KeyEdge { key: k, down });
            }
            return;
        }
        let stay: Vec<usize> = self.modifiers.iter().copied().filter(|m| *m != k).collect();
        self.with(&stay);
    }

    /// Apply a keyboard action immediately unless this or an earlier action has to wait.
    fn keyboard(&mut self, edge: KeyEdge) {
        let nth = self.number();
        if !self.pending.is_empty() || !self.try_keyboard(nth, edge) {
            self.pending.insert(self.turn_of(edge), (nth, edge));
        }
    }

    /// The number of what the PC's keys or a pointer do now.
    fn number(&mut self) -> u64 {
        self.n_done += 1;
        self.n_done
    }

    /// Whether something done before the `nth` thing still waits, by the PC's keys or by a pointer. Nothing waits for
    /// what was done after it, so the two never wait for each other.
    fn behind(&self, nth: u64) -> bool {
        let by_pointers = self.waiting.iter().map(|(n, _)| *n);
        by_pointers.chain(self.pending.iter().map(|(n, _)| *n)).any(|n| n < nth)
    }

    /// Where an action comes among those waiting: after them all. The release of a key of a phone's keyboard comes
    /// right behind its press, before what was pressed since: on a slow phone that may wait long, and a key held
    /// meanwhile would repeat.
    fn turn_of(&self, edge: KeyEdge) -> usize {
        if edge.down || self.typing.is_none() || self.is_modifier(edge.key) {
            return self.pending.len();
        }
        let press = KeyEdge { down: true, ..edge };
        self.pending
            .iter()
            .rposition(|(_, e)| *e == press)
            .map_or(0, |at| at + 1)
    }

    /// A new down starts its minimum when the phone sees it. An alias of a held key joins that
    /// press without starting the minimum again. An early up releases its holder now and keeps
    /// later keyboard actions behind it until the minimum expires.
    fn try_keyboard(&mut self, nth: u64, edge: KeyEdge) -> bool {
        let k = edge.key;
        if edge.down {
            let ending = self.short_for.is_some() && self.tap_ending();
            let waits =
                ending || self.must_wait(k) || self.third_leaves(nth) || self.press_too_soon(k) || self.leads(k);
            if self.kbd[k] == 0 && (waits || self.behind(nth)) {
                return false;
            }
            if !self.down[k] {
                self.min_until[k] = self.now_ms.saturating_add(MIN_HOLD_MS);
                self.min_by_ptr[k] = false;
            }
            self.kbd[k] = self.kbd[k].saturating_add(1);
        } else if self.too_soon(k) || self.is_modifier(k) && self.behind(nth) {
            return false;
        } else if self.kbd[k] != 0 {
            self.kbd[k] -= 1;
        }
        self.settle(k);
        edge.down || !self.only_minimum(k)
    }

    /// A pointer (mouse or finger) went down on phone key `key` (`down`), or released the key its press went to. Each
    /// pointer's press counts on its key until that pointer releases, so two pointers hold two keys, or one key until
    /// the last releases. A press holds its key at least [`MIN_HOLD_MS`] of machine time; one that comes while a tap
    /// already released still holds its own key for that minimum, or less than [`MIN_GAP_MS`] after its key went up,
    /// waits, and so does all that is done after it ([`Input::tick`]). A release naming no key releases every key a
    /// pointer holds. A release of a key no pointer holds, or past the board's set, is dropped.
    pub fn pointer(&mut self, key: Option<usize>, down: bool) {
        let n = self.names.len();
        if down {
            let Some(k) = key.filter(|k| *k < n) else {
                return;
            };
            if self.kinds[k] == KeyKind::Plug {
                self.plug(k);
                return;
            }
            self.make_way(k);
            // a drawn key pressed while the PC holds the keyboard's Shift
            self.modifiers_used();
            let held = self.held_modifiers();
            if !held.is_empty() {
                self.with(&held);
            }
            let nth = self.number();
            let first = !self.behind(nth) && !self.must_wait(k) && !self.tap_ending();
            if !first || self.third_leaves(nth) || self.press_too_soon(k) {
                self.waiting.push_back((nth, Turn::Press(k, true)));
                return;
            }
            self.ptr[k] = self.ptr[k].saturating_add(1);
            self.min_until[k] = self.min_until[k].max(self.now_ms + MIN_HOLD_MS);
            self.min_by_ptr[k] = true;
            self.settle(k);
            return;
        }
        match key {
            Some(k) => {
                if k >= n {
                    return;
                }
                if self.is_modifier(k) {
                    self.release_modifier(k);
                } else if self.ptr[k] != 0 {
                    self.ptr[k] -= 1;
                    self.settle(k);
                } else if let Some((_, w)) = self.waiting.iter_mut().find(|(_, w)| *w == Turn::Press(k, true)) {
                    // a press still waiting for its turn, let go first: a tap, down for the minimum when it comes
                    *w = Turn::Press(k, false);
                }
            }
            None => {
                let (modifiers, keys): (Vec<usize>, Vec<usize>) = (0..n).partition(|&k| self.is_modifier(k));
                for (_, w) in &mut self.waiting {
                    if let Turn::Press(k, held) = w
                        && !modifiers.contains(k)
                    {
                        *held = false;
                    }
                }
                for k in keys {
                    self.ptr[k] = 0;
                    self.settle(k);
                }
                for k in modifiers {
                    while self.pointers_on(k) != 0 {
                        self.release_modifier(k);
                    }
                }
            }
        }
    }

    /// The pointers that hold a key, those whose press or release still waits counted as they are now.
    fn pointers_on(&self, k: usize) -> usize {
        let waiting = |turn: Turn| self.waiting.iter().filter(|(_, w)| *w == turn).count();
        (usize::from(self.ptr[k]) + waiting(Turn::Press(k, true))).saturating_sub(waiting(Turn::Release(k)))
    }

    /// A pointer let go of one of the keyboard's modifiers: it comes up after the keys pressed while it was held, which
    /// may wait themselves. Up before them, the phone would see the modifier tapped alone, and the keys without it.
    fn release_modifier(&mut self, k: usize) {
        if self.pointers_on(k) == 0 {
            return;
        }
        let nth = self.number();
        if let Some((_, last)) = self.waiting.back_mut().filter(|(_, w)| *w == Turn::Press(k, true)) {
            // no key after it: tapped alone
            *last = Turn::Press(k, false);
        } else if self.behind(nth) || self.tap_ending() || self.too_soon(k) {
            self.waiting.push_back((nth, Turn::Release(k)));
        } else {
            self.ptr[k] -= 1;
            self.settle(k);
        }
    }

    /// Only the minimum still holds the key. Another press now would give the phone no edge.
    fn only_minimum(&self, k: usize) -> bool {
        self.down[k] && self.kbd[k] == 0 && self.ptr[k] == 0 && self.timed_until[k] == 0 && self.min_until[k] != 0
    }

    /// A pointer's tap already released still holds its key for the minimum: the firmware would not read a second key.
    /// On a phone that reads one key at a time, a PC key's too.
    fn tap_ending(&self) -> bool {
        let one = self.short_for.is_some();
        (0..self.names.len()).any(|k| (one || self.min_by_ptr[k]) && self.only_minimum(k))
    }

    /// The key is up, and went up less than the gap ago.
    fn in_gap(&self, k: usize) -> bool {
        !self.down[k] && self.up_at[k].is_some_and(|t| self.now_ms < t + MIN_GAP_MS)
    }

    /// Wait for an earlier press of the key to end, and the gap after it.
    fn must_wait(&self, k: usize) -> bool {
        self.only_minimum(k) || self.in_gap(k)
    }

    /// What a pointer did that waits first takes its turn; `false`: its turn has not come. It waits for what was done
    /// before it, for a tap before it still ending, for the gap after its key's last press, and until Chr may move. A
    /// key that something still holds is held by one more.
    fn next_of_pointers(&mut self) -> bool {
        let Some(&(nth, turn)) = self.waiting.front() else {
            return false;
        };
        let k = turn.key();
        let stands = match turn {
            Turn::Release(_) => self.too_soon(k),
            Turn::Press(..) => self.must_wait(k) || self.third_leaves(nth) || self.press_too_soon(k),
        };
        if stands || self.tap_ending() || self.behind(nth) {
            return false;
        }
        match turn {
            Turn::Release(_) => self.ptr[k] = self.ptr[k].saturating_sub(1),
            Turn::Press(_, held) => {
                self.ptr[k] = self.ptr[k].saturating_add(u8::from(held));
                self.min_until[k] = self.now_ms + MIN_HOLD_MS;
                self.min_by_ptr[k] = true;
            }
        }
        self.waiting.pop_front();
        self.settle(k);
        true
    }

    /// The same for what the PC's keys did.
    fn next_of_keys(&mut self) -> bool {
        let taken = (self.pending.front().copied()).is_some_and(|(nth, edge)| self.try_keyboard(nth, edge));
        if taken {
            self.pending.pop_front();
        }
        taken
    }

    /// Holds `key` for `ms` of machine time from now (a plug: one press).
    pub fn hold(&mut self, key: usize, ms: u64) {
        if key >= self.names.len() {
            return;
        }
        if self.kinds[key] == KeyKind::Plug {
            self.plug(key);
            return;
        }
        let until = self.now_ms + ms.max(1);
        if until > self.timed_until[key] {
            self.timed_until[key] = until;
        }
        self.settle(key);
    }

    /// Holds `key` for `ms` of machine time from machine millisecond `at` (now where that has passed).
    pub fn hold_at(&mut self, key: usize, at: u64, ms: u64) {
        if key >= self.names.len() {
            return;
        }
        if at <= self.now_ms {
            self.hold(key, ms);
            return;
        }
        self.timed_from[key] = at;
        self.timed_for[key] = ms;
    }

    /// The machine's time: timed holds whose time has come begin, due ones and minimums release, and what the pointers
    /// and the PC's keys did that waits is taken in the order it was done.
    pub fn tick(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
        for k in 0..self.names.len() {
            if self.timed_from[k] != 0 && now_ms >= self.timed_from[k] {
                let ms = self.timed_for[k];
                self.timed_from[k] = 0;
                self.timed_for[k] = 0;
                self.hold(k, ms);
            }
            if self.timed_until[k] != 0 && now_ms >= self.timed_until[k] {
                self.timed_until[k] = 0;
                self.settle(k);
            }
            if self.min_until[k] != 0 && now_ms >= self.min_until[k] {
                self.min_until[k] = 0;
                self.settle(k);
            }
        }
        while self.next_of_pointers() || self.next_of_keys() {}
    }

    /// The keyboard went to another window: every PC key is let go, then every pointer's, each as by its own release.
    /// What waits still comes, and a modifier held for nothing is not tapped.
    pub fn focus_lost(&mut self) {
        for pc in core::mem::take(&mut self.pc) {
            let held = pc
                .key
                .filter(|k| pc.modifier.is_none() && self.kinds[*k] != KeyKind::Plug);
            if let Some(key) = held {
                self.keyboard(KeyEdge { key, down: false });
            }
        }
        self.last = None;
        self.with(&[]);
        self.pointer(None, false);
    }

    /// Forgets every holder without telling the phone: a snapshot was restored, and the machine's keys are the
    /// snapshot's (the session cleared its held-key set without edges too). A PC key still held is then a press this
    /// window never saw: its repeats and release are ignored.
    pub fn forget(&mut self) {
        self.pc.clear();
        self.modifiers.clear();
        self.last = None;
        self.pending.clear();
        self.waiting.clear();
        for k in 0..self.names.len() {
            self.kbd[k] = 0;
            self.ptr[k] = 0;
            self.min_until[k] = 0;
            self.up_at[k] = None;
            self.timed_until[k] = 0;
            self.timed_from[k] = 0;
            self.timed_for[k] = 0;
            self.down[k] = false;
        }
        self.pressed_at = None;
    }

    /// Whether the phone key is down, as the phone was last told.
    #[must_use]
    pub fn is_down(&self, key: usize) -> bool {
        self.down.get(key).copied().unwrap_or(false)
    }

    /// Whether any key is down.
    #[must_use]
    pub fn any_down(&self) -> bool {
        self.down.contains(&true)
    }

    /// The keys down, by index, in order.
    #[must_use]
    pub fn keys_down(&self) -> Vec<u16> {
        (0..)
            .zip(&self.down)
            .filter(|(_, down)| **down)
            .map(|(i, _)| i)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{HELD_APART_MS, Input, KeyKind, MAX_DOWN, MIN_GAP_MS, MIN_HOLD_MS};
    use crate::keycode::{Code, Mods, W3C_NAMES};
    use crate::keymap::{KeyMap, parse, web_default_text};
    use crate::stroke::{PLUS, Stroke};

    /// Four keys, the last a plug, which a person gave the PC's C.
    fn input() -> Input {
        let own = format!("{}\n[keys]\nC = charger\n", web_default_text());
        Input::new(
            &["2", "5", "9", "charger"],
            &[KeyKind::Press, KeyKind::Press, KeyKind::Press, KeyKind::Plug],
            parse(&own, None, false).map,
        )
    }

    /// On number keys what a PC key types says which key it presses: the sign's, whatever the PC's key is called, two
    /// presses of one for a plus sign, none for a sign that the phone lacks.
    #[test]
    fn a_sign_presses_its_key_on_number_keys() {
        let plus = Stroke {
            name: PLUS.to_owned(),
            held: Vec::new(),
            key: 2,
            times: 2,
            lead_ms: 0,
        };
        let mut i = input().that_does(vec![plus]);
        let mut now = 0;
        let mut pressed = |code: Code, mods: Mods, sign: Option<char>| {
            let taken = i.pc_key(code, mods, sign, true, false);
            let _ = i.pc_key(code, mods, None, false, false);
            for _ in 0..12 {
                now += 50;
                i.tick(now);
            }
            (taken, log(&mut i))
        };
        let says = |taken: bool, edges: &str| (taken, edges.to_owned());
        assert_eq!(pressed(Code::KeyQ, Mods::SHIFT, Some('5')), says(true, "5+ 5-"));
        assert_eq!(pressed(Code::Digit5, Mods::NONE, Some('2')), says(true, "2+ 2-"));
        assert_eq!(
            pressed(Code::BracketRight, Mods::NONE, Some('+')),
            says(true, "9+ 9- 9+ 9-")
        );
        for sign in ['7', '%', 'a', 'й'] {
            assert_eq!(pressed(Code::Digit5, Mods::NONE, Some(sign)), says(false, ""), "{sign}");
        }
        // one that types nothing goes by its place
        assert_eq!(pressed(Code::Numpad5, Mods::NONE, None), says(true, "5+ 5-"));
        assert_eq!(pressed(Code::KeyC, Mods::NONE, None), says(true, "charger+"));
    }

    /// The edges given since the last call, as `2+ 5- …`.
    fn log(i: &mut Input) -> String {
        log_by(i, &["2", "5", "9", "charger"])
    }

    /// The edges since the last look, by the keys' `names`.
    fn log_by(i: &mut Input, names: &[&str]) -> String {
        i.take_edges()
            .iter()
            .map(|e| format!("{}{}", names[e.key], if e.down { "+" } else { "-" }))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `ms` more of the machine's time.
    fn run(i: &mut Input, ms: u64) {
        let now = i.now_ms;
        i.tick(now + ms);
    }

    /// The computer's keyboard and pointers hold the same two keys crosswise: neither waits for the other, and all are
    /// let go. `tests/tests/ui_hands.rs` has every other way that random hands find.
    #[test]
    fn two_keys_held_crosswise_are_all_let_go() {
        // a phone that reads one key at a time lets go of the pointer's first key for its second
        for (one_at_a_time, edges) in [(None, "2+ 9+ 9- 5+"), (Some(700), "2+ 9+ 9- 5+ 2-")] {
            let mut i = input().one_at_a_time(one_at_a_time);
            let pc = |i: &mut Input, code, down| i.pc_key(code, Mods::NONE, None, down, false);
            pc(&mut i, Code::Digit2, true);
            run(&mut i, 800);
            // while a tap ends, a pointer presses the key that the keyboard holds, and one the key that it presses next
            i.pointer(Some(2), true);
            i.pointer(Some(2), false);
            i.pointer(Some(0), true);
            i.pointer(Some(1), true);
            pc(&mut i, Code::Digit5, true);
            pc(&mut i, Code::Digit2, false);
            for _ in 0..10 {
                run(&mut i, 20);
            }
            assert_eq!(log(&mut i), edges);
            i.pointer(Some(0), false);
            i.pointer(Some(1), false);
            pc(&mut i, Code::Digit5, false);
            for _ in 0..10 {
                run(&mut i, 20);
            }
            assert!(!i.any_down() && i.waiting.is_empty() && i.pending.is_empty());
            i.pointer(Some(1), true);
            assert!(i.is_down(1), "the next press goes at once");
        }
    }

    #[test]
    fn two_pointers_hold_two_keys_each_let_go_by_its_own_release() {
        let mut i = input();
        i.pointer(Some(0), true);
        i.pointer(Some(2), true);
        assert_eq!(log(&mut i), "2+ 9+");
        assert_eq!((i.keys_down(), i.any_down()), (vec![0, 2], true));
        run(&mut i, 100);
        // released out of order: the first pointer's key stays down
        i.pointer(Some(2), false);
        assert_eq!(log(&mut i), "9-");
        assert!(i.is_down(0));
        i.pointer(Some(0), false);
        assert_eq!(log(&mut i), "2-");
        assert_eq!((i.keys_down(), i.any_down()), (vec![], false));
    }

    #[test]
    fn two_pointers_on_one_key_give_one_down_and_one_up() {
        let mut i = input();
        i.pointer(Some(1), true);
        i.pointer(Some(1), true);
        run(&mut i, 100);
        i.pointer(Some(1), false);
        assert!(i.is_down(1));
        i.pointer(Some(1), false);
        // a release of a key no pointer holds any more is dropped
        i.pointer(Some(1), false);
        assert_eq!(log(&mut i), "5+ 5-");
    }

    /// A phone that reads one key at a time: a press lets go of the key before it, whoever holds it, once that has had
    /// its minimum. A key held for long stays, and the phone leaves the other unread.
    #[test]
    fn a_press_ends_the_one_before_it_where_the_phone_reads_one_key_at_a_time() {
        let mut i = input().one_at_a_time(Some(700));
        let nine = |i: &mut Input, down| i.pc_key(Code::Digit9, Mods::NONE, None, down, false);
        i.pointer(Some(0), true);
        run(&mut i, 20);
        nine(&mut i, true);
        assert_eq!(log(&mut i), "2+");
        run(&mut i, MIN_HOLD_MS);
        assert_eq!(log(&mut i), "2- 9+");
        i.pointer(Some(1), true);
        assert_eq!(log(&mut i), "");
        run(&mut i, MIN_HOLD_MS);
        assert_eq!(log(&mut i), "9- 5+");
        // their own releases do nothing now
        i.pointer(Some(0), false);
        nine(&mut i, false);
        assert_eq!(log(&mut i), "");
        run(&mut i, 700);
        nine(&mut i, true);
        nine(&mut i, false);
        run(&mut i, MIN_HOLD_MS);
        i.pointer(Some(1), false);
        assert_eq!(log(&mut i), "9+ 9- 5-");
    }

    /// A key that the phone has held for others stays down with them, whoever holds it, though the phone reads one key
    /// of a fast typist's at a time.
    #[test]
    fn a_key_held_for_others_stays_down_with_them() {
        let mark = Stroke {
            name: "mark-up".to_owned(),
            held: vec![0],
            key: 1,
            times: 1,
            lead_ms: 0,
        };
        let names = ["edit", "up", "5"];
        let phone = || {
            let map = parse(&web_default_text(), None, false).map;
            let i = Input::new(&names, &[KeyKind::Press; 3], map);
            i.that_does(vec![mark.clone()]).one_at_a_time(Some(500))
        };
        let log = |i: &mut Input| log_by(i, &names);
        let pc = |i: &mut Input, code, mods, down| i.pc_key(code, mods, None, down, false);
        let mut i = phone();
        // the two held by the PC's own keys, Alt still down from the first
        assert!(pc(&mut i, Code::KeyE, Mods::ALT, true) && pc(&mut i, Code::ArrowUp, Mods::ALT, true));
        assert_eq!(log(&mut i), "edit+ up+");
        // a digit isn't what it is held for, yet it stays
        run(&mut i, 200);
        assert!(i.pc_key(Code::Digit5, Mods::NONE, Some('5'), true, false));
        assert_eq!(log(&mut i), "up- 5+");
        // by two fingers
        let mut i = phone();
        i.pointer(Some(0), true);
        run(&mut i, 100);
        i.pointer(Some(1), true);
        run(&mut i, 100);
        i.pointer(Some(1), false);
        i.pointer(Some(0), false);
        assert_eq!(log(&mut i), "edit+ up+ up- edit-");
    }

    /// Shift with an arrow holds the key that the phone wants held for it, until Shift comes up: the first press waits
    /// until the phone counts it, those after it go at once, and nothing is let go before the first.
    #[test]
    fn a_lines_keys_stay_down_as_long_as_its_modifier() {
        let mark = |name: &str, key| Stroke {
            name: name.to_owned(),
            held: vec![0],
            key,
            times: 1,
            lead_ms: 850,
        };
        let names = ["edit", "up", "down", "lsk", "5"];
        let phone = || {
            let map = parse(&web_default_text(), None, false).map;
            let i = Input::new(&names, &[KeyKind::Press; 5], map);
            i.that_does(vec![mark("mark-up", 1), mark("mark-down", 2), mark("copy", 3)])
                .one_at_a_time(Some(500))
        };
        let log = |i: &mut Input| log_by(i, &names);
        let pc = |i: &mut Input, code, down| {
            let mods = if code == Code::ShiftLeft {
                Mods::NONE
            } else {
                Mods::SHIFT
            };
            i.pc_key(code, mods, None, down, false)
        };
        let mut i = phone();
        assert!(!pc(&mut i, Code::ShiftLeft, true));
        assert!(pc(&mut i, Code::ArrowUp, true));
        run(&mut i, 849);
        assert_eq!(log(&mut i), "edit+");
        run(&mut i, 1);
        assert_eq!(log(&mut i), "up+");
        run(&mut i, MIN_HOLD_MS);
        pc(&mut i, Code::ArrowUp, false);
        run(&mut i, HELD_APART_MS);
        for (code, edges) in [
            (Code::ArrowUp, "up- up+ up-"),
            (Code::ArrowDown, "down+ down-"),
            (Code::F1, "lsk+ lsk-"),
        ] {
            assert!(pc(&mut i, code, true), "{code}");
            run(&mut i, MIN_HOLD_MS);
            pc(&mut i, code, false);
            assert_eq!(log(&mut i), edges, "{code}");
            run(&mut i, HELD_APART_MS);
        }
        pc(&mut i, Code::ShiftLeft, false);
        assert_eq!(log(&mut i), "edit-");
        // all of it tapped at once; the arrow alone is the arrow again
        run(&mut i, 200);
        for down in [true, false] {
            for code in [Code::ShiftLeft, Code::ArrowUp] {
                pc(&mut i, code, down);
            }
        }
        i.pc_key(Code::ArrowDown, Mods::NONE, None, true, false);
        i.pc_key(Code::ArrowDown, Mods::NONE, None, false, false);
        for _ in 0..1500 {
            run(&mut i, 1);
        }
        assert_eq!(log(&mut i), "edit+ up+ up- edit- down+ down-");
        // a sign typed meanwhile is typed without them
        pc(&mut i, Code::ShiftLeft, true);
        pc(&mut i, Code::ArrowUp, true);
        run(&mut i, 850);
        pc(&mut i, Code::ArrowUp, false);
        i.pc_key(Code::Digit5, Mods::SHIFT, Some('5'), true, false);
        run(&mut i, MIN_HOLD_MS);
        assert_eq!(log(&mut i), "edit+ up+ up- edit- 5+");
        // a click ends the arrow's press, on a phone that reads one key at a time: Shift and the arrow let go all the same
        let mut i = phone();
        pc(&mut i, Code::ShiftLeft, true);
        pc(&mut i, Code::ArrowUp, true);
        run(&mut i, 850);
        i.pointer(Some(4), true);
        for _ in 0..10 {
            run(&mut i, 20);
        }
        pc(&mut i, Code::ShiftLeft, false);
        i.pointer(Some(4), false);
        assert_eq!(log(&mut i), "edit+ up+ up- 5+ 5-");
        pc(&mut i, Code::ArrowUp, false);
        assert_eq!(log(&mut i), "edit-");
        // several tapped before the phone counts the first: each comes, as far apart as the phone wants them
        let mut i = phone();
        pc(&mut i, Code::ShiftLeft, true);
        for code in [Code::ArrowUp, Code::ArrowUp, Code::ArrowDown] {
            pc(&mut i, code, true);
            pc(&mut i, code, false);
        }
        pc(&mut i, Code::ShiftLeft, false);
        let mut at = Vec::new();
        for _ in 0..1500 {
            run(&mut i, 1);
            at.extend(i.take_edges().iter().map(|e| (names[e.key], e.down, i.now_ms)));
        }
        let [first, again] = [850, 850 + MIN_HOLD_MS + HELD_APART_MS];
        let third = again + MIN_HOLD_MS + HELD_APART_MS;
        let end = third + MIN_HOLD_MS;
        assert_eq!(
            at[at.len() - 7..],
            [
                ("up", true, first),
                ("up", false, first + MIN_HOLD_MS),
                ("up", true, again),
                ("up", false, again + MIN_HOLD_MS),
                ("down", true, third),
                ("down", false, end),
                ("edit", false, end),
            ]
        );
    }

    /// A keyboard's line presses while a person reaches its key, the keypad's else; a key held as the phone closes comes
    /// up by its own release.
    #[test]
    fn a_keyboards_key_is_pressed_while_a_person_reaches_it() {
        let mut i = Input::new(&["5", "kb-5"], &[KeyKind::Press; 2], KeyMap::builtin());
        let five = |i: &mut Input, down| i.pc_key(Code::Digit5, Mods::NONE, None, down, false);
        i.set_reached(Some(&[1]));
        assert!(five(&mut i, true));
        assert_eq!(i.keys_down(), [1]);
        run(&mut i, 100);
        i.set_reached(Some(&[0]));
        assert!(five(&mut i, false));
        assert!(!i.any_down());
        assert!(five(&mut i, true));
        assert_eq!(i.keys_down(), [0]);
        // a phone of one position: every key is reached
        i.set_reached(None);
        run(&mut i, 100);
        assert!(five(&mut i, false) && five(&mut i, true));
        assert!(i.is_down(1));
    }

    #[test]
    fn a_release_naming_no_key_lets_go_of_every_pointers_key() {
        let mut i = input();
        i.pointer(Some(2), true);
        i.pointer(Some(0), true);
        run(&mut i, 100);
        i.pointer(None, false);
        assert_eq!(log(&mut i), "9+ 2+ 2- 9-");
        // a press naming no key, or one past the set, presses nothing; a release past the set lets go of nothing
        run(&mut i, 100);
        i.pointer(None, true);
        i.pointer(Some(99), true);
        i.pointer(Some(0), true);
        run(&mut i, 100);
        i.pointer(Some(99), false);
        assert!(i.is_down(0));
        i.pointer(Some(0), false);
        assert_eq!(log(&mut i), "2+ 2-");
    }

    #[test]
    fn a_plug_under_one_pointer_leaves_another_pointers_key_held() {
        let mut i = input();
        i.pointer(Some(1), true);
        i.pointer(Some(3), true);
        i.pointer(Some(3), false);
        run(&mut i, 100);
        assert!(i.is_down(1));
        i.pointer(Some(1), false);
        assert_eq!(log(&mut i), "5+ charger+ 5-");
    }

    #[test]
    fn focus_lost_lets_go_of_every_pointers_key_and_what_waits_still_comes() {
        let mut i = input();
        i.pointer(Some(0), true);
        run(&mut i, 100);
        i.pointer(Some(2), true);
        // the one held long is let go at once, the other at its minimum, and the press that waits is a tap
        i.pointer(Some(2), false);
        i.pointer(Some(2), true);
        i.focus_lost();
        assert_eq!(log(&mut i), "2+ 9+ 2-");
        // the pointers' own releases after it are dropped
        i.pointer(Some(0), false);
        i.pointer(Some(2), false);
        run(&mut i, MIN_HOLD_MS);
        run(&mut i, MIN_GAP_MS);
        run(&mut i, MIN_HOLD_MS);
        assert_eq!(log(&mut i), "9- 9+ 9-");
        run(&mut i, 1_000);
        assert_eq!(log(&mut i), "");
    }

    #[test]
    fn forget_drops_every_pointers_key_without_an_edge() {
        let mut i = input();
        i.pointer(Some(0), true);
        i.pointer(Some(0), true);
        let _ = log(&mut i);
        i.forget();
        i.pointer(Some(0), false);
        run(&mut i, 1_000);
        assert_eq!(log(&mut i), "");
        assert!(!i.is_down(0));
    }

    #[test]
    fn a_quick_tap_is_held_its_minimum_of_the_machines_time() {
        let mut i = input();
        i.tick(1_000);
        i.pointer(Some(1), true);
        i.pointer(Some(1), false); // a 0 ms tap
        assert!(i.is_down(1));
        i.tick(1_000 + MIN_HOLD_MS - 1);
        i.tick(1_000 + MIN_HOLD_MS - 1); // paused: the machine's time stands still, the key stays down
        assert_eq!(log(&mut i), "5+");
        i.tick(1_000 + MIN_HOLD_MS);
        assert_eq!(log(&mut i), "5-");
    }

    #[test]
    fn a_long_press_is_as_long_as_it_is_held() {
        let mut i = input();
        i.pointer(Some(0), true);
        run(&mut i, 2_000);
        assert!(i.is_down(0));
        i.pointer(Some(0), false);
        assert_eq!(log(&mut i), "2+ 2-");
    }

    #[test]
    fn a_quick_double_tap_is_two_presses_with_the_gap_between() {
        let mut i = input();
        i.tick(500);
        // two 10 ms taps 10 ms apart (2-2 for "b"): the second waits for the first's minimum, then the gap
        i.pointer(Some(0), true);
        run(&mut i, 10);
        i.pointer(Some(0), false);
        run(&mut i, 10);
        i.pointer(Some(0), true);
        run(&mut i, 10);
        i.pointer(Some(0), false);
        assert_eq!(log(&mut i), "2+");
        i.tick(500 + MIN_HOLD_MS);
        assert_eq!(log(&mut i), "2-");
        i.tick(500 + MIN_HOLD_MS + MIN_GAP_MS - 1);
        assert_eq!(log(&mut i), "");
        i.tick(500 + MIN_HOLD_MS + MIN_GAP_MS);
        assert_eq!(log(&mut i), "2+");
        i.tick(500 + 2 * MIN_HOLD_MS + MIN_GAP_MS);
        assert_eq!(log(&mut i), "2-");
        assert_eq!(i.n_edges, 4);
    }

    #[test]
    fn quick_taps_on_different_keys_come_one_after_the_other() {
        let mut i = input();
        i.tick(500);
        // on a slow phone all three come within a few milliseconds of its time
        for k in [0, 1, 2] {
            i.pointer(Some(k), true);
            i.pointer(Some(k), false);
            run(&mut i, 5);
        }
        assert_eq!(log(&mut i), "2+");
        i.tick(500 + MIN_HOLD_MS);
        assert_eq!(log(&mut i), "2- 5+");
        i.tick(500 + 2 * MIN_HOLD_MS);
        assert_eq!(log(&mut i), "5- 9+");
        i.tick(500 + 3 * MIN_HOLD_MS);
        assert_eq!(log(&mut i), "9-");
        // past the minimum the next key's press comes at once
        i.pointer(Some(0), true);
        run(&mut i, MIN_HOLD_MS);
        i.pointer(Some(0), false);
        i.pointer(Some(1), true);
        assert_eq!(log(&mut i), "2+ 2- 5+");
    }

    #[test]
    fn two_fingers_down_together_stay_a_chord_and_so_do_two_that_waited() {
        let mut i = input();
        i.tick(500);
        i.pointer(Some(0), true);
        i.pointer(Some(1), true);
        assert_eq!(log(&mut i), "2+ 5+");
        run(&mut i, 100);
        i.pointer(None, false);
        run(&mut i, 100);
        assert_eq!(log(&mut i), "2- 5-");
        // a tap, then two fingers held before it has ended: both come down together, in their order
        i.pointer(Some(2), true);
        i.pointer(Some(2), false);
        i.pointer(Some(1), true);
        i.pointer(Some(0), true);
        assert_eq!(log(&mut i), "9+");
        run(&mut i, MIN_HOLD_MS);
        assert_eq!(log(&mut i), "9- 5+ 2+");
        run(&mut i, 500);
        i.pointer(Some(1), false);
        i.pointer(Some(0), false);
        assert_eq!(log(&mut i), "5- 2-");
    }

    #[test]
    fn a_press_that_waited_and_is_still_held_is_held_until_its_release() {
        let mut i = input();
        i.pointer(Some(0), true);
        i.pointer(Some(0), false);
        i.pointer(Some(0), true); // the second press comes at once, and stays
        run(&mut i, MIN_HOLD_MS);
        run(&mut i, MIN_GAP_MS);
        run(&mut i, 500);
        assert!(i.is_down(0));
        i.pointer(Some(0), false);
        assert_eq!(log(&mut i), "2+ 2- 2+ 2-");
    }

    fn keyboard(i: &mut Input, code: Code, down: bool) {
        assert!(i.pc_key(code, Mods::NONE, None, down, false));
    }

    fn tap(i: &mut Input, code: Code) {
        keyboard(i, code, true);
        keyboard(i, code, false);
    }

    #[test]
    fn a_keyboard_tap_between_slices_lasts_the_minimum_in_machine_time() {
        let mut i = input();
        i.tick(500);
        tap(&mut i, Code::Digit5);
        assert_eq!(log(&mut i), "5+");
        i.tick(500);
        i.tick(559);
        assert!(i.is_down(1));
        assert_eq!(log(&mut i), "");
        i.tick(560);
        assert_eq!(log(&mut i), "5-");
        i.tick(560 + MIN_GAP_MS);
        keyboard(&mut i, Code::Digit5, true);
        i.tick(2_000);
        assert_eq!(log(&mut i), "5+");
        keyboard(&mut i, Code::Digit5, false);
        assert_eq!(log(&mut i), "5-");
    }

    #[test]
    fn a_second_keyboard_tap_waits_for_the_actual_up_then_the_gap() {
        let mut i = input();
        tap(&mut i, Code::Digit5);
        tap(&mut i, Code::Digit5);
        assert_eq!(log(&mut i), "5+");
        // A long slice crosses both nominal deadlines. The gap starts only now.
        i.tick(200);
        assert_eq!(log(&mut i), "5-");
        let again = 200 + MIN_GAP_MS;
        i.tick(again - 1);
        assert_eq!(log(&mut i), "");
        i.tick(again);
        assert_eq!(log(&mut i), "5+");
        i.tick(again + MIN_HOLD_MS - 1);
        assert!(i.is_down(1));
        i.tick(again + MIN_HOLD_MS);
        assert_eq!(log(&mut i), "5-");
    }

    #[test]
    fn typing_keeps_the_order_of_the_keys_even_across_a_gap_and_a_remap() {
        let mut i = input();
        tap(&mut i, Code::Digit9);
        i.tick(60);
        assert_eq!(log(&mut i), "9+ 9-");
        let again = 60 + MIN_GAP_MS;
        i.tick(again - 1);
        tap(&mut i, Code::Digit9);
        keyboard(&mut i, Code::Digit2, true);
        i.set_map(KeyMap::default());
        keyboard(&mut i, Code::Digit2, false);
        assert_eq!(log(&mut i), "");
        i.tick(again);
        assert_eq!(log(&mut i), "9+");
        i.tick(again + MIN_HOLD_MS);
        assert_eq!(log(&mut i), "9- 2+");
        i.tick(again + 2 * MIN_HOLD_MS);
        assert_eq!(log(&mut i), "2-");
    }

    #[test]
    fn a_chord_keeps_both_downs_and_the_release_order() {
        let mut i = input();
        keyboard(&mut i, Code::Digit2, true);
        i.tick(20);
        keyboard(&mut i, Code::Digit9, true);
        i.tick(30);
        keyboard(&mut i, Code::Digit9, false);
        i.tick(35);
        keyboard(&mut i, Code::Digit2, false);
        i.tick(60);
        assert_eq!(log(&mut i), "2+ 9+");
        i.tick(80);
        assert_eq!(log(&mut i), "9- 2-");
    }

    #[test]
    fn two_keys_held_together_while_waiting_still_form_a_chord() {
        let mut i = input();
        tap(&mut i, Code::Digit2);
        keyboard(&mut i, Code::Digit2, true);
        keyboard(&mut i, Code::Digit9, true);
        i.tick(60);
        keyboard(&mut i, Code::Digit2, false);
        keyboard(&mut i, Code::Digit9, false);
        assert_eq!(log(&mut i), "2+ 2-");
        i.tick(60 + MIN_GAP_MS);
        assert_eq!(log(&mut i), "2+ 9+");
        i.tick(60 + MIN_GAP_MS + MIN_HOLD_MS);
        assert_eq!(log(&mut i), "2- 9-");
    }

    #[test]
    fn two_bindings_of_one_held_key_do_not_extend_the_press() {
        let mut i = input();
        keyboard(&mut i, Code::Digit5, true);
        i.tick(50);
        keyboard(&mut i, Code::Numpad5, true);
        keyboard(&mut i, Code::Digit5, false);
        i.tick(60);
        keyboard(&mut i, Code::Numpad5, false);
        assert_eq!(log(&mut i), "5+ 5-");
    }

    /// A timed hold given for later begins then and lasts its time; one whose time has passed begins at once.
    #[test]
    fn a_hold_for_later_begins_at_its_time() {
        let mut i = input();
        i.tick(1_000);
        i.hold_at(1, 1_040, 1_500);
        assert_eq!(log(&mut i), "");
        i.tick(1_039);
        assert_eq!(log(&mut i), "");
        i.tick(1_040);
        assert_eq!(log(&mut i), "5+");
        i.tick(2_539);
        assert_eq!(log(&mut i), "");
        i.tick(2_540);
        assert_eq!(log(&mut i), "5-");
        i.hold_at(1, 2_000, 200);
        assert_eq!(log(&mut i), "5+");
        // a restore forgets one still to begin
        i.tick(3_000);
        assert_eq!(log(&mut i), "5-");
        i.hold_at(1, 4_000, 200);
        i.forget();
        i.tick(4_000);
        assert_eq!(log(&mut i), "");
    }

    #[test]
    fn pending_keyboard_input_does_not_delay_a_plug_or_timed_hold() {
        let mut i = input();
        tap(&mut i, Code::Digit9);
        tap(&mut i, Code::Digit5);
        tap(&mut i, Code::KeyC);
        i.hold(0, 200);
        assert_eq!(log(&mut i), "9+ charger+ 2+");
        i.tick(60);
        assert_eq!(log(&mut i), "9- 5+");
        i.tick(120);
        assert_eq!(log(&mut i), "5-");
        i.tick(200);
        assert_eq!(log(&mut i), "2-");
    }

    /// Digits typed faster than the phone takes them, then a click, and one more digit: each in its turn.
    #[test]
    fn a_click_comes_after_what_was_typed_before_it() {
        // a phone that reads two keys at once gets a typed one while the click before it still has its minimum
        for (one_at_a_time, last) in [(None, "2+ 9+ 2- 9-"), (Some(700), "2+ 2- 9+ 9-")] {
            let mut i = input().one_at_a_time(one_at_a_time);
            tap(&mut i, Code::Digit9);
            tap(&mut i, Code::Digit5);
            i.pointer(Some(0), true);
            i.pointer(Some(0), false);
            tap(&mut i, Code::Digit9);
            for _ in 0..30 {
                run(&mut i, 10);
            }
            assert_eq!(log(&mut i), format!("9+ 9- 5+ 5- {last}"));
        }
    }

    #[test]
    fn a_pending_keyboard_tap_comes_after_focus_loss_and_not_after_a_restore() {
        for restore in [false, true] {
            let mut i = input();
            tap(&mut i, Code::Digit5);
            keyboard(&mut i, Code::Digit2, true);
            assert_eq!(log(&mut i), "5+");
            if restore {
                i.forget();
            } else {
                i.focus_lost();
            }
            assert_eq!(log(&mut i), "");
            // its release went to another window, or comes late
            keyboard(&mut i, Code::Digit2, false);
            i.tick(MIN_HOLD_MS);
            i.tick(2 * MIN_HOLD_MS);
            assert_eq!(log(&mut i), if restore { "" } else { "5- 2+ 2-" });
            assert!(!i.any_down());
        }
    }

    #[test]
    fn a_key_past_those_it_follows_is_not_pressed() {
        let mut i = input();
        for name in W3C_NAMES.iter().filter(|n| n.starts_with('F')).take(MAX_DOWN) {
            let code = name.parse().expect("a key's name");
            let _ = i.pc_key(code, Mods::NONE, None, true, false);
        }
        assert_eq!(i.pc.len(), MAX_DOWN);
        let _ = log(&mut i);
        tap(&mut i, Code::Digit5);
        assert_eq!(log(&mut i), "");
    }
}
