// SPDX-License-Identifier: MPL-2.0

//! The CTSI's device tests: the interrupt controller.

use super::*;

#[test]
fn irq_seven_groups() {
    assert_eq!(ctsi::GROUPS, 7);
    assert_eq!(ctsi::BASE, 0x0601_0000);
    assert_eq!(ctsi::SIZE, 0x12E);
    assert_eq!(ctsi::NREGS, 151);
    for (g, &(pnd, set, clr)) in GROUPS.iter().enumerate() {
        let g32 = g as u32;
        assert_eq!(ctsi::imsr(g32), set);
        assert_eq!(ctsi::imcr(g32), clr);
        assert_eq!(ctsi::iidr_off(g32), pnd);
        assert_eq!(reg_name(set), Some(format!("CTSIMCUIMSR{}", g + 1).as_str()));
        assert_eq!(reg_name(clr), Some(format!("CTSIMCUIMCR{}", g + 1).as_str()));
        assert_eq!(reg_name(pnd), Some(format!("CTSIIIDR{}", g + 1).as_str()));
    }
}

/// `Ctsi::quiet_read` answers what a read of an `IIDR` or a `CTSIMCUIMCR` answers, with sources raised and masks
/// moved, and the reads change nothing; any other register has no quiet read.
#[test]
fn irq_quiet_reads_are_the_reads() {
    let mut f = Fix::new("quiet-read");
    for round in 0..3u16 {
        for (g, &(pnd, set, clr)) in GROUPS.iter().enumerate() {
            let (r1, m1) = (f.rd16(pnd), f.rd16(clr));
            assert_eq!(f.ctsi.quiet_read(pnd), Some(r1), "IIDR{} round {round}", g + 1);
            assert_eq!(f.ctsi.quiet_read(clr), Some(m1), "CTSIMCUIMCR{} round {round}", g + 1);
            assert_eq!((f.rd16(pnd), f.rd16(clr)), (r1, m1), "a read moves nothing");
            assert_eq!(f.ctsi.quiet_read(set), None, "CTSIMCUIMSR{}", g + 1);
        }
        // a source raised in each group, a mask moved
        for &id in &[0x003u32, 0x00E, 0x402, 0x411, 0x41A, 0x42A, 0x437] {
            f.raise(id + u32::from(round));
        }
        f.wr16(mask_set(2), 0x0F0F >> round);
        f.wr16(mask_clear(4), 0x00F0 << round);
    }
}

/// A peek of an `IIDR` or a mask (`Ctsi::peek_at`, the debugger's and the inspector's) answers what its read answers,
/// with sources raised and without; `IIDR3`'s includes group 2's four level-high software interrupts.
#[test]
fn irq_peeks_are_the_reads() {
    let mut f = Fix::new("peek");
    for round in 0..2u32 {
        for (g, &(pnd, _, clr)) in GROUPS.iter().enumerate() {
            assert_eq!(f.peek(pnd), u32::from(f.rd16(pnd)), "IIDR{} round {round}", g + 1);
            assert_eq!(
                f.peek(clr),
                u32::from(f.rd16(clr)),
                "CTSIMCUIMCR{} round {round}",
                g + 1
            );
        }
        assert_eq!(
            f.peek(GROUPS[2].0) & u32::from(ctsi::SWINT_MASK),
            u32::from(ctsi::SWINT_MASK)
        );
        for &id in &[0x003u32, 0x402, 0x411, 0x41A, 0x437] {
            f.raise(id + round);
        }
    }
}

