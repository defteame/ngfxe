// SPDX-License-Identifier: MPL-2.0

//! The board's key set (L7): every key a script or a frontend can press, in script order: the keymat, the keys beside
//! it, and the plugs a board names as keys (a charger, a headset, the SIM out of its holder).
//!
//! **The key set is the board's** ([`Board::keys`](crate::board::Board::keys)); each key says where it is wired, node
//! by node. Most keys have one wire. A key two models must see has two: a power key on a matrix row that is also a
//! power-chip input (seven DCT-3 types: one node, two wires), or a Communicator's lid switch both processors read (two
//! nodes, a wire each). A key reaches a node as the board's key index; the node crate applies what each wire means.
//!
//! **A key's name is not its function.** Frontends find the power button, a headset's button and the plugs by
//! [`KeyFunction`], so a phone that switches on with its End key (14 BB5 types) names the key `end` and gives it
//! [`KeyFunction::Power`].
//!
//! **A wire names its node by id** ([`Node::id`](crate::node::Node::id), e.g. `"upp"`), not by reference, so one key
//! set serves every board whose nodes carry those ids (the 22-key set: the RH-20's three boards, the RM-37's and the
//! 7250i's three, each node `upp`). The catalogue refuses a key wired to a node its board lacks.

use crate::digest::{DigestRecord, DigestWriter, Key as DigestKey, digest_fields, digest_keys, digest_record};
use crate::fact::{Ev, Fact, FactValue};

/// Where a key is wired on a node.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyWire {
    /// A keypad matrix position, in the firmware's bits.
    Matrix {
        /// The column: a port 0 bit; on an OMAP a line of its keyboard's outputs (KBC).
        col: u8,
        /// The row: a port 1 bit; on an OMAP a line of its keyboard's inputs (KBR).
        row: u8,
    },
    /// An input of the node's PMIC.
    Pmic(PmicInput),
    /// A SoC general-purpose pin the key grounds (pressed reads low): a key off the matrix with its own interrupt line,
    /// read by the keyboard server beside the scan (the 3220's select key on GenIO 0, routed to GenIO interrupt line 5;
    /// eleven more DCT-4 types; measured on the firmware). The interrupt line is the firmware's routing, never a wiring
    /// fact. The UPP node drives the pin low while pressed, and its edges raise that line.
    Pin {
        /// The pin's bank, as wide as the SoC's banks (UPP GenIO 16, PDA GPIO 32; [`KeyWire::pin_index`]).
        bank: u8,
        /// The pin in its bank.
        line: u8,
    },
    /// A keypad port line the key grounds whatever the other port drives: no matrix position, a low input the scan
    /// reads alone (the 3220's Left on port 1 bit 5, its Right on port 0 bit 0; measured on the firmware). The UPP node
    /// builds it as a [`KeyWire::Pin`] held low while pressed.
    Line {
        /// The port: 0 columns, 1 rows.
        port: u8,
        /// The port bit.
        bit: u8,
    },
    /// A keypad matrix position whose column is a SoC general-purpose pin the scan drives, not a port 0 line: the key
    /// joins the pin to a row, a port 1 line (the 7610's sixth column, a PDA GPIO line beside port 0's five, holds four
    /// keys; measured on the firmware). The pin is counted as a [`KeyWire::Pin`]'s ([`KeyWire::pin_index`]).
    PinMatrix {
        /// The pin's bank, as wide as the SoC's banks.
        bank: u8,
        /// The pin in its bank.
        line: u8,
        /// The row: a port 1 bit.
        row: u8,
    },
    /// The cable at the node's USB device controller; held = plugged in.
    UsbCable,
    /// A key of a keyboard behind a controller of its own ([`PartRef::KeyController`](crate::part::PartRef)): the node
    /// hears of it from the controller.
    Controller {
        /// Its number in what the controller tells.
        number: u8,
    },
}

impl KeyWire {
    /// A [`KeyWire::Pin`]'s or a [`KeyWire::PinMatrix`]'s pin index, `bank × width + line`, `width` being the SoC's
    /// bank width (UPP GenIO 16; PDA GPIO 32, so bank 1 line 3 is pin 35). `None` for another wire, a line past the
    /// width or an index past `u32`; the node checks the pin exists. The 6230's direct keys are [`KeyWire::Line`]s.
    #[must_use]
    pub const fn pin_index(&self, width: u32) -> Option<u32> {
        let (bank, line) = match *self {
            KeyWire::Pin { bank, line } | KeyWire::PinMatrix { bank, line, .. } => (bank, line),
            _ => return None,
        };
        if line as u32 >= width {
            return None;
        }
        match (bank as u32).checked_mul(width) {
            Some(b) => b.checked_add(line as u32),
            None => None,
        }
    }
}

impl FactValue for KeyWire {}

/// A PMIC input a person operates through a key. The PMIC is the node's first companion (the UEM on every registered
/// board).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PmicInput {
    /// The power key (`PWRONX`).
    Pwronx,
    /// The charger input (`VCHAR`); pressed = plugged in.
    Charger,
    /// A headset on the accessory connector; held = plugged in.
    Headset,
    /// The headset's button.
    Hook,
    /// The SIM out of its holder; held = out.
    SimOut,
}

