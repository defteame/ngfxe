// SPDX-License-Identifier: MPL-2.0

//! The pin kit on TIKU's blocks, as the 6230's node places it: the direct keys and a matrix key resolved from their
//! `KeyWire`s, the tuner's frames over the GPIO bank's port, and the three-wire decoder's section. No firmware.

use ngfxe_desc::KeyWire;
use ngfxe_device_bench::Bench;
use ngfxe_emu_core::pins::three_wire::{self, Config, ThreeWire, ThreeWireTarget};
use ngfxe_emu_core::{AccessKind, Effects};
use ngfxe_ip_upp::clock::MASTER_PER_TICK;
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::uif::cbus::{self, CbusConfig, CbusForm};
use ngfxe_ip_upp::uif::{self, Uif, UifConfig};
use ngfxe_ip_wd2::gpio::{self, DATADIR, DATAIN, DATASET, Gpio, GpioPorts};

// --- the keys -------------------------------------------------------------------------------------------------------

/// The 2G body's UIF on the fixture's wiring.
fn uif(f: &mut Bench) -> Uif {
    cbus::Cbus::register(&mut f.cx.sched, fixture::wiring::CB_CBUS).expect("the barrier registers");
    Uif::new(&UifConfig {
        cbus: CbusConfig {
            cb: fixture::wiring::CB_CBUS,
            inst_id: 0,
            bit_ticks: 4,
            form: CbusForm::Upp,
        },
        kbd_irq: fixture::wiring::UIF_KBD,
        cam_irq: fixture::wiring::UIF_CAM,
    })
    .expect("a bit period")
}

/// Up, down and select each ground a free line of the 2G body's UIF keypad ports; each press reads low and raises the
/// keypad's interrupt.
#[test]
fn the_direct_keys_ground_their_uif_lines_and_raise_the_keypads_interrupt() {
    let mut f = Bench::new("pins").ticks(MASTER_PER_TICK);
    let mut u = uif(&mut f);
    u.attach_lines();
    // the matrix's columns (port 0's lines 0-3) driven low; port 0's lines 4 and 5 and port 1's lines 0-5 inputs, their
    // falls latched and unmasked
    for (off, v) in [
        (uif::P0DDR, 0x300F),
        (uif::P0DR, 0x0000),
        (uif::P0IER, 0x3000),
        (uif::P0IMR, 0x0030),
        (uif::P1DDR, 0x3F00),
        (uif::P1IER, 0x3F00),
        (uif::P1IMR, 0x0020),
    ] {
        f.wr16(&mut u, off, v);
    }
    for (n, (name, wire)) in [
        ("up", KeyWire::Line { port: 0, bit: 4 }),
        ("down", KeyWire::Line { port: 0, bit: 5 }),
        ("select", KeyWire::Line { port: 1, bit: 5 }),
    ]
    .into_iter()
    .enumerate()
    {
        let KeyWire::Line { port, bit } = wire else {
            unreachable!()
        };
        let (port, bit) = (u32::from(port), u32::from(bit));
        let dr = if port == 0 { uif::P0DR } else { uif::P1DR };
        assert_eq!(f.rd16(&mut u, dr) >> bit & 1, 1, "{name}: released, high");
        u.ground(&mut f.cx.fx, port, bit, true);
        f.cx.drain(&mut f.fab);
        assert_eq!(f.rd16(&mut u, dr) >> bit & 1, 0, "{name}: pressed, low");
        assert_eq!(
            f.rd16(&mut u, uif::P1DR) & 0x1F,
            0x1F,
            "{name}: no row of the matrix low"
        );
        assert_eq!(
            f.fab.raises(fixture::wiring::UIF_KBD.0),
            n + 1,
            "{name}: the keypad's interrupt"
        );
        u.ground(&mut f.cx.fx, port, bit, false);
        assert_eq!(f.rd16(&mut u, dr) >> bit & 1, 1, "{name}: released again");
    }
}

