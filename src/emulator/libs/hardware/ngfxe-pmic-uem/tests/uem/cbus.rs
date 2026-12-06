// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the rest of the CBUS surface (the framing, the discovery hook, peek, two instances).

use super::*;

#[test]
fn test_cbus_framing_and_status() {
    let mut b = Bench::new("cbus", 1, false);
    let pc = 0x0134_C170; // the UEMStatusR trace site
    let st = b.cbus_read(1, 0x1F, 16, pc);
    assert_eq!(st & u32::from(STATUS_PWRONX), 0, "key up: bit 1 = 0");
    assert_eq!(st & u32::from(STATUS_CHARGER), 0);
    b.uem[0].power_key(&mut b.ctx, true);
    b.uem[0].set_charger(&mut b.ctx, &mut (), true);
    let st = b.cbus_read(1, 0x1F, 16, pc);
    assert_eq!(st & u32::from(STATUS_PWRONX), u32::from(STATUS_PWRONX));
    assert_eq!(st & u32::from(STATUS_CHARGER), u32::from(STATUS_CHARGER));
    b.uem[0].power_key(&mut b.ctx, false);
    b.uem[0].set_charger(&mut b.ctx, &mut (), false);
    // The CBUS self-test.
    b.cbus_write(0, 1, 0x16, 16, 0xAAA0, pc);
    let back = b.cbus_read(1, 0x16, 16, pc);
    assert_eq!(back & 0xFFF0, 0xAAA0);
    // The security response registers.
    let s1 = b.cbus_read(1, 0x1B, 16, pc);
    let s2 = b.cbus_read(1, 0x1C, 16, pc);
    let s3 = b.cbus_read(1, 0x1D, 16, pc);
    let s4 = b.cbus_read(1, 0x1E, 16, pc);
    assert_ne!(s1 | s2 | s3 | s4, 0, "at least one of SecR1R..SecR4R must be non-zero");
    // A write of 0x1B is CBCtrl3R and leaves SecR1R alone.
    b.cbus_write(0, 1, 0x1B, 16, 0x3400, pc);
    assert_eq!(b.cbus_read(1, 0x1B, 16, pc), s1);
    assert_eq!(b.uem[0].reg[0x1B], 0x3400);
    b.uem[0].secr = SecurityResponse([0x1111, 0x2222, 0x3333, 0x4444]);
    assert_eq!(b.cbus_read(1, 0x1E, 16, pc), 0x4444);
    // 0x00 VersionR: RO, and 0.
    assert_eq!(b.cbus_read(1, 0x00, 16, pc), 0);
    let ro_before = b.ctx.fx.counters().n_ro_writes;
    b.cbus_write(0, 1, 0x00, 16, 0x0190, pc);
    assert_eq!(b.ctx.fx.counters().n_ro_writes, ro_before + 1);
    assert_eq!(b.cbus_read(1, 0x00, 16, pc), 0);
    // Framing: the UEM is device 1 and only device 1.
    let bad = b.uem[0].n_bad_device;
    assert_eq!(b.cbus_read(2, 0x1F, 16, pc), 0);
    assert_eq!(b.uem[0].n_bad_device, bad + 1);
    // MAX_CBUS_REGS is 32; 0x24 is a descriptor index and must be refused.
    let bad = b.uem[0].n_bad_reg;
    assert_eq!(b.cbus_read(1, 0x24, 16, pc), 0);
    assert_eq!(b.uem[0].n_bad_reg, bad + 1);
    // A width the table does not declare is logged, not fatal.
    let wm = b.uem[0].n_width_mismatch;
    b.cbus_write(0, 1, 0x16, 8, 0x1234, pc);
    assert_eq!(b.uem[0].n_width_mismatch, wm + 1);
    assert_eq!(b.cbus_read(1, 0x16, 16, pc), 0x1234);
    let lines = b.lines();
    for want in [
        "[reg] UEMK_EDGE.VersionR (+0x000): wrote 0x00000190 to a read-only register (pc=0x0134C170)",
        "[uem] CBUS read to device 2; this UEM is device 1",
        "[uem] CBUS read to register 0x24; MAX_CBUS_REGS is 32",
        "[uem] CBUS write of UEMIM1R at 8 bits; declared width is 16",
    ] {
        assert!(lines.iter().any(|l| l == want), "missing line {want:?} in {lines:?}");
    }
    b.round_trip_at_end();
}

