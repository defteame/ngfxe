// SPDX-License-Identifier: MPL-2.0

//! The self-test wiring and TESTIF. The boot goldens' power-up self-test is their system test; these pin the
//! mechanics: TESTIF's latches, a sensed line following a companion loop (enables, gate, idle level), an unwired input
//! pad floating, MBUS pin-direct mode, the report and the `upp.stwire` section's round trip.
//!
//! The wiring is the RH-20 board's, as test data; the board literal is the catalogue's (`ngfxe-products-upp`).

mod support;

use std::borrow::Cow;

use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ResetKind, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::pup;
use ngfxe_ip_upp::stwire::{self, PinWiring, PupPort, PwCond, PwLine, PwLoop, PwNet, StWire, UemPort};
use ngfxe_ip_upp::testif::{self, TestIf};
use support::bench;

const LINES: [PwLine; 13] = [
    PwLine {
        line: 0,
        genio: 0,
        upp_in: false,
        pin: "EARDATA",
    },
    PwLine {
        line: 1,
        genio: 1,
        upp_in: true,
        pin: "MICDATA",
    },
    PwLine {
        line: 2,
        genio: 2,
        upp_in: false,
        pin: "TXID",
    },
    PwLine {
        line: 3,
        genio: 3,
        upp_in: true,
        pin: "RXID",
    },
    PwLine {
        line: 4,
        genio: 4,
        upp_in: false,
        pin: "TXQD",
    },
    PwLine {
        line: 5,
        genio: 5,
        upp_in: true,
        pin: "RXQD",
    },
    PwLine {
        line: 6,
        genio: 6,
        upp_in: false,
        pin: "AUXDA",
    },
    PwLine {
        line: 7,
        genio: 7,
        upp_in: true,
        pin: "UEMINT",
    },
    PwLine {
        line: 8,
        genio: 8,
        upp_in: false,
        pin: "SLEEPX",
    },
    PwLine {
        line: 9,
        genio: 9,
        upp_in: true,
        pin: "SLEEPCLK",
    },
    PwLine {
        line: 12,
        genio: 16,
        upp_in: false,
        pin: "GENIO29",
    },
    PwLine {
        line: 13,
        genio: 17,
        upp_in: true,
        pin: "GENIO31",
    },
    PwLine {
        line: 14,
        genio: 18,
        upp_in: false,
        pin: "GENIO30",
    },
];

const NETS: [PwNet; 15] = [
    PwNet {
        upp_pin: "EARDATA",
        peer_pin: "EARDATA",
    },
    PwNet {
        upp_pin: "MICDATA",
        peer_pin: "MICDATA",
    },
    PwNet {
        upp_pin: "TXID",
        peer_pin: "TXID",
    },
    PwNet {
        upp_pin: "RXID",
        peer_pin: "RXID",
    },
    PwNet {
        upp_pin: "TXQD",
        peer_pin: "TXQD",
    },
    PwNet {
        upp_pin: "RXQD",
        peer_pin: "RXQD",
    },
    PwNet {
        upp_pin: "AUXDA",
        peer_pin: "AUXD",
    },
    PwNet {
        upp_pin: "UEMINT",
        peer_pin: "UEMINT",
    },
    PwNet {
        upp_pin: "SLEEPX",
        peer_pin: "SLEEPX",
    },
    PwNet {
        upp_pin: "SLEEPCLK",
        peer_pin: "SLEEPCLK",
    },
    PwNet {
        upp_pin: "GENIO29",
        peer_pin: "SIMCLKI",
    },
    PwNet {
        upp_pin: "GENIO31",
        peer_pin: "SIMIODAI",
    },
    PwNet {
        upp_pin: "GENIO30",
        peer_pin: "SIMIOCTRL",
    },
    PwNet {
        upp_pin: "MBUSTX",
        peer_pin: "MBUSTX",
    },
    PwNet {
        upp_pin: "MBUSRX",
        peer_pin: "MBUSRX",
    },
];

