// SPDX-License-Identifier: MPL-2.0

//! The 6230's key set ([`KEYPAD_RH12`]): the keys as the phone shows them, each wired as its firmware reads it.
//!
//! - **The matrix**: twenty keys on the UIF's two keypad ports, columns on port 0's lines 0–3 and rows on port 1's
//!   lines 0–4. 05.50's scan drives each column low in turn and reads the rows (and the reverse, to tell a ghost). A
//!   key's scan code is `row × 4 + column` (four column lines, as the keypad's start-up counts them) and indexes a
//!   table of twenty key ids. Each id is the UPP builds' id for the key of that name (the digits, `*` and `#` as their
//!   characters; the soft keys, Send, End, Left, Right and the volume keys as on the 6220), so each position below is
//!   the key the table puts there. The rows are in the opposite order to the 3220's: the digits' columns on rows 0–2,
//!   the soft keys, Send and End on row 3, and Left, the volume keys and Right on row 4.
//! - **Three keys off the matrix**, each grounding a keypad port line the matrix leaves free (low pressed): Up on port
//!   0's line 4, Down on port 0's line 5 and `select` (the navigation key's press) on port 1's line 5. 05.50's keyboard
//!   task reads them in its matrix scan pass, on the keypad's interrupt, through a line table (port and line by key),
//!   and keeps a record for each beside the key table: its id and two times. The service manual's GPIO6, GPIO7 and
//!   GPIO13 are these lines; it numbers the keyboard interface's pads in port order (columns GPIO2–5, rows GPIO8–12).
//!   They are not lines of the PDA GPIO's banks, which 05.50 does not read after its boot.
//! - **The power key** is the power chip's `PWRONX`, as on every phone with a UEM.
//!
//! - **The plugs**, power chip inputs named as keys so that scripts and the apps can work them: the charger, a headset
//!   and its button, and the SIM card out of its holder, as on every phone with a UEM; and the USB cable, at the die's
//!   USB block ([`super::connectors`]).
//!
//! Every key is wired to the board's node, `tiku`; the three boards share the set.

use ngfxe_desc::{Ev, Fact, Key, KeyFunction, KeyWire, Keypad, NavKey, PmicInput};

/// The node every key is wired to.
const TIKU: &str = "tiku";

/// Evidence for every matrix position: the firmware's scan and key table.
const MATRIX_EV: Ev = Ev::c(
    "survey:firmware: 05.50's matrix scan (0x70632: UIF port 0's lines 0-3 driven low in turn, port 1's lines 0-4 \
     read; the code is the port 1 line times the count of port 0 lines, four, set at 0x705AA, plus the port 0 line) \
     and its key-code table (0x73E254: twenty ids by that code, read at 0x56846), each id the UPP's for the key of its \
     name",
);

/// A key of the matrix: (column, row) in the firmware's bits.
macro_rules! matrix {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(TIKU, KeyWire::Matrix { col: $col, row: $row })],
            ev: MATRIX_EV,
        }
    };
}

/// Evidence for the three keys on single port lines.
const LINE_EV: Ev = Ev::c(
    "survey:firmware: 05.50's keyboard task (0x3756E) reads the three in its scan pass on the keypad's interrupt (id \
     0x413), each through the line table at 0x73E1D0 (by key a port and a line: select port 1 line 5, up port 0 \
     line 4, down port 0 line 5), the port's data read at 0x7079E, low pressed; it keeps a record for each beside its \
     key-code table (0x73E27C: select's, up's and down's ids, each with two times); doc:rh12/SM pp.33-34 names the \
     three switches' lines GPIO6, GPIO7 and GPIO13, in its numbering of the keyboard interface's pads (the columns \
     GPIO2-5, the rows GPIO8-12)",
);

/// A key grounding line `bit` of keypad port `port` while it is pressed.
macro_rules! port_line {
    ($name:literal, $port:literal, $bit:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(TIKU, KeyWire::Line { port: $port, bit: $bit })],
            ev: LINE_EV,
        }
    };
}

/// A key on an input of the UEME.
macro_rules! pmic {
    ($name:literal, $f:ident, $input:ident, $ev:expr) => {
        Key {
            name: $name,
            functions: &[KeyFunction::$f],
            wires: &[(TIKU, KeyWire::Pmic(PmicInput::$input))],
            ev: $ev,
        }
    };
}

