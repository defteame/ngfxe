// SPDX-License-Identifier: MPL-2.0

//! The interrupt controllers' device tests, against Nokia's register tool's rows for both (ICV, FICV) and the 6230's
//! 05.50.

use ngfxe_device_bench::{Bench, assert_rows, tool_access};
use ngfxe_emu_bus::Slot;
use ngfxe_emu_state::{load, save};
use ngfxe_ip_wd2::icv::{self, BANK, Icv, IcvConfig, NoSuchLine, REGS, reg};

/// The IRQ controller as the register tool lists the "TikuEdge v1.1" device's: `(offset, name, access code)`.
const TOOL_ICV: [(u32, &str, u32); 66] = [
    (0x000, "ICV[0].ID", 3),
    (0x004, "ICV[0].MASK", 3),
    (0x008, "ICV[0].ENABLE", 8),
    (0x00C, "ICV[0].DISABLE", 4),
    (0x010, "ICV[0].ATTN", 1),
    (0x014, "ICV[0].REQUEST", 1),
    (0x018, "ICV[0].TEST", 3),
    (0x01C, "ICV[0].INPUT", 1),
    (0x020, "ICV[0].FORBID", 2),
    (0x024, "ICV[0].PERMIT", 2),
    (0x028, "ICV[0].NESTCOUNT", 3),
    (0x040, "ICV[1].ID", 3),
    (0x044, "ICV[1].MASK", 3),
    (0x048, "ICV[1].ENABLE", 8),
    (0x04C, "ICV[1].DISABLE", 4),
    (0x050, "ICV[1].ATTN", 1),
    (0x054, "ICV[1].REQUEST", 1),
    (0x058, "ICV[1].TEST", 3),
    (0x05C, "ICV[1].INPUT", 1),
    (0x060, "ICV[1].FORBID", 2),
    (0x064, "ICV[1].PERMIT", 2),
    (0x068, "ICV[1].NESTCOUNT", 3),
    (0x080, "ICV[2].ID", 3),
    (0x084, "ICV[2].MASK", 3),
    (0x088, "ICV[2].ENABLE", 8),
    (0x08C, "ICV[2].DISABLE", 4),
    (0x090, "ICV[2].ATTN", 1),
    (0x094, "ICV[2].REQUEST", 1),
    (0x098, "ICV[2].TEST", 3),
    (0x09C, "ICV[2].INPUT", 1),
    (0x0A0, "ICV[2].FORBID", 2),
    (0x0A4, "ICV[2].PERMIT", 2),
    (0x0A8, "ICV[2].NESTCOUNT", 3),
    (0x0C0, "ICV[3].ID", 3),
    (0x0C4, "ICV[3].MASK", 3),
    (0x0C8, "ICV[3].ENABLE", 8),
    (0x0CC, "ICV[3].DISABLE", 4),
    (0x0D0, "ICV[3].ATTN", 1),
    (0x0D4, "ICV[3].REQUEST", 1),
    (0x0D8, "ICV[3].TEST", 3),
    (0x0DC, "ICV[3].INPUT", 1),
    (0x0E0, "ICV[3].FORBID", 2),
    (0x0E4, "ICV[3].PERMIT", 2),
    (0x0E8, "ICV[3].NESTCOUNT", 3),
    (0x100, "ICV[4].ID", 3),
    (0x104, "ICV[4].MASK", 3),
    (0x108, "ICV[4].ENABLE", 8),
    (0x10C, "ICV[4].DISABLE", 4),
    (0x110, "ICV[4].ATTN", 1),
    (0x114, "ICV[4].REQUEST", 1),
    (0x118, "ICV[4].TEST", 3),
    (0x11C, "ICV[4].INPUT", 1),
    (0x120, "ICV[4].FORBID", 2),
    (0x124, "ICV[4].PERMIT", 2),
    (0x128, "ICV[4].NESTCOUNT", 3),
    (0x140, "ICV[5].ID", 3),
    (0x144, "ICV[5].MASK", 3),
    (0x148, "ICV[5].ENABLE", 8),
    (0x14C, "ICV[5].DISABLE", 4),
    (0x150, "ICV[5].ATTN", 1),
    (0x154, "ICV[5].REQUEST", 1),
    (0x158, "ICV[5].TEST", 3),
    (0x15C, "ICV[5].INPUT", 1),
    (0x160, "ICV[5].FORBID", 2),
    (0x164, "ICV[5].PERMIT", 2),
    (0x168, "ICV[5].NESTCOUNT", 3),
];

