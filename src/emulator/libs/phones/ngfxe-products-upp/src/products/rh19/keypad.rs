// SPDX-License-Identifier: MPL-2.0

//! The 3100's key set ([`KEYPAD_RH19`], board `rh19-2701`).
//!
//! It is the 3220's matrix ([`crate::products::rh37::keypad`]) with 5 off it: Left, Right and 5 each ground a line of
//! their own, so that several keys can be pressed at once in games (the baseband chapter p.31). Left grounds row 5 and
//! Right column 0, as on the 3220; 5 grounds column 5, the keyboard's sixth column line, which the schematic names COL5
//! (06.31 types 5 so \[C:run\]; read as GenIO 2 first, it typed nothing). The other 17 keys sit at the 22's positions,
//! and its builds' key-code table is the 6610i's: 03.10's equals 6610i 03.10's entry for entry, and 06.31's differs in
//! its last entry only. There are no volume keys.

use ngfxe_desc::{Ev, Fact, Key, KeyWire, Keypad, NavKey, SecondKey};

use crate::shared::keypad::{CHARGER, HEADSET, HOOK, POWER, SIMOUT, UPP};

/// The evidence of the 3100's matrix positions: its key-code table read against the 6610i's, and the schematic's
/// groups.
const MATRIX_RH19_EV: Ev = Ev::c(
    "survey:boards (RH-19 03.10's key-code table at 0x0152C3C0 equals 6610i 03.10's entry for entry, 06.31's \
     differs in its last entry only; the schematic p.5 puts these 17 keys on the ROW0-ROW4 by COL1-COL4 matrix)",
);

/// A key of the 3100's matrix: (column, row) in the firmware's bits.
macro_rules! matrix_rh19 {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Matrix { col: $col, row: $row })],
            ev: MATRIX_RH19_EV,
        }
    };
}

/// The 3100's keys: the 22's order without the volume keys, Left, Right and 5 off the matrix in their places, the
/// UEM's inputs last.
pub static KEYPAD_RH19: Keypad = Keypad {
    keys: &[
        // Left grounds row 5: port 1 bit 5
        Key {
            name: "left",
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: 1, bit: 5 })],
            ev: Ev::c("survey:boards (the baseband chapter p.31; the schematic p.5: S310 grounds ROW5, KEYB(10), R5)"),
        },
        matrix_rh19!("lsk", 1, 1),
        matrix_rh19!("1", 1, 2),
        matrix_rh19!("2", 1, 3),
        matrix_rh19!("3", 1, 4),
        matrix_rh19!("send", 2, 0),
        matrix_rh19!("up", 2, 1),
        matrix_rh19!("4", 2, 2),
        // 5 grounds column 5: port 0 bit 5
        Key {
            name: "5",
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: 0, bit: 5 })],
            ev: Ev::c(
                "survey:boards (the baseband chapter p.31; the schematic p.5: S323 grounds COL5); survey:runs (06.31 \
                 types 5 with it on port 0 bit 5, and nothing with it on GenIO 2) [C:run]",
            ),
        },
        matrix_rh19!("6", 2, 4),
        matrix_rh19!("end", 3, 0),
        matrix_rh19!("down", 3, 1),
        matrix_rh19!("7", 3, 2),
        matrix_rh19!("8", 3, 3),
        matrix_rh19!("9", 3, 4),
        // Right grounds column 0: port 0 bit 0
        Key {
            name: "right",
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: 0, bit: 0 })],
            ev: Ev::c("survey:boards (the baseband chapter p.31; the schematic p.5: S313 grounds COL0, KEYB(0), S0)"),
        },
        matrix_rh19!("rsk", 4, 1),
        matrix_rh19!("*", 4, 2),
        matrix_rh19!("0", 4, 3),
        matrix_rh19!("#", 4, 4),
        POWER,
        CHARGER,
        HEADSET,
        HOOK,
        SIMOUT,
    ],
    titles: &[],
    marks: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "the product catalog, its folder dct4/3100-rh19, lead.webp (one key with four arrows)",
    ),
    typing: None,
    start_hold_ms: Keypad::START_HOLD_MS,
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: Keypad::POWER,
    telephone_start: None,
    photo_within_ms: None,
    second: Fact::s(
        SecondKey::Missed { short_ms: 700 },
        "survey:runs (03.10 and 06.31, nine digits on the idle screen, each pressed before the last one was up: 5 is \
         left out, whose key is pressed while 4 is down; 0 held for 700 ms types 0, for 800 ms it opens the browser) \
         [C:run]",
    ),
    strokes: &[Keypad::PLUS],
};

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use ngfxe_desc::KeyWire;

    use super::KEYPAD_RH19;
    use crate::shared::keypad::{KEYPAD_22, wire};

    /// The 3100's set: the 22's matrix without column 0, row 0's columns 1 and 4 and 5's position; Left and Right on
    /// the 3220's port lines, 5 on column 5's; no volume keys; the 22's UEM inputs; each name once.
    #[test]
    fn the_3100_s_set_is_the_22_s_matrix_with_three_keys_off_it() {
        let names: Vec<&str> = KEYPAD_RH19.keys.iter().map(|k| k.name).collect();
        assert_eq!(names.len(), 25);
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "each name once");
        assert!(!names.contains(&"volup") && !names.contains(&"voldown") && !names.contains(&"select"));
        let mut matrix = 0;
        for k in KEYPAD_RH19.keys {
            let theirs = KEYPAD_22
                .keys
                .iter()
                .find(|o| o.name == k.name)
                .expect("a key of the 22's");
            match wire(k) {
                KeyWire::Matrix { col, row } => {
                    matrix += 1;
                    assert!((1..=4).contains(&col) && row <= 4, "{}", k.name);
                    assert_eq!(wire(theirs), wire(k), "{}: the 22's position", k.name);
                }
                KeyWire::Line { port, bit } => match k.name {
                    "left" => assert_eq!((port, bit), (1, 5)),
                    "right" => assert_eq!((port, bit), (0, 0)),
                    "5" => assert_eq!((port, bit), (0, 5)),
                    n => panic!("{n} on a port line"),
                },
                KeyWire::Pin { .. } => panic!("{} on a GenIO pin", k.name),
                KeyWire::PinMatrix { .. } => panic!("{}: a matrix column on a pin", k.name),
                KeyWire::UsbCable => panic!("{}: no USB controller", k.name),
                KeyWire::Controller { .. } => panic!("{}: no keyboard controller", k.name),
                KeyWire::Pmic(_) => {
                    assert_eq!(wire(theirs), wire(k), "{}", k.name);
                    assert_eq!(theirs.functions, k.functions, "{}", k.name);
                }
            }
        }
        assert_eq!(matrix, 17);
    }
}
