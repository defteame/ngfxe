// SPDX-License-Identifier: MPL-2.0

//! A board of the node's own, for its tests: the SDRAM, and a DiskOnChip, a codec, a camera, keys, displays or a
//! wireless network's controller where a test asks for them.

#![expect(clippy::unwrap_used, reason = "test code")]
#![allow(dead_code, reason = "each test takes what it needs")]

use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::{
    Attach, Board, CameraModulePart, ClockGraph, Endpoint, Ev, Fact, Fitment, HallSwitchPart, Key, KeyWire, Keypad,
    LcdView, Link, LinkKind, NetRole, Node, PanelPart, Part, PartRef, ResistorPart, ResolvedNode, TouchFilm,
};
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal, Spawner};
use ngfxe_emu_core::{Node as _, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{NODE, Omap1Builder, Omap1Node, Omap1Options, TIME_BASE};
use ngfxe_part_camera::Scene;
use ngfxe_parts::{audio, camera, ir, omap1, power, usb, wireless};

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
        irq_gpio: Some(Fact::c(9, "ngfxe:a test's part")),
    })],
    ev: Ev::c("ngfxe:a test's part"),
};
static CODEC: Part = Part {
    refdes: Fact::c("D3", "ngfxe:a test's part"),
    fit: Fitment::One(PartRef::Codec(&audio::TLV320AIC23B)),
    attach: &[Attach::Omap1(Omap1Point::Codec {
        address: Fact::c(0x1A, "ngfxe:a test's part"),
    })],
    ev: Ev::c("ngfxe:a test's part"),
};
static AMPLIFIER: Part = Part {
    refdes: Fact::c("D6", "ngfxe:a test's part"),
    fit: Fitment::One(PartRef::Amplifier(&audio::LM4855)),
    attach: &[Attach::Omap1(Omap1Point::Amplifier {
        port: Fact::c(2, "ngfxe:a test's part"),
    })],
    ev: Ev::c("ngfxe:a test's part"),
};
static KEYBOARD: Part = Part {
    refdes: Fact::c("D4", "ngfxe:a test's part"),
    fit: Fitment::One(PartRef::KeyController(&omap1::COP8TAC9)),
    attach: &[Attach::Omap1(Omap1Point::KeyController {
        address: Fact::c(0x56, "ngfxe:a test's part"),
        irq_mpuio: Fact::c(2, "ngfxe:a test's part"),
        reset_gpio: Fact::c(14, "ngfxe:a test's part"),
    })],
    ev: Ev::c("ngfxe:a test's part"),
};
static CARD_SUPPLY: Part = Part {
    refdes: Fact::c("D5", "ngfxe:a test's part"),
    fit: Fitment::One(PartRef::MmcInterface(&power::LP3985_4341715)),
    attach: &[Attach::Omap1(Omap1Point::CardSupply {
        gpio: Fact::c(15, "ngfxe:a test's part"),
    })],
    ev: Ev::c("ngfxe:a test's part"),
};
/// A key on the matrix, at column 2 and row 1; one of the keyboard's controller, number 0x2C; one of another node.
static KEYS: Keypad = Keypad {
    keys: &[
        key("a", &[(NODE, KeyWire::Matrix { col: 2, row: 1 })]),
        key("b", &[(NODE, KeyWire::Controller { number: 0x2C })]),
        key("c", &[("far", KeyWire::Matrix { col: 0, row: 0 })]),
    ],
    ..Keypad::NONE
};
const fn key(name: &'static str, wires: &'static [(&'static str, KeyWire)]) -> Key {
    Key {
        name,
        functions: &[],
        wires,
        ev: Ev::c("ngfxe:a test's key"),
    }
}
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
static APE_CODEC: Node = Node {
    id: NODE,
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&SDRAM, &CODEC],
    links: &[],
    lights: &[],
};
static APE_AMPLIFIED: Node = Node {
    id: NODE,
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&SDRAM, &CODEC, &AMPLIFIER],
    links: &[],
    lights: &[],
};
static APE_KEYS: Node = Node {
    id: NODE,
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&SDRAM, &KEYBOARD],
    links: &[],
    lights: &[],
};
static APE_CARD: Node = Node {
    id: NODE,
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&SDRAM, &CARD_SUPPLY],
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
    poses: &[],
};

/// A node of [`BOARD`] that starts as `start` says.
pub(crate) fn node_of(start: Start) -> Omap1Node {
    built(&BOARD, start, LaidMedia::default()).unwrap()
}

