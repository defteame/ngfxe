// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth chip on the accessory interface's third port and on GenIO lines (`ngfxe_node_wd2::bluetooth::uart`):
//! the port both ways a byte an access, its interrupts; the chip's CTS and wake-up line raising GenIO lines 1 and 4
//! where routed; its start driven through the port as the 7610's software drives it; the air's port; a state saved
//! while a packet is half out; a headset's voice between the DSP's port and the machine's sound, for this chip and for
//! the module on the CBUS.

mod support;

use core::slice;

use ngfxe_bluetooth::air::{Body, Frame};
use ngfxe_cpu_c55x::C55xBus;
use ngfxe_desc::soc::tiku::PinUse;
use ngfxe_desc::soc::wd2::{Wd2Pin, Wd2Point};
use ngfxe_desc::{Attach, BluetoothPart, Fact, ModelKey, Part, PartRef};
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::build::Accel;
use ngfxe_emu_core::{AccessCtx, Origin, PhoneIo, StepNode, Time};
use ngfxe_ip_lead3::pcm;
use ngfxe_ip_upp::uif::cbus;
use ngfxe_ip_upp::{accif, ctsi, pup};
use ngfxe_node_wd2::levers::TWO_CORES;
use ngfxe_node_wd2::{BT_PORT, Wd2Node};
use ngfxe_part_audio::HEADSET_NOISE;
use ngfxe_part_wireless::bluecore2::{ANSWER_US, BOOT_US, READY_US};
use ngfxe_part_wireless::lrb5;
use ngfxe_parts::wireless;
use support::asm::Asm;
use support::board::{HERE, part};
use support::mcu::{Program, restore, state};
use support::two::{self, run};

/// UIF's base, PUP's and ACCIF's (`ngfxe_node_wd2::map`'s rows).
const UIF: u32 = 0x0C15_0400;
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
fn start(n: &mut Wd2Node) {
    set_up(n);
    release(n);
    assert_eq!(Driver::ask(n, &LINK, 3 * MS).len(), LINK.len());
    let ready = (BOOT_US + READY_US) * MS / 1_000 + 2 * MS;
    let got = Driver::ask(n, &SLEEP, ready);
    assert_eq!(got, [&[0x07, 0x02, 0xCC, 0x00][..], &READY].concat());
    assert_eq!(
        Driver::ask(n, &ADDRESS_KEY, 5 * MS).len(),
        28,
        "the key's GETRESP, more than the ring holds"
    );
    assert_eq!(Driver::ask(n, &WARM_RESET, ready), READY);
}

