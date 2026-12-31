// SPDX-License-Identifier: MPL-2.0

//! The 7610's key set ([`KEYPAD_RH51`]): the keys as the phone shows them, each wired as its keyboard driver reads
//! them.
//!
//! - **The matrix**: twenty positions, nineteen of them keys. 4.0421.4's `ekeyb.dll` senses six rows, UIF port 1's
//!   lines 0–5, and drives six columns, port 0's lines 0–4 and PDA GPIO 18; it reads the columns back with each sensed
//!   row driven low. Its two key tables name each position by the key's scan code: one for the rows on lines 0 and 1
//!   against the columns on port 0's lines 0 and 1 (the soft keys and the Applications key, and a fourth key no 7610
//!   fits), one for the rows on lines 2–5 against port 0's lines 2–4 and GPIO 18 (the digits, `*`, `#`, Edit, Clear,
//!   Send and End). The schematics draw the same matrix (rows ROW0–ROW5, columns COL0–COL5). Five columns are port
//!   0's lines ([`KeyWire::Matrix`]); the sixth, Clear, 0, Send and End's, is GPIO 18 ([`KeyWire::PinMatrix`]).
//! - **The five-way key** on PDA GPIO 3 to 7, each line low while pressed, through 18 kΩ pull-ups: up GPIO 3, right
//!   GPIO 4, down GPIO 5, left GPIO 6, select GPIO 7, by the driver's direction states and their key table
//!   ([`KeyWire::Pin`]).
//! - **The power key**: the power chip's `PWRONX`, as on every phone with a UEM. A start holds it for two seconds
//!   ([`KEYPAD_RH51`]'s `start_hold_ms`): the boot looks at it once, after its first second, and switches the phone
//!   off where it is up.
//! - **The plugs**, inputs of the power chip named as keys, so that scripts and the apps can work them: the charger, a
//!   headset and its button, the SIM card out of its holder; and the USB cable, at the USB controller
//!   ([`super::connectors`]).
//!
//! The scan codes are Symbian's (`EStdKeyDevice0` the left soft key, `EStdKeyDevice1` the right, `EStdKeyApplication0`
//! the Applications key, `EStdKeyYes` Send, `EStdKeyNo` End, `EStdKeyBackspace` Clear, `EStdKeyLeftShift` Edit,
//! `EStdKeyDevice3` select; the digits, `*` and `#` as their characters and `EStdKeyHash`). The keys' names are the
//! other sets': `menu` the Applications key, `clear` and `edit` the 7610's own. Nokia's service manual calls the three
//! the menu key, the edit key and the clear key (`doc:rh51/Iss3/01-rh51-gen` p. 6), as the apps do.
//!
//! Every key is wired to the board's node, `wd2`.

use ngfxe_desc::{Ev, Fact, Key, KeyFunction, KeyWire, Keypad, NavKey, PmicInput, SecondKey};

/// The node every key is wired to.
const WD2: &str = "wd2";

/// Evidence for the time a start holds the power key: the boot's one look at the key, and the press past it that the
/// factory's starts make too.
const START_HOLD: &str = "survey:wd2-7610: 4.0421.4's boot reads the key once, 1.055 s after power-on (27.43 M steps): \
     it reads the power chip's UEMStatusR (0x389C) and keeps the phone on while bit 1, the key held, is set (0x38F8); \
     let go before, with no other cause to start (0x36EC: a reset the chip records, an alarm or a charger), the phone \
     switches itself off (0x3780, WDR 0) [C:fw + C:run]; the length past that check, the check and a margin, is \
     chosen, the factory's own press at each start (ngfxe_emu_factory::procedure::dct4_wd2::POWER_PRESS)";

/// How long after the press that takes a photo the phone may first write it (`Keypad::photo_within_ms`).
const PHOTO: Fact<u32> = Fact::c(
    5_000,
    "survey:wd2-7610 (4.0421.4, a photo taken with the select key: \"Saving image\" stands on the display 2.9 s after \
     the key goes down, the first write to the flash comes 4.1 to 4.2 s after it, and from 0.5 s on until then the \
     processor sleeps less than half of its time) [C:run]; the length past that is chosen",
);

/// Evidence for every matrix position: the driver's scan and its two key tables, the schematics' matrix.
const MATRIX_EV: Ev = Ev::c(
    "survey:wd2-7610: ekeyb.dll of 4.0421.4: its line map (0x5036867C) senses UIF port 1's lines 0-5 and drives port \
     0's lines 0-4 and PDA GPIO 18; its scan (0x50367C80) reads the rows on lines 0-1 against the columns on port 0's \
     lines 0-1 and the rows on lines 2-5 against port 0's lines 2-4 and GPIO 18, each position's key its table's, \
     row by row (0x50369220: left soft key, Applications, right soft key, a fourth no 7610 fits; 0x50369230: Edit, \
     *, #, Clear, 1, 2, 3, 0, 4, 5, 6, Send, 7, 8, 9, End) by the key's scan code; doc:rh51/Schematics 5.0 sheet A-7 \
     (the keyboard's rows ROW0-ROW5 and columns COL0-COL5, the same positions)",
);

