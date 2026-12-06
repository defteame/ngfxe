// SPDX-License-Identifier: MPL-2.0

//! BRAIN's device tests against the recorded values: the table, the 32-bit path, the abort controller, the MPU, peek,
//! reset, the report and the `upp.brain` round trip.
//!
//! Each check makes one specific wrong model fail: a little-endian decomposition, a halfword-only model, ESIM's reset
//! values, a store-and-read-back MIfAbortIdR, an enforced MPU, a 32-bit path bypassing the table.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::{Device, Rung, Slot};
use ngfxe_emu_core::{FaultPolicy, ResetKind, Width};
use ngfxe_ip_upp::brain::{self, Brain, W32Basis};
use ngfxe_ip_upp::fixture;
use support::bench;

struct F {
    f: Bench,
    brain: Brain,
}

fn fix_init() -> F {
    let mut f = bench("brain");
    // ZERO rather than the default ABORT: several checks deliberately touch holes and unmodelled slots.
    f.cx.fx.set_fault_policy(FaultPolicy::Zero);
    f.pc = 0x013F_1160; // the boot write's site
    F {
        f,
        brain: Brain::new(&fixture::wiring::brain()),
    }
}

impl F {
    fn wr(&mut self, off: u32, size: u8, v: u32) {
        self.f.wr(&mut self.brain, off, size, v);
    }
    fn rd(&mut self, off: u32, size: u8) -> u32 {
        self.f.rd(&mut self.brain, off, size)
    }
}

/// The table's slot at `off`, absent ones included.
fn slot(off: u32) -> Slot<Brain> {
    brain::REGS.slots[(off >> 1) as usize]
}

fn name(off: u32) -> Option<&'static str> {
    brain::REGS.name_at(off)
}

#[test]
fn test_geometry() {
    // The firmware's own access-control table at flash 0x016CC318.
    assert_eq!(brain::BASE, 0x0610_0000);
    assert_eq!(brain::SIZE, 0x20C);
    assert_eq!(brain::NREGS, 262);
    assert_eq!(brain::REGS.slots.len(), brain::NREGS);
    assert_eq!(brain::REGS.name, "BRAIN");
    assert_eq!(Brain::FIDELITY.rung, Rung::L1);
}

#[test]
fn test_table_census() {
    let (mut named, mut reserved, mut absent) = (0u32, 0u32, 0u32);
    let mut absent_off = Vec::new();
    for i in 0..brain::NREGS as u32 {
        match slot(i * 2) {
            Slot::Absent => {
                absent += 1;
                absent_off.push(i * 2);
            }
            Slot::Reserved => reserved += 1,
            Slot::Reg(s) => {
                // Every populated slot knows its own offset.
                assert_eq!(u32::from(s.off), i * 2);
                named += 1;
                assert!(s.read.is_some());
                assert!(s.write.is_some());
                // Bit layouts are unknown for this whole block: no row may declare an L1c contract.
                assert_eq!(s.legal_mask, 0);
            }
        }
    }
    // Nokia's 70 named slots plus the eight Hi/Lo halves of the four inferred 0x06100100 registers.
    assert_eq!(named, 78);
    assert_eq!(reserved, 181);
    // Exactly three absent slots: the offsets other builds are measured writing.
    assert_eq!(absent, 3);
    assert_eq!(absent_off, [0x114, 0x118, 0x11C]);
}

/// Every named slot owns distinct storage: tag everything, then verify everything.
#[test]
fn test_each_named_slot_owns_its_storage() {
    let mut f = fix_init();
    let taggable = |o: u32| {
        matches!(slot(o), Slot::Reg(_))
            && o != brain::ABORTIDR
            && o != brain::ABORTIDR1
            && o != brain::ABORTENR
            && o != brain::ABORTENR1
    };
    let tag = |o: u32| 0x8000 | (o >> 1);
    for off in (0..brain::SIZE).step_by(2) {
        if taggable(off) {
            f.wr(off, 2, tag(off));
        }
    }
    for off in (0..brain::SIZE).step_by(2) {
        if taggable(off) {
            assert_eq!(u32::from(f.brain.reg(off)), tag(off), "+0x{off:03X}");
            assert_eq!(f.rd(off, 2), tag(off), "+0x{off:03X}");
        }
    }
}