/// The keys in the 22-key set's order (the volume keys, then the matrix's columns as listed for the 6220), with Up and
/// Down at their places there, `select` after them, then the power key and the plugs. A key's index is its id in replay
/// logs.
pub static KEYPAD_RH12: Keypad = Keypad {
    keys: &[
        matrix!("volup", 1, 4),
        matrix!("voldown", 2, 4),
        matrix!("left", 0, 4),
        matrix!("lsk", 0, 3),
        matrix!("1", 0, 2),
        matrix!("2", 0, 1),
        matrix!("3", 0, 0),
        matrix!("send", 1, 3),
        port_line!("up", 0, 4),
        matrix!("4", 1, 2),
        matrix!("5", 1, 1),
        matrix!("6", 1, 0),
        matrix!("end", 2, 3),
        port_line!("down", 0, 5),
        matrix!("7", 2, 2),
        matrix!("8", 2, 1),
        matrix!("9", 2, 0),
        matrix!("right", 3, 4),
        matrix!("rsk", 3, 3),
        matrix!("*", 3, 2),
        matrix!("0", 3, 1),
        matrix!("#", 3, 0),
        port_line!("select", 1, 5),
        pmic!(
            "power",
            Power,
            Pwronx,
            Ev::d("doc:rh12/SM pp.33-34: the power key on the UEME; its input PWRONX, as on every UEM phone")
        ),
        pmic!(
            "charger",
            Charger,
            Charger,
            Ev::c("doc:rh12/SM pp.18-19: the charger on the UEME's VCHAR (held: in)")
        ),
        pmic!(
            "headset",
            Headset,
            Headset,
            Ev::c("doc:rh12/SM pp.28-29: an accessory's insertion on the UEME's HEADINT (held: in)")
        ),
        pmic!(
            "hook",
            Hook,
            Hook,
            Ev::c("survey:firmware: 05.50's accessory server reads the headset's button on A/D channel 13 (0xB1048)")
        ),
        pmic!(
            "simout",
            SimOut,
            SimOut,
            Ev::c("doc:rh12/SM p.25: the card on the UEME's SIMCardDet (held: the card out)")
        ),
        Key {
            name: "usb",
            functions: &[KeyFunction::UsbCable],
            wires: &[(TIKU, KeyWire::UsbCable)],
            ev: Ev::c(
                "doc:rh12/schematics, sheet A-29 (the Pop-Port X102's pins 5 to 7, Vbus, D+ and D-, on the USB \
                 transceiver N100 alone)",
            ),
        },
    ],
    titles: &[],
    marks: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "the product catalog, its folder dct4/6230-rh12, lead.webp (one square key, its middle the third \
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
    extern crate std;

    use std::vec::Vec;

    use super::{KEYPAD_RH12, TIKU};
    use ngfxe_desc::{KeyFunction, KeyWire};

    /// Each matrix key's code (`row × 4 + column`) is its index in the firmware's key table.
    #[test]
    fn the_matrix_is_the_firmware_s_table() {
        const TABLE: [&str; 20] = [
            "3", "6", "9", "#", "2", "5", "8", "0", "1", "4", "7", "*", "lsk", "send", "end", "rsk", "left", "volup",
            "voldown", "right",
        ];
        let mut seen = 0;
        for k in KEYPAD_RH12.keys {
            if let [(TIKU, KeyWire::Matrix { col, row })] = k.wires {
                assert!(*col < 4 && *row < 5, "{}", k.name);
                assert_eq!(TABLE[usize::from(*row) * 4 + usize::from(*col)], k.name);
                seen += 1;
            }
        }
        assert_eq!(seen, 20, "every position of the table is a key");
    }

    /// Twenty-nine keys, each named and wired once to the board's node. The three direct keys use keypad port lines
    /// the matrix leaves free; the power key and the four after it, on the power chip, and the USB cable are the only
    /// ones with a function, and four of those are plugs.
    #[test]
    fn the_set_s_shape() {
        let keys = KEYPAD_RH12.keys;
        assert_eq!(keys.len(), 29);
        for (i, k) in keys.iter().enumerate() {
            assert!(keys[..i].iter().all(|o| o.name != k.name), "{} twice", k.name);
            assert_eq!(k.wires.len(), 1, "{}", k.name);
            assert_eq!(k.wires[0].0, TIKU, "{}", k.name);
        }
        let lines: Vec<(&str, u8, u8)> = keys
            .iter()
            .filter_map(|k| match k.wires[0].1 {
                KeyWire::Line { port, bit } => Some((k.name, port, bit)),
                _ => None,
            })
            .collect();
        assert_eq!(lines, [("up", 0, 4), ("down", 0, 5), ("select", 1, 5)]);
        assert!(
            lines.iter().all(|&(_, port, bit)| bit >= if port == 0 { 4 } else { 5 }),
            "off the matrix's lines"
        );
        let (i, power) = KEYPAD_RH12.with(KeyFunction::Power).expect("the power key");
        assert_eq!((i, power.name), (23, "power"));
        assert!(keys[..23].iter().all(|k| k.functions.is_empty()));
        assert!(keys[23..].iter().all(|k| k.functions.len() == 1));
        let plugs: Vec<&str> = keys.iter().filter(|k| k.is_plug()).map(|k| k.name).collect();
        assert_eq!(plugs, ["charger", "headset", "simout", "usb"]);
    }
}
