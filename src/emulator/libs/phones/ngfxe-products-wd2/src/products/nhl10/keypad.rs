// SPDX-License-Identifier: MPL-2.0

//! The 6600's matrix, rocker and power chip inputs. The index of each key is its replay id.
//!
//! Each key is where a key of its name usually is, so the set names no place (`Keypad::places`). The product catalog's
//! picture (its folder dct4/6600-nhl10, lead.webp) shows the joystick under the display between the soft keys, Send
//! with Menu and Edit under it down the left rim, End with C under it on the right rim, and the digits. The press photo
//! of the skin `nhl-10` has the power key on the top edge. Nokia's service manual calls `menu` the application (menu)
//! key and `edit` the edit key (`doc:nhl10/Iss4/01-nhl10-gen`), as the apps do.

use ngfxe_desc::{Ev, Fact, Key, KeyFunction, KeyWire, Keypad, NavKey, PmicInput, SecondKey};

const MATRIX: Ev = Ev::c(
    "doc:nhl10/SB/Keypad_functionality_repair_hint (the six rows and six columns), 5.53.0 ekeyb.dll at \
     0x50366CEC [C:fw]. UIF port 1 supplies the rows. Port 0 supplies the first five columns and PDA GPIO 19 \
     supplies the last. The scan codes match the 7610's tables",
);
const ROCKER: Ev = Ev::d(
    "survey:wd2-6600: 5.53.0 ekeyb.dll at 0x50366CEC reads GenIO 13, 1, 2, 10 and 11 for mask bits 16 to 20 [C:fw]. The combination \
     table matches the 7610's, giving Left, Up, Right, Down and Select in that order [D]. Down also has a low \
     interrupt on PDA GPIO 23 (3.42.1 ekeyb.dll at 0x50364484 and 0x50364918) [C:fw]",
);

/// Evidence for the time a start holds the power key: the boot's one look at the key, as the 7610's.
const START_HOLD: &str = "survey:wd2-6600: 5.53.0's boot reads the key once, from the same timer as the 7610's \
     (survey:wd2-7610, 1.055 s after power-on): it reads the power chip's UEMStatusR (0x38B4) and keeps the phone on \
     while bit 1, the key held, is set (0x3910); let go before, the phone switches itself off [C:fw]; the length past \
     that check is chosen, the factory's own press at each start";

/// How long after the press that takes a photo the phone may first write it (`Keypad::photo_within_ms`).
const PHOTO: Fact<u32> = Fact::c(
    5_000,
    "survey:wd2-6600 (5.53.0, a photo taken with the select key: \"Saving image\" stands on the display 0.3 s after \
     the key goes down, a small write to the flash comes at once and the photo's own first after 2.1 to 2.4 s) \
     [C:run]; the length past that is chosen",
);

const fn key(name: &'static str, wires: &'static [(&'static str, KeyWire)], ev: Ev) -> Key {
    Key {
        name,
        wires,
        ev,
        functions: &[],
    }
}

macro_rules! matrix {
    ($name:literal, 5, $row:literal) => {
        key(
            $name,
            &[(
                "wd2",
                KeyWire::PinMatrix {
                    bank: 0,
                    line: 19,
                    row: $row,
                },
            )],
            MATRIX,
        )
    };
    ($name:literal, $col:literal, $row:literal) => {
        key($name, &[("wd2", KeyWire::Matrix { col: $col, row: $row })], MATRIX)
    };
}

macro_rules! rocker {
    ($name:literal, $line:literal) => {
        key($name, &[("wd2", KeyWire::Pin { bank: 1, line: $line })], ROCKER)
    };
}

macro_rules! input {
    ($name:literal, $function:ident, $pin:ident) => {
        Key {
            name: $name,
            functions: &[KeyFunction::$function],
            wires: &[("wd2", KeyWire::Pmic(PmicInput::$pin))],
            ev: Ev::d("doc:nhl10/Schematics_4.0 pp. 2–3 (D190, the inputs of the power chip as on other UEMK boards)"),
        }
    };
}

pub(super) static KEYPAD: Keypad = Keypad {
    typing: None,
    start_hold_ms: Fact::s(2_000, START_HOLD),
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: Keypad::POWER,
    telephone_start: None,
    photo_within_ms: Some(PHOTO),
    second: Fact::c(
        SecondKey::Missed { short_ms: 500 },
        "survey:runs (nine digits on the idle screen, each pressed before the last one was up: 1, 3, 5, 7 and 9 are read; \
         0 held for 500 ms types 0, for 600 ms it opens the browser) [C:run]",
    ),
    strokes: crate::strokes::STROKES,
    titles: &[],
    marks: &[],
    places: &[],
    nav: Fact::c(
        NavKey::Stick,
        "the product catalog, its folder dct4/6600-nhl10, parts.keypad (\"5-way joystick\") and lead.webp",
    ),
    keys: &[
        matrix!("lsk", 0, 0),
        matrix!("menu", 1, 0),
        matrix!("rsk", 0, 1),
        matrix!("edit", 2, 2),
        matrix!("*", 3, 2),
        matrix!("#", 4, 2),
        matrix!("clear", 5, 2),
        matrix!("1", 2, 3),
        matrix!("2", 3, 3),
        matrix!("3", 4, 3),
        matrix!("0", 5, 3),
        matrix!("4", 2, 4),
        matrix!("5", 3, 4),
        matrix!("6", 4, 4),
        matrix!("send", 5, 4),
        matrix!("7", 2, 5),
        matrix!("8", 3, 5),
        matrix!("9", 4, 5),
        matrix!("end", 5, 5),
        rocker!("up", 1),
        rocker!("right", 2),
        key(
            "down",
            &[
                ("wd2", KeyWire::Pin { bank: 1, line: 10 }),
                ("wd2", KeyWire::Pin { bank: 0, line: 23 }),
            ],
            ROCKER,
        ),
        rocker!("left", 13),
        rocker!("select", 11),
        input!("power", Power, Pwronx),
        input!("charger", Charger, Charger),
        input!("headset", Headset, Headset),
        input!("hook", Hook, Hook),
        input!("simout", SimOut, SimOut),
    ],
};