/// A key of the keypad's matrix on the same UIF: its scan reads the row.
#[test]
fn a_matrix_key_resolves_onto_the_uif_keypad() {
    let mut f = Bench::new("pins").ticks(MASTER_PER_TICK);
    let mut u = uif(&mut f);
    // the keyboard's idle set-up: columns driven low, rows pulled up and armed
    for (off, v) in [
        (uif::P0DDR, 0x001F),
        (uif::P0DR, 0x00E0),
        (uif::P1DDR, 0x1F00),
        (uif::P1PUCR, 0x001F),
        (uif::P1IER, 0x1F00),
        (uif::P1IMR, 0x001F),
    ] {
        f.wr16(&mut u, off, v);
    }
    let KeyWire::Matrix { col, row } = (KeyWire::Matrix { col: 2, row: 3 }) else {
        unreachable!()
    };
    assert_eq!(f.rd16(&mut u, uif::P1DR) & 0x1F, 0x1F, "no key");
    u.key(&mut f.cx.fx, u32::from(col), u32::from(row), true);
    f.cx.drain(&mut f.fab);
    assert_eq!(f.rd16(&mut u, uif::P1DR) & 0x1F, 0x17, "row 3 low");
    assert_eq!(f.fab.raises(fixture::wiring::UIF_KBD.0), 1, "the keypad's interrupt");
    u.key(&mut f.cx.fx, u32::from(col), u32::from(row), false);
    assert_eq!(f.rd16(&mut u, uif::P1DR) & 0x1F, 0x1F, "released");
}

// --- the tuner over the GPIO's port ----------------------------------------------------------------------------------

/// The tuner's lines on the PDA GPIO (the 6230's GPIO22, 24 and 25).
const WR: u32 = 22;
const CLK: u32 = 24;
const DATA: u32 = 25;

/// A tuner-shaped target: the read frame every phone's TEA5767 answers, from its registers and the board's two status
/// bytes ([`ngfxe_part_wireless::air::read_frame`]).
#[derive(Default)]
struct Tuner {
    reg: [u8; 5],
    off_air: [u8; 2],
    writes: usize,
}

impl ThreeWireTarget for Tuner {
    fn write_frame(&mut self, bytes: &[u8], _: &mut Effects) {
        self.reg[..bytes.len()].copy_from_slice(bytes);
        self.writes += 1;
    }
    fn read_frame(&mut self, out: &mut [u8]) {
        out.copy_from_slice(&ngfxe_part_wireless::air::read_frame(&self.reg, self.off_air));
    }
}

/// The board around the bank: the tuner's decoder fed from the bank's lines after every write, its DATA driven back.
struct Board {
    bus: ThreeWire,
    tuner: Tuner,
    last: three_wire::Lines,
}

/// A line as the bank leaves it: its latch if an output, released (high) if an input.
fn level(g: &Gpio, line: u32) -> bool {
    g.driven(line).unwrap_or(true)
}

impl GpioPorts for Board {
    fn on_line(&mut self, _: u32, _: bool, _: &mut Effects) {}
    fn after_write(&mut self, g: &mut Gpio, fx: &mut Effects) {
        let now = three_wire::Lines {
            wr: level(g, WR),
            clk: level(g, CLK),
            data: g.driven(DATA).unwrap_or(false),
        };
        // the lines that moved, in the bank's order
        for (line, role, moved) in [
            (WR, three_wire::Role::WriteRead, now.wr != self.last.wr),
            (CLK, three_wire::Role::Clock, now.clk != self.last.clk),
            (DATA, three_wire::Role::Data, now.data != self.last.data),
        ] {
            let _ = line;
            if moved {
                self.bus.edge(role, now, &mut self.tuner, fx);
            }
        }
        self.last = now;
        g.drive(DATA, self.bus.drive());
    }
}