impl FactValue for PmicInput {}

/// What a key is for, beyond its name: the roles frontends and the runner find a key by. Most keys have none (a digit
/// is found by name). A key may hold several; a set holds at most one key of each.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeyFunction {
    /// Switches the phone on and off; a press can wake a switched-off phone.
    Power,
    /// The headset's button.
    Hook,
    /// A plug: the charger, held = in. Plugging it in can wake a switched-off phone.
    Charger,
    /// A plug: a headset on the accessory connector, held = in.
    Headset,
    /// A plug: the SIM out of its holder, held = out.
    SimOut,
    /// A plug: a USB cable, held = in.
    UsbCable,
}

impl FactValue for KeyFunction {}

impl KeyFunction {
    /// Whether this is a plug's function: left in or out, not pressed and released.
    pub const fn is_plug(self) -> bool {
        matches!(
            self,
            KeyFunction::Charger | KeyFunction::Headset | KeyFunction::SimOut | KeyFunction::UsbCable
        )
    }

    /// The apps' word for the function (`power`, `hook`, `charger`, `headset`, `sim_out`, `usb_cable`), which a board's face
    /// gives the app. The machine digest spells it apart (`sim-out`), so changing these moves no board.
    pub const fn word(self) -> &'static str {
        match self {
            KeyFunction::Power => "power",
            KeyFunction::Hook => "hook",
            KeyFunction::Charger => "charger",
            KeyFunction::Headset => "headset",
            KeyFunction::SimOut => "sim_out",
            KeyFunction::UsbCable => "usb_cable",
        }
    }
}

/// One key, by the name scripts and frontends use.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    /// `"0"`..`"9"`, `"*"`, `"#"`, `"lsk"`, `"up"`, `"power"` …
    pub name: &'static str,
    /// Its functions beyond its name (the power key, the hook, a plug).
    pub functions: &'static [KeyFunction],
    /// Its wires, each with the id of the node it reaches; one for most keys.
    pub wires: &'static [(&'static str, KeyWire)],
    /// How that is known.
    pub ev: Ev,
}

impl Key {
    /// Whether the key holds `function`.
    pub const fn has(&self, function: KeyFunction) -> bool {
        let mut i = 0;
        while i < self.functions.len() {
            if self.functions[i] as u8 == function as u8 {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Whether the key is a plug ([`KeyFunction::is_plug`]), which a script leaves in place and the window toggles.
    pub const fn is_plug(&self) -> bool {
        let mut i = 0;
        while i < self.functions.len() {
            if self.functions[i].is_plug() {
                return true;
            }
            i += 1;
        }
        false
    }

    /// The key's wires on the node `node` (its id on the board), in the key's order.
    pub fn wires_on<'a>(&self, node: &'a str) -> impl Iterator<Item = KeyWire> + 'a {
        self.wires.iter().filter(move |(n, _)| *n == node).map(|(_, w)| *w)
    }

    /// The positions in `nodes` (a machine's node ids, in its order) of the key's nodes, each once, in the key's order;
    /// nodes the machine lacks are skipped. Routes a key to the nodes that must see it.
    pub fn nodes_among<'a>(&self, nodes: &'a [&str]) -> impl Iterator<Item = usize> + use<'a> {
        self.nodes().filter_map(move |id| nodes.iter().position(|n| *n == id))
    }

    /// The ids of the nodes the key is wired to, each once, in the key's order.
    pub fn nodes(&self) -> impl Iterator<Item = &'static str> + use<> {
        let wires: &'static [(&'static str, KeyWire)] = self.wires;
        wires
            .iter()
            .enumerate()
            .filter(move |(i, (n, _))| !wires[..*i].iter().any(|(m, _)| m == n))
            .map(|(_, (n, _))| *n)
    }
}

/// A key's name for people where its phone's user guide gives it one of its own: the apps call a key by its name's
/// usual words (`select`, the middle selection key), and a guide that calls it otherwise (a Navi key) is followed.
#[derive(Clone, Copy, Debug)]
pub struct KeyTitle {
    /// The key's name in its set ([`Key::name`]).
    pub name: &'static str,
    /// The guide's words for it.
    pub title: &'static str,
    /// The guide and its page.
    pub ev: Ev,
}

/// The sign printed on a key of a phone where it is the phone's own: the apps know the usual sign of a key by its name
/// (`menu`, four squares), and a key set gives only the ones that differ from it ([`Keypad::marks`]).
#[derive(Clone, Copy, Debug)]
pub struct KeyMark {
    /// The key's name in its set ([`Key::name`]).
    pub name: &'static str,
    /// The sign.
    pub mark: Mark,
    /// The picture that shows it.
    pub ev: Ev,
}

/// A sign printed on a key ([`KeyMark`]), as an app draws it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(rename_all = "snake_case"))]
pub enum Mark {
    /// Three bars, one under the other, a small wedge before the first: a menu with a row marked.
    Bars,
    /// The programs: a ring, a dot and two bows that go round them.
    Programs,
    /// A dot in the key's middle: on an arm of a navigation key.
    Dot,
    /// A dot in the key's upper half.
    DotHigh,
    /// A dot in its lower half.
    DotLow,
    /// A triangle that points to the left.
    Triangle,
}

