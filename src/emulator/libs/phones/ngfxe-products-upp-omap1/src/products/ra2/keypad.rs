// SPDX-License-Identifier: MPL-2.0

//! The 9500's keys: the modem's inputs, the cover's keypad with the inner display's four command buttons, and the
//! keyboard.
//!
//! **The modem's**: the power key, the charger, a headset and its button, and the SIM card out of its holder.
//!
//! **On the OMAP's keyboard matrix**: the cover's keys and the command buttons (`cba1` to `cba4`, Nokia's numbers), by the
//! manual's placement matrix \[C:doc\], which the software's scan agrees with \[C:fw: its `EKeyp.dll`, 05.22\].
//!
//! **Behind the keyboard's controller** ([`KeyWire::Controller`]): the keys named `kb-`, each by the byte the
//! controller sends for its press, whose bits 7:1 are its number \[C:fw: the table of `EKeyb.dll`, 05.22, at
//! `0x5009A7C8`, by the scan codes it gives them\]. Its eight application buttons carry the scan codes
//! `EStdKeyApplication0` to `7` in the order they stand in: Desk, Telephone, Messaging, Web, Contacts, Documents,
//! Calendar and My own, each named by the program it opens \[C:run\]. The joystick's push is `kb-stick`. Its directions
//! have the scan codes `EStdKeyDevice6` to `9`: left, right and down by where they move the selection on the desk
//! \[C:run\], and up by what is left \[D\], as it moved nothing from the top row.

use ngfxe_desc::{Ev, Fact, Key, KeyFunction, KeyWire, Keypad, NavKey, PmicInput};

/// An input of the modem's power chip named as a key.
macro_rules! input {
    ($name:literal, $function:ident, $input:ident, $cell:literal) => {
        Key {
            name: $name,
            functions: &[KeyFunction::$function],
            wires: &[("cmt", KeyWire::Pmic(PmicInput::$input))],
            ev: Ev::c(folder!($cell)),
        }
    };
}

/// A key of the cover or a command button: (column, row), the lines of the OMAP's `KBC` and `KBR`.
macro_rules! cover {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[("ape", KeyWire::Matrix { col: $col, row: $row })],
            ev: Ev::c(MATRIX),
        }
    };
}

/// Why a key is at its place in the matrix.
const MATRIX: &str = "doc:ra2/Iss1/06-ra2-BB p. 44 (the keypad placement matrix); survey:9500 (the software, 05.22: \
                      the scan of its EKeyp.dll) [C:fw]";

/// A key of the keyboard, by the byte its controller sends for a press.
macro_rules! qwerty {
    ($name:literal, $byte:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[("ape", KeyWire::Controller { number: $byte >> 1 })],
            ev: Ev::c(KEYBOARD),
        }
    };
}

/// Why a key of the keyboard has its number.
const KEYBOARD: &str = "survey:9500 (the software, 05.22: the scan codes of its EKeyb.dll's table) [C:fw]";

