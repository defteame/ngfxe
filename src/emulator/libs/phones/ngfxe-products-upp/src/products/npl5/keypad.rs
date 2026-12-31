// SPDX-License-Identifier: MPL-2.0

//! The 5140's key set ([`KEYPAD_NPL5`], board `npl5-r1`).
//!
//! It is the 22 ([`crate::shared::keypad`]) plus two keys on column 0, which the 22 leave empty: the five-way key's
//! select at row 3 and the push-to-talk key at row 4. Its build 3.17's key-code table (`0x017BE6AC`) is RH-20 04.08's
//! (`0x016E10F4`) in 74 of its 76 bytes; the two that differ are those positions' ids (`0xE00C`, `0xE056`), where the
//! system module chapter's key map puts the two keys. On the 3220's board with the two keys added, select opened the
//! menu and the push-to-talk key its service's question \[C:run\].

use ngfxe_desc::{Ev, Fact, Key, KeyWire, Keypad, NavKey};

use crate::shared::keypad::{CHARGER, HEADSET, HOOK, POWER, SIMOUT, UPP, matrix};

/// The evidence of the 5140's two keys on column 0: its key table read against the 22's, and the documents' key map.
const MATRIX_NPL5_EV: Ev = Ev::c(
    "survey:dossiers (NPL-5 3.17's key-code table at 0x017BE6AC is RH-20 04.08's, 0x016E10F4, in 74 of its 76 \
     bytes: scan codes 4 and 5 -- column 0, rows 3 and 4, empty on the 22 -- hold 0xE00C and 0xE056; the system module \
     chapter's key map puts select and the push-to-talk key there) [C:run, C:fw]",
);

/// A key of the 5140's column 0 that the 22 lack: (column, row) in the firmware's bits.
macro_rules! matrix_npl5 {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Matrix { col: $col, row: $row })],
            ev: MATRIX_NPL5_EV,
        }
    };
}

/// The 5140's keys: the 22 at their positions and ids, then select and the push-to-talk key on column 0, then the
/// UEM's inputs.
pub static KEYPAD_NPL5: Keypad = Keypad {
    keys: &[
        matrix!("volup", 0, 0),
        matrix!("voldown", 0, 1),
        matrix!("left", 1, 0),
        matrix!("lsk", 1, 1),
        matrix!("1", 1, 2),
        matrix!("2", 1, 3),
        matrix!("3", 1, 4),
        matrix!("send", 2, 0),
        matrix!("up", 2, 1),
        matrix!("4", 2, 2),
        matrix!("5", 2, 3),
        matrix!("6", 2, 4),
        matrix!("end", 3, 0),
        matrix!("down", 3, 1),
        matrix!("7", 3, 2),
        matrix!("8", 3, 3),
        matrix!("9", 3, 4),
        matrix!("right", 4, 0),
        matrix!("rsk", 4, 1),
        matrix!("*", 4, 2),
        matrix!("0", 4, 3),
        matrix!("#", 4, 4),
        // the five-way key's centre: column 0, row 3 (scan code 4, id 0xE00C)
        matrix_npl5!("select", 0, 3),
        // the push-to-talk key on the right side: column 0, row 4 (scan code 5, id 0xE056)
        matrix_npl5!("ptt", 0, 4),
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
        "the product catalog, its folder dct4/5140-npl5, lead.webp (one key with four arrows and a middle)",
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
