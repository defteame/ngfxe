// SPDX-License-Identifier: MPL-2.0

//! The 9500's keys: the modem's inputs, the cover's keypad with the inner display's four command buttons, and the
//! keyboard.
//!
//! **The modem's**: the power key, the charger, a headset and its button, and the SIM card out of its holder.
//!
//! **The application engine's**: the USB cable.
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
//!
//! **Where they are** ([`SEATS`]): the cover's keys in their usual places, the command buttons beside the inner display,
//! the keyboard's in six rows, the joystick with its directions among them.
//!
//! **What the keyboard types**: the `typing` module's table.

use ngfxe_desc::{
    EdgeSlot, Ev, Fact, Key, KeyFunction, KeyPlace, KeySeat, KeySide, KeyWire, Keypad, NavKey, NavPart, PmicInput,
    PowerKey, SecondKey, TelephoneStart,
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

/// Where the keyboard's keys are: each by the sign on it.
const SIGNS: &str = "web: Nokia's press photograph of the open 9500, straight on (2004, 9500_open_hires.zip): the signs \
                     on the keys, in rows of thirteen letters' widths [C:doc]";

/// Where the key of the hash's scan code is.
const HASH: &str = "web: Nokia's press photograph of the open 9500, straight on (2004, 9500_open_hires.zip): the key \
                    right of P has [ and ] on it; it is the one its row leaves for the hash's scan code (survey:9500, \
                    EKeyb.dll's table) [D]";

/// Where the program keys are.
const PROGRAMS: &str = "web: Nokia's press photograph of the open 9500, straight on (2004, 9500_open_hires.zip): eight \
                        keys over the thirteen columns, their names on them; Nokia's SDK for Series 80 2.0 lays \
                        EStdKeyApplication0 to 7 from the left, too (its epoc.ini) [C:doc]";

/// Where the command buttons are.
const COMMANDS: &str = "web: Nokia's SDK for Series 80 2.0 lays the four buttons right of the display, EStdKeyDevice0 \
                        to 3 from the top (its epoc.ini) [C:doc]; doc:ra2/Iss1/06-ra2-BB p. 44 (their numbers)";

/// The width of a letter's key, in the eighths a place on a keyboard is given in.
const KEY: u8 = 8;

/// A key of the keyboard: `cols` letters' widths wide from column `col`, `rows` rows high from row `row`.
const fn cell(name: &'static str, row: u8, col: u8, cols: u8, rows: u8) -> KeySeat {
    KeySeat {
        name,
        place: KeyPlace::Keyboard {
            row,
            start: col * KEY,
            width: cols * KEY,
            rows,
            part: None,
        },
        ev: Ev::c(SIGNS),
    }
}

/// A key of the keyboard as large as a letter's.
const fn letter(name: &'static str, row: u8, col: u8) -> KeySeat {
    cell(name, row, col, 1, 1)
}

/// The program key `n` of the eight, from the left.
const fn program(name: &'static str, n: u8) -> KeySeat {
    /// Thirteen letters' widths over eight keys.
    const WIDTH: u8 = 13 * KEY / 8;
    KeySeat {
        name,
        place: KeyPlace::Keyboard {
            row: 0,
            start: n * WIDTH,
            width: WIDTH,
            rows: 1,
            part: None,
        },
        ev: Ev::c(PROGRAMS),
    }
}

/// A part of the joystick, which takes two rows and two letters' widths.
const fn stick(name: &'static str, part: NavPart) -> KeySeat {
    KeySeat {
        name,
        place: KeyPlace::Keyboard {
            row: 4,
            start: 10 * KEY,
            width: 2 * KEY,
            rows: 2,
            part: Some(part),
        },
        ev: Ev::c(SIGNS),
    }
}

/// A command button, from the top.
const fn command(name: &'static str, slot: EdgeSlot) -> KeySeat {
    KeySeat {
        name,
        place: KeyPlace::Display {
            side: KeySide::Right,
            slot,
        },
        ev: Ev::c(COMMANDS),
    }
}

/// The places of the keys that are not where a key of their name usually is.
static SEATS: [KeySeat; 75] = [
    command("cba1", EdgeSlot::First),
    command("cba2", EdgeSlot::Second),
    command("cba3", EdgeSlot::Third),
    command("cba4", EdgeSlot::Fourth),
    program("kb-desk", 0),
    program("kb-telephone", 1),
    program("kb-messaging", 2),
    program("kb-web", 3),
    program("kb-contacts", 4),
    program("kb-documents", 5),
    program("kb-calendar", 6),
    program("kb-myown", 7),
    letter("kb-esc", 1, 0),
    letter("kb-1", 1, 1),
    letter("kb-2", 1, 2),
    letter("kb-3", 1, 3),
    letter("kb-4", 1, 4),
    letter("kb-5", 1, 5),
    letter("kb-6", 1, 6),
    letter("kb-7", 1, 7),
    letter("kb-8", 1, 8),
    letter("kb-9", 1, 9),
    letter("kb-0", 1, 10),
    letter("kb-equals", 1, 11),
    letter("kb-backspace", 1, 12),
    letter("kb-tab", 2, 0),
    letter("kb-q", 2, 1),
    letter("kb-w", 2, 2),
    letter("kb-e", 2, 3),
    letter("kb-r", 2, 4),
    letter("kb-t", 2, 5),
    letter("kb-y", 2, 6),
    letter("kb-u", 2, 7),
    letter("kb-i", 2, 8),
    letter("kb-o", 2, 9),
    letter("kb-p", 2, 10),
    KeySeat {
        ev: Ev::d(HASH),
        ..letter("kb-hash", 2, 11)
    },
    cell("kb-enter", 2, 12, 1, 2),
    letter("kb-caps", 3, 0),
    letter("kb-a", 3, 1),
    letter("kb-s", 3, 2),
    letter("kb-d", 3, 3),
    letter("kb-f", 3, 4),
    letter("kb-g", 3, 5),
    letter("kb-h", 3, 6),
    letter("kb-j", 3, 7),
    letter("kb-k", 3, 8),
    letter("kb-l", 3, 9),
    letter("kb-semicolon", 3, 10),
    letter("kb-quote", 3, 11),
    letter("kb-lshift", 4, 0),
    letter("kb-z", 4, 1),
    letter("kb-x", 4, 2),
    letter("kb-c", 4, 3),
    letter("kb-v", 4, 4),
    letter("kb-b", 4, 5),
    letter("kb-n", 4, 6),
    letter("kb-m", 4, 7),
    letter("kb-up", 4, 8),
    letter("kb-slash", 4, 9),
    letter("kb-rshift", 4, 12),
    letter("kb-ctrl", 5, 0),
    letter("kb-func", 5, 1),
    letter("kb-comma", 5, 2),
    letter("kb-fullstop", 5, 3),
    cell("kb-space", 5, 4, 3, 1),
    letter("kb-left", 5, 7),
    letter("kb-down", 5, 8),
    letter("kb-right", 5, 9),
    letter("kb-menu", 5, 12),
    stick("kb-stick", NavPart::Centre),
    stick("kb-stick-up", NavPart::Up),
    stick("kb-stick-right", NavPart::Right),
    stick("kb-stick-down", NavPart::Down),
    stick("kb-stick-left", NavPart::Left),
];

/// The power key is the modem's: held with the lid closed it switches the telephone on, held again off. The application
/// engine starts with the battery and runs either way.
const POWER: Fact<PowerKey> = Fact::c(
    PowerKey::Telephone,
    "survey:9500 (the software, 05.22, with the modem's 5.22: the key held with the lid closed, the application engine \
     asks the modem for its radio, whose state goes from 0x0A, the radio inactive, to 0x01, normal, and with the key \
     held again back to 0x0A; its power chip stays on throughout) [C:run]",
);

/// The press that switches the telephone on at a start. Nokia's user guide, p. 9: "The communicator interface starts up
/// first after the battery is inserted. You cannot switch on the cover phone immediately after the battery has been
/// inserted, and you must wait until the communicator interface has started."
const TELEPHONE_START: Fact<TelephoneStart> = Fact::c(
    TelephoneStart {
        after_ms: 5_000,
        hold_ms: 3_000,
        ready_ms: 65_000,
    },
    "survey:9500 (the software, 05.22, with the modem's 5.22, from switched off: the key held 3 s from 3, 5 or 10 s \
     on, the lid open or closed, and the modem says at 46 s that its radio is on, the cover shows a first picture \
     at 51 s, the operator and the clock at 65 s; held from the first step for 1, 3 or 25 s, or for 3 s from 20 or \
     40 s, and the telephone stays off; from 45 s on it follows the key within 3 s) [C:run]",
);

/// How long after the press that takes a photo the phone may first write it (`Keypad::photo_within_ms`).
const PHOTO: Fact<u32> = Fact::c(
    5_000,
    "survey:9500 (the software, 05.22, a photo taken on the cover with the select key: \"Saving to Images\" stands \
     there within 0.7 s after the key goes down, the first write to the DiskOnChip comes 1.3 to 1.5 s after it) \
     [C:run]; the length past that is chosen",
);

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
        Key {
            name: "usb",
            functions: &[KeyFunction::UsbCable],
            wires: &[("ape", KeyWire::UsbCable)],
            ev: Ev::c(super::USB),
        },
    ],
    titles: &[],
    marks: &[],
    places: &SEATS,
    nav: Fact::c(
        NavKey::Pad,
        folder!("parts.keypad: the cover keypad's '4-way + push' (the baseband chapter pp. 43-44)"),
    ),
    typing: Some(super::typing::TYPING),
    start_hold_ms: Keypad::START_HOLD_MS,
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: POWER,
    telephone_start: Some(TELEPHONE_START),
    photo_within_ms: Some(PHOTO),
    second: Fact::c(
        SecondKey::Read,
        "survey:9500 (05.22, two texts of 104 letters typed into a document, each key down until after the next one's \
         press: all there 40 ms apart and slower; closed, nine digits on its idle screen likewise 60 ms apart and \
         slower) [C:run]",
    ),
    strokes: super::strokes::STROKES,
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
                [("cmt", KeyWire::Pmic(_)) | ("ape", KeyWire::UsbCable)] => {}
                _ => panic!("{}: {:?}", k.name, k.wires),
            }
        }
        assert_eq!((matrix.len(), numbers.len()), (26, 66 + 5));
    }

    /// Every key of the keyboard has a place, and together they fill six rows of thirteen letters' widths, none on
    /// another; the joystick's five parts share theirs.
    #[test]
    fn the_keyboards_keys_fill_their_rows() {
        for k in KEYPAD.keys.iter().filter(|k| k.name.starts_with("kb-")) {
            assert!(KEYPAD.place(k.name).is_some(), "{} has no place", k.name);
        }
        let mut filled = [[false; 13 * KEY as usize]; 6];
        for s in &SEATS {
            let KeyPlace::Keyboard {
                row,
                start,
                width,
                rows,
                part,
            } = s.place
            else {
                continue;
            };
            if part.is_some_and(|p| p != NavPart::Centre) {
                assert_eq!((row, start, width, rows), (4, 10 * KEY, 2 * KEY, 2), "{}", s.name);
                continue;
            }
            for line in &mut filled[usize::from(row)..usize::from(row + rows)] {
                for eighth in &mut line[usize::from(start)..usize::from(start + width)] {
                    assert!(!*eighth, "{} is on another key", s.name);
                    *eighth = true;
                }
            }
        }
        assert!(filled.iter().flatten().all(|f| *f), "a gap between the keys");
    }
}
