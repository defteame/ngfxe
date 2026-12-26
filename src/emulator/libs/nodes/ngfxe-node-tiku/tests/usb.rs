// SPDX-License-Identifier: MPL-2.0

//! USB on TIKU's node (`ngfxe_node_tiku::usb`): the cable as its key puts it in, its two interrupts, what the
//! controller is told of it; the pull-up on its GENIO pin; a PC's requests through the port; and the controller's DMA,
//! a channel of the SDMA's each way, started, ended and read back as 05.50's driver does it.

mod support;

use core::slice;

use ngfxe_desc::{Board, ResolvedNode};
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::{Applied, HostPort, Input, PhoneIo, PortKind};
use ngfxe_emu_core::{AccessCtx, AgentId, Node, StepNode, Time};
use ngfxe_ip_omap::w2fc;
use ngfxe_ip_tiku::funcif;
use ngfxe_ip_upp::pup;
use ngfxe_ip_wd2::brain::Row;
use ngfxe_ip_wd2::sdma::{START, reg};
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, USB_PORT, board_facts};
use ngfxe_products_tiku::products::rh12::{RH12_0660, RH12_0720};
use ngfxe_usb::cable::{Outcome, Pipe, Report, Request, length};

/// Master ticks a step.
const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// A millisecond in steps.
const MS: u64 = 26_000;
/// PUP's base on TIKU's die (`ngfxe_node_tiku::map`'s row).
const PUP: u32 = 0x0C34_8200;
/// The pull-up's GENIO pin.
const PULL_UP: u32 = 18;
/// The USB cable's key.
const CABLE: u16 = 28;
/// The IRQ controller's bits: the controller's own, a cable in, a cable out.
const USB: (usize, u32) = (0, 1 << 30);
const IN: (usize, u32) = (1, 1 << 31);
const OUT: (usize, u32) = (1, 1 << 30);
/// Memory a channel moves: a place in the SDRAM.
const BUFFER: u32 = 0x0A40_0000;
/// The endpoint both ways in these tests, its channel, and `EPn` for a bulk one of 64 bytes.
const ENDPOINT: u8 = 3;
const CHANNEL: usize = 1;
const BULK_64: u16 = 0xB000;

/// The 6230's node on `board`, on a die whose first instruction branches to itself.
fn node_of(board: &'static Board) -> TikuNode {
    let r = ResolvedNode::of(board, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    die[ENTRY as usize..][..4].copy_from_slice(&0xEAFF_FFFE_u32.to_le_bytes());
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap()
}

/// Runs `steps` more as the machine does.
fn run(n: &mut TikuNode, steps: u64) {
    let until = n.clock().steps + steps;
    let mut lines = Vec::new();
    while n.clock().steps < until {
        let p = n.run_plain(AgentId(0), until, &[]);
        assert!(p.halt.is_none());
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            n.device_phase(b);
        }
        assert_eq!(n.take_stop(), None);
        n.take_diags(&mut lines);
    }
}

/// `f` on the MCU's bus; the next device phase sees what it did, as after an instruction of the MCU's.
fn bus<R>(n: &mut TikuNode, f: impl FnOnce(&mut dyn FnMut(u32, u32, Option<u32>) -> u32) -> R) -> R {
    let fab = n.fab_mut();
    let mut bus = Bus {
        views: slice::from_mut(&mut fab.view),
        view: 0,
        stores: &mut fab.stores,
        devs: &mut *fab.d,
        ctx: &mut fab.cx,
        obs: &mut fab.obs,
    };
    let ac = AccessCtx::harness(Time::ZERO);
    let r = f(&mut |a, width, v| match (width, v) {
        (1, Some(v)) => {
            bus.write8(&ac, a, v as u8);
            0
        }
        (1, None) => u32::from(bus.read8(&ac, a)),
        (2, Some(v)) => {
            bus.write16(&ac, a, v as u16);
            0
        }
        (2, None) => u32::from(bus.read16(&ac, a)),
        (_, Some(v)) => {
            bus.write32(&ac, a, v);
            0
        }
        (_, None) => bus.read32(&ac, a),
    });
    n.end_quiet(false);
    r
}

/// The MCU writes the half-word `v` at `a`.
fn w16(n: &mut TikuNode, a: u32, v: u16) {
    let _ = bus(n, |io| io(a, 2, Some(u32::from(v))));
}

/// The MCU reads the half-word at `a`.
fn r16(n: &mut TikuNode, a: u32) -> u16 {
    bus(n, |io| io(a, 2, None)) as u16
}

/// Writes the controller's register `off`.
fn usb_w(n: &mut TikuNode, off: u32, v: u16) {
    w16(n, w2fc::BASE + off, v);
}