/// The same node, its translators' blocks made on threads of their own.
pub(crate) fn node_with_threads(start: Start) -> Omap1Node {
    let knobs = Omap1Options {
        start: Some(start),
        ..Omap1Options::default()
    };
    let threads = Spawner::new(|job| {
        let b = std::thread::Builder::new().stack_size(8 << 20);
        b.spawn(job).unwrap();
    });
    built_on(&BOARD, &knobs, LaidMedia::default(), &Accel::new(Some(threads))).unwrap()
}

/// The same node on a board with the 9500's DiskOnChip, `media` laid.
pub(crate) fn doc_node_of(start: Start, media: LaidMedia) -> Result<Omap1Node, NodeRefusal> {
    built(board_of(&APE_DOC), start, media)
}

/// The same node on a board that joins its DiskOnChip's interrupt output to nothing.
pub(crate) fn open_doc_node_of(start: Start) -> Omap1Node {
    let point = Omap1Point::DiskOnChip {
        cs: Fact::c(0, "ngfxe:a test's part"),
        irq_gpio: None,
    };
    let node = ape_with(PartRef::Nand(&omap1::MDOC_4347077), point);
    built(board_of(node), start, LaidMedia::default()).unwrap()
}

/// The same node on a board with a switch at its battery's door, on MPUIO 7.
pub(crate) fn door_node_of(start: Start) -> Omap1Node {
    static SWITCH: HallSwitchPart = HallSwitchPart {
        name: "a test's switch",
        nokia_code: Fact::Unknown(UNREAD),
    };
    let mpuio = Fact::c(7, "ngfxe:a test's part");
    let node = ape_with(PartRef::HallSwitch(&SWITCH), Omap1Point::DoorSwitch { mpuio });
    built(board_of(node), start, LaidMedia::default()).unwrap()
}

/// The same node on a board with a resistor that pulls GPIO line `gpio` up.
pub(crate) fn pulled_node_of(start: Start, gpio: u8) -> Result<Omap1Node, NodeRefusal> {
    static RESISTOR: ResistorPart = ResistorPart {
        name: "a test's resistor",
        ohms: Fact::Unknown(UNREAD),
    };
    let gpio = Fact::c(gpio, "ngfxe:a test's part");
    let node = ape_with(PartRef::Resistor(&RESISTOR), Omap1Point::PullUp { gpio });
    built(board_of(node), start, LaidMedia::default())
}

/// The same node on a board with the 9500's memory card slot, `media` laid.
pub(crate) fn card_node_of(start: Start, media: LaidMedia) -> Result<Omap1Node, NodeRefusal> {
    built(board_of(&APE_CARD), start, media)
}

/// The same node on a board with the 9500's codec.
pub(crate) fn codec_node_of(start: Start) -> Omap1Node {
    built(board_of(&APE_CODEC), start, LaidMedia::default()).unwrap()
}

/// The same node on a board with the 9500's codec and the amplifier behind it.
pub(crate) fn amplified_node_of(start: Start) -> Omap1Node {
    built(board_of(&APE_AMPLIFIED), start, LaidMedia::default()).unwrap()
}

/// What the camera module's identity register reads on the test's board.
pub(crate) const CAMERA_IDENTITY: u8 = 0x52;

/// The same node on a board with the 9500's codec and keyboard controller and camera module `module`, `scene` in front
/// of it and its supplies on the GPIO lines `supplies` where the board switches them. The 9500's module has the
/// identity [`CAMERA_IDENTITY`].
pub(crate) fn camera_node_of(
    start: Start,
    scene: Option<Scene>,
    module: &'static CameraModulePart,
    supplies: Option<[u8; 2]>,
) -> Omap1Node {
    const PART: &str = "ngfxe:a test's part";
    let point = Omap1Point::Camera {
        address: Fact::c(0x3C, PART),
        identity: core::ptr::eq(module, &camera::TCM8100MD_4858041).then(|| Fact::c(CAMERA_IDENTITY, PART)),
        supplies: supplies.map(|lines| Fact::c(lines, PART)),
    };
    let camera = ape_with(PartRef::CameraModule(module), point).parts[1];
    let node: &'static Node = Box::leak(Box::new(Node {
        parts: Box::leak(Box::new([&SDRAM, &CODEC, &KEYBOARD, camera])),
        ..APE
    }));
    let knobs = Omap1Options {
        start: Some(start),
        camera: scene,
        ..Omap1Options::default()
    };
    built_with(board_of(node), &knobs, LaidMedia::default()).unwrap()
}

/// The lines of the Bluetooth chip on the test's board: its reset's, its wake-up line, the MPU's.
pub(crate) const BLUETOOTH_LINES: [u8; 3] = [2, 1, 11];

