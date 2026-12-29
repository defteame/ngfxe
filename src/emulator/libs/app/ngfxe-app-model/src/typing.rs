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
//!   a command, or a function of the phone's. So does the space bar with the key for the third signs. A Mac's Command
//!   key is the phone's Ctrl for the few that [`with_command`] says;
//! - with that key held, a sign the table lacks is the third sign of the phone's key at its place ([`crate::keymap`]),
//!   with Shift too the one that the phone has there with both, or else with Shift: what is printed on the phone's key,
//!   for a layout whose own third signs are others;
//! - a letter of another alphabet presses the key at its place, as a capital or a small one, though that types a sign:
//!   the phone's key is where the person finds it;
//! - any other sign presses nothing: another sign in its stead would be a mistake that a person has to find.
//!
//! A key that types no character (Enter, an arrow) isn't asked here: it goes by its place.

use serde::{Deserialize, Serialize};

use crate::keycode::Code;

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

/// Key `key` with the modifiers that the person holds.
const fn as_held(key: usize) -> Aim {
    Aim {
        key,
        level: Level::Held,
        instead: None,
    }
}

/// Whether a character is a letter of another alphabet than the Latin one: Greek and those after it, but for the
/// second block of Latin letters.
fn of_another_alphabet(sign: char) -> bool {
    sign.is_alphabetic() && sign >= '\u{370}' && !('\u{1e00}'..='\u{1eff}').contains(&sign)
}

/// Whether a key held with a Mac's Command key is the phone's, as if with its Ctrl: the letters that a Mac's own
/// programs take so in a text, by the sign the key types or, for a letter of another alphabet, by its place (`code`),
/// and plus and minus, which zoom. All else with Command is the Mac's, the browser's or the window's.
#[must_use]
pub fn with_command(sign: char, code: Code) -> bool {
    let latin = if of_another_alphabet(sign) {
        code.to_string().strip_prefix("Key").and_then(|k| k.chars().next())
    } else {
        Some(sign)
    };
    latin.is_some_and(|c| "acvxz+=-".contains(c.to_ascii_lowercase()))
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
        let found = self.find(sign);
        if (holds.ctrl || holds.third) && sign.is_ascii_alphanumeric() || holds.third && sign == ' ' {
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
        if holds.third {
            return self.third_at(key, holds.shift);
        }
        let own = self.keys.iter().find(|k| k.key == key)?;
        if sign == ACCENT {
            // a layout that has the apostrophe as an accent (US International) has it where the phone has it
            return (own.alone == '\'').then(|| as_held(key));
        }
        if !of_another_alphabet(sign) {
            return None;
        }
        if holds.ctrl {
            return Some(as_held(key));
        }
        let (level, typed) = match own.shift {
            Some(capital) if sign.is_uppercase() => (Level::Shift, capital),
            _ => (Level::Alone, own.alone),
        };
        Some(Aim {
            key,
            level,
            instead: Some(typed),
        })
    }

    /// What key `key` presses with the key for the third signs held, and `shift` with it: its third sign; with Shift the
    /// one it has with both, or else its sign over a figure or a sign. `None` where it has none of these.
    #[must_use]
    pub fn third_at(&self, key: usize, shift: bool) -> Option<Aim> {
        let own = self.keys.iter().find(|k| k.key == key)?;
        let list = if shift { &own.both } else { &own.third };
        if !list.is_empty() {
            return Some(as_held(key));
        }
        let over = own.shift.filter(|_| shift && !own.alone.is_alphabetic());
        over.map(|_| Aim {
            level: Level::Shift,
            ..as_held(key)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCENT, Holds, KeySigns, Level, Typing};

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
        // on the key of another sign, on a letter's, on one that types nothing, on no key of the phone's
        for place in [Some(1), Some(0), Some(2), Some(3), None] {
            for sign in ['№', '`', 'å', 'µ'] {
                assert_eq!(t.aim(sign, place, NONE), None, "{sign}");
            }
        }
        assert_eq!(t.aim('ё', Some(3), NONE), None, "a letter is no Esc");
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
        // where the phone has a sign, that sign
        assert_eq!(aim('є', Some(2), NONE), Some((2, Level::Alone, Some('\''))));
        assert_eq!(aim('Є', Some(2), NONE), Some((2, Level::Shift, Some('"'))));
    }

    /// AltGr of a layout whose own third signs the phone lacks: what the phone's key at the place has.
    #[test]
    fn a_third_sign_the_phone_lacks_is_its_own_at_the_place() {
        let t = typing();
        let both = Holds { shift: true, ..THIRD };
        let aim = |sign, place, holds| t.aim(sign, Some(place), holds).map(|a| (a.key, a.level, a.instead));
        for sign in ['µ', '¥', 'ў', ACCENT] {
            assert_eq!(aim(sign, 0, THIRD), Some((0, Level::Held, None)), "{sign}");
            assert_eq!(aim(sign, 0, both), Some((0, Level::Held, None)), "{sign}");
            assert_eq!(aim(sign, 1, THIRD), Some((1, Level::Held, None)), "{sign}");
            assert_eq!(
                aim(sign, 1, both),
                Some((1, Level::Shift, None)),
                "{sign}: the sign over the figure"
            );
            assert_eq!(aim(sign, 2, THIRD), None, "{sign}: a key with no third sign");
            assert_eq!(aim(sign, 3, THIRD), None, "{sign}: a key that types none");
        }
    }
}