/// A node with the chip started.
fn started() -> Wd2Node {
    let mut n = node();
    start(&mut n);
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

/// The reset's release: CTS falls and the chip's wake-up line rises 5 ms later, raising lines 1 and 4. The link's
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
/// the inquiry goes out of it, the page reaches the phone as a Connection Request once its RTS (GenIO 21) is low. One
/// frame waits at a time, taken by the time the port has answered.
#[test]
fn the_air_s_frames_go_both_ways_over_the_port() {
    let mut n = started();
    assert_eq!((n.port_live(0), n.port_live(1)), (true, false), "not on the air yet");
    // both scans on
    let done = Driver::ask(&mut n, &[0x01, 0x1A, 0x0C, 0x01, 0x03], 2 * MS);
    assert_eq!(done, [4, 0x0E, 4, 1, 0x1A, 0x0C, 0, 0]);
    assert!(n.port_live(1));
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
    w16(&mut n, PUP + pup::PSR2, 1 << 5);
    assert_eq!(n.port_send(1, &page), page.len());
    on(&mut n, 5 * MS);
    assert!(!took(&mut n, RX), "RTS is high");
    w16(&mut n, PUP + pup::PCR2, 1 << 5);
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

/// A headset, the other device.
const HEADSET: [u8; 6] = [9; 6];

/// `body` from the headset to the phone at `to`, over the air's port.
fn air(n: &mut Wd2Node, to: [u8; 6], body: Body<'_>) {
    let f = Frame {
        to,
        from: HEADSET,
        body,
    }
    .write();
    assert_eq!(n.port_send(1, &f), f.len());
    on(n, 5 * MS);
}

/// The headset's page.
const PAGE: Body<'_> = Body::Page {
    class: [0x04, 0x04, 0x20],
    version: [1, 0, 0, 0, 0],
    features: [0xFF; 8],
};
/// Write Scan Enable, both on, and Accept Connection Request for the headset, as a slave.
const SCANS: [u8; 5] = [0x01, 0x1A, 0x0C, 0x01, 0x03];
const ACCEPT: [u8; 11] = [0x01, 0x09, 0x04, 0x07, 9, 9, 9, 9, 9, 9, 1];

/// The DSP's word at its port `at`: `v` written where given, else read.
fn dsp(n: &mut Wd2Node, at: u32, v: Option<u16>) -> u16 {
    const HANDLER: Origin = Origin {
        pc: 0x01_9EAC,
        lr: 0,
        mode: 0,
    };
    let f = n.fab_mut();
    f.running = true;
    let got = match v {
        Some(v) => C55xBus::io_write(f, at as u16, v, HANDLER).map(|()| v),
        None => C55xBus::io_read(f, at as u16, HANDLER),
    };
    f.running = false;
    got.unwrap()
}

/// What the DSP reads at port `from` with the machine's microphone at `0x1220`, `0x4000` said at port `to` meanwhile;
/// then whether the machine's loudspeaker had it. The headset's own noise ([`HEADSET_NOISE`]) moves a sample's six lowest
/// bits there.
fn talks(n: &mut Wd2Node, from: u32, to: u32, says: u16) -> (u16, bool) {
    const { assert!(HEADSET_NOISE < 0x20) }
    assert!(n.mic_push(0, &[0x1220; 960], 0));
    let mut heard = false;
    for _ in 0..40 {
        dsp(n, to, Some(says));
        on(n, MS);
        n.render_sound(0, &mut |b| heard |= b.contains(&0x4000));
    }
    (dsp(n, from, None), heard)
}

/// The frames of the DSP's own serial port are the voice of a headset while the chip has a voice link: the machine's
/// microphone in, what the DSP says out to the machine's loudspeaker. Without one both ways are silent.
#[test]
fn a_headset_s_voice_on_the_dsp_s_serial_port() {
    let mut n = started();
    let _ = Driver::ask(&mut n, &SCANS, 2 * MS);
    for v in [0x0029, 0x00E9, 0x00E8] {
        dsp(&mut n, pcm::PORT + 2, Some(v));
    }
    assert!(n.set_mic_live(0, true));
    let talk = |n: &mut Wd2Node| {
        (
            talks(n, pcm::PORT, pcm::PORT + 1, 0x4000),
            n.microphone(0).unwrap().listening,
        )
    };
    assert_eq!(talk(&mut n), ((0, false), false));
    air(&mut n, ADDRESS, PAGE);
    let _ = Driver::ask(&mut n, &ACCEPT, 5 * MS);
    assert_eq!(talk(&mut n), ((0, false), false), "a link for data alone");
    air(&mut n, ADDRESS, Body::Voice);
    let _ = Driver::ask(&mut n, &ACCEPT, 5 * MS);
    let ((word, heard), listening) = talk(&mut n);
    assert_eq!((word & !0x3F, heard, listening), (0x1200, true, true));
    air(&mut n, ADDRESS, Body::VoiceEnd(0x13));
    on(&mut n, 100 * MS);
    n.render_sound(0, &mut |_| {});
    assert_eq!(talk(&mut n), ((0, false), false));
}

/// The CBUS master's transfer with the module's register `r`, as `cbus.dll` makes one: `v` written where given, else
/// read.
fn cbus16(n: &mut Wd2Node, r: u8, v: Option<u16>) -> u16 {
    let at = 5 << cbus::AR_DEV_SHIFT | u16::from(r);
    match v {
        Some(v) => {
            w16(n, UIF + cbus::CBDLR, cbus::DLR_WRITE | 15);
            w16(n, UIF + cbus::CBAR, at);
            w16(n, UIF + cbus::CBLDR, v);
        }
        None => {
            w16(n, UIF + cbus::CBDLR, 15);
            w16(n, UIF + cbus::CBAR, at | cbus::AR_START_READ);
        }
    }
    while r16(n, UIF + cbus::CBAR) & cbus::AR_READY == 0 {
        on(n, 100);
    }
    r16(n, UIF + cbus::CBLDR)
}

/// The packet `p` to the module, in the driver's three steps; what it has for the phone is read and left.
fn tell(n: &mut Wd2Node, p: &[u8]) {
    let mut p = p.to_vec();
    p.insert(1, 0);
    let len = p.len() as u16;
    cbus16(n, lrb5::reg::TRANSMIT, Some(lrb5::ASK | len));
    on(n, 2 * MS);
    for pair in p.chunks(2) {
        let low = pair.get(1).copied().unwrap_or(0);
        cbus16(n, lrb5::reg::DATA, Some(u16::from_be_bytes([pair[0], low])));
    }
    cbus16(n, lrb5::reg::TRANSMIT, Some(lrb5::ASK | lrb5::SENT | len));
    for _ in 0..10 {
        on(n, 2 * MS);
        cbus16(n, lrb5::reg::STATUS, None);
        for _ in 0..cbus16(n, lrb5::reg::RECEIVE_COUNT, None).div_ceil(2) {
            cbus16(n, lrb5::reg::DATA, None);
        }
    }
}

/// The module started as the driver starts it.
fn start_on_the_cbus(n: &mut Wd2Node) {
    on(n, 100);
    for v in [0, lrb5::COMMAND_RESET] {
        cbus16(n, lrb5::reg::STATUS, Some(v));
    }
    on(n, lrb5::BOOT_US * MS / 1_000 + MS);
    cbus16(n, lrb5::reg::BUFFER, Some(lrb5::ASK));
    on(n, 2 * MS);
}

/// The DSP's ports of the third port's two words.
const LRXR: u32 = 0x8280 + accif::LRXR / 2;
const LTXR: u32 = 0x8280 + accif::LTXR / 2;

/// The words of the accessory interface's third port are the voice of the 6600's headset: the module sends one every
/// 125 µs while its voice link is up, the high byte last, and the DSP's answers sound on the machine.
#[test]
fn a_headset_s_voice_on_the_accessory_interface_s_port() {
    let mut n = with(&ON_THE_CBUS);
    start_on_the_cbus(&mut n);
    tell(&mut n, &SCANS);
    assert!(n.set_mic_live(0, true));
    let _ = took(&mut n, RX);
    let talk = |n: &mut Wd2Node| {
        let t = talks(n, LRXR, LTXR, 0x0040);
        (t, n.microphone(0).unwrap().listening, took(n, RX))
    };
    assert_eq!(talk(&mut n), ((0, false), false, false));
    air(&mut n, lrb5::ADDRESS, PAGE);
    tell(&mut n, &ACCEPT);
    assert_eq!(talk(&mut n), ((0, false), false, false), "a link for data alone");
    air(&mut n, lrb5::ADDRESS, Body::Voice);
    tell(&mut n, &ACCEPT);
    let ((word, heard), listening, asked) = talk(&mut n);
    assert_eq!((word & !0x3F00, heard, listening, asked), (0x0012, true, true, true));
    air(&mut n, lrb5::ADDRESS, Body::VoiceEnd(0x13));
    on(&mut n, 100 * MS);
    n.render_sound(0, &mut |_| {});
    let _ = took(&mut n, RX);
    let ((last, heard), listening, asked) = talk(&mut n);
    assert_eq!((heard, listening, asked), (false, false, false));
    assert_eq!(last & !0x3F00, 0x0012, "the last word stands");
}

/// A machine's sections by name ([`two::state`]).
type Sections = Vec<(String, Vec<u8>)>;

/// A phone's Bluetooth side in a call: its part, how its software starts it and tells it a packet, its address, and the
/// DSP's interrupt with the ports that start the voice, take a word, give one and acknowledge. The serial port asks for
/// nothing: its words are moved at the codec interface's frames, whose clock the DSP holds on.
struct Side {
    part: &'static [&'static Part],
    start: fn(&mut Wd2Node),
    tell: fn(&mut Wd2Node, &[u8]),
    address: [u8; 6],
    vector: u32,
    ports: &'static [(u32, u32)],
    words: (u32, u32),
    acknowledge: (u32, u32),
}