const AUDIO_BIAS_3: [PwCond; 1] = [PwCond {
    reg: 0x0A,
    mask: 0x0008,
    eq: 0x0008,
    device: None,
}];
const CBCTRL3_10: [PwCond; 1] = [PwCond {
    reg: 0x1B,
    mask: 0x0400,
    eq: 0x0400,
    device: None,
}];
const CBCTRL2_5: [PwCond; 1] = [PwCond {
    reg: 0x0C,
    mask: 0x0020,
    eq: 0x0020,
    device: None,
}];

static LOOPS: [PwLoop; 7] = [
    PwLoop {
        from: "EARDATA",
        to: "MICDATA",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&AUDIO_BIAS_3),
    },
    PwLoop {
        from: "TXID",
        to: "RXID",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL3_10),
    },
    PwLoop {
        from: "TXQD",
        to: "RXQD",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL3_10),
    },
    PwLoop {
        from: "AUXD",
        to: "UEMINT",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL2_5),
    },
    PwLoop {
        from: "SLEEPX",
        to: "SLEEPCLK",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL2_5),
    },
    PwLoop {
        from: "SIMCLKI",
        to: "SIMIODAI",
        gate: Some("SIMIOCTRL"),
        gate_level: 1,
        idle: 1,
        cond: Cow::Borrowed(&CBCTRL2_5),
    },
    PwLoop {
        from: "MBUSTX",
        to: "MBUSRX",
        gate: None,
        gate_level: 1,
        idle: 1,
        cond: Cow::Borrowed(&[]),
    },
];

static WIRING: PinWiring = PinWiring {
    line: Cow::Borrowed(&LINES),
    net: Cow::Borrowed(&NETS),
    loops: Cow::Borrowed(&LOOPS),
    mbus_tx: Some("MBUSTX"),
    mbus_rx: Some("MBUSRX"),
    uem_status_set: 0x0800,
    uem_status_clear: 0x0020,
    genio_float_level: 1,
};

/// The PUP and the companion as the wiring sees them: the GenIO output latches and the register latches (the PUP's
/// port), and the companion's write-port registers or none (`&b.uem`, the companion's port).
#[derive(Default)]
struct Board {
    out: u64,
    reg: [u16; 0x20],
    uem: Option<[u16; 32]>,
}

impl PupPort for Board {
    fn out(&self, pin: u32) -> bool {
        pin < 48 && (self.out >> pin) & 1 != 0
    }
    fn reg(&self, off: u32) -> u16 {
        self.reg.get((off >> 1) as usize).copied().unwrap_or(0)
    }
}

impl Board {
    fn with_uem() -> Board {
        Board {
            uem: Some([0; 32]),
            ..Board::default()
        }
    }

    fn set(&mut self, pin: u32, level: bool) {
        self.out = (self.out & !(1 << pin)) | (u64::from(level) << pin);
    }

    fn uem(&mut self, reg: usize, v: u16) {
        if let Some(r) = self.uem.as_mut() {
            r[reg] = v;
        }
    }
}

// --- TESTIF ----------------------------------------------------------------------------------------------------------

#[test]
fn testif_latches_are_the_recorded_ones() {
    let mut b = bench("testif").masked();
    let mut t = TestIf::new();
    assert_eq!(testif::BASE, 0x0600_F000);
    assert_eq!(testif::SIZE, 0x14);
    let reset: Vec<u32> = (0..testif::SIZE).step_by(2).map(|o| b.rd16(&mut t, o)).collect();
    assert_eq!(
        reset,
        [0x8000, 0xC000, 0x8000, 0x0080, 0, 0, 0, 0, 0, 0],
        "Nokia's model's reset values [S]"
    );
    b.wr16(&mut t, testif::TIFCTLPC, 0x0FFF);
    assert_eq!(b.rd16(&mut t, testif::TIFCTLPC), 0x0FFF);
    b.wr(&mut t, testif::TIFCTHPC, 1, 0xFF);
    assert_eq!(b.rd16(&mut t, testif::TIFCTHPC), 0, "only a 16-bit write lands");
    assert_eq!(b.rd16(&mut t, 0x14), 0, "past the window: 0");
    assert_eq!(
        b.rd16(&mut t, 0x0D),
        0x0FFF,
        "an odd offset reads its halfword (off / 2)"
    );
    assert_eq!(t.peek(0x0C, Width::W16), Some(0x0FFF));
    t.reset(ResetKind::Purx, &mut b.cx);
    assert_eq!(t.tif, testif::RESET);
    assert_eq!(
        b.cx.fx.counters().n_unknown_reads + b.cx.fx.counters().n_unknown_writes,
        0,
        "no table: nothing unknown"
    );
}