/// The FIQ controller.
const TOOL_FICV: [(u32, &str, u32); 66] = [
    (0x000, "FICV[0].ID", 3),
    (0x004, "FICV[0].MASK", 3),
    (0x008, "FICV[0].ENABLE", 8),
    (0x00C, "FICV[0].DISABLE", 4),
    (0x010, "FICV[0].ATTN", 1),
    (0x014, "FICV[0].REQUEST", 1),
    (0x018, "FICV[0].TEST", 3),
    (0x01C, "FICV[0].INPUT", 1),
    (0x020, "FICV[0].FORBID", 2),
    (0x024, "FICV[0].PERMIT", 2),
    (0x028, "FICV[0].NESTCOUNT", 3),
    (0x040, "FICV[1].ID", 3),
    (0x044, "FICV[1].MASK", 3),
    (0x048, "FICV[1].ENABLE", 8),
    (0x04C, "FICV[1].DISABLE", 4),
    (0x050, "FICV[1].ATTN", 1),
    (0x054, "FICV[1].REQUEST", 1),
    (0x058, "FICV[1].TEST", 3),
    (0x05C, "FICV[1].INPUT", 1),
    (0x060, "FICV[1].FORBID", 2),
    (0x064, "FICV[1].PERMIT", 2),
    (0x068, "FICV[1].NESTCOUNT", 3),
    (0x080, "FICV[2].ID", 3),
    (0x084, "FICV[2].MASK", 3),
    (0x088, "FICV[2].ENABLE", 8),
    (0x08C, "FICV[2].DISABLE", 4),
    (0x090, "FICV[2].ATTN", 1),
    (0x094, "FICV[2].REQUEST", 1),
    (0x098, "FICV[2].TEST", 3),
    (0x09C, "FICV[2].INPUT", 1),
    (0x0A0, "FICV[2].FORBID", 2),
    (0x0A4, "FICV[2].PERMIT", 2),
    (0x0A8, "FICV[2].NESTCOUNT", 3),
    (0x0C0, "FICV[3].ID", 3),
    (0x0C4, "FICV[3].MASK", 3),
    (0x0C8, "FICV[3].ENABLE", 8),
    (0x0CC, "FICV[3].DISABLE", 4),
    (0x0D0, "FICV[3].ATTN", 1),
    (0x0D4, "FICV[3].REQUEST", 1),
    (0x0D8, "FICV[3].TEST", 3),
    (0x0DC, "FICV[3].INPUT", 1),
    (0x0E0, "FICV[3].FORBID", 2),
    (0x0E4, "FICV[3].PERMIT", 2),
    (0x0E8, "FICV[3].NESTCOUNT", 3),
    (0x100, "FICV[4].ID", 3),
    (0x104, "FICV[4].MASK", 3),
    (0x108, "FICV[4].ENABLE", 8),
    (0x10C, "FICV[4].DISABLE", 4),
    (0x110, "FICV[4].ATTN", 1),
    (0x114, "FICV[4].REQUEST", 1),
    (0x118, "FICV[4].TEST", 3),
    (0x11C, "FICV[4].INPUT", 1),
    (0x120, "FICV[4].FORBID", 2),
    (0x124, "FICV[4].PERMIT", 2),
    (0x128, "FICV[4].NESTCOUNT", 3),
    (0x140, "FICV[5].ID", 3),
    (0x144, "FICV[5].MASK", 3),
    (0x148, "FICV[5].ENABLE", 8),
    (0x14C, "FICV[5].DISABLE", 4),
    (0x150, "FICV[5].ATTN", 1),
    (0x154, "FICV[5].REQUEST", 1),
    (0x158, "FICV[5].TEST", 3),
    (0x15C, "FICV[5].INPUT", 1),
    (0x160, "FICV[5].FORBID", 2),
    (0x164, "FICV[5].PERMIT", 2),
    (0x168, "FICV[5].NESTCOUNT", 3),
];

fn tiku() -> Icv {
    Icv::new(&IcvConfig::tiku())
}

/// The table is the tool's for both controllers: each row is the register of that name in its bank (the instance
/// supplies the controller's name), reading and writing as its code says, except `ATTN`, which the tool marks
/// read-only and the software writes to acknowledge.
#[test]
fn the_table_is_the_tools() {
    for (rows, prefix) in [(&TOOL_ICV, "ICV"), (&TOOL_FICV, "FICV")] {
        assert_rows(&REGS, prefix, rows, |off, code| {
            let (reads, writes) = tool_access(code);
            (reads, writes || off % BANK == reg::ATTN)
        });
    }
    assert_eq!(icv::MAX_BANKS, 6);
    assert_eq!(
        (icv::IRQ_BASE, icv::FIQ_BASE, icv::SIZE),
        (0x0C3A_1000, 0x0C3A_2000, 0x180)
    );
}