#[test]
fn test_names_are_nokias() {
    assert_eq!(name(0x000), Some("MIfMemCtlR"));
    assert_eq!(name(0x002), Some("MIfMemSizeR"));
    assert_eq!(name(0x004), Some("MIfAbortEnR"));
    assert_eq!(name(0x006), Some("MIfAbortEnR1"));
    assert_eq!(name(0x008), Some("MIfAbortIdR"));
    // Absent from cmnregmem.ini; recovered by cross-model differencing.
    assert_eq!(name(0x00A), Some("MIfAbortIdR1"));
    assert_eq!(name(0x016), Some("MIfCh0CountR"));
    assert_eq!(name(0x018), Some("MIfCh0IOHiAdR"));
    assert_eq!(name(0x01A), Some("MIfCh0IOLoAdR"));
    assert_eq!(name(0x030), Some("MIfStartHiR"));
    assert_eq!(name(0x032), Some("MIfStartLoR"));
    assert_eq!(name(0x034), Some("MIfEndHiR"));
    assert_eq!(name(0x036), Some("MIfEndLoR"));
    assert_eq!(name(0x040), Some("MPUStart0HiAdR"));
    assert_eq!(name(0x048), Some("MPUPerm0R"));
    assert_eq!(name(0x0B0), Some("MPUStart7HiAdR"));
    assert_eq!(name(0x0B8), Some("MPUPerm7R"));
    assert_eq!(name(0x200), Some("MIfMatchCtl1R"));
    assert_eq!(name(0x204), Some("MIfStart1HiR"));
    assert_eq!(name(0x20A), Some("MIfEnd1LoR"));
    // The four inferred names [D].
    assert_eq!(name(0x100), Some("MIfCh0Size32HiR"));
    assert_eq!(name(0x104), Some("MIfCh0Count32HiR"));
    assert_eq!(name(0x108), Some("MIfCh1Size32HiR"));
    assert_eq!(name(0x10C), Some("MIfCh1Count32HiR"));
}

#[test]
fn test_reset_values_are_zero_not_esim() {
    let mut f = fix_init();
    for off in (0..brain::SIZE).step_by(2) {
        assert_eq!(f.brain.reg(off), 0, "a register came out of reset non-zero");
    }
    assert_ne!(f.brain.reg(0x000), 0x9599, "MIfMemCtlR took ESIM's [S] reset value");
    assert_ne!(f.brain.reg(0x002), 0x0203, "MIfMemSizeR took ESIM's [S] reset value");
    assert_ne!(f.brain.reg(0x048), 0x0007, "MPUPerm0R took ESIM's [S] reset value");
    assert_ne!(f.brain.reg(0x200), 0x0001, "MIfMatchCtl1R took ESIM's [S] reset value");
    // ESIM marks MIfCh0CountR `illegal`-on-write; access class is [S]: it must not be enforced.
    let ro_before = f.f.cx.fx.counters().n_ro_writes;
    f.wr(0x016, 2, 0xBEEF);
    assert_eq!(f.brain.reg(0x016), 0xBEEF);
    assert_eq!(f.f.cx.fx.counters().n_ro_writes, ro_before);
}

#[test]
fn test_boot_first_write() {
    let mut f = fix_init();
    assert!(!f.brain.any_write);
    // `MIfMemCtlR <- 0x2800`, halfword, flash 0x013F1160, 30/30 images.
    f.wr(brain::MEMCTLR, 2, u32::from(brain::MEMCTLR_BOOT));
    assert!(f.brain.any_write);
    assert_eq!(u32::from(f.brain.first_write_off), brain::MEMCTLR);
    assert_eq!(f.brain.first_write_val, u32::from(brain::MEMCTLR_BOOT));
    assert_eq!(f.brain.first_write_size, 2);
    assert_eq!(f.rd(brain::MEMCTLR, 2), u32::from(brain::MEMCTLR_BOOT));
    // A second write must not move the record.
    f.wr(brain::MEMSIZER, 2, 0xC605);
    assert_eq!(u32::from(f.brain.first_write_off), brain::MEMCTLR);
    assert_eq!(f.brain.reg(brain::MEMSIZER), 0xC605);
}

