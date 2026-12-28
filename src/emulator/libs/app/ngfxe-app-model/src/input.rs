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
//! - a plug (the charger, a headset, the SIM out of its holder) is not held: each press is one down edge, which the
//!   session resolves against the machine's own state (plug in or pull out);
//! - a keyboard or pointer press holds for at least [`MIN_HOLD_MS`] of machine time. The next press of that key
//!   waits until [`MIN_GAP_MS`] after the up the phone saw. Even when several commands arrive between slices, a
//!   double tap stays two presses. A long press lasts as long as it is held. Menu holds keep their own duration;
//! - keyboard events retain their order while a release or a second press waits, and so do the pointers' presses. Two
//!   downs before the first up still form a chord. Two taps one after the other stay separate even on different keys:
//!   the firmware reads no second key while the first is down;
//! - when the window loses the keyboard, every PC key it held is released, and so is every pointer's key (with its
//!   minimum and waiting presses);
//! - a timed hold ends after machine time, not wall time: paused, the key stays down.
//!
//! The translator runs beside the session (on the native session thread; in the web worker), so the machine time it
//! ticks with is exact at every slice; the window only forwards what the person did.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::keycode::{Code, KeySpec, Mods};
use crate::keymap::KeyMap;

/// The PC keys held at once that it follows.
pub const MAX_DOWN: usize = 16;

/// The least a press holds its key, milliseconds of machine time: twice the shortest press the firmware takes
/// \[C:run\] (`ngfxe run --keys` on RH-20 04.08 and RM-37 03.10, a digit typed on the idle screen): a press of 26.2 ms
/// is never read (the UIF counts it missed), one of 26.9 ms is; a fixed debounce after the press, whatever the keypad's
/// scan phase.
pub const MIN_HOLD_MS: u64 = 60;

/// The least a key stays up between presses, milliseconds of machine time: twice the shortest gap the
/// firmware takes \[C:run\] (the same runs, two presses of one key): 10.2 ms apart they are one press to the dialler,
/// 20.3 ms apart two.
pub const MIN_GAP_MS: u64 = 40;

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