/// A key of the matrix on port 0's columns: (column, row) in the driver's bits.
macro_rules! matrix {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(WD2, KeyWire::Matrix { col: $col, row: $row })],
            ev: MATRIX_EV,
        }
    };
}

/// A key of the matrix's sixth column, PDA GPIO 18: its row in the driver's bits.
macro_rules! gpio_col {
    ($name:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(
                WD2,
                KeyWire::PinMatrix {
                    bank: 0,
                    line: 18,
                    row: $row,
                },
            )],
            ev: MATRIX_EV,
        }
    };
}

/// Evidence for the five-way key's lines.
const FIVE_WAY_EV: Ev = Ev::c(
    "survey:wd2-7610: ekeyb.dll of 4.0421.4 reads PDA GPIO 3-7 through DATAIN, low pressed (0x50368BBC), binds \
     IrqGPIO3Low to IrqGPIO7Low, and its direction states (0x50367A60-0x50367C04) with its table (0x5036927C: left, \
     up, right, down, select) give GPIO 6 left, 3 up, 4 right, 5 down and 7 select; doc:rh51/Schematics 5.0 sheet A-7 \
     (ROCKER1-5, each with an 18 kOhm pull-up, R110-R114)",
);

/// A five-way key's line on the PDA GPIO.
macro_rules! five_way {
    ($name:literal, $line:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(WD2, KeyWire::Pin { bank: 0, line: $line })],
            ev: FIVE_WAY_EV,
        }
    };
}

/// An input of the power chip named as a key.
macro_rules! input {
    ($name:literal, $function:ident, $input:ident, $ev:expr) => {
        Key {
            name: $name,
            functions: &[KeyFunction::$function],
            wires: &[(WD2, KeyWire::Pmic(PmicInput::$input))],
            ev: $ev,
        }
    };
}