/// Reads it.
fn usb_r(n: &mut TikuNode, off: u32) -> u16 {
    r16(n, w2fc::BASE + off)
}

/// Whether the IRQ controller's line `l` is up.
fn up(n: &TikuNode, (bank, bit): (usize, u32)) -> bool {
    n.fab().d.icv.request[bank] & bit != 0
}

/// Moves the cable by its key.
fn cable(n: &mut TikuNode, plugged: bool) {
    assert!(matches!(
        n.input(&Input::Key {
            id: CABLE,
            down: plugged
        }),
        Applied::Done { .. }
    ));
}

/// The number of the port the PC is at.
fn port(n: &TikuNode) -> usize {
    let mut ports = Vec::new();
    n.host_ports(&mut ports);
    let is = |p: &HostPort| p.name == USB_PORT && p.kind == PortKind::Usb;
    ports.iter().position(is).expect("a USB port")
}

/// The PC sends `r`.
fn ask(n: &mut TikuNode, r: &Request<'_>) {
    let (head, data) = r.write();
    let at = port(n);
    for part in [&*head, data] {
        assert_eq!(n.port_send(at, part), part.len());
    }
    // the runner's inputs end the quiet window
    n.end_quiet(false);
}

/// What the port has said to the PC, each report as text and the data with it.
fn heard(n: &mut TikuNode) -> Vec<(String, Vec<u8>)> {
    let at = port(n);
    let mut b = vec![0; 1 << 16];
    let len = n.port_recv(at, &mut b);
    let mut b = &b[..len];
    let mut out = Vec::new();
    while !b.is_empty() {
        let (frame, rest) = b.split_at(length(b).expect("a frame"));
        out.push(match Report::read(frame).expect("a report") {
            Report::Port { connected } => (format!("port {connected}"), Vec::new()),
            Report::Reset => (String::from("reset"), Vec::new()),
            Report::Ended {
                endpoint,
                outcome,
                sent,
                data,
                ..
            } => {
                assert_eq!(outcome, Outcome::Done);
                (format!("endpoint {endpoint:02X} sent {sent}"), data.to_vec())
            }
        });
        b = rest;
    }
    out
}

/// A phone that connected as 05.50's driver does, reset, addressed and configured by the PC: [`ENDPOINT`] both ways on
/// [`CHANNEL`].
fn configured() -> TikuNode {
    let mut n = node_of(&RH12_0660);
    run(&mut n, 100);
    cable(&mut n, true);
    // the block is told of the cable
    w16(
        &mut n,
        funcif::BASE + funcif::FIFPSR8,
        funcif::USB_BY_SOFTWARE | funcif::USB_TOLD,
    );
    usb_w(&mut n, w2fc::EP0, 0x3001);
    let e = u32::from(ENDPOINT) * 4;
    usb_w(&mut n, w2fc::EP0 + e, BULK_64 | 0x09);
    usb_w(&mut n, w2fc::EP_TX + e, BULK_64 | 0x29);
    usb_w(&mut n, w2fc::SYSCON1, w2fc::system::LOCK | w2fc::system::PULL_UP);
    w16(&mut n, PUP + pup::PSR2, 1 << (PULL_UP - 16));
    ask(&mut n, &Request::Attach);
    run(&mut n, 110 * MS);
    assert_eq!(heard(&mut n), [(String::from("port true"), vec![])]);
    ask(&mut n, &Request::Reset);
    run(&mut n, 80 * MS);
    assert_eq!(heard(&mut n), [(String::from("reset"), vec![])]);
    let control = |setup| Request::Control {
        address: u8::from(setup != [0, 5, 1, 0, 0, 0, 0, 0]),
        packet: 64,
        setup,
        data: &[],
    };
    ask(&mut n, &control([0, 5, 1, 0, 0, 0, 0, 0]));
    run(&mut n, 5 * MS);
    let done = [(String::from("endpoint 00 sent 0"), vec![])];
    assert_eq!(heard(&mut n), done);
    ask(&mut n, &control([0, 9, 1, 0, 0, 0, 0, 0]));
    run(&mut n, MS);
    // the software takes the request, says so and sends the empty status
    usb_w(&mut n, w2fc::EP_NUM, w2fc::select::SETUP);
    let packet: [u8; 8] = core::array::from_fn(|_| bus(&mut n, |io| io(w2fc::BASE + w2fc::DATA, 1, None)) as u8);
    assert_eq!(packet, [0, 9, 1, 0, 0, 0, 0, 0]);
    usb_w(&mut n, w2fc::SYSCON2, w2fc::device::CONFIGURED);
    usb_w(&mut n, w2fc::EP_NUM, w2fc::select::TO_HOST);
    usb_w(&mut n, w2fc::CTRL, w2fc::order::ENABLE);
    run(&mut n, MS);
    assert_eq!(heard(&mut n), done);
    // what the software has seen
    while usb_r(&mut n, w2fc::IRQ_SRC) != 0 {
        usb_w(&mut n, w2fc::IRQ_SRC, w2fc::interrupt::STATE | w2fc::interrupt::EP0_TX);
    }
    n
}