/// Where a key is on a phone that an app draws without a picture of it. The app knows the usual place of a key by its
/// name; a key set gives only the places that differ from it ([`Keypad::places`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(tag = "on", rename_all = "snake_case")
)]
pub enum KeyPlace {
    /// On the navigation key.
    Nav {
        /// Which part of it.
        at: NavPart,
    },
    /// Beside the navigation key.
    Beside {
        /// The side of it.
        side: KeySide,
        /// Over or under its middle.
        half: KeyHalf,
    },
    /// On the keypad.
    Pad {
        /// Its row.
        row: PadRow,
        /// Its column.
        col: PadColumn,
    },
    /// On an edge of the body.
    Edge {
        /// The edge.
        side: KeyEdge,
        /// Its order along it.
        slot: EdgeSlot,
    },
    /// Beside the display, in a column of keys along one side of it: a communicator's command buttons.
    Display {
        /// The side of it.
        side: KeySide,
        /// Its order from the top.
        slot: EdgeSlot,
    },
    /// On a keyboard, which has a key for each letter.
    Keyboard {
        /// Its row, from 0 at the top; its first row, for a key of several.
        row: u8,
        /// How far from the keyboard's left it begins, in eighths of a letter's key: a row of eight keys over thirteen
        /// letters' has its keys in whole eighths.
        start: u8,
        /// Its width, in eighths of a letter's key.
        width: u8,
        /// How many rows it is high.
        rows: u8,
        /// The part of a navigation key it is, where one stands among the keyboard's keys: its parts share one place.
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        part: Option<NavPart>,
    },
}

/// Plain numbers of a drawing: the seat that holds one says where it is from ([`KeySeat::ev`]).
impl FactValue for KeyPlace {}

impl KeyPlace {
    /// Whether a key here and a key at `other` would lie on each other: two of one place, or two of a keyboard whose
    /// boxes meet and that are not two parts of one navigation key.
    #[must_use]
    pub fn meets(self, other: KeyPlace) -> bool {
        let (
            KeyPlace::Keyboard {
                row,
                start,
                width,
                rows,
                part,
            },
            KeyPlace::Keyboard {
                row: other_row,
                start: other_start,
                width: other_width,
                rows: other_rows,
                part: other_part,
            },
        ) = (self, other)
        else {
            return self == other;
        };
        let one_box = (row, start, width, rows) == (other_row, other_start, other_width, other_rows);
        if one_box && part.is_some() && other_part.is_some() {
            return part == other_part;
        }
        let apart = |from: u8, long: u8, to: u8, wide: u8| {
            u16::from(from) + u16::from(long) <= u16::from(to) || u16::from(to) + u16::from(wide) <= u16::from(from)
        };
        !apart(row, rows, other_row, other_rows) && !apart(start, width, other_start, other_width)
    }
}

/// A part of the navigation key ([`KeyPlace::Nav`], [`KeyPlace::Keyboard`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(rename_all = "snake_case"))]
pub enum NavPart {
    /// Its upper arm.
    Up,
    /// Its right arm.
    Right,
    /// Its lower arm.
    Down,
    /// Its left arm.
    Left,
    /// Its middle.
    Centre,
}

/// A side of the navigation key ([`KeyPlace::Beside`]) or of the display ([`KeyPlace::Display`]), as a person holding
/// the phone sees it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(rename_all = "snake_case"))]
pub enum KeySide {
    /// The left.
    Left,
    /// The right.
    Right,
}

/// Over or under the navigation key's middle ([`KeyPlace::Beside`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(rename_all = "snake_case"))]
pub enum KeyHalf {
    /// Over it.
    Upper,
    /// Under it.
    Lower,
}

/// A row of the keypad ([`KeyPlace::Pad`]), from the top. As data it is its number.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(into = "u8"))]
pub enum PadRow {
    /// Over the digits.
    Over,
    /// The digits' first: 1, 2, 3.
    First,
    /// Their second: 4, 5, 6.
    Second,
    /// Their third: 7, 8, 9.
    Third,
    /// Their fourth: star, 0, hash.
    Fourth,
    /// Under the digits.
    Under,
}

impl PadRow {
    /// Its number: 1 to 4 the digits' rows, 0 the row over them, 5 the row under them.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            PadRow::Over => 0,
            PadRow::First => 1,
            PadRow::Second => 2,
            PadRow::Third => 3,
            PadRow::Fourth => 4,
            PadRow::Under => 5,
        }
    }
}

impl From<PadRow> for u8 {
    fn from(row: PadRow) -> u8 {
        row.number()
    }
}

/// A column of the keypad ([`KeyPlace::Pad`]). As data it is its number.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(into = "u8"))]
pub enum PadColumn {
    /// The left.
    Left,
    /// The middle.
    Middle,
    /// The right.
    Right,
}

impl PadColumn {
    /// Its number, 0 to 2 from the left.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            PadColumn::Left => 0,
            PadColumn::Middle => 1,
            PadColumn::Right => 2,
        }
    }
}

impl From<PadColumn> for u8 {
    fn from(col: PadColumn) -> u8 {
        col.number()
    }
}