#[test]
fn irq_source_table() {
    let cases = [
        (0x000, 0, 11),
        (0x00B, 0, 0),
        (0x00C, 1, 11),
        (0x017, 1, 0),
        (0x400, 2, 15),
        (0x408, 2, 7),
        (0x40F, 2, 0),
        (0x410, 3, 8),
        (0x418, 3, 0),
        (0x419, 4, 15),
        (0x428, 4, 0),
        (0x429, 5, 13),
        (0x434, 5, 2),
        (0x435, 5, 0),
        (0x436, 6, 13),
        (0x443, 6, 0),
    ];
    for (id, g, b) in cases {
        assert_eq!(ctsi::src_lookup(id), Some((g, b)), "{id:#x}");
    }
    assert_eq!(ctsi::src_lookup(MDI_D2M), Some((2, 10)));
    assert_eq!(
        ctsi::src_lookup(0x018),
        None,
        "ids 0x018..0x3FF are not in either table"
    );
    assert_eq!(ctsi::src_lookup(0x3FF), None);
    assert_eq!(
        ctsi::src_lookup(ctsi::IRQ_AMOUNT),
        None,
        "HW_IRQ_AMOUNT is one past the last source"
    );
    assert_eq!(ctsi::IRQ_ID_OFFSET, 0x400);
    assert_eq!(ctsi::IRQ_AMOUNT, 0x444);
    assert_eq!(ctsi::SOURCES_HI + ctsi::SOURCES_LO, 92);
    let n_lo = (0..0x018).filter(|&id| ctsi::src_lookup(id).is_some()).count() as u32;
    let n_hi = (ctsi::IRQ_ID_OFFSET..ctsi::IRQ_AMOUNT)
        .filter(|&id| ctsi::src_lookup(id).is_some())
        .count() as u32;
    assert_eq!((n_lo, n_hi), (ctsi::SOURCES_LO, ctsi::SOURCES_HI));
}

#[test]
fn irq_mask_pair() {
    let mut f = Fix::new("ctsi-mask");
    for g in 0..7 {
        f.wr16(mask_set(g), 0xFFFF);
    }
    for g in 0..7 {
        assert_eq!(f.rd16(mask_set(g)), 0xFFFF);
        assert_eq!(f.rd16(mask_clear(g)), 0x0000, "mask-CLEAR reads back the ENABLE mask");
    }
    f.wr16(mask_clear(2), 0x0080);
    assert_eq!(f.rd16(mask_clear(2)), 0x0080);
    assert_eq!(f.rd16(mask_set(2)), 0xFF7F);
    assert_eq!(
        f.rd16(mask_clear(3)),
        0x0000,
        "unmasking in group 2 must not touch group 3"
    );
    f.wr16(mask_clear(2), 0x8000);
    assert_eq!(f.rd16(mask_clear(2)), 0x8080);
    f.wr16(mask_clear(2), 0x0000);
    assert_eq!(f.rd16(mask_clear(2)), 0x8080);
    f.wr16(mask_set(2), 0x0080);
    assert_eq!(f.rd16(mask_clear(2)), 0x8000);
    f.wr16(mask_set(2), 0x0000);
    assert_eq!(f.rd16(mask_clear(2)), 0x8000);
    for g in 0..7 {
        assert_eq!(!f.rd16(mask_set(g)), f.rd16(mask_clear(g)));
    }
}

#[test]
fn sw_ints_level_high() {
    let mut f = Fix::new("ctsi-swint");
    f.wr16(mask_set(2), 0xFFFF);
    assert_eq!(f.rd16(pending(2)) & ctsi::SWINT_MASK, ctsi::SWINT_MASK);
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
    f.wr16(mask_clear(2), 0x2000);
    assert_eq!(f.ctsi.poll_irq(), 0x402);
    f.wr16(pending(2), 0x2000);
    assert_eq!(f.ctsi.poll_irq(), 0x402, "an ack changes nothing");
    f.wr16(mask_set(2), 0x2000);
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
    assert!(!f.ctsi.fiq_active());
}