/// The same node on a board with the 9500's Bluetooth chip on UART `uart`, on `lines`.
pub(crate) fn bluetooth_node_of(start: Start, uart: u8, lines: [u8; 3]) -> Result<Omap1Node, NodeRefusal> {
    const PART: &str = "ngfxe:a test's part";
    let [reset, wake, host_wake] = lines;
    let point = Omap1Point::Bluetooth {
        uart: Fact::c(uart, PART),
        reset_gpio: Fact::c(reset, PART),
        wake_gpio: Fact::c(wake, PART),
        host_wake_mpuio: Fact::c(host_wake, PART),
    };
    let node = ape_with(PartRef::Bluetooth(&wireless::BC213143A_17_4370975), point);
    built(board_of(node), start, LaidMedia::default())
}

/// The same node on a board with the 9500's infrared transceiver on UART `uart`.
pub(crate) fn infrared_node_of(start: Start, uart: u8) -> Result<Omap1Node, NodeRefusal> {
    let point = Omap1Point::Infrared {
        uart: Fact::c(uart, "ngfxe:a test's part"),
    };
    let node = ape_with(PartRef::Ir(&ir::RPM960_H14E3A), point);
    built(board_of(node), start, LaidMedia::default())
}

/// The same node on a board with the 9500's supply of the USB pins, its enable input on GPIO line `gpio`, and the
/// cable's key, key 0.
pub(crate) fn usb_node_of(start: Start, gpio: u8) -> Result<Omap1Node, NodeRefusal> {
    static CABLE: Keypad = Keypad {
        keys: &[key("usb", &[(NODE, KeyWire::UsbCable)])],
        ..Keypad::NONE
    };
    let point = Omap1Point::UsbSupply {
        gpio: Fact::c(gpio, "ngfxe:a test's part"),
    };
    let node = ape_with(PartRef::UsbSupply(&usb::LP2985A_4340663), point);
    let board = Box::leak(Box::new(Board {
        keys: &CABLE,
        ..*board_of(node)
    }));
    built(board, start, LaidMedia::default())
}

/// What `n` saves of the parts a snapshot may lack: each section's name and bytes.
pub(crate) fn later_parts(n: &mut Omap1Node) -> Vec<(String, Vec<u8>)> {
    sections_of(n, true)
}

/// Loads into `n` what `from` saves, as a snapshot has it from before the node had those parts.
pub(crate) fn load_from_before(n: &mut Omap1Node, from: &mut Omap1Node) {
    for (name, data) in sections_of(from, false) {
        let i = n.sections().iter().position(|s| s.name.to_string() == name).unwrap();
        let mut r = Loader::new(&name, &data);
        n.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None), "{name}");
    }
    n.loaded();
}

/// The sections of `n` a snapshot may lack, or the others: each one's name and bytes.
fn sections_of(n: &mut Omap1Node, optional: bool) -> Vec<(String, Vec<u8>)> {
    let names: Vec<(bool, String)> = n.sections().iter().map(|s| (s.optional, s.name.to_string())).collect();
    let one = |(i, (_, name)): (usize, (bool, String))| {
        let mut w = Saver::new("a node's section");
        n.visit_section(i, &mut w);
        (name, w.finish().unwrap())
    };
    let of = |x: &(usize, (bool, String))| x.1.0 == optional;
    names.into_iter().enumerate().filter(of).map(one).collect()
}

/// The lines of the wireless network's controller on the test's board: the interrupt's, the supply's, the reset's.
pub(crate) const WLAN_LINES: [u8; 3] = [1, 7, 6];

/// The same node on a board with the 9500's wireless network controller at chip select `cs`, on `lines`.
pub(crate) fn wlan_node_of(start: Start, cs: u8, lines: [u8; 3]) -> Result<Omap1Node, NodeRefusal> {
    const PART: &str = "ngfxe:a test's part";
    let [irq, power, reset] = lines;
    let point = Omap1Point::Wlan {
        cs: Fact::c(cs, PART),
        irq_mpuio: Fact::c(irq, PART),
        power_gpio: Fact::c(power, PART),
        reset_gpio: Fact::c(reset, PART),
    };
    let node = ape_with(PartRef::Wlan(&wireless::TNETW_4377023), point);
    built(board_of(node), start, LaidMedia::default())
}

/// The same node on a board with the 9500's keyboard controller and [`KEYS`].
pub(crate) fn keyed_node_of(start: Start) -> Omap1Node {
    let board = Box::leak(Box::new(Board {
        keys: &KEYS,
        ..*board_of(&APE_KEYS)
    }));
    built(board, start, LaidMedia::default()).unwrap()
}

