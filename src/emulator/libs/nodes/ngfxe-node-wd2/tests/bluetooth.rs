// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth chip on the accessory interface's third port and on GenIO lines (`ngfxe_node_wd2::bluetooth::uart`):
//! the port both ways a byte an access, its interrupts; the chip's CTS and wake-up line raising GenIO lines 1 and 4
//! where routed; its start driven through the port as the 7610's software drives it; the air's port; a state saved
//! while a packet is half out.

mod support;

use core::slice;

use ngfxe_bluetooth::air::{Body, Frame};
use ngfxe_desc::soc::tiku::PinUse;
use ngfxe_desc::soc::wd2::{Wd2Pin, Wd2Point};
use ngfxe_desc::{Attach, BluetoothPart, Fact, ModelKey, Part, PartRef};
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::{AccessCtx, PhoneIo, StepNode, Time};
use ngfxe_ip_upp::{accif, pup};
use ngfxe_node_wd2::{BT_PORT, Wd2Node};
use ngfxe_part_wireless::bluecore2::{ANSWER_US, BOOT_US, READY_US};
use ngfxe_parts::wireless;
use support::board::{HERE, part};
use support::mcu::{Program, restore, run, state};

/// PUP's base and ACCIF's (`ngfxe_node_wd2::map`'s rows).
const PUP: u32 = 0x0C15_0200;
const ACCIF: u32 = 0x0C15_0500;
/// A millisecond in steps.
const MS: u64 = 26_000;

/// The CTSI's sources: the port's transmit and receive interrupts (group 1 bits 10 and 9), GenIO lines 1 and 4 (group 3
/// bits 1 and 4).
const TX: (usize, u16, u32) = (1, 1 << 10, 0x0D);
const RX: (usize, u16, u32) = (1, 1 << 9, 0x0E);
const LINE1: (usize, u16, u32) = (3, 1 << 1, 0x417);
const LINE4: (usize, u16, u32) = (3, 1 << 4, 0x414);

static CHIP: BluetoothPart = BluetoothPart {
    model: Fact::c(ModelKey("bluecore2"), HERE),
    ..wireless::TJA4_4376355
};

/// The chip on the 7610's pins.
static BLUETOOTH: Part = part(
    "D190",
    PartRef::Bluetooth(&CHIP),
    &[Attach::Wd2(Wd2Point::Pins {
        carries: PinUse::Bluetooth,
        pins: Fact::c(
            &[
                Wd2Pin::genio(22),
                Wd2Pin::genio(25),
                Wd2Pin::genio(1),
                Wd2Pin::genio(10),
                Wd2Pin::genio(20),
                Wd2Pin::genio(19),
                Wd2Pin::genio(21),
            ],
            HERE,
        ),
    })],
);

/// The 6600's module, on the CBUS and the pin of its interrupt.
static ON_THE_CBUS: Part = part(
    "N430",
    PartRef::Bluetooth(&wireless::LRB5_0700101),
    &[Attach::Wd2(Wd2Point::CbusBluetooth {
        device: Fact::c(5, HERE),
        interrupt: Fact::c(Wd2Pin::genio(22), HERE),
    })],
);

/// A node with `part`, on a program that branches to itself.
fn with(part: &'static Part) -> Wd2Node {
    let mut p = Program::new(vec![0xEAFF_FFFE]);
    p.more.push(part);
    p.build()
}

/// A node with the chip.
fn node() -> Wd2Node {
    with(&BLUETOOTH)
}

/// `steps` more.
fn on(n: &mut Wd2Node, steps: u64) {
    let until = n.clock().steps + steps;
    run(n, until);
}

/// The MCU's half-word at `a`: written with `v` first where given, else read.
fn mcu16(n: &mut Wd2Node, a: u32, v: Option<u16>) -> u16 {
    let f = n.fab_mut();
    let mut bus = Bus {
        views: slice::from_mut(&mut f.view),
        view: 0,
        stores: &mut f.mem.stores,
        devs: &mut *f.d,
        ctx: &mut f.cx,
        obs: &mut f.obs,
    };
    let ac = AccessCtx::harness(Time::ZERO);
    match v {
        Some(v) => {
            bus.write16(&ac, a, v);
            0
        }
        None => bus.read16(&ac, a),
    }
}

