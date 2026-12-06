// SPDX-License-Identifier: MPL-2.0

//! GPRSCIP's device tests, against Nokia's register tool's rows ("TikuEdge v1.1") and the 6230's driver (05.50).

use ngfxe_device_bench::{Bench, assert_tool_rows};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_tiku::gprscip::{self, CR, Gprscip, KR1, KR2, LDR, MKR, REGS, SR};

/// GPRSCIP as the register tool lists the "TikuEdge v1.1" device's: `(offset, name, access code)`.
const TOOL_ROWS: [(u32, &str, u32); 8] = [
    (0x00, "IDR", 1),
    (0x04, "CR", 3),
    (0x08, "SR", 1),
    (0x0C, "MKR", 3),
    (0x10, "KR1", 3),
    (0x14, "KR2", 3),
    (0x18, "BDR", 1),
    (0x1C, "LDR", 1),
];

/// The table is the tool's: each row is a register of that name, reading and writing as its code says; no halfword
/// between them holds one.
#[test]
fn the_table_is_the_tools() {
    assert_tool_rows(&REGS, &TOOL_ROWS);
    for &(off, _, _) in &TOOL_ROWS {
        assert!(REGS.slot(off + 2).is_none(), "+0x{:02X}", off + 2);
    }
    assert_eq!((gprscip::BASE, gprscip::SIZE), (0x0C3C_D000, 0x20));
}

/// The 6230's driver (05.50) runs against the store: every access is answered, `SR` is never busy, the data passes
/// unchanged and the key and control words read as written.
#[test]
fn the_6230s_driver_runs_against_the_store() {
    let mut b = Bench::new("gprscip-driver").strict();
    let mut d = Gprscip::new();
    assert_eq!(b.rd32(&mut d, SR) & 1, 0);
    b.wr32(&mut d, CR, 2);
    b.wr32(&mut d, KR1, 0x0123_4567);
    b.wr32(&mut d, KR2, 0x89AB_CDEF);
    b.wr32(&mut d, MKR, 0x0000_1F2E);
    for step in [1, 0x10, 0x40, 4] {
        b.wr32(&mut d, CR, step);
    }
    let data = [0xDEAD_BEEF_u32, 0x0BAD_F00D, 0x1234_5678];
    let mut out = data;
    for w in &mut out {
        let mut polls = 0;
        while b.rd32(&mut d, SR) & 1 != 0 {
            polls += 1;
            assert!(polls < 1_000_000, "the driver's wait ran out");
        }
        *w ^= b.rd32(&mut d, LDR);
    }
    b.wr32(&mut d, CR, 8);
    b.wr32(&mut d, CR, 2);
    assert_eq!(out, data, "no keystream: the data passes unchanged");
    assert_eq!(
        (d.word(CR), d.word(KR1), d.word(KR2), d.word(MKR), d.n_cr),
        (2, 0x0123_4567, 0x89AB_CDEF, 0x0000_1F2E, 7)
    );
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    assert!(b.said().is_empty());
}

/// The words the tool lists read-only refuse a write: counted, not kept.
#[test]
fn the_read_only_words_refuse_writes() {
    let mut b = Bench::new("gprscip-ro").strict();
    let mut d = Gprscip::new();
    for off in [0x00, SR, 0x18, LDR] {
        b.wr32(&mut d, off, 0xFFFF_FFFF);
        assert_eq!(b.rd32(&mut d, off), 0, "+0x{off:02X}");
    }
    assert_eq!(b.refused(), (0, 0, 0, 0, 4));
}

/// The section round-trips (`gprscip`: eight words and a count); the reset clears the words.
#[test]
fn the_section_round_trips() {
    let mut b = Bench::new("gprscip-section").strict();
    let mut d = Gprscip::new();
    b.wr32(&mut d, KR1, 0x0123_4567);
    b.wr32(&mut d, CR, 4);
    let bytes = save(gprscip::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), 8 * 4 + 8);
    let mut back = Gprscip::new();
    load(gprscip::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    back.reset_state();
    assert_eq!((back.word(KR1), back.n_cr), (0, 1));
}