/// `ENABLE` sets bits of the enable mask, `DISABLE` clears them, `MASK` reads it and takes a write whole; `ATTN` is
/// the requests that are enabled, `REQUEST` all of them, `INPUT` the levels; the line follows `ATTN`.
#[test]
fn the_enable_mask_and_attn() {
    let mut b = Bench::new("icv-mask").strict();
    let mut c = tiku();
    for bank in 0..6u32 {
        let o = bank * BANK;
        b.wr32(&mut c, o + reg::ENABLE, 0x0000_00FF);
        b.wr32(&mut c, o + reg::DISABLE, 0x0000_000F);
        assert_eq!(b.rd32(&mut c, o + reg::MASK), 0xF0, "bank {bank}");
        c.raise(bank, 3).unwrap();
        c.raise(bank, 4).unwrap();
        assert_eq!(b.rd32(&mut c, o + reg::REQUEST), 0x18);
        assert_eq!(b.rd32(&mut c, o + reg::ATTN), 0x10, "only the enabled request");
        assert_eq!(b.rd32(&mut c, o + reg::INPUT), 0x18);
    }
    assert!(c.line());
    assert_eq!(c.raise(6, 0), Err(NoSuchLine { bank: 6, bit: 0 }));
    assert_eq!(c.raise(0, 32), Err(NoSuchLine { bank: 0, bit: 32 }));
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// The acknowledge as the 6230's handlers make it (the source's bit written to `ATTN` before the source is serviced).
/// An edge line's request clears and is not taken again while the input stays high, so the line drops; it is taken
/// again when the input falls and rises. A level line's request (the node's choice) is taken again at once while its
/// input is high and leaves with the input.
#[test]
fn the_acknowledge_edge_and_level() {
    let mut b = Bench::new("icv-ack").strict();
    let mut cfg = IcvConfig::tiku();
    cfg.edge[0] = !(1 << 26);
    let mut c = Icv::new(&cfg);
    b.wr32(&mut c, reg::ENABLE, 0xFFFF_FFFF);
    // edge (bit 2): acknowledged while high -> gone, the line low
    c.raise(0, 2).unwrap();
    assert!(c.line());
    b.wr32(&mut c, reg::ATTN, 1 << 2);
    assert_eq!(b.rd32(&mut c, reg::ATTN), 0);
    assert_eq!(b.rd32(&mut c, reg::INPUT), 1 << 2, "still high");
    assert!(!c.line(), "a high edge line acknowledged does not request again");
    c.raise(0, 2).unwrap();
    assert_eq!(b.rd32(&mut c, reg::ATTN), 0, "no new edge while high");
    c.lower(0, 2);
    c.raise(0, 2).unwrap();
    assert_eq!(b.rd32(&mut c, reg::ATTN), 1 << 2, "a new rise requests again");
    b.wr32(&mut c, reg::ATTN, 1 << 2);
    // an edge line's request outlives its input
    c.raise(0, 5).unwrap();
    c.lower(0, 5);
    assert_eq!(b.rd32(&mut c, reg::ATTN), 1 << 5, "latched until acknowledged");
    b.wr32(&mut c, reg::ATTN, 1 << 5);
    // level (bit 26, the node's choice): acknowledged while high -> requested again; leaves with the input
    c.raise(0, 26).unwrap();
    b.wr32(&mut c, reg::ATTN, 1 << 26);
    assert_eq!(b.rd32(&mut c, reg::ATTN), 1 << 26, "a high level line requests again");
    assert!(c.line());
    c.lower(0, 26);
    assert_eq!(b.rd32(&mut c, reg::ATTN), 0);
    assert!(!c.line());
    assert_eq!(c.n_acks, 4);
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// The raises counted are the inputs' rises: a line held high and raised again counts once, whether edge or level (the
/// node raises a level line at each look at its lines, so a count of those would follow how often it looks), and again after
/// a fall.
#[test]
fn a_raise_is_counted_at_the_input_s_rise() {
    let mut cfg = IcvConfig::tiku();
    cfg.edge[0] = !(1 << 26);
    let mut c = Icv::new(&cfg);
    for _ in 0..3 {
        c.raise(0, 2).unwrap();
        c.raise(0, 26).unwrap();
    }
    assert_eq!(c.n_raises, 2);
    c.lower(0, 2);
    c.lower(0, 26);
    c.raise(0, 26).unwrap();
    assert_eq!(c.n_raises, 3);
}

/// The nesting (bank 0's, the IRQ handler's): `FORBID` one deeper, `PERMIT` one shallower (a stray one counted, held
/// at 0), `NESTCOUNT` read and set; the line held off while the depth is not 0, as the IRQ entry's own check expects.
#[test]
fn the_nesting_gates_the_line() {
    let mut b = Bench::new("icv-nest").strict();
    let mut c = tiku();
    b.wr32(&mut c, reg::ENABLE, 1);
    c.raise(0, 0).unwrap();
    assert!(c.line());
    b.wr32(&mut c, reg::FORBID, 1);
    b.wr32(&mut c, reg::FORBID, 1);
    assert_eq!(b.rd32(&mut c, reg::NESTCOUNT), 2);
    assert!(!c.line());
    b.wr32(&mut c, reg::PERMIT, 1);
    assert!(!c.line());
    b.wr32(&mut c, reg::PERMIT, 1);
    assert!(c.line());
    b.wr32(&mut c, reg::PERMIT, 1);
    assert_eq!((b.rd32(&mut c, reg::NESTCOUNT), c.n_stray_permits), (0, 1));
    b.wr32(&mut c, reg::FORBID, 1);
    b.wr32(&mut c, reg::NESTCOUNT, 0);
    assert!(c.line(), "the handler's NESTCOUNT <- 0 as it leaves");
    // another bank's count is kept, and gates nothing
    b.wr32(&mut c, BANK + reg::FORBID, 1);
    assert_eq!(b.rd32(&mut c, BANK + reg::NESTCOUNT), 1);
    assert!(c.line());
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// The 6230's start (05.50, from reset to its MMU on) on both controllers: every bank masked, bank 0's and 1's counts
/// cleared, the cascades enabled and a critical section, each taken, the masks as written.
#[test]
fn the_6230s_start() {
    let mut b = Bench::new("icv-start").strict();
    let (mut irq, mut fiq) = (tiku(), tiku());
    for c in [&mut irq, &mut fiq] {
        for bank in 0..6 {
            b.wr32(c, bank * BANK + reg::DISABLE, 0xFFFF_FFFF);
        }
    }
    b.wr32(&mut irq, reg::NESTCOUNT, 0);
    b.wr32(&mut irq, BANK + reg::NESTCOUNT, 0);
    b.wr32(&mut irq, reg::ENABLE, 0x0400_0007);
    b.wr32(&mut fiq, reg::ENABLE, 0x0800_0007);
    b.wr32(&mut irq, 3 * BANK + reg::ENABLE, 0xC000_0000);
    b.wr32(&mut fiq, 3 * BANK + reg::ENABLE, 0xC000_0000);
    b.wr32(&mut irq, reg::FORBID, 1);
    b.wr32(&mut irq, reg::PERMIT, 1);
    b.wr32(&mut fiq, reg::FORBID, 1);
    b.wr32(&mut fiq, reg::PERMIT, 1);
    assert_eq!(
        (irq.mask[0], irq.mask[3], fiq.mask[0], fiq.mask[3]),
        (0x0400_0007, 0xC000_0000, 0x0800_0007, 0xC000_0000)
    );
    assert_eq!((irq.mask[1], fiq.mask[5]), (0, 0));
    assert_eq!((irq.nest[0], fiq.nest[0]), (0, 0));
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// Every row answers under the abort policy; the refused accesses are the reads of the tool's write-only registers and
/// the writes of its read-only ones.
#[test]
fn every_row_answers() {
    let mut b = Bench::new("icv-rows").strict();
    let mut c = tiku();
    let (mut wo, mut ro) = (0, 0);
    for &(off, _, code) in &TOOL_ICV {
        let Some(Slot::Reg(s)) = REGS.slot(off) else {
            unreachable!()
        };
        b.rd32(&mut c, off);
        b.wr32(&mut c, off, 0);
        wo += u64::from(s.read.is_none());
        ro += u64::from(s.write.is_none());
        let _ = code;
    }
    assert_eq!((wo, ro), (24, 12));
    assert_eq!(b.refused(), (0, 0, 0, 24, 12));
}

/// Each instance its own section (`icv`, one copy each): they round-trip apart; the reset keeps the levels.
#[test]
fn the_sections_round_trip_apart() {
    let mut b = Bench::new("icv-section").strict();
    let (mut irq, mut fiq) = (tiku(), tiku());
    b.wr32(&mut irq, reg::ENABLE, 0x0400_0000);
    irq.raise(0, 26).unwrap();
    b.wr32(&mut fiq, 2 * BANK + reg::ENABLE, 3);
    fiq.raise(2, 1).unwrap();
    let (bi, bf) = (
        save(icv::SECTION.name, &mut irq).unwrap(),
        save(icv::SECTION.name, &mut fiq).unwrap(),
    );
    assert_eq!(bi.len(), 6 * 6 * 4 + 3 * 8);
    assert_ne!(bi, bf);
    let mut back = tiku();
    load(icv::SECTION.name, &mut back, &bf).unwrap();
    assert_eq!(back, fiq);
    back.reset_state();
    assert_eq!((back.mask[2], back.input[2], back.attn(2)), (0, 2, 0));
}