/// The board's keys. A key's index is its id in replay logs.
pub(super) static KEYPAD: Keypad = Keypad {
    keys: &[
        input!(
            "power",
            Power,
            Pwronx,
            "parts.keypad: 'power key on the UEM's PWRONX (CMT)' (the baseband chapter p. 36)"
        ),
        input!(
            "charger",
            Charger,
            Charger,
            "parts.battery: '2-wire charging' (the baseband chapter p. 30); silicon.pmic: the UEM's charger"
        ),
        input!(
            "headset",
            Headset,
            Headset,
            "parts.connector: 'Pop-Port: ... ACI' (the baseband chapter pp. 32-35); the modem's software has the \
             driver of that line (census:dct4), so it ends in the modem's UEM"
        ),
        input!(
            "hook",
            Hook,
            Hook,
            "parts.audio: the microphone for calls is the UEM's codec's (the baseband chapter pp. 12-14), whose \
             HOOKINT reads a headset's button on every phone with a UEM (survey:boards)"
        ),
        input!(
            "simout",
            SimOut,
            SimOut,
            "parts.battery: 'SIM 1.8/3 V on the CMT (UEM + UPP)' (the baseband chapter p. 10)"
        ),
        cover!("lsk", 2, 0),
        cover!("rsk", 3, 0),
        cover!("cba1", 4, 0),
        cover!("cba2", 5, 0),
        cover!("cba3", 4, 1),
        cover!("cba4", 5, 1),
        cover!("up", 1, 0),
        cover!("down", 1, 2),
        cover!("left", 1, 3),
        cover!("right", 1, 4),
        cover!("select", 1, 1),
        cover!("send", 2, 1),
        cover!("end", 3, 1),
        cover!("special", 0, 0),
        cover!("1", 2, 2),
        cover!("2", 3, 2),
        cover!("3", 4, 2),
        cover!("4", 2, 3),
        cover!("5", 3, 3),
        cover!("6", 4, 3),
        cover!("7", 2, 4),
        cover!("8", 3, 4),
        cover!("9", 4, 4),
        cover!("*", 5, 2),
        cover!("0", 5, 3),
        cover!("#", 5, 4),
        qwerty!("kb-desk", 0x3E),
        qwerty!("kb-telephone", 0x3A),
        qwerty!("kb-messaging", 0x38),
        qwerty!("kb-web", 0x32),
        qwerty!("kb-contacts", 0x36),
        qwerty!("kb-documents", 0x3C),
        qwerty!("kb-calendar", 0x34),
        qwerty!("kb-myown", 0x30),
        qwerty!("kb-esc", 0x4E),
        qwerty!("kb-1", 0x4C),
        qwerty!("kb-2", 0x4A),
        qwerty!("kb-3", 0x48),
        qwerty!("kb-4", 0x40),
        qwerty!("kb-5", 0x42),
        qwerty!("kb-6", 0x44),
        qwerty!("kb-7", 0x46),
        qwerty!("kb-8", 0xAC),
        qwerty!("kb-9", 0xA4),
        qwerty!("kb-0", 0xA6),
        qwerty!("kb-equals", 0xA2),
        qwerty!("kb-backspace", 0xA0),
        qwerty!("kb-tab", 0x5E),
        qwerty!("kb-q", 0x5C),
        qwerty!("kb-w", 0x5A),
        qwerty!("kb-e", 0x58),
        qwerty!("kb-r", 0x50),
        qwerty!("kb-t", 0x52),
        qwerty!("kb-y", 0x54),
        qwerty!("kb-u", 0x56),
        qwerty!("kb-i", 0xAE),
        qwerty!("kb-o", 0xB4),
        qwerty!("kb-p", 0xB6),
        qwerty!("kb-caps", 0x6E),
        qwerty!("kb-a", 0x6C),
        qwerty!("kb-s", 0x6A),
        qwerty!("kb-d", 0x68),
        qwerty!("kb-f", 0x60),
        qwerty!("kb-g", 0x62),
        qwerty!("kb-h", 0x64),
        qwerty!("kb-j", 0x66),
        qwerty!("kb-k", 0xBE),
        qwerty!("kb-l", 0x94),
        qwerty!("kb-hash", 0xB2),
        qwerty!("kb-enter", 0xB0),
        qwerty!("kb-lshift", 0x1E),
        qwerty!("kb-z", 0x7C),
        qwerty!("kb-x", 0x7A),
        qwerty!("kb-c", 0x78),
        qwerty!("kb-v", 0x70),
        qwerty!("kb-b", 0x72),
        qwerty!("kb-n", 0x74),
        qwerty!("kb-m", 0x76),
        qwerty!("kb-comma", 0x9A),
        qwerty!("kb-fullstop", 0x98),
        qwerty!("kb-slash", 0xB8),
        qwerty!("kb-semicolon", 0x96),
        qwerty!("kb-quote", 0x92),
        qwerty!("kb-rshift", 0x10),
        qwerty!("kb-ctrl", 0x2E),
        qwerty!("kb-func", 0x8C),
        qwerty!("kb-menu", 0x20),
        qwerty!("kb-space", 0x90),
        qwerty!("kb-up", 0x84),
        qwerty!("kb-down", 0x82),
        qwerty!("kb-left", 0x86),
        qwerty!("kb-right", 0x88),
        qwerty!("kb-stick", 0x80),
        qwerty!("kb-stick-left", 0xA8),
        qwerty!("kb-stick-right", 0xAA),
        qwerty!("kb-stick-up", 0xBA),
        qwerty!("kb-stick-down", 0xBC),
    ],
    titles: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        folder!("parts.keypad: the cover keypad's '4-way + push' (the baseband chapter pp. 43-44)"),
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

#[cfg(test)]
mod tests {
    extern crate std;

    use std::collections::BTreeSet;

    use super::*;

    /// Twenty-six keys on the matrix, sixty-six on the keyboard and the joystick's five, no name and no wire twice; the
    /// numbers are bits 7:1 of a byte below the controller's own.
    #[test]
    fn every_key_has_a_name_and_a_wire_of_its_own() {
        let names: BTreeSet<&str> = KEYPAD.keys.iter().map(|k| k.name).collect();
        assert_eq!(names.len(), KEYPAD.keys.len());
        let (mut matrix, mut numbers) = (BTreeSet::new(), BTreeSet::new());
        for k in KEYPAD.keys {
            match k.wires {
                [("ape", KeyWire::Matrix { col, row })] => {
                    assert!(*col < 6 && *row < 5 && matrix.insert((*col, *row)), "{}", k.name);
                }
                [("ape", KeyWire::Controller { number })] => {
                    assert!(*number < 0xE0 >> 1 && numbers.insert(*number), "{}", k.name);
                    assert!(k.name.starts_with("kb-"), "{}", k.name);
                }
                [("cmt", KeyWire::Pmic(_))] => {}
                _ => panic!("{}: {:?}", k.name, k.wires),
            }
        }
        assert_eq!((matrix.len(), numbers.len()), (26, 66 + 5));
    }
}