/// A write frame and a read frame cross the GPIO bank's port ([`Board`]).
#[test]
fn the_tuners_frames_cross_the_gpio_port() {
    let mut f = Bench::new("pins").ticks(MASTER_PER_TICK);
    let mut g = Gpio::new(0);
    let mut tuner = Tuner {
        off_air: [0x2C, 0x00],
        ..Tuner::default()
    };
    let config = Config {
        write_level: true,
        frame: 5,
    };
    let bus = ThreeWire::new(config, three_wire::Lines::default(), &mut tuner).expect("a frame");
    let mut board = Board {
        bus,
        tuner,
        last: three_wire::Lines::default(),
    };
    let wr = |f: &mut Bench, g: &mut Gpio, b: &mut Board, off: u32, v: u32| {
        let a = f.access(off, 4, AccessKind::Write);
        f.cx.bracket(true, &mut f.fab, |fx| g.write_with(&a, v, fx, b));
    };
    // W/R, CLOCK and DATA outputs, low
    wr(
        &mut f,
        &mut g,
        &mut board,
        DATADIR,
        !((1 << WR) | (1 << CLK) | (1 << DATA)),
    );
    // a five-byte write: W/R high, each bit on DATA then a CLOCK pulse
    wr(&mut f, &mut g, &mut board, DATASET, 1 << WR);
    for byte in [0x2D_u8, 0x8F, 0x10, 0x12, 0x00] {
        for k in (0..8).rev() {
            let bit = (byte >> k) & 1 != 0;
            wr(
                &mut f,
                &mut g,
                &mut board,
                if bit { DATASET } else { gpio::DATACLEAR },
                1 << DATA,
            );
            wr(&mut f, &mut g, &mut board, DATASET, 1 << CLK);
            wr(&mut f, &mut g, &mut board, gpio::DATACLEAR, 1 << CLK);
        }
    }
    // W/R low closes it; DATA turned an input, the tuner drives the read frame
    wr(&mut f, &mut g, &mut board, gpio::DATACLEAR, 1 << WR);
    wr(&mut f, &mut g, &mut board, DATADIR, !((1 << WR) | (1 << CLK)));
    let mut read = [0u8; 5];
    for k in 0..40 {
        let bit = f.rd(&mut g, DATAIN, 4) >> DATA & 1;
        read[k / 8] = (read[k / 8] << 1) | bit as u8;
        wr(&mut f, &mut g, &mut board, DATASET, 1 << CLK);
        wr(&mut f, &mut g, &mut board, gpio::DATACLEAR, 1 << CLK);
    }
    assert_eq!(board.tuner.reg, [0x2D, 0x8F, 0x10, 0x12, 0x00]);
    assert_eq!(
        read,
        ngfxe_part_wireless::air::read_frame(&board.tuner.reg, [0x2C, 0x00])
    );
    assert_eq!((board.bus.n_write_frames, board.bus.n_read_frames), (1, 1));
}

// --- the decoder's section ------------------------------------------------------------------------------------------

/// A target for the round trips: answers everything.
#[derive(Default)]
struct Any;

impl ThreeWireTarget for Any {
    fn write_frame(&mut self, _: &[u8], _: &mut Effects) {}
    fn read_frame(&mut self, out: &mut [u8]) {
        out.fill(0xC3);
    }
}

/// The three-wire decoder's section, saved mid-frame, restores an equal decoder.
#[test]
fn the_decoders_section_resumes_mid_frame() {
    let mut fx = Effects::default();
    // three bits into a write frame
    let cfg = Config {
        write_level: true,
        frame: 5,
    };
    let mut a = ThreeWire::new(cfg, three_wire::Lines::default(), &mut Any).expect("a frame");
    let mut l = three_wire::Lines {
        wr: true,
        clk: false,
        data: true,
    };
    a.edge(three_wire::Role::WriteRead, l, &mut Any, &mut fx);
    for _ in 0..3 {
        l.clk = !l.clk;
        a.edge(three_wire::Role::Clock, l, &mut Any, &mut fx);
    }
    let bytes = ngfxe_emu_state::save("three_wire", &mut a).expect("saved");
    assert_eq!(
        bytes.len(),
        4 + 4 * 4 + 1 + 2 * three_wire::MAX_FRAME + 1 + 3 * 8,
        "the section's layout"
    );
    let mut b = ThreeWire::new(cfg, three_wire::Lines::default(), &mut Any).expect("a frame");
    ngfxe_emu_state::load("three_wire", &mut b, &bytes).expect("restored");
    assert_eq!(b, a);
}
