// SPDX-License-Identifier: MPL-2.0

//! BRAIN (PDA)'s device tests, against Nokia's register tool's rows and the 6230's 05.50.

use ngfxe_device_bench::{Bench, assert_tool_rows};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_wd2::brain::{self, Brain, Dsp, REGS, Row};

/// BRAIN's rows in the register tool's "TikuEdge v1.1" device: `(offset, name, access code)`, the code 3 read-write,
/// 1 read-only, 8 and 4 write-only (set, clear), 0 none.
const TOOL_ROWS: [(u32, &str, u32); 43] = [
    (0x000, "SCR.OUTPUT", 3),
    (0x004, "SCR.SET", 8),
    (0x008, "SCR.CLEAR", 4),
    (0x010, "CCR.OUTPUT", 3),
    (0x014, "CCR.SET", 8),
    (0x018, "CCR.CLEAR", 4),
    (0x020, "DSPCCR.OUTPUT", 3),
    (0x024, "DSPCCR.SET", 8),
    (0x028, "DSPCCR.CLEAR", 4),
    (0x030, "IR4MCCR.OUTPUT", 3),
    (0x034, "IR4MCCR.SET", 8),
    (0x038, "IR4MCCR.CLEAR", 4),
    (0x040, "USBCCR.OUTPUT", 3),
    (0x044, "USBCCR.SET", 8),
    (0x048, "USBCCR.CLEAR", 4),
    (0x050, "SSR1", 1),
    (0x054, "dummy1", 0),
    (0x058, "SSR2", 1),
    (0x05C, "dummy2", 0),
    (0x060, "MCR.OUTPUT", 3),
    (0x064, "MCR.SET", 8),
    (0x068, "MCR.CLEAR", 4),
    (0x070, "AER.OUTPUT", 3),
    (0x074, "AER.SET", 8),
    (0x078, "AER.CLEAR", 4),
    (0x080, "AIDR.OUTPUT", 3),
    (0x084, "AIDR.SET", 8),
    (0x088, "AIDR.CLEAR", 4),
    (0x090, "DRSR.OUTPUT", 3),
    (0x094, "DRSR.SET", 8),
    (0x098, "DRSR.CLEAR", 4),
    (0x0A0, "IMMR.OUTPUT", 3),
    (0x0A4, "IMMR.SET", 8),
    (0x0A8, "IMMR.CLEAR", 4),
    (0x0B0, "ETMMMD.OUTPUT", 3),
    (0x0B4, "ETMMMD.SET", 8),
    (0x0B8, "ETMMMD.CLEAR", 4),
    (0x0C0, "CCR2.OUTPUT", 3),
    (0x0C4, "CCR2.SET", 8),
    (0x0C8, "CCR2.CLEAR", 4),
    (0x0D0, "DRSR2.OUTPUT", 3),
    (0x0D4, "DRSR2.SET", 8),
    (0x0D8, "DRSR2.CLEAR", 4),
];

/// `SCR`, `SCR.SET`, `SCR.CLEAR` and `CCR`'s.
const SCR: u32 = 0x00;
const SCR_SET: u32 = 0x04;
const SCR_CLEAR: u32 = 0x08;
const CCR: u32 = 0x10;
const CCR_SET: u32 = 0x14;
const CCR_CLEAR: u32 = 0x18;

/// The table is the tool's: each row is a register of that name, reading and writing as its code says (the unused
/// words reserved); nothing else is in the window.
#[test]
fn the_table_is_the_tools() {
    assert_tool_rows(&REGS, &TOOL_ROWS);
    let declared = (0..brain::SIZE).step_by(4).filter(|&o| REGS.slot(o).is_some()).count();
    assert_eq!(declared, TOOL_ROWS.len());
    for r in [Row::Scr, Row::Usbccr, Row::Mcr, Row::Drsr2] {
        assert_eq!(brain::row_of(r.offset()), Some((r as usize, 0)));
    }
}

/// Each row: `SET` sets the bits written, `CLEAR` clears them, `OUTPUT` reads the word and takes a write whole. Only
/// the reads of `SET`/`CLEAR`, which the tool marks write-only, are refused.
#[test]
fn each_row_outputs_sets_and_clears() {
    let mut b = Bench::new("brain-rows").strict();
    let mut d = Brain::new();
    for (k, &(off, name, code)) in TOOL_ROWS.iter().enumerate() {
        if code != 3 {
            continue;
        }
        let v = 0x0101_0000 | k as u32;
        b.wr32(&mut d, off, v);
        b.wr32(&mut d, off + 4, 0x00F0_0000);
        b.wr32(&mut d, off + 8, 0x0001_0000);
        assert_eq!(b.rd32(&mut d, off), (v | 0x00F0_0000) & !0x0001_0000, "{name}");
    }
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    b.rd32(&mut d, SCR_SET);
    b.rd32(&mut d, CCR_CLEAR);
    assert_eq!(b.refused(), (0, 0, 0, 2, 0), "two reads of write-only registers");
}