/// A key's order along an edge of the body ([`KeyPlace::Edge`]) or a side of the display ([`KeyPlace::Display`]), from
/// the top (on the top edge, from the left). As data it is its number.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(into = "u8"))]
pub enum EdgeSlot {
    /// The first.
    First,
    /// The second.
    Second,
    /// The third.
    Third,
    /// The fourth.
    Fourth,
}

impl EdgeSlot {
    /// Its number, from 0.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            EdgeSlot::First => 0,
            EdgeSlot::Second => 1,
            EdgeSlot::Third => 2,
            EdgeSlot::Fourth => 3,
        }
    }
}

impl From<EdgeSlot> for u8 {
    fn from(slot: EdgeSlot) -> u8 {
        slot.number()
    }
}

/// An edge of the body that a key can be on ([`KeyPlace::Edge`]), as a person holding the phone sees it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(rename_all = "snake_case"))]
pub enum KeyEdge {
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
}

/// A key's place on its phone, where it is not the usual one of a key of its name.
#[derive(Clone, Copy, Debug)]
pub struct KeySeat {
    /// The key's name in its set ([`Key::name`]).
    pub name: &'static str,
    /// Its place.
    pub place: KeyPlace,
    /// The picture or the page that shows it.
    pub ev: Ev,
}

/// How a phone's navigation key moves ([`Keypad::nav`]): whether its directions are one key, which a finger can push
/// from one of them to the next without lifting.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(rename_all = "snake_case"))]
pub enum NavKey {
    /// Its directions aren't one key for four: up and down alone, as two keys or as one key's two ends, or none.
    Apart,
    /// One pad for the four directions, with a key in its middle or without.
    Pad,
    /// A joystick: a small stick, pushed towards a direction and pressed down.
    Stick,
}

impl FactValue for NavKey {}

/// What a phone's keyboard types: the signs of its keys, in the language of its software, and the keys on it that a
/// person holds with another or that open a program. An app that is given a character, typed on a computer's keyboard of
/// any layout, finds here the keys that make it; no app knows a key of a keyboard by its name.
#[derive(Clone, Copy, Debug)]
pub struct Typing {
    /// Its Shift keys, by their names in the set, one at least.
    pub shift: &'static [&'static str],
    /// The key held for a key's third signs.
    pub third: &'static str,
    /// The least from another key's press to a move of [`Typing::third`], milliseconds of the phone's time: moved sooner,
    /// software that is behind with its keys judges that press by the key as it stands later.
    pub third_apart_ms: Fact<u16>,
    /// The key held for a command of a program; `None` on a keyboard without one.
    pub ctrl: Option<&'static str>,
    /// The keys that open a program each, from the left; empty on a keyboard without any.
    pub programs: &'static [&'static str],
    /// The keys that type a sign, the space bar among them, at most once each.
    pub keys: &'static [KeySigns],
    /// The software's table of them.
    pub ev: Ev,
}

/// The signs of a keyboard's key ([`Typing::keys`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KeySigns {
    /// The key's name in its set ([`Key::name`]).
    pub name: &'static str,
    /// The sign it types alone.
    pub alone: char,
    /// With Shift.
    pub shift: Option<char>,
    /// With the key for the third signs ([`Typing::third`]): the first at one press, each next one in its place at one
    /// more while that key is held. Empty where it types none so.
    pub third: &'static str,
    /// The same with Shift held too.
    pub both: &'static str,
}
impl FactValue for KeySigns {}

impl KeySigns {
    /// A letter's key: the small letter alone, the capital with Shift.
    pub const fn letter(name: &'static str, letter: char) -> KeySigns {
        KeySigns::pair(name, letter.to_ascii_lowercase(), letter.to_ascii_uppercase())
    }

    /// A key with a sign alone and one with Shift.
    pub const fn pair(name: &'static str, alone: char, shift: char) -> KeySigns {
        KeySigns {
            name,
            alone,
            shift: Some(shift),
            third: "",
            both: "",
        }
    }

    /// The key with third signs, and with those it has with Shift held too.
    #[must_use]
    pub const fn and(self, third: &'static str, both: &'static str) -> KeySigns {
        KeySigns { third, both, ..self }
    }
}

/// Something a phone does with several of its keys, or with one pressed twice, by a name of its own ([`Keypad::strokes`]):
/// what a computer has a key or a sign for and the phone has none, such as Home or `+`. A key alone may have a second
/// name so, for what it is to a person and not what its phone writes on it: `kb-program-1` is the first program key of
/// any phone with a keyboard.
#[derive(Clone, Copy, Debug)]
pub struct Stroke {
    /// Its name, which no key of the set has.
    pub name: &'static str,
    /// The keys held for it, by their names, in the order they go down.
    pub held: &'static [&'static str],
    /// The key pressed.
    pub key: &'static str,
    /// How often, one after the other.
    pub times: u8,
    /// How long the held keys have to be down before the phone counts the key, milliseconds of its own time; 0: no
    /// time.
    pub lead_ms: u32,
    /// How that is known.
    pub ev: Ev,
}