#[test]
fn test_big_endian_decomposition() {
    let mut f = fix_init();
    // One STR at +0x30, exactly as flash 0x01448DA0 issues it.
    f.wr(brain::STARTR, 4, 0x1234_5678);
    let w = brain::word_reg(brain::STARTR).expect("declared");
    assert_eq!(w.hi, "MIfStartHiR");
    assert_eq!(w.lo, "MIfStartLoR");
    // [addr+0] is bits 31:16.
    assert_eq!(f.brain.reg(0x030), 0x1234);
    assert_eq!(f.brain.reg(0x032), 0x5678);
    assert_eq!(f.rd(brain::STARTR, 4), 0x1234_5678);
    assert_eq!(f.brain.word(brain::STARTR), 0x1234_5678);
    // A word write and the equivalent halfword pair are the same thing.
    let mut g = fix_init();
    g.wr(0x030, 2, 0x1234);
    g.wr(0x032, 2, 0x5678);
    assert_eq!(g.rd(brain::STARTR, 4), 0x1234_5678);
    assert_eq!(g.brain.reg(0x030), f.brain.reg(0x030));
    assert_eq!(g.brain.reg(0x032), f.brain.reg(0x032));
    assert_eq!(f.brain.word_writes, 1);
    assert_eq!(f.brain.word_reads, 1);
    assert_eq!(f.brain.word_undeclared, 0);
}

#[test]
fn test_word_at_00_hits_two_registers() {
    let mut f = fix_init();
    let w = brain::word_reg(0x000).expect("declared");
    assert_eq!(w.hi, "MIfMemCtlR");
    assert_eq!(w.lo, "MIfMemSizeR");
    assert_eq!(w.basis, W32Basis::Corpus);
    f.wr(0x000, 4, 0x2800_C605);
    assert_eq!(f.brain.reg(0x000), 0x2800);
    assert_eq!(f.brain.reg(0x002), 0xC605);
    let a = brain::word_reg(0x008).expect("declared");
    assert_eq!(a.hi, "MIfAbortIdR");
    assert_eq!(a.lo, "MIfAbortIdR1");
}

/// The word sites: the six 04.08 and eight 06.34 word sites each land on a declared 32-bit register, plus the
/// 0x06100100 quad measured in both images.
#[test]
fn test_measured_word_sites_land_on_declared_registers() {
    let mut f = fix_init();
    const SITES: [(u32, u32, &str); 22] = [
        (0x0134_B786, 0x018, "04.08"),
        (0x0134_B78A, 0x01C, "04.08"),
        (0x0134_B7EA, 0x028, "04.08"),
        (0x0134_B7EE, 0x02C, "04.08"),
        (0x0144_8DA0, 0x030, "04.08"),
        (0x0144_8DB6, 0x034, "04.08"),
        (0x0112_1AC4, 0x018, "06.34"),
        (0x0112_1AC8, 0x01C, "06.34"),
        (0x0112_1B2C, 0x028, "06.34"),
        (0x0112_1B30, 0x02C, "06.34"),
        (0x0109_F710, 0x030, "06.34"),
        (0x0109_F726, 0x034, "06.34"),
        (0x0109_F74A, 0x204, "06.34"),
        (0x0109_F760, 0x208, "06.34"),
        (0x0134_B7B2, 0x100, "04.08"),
        (0x0134_B874, 0x104, "04.08"),
        (0x0134_B806, 0x108, "04.08"),
        (0x0134_B880, 0x10C, "04.08"),
        (0x0112_1AEE, 0x100, "06.34"),
        (0x0112_1BB8, 0x104, "06.34"),
        (0x0112_1B48, 0x108, "06.34"),
        (0x0112_1BC4, 0x10C, "06.34"),
    ];
    let (mut n0408, mut n0634) = (0, 0);
    for (pc, off, img) in SITES {
        assert!(
            brain::word_reg(off).is_some(),
            "a measured word site is not a declared 32-bit register"
        );
        if img.as_bytes()[1] == b'4' {
            n0408 += 1;
        } else {
            n0634 += 1;
        }
        f.f.pc = pc;
        let undecl = f.brain.word_undeclared;
        f.wr(off, 4, 0xA5A5_5A5A);
        assert_eq!(f.rd(off, 4), 0xA5A5_5A5A);
        assert_eq!(f.brain.word_undeclared, undecl);
    }
    assert_eq!(n0408, 6 + 4);
    assert_eq!(n0634, 8 + 4);
    assert_eq!(f.brain.word_undeclared, 0);
}