// --- the connection-test lines ---------------------------------------------------------------------------------------

/// The board's wiring, fresh: it reads the PUP and the companion only when a read passes its filter.
fn wire() -> StWire {
    StWire::new(WIRING.clone())
}

#[test]
fn a_sensed_line_follows_a_closed_loop() {
    let mut b = Board::with_uem();
    let mut w = wire();
    // lines 0 and 1 on: EARDATA driven from GenIO 0, MICDATA sensed into GenIO 1 (PSTR0 bit 1)
    w.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0x0003;
    b.set(0, true);
    // the loop's enable off: MICDATA reads the loop's idle level, not followed
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &b.uem) & 0x0002, 0);
    assert_eq!((w.n_line_sense, w.n_line_follow), (1, 0));
    // AudioBiasR bit 3 on: it follows EARDATA both ways
    b.uem(0x0A, 0x0008);
    assert_eq!(w.read_filter(0x0A, 0x0000, &b, &b.uem) & 0x0002, 0x0002);
    b.set(0, false);
    assert_eq!(
        w.read_filter(0x0A, 0xFFFF, &b, &b.uem),
        0xFFFD,
        "only the sensed bit is replaced"
    );
    assert_eq!((w.n_line_sense, w.n_line_follow), (3, 2));
    // EARDATA's line off: the UPP no longer drives it, the loop carries 0
    w.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0x0002;
    b.set(0, true);
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &b.uem) & 0x0002, 0);
    // a sensed line whose bit is off is left alone
    w.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0;
    assert_eq!(w.read_filter(0x0A, 0x1234, &b, &b.uem), 0x1234);
    assert_eq!(w.n_line_sense, 4);
    // no companion: its registers read 0, the loop is off
    w.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0x0003;
    b.uem = None;
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &b.uem) & 0x0002, 0);
}

/// A PUP seen only through a shared reference, as the PUP hands its read filter itself: it can be read, not driven.
struct PupView<'a>(&'a Board);

impl PupPort for PupView<'_> {
    fn out(&self, pin: u32) -> bool {
        self.0.out(pin)
    }
    fn reg(&self, off: u32) -> u16 {
        PupPort::reg(self.0, off)
    }
}

/// The earpiece loop of a companion of two CBUS devices (a UEMEK's): enabled by its second device's `0x18` bit 3 with
/// its `0x16` bits 13–15 clear.
const EARPIECE_AT_2: [PwCond; 2] = [
    PwCond {
        reg: 0x18,
        mask: 0x0008,
        eq: 0x0008,
        device: Some(2),
    },
    PwCond {
        reg: 0x16,
        mask: 0xE000,
        eq: 0x0000,
        device: Some(2),
    },
];

static LOOPS_AT_2: [PwLoop; 1] = [PwLoop {
    from: "EARDATA",
    to: "MICDATA",
    gate: None,
    gate_level: 1,
    idle: 0,
    cond: Cow::Borrowed(&EARPIECE_AT_2),
}];

/// The board's lines and nets with that loop alone.
static WIRING_AT_2: PinWiring = PinWiring {
    line: Cow::Borrowed(&LINES),
    net: Cow::Borrowed(&NETS),
    loops: Cow::Borrowed(&LOOPS_AT_2),
    mbus_tx: None,
    mbus_rx: None,
    uem_status_set: 0,
    uem_status_clear: 0,
    genio_float_level: 1,
};