/// Channel `ch` of the SDMA's set up and started as the driver does it, on `request`: `len` + 1 elements between
/// `memory`, `bits` wide, and the controller's port.
fn sdma(n: &mut TikuNode, ch: usize, request: u32, to_host: bool, memory: u32, bits: u32, len: u32) {
    let port = w2fc::BASE + w2fc::DATA_DMA;
    let d = &mut n.fab_mut().d;
    let drsr = &mut d.brain.out[Row::Drsr as usize];
    *drsr = *drsr & !(0xF << (4 * ch)) | request << (4 * ch);
    let (from, to) = if to_host {
        ((memory, bits / 8, bits), (port, 0, 8))
    } else {
        ((port, 0, 8), (memory, bits / 8, bits))
    };
    for (r, v) in [
        (reg::SRCP, from.0),
        (reg::SRCI, from.1),
        (reg::SRCS, from.2),
        (reg::DSTP, to.0),
        (reg::DSTI, to.1),
        (reg::DSTS, to.2),
        (reg::COUNT, len),
        (reg::GAUGE, 0),
    ] {
        d.sdma.set_word(ch, r, v);
    }
    let _ = bus(n, |io| {
        let at = ngfxe_ip_wd2::sdma::BASE + 0x40 * ch as u32 + reg::COMMAND;
        io(at, 4, Some(START))
    });
}

/// The bytes of memory at `at`.
fn memory(n: &mut TikuNode, at: u32, len: usize) -> Vec<u8> {
    bus(n, |io| (0..len as u32).map(|i| io(at + i, 1, None) as u8).collect())
}

/// Both boards' connectors have the port; the key moves the cable, its two interrupts follow, and the panel shows it.
#[test]
fn a_cable_has_an_interrupt_each_way() {
    for board in [&RH12_0660, &RH12_0720] {
        let mut n = node_of(board);
        run(&mut n, 100);
        assert_eq!(n.panel().usb, Some(false));
        assert!(!up(&n, IN) && up(&n, OUT));
        cable(&mut n, true);
        assert_eq!(n.panel().usb, Some(true));
        assert!(up(&n, IN) && !up(&n, OUT));
        // the block sees the voltage itself, or what the software tells it
        assert_eq!(usb_r(&mut n, w2fc::DEVSTAT), w2fc::state::ATTACHED);
        let psr8 = funcif::BASE + funcif::FIFPSR8;
        w16(&mut n, psr8, funcif::USB_BY_SOFTWARE);
        assert_eq!(usb_r(&mut n, w2fc::IRQ_SRC), w2fc::interrupt::STATE);
        assert_eq!(usb_r(&mut n, w2fc::DEVSTAT), 0);
        usb_w(&mut n, w2fc::IRQ_EN, w2fc::interrupt::STATE);
        assert!(up(&n, USB), "a level, up as the interrupt is enabled");
        usb_w(&mut n, w2fc::IRQ_SRC, w2fc::interrupt::STATE);
        assert!(!up(&n, USB));
        w16(&mut n, psr8, funcif::USB_BY_SOFTWARE | funcif::USB_TOLD);
        assert!(up(&n, USB));
        assert_eq!(usb_r(&mut n, w2fc::DEVSTAT), w2fc::state::ATTACHED);
        cable(&mut n, false);
        assert!(!up(&n, IN) && up(&n, OUT));
        assert_eq!(
            usb_r(&mut n, w2fc::DEVSTAT),
            w2fc::state::ATTACHED,
            "until the software says so"
        );
    }
}

/// The PC sees the phone once the software asks for the pull-up and its pin lets it through, and sees it go with the
/// power.
#[test]
fn the_pull_up_needs_its_pin() {
    let mut n = node_of(&RH12_0660);
    run(&mut n, 100);
    ask(&mut n, &Request::Attach);
    cable(&mut n, true);
    usb_w(&mut n, w2fc::SYSCON1, w2fc::system::PULL_UP);
    run(&mut n, 150 * MS);
    assert_eq!(heard(&mut n), [(String::from("port false"), vec![])]);
    w16(&mut n, PUP + pup::PSR2, 1 << (PULL_UP - 16));
    run(&mut n, 99 * MS);
    assert!(heard(&mut n).is_empty(), "the time a plug takes to sit");
    run(&mut n, 2 * MS);
    assert_eq!(heard(&mut n), [(String::from("port true"), vec![])]);
    let _ = n.power_off();
    assert_eq!(heard(&mut n), [(String::from("port false"), vec![])]);
}