/// The 6230's clock switch (05.50, the routine copied to on-chip RAM), step by step: each of its waits on `SSR1` ends
/// (bit 29 with `SCR` bit 0, bit 28 with bit 2), and bit 30 reads 1 whatever it holds: from the reset on, as the
/// phone's first versions wait for it before they write a bit of `SCR`.
#[test]
fn the_status_follows_the_control_as_the_clock_switch_waits() {
    let mut b = Bench::new("brain-clock-switch").strict();
    let mut d = Brain::new();
    let ssr = |b: &mut Bench, d: &mut Brain| b.rd32(d, brain::SSR1);
    assert_eq!(ssr(&mut b, &mut d), 1 << 30);
    // the start's own: SET 2, SET 1, then it waits for bit 29 set
    b.wr32(&mut d, SCR_SET, 2);
    b.wr32(&mut d, SCR_SET, 1);
    assert_ne!(ssr(&mut b, &mut d) & (1 << 29), 0);
    // the switch: CLEAR 1, wait for bit 29 clear
    b.wr32(&mut d, SCR_CLEAR, 1);
    assert_eq!(ssr(&mut b, &mut d) & (1 << 29), 0);
    b.wr32(&mut d, SCR_CLEAR, 0x001E_0000);
    b.wr32(&mut d, SCR_CLEAR, 2);
    b.wr32(&mut d, SCR_SET, 0x80);
    // SET 4 first as the start leaves it, then CLEAR 4: wait for bit 28 clear
    b.wr32(&mut d, SCR_SET, 4);
    assert_ne!(ssr(&mut b, &mut d) & (1 << 28), 0);
    b.wr32(&mut d, SCR_CLEAR, 4);
    assert_eq!(ssr(&mut b, &mut d) & (1 << 28), 0);
    // bits 3 and 10 and CCR's 23 and 26 cleared, then set: wait for bit 30 set
    b.wr32(&mut d, SCR_CLEAR, 0x408);
    b.wr32(&mut d, CCR_CLEAR, 0x0480_0000);
    assert_ne!(ssr(&mut b, &mut d) & (1 << 30), 0);
    b.wr32(&mut d, SCR_SET, 0x408);
    b.wr32(&mut d, CCR_SET, 0x0480_0000);
    assert_ne!(ssr(&mut b, &mut d) & (1 << 30), 0);
    // SET 4: wait for bit 28 set; CLEAR 0x80; SET 0x20000; SET 3: wait for bit 29 set
    b.wr32(&mut d, SCR_SET, 4);
    assert_ne!(ssr(&mut b, &mut d) & (1 << 28), 0);
    b.wr32(&mut d, SCR_CLEAR, 0x80);
    b.wr32(&mut d, SCR_SET, 0x0002_0000);
    b.wr32(&mut d, SCR_SET, 3);
    assert_ne!(ssr(&mut b, &mut d) & (1 << 29), 0);
    assert_eq!(b.rd32(&mut d, CCR) & 0x0480_0000, 0x0480_0000);
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    assert_eq!(d.n_status_reads, 9);
}

/// What no reached code waits on reads 0: `SSR1`'s other bits whatever `SCR` holds, and `SSR2`.
#[test]
fn the_unread_status_bits_read_0() {
    let mut b = Bench::new("brain-unread").strict();
    let mut d = Brain::new();
    b.wr32(&mut d, SCR, 0xFFFF_FFFF);
    assert_eq!(b.rd32(&mut d, brain::SSR1) & brain::SSR1_UNREAD, 0);
    assert_eq!(b.rd32(&mut d, brain::SSR1), 0x7000_0000);
    assert_eq!(b.rd32(&mut d, brain::SSR2), 0);
    assert_eq!(brain::SSR1_UNREAD.count_ones(), 29);
    assert_eq!(brain::SSR2_UNREAD, 0xFFFF_FFFF);
}

