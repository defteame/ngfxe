// SPDX-License-Identifier: MPL-2.0

//! Typing on a phone's keyboard from the PC's, by the character: a PC key that types a sign presses the phone's keys
//! that make this sign, whatever the PC's layout and wherever the phone has it. The phone's side is its table of signs
//! ([`Typing`], the board's, in its face); the PC's is `KeyboardEvent.key`.
//!
//! The rule ([`Typing::aim`]), which a page's twin has too (`@ngfxe/core`'s `keys.ts`, held to the generated cases):
//!
//! - a sign of the table presses its key with exactly the phone's modifiers it needs, and as many times as it takes,
//!   whatever Shift and AltGr the PC needed for it;
//! - with the phone's Ctrl or its key for the third signs held, a letter or a digit presses its key, held with them:
//!   a command, or a function of the phone's;
//! - a letter of another alphabet presses the letter's key at its place ([`crate::keymap`]), as a capital or a small one;
//! - a sign the table lacks, not a letter, typed without Shift, presses the key at its place where that key types
//!   nothing (Esc, on the key left of 1);
//! - any other sign presses nothing: another sign in its stead would be a mistake that a person has to find.
//!
//! A key that types no character (Enter, an arrow) isn't asked here: it goes by its place.

use serde::{Deserialize, Serialize};

/// What a page gives for a key that types an accent for the letter after it (`KeyboardEvent.key` is `Dead`, which
/// doesn't say which): the combining acute. The letter's own key then gives the letter without it, in Chrome 159 and
/// Firefox 162 on Linux alike, so a page never learns of the accent.
pub const ACCENT: char = '\u{301}';

/// What a phone's keyboard types (the board's key set's `ngfxe_desc::Typing`, as data), its keys by their index in the
/// board's key set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Typing {
    /// Its Shift keys.
    pub shift: Vec<usize>,
    /// The key held for a key's third signs.
    pub third: usize,
    /// The least from another key's press to a move of that key, milliseconds of machine time ([`crate::input`]). A phone
    /// that is behind with its keys judges each by it as it stands by then.
    pub third_apart_ms: u16,
    /// The key held for a program's command. Omitted on a keyboard without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ctrl: Option<usize>,
    /// The keys that open a program each, from the left. Omitted where there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<usize>>", optional))]
    pub programs: Vec<usize>,
    /// The keys that type a sign.
    pub keys: Vec<KeySigns>,
}

/// The signs of a keyboard's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeySigns {
    /// The key.
    pub key: usize,
    /// The sign it types alone.
    pub alone: char,
    /// With Shift. Omitted where it types none so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub shift: Option<char>,
    /// With the key for the third signs: the first at one press, each next one in its place at one more while that key
    /// is held. Omitted likewise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub third: String,
    /// The same with Shift held too. Omitted likewise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub both: String,
}

/// Which of the phone's modifiers are down with a key that a character presses.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Level {
    /// None.
    Alone,
    /// Shift.
    Shift,
    /// The key for the third signs, held through this many presses.
    Third(usize),
    /// Shift with it.
    Both(usize),
    /// Those the person holds.
    Held,
}

/// The phone's modifiers a person holds on the PC.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    /// Its Shift.
    pub shift: bool,
    /// The phone's Ctrl.
    pub ctrl: bool,
    /// Its key for the third signs.
    pub third: bool,
}

/// What a character presses.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Aim {
    /// The key.
    pub key: usize,
    /// The modifiers down with it.
    pub level: Level,
    /// The letter typed in the character's stead, which the phone lacks: a letter of another alphabet.
    pub instead: Option<char>,
}

impl Typing {
    /// The key that types `sign` and the modifiers it needs: the way with the fewest presses.
    #[must_use]
    pub fn find(&self, sign: char) -> Option<(usize, Level)> {
        let on = |level: Level, of: fn(&KeySigns) -> Option<char>| {
            let key = self.keys.iter().find(|k| of(k) == Some(sign));
            key.map(|k| (k.key, level))
        };
        let among = |level: fn(usize) -> Level, of: fn(&KeySigns) -> &str| {
            let times = |k: &KeySigns| Some((k.key, of(k).chars().position(|s| s == sign)? + 1));
            let fewest = self.keys.iter().filter_map(times).min_by_key(|(_, times)| *times);
            fewest.map(|(key, times)| (key, level(times)))
        };
        on(Level::Alone, |k| Some(k.alone))
            .or_else(|| on(Level::Shift, |k| k.shift))
            .or_else(|| among(Level::Third, |k| &k.third))
            .or_else(|| among(Level::Both, |k| &k.both))
    }

    /// Whether `key` is one of its modifiers: Shift, Ctrl, or the key for the third signs.
    #[must_use]
    pub fn is_modifier(&self, key: usize) -> bool {
        self.claims(key) || self.shift.contains(&key)
    }

    /// Whether `key` is a modifier that makes a key held with it the phone's, and no shortcut of the window's
    /// ([`crate::tap`]): Ctrl, and the key for the third signs. Shift is none: the window's shortcuts have it beside an
    /// Alt that is not the phone's.
    #[must_use]
    pub fn claims(&self, key: usize) -> bool {
        self.third == key || self.ctrl == Some(key)
    }