const SERIAL: Side = Side {
    part: &[&BLUETOOTH],
    start,
    tell: |n, p| {
        let _ = Driver::ask(n, p, 5 * MS);
    },
    address: ADDRESS,
    vector: 4,
    ports: &[
        (0x8000 + ctsi::dsp::DSPCCSR2 / 2, 0xC000),
        (pcm::PORT + 2, 0x0029),
        (pcm::PORT + 2, 0x00E9),
        (pcm::PORT + 2, 0x00E8),
        (pcm::PORT + 1, 0),
        (two::CTSI_DSPIMCR5, two::AUDIO),
        (two::UIFCRCR, 0x3C00),
    ],
    words: (pcm::PORT, pcm::PORT + 1),
    acknowledge: (two::CTSI_IIDR5, two::AUDIO),
};
const ACCESSORY: Side = Side {
    part: &[&ON_THE_CBUS],
    start: start_on_the_cbus,
    tell,
    address: lrb5::ADDRESS,
    vector: 11,
    ports: &[
        (0x8000 + ctsi::dsp::dsp_imcr(1) / 2, 1 << 9),
        (0x8280 + accif::LBRSR / 2, 7),
        (0x8280 + accif::LSCR / 2, 3),
    ],
    words: (LRXR, LTXR),
    acknowledge: (0x8000 + ctsi::iidr_off(1) / 2, 1 << 9),
};