/// The same node on a board with the 9500's inner display, its reset on GPIO 13 and two lines of 16 pixels its view,
/// and with `serial` on the MicroWire alone, its reset on GPIO 7.
pub(crate) fn screens_node_of(start: Start, serial: &'static PanelPart) -> Result<Omap1Node, NodeRefusal> {
    const PART: &str = "ngfxe:a test's part";
    let part = |panel, point| -> &'static Part {
        Box::leak(Box::new(Part {
            refdes: Fact::c("D7", PART),
            fit: Fitment::One(PartRef::Panel(panel)),
            attach: Box::leak(Box::new([Attach::Omap1(point)])),
            ev: Ev::c(PART),
        }))
    };
    let view = |org, rows, cols| {
        let view = LcdView {
            org_row: org,
            org_col: org,
            rows,
            cols,
        };
        Fact::c(view, PART)
    };
    let scanned = Omap1Point::Lcd {
        view: view(0, 2, 16),
        cs: Fact::c(3, PART),
        reset_gpio: Fact::c(13, PART),
    };
    let alone = Omap1Point::UwireLcd {
        cs: Fact::c(0, PART),
        reset_gpio: Fact::c(7, PART),
        view: view(1, 130, 130),
    };
    let parts = [&SDRAM, part(&omap1::PDA_LCD_4850839, scanned), part(serial, alone)];
    let node: &'static Node = Box::leak(Box::new(Node {
        parts: Box::leak(Box::new(parts)),
        ..APE
    }));
    built(board_of(node), start, LaidMedia::default())
}

/// The same node on a board with the 7710's display, its reset on GPIO 13 and two lines of 16 pixels its view.
pub(crate) fn register_screen_node_of(start: Start) -> Omap1Node {
    const PART: &str = "ngfxe:a test's part";
    let view = LcdView {
        org_row: 0,
        org_col: 0,
        rows: 2,
        cols: 16,
    };
    let point = Omap1Point::Lcd {
        view: Fact::c(view, PART),
        cs: Fact::c(3, PART),
        reset_gpio: Fact::c(13, PART),
    };
    let node = ape_with(PartRef::Panel(&omap1::LCD_4850371), point);
    built(board_of(node), start, LaidMedia::default()).unwrap()
}

/// The same node on a board with the 7710's touch controller, its pen output on MPUIO 4, at chip select `cs` of the
/// MicroWire, and with a display of 640 by 320 pixels at chip select 3 under its film where `display` says so.
pub(crate) fn touch_node_of(start: Start, cs: u8, display: bool) -> Result<Omap1Node, NodeRefusal> {
    const PART: &str = "ngfxe:a test's part";
    let film = TouchFilm {
        left: 206,
        right: 3865,
        top: 354,
        bottom: 3759,
    };
    let touch = Omap1Point::Touch {
        cs: Fact::c(cs, PART),
        irq_mpuio: Fact::c(4, PART),
        film: Fact::c(film, PART),
        pace: Fact::Unknown(UNREAD),
    };
    let view = LcdView {
        org_row: 0,
        org_col: 0,
        rows: 320,
        cols: 640,
    };
    let scanned = Omap1Point::Lcd {
        view: Fact::c(view, PART),
        cs: Fact::c(3, PART),
        reset_gpio: Fact::c(13, PART),
    };
    let part = |fit, point| -> &'static Part {
        Box::leak(Box::new(Part {
            refdes: Fact::c("D8", PART),
            fit: Fitment::One(fit),
            attach: Box::leak(Box::new([Attach::Omap1(point)])),
            ev: Ev::c(PART),
        }))
    };
    let mut parts = vec![&SDRAM, part(PartRef::TouchController(&omap1::TSC2046_4346197), touch)];
    if display {
        parts.push(part(PartRef::Panel(&omap1::LCD_4850371), scanned));
    }
    let node: &'static Node = Box::leak(Box::new(Node {
        parts: parts.leak(),
        ..APE
    }));
    built(board_of(node), start, LaidMedia::default())
}

/// [`APE`] with one part more, `fit` at `point`.
fn ape_with(fit: PartRef, point: Omap1Point) -> &'static Node {
    let part: &'static Part = Box::leak(Box::new(Part {
        refdes: Fact::c("D7", "ngfxe:a test's part"),
        fit: Fitment::One(fit),
        attach: Box::leak(Box::new([Attach::Omap1(point)])),
        ev: Ev::c("ngfxe:a test's part"),
    }));
    Box::leak(Box::new(Node {
        parts: Box::leak(Box::new([&SDRAM, part])),
        ..APE
    }))
}

