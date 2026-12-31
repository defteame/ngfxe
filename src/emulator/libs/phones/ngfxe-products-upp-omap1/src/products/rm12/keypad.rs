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
//! within five seconds lock the touch screen \[C:fw: `TelephonyAudioControl.dll` and `SysAp.app`, 4.10.0\]. A locked
//! screen names the keys that unlock it, one after the other \[C:fw: the texts of `TSKLOCKNOTIFIER.r01`\].
//!
//! The power key by how long it is held on the desk, on a phone that is on \[C:run: the software, 4.10.0\]
//! ([`KEYPAD`]'s `off_hold_ms`):
//!
//! | Held | What the software does |
//! |---|---|
//! | 0.12 to 2 s | the list "Profiles" opens, "Switch off!" marked, and stays |
//! | 3, 5, 8 s | the list opens and "Switch off!" is taken by itself; the display is dark 9.2 s after the press |
//! | 12, 20, 30 s | the same, and about a second later, the key still down, the phone starts again |
//! | with the list open | a tap marks the next row; held, the marked row is taken ("Lock device" asks for the lock code) |

use ngfxe_desc::{
    EdgeSlot, Ev, Fact, Key, KeyEdge, KeyFunction, KeyMark, KeyPlace, KeySeat, KeySide, KeyTitle, KeyWire, Keypad,
    Mark, NavKey, PmicInput, PowerKey,
};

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

/// Where the keys beside the display are. The SDK's drawing gives the keys' names, not their places: it has the pad
/// below Menu and Desk, the upper edge as Send, Voice, End, and the power key there too; the photographs of the phone
/// show it otherwise.
const FRONT: &str = "web: Nokia's press photograph of the 7710, straight on (2004, 7710_01.zip): two keys left of the \
                     display, under the pad, and three right of it; which is which: the drawing of the phone in Nokia's \
                     SDK for it, its keys named (Epoc32/data/s90_emulator.bmp) [C:doc]";

/// The signs on them and on the pad.
const SIGNS: &str = "web: Nokia's press photograph of the 7710, straight on (2004, 7710_01.zip): a dot on each arm of the \
                     pad, on the two keys left of the display three bars and the programs' sign, on the three right of \
                     it a dot high, a dot low and a triangle to the left";

/// Where the keys on the upper edge are.
const TOP: &str = "doc:rm12/Iss1/05-rm-12-disassy pp. 5-6 (the photographs of the upper edge: the call, end and voice \
                   keys' signs, from the left)";

/// Where the power key is.
const POWER: &str = "doc:rm12/Iss1/05-rm-12-disassy p. 4 (the photograph of the right side)";

/// A key beside the display, from the top.
const fn beside(name: &'static str, side: KeySide, slot: EdgeSlot) -> KeySeat {
    KeySeat {
        name,
        place: KeyPlace::Display { side, slot },
        ev: Ev::c(FRONT),
    }
}

/// A key on the edge `side`.
const fn edge(name: &'static str, side: KeyEdge, slot: EdgeSlot, src: &'static str) -> KeySeat {
    KeySeat {
        name,
        place: KeyPlace::Edge { side, slot },
        ev: Ev::c(src),
    }
}

/// A key's sign.
const fn printed(name: &'static str, mark: Mark) -> KeyMark {
    KeyMark {
        name,
        mark,
        ev: Ev::c(SIGNS),
    }
}

/// The signs of the pad and of the keys beside the display.
static MARKS: [KeyMark; 9] = [
    printed("up", Mark::Dot),
    printed("down", Mark::Dot),
    printed("left", Mark::Dot),
    printed("right", Mark::Dot),
    printed("menu", Mark::Bars),
    printed("home", Mark::Programs),
    printed("app1", Mark::DotHigh),
    printed("app2", Mark::DotLow),
    printed("back", Mark::Triangle),
];

/// The places of the keys that are not where a key of their name usually is: all but the pad's.
static SEATS: [KeySeat; 9] = [
    beside("menu", KeySide::Left, EdgeSlot::First),
    beside("home", KeySide::Left, EdgeSlot::Second),
    beside("app1", KeySide::Right, EdgeSlot::First),
    beside("app2", KeySide::Right, EdgeSlot::Second),
    beside("back", KeySide::Right, EdgeSlot::Third),
    edge("send", KeyEdge::Top, EdgeSlot::First, TOP),
    edge("end", KeyEdge::Top, EdgeSlot::Second, TOP),
    edge("voice", KeyEdge::Top, EdgeSlot::Third, TOP),
    edge("power", KeyEdge::Right, EdgeSlot::First, POWER),
];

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
        Key {
            name: "usb",
            functions: &[KeyFunction::UsbCable],
            wires: &[("ape", KeyWire::UsbCable)],
            ev: Ev::c(super::USB),
        },
    ],
    titles: &[
        KeyTitle {
            name: "home",
            title: "Desk key",
            ev: Ev::c("web: Nokia 7710 UI Style Guide (in Nokia's SDK for the 7710) p. 38: 'Desk key' [C:doc]"),
        },
        KeyTitle {
            name: "app1",
            title: "Zoom key",
            ev: Ev::c(
                "web: Nokia 7710 UI Style Guide (in Nokia's SDK for the 7710) p. 33: 'a dedicated hardware key for \
                 zooming (aka A-key)' [C:doc]",
            ),
        },
    ],
    marks: &MARKS,
    places: &SEATS,
    nav: Fact::c(
        NavKey::Pad,
        folder!("parts.keypad: '5/9-way rocker' (doc:rm12/Iss1/01-rm-12-gen p. 3)"),
    ),
    typing: None,
    start_hold_ms: Keypad::START_HOLD_MS,
    off_hold_ms: Fact::c(
        4_000,
        "survey:7710 (the software, 4.10.0, in a run: held 3, 5 or 8 s on the desk the key switches the phone off, \
         2 s leave its list open, after 12 s it starts again) [C:run]",
    ),
    power: Fact::c(
        PowerKey::List,
        "survey:7710 (the software, 4.10.0, in a run: the key opens a list, 'Profiles', whose 'Switch off!' ends the \
         telephone and puts the display to sleep; the key held a second brings the desk back) [C:run]",
    ),
    telephone_start: None,
    photo_within_ms: None,
    second: Fact::Unknown("nothing was typed fast on it: it has no keys for digits or letters"),
    strokes: &[],
};

#[cfg(test)]
mod tests {
    extern crate std;

    use std::collections::BTreeSet;

    use super::*;

    /// Thirteen keys on the matrix, none in its fourth row, five inputs of the modem's and the USB cable; no name and no
    /// wire twice.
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
                [("cmt", KeyWire::Pmic(_)) | ("ape", KeyWire::UsbCable)] => {}
                _ => panic!("{}: {:?}", k.name, k.wires),
            }
        }
        assert_eq!((matrix.len(), KEYPAD.keys.len()), (13, 13 + 5 + 1));
    }
}
