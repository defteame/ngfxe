// SPDX-License-Identifier: MPL-2.0

//! A board of the node's own, for its tests: the SDRAM, and a DiskOnChip where a test asks for one.

#![expect(clippy::unwrap_used, reason = "test code")]

use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::{Attach, Board, ClockGraph, Ev, Fact, Fitment, Keypad, Node, Part, PartRef, ResolvedNode};
use ngfxe_emu_core::Time;
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{NODE, Omap1Builder, Omap1Node, Omap1Options, TIME_BASE};
use ngfxe_parts::omap1;

const UNREAD: &str = "a test's board";

static SDRAM: Part = Part {
    refdes: Fact::c("D1", "ngfxe:a test's part"),
    fit: Fitment::One(PartRef::Mem(&omap1::SDRAM_4347183)),
    attach: &[Attach::Omap1(Omap1Point::Emiff)],
    ev: Ev::c("ngfxe:a test's part"),
};
static DOC: Part = Part {
    refdes: Fact::c("D2", "ngfxe:a test's part"),
    fit: Fitment::One(PartRef::Nand(&omap1::MDOC_4347077)),
    attach: &[Attach::Omap1(Omap1Point::DiskOnChip {
        cs: Fact::c(0, "ngfxe:a test's part"),
        irq_gpio: Fact::c(9, "ngfxe:a test's part"),
    })],
    ev: Ev::c("ngfxe:a test's part"),
};
static APE: Node = Node {
    id: NODE,
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&SDRAM],
    links: &[],
    lights: &[],
};
static APE_DOC: Node = Node {
    id: NODE,
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&SDRAM, &DOC],
    links: &[],
    lights: &[],
};
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::Unknown(UNREAD),
    clocks: &[],
};
static BOARD: Board = Board {
    id: "a-test-board",
    title: "a test's board",
    hwid: Fact::Unknown(UNREAD),
    nodes: &[&APE],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown(UNREAD),
    step_node: &APE,
    ui_node: &APE,
    keys: &Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown(UNREAD),
    legality: &[],
    bulletins: &[],
    connectors: &[],
};

/// A node of [`BOARD`] that starts as `start` says.
pub(crate) fn node_of(start: Start) -> Omap1Node {
    built(&BOARD, start, LaidMedia::default()).unwrap()
}

/// The same node on a board with the 9500's DiskOnChip, `media` laid.
pub(crate) fn doc_node_of(start: Start, media: LaidMedia) -> Result<Omap1Node, NodeRefusal> {
    let board: &'static Board = Box::leak(Box::new(Board {
        nodes: Box::leak(Box::new([&APE_DOC])),
        step_node: &APE_DOC,
        ui_node: &APE_DOC,
        ..BOARD
    }));
    built(board, start, media)
}

fn built(board: &'static Board, start: Start, media: LaidMedia) -> Result<Omap1Node, NodeRefusal> {
    let knobs = Omap1Options {
        start: Some(start),
        ..Omap1Options::default()
    };
    Omap1Builder::build(
        &ResolvedNode::of(board, NODE).unwrap(),
        &NodeBuildOptions::default(),
        &knobs,
        media,
        &Accel::default(),
    )
}

/// `n` milliseconds of the node's time.
pub(crate) const fn ms(n: u64) -> Time {
    Time(n * TIME_BASE.master_hz() / 1000)
}

/// The words as they lie in memory.
pub(crate) fn bytes(words: &[u32]) -> Box<[u8]> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}
