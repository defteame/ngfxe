// SPDX-License-Identifier: MPL-2.0

//! The 3220's key set ([`KEYPAD_RH37`], board `rh37-6253`).
//!
//! It is the 22's matrix ([`crate::shared::keypad`]) without column 0 and with no keys on row 0's columns 1 and 4: the
//! digits, `*`, `#`, the soft keys, Send, End, Up and Down at the 6220's positions, with the 6220's ids in its
//! firmware's key table. Left and Right are off the matrix, each grounding one port line (port 1 bit 5, port 0 bit 0);
//! select is on GenIO 0, which its keypad driver routes to GenIO interrupt line 5; there are no volume keys. The power
//! key and the plugs are the UEM's, as on the 22 (the UEMEK's inputs are the UEM's).

use ngfxe_desc::{Ev, Fact, Key, KeyWire, Keypad, NavKey};

use crate::shared::keypad::{CHARGER, HEADSET, HOOK, POWER, SIMOUT, UPP};

/// The evidence of the 3220's matrix positions: its key table read, and four of them typed.
const MATRIX_RH37_EV: Ev = Ev::c(
    "survey:dossiers (the key table, indexed row x 4 + column - 1 over columns 1-4: the 6220's positions and ids; 1, \
     2, 4 and * typed on the idle screen)",
);

/// A key of the 3220's matrix: (column, row) in the firmware's bits.
macro_rules! matrix_rh37 {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Matrix { col: $col, row: $row })],
            ev: MATRIX_RH37_EV,
        }
    };
}

/// The 3220's keys: the 22's order without the volume keys, select after the matrix, the UEM's inputs last.
pub static KEYPAD_RH37: Keypad = Keypad {
    keys: &[
        // Left grounds row 5: port 1 bit 5, which the scan reads (GenIO 45)
        Key {
            name: "left",
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: 1, bit: 5 })],
            ev: Ev::c(
                "survey:dossiers (SCH A-4, A-6: Left grounds row 5); survey:dossiers (its record, the 6220's id)",
            ),
        },
        matrix_rh37!("lsk", 1, 1),
        matrix_rh37!("1", 1, 2),
        matrix_rh37!("2", 1, 3),
        matrix_rh37!("3", 1, 4),
        matrix_rh37!("send", 2, 0),
        matrix_rh37!("up", 2, 1),
        matrix_rh37!("4", 2, 2),
        matrix_rh37!("5", 2, 3),
        matrix_rh37!("6", 2, 4),
        matrix_rh37!("end", 3, 0),
        matrix_rh37!("down", 3, 1),
        matrix_rh37!("7", 3, 2),
        matrix_rh37!("8", 3, 3),
        matrix_rh37!("9", 3, 4),
        // Right grounds column 0: port 0 bit 0 (GenIO 34)
        Key {
            name: "right",
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: 0, bit: 0 })],
            ev: Ev::c(
                "survey:dossiers (SCH A-4, A-6: Right grounds column 0); survey:dossiers (its record, the 6220's id)",
            ),
        },
        matrix_rh37!("rsk", 4, 1),
        matrix_rh37!("*", 4, 2),
        matrix_rh37!("0", 4, 3),
        matrix_rh37!("#", 4, 4),
        // select grounds column 5, which is GenIO 0 (ball C14); the keypad's pin driver routes it to GenIO interrupt
        // line 5, which raises on either edge
        Key {
            name: "select",
            functions: &[],
            wires: &[(UPP, KeyWire::Pin { bank: 0, line: 0 })],
            ev: Ev::c(
                "survey:dossiers (SCH A-4, A-6; kbd_genio routes GenIO 0 to line 5, CTSI 0x413); survey:dossiers (its \
                 record, an id of its own)",
            ),
        },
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
        "the product catalog, its folder dct4/3220-rh37, lead.webp (one square key, its middle the third \
         selection key)",
    ),
    typing: None,
    start_hold_ms: Keypad::START_HOLD_MS,
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: Keypad::POWER,
    telephone_start: None,
    photo_within_ms: None,
    second: Keypad::SECOND_MISSED,
    strokes: &[Keypad::PLUS],
};

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use ngfxe_desc::KeyWire;

    use super::KEYPAD_RH37;
    use crate::shared::keypad::{KEYPAD_22, wire};

    /// The 3220's set: the 22's matrix (shared keys at the 22's positions) without column 0 and row 0's columns 1 and
    /// 4, Left and Right on port lines, select on GenIO 0, no volume keys, the 22's UEM inputs; each name once.
    #[test]
    fn the_3220_s_set_is_the_22_s_matrix_without_column_0_and_its_three_keys_off_it() {
        let names: Vec<&str> = KEYPAD_RH37.keys.iter().map(|k| k.name).collect();
        assert_eq!(names.len(), 26);
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "each name once");
        assert!(!names.contains(&"volup") && !names.contains(&"voldown"));
        let mut matrix = 0;
        for k in KEYPAD_RH37.keys {
            match wire(k) {
                KeyWire::Matrix { col, row } => {
                    matrix += 1;
                    assert!((1..=4).contains(&col) && row <= 4, "{}", k.name);
                    assert!(!(row == 0 && (col == 1 || col == 4)), "{}: no key there", k.name);
                    let theirs = KEYPAD_22
                        .keys
                        .iter()
                        .find(|o| o.name == k.name)
                        .expect("a key of the 22's");
                    assert_eq!(wire(theirs), wire(k), "{}: the 22's position", k.name);
                }
                KeyWire::Line { port, bit } => match k.name {
                    "left" => assert_eq!((port, bit), (1, 5)),
                    "right" => assert_eq!((port, bit), (0, 0)),
                    n => panic!("{n} on a port line"),
                },
                KeyWire::Pin { bank, line } => assert_eq!((k.name, bank, line), ("select", 0, 0)),
                KeyWire::PinMatrix { .. } => panic!("{}: a matrix column on a pin", k.name),
                KeyWire::UsbCable => panic!("{}: no USB controller", k.name),
                KeyWire::Controller { .. } => panic!("{}: no keyboard controller", k.name),
                KeyWire::Pmic(_) => {
                    let theirs = KEYPAD_22
                        .keys
                        .iter()
                        .find(|o| o.name == k.name)
                        .expect("a key of the 22's");
                    assert_eq!(wire(theirs), wire(k), "{}", k.name);
                    assert_eq!(theirs.functions, k.functions, "{}", k.name);
                }
            }
        }
        assert_eq!(matrix, 18);
    }
}
