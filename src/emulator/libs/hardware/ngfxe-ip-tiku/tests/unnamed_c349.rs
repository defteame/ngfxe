// SPDX-License-Identifier: MPL-2.0

//! The unnamed block's device tests.

use ngfxe_device_bench::Bench;
use ngfxe_emu_state::{load, save};
use ngfxe_ip_tiku::unnamed_c349::{self, C349, CELLS};

/// Every cell keeps the low 16 bits of what is written, whatever the width, and reads it back. An access past the
/// window is answered 0, dropped and counted apart; nothing is refused.
#[test]
fn a_store_of_16_bit_cells() {
    let mut b = Bench::new("c349-store").strict();
    let mut d = C349::new();
    assert_eq!(
        (unnamed_c349::BASE, unnamed_c349::SIZE, CELLS),
        (0x0C34_9000, 0xC20, 1552)
    );
    for (off, v) in [(0x000, 0x1234), (0x002, 0xFFFF_ABCD), (0x5FE, 0x8001), (0xC1E, 0x00FF)] {
        b.wr32(&mut d, off, v);
        assert_eq!(b.rd32(&mut d, off), v & 0xFFFF, "+0x{off:03X}");
    }
    b.wr32(&mut d, 0xC20, 1);
    assert_eq!(b.rd32(&mut d, 0xC20), 0);
    assert_eq!((d.n_rd, d.n_wr, d.n_past), (4, 4, 2));
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    assert!(b.said().is_empty());
}

/// The section round-trips (`c349`: 1,552 cells and three counts); the reset clears the cells.
#[test]
fn the_section_round_trips() {
    let mut b = Bench::new("c349-section").strict();
    let mut d = C349::new();
    b.wr32(&mut d, 0x100, 0x5A5A);
    let bytes = save(unnamed_c349::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), CELLS * 2 + 3 * 8);
    let mut back = C349::new();
    load(unnamed_c349::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    back.reset_state();
    assert_eq!((back.cell(0x100), back.n_wr), (0, 1));
}
