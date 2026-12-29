// SPDX-License-Identifier: MPL-2.0

//! What the 9500's keyboard types: the signs of its keys alone, with Shift and with Chr; and its Ctrl and program keys.
//!
//! The software has a table of them for each keyboard Nokia made the phone with \[C:fw: its `EKdata.dll`, 05.22\], and
//! takes the one whose number the modem tells it (item 26 of the product profile, which Nokia's dictionary of the
//! phone's service data calls the keyboard's). The table here is that of keyboard 10, whose signs are the ones
//! on the keys of the phone in Nokia's press photograph.
//!
//! With Chr held a letter's key gives its first accented letter, and each more press puts the next one in its place,
//! the first again after the last; with Shift held too, the capitals. The lists here are in the order in which the
//! running phone gives them \[C:run\]. A letter without a list types itself.
//!
//! No key has the grave accent. Chr with the space bar, `=` and the full stop has functions of the phone's own instead
//! of a sign.

use ngfxe_desc::{Ev, Fact, KeySigns, Typing};

/// Which key types what.
const SIGNS: &str = "survey:9500 (the software, 05.22: the tables of its EKdata.dll, the one of keyboard 10) [C:fw]; \
                     run:9500 (05.22, a document typed on: Chr held and each letter pressed 14 times) [C:run]; \
                     web: Nokia's press photograph of the open 9500, straight on (2004, 9500_open_hires.zip): the \
                     same signs on the keys [C:doc]";

/// The keys that type a sign, in their rows.
static KEYS: [KeySigns; 44] = [
    KeySigns::pair("kb-1", '1', '!'),
    KeySigns::pair("kb-2", '2', '@'),
    KeySigns::pair("kb-3", '3', '#'),
    KeySigns::pair("kb-4", '4', '$').and("€", ""),
    KeySigns::pair("kb-5", '5', '%').and("^", ""),
    KeySigns::pair("kb-6", '6', '-').and("_", ""),
    KeySigns::pair("kb-7", '7', '&'),
    KeySigns::pair("kb-8", '8', '*'),
    KeySigns::pair("kb-9", '9', '(').and("{", ""),
    KeySigns::pair("kb-0", '0', ')').and("}", ""),
    KeySigns::pair("kb-equals", '=', '+'),
    KeySigns::letter("kb-q", 'q'),
    KeySigns::letter("kb-w", 'w'),
    KeySigns::letter("kb-e", 'e').and("éèêëęě", "ÉÈÊËĘĚ"),
    KeySigns::letter("kb-r", 'r').and("řŕ", "ŘŔ"),
    KeySigns::letter("kb-t", 't').and("ťþ", "ŤÞ"),
    KeySigns::letter("kb-y", 'y').and("ýÿ", "ÝŸ"),
    KeySigns::letter("kb-u", 'u').and("úùûüůű", "ÚÙÛÜŮŰ"),
    KeySigns::letter("kb-i", 'i').and("íìîïı", "ÍÌÎÏİ"),
    KeySigns::letter("kb-o", 'o').and("óòôöõøőœ", "ÓÒÔÖÕØŐŒ"),
    KeySigns::letter("kb-p", 'p'),
    KeySigns::pair("kb-hash", '[', ']').and("|", ""),
    KeySigns::letter("kb-a", 'a').and("áàâäãæåą", "ÁÀÂÄÃÆÅĄ"),
    KeySigns::letter("kb-s", 's').and("šśşß", "ŠŚŞ"),
    KeySigns::letter("kb-d", 'd').and("ďð", "ĎÐ"),
    KeySigns::letter("kb-f", 'f'),
    KeySigns::letter("kb-g", 'g').and("ğ", "Ğ"),
    KeySigns::letter("kb-h", 'h'),
    KeySigns::letter("kb-j", 'j'),
    KeySigns::letter("kb-k", 'k'),
    KeySigns::letter("kb-l", 'l').and("łĺ", "ŁĹ"),
    KeySigns::pair("kb-semicolon", ';', ':'),
    KeySigns::pair("kb-quote", '\'', '"').and("~", ""),
    KeySigns::letter("kb-z", 'z').and("žźż", "ŽŹŻ"),
    KeySigns::letter("kb-x", 'x'),
    KeySigns::letter("kb-c", 'c').and("çćč", "ÇĆČ"),
    KeySigns::letter("kb-v", 'v'),
    KeySigns::letter("kb-b", 'b'),
    KeySigns::letter("kb-n", 'n').and("ñńň", "ÑŃŇ"),
    KeySigns::letter("kb-m", 'm'),
    KeySigns::pair("kb-slash", '/', '?').and("\\", ""),
    KeySigns::pair("kb-comma", ',', '<'),
    KeySigns::pair("kb-fullstop", '.', '>'),
    KeySigns {
        name: "kb-space",
        alone: ' ',
        shift: None,
        third: "",
        both: "",
    },
];

/// How long Chr stays as it is after a key.
const CHR: &str = "survey:9500 (05.22 running, \"€\" and the fifth accent of e typed over and over: it takes a key \
                   10 ms after its press, for some seconds of its start 100 ms after it, and once a second. With Chr \
                   up 60 or 80 ms after the press the list of signs opens, 120 or 160 ms after it a sign is lost or \
                   another, from 210 ms on all are right) [C:run]";

/// The keyboard's signs. The program keys are those of the scan codes `EStdKeyApplication0` to `7` (the key set's
/// head).
pub(super) const TYPING: Typing = Typing {
    shift: &["kb-lshift", "kb-rshift"],
    third: "kb-func",
    third_apart_ms: Fact::c(210, CHR),
    ctrl: Some("kb-ctrl"),
    programs: &[
        "kb-desk",
        "kb-telephone",
        "kb-messaging",
        "kb-web",
        "kb-contacts",
        "kb-documents",
        "kb-calendar",
        "kb-myown",
    ],
    keys: &KEYS,
    ev: Ev::c(SIGNS),
};

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    /// Every sign of ASCII but the grave accent, and the euro, on one key each.
    #[test]
    fn the_keyboard_types_every_ascii_sign_but_one() {
        let signs = |k: &KeySigns| {
            let one = [Some(k.alone), k.shift].into_iter().flatten();
            one.chain(k.third.chars()).chain(k.both.chars()).collect::<Vec<char>>()
        };
        let mut typed: Vec<char> = KEYS.iter().flat_map(signs).collect();
        typed.retain(|c| c.is_ascii() || *c == '€');
        typed.sort_unstable();
        let mut want: Vec<char> = (' '..='~').filter(|c| *c != '`').collect();
        want.push('€');
        assert_eq!(typed, want);
    }

    /// The factory tells a new phone that it has the keyboard whose signs these are.
    #[test]
    fn the_signs_are_those_of_the_keyboard_a_new_phone_is_given() {
        assert_eq!(crate::products::ra2::profile::KEYBOARD.1, 10);
    }
}