    /// What a PC key that types `sign` presses (the module's rule), or `None`: nothing. `place` is the phone key that
    /// the key map gives the PC key, `holds` what the person holds with it.
    #[must_use]
    pub fn aim(&self, sign: char, place: Option<usize>, holds: Holds) -> Option<Aim> {
        let as_held = |key| Aim {
            key,
            level: Level::Held,
            instead: None,
        };
        let found = self.find(sign);
        if (holds.ctrl || holds.third) && sign.is_ascii_alphanumeric() {
            return found.map(|(key, _)| as_held(key));
        }
        if let Some((key, level)) = found {
            return Some(Aim {
                key,
                level,
                instead: None,
            });
        }
        let key = place?;
        let own = self.keys.iter().find(|k| k.key == key);
        if !sign.is_alphabetic() {
            // a layout that has the apostrophe as an accent (US International) has it where the phone has it
            let stays = own.map_or(!holds.shift, |k| sign == ACCENT && k.alone == '\'');
            return stays.then(|| as_held(key));
        }
        let own = own.filter(|k| k.alone.is_ascii_alphabetic() && !holds.third)?;
        if holds.ctrl {
            return Some(as_held(key));
        }
        let (level, letter) = match own.shift {
            Some(capital) if sign.is_uppercase() => (Level::Shift, capital),
            _ => (Level::Alone, own.alone),
        };
        Some(Aim {
            key,
            level,
            instead: Some(letter),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCENT, Aim, Holds, KeySigns, Level, Typing};

    /// A keyboard of seven keys, each with its index: `a` with two accents 0, `2` with `@` and the euro 1, the apostrophe
    /// 2, Esc 3, Shift 4, Chr 5 and Ctrl 6.
    fn typing() -> Typing {
        let signs = |key, alone, shift, third: &str, both: &str| KeySigns {
            key,
            alone,
            shift,
            third: third.to_owned(),
            both: both.to_owned(),
        };
        Typing {
            shift: vec![4],
            third: 5,
            third_apart_ms: 210,
            ctrl: Some(6),
            programs: vec![],
            keys: vec![
                signs(0, 'a', Some('A'), "áä", "ÁÄ"),
                signs(1, '2', Some('@'), "€", ""),
                signs(2, '\'', Some('"'), "", ""),
            ],
        }
    }

    const NONE: Holds = Holds {
        shift: false,
        ctrl: false,
        third: false,
    };
    const CTRL: Holds = Holds { ctrl: true, ..NONE };
    const THIRD: Holds = Holds { third: true, ..NONE };

    #[test]
    fn a_sign_of_the_phones_presses_its_key_wherever_the_pc_has_it() {
        let t = typing();
        let aim = |sign, place, holds| t.aim(sign, place, holds).map(|a| (a.key, a.level, a.instead));
        for place in [None, Some(0), Some(3)] {
            assert_eq!(aim('a', place, NONE), Some((0, Level::Alone, None)));
            assert_eq!(aim('A', place, NONE), Some((0, Level::Shift, None)));
            // an AltGr held for it on the PC is not the phone's
            assert_eq!(aim('@', place, THIRD), Some((1, Level::Shift, None)));
            assert_eq!(aim('€', place, THIRD), Some((1, Level::Third(1), None)));
            // an accent is as many presses as it is far in its key's list
            assert_eq!(aim('ä', place, NONE), Some((0, Level::Third(2), None)));
            assert_eq!(aim('Ä', place, NONE), Some((0, Level::Both(2), None)));
        }
        // a command, or the phone's own function of a key: what the person holds stays
        assert_eq!(aim('a', Some(1), CTRL), Some((0, Level::Held, None)));
        assert_eq!(aim('A', Some(1), CTRL), Some((0, Level::Held, None)));
        assert_eq!(aim('2', Some(0), THIRD), Some((1, Level::Held, None)));
        assert_eq!([4, 5, 6, 0].map(|k| t.is_modifier(k)), [true, true, true, false]);
        // the window keeps its shortcuts with Shift, and gives up those with the phone's Ctrl and Chr
        assert_eq!([4, 5, 6, 0].map(|k| t.claims(k)), [false, true, true, false]);
    }

    #[test]
    fn a_sign_the_phone_lacks_presses_no_other_sign() {
        let t = typing();
        // on the key of another sign, on a letter's, on no key of the phone's
        for place in [Some(1), Some(0), Some(2), None] {
            assert_eq!(t.aim('№', place, NONE), None);
        }
        // on a key that types nothing it is that key's: Esc, left of 1
        let esc = Some(Aim {
            key: 3,
            level: Level::Held,
            instead: None,
        });
        for sign in ['`', '^', ACCENT] {
            assert_eq!(t.aim(sign, Some(3), NONE), esc);
        }
        assert_eq!(t.aim('ё', Some(3), NONE), None, "a letter is no Esc");
        let shift = Holds { shift: true, ..NONE };
        assert_eq!(t.aim('°', Some(3), shift), None, "nor is a sign over another");
        // an accent waits for its letter, but for the apostrophe's key
        assert_eq!(t.aim(ACCENT, Some(1), NONE), None);
        assert_eq!(t.aim(ACCENT, Some(2), NONE).map(|a| a.key), Some(2));
    }

    #[test]
    fn a_letter_of_another_alphabet_is_the_letter_at_its_place() {
        let t = typing();
        let aim = |sign, place, holds| t.aim(sign, place, holds).map(|a| (a.key, a.level, a.instead));
        assert_eq!(aim('ф', Some(0), NONE), Some((0, Level::Alone, Some('a'))));
        assert_eq!(aim('Ф', Some(0), NONE), Some((0, Level::Shift, Some('A'))));
        assert_eq!(aim('ф', Some(0), CTRL), Some((0, Level::Held, None)), "Ctrl+A");
        // on a sign's key, or made with AltGr, nothing
        assert_eq!(aim('ж', Some(1), NONE), None);
        assert_eq!(aim('µ', Some(0), THIRD), None);
    }
}