impl Side {
    /// The DSP's program: at each word that comes it gives back that word, and works on a little.
    fn echo(&self) -> Vec<u8> {
        let mut a = Vec::new();
        two::put(&mut a, 0x18, 0x1000); // SP
        two::put(&mut a, 0x4C, 0x1100); // SSP
        two::put(&mut a, 0x00, 1 << self.vector); // IER0
        two::put(&mut a, 0x3B, 1_500); // CSR
        for &(port, v) in self.ports {
            two::port16(&mut a, port, v);
        }
        two::idle(&mut a);
        let top = two::CODE + a.len() as u32;
        two::put(&mut a, 0x01, 1 << self.vector); // IFR0
        two::port16(&mut a, self.acknowledge.0, self.acknowledge.1);
        two::from_port(&mut a, self.words.0, two::FRAMES);
        two::to_port(&mut a, two::FRAMES, self.words.1);
        two::ins(&mut a, "0100100E xxxxx000", &[], None); // RPT CSR
        two::ins(&mut a, "0010000E", &[], None);
        two::ins(&mut a, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None); // IDLE
        a.extend_from_slice(&two::far(top));
        a
    }

    /// The node with that program, its MCU at rest once it has released the DSP, and the switches `way`.
    fn node(&self, way: &[&str]) -> Wd2Node {
        let mut m = Asm::default();
        two::release(&mut m);
        let mut p = Program::new(m.label("rest").b(0xEA, "rest").done());
        p.dsp = self.echo();
        p.more.extend(self.part);
        p.accel = Accel::default().with_core(Some(two::core()));
        // no converter powered, nor a clock given to the codec interface by the MCU: a call answered before it rang aloud
        let mut n = p.build();
        for &name in way {
            let set = match name {
                two::LINE => n.lend_line(two::line(self.part)),
                _ => n.set_speed(name, true),
            };
            assert!(set, "{name}");
        }
        n
    }