/// The two DSP starts (05.50) each clear their nibble of `SCR` (the C-DSP's bits 24–27, the A-DSP's 28–31) and set it
/// to 4; the node reads them back.
#[test]
fn the_dsps_window_nibbles() {
    let mut b = Bench::new("brain-dsp").strict();
    let mut d = Brain::new();
    b.wr32(&mut d, SCR_CLEAR, 0x0F00_0000);
    b.wr32(&mut d, SCR_SET, 0x0400_0000);
    assert_eq!((d.dsp_window(Dsp::C), d.dsp_window(Dsp::A)), (4, 0));
    b.wr32(&mut d, SCR_CLEAR, 0xF000_0000);
    b.wr32(&mut d, SCR_SET, 0x4000_0000);
    assert_eq!((d.dsp_window(Dsp::C), d.dsp_window(Dsp::A)), (4, 4));
    assert_eq!(d.output(Row::Scr), 0x4400_0000);
}

/// The 6230's writes before its MMU (05.50, from reset to its MMU on): `CCR` read and written with `0x02002000` or'd
/// in, `AER` ← `0x3F`, `IMMR.SET` ← 2 then 1, `SCR.SET` ← `0x200`. Each is taken and kept.
#[test]
fn the_6230s_writes_before_its_mmu() {
    let mut b = Bench::new("brain-early").strict();
    let mut d = Brain::new();
    let ccr = b.rd32(&mut d, CCR);
    b.wr32(&mut d, CCR, ccr | 0x0200_2000);
    b.wr32(&mut d, Row::Aer.offset(), 0x3F);
    b.wr32(&mut d, Row::Immr.offset() + 4, 2);
    b.wr32(&mut d, Row::Immr.offset() + 4, 1);
    b.wr32(&mut d, SCR_SET, 0x200);
    assert_eq!(
        (
            d.output(Row::Ccr),
            d.output(Row::Aer),
            d.output(Row::Immr),
            d.output(Row::Scr)
        ),
        (0x0200_2000, 0x3F, 3, 0x200)
    );
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// The 6230's idle routine (05.50): `CCR.CLEAR` ← bit 23, then `CCR.SET` ← bit 23. The clear is the MCU's stop, taken
/// once; no other store is (a clear without bit 23, a set, an `OUTPUT` write clearing it), and the stop is no state.
#[test]
fn the_idle_routines_clear_of_bit_23_is_the_mcus_stop() {
    let mut b = Bench::new("brain-mcu-stop").strict();
    let mut d = Brain::new();
    b.wr32(&mut d, CCR, 0x0280_2000);
    b.wr32(&mut d, CCR_CLEAR, 0x0400_0000);
    b.wr32(&mut d, CCR_SET, brain::CCR_MCU_STOP);
    b.wr32(&mut d, CCR, 0x0200_2000);
    assert!(!d.take_mcu_stop(), "no clear of bit 23");
    b.wr32(&mut d, CCR_SET, brain::CCR_MCU_STOP);
    b.wr32(&mut d, CCR_CLEAR, brain::CCR_MCU_STOP);
    assert_eq!(d.output(Row::Ccr) & brain::CCR_MCU_STOP, 0);
    let bytes = save(brain::SECTION.name, &mut d).unwrap();
    assert!(d.take_mcu_stop(), "the stop");
    assert!(!d.take_mcu_stop(), "taken once");
    b.wr32(&mut d, CCR_SET, brain::CCR_MCU_STOP);
    assert_eq!(d.output(Row::Ccr) & brain::CCR_MCU_STOP, brain::CCR_MCU_STOP);
    // a clear whatever the bit held: again, with bit 26 beside it
    b.wr32(&mut d, CCR_CLEAR, brain::CCR_MCU_STOP);
    b.wr32(&mut d, CCR_CLEAR, brain::CCR_MCU_STOP | 0x0400_0000);
    assert!(d.take_mcu_stop());
    // not state: a saved stop is not loaded
    let mut back = Brain::new();
    load(brain::SECTION.name, &mut back, &bytes).unwrap();
    assert!(!back.take_mcu_stop());
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// The section round-trips (`brain`, 13 words and two counts: 68 bytes); the reset clears the words.
#[test]
fn the_section_round_trips() {
    let mut b = Bench::new("brain-section").strict();
    let mut d = Brain::new();
    b.wr32(&mut d, SCR_SET, 0x0400_0201);
    b.wr32(&mut d, Row::Drsr2.offset(), 0x55);
    b.rd32(&mut d, brain::SSR1);
    let bytes = save(brain::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), 13 * 4 + 2 * 8);
    let mut back = Brain::new();
    load(brain::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    back.reset_state();
    assert_eq!(back.out, [0; brain::ROWS]);
}
