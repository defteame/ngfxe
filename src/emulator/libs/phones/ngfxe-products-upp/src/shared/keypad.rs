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
//! A phone whose set no other phone takes has it in its own folder (`products/<slug>/keypad.rs`), whole; the UEM's
//! inputs there, and the 5140's matrix, are the keys of this module.

use ngfxe_desc::{Ev, Fact, Key, KeyFunction, KeyWire, Keypad, NavKey, PmicInput};

/// The node every key is wired to: each board's UPP node.
pub(crate) const UPP: &str = "upp";

/// The evidence of every matrix position.
pub(crate) const MATRIX_EV: Ev = Ev::c("survey:boards (all 22 positions pressed)");

/// A key on the matrix: (column, row) in the firmware's bits.
macro_rules! matrix {
    ($name:literal, $col:literal, $row:literal) => {
        ::ngfxe_desc::Key {
            name: $name,
            functions: &[],
            wires: &[(
                $crate::shared::keypad::UPP,
                ::ngfxe_desc::KeyWire::Matrix { col: $col, row: $row },
            )],
            ev: $crate::shared::keypad::MATRIX_EV,
        }
    };
}
pub(crate) use matrix;

/// The power key, off the matrix: the UEM's `PWRONX`, which the firmware reads as `UEMStatusR` bit 1 and takes as
/// pressed by `UEMID1R` bit 9.
pub(crate) const POWER: Key = Key {
    name: "power",
    functions: &[KeyFunction::Power],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Pwronx))],
    ev: Ev::c("survey:boards (S302); survey:boards"),
};

/// The charger: the jack and the Pop-Port's charging pins feed the UEM's VCHARIN ("held" = in).
pub(crate) const CHARGER: Key = Key {
    name: "charger",
    functions: &[KeyFunction::Charger],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Charger))],
    ev: Ev::c("survey:boards"),
};

/// A headset on the Pop-Port ("held" = plugged in).
pub(crate) const HEADSET: Key = Key {
    name: "headset",
    functions: &[KeyFunction::Headset],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Headset))],
    ev: Ev::d("survey:boards (the accessory lines the UEM reads)"),
};

/// The headset's button.
pub(crate) const HOOK: Key = Key {
    name: "hook",
    functions: &[KeyFunction::Hook],
    wires: &[(UPP, KeyWire::Pmic(PmicInput::Hook))],
    ev: Ev::d("survey:boards"),
};

/// The SIM out of its holder ("held" = the card out).
pub(crate) const SIMOUT: Key = Key {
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
    marks: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "the product catalog, its folders dct4/6220-rh20, dct4/6610i-rm37 and dct4/7250i-nhl4jx, lead.webp of \
         each (one key with four arrows)",
    ),
    typing: None,
    start_hold_ms: Keypad::START_HOLD_MS,
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: Keypad::POWER,
    telephone_start: None,
    photo_within_ms: None,
    second: Keypad::SECOND_READ,
    strokes: &[Keypad::PLUS],
};

/// A key's one wire, for the sets' tests.
#[cfg(test)]
pub(crate) fn wire(k: &Key) -> KeyWire {
    assert_eq!(k.wires.len(), 1, "{}: one wire", k.name);
    k.wires[0].1
}