fn w16(n: &mut Wd2Node, a: u32, v: u16) {
    let _ = mcu16(n, a, Some(v));
}

fn r16(n: &mut Wd2Node, a: u32) -> u16 {
    mcu16(n, a, None)
}

/// Whether the CTSI source `s` is pending; then lowers it.
fn took(n: &mut Wd2Node, s: (usize, u16, u32)) -> bool {
    let c = &mut n.fab_mut().d.ctsi;
    let up = c.pending_of(s.0) & s.1 != 0;
    c.lower_source(s.2);
    up
}

/// GenIO `pin`'s level.
fn level(n: &Wd2Node, pin: u32) -> bool {
    n.fab().d.pup.level(pin)
}

/// The driver's set-up of the port and the lines \[C:fw: `BC02_UART1.pdd`\]: a byte an access, the receive interrupt at
/// a pair, 115,200 baud, line 1 routed to GenIO 10 and line 4 to GenIO 22 on either edge.
fn set_up(n: &mut Wd2Node) {
    on(n, 100);
    w16(n, ACCIF + accif::LSSR, 3);
    w16(n, ACCIF + accif::LRBRXICWR, 1);
    w16(n, ACCIF + accif::LRBTXICWR, 15);
    w16(n, ACCIF + accif::LBRSR, 0x14);
    w16(n, PUP + pup::PISR1, 0x60);
    w16(n, PUP + pup::PISR2, 6);
    w16(n, PUP + pup::ESR, 0x20);
    on(n, 100);
    for s in [TX, RX, LINE1, LINE4] {
        let _ = took(n, s);
    }
}

/// The reset released with the host's wake-up line high, and the chip booted.
fn release(n: &mut Wd2Node) {
    w16(n, PUP + pup::PSR2, 1 << 9);
    w16(n, PUP + pup::PSR1, 1 << 1);
    on(n, BOOT_US * MS / 1_000 + 200);
}

/// The driver's handler for the port's two interrupts and what it has to send: once nothing waits as many bytes as
/// there are to the next transmit interrupt, sixteen more at each; the received bytes, their count rounded to even.
struct Driver {
    out: Vec<u8>,
    got: Vec<u8>,
}

impl Driver {
    /// The packet `p` out, then `steps` run; what came back meanwhile.
    fn ask(n: &mut Wd2Node, p: &[u8], steps: u64) -> Vec<u8> {
        let mut d = Driver {
            out: p.iter().rev().copied().collect(),
            got: Vec::new(),
        };
        assert_ne!(r16(n, ACCIF + accif::LSSR) & 0x80, 0, "nothing waits");
        // the driver counts them itself; each sixteenth byte is the ring's last place
        let left = 16 - (r16(n, ACCIF + accif::LRBTXCR) >> 4 & 0xF);
        d.fill(n, left);
        let end = n.clock().steps + p.len() as u64 * 2_500 + steps;
        while n.clock().steps < end {
            on(n, 1_000);
            if took(n, TX) {
                d.fill(n, 16);
            }
            if took(n, RX) {
                d.empty(n);
            }
        }
        assert!(d.out.is_empty(), "a transmit interrupt missing");
        d.got
    }

    fn fill(&mut self, n: &mut Wd2Node, bytes: u16) {
        for _ in 0..bytes {
            let Some(b) = self.out.pop() else { return };
            w16(n, ACCIF + accif::LRBTXR, u16::from(b) << 8);
        }
    }

    fn empty(&mut self, n: &mut Wd2Node) {
        let p = r16(n, ACCIF + accif::LRBRXCR);
        let k = ((p >> 4 & 0xE).wrapping_sub(p & 0xE)) & 0xF;
        for _ in 0..k {
            self.got.push((r16(n, ACCIF + accif::LRBRXR) >> 8) as u8);
        }
    }
}

