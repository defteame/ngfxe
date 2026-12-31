// SPDX-License-Identifier: MPL-2.0

//! The 6020's key set ([`KEYPAD_RM30`], board `rm30-r1`).
//!
//! It is the 3220's ([`crate::products::rh37::keypad`]) with three side keys more: volume up and down on row 0's
//! columns 4 and 1, which the 3220 leaves empty, and the push-to-talk key, which grounds GenIO 2, on GenIO interrupt
//! line 7 beside select's 5. Its builds' key table is the 3220's entry for entry, with the push-to-talk key's record
//! beside it (the 5140's id).

use ngfxe_desc::{Ev, Fact, Key, KeyWire, Keypad, NavKey};

use crate::shared::keypad::{CHARGER, HEADSET, HOOK, POWER, SIMOUT, UPP};

/// The evidence of the 6020's matrix positions: its key table read against the 3220's, and the schematic's groups.
const MATRIX_RM30_EV: Ev = Ev::c(
    "survey:boards (RM-30 05.22's key table, its twelve digits at 0x0181A6C0, is RH-37 06.22's entry for entry; the \
     schematic p.7 puts these keys on the ROW0-ROW4 by COL1-COL4 matrix) [C:fw]",
);

/// A key of the 6020's matrix: (column, row) in the firmware's bits.
macro_rules! matrix_rm30 {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Matrix { col: $col, row: $row })],
            ev: MATRIX_RM30_EV,
        }
    };
}

/// The 6020's keys: the 22's order, Left and Right off the matrix in their places, select and the push-to-talk key
/// after it, the UEM's inputs last.
pub static KEYPAD_RM30: Keypad = Keypad {
    keys: &[
        // the side keys on the left: ids 0xE00A and 0xE00B
        matrix_rm30!("volup", 4, 0),
        matrix_rm30!("voldown", 1, 0),
        // Left grounds row 5: port 1 bit 5
        Key {
            name: "left",
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: 1, bit: 5 })],
            ev: Ev::c("survey:boards (the schematic p.7: the stick's left grounds ROW5; its record, id 0xE00D)"),
        },
        matrix_rm30!("lsk", 1, 1),
        matrix_rm30!("1", 1, 2),
        matrix_rm30!("2", 1, 3),
        matrix_rm30!("3", 1, 4),
        matrix_rm30!("send", 2, 0),
        matrix_rm30!("up", 2, 1),
        matrix_rm30!("4", 2, 2),
        matrix_rm30!("5", 2, 3),
        matrix_rm30!("6", 2, 4),
        matrix_rm30!("end", 3, 0),
        matrix_rm30!("down", 3, 1),
        matrix_rm30!("7", 3, 2),
        matrix_rm30!("8", 3, 3),
        matrix_rm30!("9", 3, 4),
        // Right grounds column 0: port 0 bit 0
        Key {
            name: "right",
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: 0, bit: 0 })],
            ev: Ev::c("survey:boards (the schematic p.7: the stick's right grounds COL0; its record, id 0xE00E)"),
        },
        matrix_rm30!("rsk", 4, 1),
        matrix_rm30!("*", 4, 2),
        matrix_rm30!("0", 4, 3),
        matrix_rm30!("#", 4, 4),
        // the stick's centre grounds column 5, which is GenIO 0
        Key {
            name: "select",
            functions: &[],
            wires: &[(UPP, KeyWire::Pin { bank: 0, line: 0 })],
            ev: Ev::c(
                "the product catalog, its folder dct4/6020-rm30, parts.keypad (COL5 on GENIO0: the system module \
                 chapter p.30); survey:boards (its record, id 0xE00C)",
            ),
        },
        // the push-to-talk key on the right side grounds GenIO 2
        Key {
            name: "ptt",
            functions: &[],
            wires: &[(UPP, KeyWire::Pin { bank: 0, line: 2 })],
            ev: Ev::c("survey:boards (the schematic p.7: S2302 grounds GENIO 2; its record, id 0xE056)"),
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
        NavKey::Stick,
        "the product catalog, its folder dct4/6020-rm30, parts.keypad (\"5-way joystick\") and lead.webp",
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

    use ngfxe_desc::{Key, KeyWire};

    use super::KEYPAD_RM30;
    use crate::products::rh37::keypad::KEYPAD_RH37;
    use crate::shared::keypad::wire;

    /// The 6020's set: the 3220's keys on the 3220's wires, volume up and down on the two matrix positions the 3220
    /// leaves empty, the push-to-talk key on GenIO 2; each name once.
    #[test]
    fn the_6020_s_set_is_the_3220_s_with_three_side_keys() {
        let names: Vec<&str> = KEYPAD_RM30.keys.iter().map(|k| k.name).collect();
        assert_eq!(names.len(), KEYPAD_RH37.keys.len() + 3);
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "each name once");
        let key = |set: &'static [Key], name: &str| *set.iter().find(|k| k.name == name).expect(name);
        for theirs in KEYPAD_RH37.keys {
            let k = key(KEYPAD_RM30.keys, theirs.name);
            assert_eq!(wire(&k), wire(theirs), "{}", k.name);
            assert_eq!(k.functions, theirs.functions, "{}", k.name);
        }
        for (name, theirs) in [
            ("volup", KeyWire::Matrix { col: 4, row: 0 }),
            ("voldown", KeyWire::Matrix { col: 1, row: 0 }),
            ("ptt", KeyWire::Pin { bank: 0, line: 2 }),
        ] {
            assert_eq!(wire(&key(KEYPAD_RM30.keys, name)), theirs, "{name}");
        }
    }
}