impl Stroke {
    /// A key pressed once with others held.
    pub const fn with(name: &'static str, held: &'static [&'static str], key: &'static str, ev: Ev) -> Stroke {
        Stroke {
            name,
            held,
            key,
            times: 1,
            lead_ms: 0,
            ev,
        }
    }

    /// The same where the phone counts the key only once the others were down for `ms`.
    #[must_use]
    pub const fn after(self, ms: u32) -> Stroke {
        Stroke { lead_ms: ms, ..self }
    }

    /// Whether it is a second name of a key alone.
    pub const fn is_name(&self) -> bool {
        self.held.is_empty() && self.times == 1
    }
}

/// A key set, in script order. A key's index is its session id (`KeyId`), frozen in replay logs.
#[derive(Clone, Copy, Debug)]
pub struct Keypad {
    /// The keys.
    pub keys: &'static [Key],
    /// The keys its phone's user guide names in words of its own ([`KeyTitle`]), at most one each; empty where the
    /// guide reads as the apps do.
    pub titles: &'static [KeyTitle],
    /// The keys with a sign of their phone's own ([`KeyMark`]), at most one each; empty for most phones.
    pub marks: &'static [KeyMark],
    /// The keys whose place on the phone is not the usual one of their name ([`KeySeat`]), at most one each; empty for
    /// most phones.
    pub places: &'static [KeySeat],
    /// How its navigation key moves: an app lets a finger rock a pad or a stick.
    pub nav: Fact<NavKey>,
    /// What its keyboard types ([`Typing`]); `None` for a phone without a key for each letter.
    pub typing: Option<Typing>,
    /// How long a person holds the power key to switch the phone on, milliseconds: a start told nothing else
    /// (`--power-hold`). A phone's software looks at the key once it has come up and switches itself off where it is
    /// up by then, as for a key touched by accident.
    pub start_hold_ms: Fact<u32>,
    /// How long a person holds the power key to switch the phone off, milliseconds, or what it switches of it
    /// ([`Keypad::power`]): less, and the phone takes the press for a tap.
    pub off_hold_ms: Fact<u32>,
    /// What the power key switches: the whole phone, by itself or through a list of the phone's own, or on a phone of
    /// two processors its telephone alone.
    pub power: Fact<PowerKey>,
    /// How a start switches the telephone on, on a phone whose power key switches that alone ([`PowerKey::Telephone`]):
    /// the rest starts with the battery and leaves the telephone off. `None` for every other phone.
    pub telephone_start: Option<Fact<TelephoneStart>>,
    /// How long after the press that takes a photo, of a key or of its pen, the phone may first write the photo,
    /// milliseconds of its own time: it says that it saves it already. An app that stops the phone waits that long for
    /// it, while the phone works. `None` for a phone that writes it at once.
    pub photo_within_ms: Option<Fact<u32>>,
    /// What its software makes of a key pressed while another is down: an app gives it the keys of a fast typist so
    /// that it reads them all.
    pub second: Fact<SecondKey>,
    /// What the phone does with several of its keys, by name ([`Stroke`]), at most once each.
    pub strokes: &'static [Stroke],
}

/// The press of the power key that switches a phone's telephone on at a start, and what comes of it, milliseconds of the
/// phone's own time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TelephoneStart {
    /// From switched off until the key goes down.
    pub after_ms: u32,
    /// How long it is held.
    pub hold_ms: u32,
    /// From switched off until the telephone's display shows what it shows at rest: the operator and the clock.
    pub ready_ms: u32,
}
impl FactValue for TelephoneStart {}

/// What a phone's software makes of a key pressed while another is down.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SecondKey {
    /// It reads it, as any press.
    Read,
    /// It leaves it unread, however long the key stays down: every one, or some.
    Missed {
        /// How long it takes a press for a short one, milliseconds: a key held for longer does what it does held.
        short_ms: u32,
    },
}
impl FactValue for SecondKey {}

/// What the power key switches.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PowerKey {
    /// The whole phone.
    Phone,
    /// Its telephone alone: the rest runs from the battery on, whether the telephone is on or off, and the modem says
    /// which it is.
    Telephone,
    /// The whole phone, through a list of the phone's own that the key opens: a person switches the phone off there, or
    /// holds the key on until the phone takes that row by itself ([`Keypad::off_hold_ms`]). Held on a phone that is off,
    /// the key switches it on.
    List,
}
impl FactValue for PowerKey {}

impl Keypad {
    /// No keys, for a board without a key set.
    pub const NONE: Keypad = Keypad {
        keys: &[],
        titles: &[],
        marks: &[],
        places: &[],
        nav: Fact::c(NavKey::Apart, "a set of no keys"),
        typing: None,
        start_hold_ms: Keypad::START_HOLD_MS,
        off_hold_ms: Keypad::OFF_HOLD_MS,
        power: Keypad::POWER,
        telephone_start: None,
        photo_within_ms: None,
        second: Fact::c(SecondKey::Read, "a set of no keys"),
        strokes: &[],
    };

    /// The time of a phone whose software looks at the power key early in every start: one second.
    pub const START_HOLD_MS: Fact<u32> = Fact::s(
        1_000,
        "survey:boards (a person's press, which starts every modelled phone that names no time of its own) [C:run]",
    );

    /// The time of a phone that is switched off by the key alone: a second and a half.
    pub const OFF_HOLD_MS: Fact<u32> = Fact::s(
        1_500,
        "survey:boards (held so, the key switches every modelled phone off that names no time of its own; one build \
         takes 0.85 s) [C:run]",
    );