/// A companion's two register files: its own, and its second CBUS device's.
struct TwoFiles {
    own: [u16; 32],
    second: [u16; 32],
}

impl UemPort for TwoFiles {
    fn reg(&self, reg: u32) -> u16 {
        self.own.get(reg as usize).copied().unwrap_or(0)
    }
    fn reg_at(&self, device: u8, reg: u32) -> u16 {
        if device == 2 {
            self.second.get(reg as usize).copied().unwrap_or(0)
        } else {
            0
        }
    }
}

/// A loop's enable at the companion's second CBUS device reads that device's file, never the first's; a companion of
/// one device answers 0 there.
#[test]
fn a_loop_enable_at_the_companions_second_device() {
    let mut b = Board::default();
    let mut w = StWire::new(WIRING_AT_2.clone());
    w.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0x0003;
    b.set(0, true);
    let mut u = TwoFiles {
        own: [0; 32],
        second: [0; 32],
    };
    // the first device's bits do nothing: the UEMK's enable, and the same numbers
    u.own[0x0A] = 0x0008;
    u.own[0x18] = 0x0008;
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &u) & 0x0002, 0);
    // the second device's 0x18 bit 3, its 0x16 bits 13-15 clear: the loop follows EARDATA
    u.second[0x18] = 0x0008;
    assert_eq!(w.read_filter(0x0A, 0x0000, &b, &u) & 0x0002, 0x0002);
    b.set(0, false);
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &u) & 0x0002, 0);
    // one of 0x16's three bits set: off
    b.set(0, true);
    u.second[0x16] = 0x2000;
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &u) & 0x0002, 0);
    // a companion of one device: its second device reads 0, the loop is off
    u.second[0x16] = 0;
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &u.own) & 0x0002, 0);
    assert_eq!(w.read_filter(0x0A, 0x0002, &b, &Some(&u)) & 0x0002, 0x0002);
}

/// The ports as the node binds them: the read filter reads the PUP through a shared view, and the companion's registers
/// as the register file itself (an array, a slice, an `Option` of one) or `()` for none.
#[test]
fn the_ports_bind_each_peer() {
    let mut pup = Board::default();
    let mut w = StWire::new(WIRING.clone());
    w.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0x0003;
    pup.set(0, true);
    let mut uem = [0u16; 32];
    assert_eq!(
        w.read_filter(0x0A, 0x0000, &PupView(&pup), &uem) & 0x0002,
        0,
        "AudioBiasR bit 3 off: the loop idles"
    );
    uem[0x0A] = 0x0008;
    assert_eq!(
        w.read_filter(0x0A, 0x0000, &PupView(&pup), &uem[..]) & 0x0002,
        0x0002,
        "on: MICDATA follows EARDATA"
    );
    assert_eq!(
        w.read_filter(0x0A, 0x0000, &PupView(&pup), &Some(&uem)) & 0x0002,
        0x0002
    );
    assert_eq!(
        w.read_filter(0x0A, 0x0000, &PupView(&pup), &()) & 0x0002,
        0,
        "no companion: the enable reads 0"
    );
    assert_eq!(
        w.read_filter(0x0A, 0x0000, &PupView(&pup), &None::<[u16; 32]>) & 0x0002,
        0
    );
    assert_eq!((w.n_line_sense, w.n_line_follow), (5, 2));
}