    /// A call by a headset that comes and goes while someone talks: the sections at its height and after it, and the
    /// machine's sound.
    fn call(&self, n: &mut Wd2Node) -> ([Sections; 2], Vec<i16>) {
        let mut said = 0i16;
        let mut sound = Vec::new();
        let mut talk = |n: &mut Wd2Node| {
            let words: Vec<i16> = (said..said + 160).map(|k| 4_000 + 100 * (k % 251)).collect();
            said += 160;
            assert!(n.mic_push(0, &words, 320));
            on(n, 20 * MS);
            n.render_sound(0, &mut |b| sound.extend_from_slice(b));
        };
        assert!(n.set_mic_live(0, true));
        air(n, self.address, PAGE);
        (self.tell)(n, &ACCEPT);
        talk(n);
        air(n, self.address, Body::Voice);
        (self.tell)(n, &ACCEPT);
        talk(n);
        let height = two::state(n);
        talk(n);
        air(n, self.address, Body::VoiceEnd(0x13));
        talk(n);
        ([height, two::state(n)], sound)
    }

    /// With the DSP on a core of its own, each of the `ways`, the voice's port goes along: the call is the same to the
    /// last bit and sample, and the DSP never comes home for a word of it. Every call begins at the state one start left.
    fn goes_along(&self, ways: &[&[&str]]) {
        let mut n = self.node(&[]);
        (self.start)(&mut n);
        (self.tell)(&mut n, &SCANS);
        let (from, started) = (n.clock().steps, two::state(&mut n));
        let call = |way: &[&str]| {
            let mut n = self.node(way);
            restore(&mut n, &started);
            (self.call(&mut n), n)
        };
        let (want, _) = call(&[]);
        assert!(want.1.iter().any(|&s| s > 4_000), "the echo is heard");
        for way in ways {
            let (got, n) = call(&[&[TWO_CORES, "two-cores.idle"], *way].concat());
            let s = n.two_cores_stats();
            for (want, got) in want.0.iter().zip(&got.0) {
                for (w, g) in want.iter().zip(got) {
                    assert!(w == g, "section {} differs, {way:?}", w.0);
                }
            }
            assert!(want.1 == got.1, "the sound differs, {way:?}");
            assert_eq!((s.late, s.homes[3]), (0, 0), "{way:?}: {s:?}");
            assert!(s.steps_out * 2 > n.clock().steps - from, "{way:?}: {s:?}");
        }
    }
}

/// The DSP as far ahead as the apps let it: by turns, on a thread of its own, and there with memory of its own.
const FAR: &[&[&str]] = &[
    &["two-cores.turns"],
    &["two-cores.stay"],
    &[two::LINE, "two-cores.stay"],
];
/// Close ahead, and set back now and then.
const NEAR: &[&[&str]] = &[&[
    "two-cores.turns",
    "two-cores.lead.3000",
    "two-cores.every.500",
    "two-cores.back.31",
]];

#[test]
fn the_serial_port_s_voice_with_the_dsp_far_ahead() {
    SERIAL.goes_along(FAR);
}

#[test]
fn the_serial_port_s_voice_with_the_dsp_close_ahead() {
    SERIAL.goes_along(NEAR);
}

#[test]
fn the_accessory_interface_s_voice_with_the_dsp_far_ahead() {
    ACCESSORY.goes_along(FAR);
}

#[test]
fn the_accessory_interface_s_voice_with_the_dsp_close_ahead() {
    ACCESSORY.goes_along(NEAR);
}