/// [`BOARD`] with `node` alone.
fn board_of(node: &'static Node) -> &'static Board {
    Box::leak(Box::new(Board {
        nodes: Box::leak(Box::new([node])),
        step_node: node,
        ui_node: node,
        ..BOARD
    }))
}

/// The same node on a board of two, on the links the 9500 wires, its reset the other node's where `purx` says so.
pub(crate) fn joined_node_of(start: Start, purx: bool) -> Omap1Node {
    built(joined_board_of(&APE, purx), start, LaidMedia::default()).unwrap()
}

/// The node of [`joined_node_of`] by itself (`Omap1Options::alone`), its reset the other node's on the board.
pub(crate) fn alone_node_of(start: Start) -> Omap1Node {
    let knobs = Omap1Options {
        start: Some(start),
        alone: true,
        ..Omap1Options::default()
    };
    built_with(joined_board_of(&APE, true), &knobs, LaidMedia::default()).unwrap()
}

/// A node with the 9500's DiskOnChip, `media` laid, that starts with what lies there; its reset is the other node's.
pub(crate) fn chip_node(media: LaidMedia) -> Omap1Node {
    built(joined_board_of(&APE_DOC, true), None, media).unwrap()
}

/// [`BOARD`] with `ape` beside another node, on the links the 9500 wires.
fn joined_board_of(ape: &'static Node, purx: bool) -> &'static Board {
    let far: &'static Node = Box::leak(Box::new(Node { id: "far", ..APE }));
    let link = |kind, a: (&'static Node, &'static str), b: (&'static Node, &'static str)| Link {
        kind,
        a: Endpoint::Node(a.0, a.1),
        b: Endpoint::Node(b.0, b.1),
        ev: Ev::s("a test's link"),
    };
    let baud = Fact::s(1_000_000, "a test's rate");
    let mut links = vec![
        link(LinkKind::Xbus { baud, start_ms: None }, (far, "UART"), (ape, "UART2")),
        link(LinkKind::Rts, (far, "RTS"), (ape, "UART2.CTS")),
        link(LinkKind::Rts, (ape, "UART2.RTS"), (far, "CTS")),
        link(LinkKind::Wake, (far, "OUT"), (ape, "MPUIO3")),
        link(LinkKind::Wake, (ape, "GPIO8"), (far, "IN")),
        link(LinkKind::Xabus, (far, "SERIAL"), (ape, "MCSI_2")),
    ];
    if purx {
        let ns = Fact::s(130_000_000, "a test's delay");
        links.push(link(LinkKind::NetDelay { ns }, (far, "PURX"), (ape, "PURX")));
    }
    Box::leak(Box::new(Board {
        nodes: Box::leak(Box::new([far, ape])),
        links: Box::leak(links.into_boxed_slice()),
        ..BOARD
    }))
}

/// The node of [`amplified_node_of`] on a board of two, the other node's two outputs on the codec's line inputs; without
/// the codec where `codec` says so.
pub(crate) fn lined_node_of(start: Start, codec: bool) -> Result<Omap1Node, NodeRefusal> {
    let ape = if codec { &APE_AMPLIFIED } else { &APE };
    let board = joined_board_of(ape, false);
    let line = |out, into| Link {
        kind: LinkKind::Net(NetRole::Signal),
        a: Endpoint::Node(board.nodes[0], out),
        b: Endpoint::Node(ape, into),
        ev: Ev::s("a test's link"),
    };
    let mut links = board.links.to_vec();
    links.extend([line("LEFT", "LLINEIN"), line("RIGHT", "RLINEIN")]);
    let board = Box::leak(Box::new(Board {
        links: Box::leak(links.into_boxed_slice()),
        ..*board
    }));
    built(board, start, LaidMedia::default())
}

fn built(board: &'static Board, start: impl Into<Option<Start>>, media: LaidMedia) -> Result<Omap1Node, NodeRefusal> {
    let knobs = Omap1Options {
        start: start.into(),
        ..Omap1Options::default()
    };
    built_with(board, &knobs, media)
}

fn built_with(board: &'static Board, knobs: &Omap1Options, media: LaidMedia) -> Result<Omap1Node, NodeRefusal> {
    built_on(board, knobs, media, &Accel::default())
}

fn built_on(
    board: &'static Board,
    knobs: &Omap1Options,
    media: LaidMedia,
    accel: &Accel,
) -> Result<Omap1Node, NodeRefusal> {
    Omap1Builder::build(
        &ResolvedNode::of(board, NODE).unwrap(),
        &NodeBuildOptions::default(),
        knobs,
        media,
        accel,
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