/// The driver's packets \[C:fw: 7.0642.0's\]: its link's configuration, its sleep, a persistent key (the address, made
/// up here) and the warm reset.
const LINK: [u8; 12] = [0x06, 0x0A, 0x00, 0x45, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65, 0xFF, 0xFF];
const SLEEP: [u8; 4] = [0x07, 0x02, 0x55, 0x00];
const ADDRESS_KEY: [u8; 29] = [
    0x01, 0x00, 0xFC, 0x19, 0xC2, 0x02, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x03, 0x70, 0x00, 0x00, 0x01, 0x00, 0x04, 0x00,
    0x08, 0x00, 0x11, 0x00, 0x33, 0x44, 0x55, 0x00, 0x77, 0x88,
];
/// That address.
const ADDRESS: [u8; 6] = [0x33, 0x44, 0x11, 0x55, 0x77, 0x88];
const WARM_RESET: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x02, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
/// The chip's ready event, padded.
const READY: [u8; 8] = [0x04, 0x0F, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00];

/// The whole start, to the ready event after the warm reset.
fn started() -> Wd2Node {
    let mut n = node();
    set_up(&mut n);
    release(&mut n);
    assert_eq!(Driver::ask(&mut n, &LINK, 3 * MS).len(), LINK.len());
    let ready = (BOOT_US + READY_US) * MS / 1_000 + 2 * MS;
    let got = Driver::ask(&mut n, &SLEEP, ready);
    assert_eq!(got, [&[0x07, 0x02, 0xCC, 0x00][..], &READY].concat());
    assert_eq!(
        Driver::ask(&mut n, &ADDRESS_KEY, 5 * MS).len(),
        28,
        "the key's GETRESP, more than the ring holds"
    );
    assert_eq!(Driver::ask(&mut n, &WARM_RESET, ready), READY);
    n
}

/// A board without a Bluetooth module has the FBUS cable's port alone; with the 7610's or the 6600's, the air's too.
#[test]
fn the_air_s_port_comes_with_the_module() {
    let names = |n: &Wd2Node| {
        let mut out = Vec::new();
        n.host_ports(&mut out);
        out.iter().map(|p| p.name).collect::<Vec<_>>()
    };
    let mut n = Program::new(vec![0xEAFF_FFFE]).build();
    assert_eq!(names(&n).len(), 1);
    assert_ne!(
        r16(&mut n, ACCIF + accif::LSSR) & 0x80,
        0,
        "nothing waits on an empty port"
    );
    for part in [&BLUETOOTH, &ON_THE_CBUS] {
        let mut n = with(part);
        assert_eq!(names(&n)[1..], [BT_PORT]);
        // a frame half in is taken, and waits for nothing
        assert_eq!((n.port_send(1, &[0; 3]), n.port_pending(1)), (3, 0));
    }
}

