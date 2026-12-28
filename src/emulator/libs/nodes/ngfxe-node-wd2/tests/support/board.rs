// SPDX-License-Identifier: MPL-2.0

//! A WD2 board of part literals, for the tests' programs: the die, its UEME, the three NOR dies and the SDRAM at the
//! addresses the first WD2 board has them, its display module, and one key on a GPIO line. The products crates build the phones' boards,
//! and the catalogue alone reads those.

use ngfxe_desc::companion::uem::{ChargerLevels, HeadsetLevels, StatusBits, UemSetup};
use ngfxe_desc::soc::wd2::{Wd2Pin, Wd2Point};
use ngfxe_desc::{
    Attach, Board, Clock, ClockGraph, ClockRole, ClockSource, Companion, CompanionSetup, Ev, Fact, Fitment, Key,
    KeyWire, Keypad, LcdView, Node, Part, PartRef, ResolvedNode,
};
use ngfxe_node_wd2::{NODE, TIME_BASE};
use ngfxe_parts::{nor, panels, ram, uem, wd2};

/// What the board leaves unread.
const UNREAD: &str = "a test's board";
/// Where its facts come from.
pub(crate) const HERE: &str = "ngfxe:a test's board";

/// Four dies of 8 MiB, one on each chip select: the second WD2 board's fitting, the last where the first board has its
/// USB controller.
static FOUR: [Part; 4] = [
    part("D314", PartRef::Mem(&nor::NOR_4347287), &[bank(0x0000_0000)]),
    part("D316", PartRef::Mem(&nor::NOR_4347287), &[bank(0x0200_0000)]),
    part("D315", PartRef::Mem(&nor::NOR_4347287), &[bank(0x0400_0000)]),
    part("D317", PartRef::Mem(&nor::NOR_4347287), &[bank(0x0600_0000)]),
];

/// The key's number, and its GPIO line, which it pulls low.
pub(crate) const UP: u16 = 0;
pub(crate) const UP_LINE: u8 = 3;

const fn bank(base: u32) -> Attach {
    Attach::Wd2(Wd2Point::FlashBank {
        base: Fact::c(base, HERE),
    })
}

pub(crate) const fn part(refdes: &'static str, fit: PartRef, attach: &'static [Attach]) -> Part {
    Part {
        refdes: Fact::c(refdes, HERE),
        fit: Fitment::One(fit),
        attach,
        ev: Ev::c(HERE),
    }
}

static STACK: Part = part(
    "D460",
    PartRef::Mem(&nor::NOR_4347173),
    &[bank(0x0000_0000), bank(0x0200_0000)],
);
static USER: Part = part("D462", PartRef::Mem(&nor::NOR_4347113), &[bank(0x0400_0000)]);
static SDRAM: Part = part(
    "D461",
    PartRef::Mem(&ram::SDRAM_4347179),
    &[Attach::Wd2(Wd2Point::Sdram {
        base: Fact::c(0x0A00_0000, HERE),
    })],
);

static DISPLAY: Part = part(
    "I005",
    PartRef::Panel(&panels::TFT_4850831),
    &[Attach::Wd2(Wd2Point::Dif {
        view: Fact::c(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 208,
                cols: 176,
            },
            HERE,
        ),
        reset: Fact::c(Wd2Pin::genio(4), HERE),
    })],
);

static POWER: UemSetup = UemSetup {
    adc: &[],
    charger: ChargerLevels {
        vchar_in: Fact::Unknown(UNREAD),
        vchar_out: Fact::Unknown(UNREAD),
        ichar_on: Fact::Unknown(UNREAD),
        ichar_off: Fact::Unknown(UNREAD),
    },
    headset: HeadsetLevels {
        detect_in: Fact::Unknown(UNREAD),
        detect_out: Fact::Unknown(UNREAD),
        hook_open: Fact::Unknown(UNREAD),
        hook_up: Fact::Unknown(UNREAD),
        hook_down: Fact::Unknown(UNREAD),
    },
    backup: Fact::s(
        StatusBits {
            set: 0x0800,
            clear: 0x0020,
        },
        HERE,
    ),
    lights: Fact::Unknown(UNREAD),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &[],
    scale: None,
    radio: &[],
};

static WD2: Node = Node {
    id: NODE,
    silicon: &wd2::UPP_WD2_V3_2E,
    companions: &[Companion {
        part: &uem::UEME_4376347,
        setup: CompanionSetup::Uem(&POWER),
    }],
    parts: &[&STACK, &USER, &SDRAM, &DISPLAY],
    links: &[],
    lights: &[],
};

static KEYS: Keypad = Keypad {
    keys: &[Key {
        name: "up",
        functions: &[],
        wires: &[(NODE, KeyWire::Pin { bank: 0, line: UP_LINE })],
        ev: Ev::c(HERE),
    }],
    ..Keypad::NONE
};

static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::Unknown(UNREAD),
    clocks: &[],
};

static BOARD: Board = Board {
    id: "a-test-board",
    title: "a test's board",
    hwid: Fact::Unknown(UNREAD),
    nodes: &[&WD2],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown(UNREAD),
    step_node: &WD2,
    ui_node: &WD2,
    keys: &KEYS,
    battery: None,
    draw_ma: Fact::Unknown(UNREAD),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// `board` with four dies of 8 MiB.
fn four_dies(board: &'static Board) -> &'static Board {
    let [a, b, c, d] = &FOUR;
    let node: &'static Node = Box::leak(Box::new(Node {
        parts: Box::leak(Box::new([a, b, c, d, &SDRAM, &DISPLAY])),
        ..WD2
    }));
    Box::leak(Box::new(Board {
        nodes: Box::leak(Box::new([node])),
        step_node: node,
        ui_node: node,
        ..*board
    }))
}

/// `board` with its MCU's clock at `hz`.
fn clocked(board: &'static Board, hz: u64) -> &'static Board {
    let mcu: &'static Clock = Box::leak(Box::new(Clock {
        id: "mcu",
        role: ClockRole::Mcu,
        hz: Fact::c(hz, HERE),
        source: ClockSource::Crystal,
    }));
    let clocks: &'static ClockGraph = Box::leak(Box::new(ClockGraph {
        master_hz: Fact::c(TIME_BASE.master_hz(), HERE),
        clocks: Box::leak(Box::new([mcu])),
    }));
    Box::leak(Box::new(Board { clocks, ..*board }))
}

/// `board` with `more` beside its parts.
fn fitted(board: &'static Board, more: &[&'static Part]) -> &'static Board {
    let node: &'static Node = Box::leak(Box::new(Node {
        parts: Box::leak([board.step_node.parts, more].concat().into_boxed_slice()),
        ..*board.step_node
    }));
    Box::leak(Box::new(Board {
        nodes: Box::leak(Box::new([node])),
        step_node: node,
        ui_node: node,
        ..*board
    }))
}

/// The board's node, with its MCU's clock where one is named, with four dies of 8 MiB where `four`, and with `more`
/// parts.
pub(crate) fn node(mcu_hz: Option<u64>, four: bool, more: &[&'static Part]) -> ResolvedNode {
    let mut board = if four { four_dies(&BOARD) } else { &BOARD };
    if !more.is_empty() {
        board = fitted(board, more);
    }
    ResolvedNode::of(mcu_hz.map_or(board, |hz| clocked(board, hz)), NODE).expect("its node")
}