#[test]
fn test_word_reg_table_agrees_with_the_register_table() {
    let w = &brain::WORD_REGS;
    assert_eq!(w.len(), 15);
    let (mut measured_both, mut plan_only) = (0, 0);
    for (i, r) in w.iter().enumerate() {
        let off = u32::from(r.off);
        assert_eq!(off & 3, 0);
        assert!(off + 4 <= brain::SIZE);
        if i > 0 {
            assert!(r.off > w[i - 1].off);
        }
        // The cross-check: the pair of names are the two register-table slots it decomposes into.
        assert_eq!(Some(r.hi), name(off));
        assert_eq!(Some(r.lo), name(off + 2));
        // The rows are distinct (sorted strictly above), so the value is the row
        assert_eq!(brain::word_reg(off), Some(r));
        match r.basis {
            W32Basis::MeasuredBoth => measured_both += 1,
            W32Basis::PlanOnly => plan_only += 1,
            _ => {}
        }
    }
    assert_eq!(measured_both, 10);
    // Exactly one row rests on the older register list alone, and it is +0x04.
    assert_eq!(plan_only, 1);
    assert_eq!(brain::word_reg(0x004).map(|r| r.basis), Some(W32Basis::PlanOnly));
    // Offsets that are not declared 32-bit.
    for off in [0x010, 0x014, 0x040, 0x200] {
        assert!(brain::word_reg(off).is_none());
    }
}

#[test]
fn test_undeclared_word_is_reported_not_silent() {
    let mut f = fix_init();
    // +0x24 and +0x26 are both named registers; the pair is not a declared 32-bit register.
    f.wr(0x024, 4, 0x1111_2222);
    assert_eq!(f.brain.word_undeclared, 1);
    assert_eq!(f.brain.reg(0x024), 0x1111);
    assert_eq!(f.brain.reg(0x026), 0x2222);
    // Reported, not faulted.
    assert!(f.f.cx.fx.pending_abort().is_none());
    assert_eq!(f.f.cx.fx.counters().n_unknown_writes, 0);
    let lines = f.f.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("[brain] +0x024: 32-bit"), "{lines:?}");
    // An unaligned word access is counted separately from an undeclared one.
    assert_eq!(f.brain.word_unaligned, 0);
    f.wr(0x002, 4, 0x3333_4444);
    assert_eq!(f.brain.word_unaligned, 1);
    assert_eq!(f.brain.word_undeclared, 2);
    assert_eq!(f.brain.reg(0x002), 0x3333);
    // +0x004 is MIfAbortEnR, a set/clear pair: 0x4444 sets and clears bits 2 and 6 at once, and the set wins.
    assert_eq!(f.brain.reg(0x004), 0x0044);
}

#[test]
fn test_word_access_spanning_a_hole_reports_it() {
    let mut f = fix_init();
    // +0x10 is MIfCh0CtlR and +0x12 a hole Nokia's own map declares empty.
    let res_before = f.f.cx.fx.counters().n_reserved_access;
    f.wr(0x010, 4, 0x009A_0000);
    assert_eq!(f.brain.word_undeclared, 1);
    assert_eq!(f.f.cx.fx.counters().n_reserved_access, res_before + 1);
    assert_eq!(f.brain.reg(0x010), 0x009A);
    // The hole absorbed nothing: a reserved slot has no storage.
    assert_eq!(f.brain.reg(0x012), 0);
}

#[test]
fn test_mpu_is_backed_not_enforced() {
    let mut f = fix_init();
    assert_eq!(f.brain.mpu_accesses, 0);
    // Region 0 denies everything and the machine keeps going; the MPU's Hi/Lo pairs are not declared 32-bit.
    f.wr(0x040, 4, 0x0000_0000);
    f.wr(0x044, 4, 0xFFFF_FFFF);
    assert_eq!(f.brain.word_undeclared, 2);
    assert!(brain::word_reg(0x040).is_none());
    f.wr(0x048, 2, 0x0000);
    assert_eq!(f.brain.reg(0x044), 0xFFFF);
    assert_eq!(f.brain.reg(0x046), 0xFFFF);
    assert_eq!(f.rd(0x048, 2), 0);
    assert!(f.f.cx.fx.pending_abort().is_none());
    // Two word writes = four halves, plus one write and one read of MPUPerm0R.
    assert_eq!(f.brain.mpu_accesses, 6);
    // Every region is storage, including the last one.
    f.wr(0x0B8, 2, 0x0005);
    assert_eq!(f.brain.reg(0x0B8), 0x0005);
}

/// Pending abort bits set from the memory interface's side, as the silicon would (`MIfAbortIdR`, or `MIfAbortIdR1`).
fn abort_set(b: &mut Brain, second: bool, bits: u16) {
    let off = if second { brain::ABORTIDR1 } else { brain::ABORTIDR };
    b.r[(off >> 1) as usize] |= bits;
}