/// The reset's release: CTS falls and the chip's wake-up line rises 2 ms later, raising lines 1 and 4. The link's
/// configuration out through the transmit ring, whose interrupt comes at the sixteenth byte and so not yet, and back
/// through the receive ring, whose interrupt comes at a pair, its second byte's bit 5 set. The packet after it brings
/// the transmit interrupt.
#[test]
fn the_link_s_first_packet_both_ways_through_the_port() {
    let mut n = node();
    set_up(&mut n);
    assert!(
        level(&n, 10) && !level(&n, 22),
        "in reset: CTS high, its wake-up line low"
    );
    w16(&mut n, PUP + pup::PSR2, 1 << 9);
    w16(&mut n, PUP + pup::PSR1, 1 << 1);
    on(&mut n, BOOT_US * MS / 1_000 - 200);
    assert!(level(&n, 10));
    on(&mut n, 400);
    assert!(!level(&n, 10) && level(&n, 22), "booted");
    assert!(took(&mut n, LINE1) && took(&mut n, LINE4));

    let byte = n.fab().d.accif.l_byte_ticks();
    for b in LINK {
        w16(&mut n, ACCIF + accif::LRBTXR, u16::from(b) << 8);
    }
    assert_eq!(r16(&mut n, ACCIF + accif::LRBTXCR), 0xC0, "twelve bytes written");
    assert_eq!(r16(&mut n, ACCIF + accif::LSSR) & 0x80, 0, "they wait");
    on(&mut n, 12 * byte + 100);
    assert!(!took(&mut n, TX));
    assert_eq!(r16(&mut n, ACCIF + accif::LRBTXCR), 0xCC, "all out");
    assert_ne!(r16(&mut n, ACCIF + accif::LSSR) & 0x80, 0);
    on(&mut n, ANSWER_US * MS / 1_000 + byte);
    assert!(!took(&mut n, RX), "one byte in");
    on(&mut n, byte);
    assert!(took(&mut n, RX), "a pair");
    on(&mut n, 11 * byte);
    assert_eq!(r16(&mut n, ACCIF + accif::LRBRXCR), 0xC0, "twelve bytes in");
    let got = [(); 12].map(|()| (r16(&mut n, ACCIF + accif::LRBRXR) >> 8) as u8);
    let mut want = LINK;
    want[2] = 0x20;
    assert_eq!(got, want);
    assert_eq!(r16(&mut n, ACCIF + accif::LRBRXCR), 0xCC);
    for b in SLEEP {
        w16(&mut n, ACCIF + accif::LRBTXR, u16::from(b) << 8);
    }
    on(&mut n, 3 * byte + 100);
    assert!(!took(&mut n, TX));
    on(&mut n, byte);
    assert!(took(&mut n, TX), "the sixteenth byte out");
}

/// Started, the phone lets the chip be found, and a device's inquiry and page come over the air's port: the answer to
/// the inquiry goes out of it, the page reaches the phone as a Connection Request. One frame waits at a time, taken by
/// the time the port has answered.
#[test]
fn the_air_s_frames_go_both_ways_over_the_port() {
    let mut n = started();
    // both scans on
    let done = Driver::ask(&mut n, &[0x01, 0x1A, 0x0C, 0x01, 0x03], 2 * MS);
    assert_eq!(done, [4, 0x0E, 4, 1, 0x1A, 0x0C, 0, 0]);
    let from = [9; 6];
    let page = Frame {
        to: ADDRESS,
        from,
        body: Body::Page {
            class: [0x04, 0x01, 0x02],
            version: [1, 0, 0, 0, 0],
            features: [0; 8],
        },
    }
    .write();
    assert_eq!(n.port_send(1, &page), page.len());
    let mut d = Driver {
        out: Vec::new(),
        got: Vec::new(),
    };
    for _ in 0..20 {
        on(&mut n, MS / 4);
        if took(&mut n, RX) {
            d.empty(&mut n);
        }
    }
    assert_eq!(d.got, [4, 4, 10, 9, 9, 9, 9, 9, 9, 4, 1, 2, 1, 0]);
    assert_eq!(n.port_pending(1), 0);
}

/// A state saved with a packet half out goes on as the machine it was saved on.
#[test]
fn a_state_saved_with_a_packet_half_out() {
    let mut a = started();
    for b in [0x01, 0x09, 0x10, 0x00] {
        w16(&mut a, ACCIF + accif::LRBTXR, b << 8);
    }
    let byte = a.fab().d.accif.l_byte_ticks();
    on(&mut a, 2 * byte + 100);
    let saved = state(&mut a);
    let mut b = node();
    restore(&mut b, &saved);
    for _ in 0..8 {
        on(&mut a, MS);
        on(&mut b, MS);
        assert!(state(&mut a) == state(&mut b));
        assert_eq!(took(&mut a, RX), took(&mut b, RX));
    }
    let mut d = Driver {
        out: Vec::new(),
        got: Vec::new(),
    };
    d.empty(&mut b);
    assert_eq!(d.got[..7], [4, 0x0E, 10, 1, 0x09, 0x10, 0]);
    assert_eq!(d.got[7..13], ADDRESS);
}