/// An undeclared register's empty slot is the discovery hook: a read latches an unmodelled abort.
#[test]
fn test_undeclared_register_is_loud() {
    let mut b = Bench::new("discovery", 1, false);
    let pc = 0x0134_D5E8;
    assert_eq!(b.ctx.fx.fault_policy(), FaultPolicy::Abort, "loud by default");
    assert!(b.ctx.fx.pending_abort().is_none());
    assert_eq!(b.ctx.fx.counters().n_unknown_reads, 0);
    let _ = b.cbus_read(1, 0x07, 8, pc); // SUCDR
    assert_eq!(b.ctx.fx.counters().n_unknown_reads, 1);
    let ab = b.ctx.fx.pending_abort().copied().expect("an abort is latched");
    assert!(ab.unmodelled);
    assert_eq!(ab.addr, 0x07 << 1);
    assert_eq!(ab.pc, 0x0134_D5E8);
    assert_eq!(ab.region, "UEMK_EDGE");
    b.round_trip_at_end();
}

/// peek == read over the whole declared file, with nothing perturbed.
#[test]
fn test_peek_matches_read() {
    let mut b = Bench::new("peek", 1, false);
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 7, 41, 3);
    let unknown = b.ctx.fx.counters().n_unknown_reads;
    let wo = b.ctx.fx.counters().n_wo_reads;
    for r in 0..NREGS as u8 {
        if r == 0x07 {
            continue;
        }
        let pk = b.uem[0].peek_at(b.ctx.now, u32::from(r) << 1);
        let rd = b.rd(r, 0x0134_D5E8);
        assert_eq!(pk, rd, "register {r:#04x}");
    }
    assert_eq!(b.ctx.fx.counters().n_unknown_reads, unknown);
    assert_eq!(b.ctx.fx.counters().n_wo_reads, wo);
    b.round_trip_at_end();
}

/// Two UEMs, two machines, one process, different outcomes.
#[test]
fn test_two_uems_one_process() {
    let mut a = Bench::new("machine-a", 2, true);
    let mut c = Bench::new("machine-c", 1, true);
    a.cbus_write(0, 1, 0x12, 8, u32::from(WDR_KICK), PC_WDOG_KICK);
    a.cbus_write(1, 1, 0x12, 8, u32::from(WDR_KICK), PC_WDOG_KICK);
    c.cbus_write(0, 1, 0x12, 8, u32::from(WDR_KICK), PC_WDOG_KICK);
    let mut s = 5u64;
    while s <= 60 {
        a.ctx.now = s * TPS;
        let _ = a.run_due();
        a.cbus_write(0, 1, 0x12, 8, u32::from(WDR_KICK), PC_WDOG_KICK);
        s += 5;
    }
    let _ = c.run_due(); // the second machine's clock never moved
    assert_eq!(a.uem[0].power_mode(), mode::PWR_ON);
    assert_eq!(
        a.uem[1].power_mode(),
        mode::PWR_OFF,
        "the unfed UEM on the SAME machine must starve while its neighbour survives"
    );
    assert_eq!(c.uem[0].power_mode(), mode::PWR_ON);
    assert_eq!(c.ctx.now, 0);
    assert_ne!(a.ctx.now, c.ctx.now, "two machines share a clock");
    assert_eq!(c.uem[0].n_wd_starvations, 0);
    assert_eq!(a.uem[1].n_wd_starvations, 1);
    a.round_trip_at_end();
    c.round_trip_at_end();
}