#[test]
fn test_abort_write_1_to_clear() {
    let mut f = fix_init();
    f.wr(brain::ABORTENR, 2, 0x001E);
    f.wr(brain::ABORTENR1, 2, 0x0005);
    assert_eq!(f.rd(brain::ABORTENR, 2), 0x001E);
    assert_eq!(f.rd(brain::ABORTENR1, 2), 0x0005);
    // Ten abort ids pending, set from the hardware side (no bus-abort source is wired in the machine: the test sets
    // the pending word itself).
    abort_set(&mut f.brain, false, 0x03FF);
    assert_eq!(f.rd(brain::ABORTIDR, 2), 0x03FF);
    assert_eq!(f.brain.abort_clears, 0);
    // Write 1s: those bits clear, the others do not.
    f.wr(brain::ABORTIDR, 2, 0x0001);
    assert_eq!(f.rd(brain::ABORTIDR, 2), 0x03FE);
    assert_eq!(f.brain.abort_clears, 1);
    // The discriminator: a store-and-read-back model zeroes the pending word here.
    f.wr(brain::ABORTIDR, 2, 0x0000);
    assert_eq!(f.rd(brain::ABORTIDR, 2), 0x03FE);
    assert_eq!(f.brain.abort_clears, 1);
    // The read-then-write-back the firmware issues (04.08 flash 0x01446D84).
    let pending = f.rd(brain::ABORTIDR, 2);
    f.wr(brain::ABORTIDR, 2, pending);
    assert_eq!(f.rd(brain::ABORTIDR, 2), 0);
    // The 32-bit form clears both halves in one access, big-endian.
    abort_set(&mut f.brain, false, 0x00F0);
    abort_set(&mut f.brain, true, 0x0003);
    assert_eq!(f.rd(brain::ABORTIDR, 4), 0x00F0_0003);
    f.wr(brain::ABORTIDR, 4, 0x0010_0001);
    assert_eq!(f.brain.reg(brain::ABORTIDR), 0x00E0);
    assert_eq!(f.brain.reg(brain::ABORTIDR1), 0x0002);
}

/// The firmware's own sequence: a plain latch would leave EnR = 0x0004 after the first bracket.
#[test]
fn test_abort_enables_are_set_clear_pairs() {
    let mut f = fix_init();
    f.wr(brain::ABORTENR, 2, 0x001E);
    f.wr(brain::ABORTENR1, 2, 0x0005);
    assert_eq!(f.rd(brain::ABORTENR, 2), 0x001E);
    assert_eq!(f.rd(brain::ABORTENR1, 2), 0x0005);
    f.wr(brain::ABORTENR, 2, 0x0400); // disable(5)
    assert_eq!(f.rd(brain::ABORTENR, 2), 0x001A);
    f.wr(brain::ABORTIDR, 2, 0x0004); // ack(5)
    f.wr(brain::ABORTENR, 2, 0x0004); // enable(5)
    assert_eq!(f.rd(brain::ABORTENR, 2), 0x001E); // all back
    // A 32-bit write reaches both registers, big-endian.
    f.wr(brain::ABORTENR, 4, 0x0200_0100);
    assert_eq!(f.rd(brain::ABORTENR, 2), 0x001C);
    assert_eq!(f.rd(brain::ABORTENR1, 2), 0x0004);
    // The fatal path: everything off.
    f.wr(brain::ABORTENR, 2, 0xFF00);
    f.wr(brain::ABORTENR1, 2, 0xFF00);
    assert_eq!(f.rd(brain::ABORTENR, 2), 0);
    assert_eq!(f.rd(brain::ABORTENR1, 2), 0);
}