/// The keys: the matrix row by row as the driver's tables list them, the five-way key, the power key, the plugs. A
/// key's index is its id in replay logs.
pub static KEYPAD_RH51: Keypad = Keypad {
    typing: None,
    start_hold_ms: Fact::s(2_000, START_HOLD),
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: Keypad::POWER,
    telephone_start: None,
    photo_within_ms: Some(PHOTO),
    second: Fact::c(
        SecondKey::Missed { short_ms: 600 },
        "survey:runs (nine digits on the idle screen, each pressed before the last one was up: 1, 3, 5, 7 and 9 are read; \
         0 held for 600 ms types 0, for 700 ms it opens the browser) [C:run]",
    ),
    strokes: crate::strokes::STROKES,
    titles: &[],
    marks: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Pad,
        "doc:rh51/Iss3/01-rh51-gen p. 6 ('5-way navigation key'); the product catalog, its folder \
         dct4/7610-rh51, lead.webp (a ring round its middle key)",
    ),
    keys: &[
        matrix!("lsk", 0, 0),
        matrix!("menu", 1, 0),
        matrix!("rsk", 0, 1),
        matrix!("edit", 2, 2),
        matrix!("*", 3, 2),
        matrix!("#", 4, 2),
        gpio_col!("clear", 2),
        matrix!("1", 2, 3),
        matrix!("2", 3, 3),
        matrix!("3", 4, 3),
        gpio_col!("0", 3),
        matrix!("4", 2, 4),
        matrix!("5", 3, 4),
        matrix!("6", 4, 4),
        gpio_col!("send", 4),
        matrix!("7", 2, 5),
        matrix!("8", 3, 5),
        matrix!("9", 4, 5),
        gpio_col!("end", 5),
        five_way!("up", 3),
        five_way!("right", 4),
        five_way!("down", 5),
        five_way!("left", 6),
        five_way!("select", 7),
        input!(
            "power",
            Power,
            Pwronx,
            Ev::d("doc:rh51/Iss3/07-rh51-sysmod: the power key on the UEME; its input PWRONX, as on every UEM phone")
        ),
        input!(
            "charger",
            Charger,
            Charger,
            Ev::c(
                "doc:rh51/Schematics 5.0 sheets A-3 and A-4 (the charging jack and the Pop-Port's pin 1 on the UEME's \
                 VCHARIN)"
            )
        ),
        input!(
            "headset",
            Headset,
            Headset,
            Ev::c("doc:rh51/Schematics 5.0 sheets A-3 and A-4 (the Pop-Port's pin 3 on the UEME's HEADINT)")
        ),
        input!(
            "hook",
            Hook,
            Hook,
            Ev::c("doc:rh51/Schematics 5.0 sheets A-3 and A-4 (the headset microphone's bias on the UEME's HOOKINT)")
        ),
        input!(
            "simout",
            SimOut,
            SimOut,
            Ev::d(
                "doc:rh51/Schematics 5.0 sheet A-4 (the UEME's SIMCARDDET, which nothing on the holder's side joins) \
                 [C]; survey:wd2-7610: 4.0421.4's SIM driver goes on where its bit is set and stops where it is clear \
                 (0x5290EE88) [C:fw]"
            )
        ),
        Key {
            name: "usb",
            functions: &[KeyFunction::UsbCable],
            wires: &[(WD2, KeyWire::UsbCable)],
            ev: Ev::c(
                "doc:rh51/Schematics 5.0 sheet A-3 (the Pop-Port X132's pins 5 to 7, VBUS, D+ and D-, on the USB \
                 controller D440 alone)",
            ),
        },
    ],
};

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::{KEYPAD_RH51, WD2};
    use ngfxe_desc::{KeyFunction, KeyWire, PmicInput};

    /// The driver's two tables, row by row, by position: (row, column) to the key, the sixth column GPIO 18
    /// (`0x50369220`, `0x50369230` on 4.0421.4; the fourth position of the first, a key no 7610 fits, left out).
    #[test]
    fn the_matrix_is_the_driver_s_tables() {
        const FIRST: [(u8, u8, &str); 3] = [(0, 0, "lsk"), (0, 1, "menu"), (1, 0, "rsk")];
        const SECOND: [&str; 16] = [
            "edit", "*", "#", "clear", "1", "2", "3", "0", "4", "5", "6", "send", "7", "8", "9", "end",
        ];
        let mut seen = 0;
        for k in KEYPAD_RH51.keys {
            let (row, col) = match k.wires {
                [(WD2, KeyWire::Matrix { col, row })] => (*row, *col),
                [(WD2, KeyWire::PinMatrix { bank: 0, line: 18, row })] => (*row, 5),
                _ => continue,
            };
            if row < 2 {
                assert!(FIRST.contains(&(row, col, k.name)), "{}", k.name);
            } else {
                assert!(col >= 2, "{}", k.name);
                assert_eq!(SECOND[usize::from(row - 2) * 4 + usize::from(col - 2)], k.name);
            }
            seen += 1;
        }
        assert_eq!(seen, 19, "the nineteen keys of the matrix");
    }

    /// Twenty-nine keys, each named and wired once to the board's node: nineteen on the matrix (four on GPIO 18's
    /// column), the five-way key on GPIO 3 to 7, then the power chip's inputs, the only ones with a function: the power
    /// key, the charger, a headset and its button, the SIM card out of its holder, the USB cable.
    #[test]
    fn the_set_s_shape() {
        let keys = KEYPAD_RH51.keys;
        assert_eq!(keys.len(), 30);
        for (i, k) in keys.iter().enumerate() {
            assert!(keys[..i].iter().all(|o| o.name != k.name), "{} twice", k.name);
            assert_eq!(k.wires.len(), 1, "{}", k.name);
            assert_eq!(k.wires[0].0, WD2, "{}", k.name);
        }
        let pins: Vec<(&str, u8)> = keys
            .iter()
            .filter_map(|k| match k.wires[0].1 {
                KeyWire::Pin { bank: 0, line } => Some((k.name, line)),
                _ => None,
            })
            .collect();
        assert_eq!(pins, [("up", 3), ("right", 4), ("down", 5), ("left", 6), ("select", 7)]);
        let column: Vec<&str> = keys
            .iter()
            .filter(|k| matches!(k.wires[0].1, KeyWire::PinMatrix { .. }))
            .map(|k| k.name)
            .collect();
        assert_eq!(column, ["clear", "0", "send", "end"]);
        for (at, name, function, input) in [
            (24, "power", KeyFunction::Power, PmicInput::Pwronx),
            (25, "charger", KeyFunction::Charger, PmicInput::Charger),
            (26, "headset", KeyFunction::Headset, PmicInput::Headset),
            (27, "hook", KeyFunction::Hook, PmicInput::Hook),
            (28, "simout", KeyFunction::SimOut, PmicInput::SimOut),
        ] {
            let (i, k) = KEYPAD_RH51.with(function).expect("a key with the function");
            assert_eq!((i, k.name, k.wires[0].1), (at, name, KeyWire::Pmic(input)));
        }
        let (i, k) = KEYPAD_RH51.with(KeyFunction::UsbCable).expect("the cable's key");
        assert_eq!((i, k.name, k.wires[0].1), (29, "usb", KeyWire::UsbCable));
        assert_eq!(keys.iter().filter(|k| !k.functions.is_empty()).count(), 6);
    }
}