/// The translator.
#[derive(Clone, Debug)]
pub struct Input {
    names: Vec<String>,
    kinds: Vec<KeyKind>,
    map: KeyMap,
    /// The keys a person reaches in the phone's position; `None`: every one.
    reached: Option<Vec<usize>>,
    /// PC keys holding each phone key.
    kbd: Vec<u8>,
    /// Pointers (the mouse, fingers) holding each phone key.
    ptr: Vec<u8>,
    /// Machine milliseconds a press holds each key until ([`MIN_HOLD_MS`]). Zero means none.
    min_until: Vec<u64>,
    /// Machine milliseconds each key went up at, as the phone was told; `None`: not since the start.
    up_at: Vec<Option<u64>>,
    /// The key's minimum is a pointer's press's, not a PC key's.
    min_by_ptr: Vec<bool>,
    /// Pointers' presses waiting for an earlier tap's minimum or their key's gap to pass, in order: the key, and
    /// whether its pointer still holds it (`false`: a quick tap, down for the minimum when its turn comes).
    waiting: VecDeque<(usize, bool)>,
    /// Machine milliseconds a timed hold lets go at; 0: none.
    timed_until: Vec<u64>,
    /// A timed hold waiting to begin: when (machine milliseconds; 0: none) and for how long.
    timed_from: Vec<u64>,
    timed_for: Vec<u64>,
    /// The phone has it down, as it was last told.
    down: Vec<bool>,
    /// The PC keys down now, and the phone key each one pressed.
    pc: Vec<(Code, Option<usize>)>,
    /// Mapped keyboard actions behind a release or a gap. The front up may already have let go of
    /// its holder while the minimum alone still keeps the key down.
    pending: VecDeque<KeyEdge>,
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
            reached: None,
            kbd: vec![0; n],
            ptr: vec![0; n],
            min_until: vec![0; n],
            up_at: vec![None; n],
            min_by_ptr: vec![false; n],
            waiting: VecDeque::new(),
            timed_until: vec![0; n],
            timed_from: vec![0; n],
            timed_for: vec![0; n],
            down: vec![false; n],
            pc: Vec::with_capacity(MAX_DOWN),
            pending: VecDeque::new(),
            now_ms: 0,
            out: Vec::new(),
            n_edges: 0,
            n_repeats_dropped: 0,
        }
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
        if !held {
            self.up_at[k] = Some(self.now_ms);
        }
        self.n_edges += 1;
        self.out.push(KeyEdge { key: k, down: held });
    }

    /// A plug: one press, nothing held.
    fn plug(&mut self, k: usize) {
        self.n_edges += 1;
        self.out.push(KeyEdge { key: k, down: true });
    }

    fn lookup(&self, key: KeySpec) -> Option<usize> {
        let reached = |name: &str| {
            let at = |k| self.kinds[k] == KeyKind::Plug || self.reached.as_ref().is_none_or(|now| now.contains(&k));
            self.key(name).is_some_and(at)
        };
        let t = self.map.lookup_reached(key, reached)?;
        self.key(t)
    }

    /// A PC key went down or up, with the modifiers held and the OS's auto-repeat flag. Returns true when it is the
    /// phone's, so the window keeps it from the rest of the system.
    pub fn pc_key(&mut self, code: Code, mods: Mods, down: bool, repeat: bool) -> bool {
        let slot = self.pc.iter().position(|(c, _)| *c == code);
        if down {
            if let Some(s) = slot {
                // already down: an OS repeat, or a second down without the flag
                self.n_repeats_dropped += 1;
                return self.pc[s].1.is_some();
            }
            if repeat {
                // a repeat of a press it never saw
                self.n_repeats_dropped += 1;
                return false;
            }
            let k = self.lookup(KeySpec::new(code, mods));
            if self.pc.len() < MAX_DOWN {
                self.pc.push((code, k));
            }
            let Some(k) = k else { return false };
            if self.kinds[k] == KeyKind::Plug {
                self.plug(k);
            } else {
                self.keyboard(KeyEdge { key: k, down: true });
            }
            return true;
        }
        let Some(s) = slot else {
            // up with no down seen (pressed before the window had the keyboard): it presses nothing now, but is the
            // phone's if the map says so
            return self.lookup(KeySpec::new(code, mods)).is_some();
        };
        let (_, k) = self.pc.swap_remove(s);
        let Some(k) = k else { return false };
        if self.kinds[k] != KeyKind::Plug {
            self.keyboard(KeyEdge { key: k, down: false });
        }
        true
    }

    /// Apply a keyboard action immediately unless this or an earlier action has to wait.
    fn keyboard(&mut self, edge: KeyEdge) {
        if !self.pending.is_empty() || !self.try_keyboard(edge) {
            self.pending.push_back(edge);
        }
    }

    /// A new down starts its minimum when the phone sees it. An alias of a held key joins that
    /// press without starting the minimum again. An early up releases its holder now and keeps
    /// later keyboard actions behind it until the minimum expires.
    fn try_keyboard(&mut self, edge: KeyEdge) -> bool {
        let k = edge.key;
        if edge.down {
            if self.kbd[k] == 0 && self.must_wait(k) {
                return false;
            }
            if !self.down[k] {
                self.min_until[k] = self.now_ms.saturating_add(MIN_HOLD_MS);
                self.min_by_ptr[k] = false;
            }
            self.kbd[k] = self.kbd[k].saturating_add(1);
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
    /// waits, and so do the presses after it ([`Input::tick`]). A release naming no key releases every key a pointer
    /// holds. A release of a key no pointer holds, or past the board's set, is dropped.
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
            if !self.waiting.is_empty() || self.must_wait(k) || self.tap_ending() {
                self.waiting.push_back((k, true));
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
                if self.ptr[k] != 0 {
                    self.ptr[k] -= 1;
                    self.settle(k);
                } else if let Some(w) = self.waiting.iter_mut().find(|w| **w == (k, true)) {
                    // a press still waiting for its turn, let go first: a tap, down for the minimum when it comes
                    w.1 = false;
                }
            }
            None => {
                for w in &mut self.waiting {
                    w.1 = false;
                }
                for k in 0..n {
                    self.ptr[k] = 0;
                    self.settle(k);
                }
            }
        }
    }

    /// Only the minimum still holds the key. Another press now would give the phone no edge.
    fn only_minimum(&self, k: usize) -> bool {
        self.down[k] && self.kbd[k] == 0 && self.ptr[k] == 0 && self.timed_until[k] == 0 && self.min_until[k] != 0
    }

    /// A pointer's tap already released still holds its key for the minimum: the firmware would not read a second key.
    fn tap_ending(&self) -> bool {
        (0..self.names.len()).any(|k| self.min_by_ptr[k] && self.only_minimum(k))
    }

    /// The key is up, and went up less than the gap ago.
    fn in_gap(&self, k: usize) -> bool {
        !self.down[k] && self.up_at[k].is_some_and(|t| self.now_ms < t + MIN_GAP_MS)
    }

    /// Wait for an earlier press of the key to end, the gap after it, and any waiting pointer presses of it.
    fn must_wait(&self, k: usize) -> bool {
        self.only_minimum(k) || self.in_gap(k) || self.waiting.iter().any(|w| w.0 == k)
    }

    /// The pointers' waiting presses begin in their order, up to the first whose turn has not come: a tap before it
    /// still ending, its key down, or the gap not passed.
    fn start_waiting(&mut self) {
        while let Some(&(k, held)) = self.waiting.front() {
            if self.down[k] || self.in_gap(k) || self.tap_ending() {
                return;
            }
            self.waiting.pop_front();
            if held {
                self.ptr[k] = self.ptr[k].saturating_add(1);
            }
            self.min_until[k] = self.now_ms + MIN_HOLD_MS;
            self.min_by_ptr[k] = true;
            self.settle(k);
        }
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

    /// The machine's time: timed holds whose time has come begin, due ones and pointer minimums release, and pointer
    /// presses whose turn has come begin; then the keyboard actions waiting are taken in their original order.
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
        self.start_waiting();
        while let Some(&edge) = self.pending.front() {
            if !self.try_keyboard(edge) {
                break;
            }
            self.pending.pop_front();
        }
    }

    /// The keyboard went to another window: every PC key releases, then every pointer's key, at once, dropping its
    /// minimum and waiting presses.
    pub fn focus_lost(&mut self) {
        self.pc.clear();
        self.pending.clear();
        for k in 0..self.names.len() {
            if self.kbd[k] != 0 && self.ptr[k] == 0 {
                self.min_until[k] = 0;
            }
            self.kbd[k] = 0;
            self.settle(k);
        }
        self.waiting.clear();
        for k in 0..self.names.len() {
            self.ptr[k] = 0;
            self.min_until[k] = 0;
            self.settle(k);
        }
    }

    /// Forgets every holder without telling the phone: a snapshot was restored, and the machine's keys are the
    /// snapshot's (the session cleared its held-key set without edges too). A PC key still held is then a press this
    /// window never saw: its repeats and release are ignored.
    pub fn forget(&mut self) {
        self.pc.clear();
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
    use super::{Input, KeyKind, MIN_GAP_MS, MIN_HOLD_MS};
    use crate::keycode::{Code, Mods};
    use crate::keymap::KeyMap;

    /// Four keys, the last a plug.
    fn input() -> Input {
        Input::new(
            &["2", "5", "9", "charger"],
            &[KeyKind::Press, KeyKind::Press, KeyKind::Press, KeyKind::Plug],
            KeyMap::builtin(),
        )
    }

    /// The edges given since the last call, as `2+ 5- …`.
    fn log(i: &mut Input) -> String {
        let names = ["2", "5", "9", "charger"];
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

    /// A keyboard's line presses while a person reaches its key, the keypad's else; a key held as the phone closes comes
    /// up by its own release.
    #[test]
    fn a_keyboards_key_is_pressed_while_a_person_reaches_it() {
        let mut i = Input::new(&["5", "kb-5"], &[KeyKind::Press; 2], KeyMap::builtin());
        let five = |i: &mut Input, down| i.pc_key(Code::Digit5, Mods::NONE, down, false);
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
    fn focus_lost_lets_go_of_every_pointers_key_at_once() {
        let mut i = input();
        i.pointer(Some(0), true);
        i.pointer(Some(2), true);
        // within the minimum, and with a press waiting: all of it goes
        i.pointer(Some(2), false);
        i.pointer(Some(2), true);
        i.focus_lost();
        assert_eq!(log(&mut i), "2+ 9+ 2- 9-");
        // the pointers' own releases after it are dropped, and nothing waits
        i.pointer(Some(0), false);
        i.pointer(Some(2), false);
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
        assert!(i.pc_key(code, Mods::NONE, down, false));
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
        i.tick(600);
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
        i.tick(239);
        assert_eq!(log(&mut i), "");
        i.tick(240);
        assert_eq!(log(&mut i), "5+");
        i.tick(299);
        assert!(i.is_down(1));
        i.tick(300);
        assert_eq!(log(&mut i), "5-");
    }

    #[test]
    fn typing_keeps_the_order_of_the_keys_even_across_a_gap_and_a_remap() {
        let mut i = input();
        tap(&mut i, Code::Digit9);
        i.tick(60);
        assert_eq!(log(&mut i), "9+ 9-");
        i.tick(99);
        tap(&mut i, Code::Digit9);
        keyboard(&mut i, Code::Digit2, true);
        i.set_map(KeyMap::default());
        keyboard(&mut i, Code::Digit2, false);
        assert_eq!(log(&mut i), "");
        i.tick(100);
        assert_eq!(log(&mut i), "9+");
        i.tick(160);
        assert_eq!(log(&mut i), "9- 2+");
        i.tick(220);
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
        i.tick(100);
        assert_eq!(log(&mut i), "2+ 9+");
        i.tick(160);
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
    fn pending_keyboard_input_does_not_delay_a_pointer_plug_or_timed_hold() {
        let mut i = input();
        tap(&mut i, Code::Digit9);
        tap(&mut i, Code::Digit5);
        i.pointer(Some(0), true);
        i.pointer(Some(0), false);
        tap(&mut i, Code::KeyC);
        i.hold(0, 200);
        assert_eq!(log(&mut i), "9+ 2+ charger+");
        i.tick(60);
        assert_eq!(log(&mut i), "9- 5+");
        i.tick(120);
        assert_eq!(log(&mut i), "5-");
        i.tick(200);
        assert_eq!(log(&mut i), "2-");
    }

    #[test]
    fn a_pending_keyboard_tap_cannot_cross_focus_loss_or_restore() {
        for restore in [false, true] {
            let mut i = input();
            tap(&mut i, Code::Digit5);
            keyboard(&mut i, Code::Digit2, true);
            assert_eq!(log(&mut i), "5+");
            if restore {
                i.forget();
                assert_eq!(log(&mut i), "");
            } else {
                i.focus_lost();
                assert_eq!(log(&mut i), "5-");
            }
            keyboard(&mut i, Code::Digit2, false);
            i.tick(1_000);
            assert_eq!(log(&mut i), "");
            assert!(!i.any_down());
        }
    }
}