#[test]
fn test_discovery_hook_and_reserved_holes() {
    let mut f = fix_init();
    // A declared hole: louder than an unknown offset, and counted apart.
    let res0 = f.f.cx.fx.counters().n_reserved_access;
    let _ = f.rd(0x03C, 2);
    f.wr(0x03C, 2, 0x1234);
    let c = f.f.cx.fx.counters();
    assert_eq!(c.n_reserved_access, res0 + 2);
    assert_eq!(c.n_unknown_reads, 0);
    assert_eq!(c.n_unknown_writes, 0);
    // An absent slot: the hook.
    let _ = f.rd(0x114, 2);
    assert_eq!(f.f.cx.fx.counters().n_unknown_reads, 1);
    // A word write at +0x118 straddles an absent slot and a reserved one: three facts, three counters.
    let res1 = f.f.cx.fx.counters().n_reserved_access;
    f.wr(0x118, 4, 0xDEAD_BEEF);
    let c = f.f.cx.fx.counters();
    assert_eq!(c.n_unknown_writes, 1); // +0x118
    assert_eq!(c.n_reserved_access, res1 + 1); // +0x11A
    assert_eq!(f.brain.word_undeclared, 1);
    // Under the default abort policy that same access is a hard fault.
    let mut g = fix_init();
    g.f.cx.fx.set_fault_policy(FaultPolicy::Abort);
    let _ = g.rd(0x11C, 2);
    assert!(g.f.cx.fx.pending_abort().is_some());
}

#[test]
fn test_peek_is_side_effect_free() {
    let mut f = fix_init();
    f.wr(brain::ENDR, 4, 0x0300_FFFF);
    f.wr(0x048, 2, 0x0007);
    let (reads, words, mpu) = (f.brain.reads, f.brain.word_reads, f.brain.mpu_accesses);
    assert_eq!(f.brain.peek(brain::ENDR, Width::W32), Some(0x0300_FFFF));
    assert_eq!(f.brain.peek(brain::ENDR, Width::W16), Some(0x0300));
    // Peeking the MPU must not move its counter either.
    assert_eq!(f.brain.peek(0x048, Width::W16), Some(0x0007));
    assert_eq!(f.brain.reads, reads);
    assert_eq!(f.brain.word_reads, words);
    assert_eq!(f.brain.mpu_accesses, mpu);
    // Out of range is 0, never a read past the array.
    assert_eq!(f.brain.reg(brain::SIZE), 0);
    assert_eq!(f.brain.reg(0xFFFF_FFFF), 0);
}

#[test]
fn test_reset_clears_registers_but_not_counters() {
    let mut f = fix_init();
    f.wr(brain::MEMCTLR, 2, u32::from(brain::MEMCTLR_BOOT));
    f.wr(brain::STARTR, 4, 0x0300_0000);
    f.wr(0x048, 2, 0x0001);
    let (writes, mpu) = (f.brain.writes, f.brain.mpu_accesses);
    assert!(writes > 0);
    assert!(mpu > 0);
    f.brain.reset(ResetKind::PowerOn, &mut f.f.cx);
    // Silicon state goes back to its reset value...
    assert_eq!(f.brain.reg(brain::MEMCTLR), 0);
    assert_eq!(f.brain.word(brain::STARTR), 0);
    assert!(!f.brain.any_write);
    // ...but the accounting belongs to the run.
    assert_eq!(f.brain.writes, writes);
    assert_eq!(f.brain.mpu_accesses, mpu);
    // PURX and BLOCK are the same thing here.
    f.wr(brain::MEMCTLR, 2, 0x1234);
    f.brain.reset(ResetKind::Purx, &mut f.f.cx);
    assert_eq!(f.brain.reg(brain::MEMCTLR), 0);
}

/// Two instances share one const table and no state.
#[test]
fn test_init_two_instances_one_table() {
    let mut a = fix_init();
    let b = fix_init();
    a.wr(brain::MEMCTLR, 2, 0x2800);
    assert_eq!(a.brain.reg(brain::MEMCTLR), 0x2800);
    assert_eq!(b.brain.reg(brain::MEMCTLR), 0, "instances share no state");
}

/// The discovery report's format, then the section round trip.
#[test]
fn test_report_and_state_roundtrip() {
    let mut f = fix_init();
    f.wr(brain::MEMCTLR, 2, u32::from(brain::MEMCTLR_BOOT));
    f.wr(brain::STARTR, 4, 0x0300_0000);
    let mut s = String::new();
    f.brain.report(&mut s).unwrap();
    assert_eq!(
        s,
        "brain: 0x06100000 0x20C  r=0 w=2 (word r=0 w=1)\n\
         \x20 first write: +0x000 <- 0x00002800 (16-bit)  == the boot write\n\
         \x20 MPU accesses 0 (predicted 0)  undeclared-width words 0  byte accesses 0  unaligned words 0\n\
         \x20 abort W1C clears 0\n"
    );
    let mut twin = Brain::new(&fixture::wiring::brain());
    round_trip("upp.brain", &mut f.brain, &mut twin);
    assert_eq!(twin.word(brain::STARTR), 0x0300_0000);
    assert!(twin.any_write);
}
