// SPDX-License-Identifier: MPL-2.0

//! The 7710's keys: the modem's inputs and the thirteen keys on the application engine's keyboard matrix.
//!
//! **The modem's**: the power key, the charger, a headset and its button, and the SIM card out of its holder.
//!
//! **On the OMAP's keyboard matrix**: the round pad with its push, `back`, and the keys beside the display and on the
//! phone's sides. Two sources give their places, and agree on all thirteen: the drawing of the keys' flex, with its
//! table of contacts \[C:doc\], and the table of the software's keyboard driver, by the scan codes it gives them \[C:fw:
//! its `ekeyp.dll`, 4.10.0, at `0x500C77F0`\]. The fourth row is not on the flex.
//!
//! | Key | Scan code | What the manual calls it |
//! |---|---|---|
//! | `up`, `down`, `left`, `right`, `select` | the arrows', `EStdKeyDevice7` | the 5/9-way rocker |
//! | `back` | `EStdKeyEscape` | Back/Cancel, `C` on the flex |
//! | `home` | `EStdKeyApplication0` | Home (Apps key) |
//! | `menu` | `EStdKeyMenu` | Menu key |
//! | `app1`, `app2` | `EStdKeyDevice4`, `5` | the two application-specific keys, `A` and `B` on the flex |
//! | `send`, `end` | `EStdKeyYes`, `EStdKeyNo` | Send key, End/Exit key |
//! | `voice` | `EStdKeyDevice6` | Voice key |
//!
//! Two of the rocker's directions at a time make its diagonals \[D\].
//!
//! In a call `app1` raises the volume and `app2` lowers it, as the rocker's right and left do; `menu` and then `app1`
//! within five seconds lock the touch screen \[C:fw: `TelephonyAudioControl.dll` and `SysAp.app`, 4.10.0\].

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

/// A key on the matrix: (column, row), the lines of the OMAP's `KBC` and `KBR`.
macro_rules! key {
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
const MATRIX: &str = "doc:rm12/Iss1/08-rm-12-schem p. A-1 (the key and rocker flex, its drawing and its table of \
                      contacts); survey:7710 (the software, 4.10.0: the table of its ekeyp.dll) [C:fw]";

/// The board's keys. A key's index is its id in replay logs.
pub(super) static KEYPAD: Keypad = Keypad {
    keys: &[
        input!(
            "power",
            Power,
            Pwronx,
            "parts.keypad: 'all keys go to the OMAP1510 keyboard interface, except the power key, which goes to the CMT' \
             (doc:rm12/Iss1/07-rm-12-sysmod p. 19; doc:rm12/Schematics_4.0 p. 4)"
        ),
        input!(
            "charger",
            Charger,
            Charger,
            "parts.battery: 'charging: two-wire' (doc:rm12/Iss1/07-rm-12-sysmod p. 10)"
        ),
        input!(
            "headset",
            Headset,
            Headset,
            "parts.connector: 'HEADINT and HOOKINT to the UEM = CMT' (doc:rm12/Schematics_4.0 p. 3)"
        ),
        input!(
            "hook",
            Hook,
            Hook,
            "parts.connector: 'HEADINT and HOOKINT to the UEM = CMT' (doc:rm12/Schematics_4.0 p. 3)"
        ),
        input!(
            "simout",
            SimOut,
            SimOut,
            "parts.battery: 'SIM on the CMT ... card detect derived from BSI' (doc:rm12/Iss1/07-rm-12-sysmod p. 18)"
        ),
        key!("up", 4, 0),
        key!("down", 5, 1),
        key!("left", 4, 1),
        key!("right", 5, 0),
        key!("select", 3, 2),
        key!("back", 2, 4),
        key!("home", 0, 1),
        key!("menu", 1, 0),
        key!("app1", 0, 4),
        key!("app2", 1, 4),
        key!("send", 0, 2),
        key!("end", 3, 0),
        key!("voice", 2, 1),
    ],
    titles: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        folder!("parts.keypad: '5/9-way rocker' (doc:rm12/Iss1/01-rm-12-gen p. 3)"),
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

#[cfg(test)]
mod tests {
    extern crate std;

    use std::collections::BTreeSet;

    use super::*;

    /// Thirteen keys on the matrix, none in its fourth row, and five inputs of the modem's; no name and no wire twice.
    #[test]
    fn every_key_has_a_name_and_a_wire_of_its_own() {
        let names: BTreeSet<&str> = KEYPAD.keys.iter().map(|k| k.name).collect();
        assert_eq!(names.len(), KEYPAD.keys.len());
        let mut matrix = BTreeSet::new();
        for k in KEYPAD.keys {
            match k.wires {
                [("ape", KeyWire::Matrix { col, row })] => {
                    assert!(
                        *col < 6 && *row < 5 && *row != 3 && matrix.insert((*col, *row)),
                        "{}",
                        k.name
                    );
                }
                [("cmt", KeyWire::Pmic(_))] => {}
                _ => panic!("{}: {:?}", k.name, k.wires),
            }
        }
        assert_eq!((matrix.len(), KEYPAD.keys.len()), (13, 13 + 5));
    }
}