    /// A power key as nearly every phone's: it switches the phone.
    pub const POWER: Fact<PowerKey> = Fact::s(
        PowerKey::Phone,
        "survey:boards (every modelled phone of one processor is off until the key is held, and off after it) [C:run]",
    );

    /// Software that reads a key pressed while another is down.
    pub const SECOND_READ: Fact<SecondKey> = Fact::s(
        SecondKey::Read,
        "survey:boards (nine digits on the idle screen, each pressed before the last one was up: all nine are read) \
         [C:run]",
    );

    /// Software that reads no key while another is down.
    pub const SECOND_MISSED: Fact<SecondKey> = Fact::s(
        SecondKey::Missed { short_ms: 700 },
        "survey:boards (nine digits on the idle screen, each pressed before the last one was up: 1, 3, 5, 7 and 9 are \
         read; 0 held for 700 ms types 0, for 900 ms it opens the browser) [C:run]",
    );

    /// The plus sign of a phone with number keys: star pressed twice.
    pub const PLUS: Stroke = Stroke {
        name: "plus",
        held: &[],
        key: "*",
        times: 2,
        lead_ms: 0,
        ev: Ev::s(
            "survey:boards (on the idle screen star, star again 100, 200 or 400 ms after it, then 3, 8 and 0: +380 \
             stands there; star once and 3, 8: *38) [C:run]",
        ),
    };