/// A transfer from the PC, in memory from a halfword's and a word's elements: whole words are stored, the rest waits in
/// `BUFFER` by `GAUGE`, where the driver takes it, and `COUNT` says how many bytes came.
#[test]
fn dma_brings_a_transfer_from_the_host() {
    for bits in [8, 16, 32] {
        let mut n = configured();
        let data: Vec<u8> = (0..150u32).map(|i| (i * 7 + 1) as u8).collect();
        sdma(&mut n, 2, 0x0B + CHANNEL as u32, false, BUFFER, bits, 512);
        usb_w(&mut n, w2fc::DMA_IRQ_EN, 0x1 << (4 * CHANNEL));
        usb_w(&mut n, w2fc::RXDMA_CFG, u16::from(ENDPOINT) << (4 * CHANNEL));
        usb_w(&mut n, w2fc::EP_NUM, u16::from(ENDPOINT));
        usb_w(&mut n, w2fc::CTRL, w2fc::order::ENABLE);
        let pipe = Pipe {
            address: 1,
            endpoint: ENDPOINT,
            packet: 64,
            interval: 0,
        };
        ask(&mut n, &Request::Out { pipe, data: &data });
        run(&mut n, MS);
        assert_eq!(heard(&mut n), [(String::from("endpoint 03 sent 150"), vec![])]);
        assert!(up(&n, USB));
        assert_ne!(usb_r(&mut n, w2fc::IRQ_SRC) & w2fc::interrupt::RX_END, 0);
        assert_eq!(usb_r(&mut n, w2fc::DMAN_STAT) >> 8 & 0xF, u16::from(ENDPOINT));
        let s = &n.fab().d.sdma;
        assert_eq!(512 - s.word(2, reg::COUNT), 150);
        assert_ne!(s.word(2, reg::COMMAND) & START, 0, "it still waits");
        let whole = 150 / (bits as usize / 8) * (bits as usize / 8);
        let (buffer, gauge) = (s.word(2, reg::BUFFER), s.word(2, reg::GAUGE));
        assert_eq!(gauge as usize, 8 * (150 - whole));
        let mut got = memory(&mut n, BUFFER, whole);
        got.extend((buffer.to_be_bytes()[..150 - whole]).iter().rev());
        assert_eq!(got, data);
        usb_w(&mut n, w2fc::IRQ_SRC, w2fc::interrupt::RX_END);
        assert!(!up(&n, USB));
    }
}

/// One to the PC: the packets go as the PC asks for them, the last a short one.
#[test]
fn dma_takes_a_transfer_to_the_host() {
    for bits in [8, 16, 32] {
        let mut n = configured();
        let data: Vec<u8> = (0..150u32).map(|i| (i * 5 + 3) as u8).collect();
        bus(&mut n, |io| {
            for (a, b) in (BUFFER..).zip(&data) {
                let _ = io(a, 1, Some(u32::from(*b)));
            }
        });
        usb_w(&mut n, w2fc::DMA_IRQ_EN, 0x4 << (4 * CHANNEL));
        usb_w(&mut n, w2fc::TXDMA_CFG, u16::from(ENDPOINT) << (4 * CHANNEL));
        sdma(&mut n, 5, 0x08 + CHANNEL as u32, true, BUFFER, bits, 150);
        let start = w2fc::txdma::BYTES | w2fc::txdma::START | 150;
        usb_w(&mut n, w2fc::TXDMA0 + 4 * CHANNEL as u32, start);
        let pipe = Pipe {
            address: 1,
            endpoint: ENDPOINT | 0x80,
            packet: 64,
            interval: 0,
        };
        run(&mut n, MS);
        assert!(!up(&n, USB), "nothing went yet");
        ask(&mut n, &Request::In { pipe, most: 512 });
        run(&mut n, MS);
        assert_eq!(heard(&mut n), [(String::from("endpoint 83 sent 0"), data)]);
        assert!(up(&n, USB));
        assert_eq!(usb_r(&mut n, w2fc::IRQ_SRC), w2fc::interrupt::TX_DONE);
        assert_eq!(usb_r(&mut n, w2fc::DMAN_STAT) & 0xF, u16::from(ENDPOINT));
        usb_w(&mut n, w2fc::IRQ_SRC, w2fc::interrupt::TX_DONE);
        assert!(!up(&n, USB));
    }
}
