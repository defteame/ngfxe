// SPDX-License-Identifier: MPL-2.0

//! The 22-position key set of the RH-20 board, and the UEM inputs it names as keys.
//!
//! (column, row) = (UIF port 0 bit, port 1 bit); the firmware's scan code is `column * 5 + row + 1` into its key table
//! (04.08 `0x016E10F4`, 06.34 `0x01718674`, byte-identical). All 22 positions were pressed and matched to their key
//! ids. The service manual's figure hangs columns 1-4 on the rows upside down relative to these bits; the firmware's
//! table is the only self-consistent source, so the keys bind by firmware bits.
//!
//! The RM-37 board shares the set, measured: its build 03.10's key-code table (`0x015E43F6`, the power id `0xE001` at
//! `0x015E43F4`) equals RH-20's (`0x016E10F4`) entry for entry, the volume keys on column 0 included. So do the
//! 7250i's three boards: 5.41's and 4.22's key-code table is the 6610i 03.10's byte for byte \[C:run\].
//!
//! Every key reaches the node named `upp` (the matrix through the UPP's UIF ports, the rest through the node's UEM). A
//! wire names its node by id (`ngfxe_desc::keys`), so one set serves every board whose node has that id.
//!
//! The 3220's set ([`KEYPAD_RH37`], board `rh37-6253`) is the 22's matrix without column 0 and with no keys on row 0's
//! columns 1 and 4: the digits, `*`, `#`, the soft keys, Send, End, Up and Down at the 6220's positions, with the
//! 6220's ids in its firmware's key table. Left and Right are off the matrix, each grounding one port line (port 1
//! bit 5, port 0 bit 0); select is on GenIO 0, which its keypad driver routes to GenIO interrupt line 5; there are no
//! volume keys. The power key and the plugs are the UEM's, as on the 22 (the UEMEK's inputs are the UEM's).
//!
//! The 5140's set ([`KEYPAD_NPL5`], board `npl5-r1`) is the 22 plus two keys on column 0, which the 22 leave empty: the
//! five-way key's select at row 3 and the push-to-talk key at row 4. Its build 3.17's key-code table (`0x017BE6AC`) is
//! RH-20 04.08's (`0x016E10F4`) in 74 of its 76 bytes; the two that differ are those positions' ids (`0xE00C`,
//! `0xE056`), where the system module chapter's key map puts the two keys. On the 3220's board with the two keys
//! added, select opened the menu and the push-to-talk key its service's question \[C:run\].
//!
//! The 6020's set ([`KEYPAD_RM30`], board `rm30-r1`) is the 3220's with three side keys more: volume up and down on row
//! 0's columns 4 and 1, which the 3220 leaves empty, and the push-to-talk key, which grounds GenIO 2, on GenIO
//! interrupt line 7 beside select's 5. Its builds' key table is the 3220's entry for entry, with the push-to-talk key's
//! record beside it (the 5140's id).
//!
//! The 3100's set ([`KEYPAD_RH19`], board `rh19-2701`) is the 3220's matrix with 5 off it: Left, Right and 5 each
//! ground a line of their own, so that several keys can be pressed at once in games (the baseband chapter p.31).
//! Left grounds row 5 and Right column 0, as on the 3220; 5 grounds column 5, the keyboard's sixth column line, which
//! the schematic names COL5 (06.31 types 5 so \[C:run\]; read as GenIO 2 first, it typed nothing). The other 17 keys
//! sit at the 22's positions, and its builds' key-code table is the 6610i's: 03.10's equals 6610i 03.10's entry for entry, and
//! 06.31's differs in its last entry only. There are no volume keys.

use ngfxe_desc::{Ev, Fact, Key, KeyFunction, KeyWire, Keypad, NavKey, PmicInput};

/// The node every key is wired to: each board's UPP node.
const UPP: &str = "upp";

/// The evidence of every matrix position.
const MATRIX_EV: Ev = Ev::c("survey:boards (all 22 positions pressed)");

/// A key on the matrix: (column, row) in the firmware's bits.
macro_rules! matrix {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Matrix { col: $col, row: $row })],
            ev: MATRIX_EV,
        }
    };
}

/// The power key, off the matrix: the UEM's `PWRONX`, which the firmware reads as `UEMStatusR` bit 1 and takes as
/// pressed by `UEMID1R` bit 9.
const POWER: Key = Key {
    name: "power",
    functions: &[KeyFunction::Power],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Pwronx))],
    ev: Ev::c("survey:boards (S302); survey:boards"),
};

/// The charger: the jack and the Pop-Port's charging pins feed the UEM's VCHARIN ("held" = in).
const CHARGER: Key = Key {
    name: "charger",
    functions: &[KeyFunction::Charger],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Charger))],
    ev: Ev::c("survey:boards"),
};

/// A headset on the Pop-Port ("held" = plugged in).
const HEADSET: Key = Key {
    name: "headset",
    functions: &[KeyFunction::Headset],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Headset))],
    ev: Ev::d("survey:boards (the accessory lines the UEM reads)"),
};

/// The headset's button.
const HOOK: Key = Key {
    name: "hook",
    functions: &[KeyFunction::Hook],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Hook))],
    ev: Ev::d("survey:boards"),
};

/// The SIM out of its holder ("held" = the card out).
const SIMOUT: Key = Key {
    name: "simout",
    functions: &[KeyFunction::SimOut],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::SimOut))],
    ev: Ev::d("survey:boards"),
};

/// The keys in a fixed order: scripts and `--keys` list them in it, and a key's index is its id in replay logs.
pub static KEYPAD_22: Keypad = Keypad {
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
        // S302 grounds the UEM's PWRONX.
        POWER,
        // The 3.5 mm jack X102 and the Pop-Port charging pins, in parallel, feed the UEM's VCHARIN1/2.
        CHARGER,
        // UEM inputs, named as keys so scripts and the app can work them.
        HEADSET,
        HOOK,
        SIMOUT,
    ],
    titles: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "the product catalog, its folders dct4/6220-rh20, dct4/6610i-rm37 and dct4/7250i-nhl4jx, lead.webp of \
         each (one key with four arrows)",
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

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
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "the product catalog, its folder dct4/3220-rh37, lead.webp (one square key, its middle the third \
         selection key)",
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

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
    places: &[],
    nav: Fact::c(
        NavKey::Stick,
        "the product catalog, its folder dct4/6020-rm30, parts.keypad (\"5-way joystick\") and lead.webp",
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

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
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "the product catalog, its folder dct4/5140-npl5, lead.webp (one key with four arrows and a middle)",
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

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
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "the product catalog, its folder dct4/3100-rh19, lead.webp (one key with four arrows)",
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use ngfxe_desc::{Key, KeyWire};

    use super::{KEYPAD_22, KEYPAD_RH19, KEYPAD_RH37, KEYPAD_RM30};

    fn wire(k: &Key) -> KeyWire {
        assert_eq!(k.wires.len(), 1, "{}: one wire", k.name);
        k.wires[0].1
    }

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
                KeyWire::Pmic(_) => {
                    assert_eq!(wire(theirs), wire(k), "{}", k.name);
                    assert_eq!(theirs.functions, k.functions, "{}", k.name);
                }
            }
        }
        assert_eq!(matrix, 17);
    }
}