#[test]
fn irq_pending_w1c() {
    let mut f = Fix::new("ctsi-pending");
    for g in 0..7 {
        let m = if g == 2 { 0xFFFF ^ ctsi::SWINT_MASK } else { 0xFFFF };
        assert_eq!(f.rd16(pending(g)) & m, 0);
    }
    f.raise(0x408);
    f.raise(0x400);
    f.raise(0x410);
    assert_eq!(f.latched2(), 0x8080);
    assert_eq!(f.rd16(pending(3)), 0x0100);
    assert_eq!(f.ctsi.n_raise, 3);
    f.wr16(pending(2), 0x0080);
    assert_eq!(f.latched2(), 0x8000);
    f.wr16(pending(2), 0x0000);
    assert_eq!(f.latched2(), 0x8000, "a written 0 bit must not clear anything");
    f.wr16(pending(2), 0xFFFF);
    assert_eq!(f.latched2(), 0x0000);
    assert_eq!(f.rd16(pending(3)), 0x0100, "acking group 2 must not touch group 3");
    let before = f.ctsi.n_raise;
    f.raise(0x0500);
    assert_eq!(f.ctsi.n_raise, before);
    assert_eq!(f.spy.unknown, [0x500], "reported and dropped");
    f.raise(0x411);
    assert_eq!(f.rd16(pending(3)), 0x0180);
    f.lower(0x411);
    assert_eq!(f.rd16(pending(3)), 0x0100);
    assert_eq!(f.ctsi.n_lower, 1);
    f.lower(0x0500);
    assert_eq!(f.ctsi.n_lower, 1);
}

#[test]
fn irq_poll_priority() {
    let mut f = Fix::new("ctsi-poll");
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
    f.raise(0x408);
    assert_eq!(
        f.ctsi.poll_irq(),
        ctsi::IRQ_NONE,
        "a masked source must never be polled"
    );
    f.wr16(mask_clear(2), 0x0080);
    assert_eq!(f.ctsi.poll_irq(), 0x408);
    f.raise(0x400);
    f.wr16(mask_clear(2), 0x8000);
    assert_eq!(
        f.ctsi.poll_irq(),
        0x400,
        "within a group the higher bit is the lower id and wins"
    );
    f.raise(0x410);
    f.wr16(mask_clear(3), 0xFFFF);
    assert_eq!(f.ctsi.poll_irq(), 0x400, "a lower group wins");
    f.raise(0x00C);
    f.wr16(mask_clear(1), 0xFFFF);
    assert_eq!(f.ctsi.poll_irq(), 0x400, "groups 0 and 1 never reach the IRQ line");
    assert!(f.ctsi.fiq_active(), "an unmasked group-1 source raises FIQ");
    f.wr16(mask_set(1), 0xFFFF);
    assert_eq!(f.ctsi.poll_irq(), 0x400);
    f.wr16(mask_set(2), 0x8000);
    assert_eq!(f.ctsi.poll_irq(), 0x408);
    f.wr16(mask_set(2), 0x0080);
    assert_eq!(f.ctsi.poll_irq(), 0x410);
    f.wr16(pending(3), 0x0100);
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
}