    /// A key by name.
    pub fn key(&self, name: &str) -> Option<&'static Key> {
        self.keys.iter().find(|k| k.name == name)
    }

    /// The first key holding `function`, with its index.
    pub fn with(&self, function: KeyFunction) -> Option<(usize, &'static Key)> {
        self.keys.iter().enumerate().find(|(_, k)| k.has(function))
    }

    /// The user guide's words for the key `name` ([`Keypad::titles`]), or `None` where the guide reads as the apps do.
    pub fn title(&self, name: &str) -> Option<&'static str> {
        self.titles.iter().find(|t| t.name == name).map(|t| t.title)
    }

    /// The sign on the key `name` where it is the phone's own ([`Keypad::marks`]), or `None`.
    pub fn mark(&self, name: &str) -> Option<Mark> {
        self.marks.iter().find(|m| m.name == name).map(|m| m.mark)
    }

    /// The place of the key `name` where it is not the usual one ([`Keypad::places`]), or `None`.
    pub fn place(&self, name: &str) -> Option<KeyPlace> {
        self.places.iter().find(|s| s.name == name).map(|s| s.place)
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use super::{
        EdgeSlot, Key, KeyFunction, KeyHalf, KeyMark, KeyPlace, KeySeat, KeySide, KeyTitle, KeyWire, Keypad, Mark,
        NavPart, PmicInput,
    };
    use crate::fact::Ev;

    const fn key(name: &'static str, functions: &'static [KeyFunction]) -> Key {
        Key {
            name,
            functions,
            wires: &[],
            ev: Ev::c("a test"),
        }
    }

    /// A key is a plug when it holds the charger, headset or SIM-out function, whatever its name or wiring.
    #[test]
    fn a_plug_is_read_from_its_functions() {
        let plugs = [
            (KeyFunction::Power, false),
            (KeyFunction::Charger, true),
            (KeyFunction::Headset, true),
            (KeyFunction::Hook, false),
            (KeyFunction::SimOut, true),
            (KeyFunction::UsbCable, true),
        ];
        for (function, plug) in plugs {
            let k = Key {
                functions: alloc::vec![function].leak(),
                ..key("k", &[])
            };
            assert_eq!(k.is_plug(), plug, "{function:?}");
            assert!(k.has(function));
            assert_eq!(function.is_plug(), plug);
        }
        assert!(!key("5", &[]).is_plug());
        // a key that holds two: the End key that also switches the phone on
        let end = key("end", &[KeyFunction::Power, KeyFunction::Hook]);
        assert!(end.has(KeyFunction::Power) && end.has(KeyFunction::Hook) && !end.has(KeyFunction::Charger));
        assert!(!end.is_plug());
    }

    /// Each function's word is the apps' spelling (`sim_out`, not the digest's `sim-out`).
    #[test]
    fn a_function_is_named_in_the_apps_words() {
        let words = [
            (KeyFunction::Power, "power"),
            (KeyFunction::Hook, "hook"),
            (KeyFunction::Charger, "charger"),
            (KeyFunction::Headset, "headset"),
            (KeyFunction::SimOut, "sim_out"),
            (KeyFunction::UsbCable, "usb_cable"),
        ];
        for (function, word) in words {
            assert_eq!(function.word(), word, "{function:?}");
        }
    }

    /// A pin key's index counts banks as wide as the SoC's: UPP GenIO 16, PDA GPIO 32.
    #[test]
    fn a_pin_key_is_counted_by_its_banks_width() {
        let pin = |bank, line| KeyWire::Pin { bank, line };
        // lines of the PDA GPIO's bank 0, then bank 1's line 3
        assert_eq!(
            [pin(0, 6), pin(0, 7), pin(0, 13)].map(|w| w.pin_index(32)),
            [Some(6), Some(7), Some(13)]
        );
        assert_eq!(pin(1, 3).pin_index(32), Some(35));
        // the UPP's GenIO: the 3220's select on GenIO 0, a pin of bank 2
        assert_eq!((pin(0, 0).pin_index(16), pin(2, 15).pin_index(16)), (Some(0), Some(47)));
        // a line past the bank's width, another wire, an index past u32
        assert_eq!(pin(0, 16).pin_index(16), None);
        assert_eq!(KeyWire::Matrix { col: 1, row: 2 }.pin_index(16), None);
        assert_eq!(KeyWire::Pmic(PmicInput::Pwronx).pin_index(16), None);
        assert_eq!(pin(255, 0).pin_index(u32::MAX), None);
        // a matrix position on a pin: the pin counted alike, its row no part of it
        let col = |bank, line| KeyWire::PinMatrix { bank, line, row: 5 };
        assert_eq!(
            (col(0, 18).pin_index(32), col(1, 2).pin_index(32)),
            (Some(18), Some(34))
        );
        assert_eq!(col(0, 32).pin_index(32), None);
    }

    /// A key is found by function, with its index: the first that holds it.
    #[test]
    fn a_key_is_found_by_function() {
        static KEYS: [Key; 3] = [
            key("1", &[]),
            key("end", &[KeyFunction::Power]),
            key("charger", &[KeyFunction::Charger]),
        ];
        let pad = Keypad {
            keys: &KEYS,
            ..Keypad::NONE
        };
        assert_eq!(pad.with(KeyFunction::Power).map(|(i, k)| (i, k.name)), Some((1, "end")));
        assert_eq!(
            pad.with(KeyFunction::Charger).map(|(i, k)| (i, k.name)),
            Some((2, "charger"))
        );
        assert!(pad.with(KeyFunction::Hook).is_none());
        assert!(Keypad::NONE.with(KeyFunction::Power).is_none());
        assert!(Keypad::NONE.key("1").is_none());
    }

    /// A key's title is its guide's, where the set gives one; every other key has none.
    #[test]
    fn a_keys_title_is_its_guides() {
        static KEYS: [Key; 2] = [key("select", &[]), key("1", &[])];
        static TITLES: [KeyTitle; 1] = [KeyTitle {
            name: "select",
            title: "Navi key",
            ev: Ev::c("a test"),
        }];
        let pad = Keypad {
            keys: &KEYS,
            titles: &TITLES,
            ..Keypad::NONE
        };
        assert_eq!(pad.title("select"), Some("Navi key"));
        assert_eq!(pad.title("1"), None);
        assert_eq!(Keypad::NONE.title("select"), None);
    }

    /// A key's sign is given where its phone has one of its own; every other key has the usual one of its name.
    #[test]
    fn a_keys_sign_is_given_where_it_is_the_phones_own() {
        static KEYS: [Key; 2] = [key("menu", &[]), key("1", &[])];
        static MARKS: [KeyMark; 1] = [KeyMark {
            name: "menu",
            mark: Mark::Bars,
            ev: Ev::c("a test"),
        }];
        let pad = Keypad {
            keys: &KEYS,
            marks: &MARKS,
            ..Keypad::NONE
        };
        assert_eq!(pad.mark("menu"), Some(Mark::Bars));
        assert_eq!(pad.mark("1"), None);
        assert_eq!(Keypad::NONE.mark("menu"), None);
    }

    /// A key's place is given where the set gives one; every other key has its usual one, which the set leaves out.
    #[test]
    fn a_keys_place_is_given_where_it_is_not_the_usual_one() {
        static KEYS: [Key; 2] = [key("clear", &[]), key("1", &[])];
        const AT: KeyPlace = KeyPlace::Beside {
            side: KeySide::Left,
            half: KeyHalf::Lower,
        };
        static PLACES: [KeySeat; 1] = [KeySeat {
            name: "clear",
            place: AT,
            ev: Ev::c("a test"),
        }];
        let pad = Keypad {
            keys: &KEYS,
            places: &PLACES,
            ..Keypad::NONE
        };
        assert_eq!(pad.place("clear"), Some(AT));
        assert_eq!(pad.place("1"), None);
        assert_eq!(Keypad::NONE.place("clear"), None);
    }

    /// Two keys lie on each other in one place, and on a keyboard where their boxes meet; the parts of a navigation key
    /// among a keyboard's keys share one box.
    #[test]
    fn two_keys_meet_in_one_place() {
        let on = |row, start, width, rows, part| KeyPlace::Keyboard {
            row,
            start,
            width,
            rows,
            part,
        };
        let key = |row, start| on(row, start, 8, 1, None);
        let command = |slot| KeyPlace::Display {
            side: KeySide::Right,
            slot,
        };
        assert!(command(EdgeSlot::Fourth).meets(command(EdgeSlot::Fourth)));
        assert!(!command(EdgeSlot::Fourth).meets(command(EdgeSlot::Third)));
        assert!(!command(EdgeSlot::First).meets(key(0, 0)));
        // side by side, one over the other; a wide one over two; a high one beside the row under its own
        assert!(!key(1, 0).meets(key(1, 8)) && !key(1, 0).meets(key(2, 0)));
        let wide = on(0, 0, 13, 1, None);
        assert!(wide.meets(key(0, 8)) && key(0, 8).meets(wide) && !wide.meets(key(0, 16)));
        let high = on(2, 96, 8, 2, None);
        assert!(high.meets(key(3, 96)) && !high.meets(key(3, 88)) && !high.meets(key(4, 96)));
        // a stick's parts, and a key over one of them
        let part = |p| on(4, 80, 16, 2, Some(p));
        assert!(!part(NavPart::Up).meets(part(NavPart::Centre)) && part(NavPart::Up).meets(part(NavPart::Up)));
        assert!(part(NavPart::Up).meets(key(5, 88)) && part(NavPart::Up).meets(on(4, 80, 16, 2, None)));
        // the end of the numbers
        assert!(on(255, 255, 255, 255, None).meets(on(255, 255, 1, 1, None)));
    }

    /// A key's wires by node: one on one node, two on one node (a power key on the matrix and the power chip), one on
    /// each of two nodes (a lid switch).
    #[test]
    fn a_keys_wires_are_read_by_node() {
        let one = Key {
            wires: &[("upp", KeyWire::Matrix { col: 1, row: 2 })],
            ..key("1", &[])
        };
        assert_eq!(one.nodes().collect::<Vec<_>>(), ["upp"]);
        assert_eq!(
            one.wires_on("upp").collect::<Vec<_>>(),
            [KeyWire::Matrix { col: 1, row: 2 }]
        );
        assert_eq!(one.wires_on("ape").count(), 0);
        let twice = Key {
            wires: &[
                ("mad", KeyWire::Matrix { col: 0, row: 4 }),
                ("mad", KeyWire::Pmic(PmicInput::Pwronx)),
            ],
            ..key("power", &[KeyFunction::Power])
        };
        assert_eq!(twice.nodes().collect::<Vec<_>>(), ["mad"]);
        assert_eq!(twice.wires_on("mad").count(), 2);
        let lid = Key {
            wires: &[
                ("cmt", KeyWire::Pin { bank: 0, line: 3 }),
                ("ape", KeyWire::Line { port: 1, bit: 5 }),
                ("cmt", KeyWire::Pmic(PmicInput::Hook)),
            ],
            ..key("lid", &[])
        };
        assert_eq!(lid.nodes().collect::<Vec<_>>(), ["cmt", "ape"]);
        // routed to a machine's nodes by their order: both, in the key's order; the one it holds; none
        assert_eq!(lid.nodes_among(&["cmt", "ape"]).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(lid.nodes_among(&["ape", "cmt"]).collect::<Vec<_>>(), [1, 0]);
        assert_eq!(lid.nodes_among(&["ape"]).collect::<Vec<_>>(), [0]);
        assert_eq!(lid.nodes_among(&["upp"]).count(), 0);
        assert_eq!(twice.nodes_among(&["mad"]).collect::<Vec<_>>(), [0]);
        assert_eq!(
            lid.wires_on("ape").collect::<Vec<_>>(),
            [KeyWire::Line { port: 1, bit: 5 }]
        );
        assert_eq!(lid.wires_on("cmt").count(), 2);
    }
}

// The machine digest's entries (`crate::digest`).

impl DigestRecord for KeyWire {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            KeyWire::Matrix { col, row } => {
                w.variant("matrix");
                w.field("col", col);
                w.field("row", row);
            }
            KeyWire::Pmic(input) => {
                w.variant("pmic");
                input.entries(w);
            }
            KeyWire::Pin { bank, line } => {
                w.variant("pin");
                w.field("bank", bank);
                w.field("line", line);
            }
            KeyWire::Line { port, bit } => {
                w.variant("line");
                w.field("port", port);
                w.field("bit", bit);
            }
            KeyWire::PinMatrix { bank, line, row } => {
                w.variant("pin-matrix");
                w.field("bank", bank);
                w.field("line", line);
                w.field("row", row);
            }
            KeyWire::UsbCable => w.variant("usb-cable"),
            KeyWire::Controller { number } => {
                w.variant("controller");
                w.field("number", number);
            }
        }
    }
}

digest_keys!(PmicInput {
    Pwronx => "pwronx",
    Charger => "charger",
    Headset => "headset",
    Hook => "hook",
    SimOut => "sim-out",
});

digest_keys!(KeyFunction {
    Power => "power",
    Hook => "hook",
    Charger => "charger",
    Headset => "headset",
    SimOut => "sim-out",
    UsbCable => "usb-cable",
});

/// A key: name, functions and wires; each wire records its node's id (a reference, like a link's far node) and its
/// place there.
impl DigestRecord for Key {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let Key {
            name,
            functions,
            wires,
            ev: _,
        } = self;
        w.field("name", name);
        w.field("functions", functions);
        w.record(DigestKey::Name("wires"), |w| {
            for (i, (node, wire)) in wires.iter().enumerate() {
                w.record(DigestKey::At(u32::try_from(i).unwrap_or(u32::MAX)), |w| {
                    w.text(DigestKey::Name("node"), node);
                    w.field("wire", wire);
                });
            }
        });
    }
}

digest_fields!(Keypad {
    keys => "keys"
} skip { start_hold_ms, off_hold_ms, power, telephone_start, photo_within_ms, second, strokes, titles, marks, places, nav, typing });

digest_record!(KeyWire, Key);