#[test]
fn a_gated_loop_idles_high() {
    let mut b = Board::with_uem();
    let mut w = wire();
    // lines 12..14: GENIO29 -> SIMCLKI, GENIO31 <- SIMIODAI (GenIO 17: PSTR1 bit 1), GENIO30 -> SIMIOCTRL
    w.testif.tif[(testif::TIFCTHPC / 2) as usize] = 0x0007;
    b.uem(0x0C, 0x0020);
    b.set(16, false);
    b.set(18, false); // the gate low: the loop is off, SIMIODAI idles high
    assert_eq!(w.read_filter(0x0C, 0, &b, &b.uem) & 0x0002, 0x0002);
    b.set(18, true); // the gate high: SIMIODAI follows SIMCLKI
    assert_eq!(w.read_filter(0x0C, 0xFFFF, &b, &b.uem) & 0x0002, 0);
    b.set(16, true);
    assert_eq!(w.read_filter(0x0C, 0, &b, &b.uem) & 0x0002, 0x0002);
    assert_eq!((w.n_line_sense, w.n_line_follow), (3, 2));
    // the bank at 0x30 (GenIO 32..47) carries no line of this board
    assert_eq!(w.read_filter(0x30, 0xABCD, &b, &b.uem), 0xABCD);
    assert_eq!(w.n_line_sense, 3);
}

/// A sensed line whose UPP pin reaches no net reads the board's floating level (and is sensed, not followed).
#[test]
fn an_unwired_input_pad_floats() {
    const NC: [PwLine; 1] = [PwLine {
        line: 12,
        genio: 20,
        upp_in: true,
        pin: "NC",
    }];
    static FLOAT: PinWiring = PinWiring {
        line: Cow::Borrowed(&NC),
        net: Cow::Borrowed(&[]),
        loops: Cow::Borrowed(&[]),
        mbus_tx: None,
        mbus_rx: None,
        uem_status_set: 0,
        uem_status_clear: 0,
        genio_float_level: 1,
    };
    let mut b = Board::default();
    let mut w = StWire::new(FLOAT.clone());
    w.testif.tif[(testif::TIFCTHPC / 2) as usize] = 0x0001;
    assert_eq!(w.read_filter(0x0C, 0x0000, &b, &b.uem), 0x0010);
    assert_eq!((w.n_line_sense, w.n_line_follow), (1, 0));
    // MBUS direct mode with no MBUS pad on the board: SR untouched
    b.reg[(pup::MBUS_CR2 >> 1) as usize] = 0x0200;
    assert_eq!(w.read_filter(pup::MBUS_SR, 0x0040, &b, &b.uem), 0x0040);
    assert_eq!(w.n_mbus_direct_reads, 0);
}

#[test]
fn mbus_pin_direct_mode_loops_tx_to_rx() {
    let mut b = Board::default();
    let mut w = wire();
    // USART mode: the TX pad idles high, so RX (bit 6) reads the idle line; not a pin-direct read
    assert_eq!(w.read_filter(pup::MBUS_SR, 0x0000, &b, &b.uem), 0x0040);
    assert_eq!(w.read_filter(pup::MBUS_SR, 0x0090, &b, &b.uem), 0x00D0);
    assert_eq!(w.n_mbus_direct_reads, 0);
    b.reg[(pup::MBUS_CR2 >> 1) as usize] = 0x0200;
    // TX (SR bit 7) low: RX (bit 6) low through the ungated pad
    b.reg[(pup::MBUS_SR >> 1) as usize] = 0x0000;
    assert_eq!(w.read_filter(pup::MBUS_SR, 0x0040, &b, &b.uem), 0x0000);
    b.reg[(pup::MBUS_SR >> 1) as usize] = 0x0080;
    assert_eq!(w.read_filter(pup::MBUS_SR, 0x0080, &b, &b.uem), 0x00C0);
    assert_eq!(w.n_mbus_direct_reads, 2);
    assert_eq!((w.n_line_sense, w.n_line_follow), (0, 0), "MBUS is not a TESTIF line");
}

/// The USART takes its command, `PUPMBUSUSARTCR2`'s bit 15, at once: a driver that writes the bit and waits until it
/// reads clear goes on. The register's other bits stay.
#[test]
fn the_mbus_command_bit_reads_clear() {
    let mut b = bench("mbus-command").masked();
    let mut p = pup::Pup::new();
    b.wr16(&mut p, pup::MBUS_CR2, 0x8200);
    assert_eq!(b.rd16(&mut p, pup::MBUS_CR2), 0x0200);
}