#[test]
fn irq_master_command() {
    let mut f = Fix::new("ctsi-master");
    assert_eq!(f.rd16(ctsi::IMMCVR), 0);
    f.wr16(ctsi::IMMR, 0x0010);
    f.wr16(ctsi::IMMR, 0x0001);
    assert_eq!(f.rd16(ctsi::IMMCVR), 1);
    assert_eq!(f.ctsi.last_immr_cmd, 0x0001);
    f.raise(0x408);
    f.wr16(ctsi::imcr(2), 0x0080);
    assert_eq!(f.ctsi.poll_irq(), 0x408);
    assert!(!f.ctsi.irq_active(), "gated at depth 1");
    f.wr16(ctsi::IMMR, 0x0008);
    assert!(f.ctsi.irq_active());
    assert_eq!(f.rd16(ctsi::IMMCVR), 0);
    f.wr16(ctsi::IMMR, 0x0010);
    assert!(!f.ctsi.irq_active());
    f.wr16(ctsi::IMMR, 0x0008);
    assert!(f.ctsi.irq_active());
    // nested pushes: an inner pop keeps the line closed
    f.wr16(ctsi::IMMR, 0x0010);
    assert_eq!(f.rd16(ctsi::IMMCVR), 1);
    f.wr16(ctsi::IMMR, 0x0010);
    assert_eq!(f.rd16(ctsi::IMMCVR), 2);
    assert!(!f.ctsi.irq_active());
    f.wr16(ctsi::IMMR, 0x0008);
    assert_eq!(f.rd16(ctsi::IMMCVR), 1);
    assert!(
        !f.ctsi.irq_active(),
        "an inner 0x08 must not re-open the line inside an outer 0x10"
    );
    f.wr16(ctsi::IMMR, 0x0004);
    assert_eq!(f.rd16(ctsi::IMMCVR), 0);
    assert!(f.ctsi.irq_active(), "0x04 opens the line");
    // 0x04 is a reset, counted when it absorbs a depth > 1
    for _ in 0..3 {
        f.wr16(ctsi::IMMR, 0x0010);
    }
    assert_eq!(f.rd16(ctsi::IMMCVR), 3);
    let absorbed = f.ctsi.n_immr_reset_absorbed;
    f.wr16(ctsi::IMMR, 0x0004);
    assert_eq!(f.rd16(ctsi::IMMCVR), 0);
    assert_eq!(f.ctsi.n_immr_reset_absorbed, absorbed + 1);
    assert!(f.ctsi.irq_active());
    assert!(f.ctsi.immcvr_max >= 3);
    // 0x02 is an accepted no-op
    f.wr16(ctsi::IMMR, 0x0010);
    f.wr16(ctsi::IMMR, 0x0002);
    assert_eq!(f.rd16(ctsi::IMMCVR), 1);
    f.wr16(ctsi::IMMR, 0x0008);
    // a pop at depth 0 saturates and is counted [S]
    let stray = f.ctsi.n_immr_stray_pop;
    f.wr16(ctsi::IMMR, 0x0008);
    assert_eq!(f.rd16(ctsi::IMMCVR), 0);
    assert_eq!(f.ctsi.n_immr_stray_pop, stray + 1);
    assert!(f.ctsi.irq_active());
    f.wr16(ctsi::IMMR, 0x0010);
    f.wr16(ctsi::IMMR, 0x0010);
    assert_eq!(f.rd16(ctsi::IMMCVR), 2);
    assert_eq!(f.peek(ctsi::IMMCVR), 2);
    f.wr16(ctsi::IMMR, 0x0004);
    f.wr16(ctsi::IMMR, 0x0010);
    // the FIQ master
    f.wr16(ctsi::FMMR, 0x0008);
    assert_eq!(f.ctsi.last_fmmr_cmd, 0x0008);
    assert!(f.ctsi.fiq_enabled, "0x08 sets the FIQ master enable");
    assert!(!f.ctsi.fiq_active(), "the master enable alone does not make FIQ active");
    f.wr16(ctsi::FMMR, 0x0010);
    assert!(!f.ctsi.fiq_enabled, "0x10 clears the FIQ master enable");
    assert!(!f.ctsi.fiq_active());
    f.wr16(ctsi::IMMR, 0x0008);
    assert!(f.ctsi.irq_active());
    assert_eq!(f.rd16(ctsi::IMMCVR), 0);
    f.wr16(ctsi::IMMR, 0x0010);
    assert!(!f.ctsi.irq_active());
    assert_eq!(f.rd16(ctsi::IMMCVR), 1);
    assert_eq!(f.rd16(ctsi::FMMCVR), 1);
    f.wr16(ctsi::FMMR, 0x0010);
    assert_eq!(f.rd16(ctsi::FMMCVR), 2);
    f.wr16(ctsi::FMMR, 0x0004);
    assert_eq!(f.rd16(ctsi::FMMCVR), 0);
    assert!(f.ctsi.fiq_enabled);
    assert!(!f.ctsi.fiq_active());
    match ctsi::REGS.slot(ctsi::IMMR) {
        Some(Slot::Reg(s)) => {
            assert_eq!(s.name, "CTSIMCUIMMR");
            assert_eq!(s.legal_mask, 0x001F);
            assert_eq!(s.contract, Contract::Warn);
        }
        other => panic!("{other:?}"),
    }
    assert!(f.ctx.fx.pending_abort().is_none());
}

