// SPDX-License-Identifier: MPL-2.0

//! The PDA generation's GPIO banks through a test double of the pin kit's port.

use ngfxe_device_bench::Bench;
use ngfxe_emu_core::Effects;
use ngfxe_ip_wd2::gpio::{self, DATACLEAR, DATADIR, DATAIN, DATAOUT, DATASET, Gpio, GpioPorts, ID, PWRDNCTRL};

/// A test double of the pin kit's port: what it was told, and a loop that drives line `from` back onto line `to`.
#[derive(Default)]
struct Board {
    told: Vec<(u32, bool)>,
    loopback: Option<(u32, u32)>,
}

impl GpioPorts for Board {
    fn on_line(&mut self, line: u32, level: bool, _: &mut Effects) {
        self.told.push((line, level));
    }
    fn after_write(&mut self, g: &mut Gpio, _: &mut Effects) {
        if let Some((from, to)) = self.loopback {
            g.drive(to, g.driven(from));
        }
    }
}

fn wr(b: &mut Bench, g: &mut Gpio, board: &mut Board, off: u32, v: u32) {
    b.wr_with(off, 4, v, |a, v, fx| g.write_with(a, v, fx, board));
}

#[test]
fn the_boot_words_make_lines_6_7_and_13_inputs() {
    let mut b = Bench::new("wd2");
    let mut g = Gpio::new(0);
    // power-on: every line an input, nothing driven
    assert_eq!((b.rd32(&mut g, DATADIR), b.rd32(&mut g, DATAIN)), (u32::MAX, 0));
    // the early initialisation's words (bank 0)
    b.wr32(&mut g, PWRDNCTRL, 0xFFDF_FFFF);
    b.wr32(&mut g, DATADIR, 0x3E2F_BFFF);
    assert_eq!(b.rd32(&mut g, PWRDNCTRL), 0xFFDF_FFFF);
    // lines 6, 7 and 13, among the bits the word sets: inputs, sensed as the board drives them
    for line in [6, 7, 13] {
        assert_eq!(g.driven(line), None, "line {line} is an input");
        g.drive(line, Some(true));
        assert!(g.level(line));
        assert_eq!(b.rd32(&mut g, DATAIN) >> line & 1, 1);
        g.drive(line, Some(false));
        assert_eq!(b.rd32(&mut g, DATAIN) >> line & 1, 0);
    }
    // line 14 is an output: it reads its latch, whatever is driven onto it
    g.drive(14, Some(true));
    assert_eq!(g.driven(14), Some(false));
    assert_eq!(b.rd32(&mut g, DATAIN) >> 14 & 1, 0);
}

#[test]
fn the_latch_tells_the_port_line_by_line() {
    let mut b = Bench::new("wd2");
    let mut g = Gpio::new(0);
    let mut board = Board::default();
    wr(&mut b, &mut g, &mut board, DATADIR, 0x3E2F_BFFF);
    wr(&mut b, &mut g, &mut board, DATASET, (1 << 23) | (1 << 14));
    assert_eq!(board.told, [(14, true), (23, true)]);
    assert_eq!(b.rd32(&mut g, DATAOUT), (1 << 23) | (1 << 14));
    assert_eq!(
        b.rd32(&mut g, DATAIN),
        (1 << 23) | (1 << 14),
        "the outputs read their latch"
    );
    // a set of a bit already set tells nothing; a clear tells the change
    board.told.clear();
    wr(&mut b, &mut g, &mut board, DATASET, 1 << 14);
    wr(&mut b, &mut g, &mut board, DATACLEAR, (1 << 14) | (1 << 30));
    assert_eq!(board.told, [(14, false)]);
    // DATAOUT written whole
    board.told.clear();
    wr(&mut b, &mut g, &mut board, DATAOUT, 1 << 31);
    assert_eq!(board.told, [(23, false), (31, true)]);
    assert_eq!(g.n_edges[23], 2);
    // the set and clear registers are write-only: they read nothing back
    assert_eq!(g.value(DATASET), 0);
    assert_eq!(g.value(DATACLEAR), 0);
}

#[test]
fn a_direction_turns_a_line_and_the_board_drives_back() {
    let mut b = Bench::new("wd2");
    let mut g = Gpio::new(0);
    // the board loops output line 20 back onto input line 6
    let mut board = Board {
        loopback: Some((20, 6)),
        ..Board::default()
    };
    wr(&mut b, &mut g, &mut board, DATADIR, !(1 << 20));
    assert_eq!(g.driven(20), Some(false));
    wr(&mut b, &mut g, &mut board, DATASET, 1 << 20);
    assert!(g.level(6), "sensed on line 6 after the write");
    wr(&mut b, &mut g, &mut board, DATACLEAR, 1 << 20);
    assert!(!g.level(6));
    // line 20 turned back into an input: the chip releases it, the loop releases line 6
    wr(&mut b, &mut g, &mut board, DATASET, 1 << 20);
    wr(&mut b, &mut g, &mut board, DATADIR, u32::MAX);
    assert_eq!(g.driven(20), None);
    assert!(!g.level(6));
}

#[test]
fn the_second_bank_numbers_from_32() {
    let mut b = Bench::new("wd2");
    let mut g = Gpio::new(1);
    let mut board = Board::default();
    assert_eq!((gpio::base(1), g.first), (0x0C3C_7020, 32));
    wr(&mut b, &mut g, &mut board, DATADIR, 0x1FF8_0014);
    wr(&mut b, &mut g, &mut board, DATASET, 1);
    assert_eq!(board.told, [(32, true)]);
    g.drive(34, Some(true));
    assert!(g.level(34));
    g.drive(2, Some(true));
    assert!(!g.level(2), "another bank's line is ignored");
    // ID a latch; a restore holds the latches, the board's levels and the counts
    b.wr32(&mut g, ID, 0x55);
    let bytes = ngfxe_emu_state::save("gpio", &mut g).expect("saved");
    let mut twin = Gpio::new(1);
    ngfxe_emu_state::load("gpio", &mut twin, &bytes).expect("restored");
    assert_eq!(twin, g);
    assert!(
        ngfxe_emu_state::load("gpio", &mut Gpio::new(0), &bytes).is_err(),
        "another bank"
    );
}