// --- the report ------------------------------------------------------------------------------------------------------

/// The wiring's report is one line: its tables' sizes, the counters and TESTIF's latches.
#[test]
fn the_report_is_one_line() {
    let b = Board::with_uem();
    let mut w = wire();
    w.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0x0003;
    let _ = w.read_filter(0x0A, 0, &b, &b.uem);
    let mut s = String::new();
    w.report(&mut s).unwrap();
    assert_eq!(
        s,
        "stwire: lines=13 nets=15 loops=7 line-sense=1 followed=0 mbus-direct-reads=0 tif=8000 C000 8000 0080 \
         ctlpc=0003 cthpc=0000\n"
    );
}

// --- the state -------------------------------------------------------------------------------------------------------

#[test]
fn the_state_round_trips() {
    let mut board = Board::with_uem();
    let mut a = wire();
    let mut b = wire();
    a.testif.tif[(testif::TIFCTLPC / 2) as usize] = 0x0003;
    board.uem(0x0A, 0x0008);
    board.set(0, true);
    let _ = a.read_filter(0x0A, 0, &board, &board.uem);
    let bytes = save(stwire::SECTION.name, &mut a).unwrap();
    assert_eq!(bytes.len(), 20 + 24, "TESTIF's ten latches and the three counters");
    load(stwire::SECTION.name, &mut b, &bytes).unwrap();
    assert_eq!(save(stwire::SECTION.name, &mut b).unwrap(), bytes);
    assert_eq!(a, b);
    // both sense the next read the same way
    let ra = a.read_filter(0x0A, 0, &board, &board.uem);
    let rb = b.read_filter(0x0A, 0, &board, &board.uem);
    assert_eq!(
        (ra, a.n_line_sense, a.n_line_follow),
        (rb, b.n_line_sense, b.n_line_follow)
    );
    assert_eq!((a.n_line_sense, a.n_line_follow), (2, 2));
}

// --- WD2's TESTIF ----------------------------------------------------------------------------------------------------

/// WD2's revision: fifteen latches from zero, its lines at `+0x1A` and `+0x1C` copied into the UPP's latches, where
/// they close the earpiece loop as the UPP's own lines do; its section the latches alone.
#[test]
fn wd2_s_lines_reach_the_wiring() {
    use ngfxe_ip_upp::testif::wd2::{self, TestIfWd2};
    let mut b = bench("testif-wd2").masked();
    let mut t = TestIfWd2::new();
    let reset: Vec<u32> = (0..wd2::SIZE).step_by(2).map(|o| b.rd16(&mut t, o)).collect();
    assert_eq!(reset, [0; 15], "zero from reset [S]");
    let mut board = Board::with_uem();
    let mut w = wire();
    // the earpiece test's two lines on at +0x1A, a select at the UPP's TIFCTLPC offset left alone
    b.wr16(&mut t, wd2::LINES_LO, 0x0003);
    b.wr16(&mut t, testif::TIFCTLPC, 0x0FF0);
    t.mirror(&mut w.testif);
    board.uem(0x0A, 0x0008);
    board.set(0, true);
    assert_eq!(w.read_filter(0x0A, 0, &board, &board.uem) & 0x0002, 0x0002);
    board.set(0, false);
    assert_eq!(w.read_filter(0x0A, 0x0002, &board, &board.uem) & 0x0002, 0);
    assert_eq!((w.n_line_sense, w.n_line_follow), (2, 2));
    // the lines off: the sensed bit is the chip's again
    b.wr16(&mut t, wd2::LINES_LO, 0);
    t.mirror(&mut w.testif);
    assert_eq!(w.read_filter(0x0A, 0x0002, &board, &board.uem), 0x0002);
    let bytes = save(wd2::SECTION.name, &mut t).unwrap();
    assert_eq!(bytes.len(), 30, "the fifteen latches");
    let mut u = TestIfWd2::new();
    load(wd2::SECTION.name, &mut u, &bytes).unwrap();
    assert_eq!(u, t);
}