#[test]
fn irq_arr_bit9() {
    let mut f = Fix::new("ctsi-arr");
    f.ctsi.arr = 0xFFFF;
    assert_eq!(f.rd16(ctsi::ARR) & ctsi::ARR_BUSY, 0, "CTSIARR bit 9 latched set");
    assert_eq!(f.rd16(ctsi::ARR), 0xFDFF);
    assert_eq!(ctsi::ARR_BUSY, 0x0200);
    for i in 0..64usize {
        f.wr16(mask_set(i % 7), 1 << (i % 16));
        f.wr16(mask_clear(i % 7), 1 << (i % 16));
        f.wr16(pending(i % 7), 0xFFFF);
        assert_eq!(f.rd16(ctsi::ARR) & ctsi::ARR_BUSY, 0);
    }
    assert_eq!(f.peek(ctsi::ARR) & u32::from(ctsi::ARR_BUSY), 0);
}

#[test]
fn irq_holes_and_unknowns() {
    let mut f = Fix::new("ctsi-holes");
    for off in [0x0072, 0x00B0, 0x0110] {
        assert_eq!(reg_name(off), Some("(reserved)"));
    }
    let n_reserved = (0..ctsi::SIZE)
        .step_by(2)
        .filter(|&o| matches!(ctsi::REGS.slot(o), Some(Slot::Reserved)))
        .count();
    assert_eq!(n_reserved, 33);
    assert!(ctsi::REGS.slot(0x0070).is_none(), "CTSIRTCCR is not in the HLE table");
    assert!(ctsi::REGS.slot(0x00B2).is_none(), "CTSITTR is not in the HLE table");
    assert!(ctsi::REGS.slot(0x0126).is_none());
    assert!(ctsi::REGS.slot(0x012E).is_none());
    assert_eq!(f.ctx.fx.fault_policy(), FaultPolicy::Abort);
    let _ = f.rd16(0x0126);
    assert_eq!(f.ctx.fx.counters().n_unknown_reads, 1);
    let ab = f.ctx.fx.pending_abort().copied().expect("an unmodelled abort");
    assert!(ab.unmodelled);
    assert_eq!(ab.region, "ctsi");
    let (unknown_before, ro_before) = (f.ctx.fx.counters().n_unknown_writes, f.ctx.fx.counters().n_ro_writes);
    f.wr16(0x0072, 0x1234);
    assert_eq!(f.ctx.fx.counters().n_unknown_writes, unknown_before);
    assert_eq!(f.ctx.fx.counters().n_ro_writes, ro_before);
    assert_eq!(f.ctx.fx.counters().n_reserved_access, 1);
}

#[test]
fn irq_deferred_action() {
    let mut f = Fix::new("ctsi-defer");
    f.wr16(ctsi::imcr(2), 0x0080);
    f.wr16(ctsi::IMMR, 0x0008);
    // a peripheral raises from inside its own register write: queued, landed by the time the write returns
    let posted_before = f.ctx.fx.counters().n_defer_posted;
    let cb = f.ctx.fx.enter_callback(true);
    f.ctx.fx.raise(NetId(ctsi::IRQ_MCU_TIMER as u16));
    assert_eq!(
        f.spy.n_raise, 0,
        "an IRQ reached the fabric from inside a device callback"
    );
    assert!(f.ctx.fx.leave_callback(cb));
    f.drain();
    assert_eq!(f.ctx.fx.counters().n_defer_posted, posted_before + 1);
    assert_eq!(f.ctx.fx.counters().n_defer_drained, posted_before + 1);
    assert_eq!(f.spy.n_raise, 1);
    assert_eq!(f.spy.last_src, ctsi::IRQ_MCU_TIMER);
    assert_eq!(
        f.ctsi.poll_irq(),
        ctsi::IRQ_MCU_TIMER,
        "...but it has landed when the write returns"
    );
    assert!(f.ctsi.irq_active());
    assert!(!f.ctx.fx.in_callback());
    // the same raise on the ordinary path acts at once and queues nothing
    f.wr16(pending(2), 0x0080);
    let posted_before = f.ctx.fx.counters().n_defer_posted;
    f.raise(ctsi::IRQ_MCU_TIMER);
    assert_eq!(f.ctx.fx.counters().n_defer_posted, posted_before);
    assert_eq!(f.spy.n_raise, 2);
}
