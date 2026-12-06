// SPDX-License-Identifier: MPL-2.0

//! The CTSI's device tests: the registered event, the source audit and the call timer.

use super::*;

fn rg_to_edge(f: &mut Fix, e: u64) {
    f.ctx.now = e * T_PERIOD;
    f.tick();
}

#[test]
fn regev_reset_values_and_access() {
    let mut f = Fix::timer("ctsi-regev-reset");
    assert_eq!(f.rd16(ctsi::RETHR), 0xFFFF);
    assert_eq!(f.rd16(ctsi::RETLR), 0x000F);
    assert_eq!(f.rd16(ctsi::DSPGPTR), 0xFFFF);
    assert_eq!(f.rd16(ctsi::SCCHR), 0);
    assert_eq!(f.rd16(ctsi::SCCLR), 0);
    let ro = f.ctx.fx.counters().n_ro_writes;
    f.wr16(ctsi::SCCHR, 0x1234);
    f.wr16(ctsi::SCCLR, 0x5);
    assert_eq!(f.ctx.fx.counters().n_ro_writes, ro + 2);
    assert_eq!(f.rd16(ctsi::SCCHR), 0);
    f.wr16(ctsi::RETHR, 0x0ABC);
    f.wr16(ctsi::RETLR, 0x00F3);
    assert_eq!(f.ctsi.ret, 0x0ABC3);
    assert_eq!(f.rd16(ctsi::RETLR), 0x3);
    assert_eq!(f.ctsi.n_ret_mcu_writes, 2);
    f.wr16(ctsi::DSPGPTR, 0x0000);
    assert_eq!(f.rd16(ctsi::DSPGPTR), 0);
    assert_eq!(f.ctsi.n_gptr_mcu_writes, 1);
    f.ctsi.dsp_write_gptr(0xFFFF);
    assert_eq!(f.rd16(ctsi::DSPGPTR), 0xFFFF);
    f.dsp_write_ret(0x12345);
    assert_eq!(f.rd16(ctsi::RETHR), 0x1234);
    assert_eq!(f.rd16(ctsi::RETLR), 0x5);
    assert_eq!(f.ctsi.n_ret_dsp_writes, 1);
    f.ctsi.reset(ResetKind::PowerOn, &mut f.ctx);
    assert_eq!(f.ctsi.ret, ctsi::RET_RESET);
    assert_eq!(f.ctsi.dspgptr, ctsi::DSPGPTR_RESET);
    assert_eq!(f.ctsi.scc, 0);
}

#[test]
fn regev_scc_counts_the_timer_clock() {
    let mut f = Fix::timer("ctsi-regev-scc");
    let mut bad = 0;
    for e in 1..=400u64 {
        f.ctx.now = e * T_PERIOD;
        let hr = f.rd16(ctsi::SCCHR);
        let lr = f.rd16(ctsi::SCCLR);
        if u64::from(hr) != e >> 4 || u64::from(lr) != e & 0xF {
            bad += 1;
        }
    }
    assert_eq!(bad, 0, "SCC counts one per edge, SCCHR = SCC[19:4], SCCLR = SCC[3:0]");
    let mut g = Fix::timer("ctsi-regev-ratio");
    g.ctx.now = T_PERIOD;
    let scc0 = (u32::from(g.rd16(ctsi::SCCHR)) << 4) | u32::from(g.rd16(ctsi::SCCLR));
    let mtcr0 = g.rd16(ctsi::MTCR);
    g.ctx.now = (1 + 1000 * DIV) * T_PERIOD;
    let scc1 = (u32::from(g.rd16(ctsi::SCCHR)) << 4) | u32::from(g.rd16(ctsi::SCCLR));
    let mtcr1 = g.rd16(ctsi::MTCR);
    assert_eq!(mtcr1.wrapping_sub(mtcr0), 1000);
    assert_eq!(scc1 - scc0, 1000 * ctsi::DIVIDE_9F);
    let units = (scc1 >> 7) - (scc0 >> 7);
    assert_eq!(((units * 0x333) + 0x200) >> 10, 1000);
    let mut w = Fix::timer("ctsi-regev-wrap");
    w.ctx.now = u64::from(ctsi::SCC_MOD - 1) * T_PERIOD;
    assert_eq!(w.rd16(ctsi::SCCHR), 0xFFFF);
    assert_eq!(w.rd16(ctsi::SCCLR), 0xF);
    w.ctx.now = u64::from(ctsi::SCC_MOD) * T_PERIOD;
    assert!(
        w.rd16(ctsi::SCCHR) == 0 && w.rd16(ctsi::SCCLR) == 0,
        "SCC wraps 0xFFFFF -> 0"
    );
}

#[test]
fn regev_arrival_raises_0x407_once() {
    let mut f = Fix::timer("ctsi-regev-match");
    f.wr16(mask_clear(2), 0x0100);
    f.wr16(ctsi::IMMR, 0x0004);
    f.ctx.now = 10 * T_PERIOD;
    let scc = f.dsp_read_scc();
    assert_eq!(scc, 10);
    f.dsp_write_ret(scc + 1000);
    rg_to_edge(&mut f, 1009);
    assert_eq!(f.ctsi.n_regev, 0);
    assert_eq!(f.latched2() & 0x0100, 0);
    assert_ne!(f.ctsi.poll_irq(), ctsi::IRQ_REG_TIME_EVENT);
    rg_to_edge(&mut f, 1010);
    assert_eq!(f.ctsi.n_regev, 1);
    assert_eq!(f.latched2(), 0x0100, "SCC reaching RET latches group 2 bit 8");
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_REG_TIME_EVENT);
    assert_eq!(ctsi::IRQ_REG_TIME_EVENT, 0x407);
    assert!(f.ctsi.irq_active());
    assert_eq!(f.rg_spy(), (1, 1010));
    assert_eq!(f.ctsi.n_match, 0, "the registered event is not the OS tick");
    let (hr, rethr) = (f.rd16(ctsi::SCCHR), f.rd16(ctsi::RETHR));
    assert_eq!(hr, rethr);
    f.wr16(pending(2), 0x0100);
    assert_eq!(f.latched2() & 0x0100, 0);
    assert!(!f.ctsi.irq_active());
    rg_to_edge(&mut f, 1010 + 5000);
    assert_eq!(f.ctsi.n_regev, 1);
    assert_eq!(f.latched2() & 0x0100, 0);
    rg_to_edge(&mut f, 1010 + u64::from(ctsi::SCC_MOD) - 1);
    assert_eq!(f.ctsi.n_regev, 1);
    rg_to_edge(&mut f, 1010 + u64::from(ctsi::SCC_MOD));
    assert_eq!(f.ctsi.n_regev, 2, "a RET nobody rewrites recurs once per SCC lap");
    f.wr16(pending(2), 0x0100);
    let next = (f.ctsi.ret + 300) & ctsi::SCC_MASK;
    f.dsp_write_ret(next);
    rg_to_edge(&mut f, 1010 + u64::from(ctsi::SCC_MOD) + 299);
    assert_eq!(f.ctsi.n_regev, 2);
    rg_to_edge(&mut f, 1010 + u64::from(ctsi::SCC_MOD) + 300);
    assert_eq!(f.ctsi.n_regev, 3);
    assert_eq!(f.latched2(), 0x0100);
    assert_eq!(f.rg_spy().0, 3);
    f.wr16(pending(2), 0x0100);
    let scc = f.dsp_read_scc();
    f.dsp_write_ret(scc);
    rg_to_edge(&mut f, 1010 + u64::from(ctsi::SCC_MOD) + 400);
    assert_eq!(f.ctsi.n_regev, 3, "RET written equal to SCC is a lap away");
    assert_eq!(f.latched2() & 0x0100, 0);
}

#[test]
fn regev_masked_and_other_sources() {
    let mut f = Fix::timer("ctsi-regev-mask");
    f.wr16(ctsi::IMMR, 0x0004);
    f.dsp_write_ret(50);
    rg_to_edge(&mut f, 50);
    assert_eq!(f.ctsi.n_regev, 1);
    assert_eq!(f.latched2(), 0x0100);
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
    assert!(!f.ctsi.irq_active());
    f.wr16(pending(2), 0x0100);
    f.wr16(mask_clear(2), 0x0100);
    assert!(!f.ctsi.irq_active(), "a stale event is gone");
    f.wr16(mask_clear(2), 0x0080);
    let c = f.rd16(ctsi::MTCR);
    f.wr16(ctsi::MTITR, c + 1);
    f.ctx.now += 2 * DIV * T_PERIOD;
    f.tick();
    assert_eq!(f.latched2(), 0x0080);
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_MCU_TIMER);
    assert_eq!(f.ctsi.n_regev, 1);
}

#[test]
fn regev_raise_is_deferred_and_peek_is_pure() {
    let mut f = Fix::timer("ctsi-regev-defer");
    f.dsp_write_ret(64);
    f.ctx.now = 70 * T_PERIOD;
    let hr_peek = f.peek(ctsi::SCCHR) as u16;
    let lr_peek = f.peek(ctsi::SCCLR) as u16;
    assert_eq!(hr_peek, 70 >> 4);
    assert_eq!(lr_peek, 70 & 0xF);
    assert_eq!(f.ctsi.scc_peek(f.ctx.now), 70);
    assert_eq!(f.ctsi.n_regev, 0);
    assert_eq!(f.spy.n_raise, 0);
    assert_eq!(f.peek(ctsi::RETHR), 64 >> 4);
    let posted = f.ctx.fx.counters().n_defer_posted;
    assert_eq!(f.rd16(ctsi::SCCHR), hr_peek);
    assert_eq!(f.ctx.fx.counters().n_defer_posted, posted + 1);
    assert_eq!(f.ctx.fx.counters().n_defer_drained, f.ctx.fx.counters().n_defer_posted);
    assert_eq!(f.spy.n_raise, 1);
    assert_eq!(f.spy.last_src, ctsi::IRQ_REG_TIME_EVENT);
    assert_eq!(
        f.rg_spy(),
        (1, 64),
        "the read's arrival reached on_regevent within the access"
    );
    let mut g = Fix::timer("ctsi-regev-sync-first");
    g.dsp_write_ret(20);
    g.ctx.now = 25 * T_PERIOD;
    g.dsp_write_ret(500);
    assert_eq!(g.rg_spy(), (1, 20), "the port hands out the arrival its sync found");
    assert!(
        g.ctsi.n_regev == 1 && g.latched2() & 0x0100 != 0,
        "a write to RET must not hide an arrival already due"
    );
}

#[test]
fn regev_deep_sleep_arithmetic() {
    let mut f = Fix::timer("ctsi-regev-sleep");
    f.ctx.now = 100 * T_PERIOD;
    let scc = f.dsp_read_scc();
    f.dsp_write_ret(scc + 7713);
    let d = i32::from(f.rd16(ctsi::RETHR) >> 3) - i32::from(f.rd16(ctsi::SCCHR) >> 3);
    let pending = f.rd16(0x0100) & 0x0100 != 0;
    assert!(!pending);
    assert!(d >= 8);
    let ticks = ((d as u32) * 0x333 + 0x200) >> 10;
    assert!((47..=49).contains(&ticks));
    rg_to_edge(&mut f, 100 + 7713 - 800);
    let d = i32::from(f.rd16(ctsi::RETHR) >> 3) - i32::from(f.rd16(ctsi::SCCHR) >> 3);
    assert!(d < 8);
    assert!(d > 0);
}

#[test]
fn audit_bookkeeping() {
    let mut f = Fix::new("ctsi-audit");
    for g in 0..7 {
        assert_eq!(f.ctsi.ever_unmasked[g], 0);
        assert_eq!(f.ctsi.ever_raised[g], 0);
    }
    f.wr16(mask_clear(2), 0x0180);
    f.wr16(mask_set(2), 0x0180);
    f.wr16(mask_clear(0), 0x0004);
    assert_eq!(f.ctsi.ever_unmasked[2], 0x0180);
    assert_eq!(f.ctsi.ever_unmasked[0], 0x0004);
    assert_eq!(f.ctsi.mask[2] & 0x0180, 0x0180);
    f.raise(ctsi::IRQ_MCU_TIMER);
    f.raise(9);
    assert_eq!(f.ctsi.ever_raised[2], 0x0080);
    assert_eq!(f.ctsi.ever_raised[0], 0x0004);
    f.wr16(pending(2), 0x0080);
    assert_eq!(f.ctsi.ever_raised[2], 0x0080, "an ack does not un-raise it");
}

/// The firmware's call-timer word table \[C\]: six system clocks × six system types.
const CT_TABLE: [(u32, [u16; 6]); 6] = [
    (13_000_000, [0x043A, 0x05A3, 0x032B, 0x0658, 0x043A, 0x032B]),
    (9_720_000, [0x0329, 0x0437, 0x025E, 0x04BE, 0x0329, 0x025E]),
    (16_800_000, [0x0577, 0x0749, 0x0419, 0x0833, 0x0577, 0x0419]),
    (9_600_000, [0x031F, 0x0429, 0x0257, 0x04AF, 0x031F, 0x0257]),
    (19_200_000, [0x063F, 0x0854, 0x04AF, 0x095F, 0x063F, 0x04AF]),
    (16_200_000, [0x0545, 0x0707, 0x03F3, 0x07E8, 0x0545, 0x03F3]),
];
const CT_TYPE_BIT: [u16; 6] = [0x40, 0x20, 0x10, 0x08, 0x40, 0x10];

#[test]
fn calltimer_period_is_1ms_everywhere() {
    let mut f = Fix::new("ctsi-ct-table");
    assert_eq!(f.ctsi.set_clock(1_000_000_000, 32_768), Ok(()));
    let mut bad = 0;
    for (hz, words) in CT_TABLE {
        for (c, &word) in words.iter().enumerate() {
            f.ctsi.sys_hz = hz;
            f.ctsi.sssr = CT_TYPE_BIT[c];
            f.ctsi.ctcwcr = word;
            let ns = f.ctsi.call_timer_period();
            if !(999_000..=1_001_000).contains(&ns) {
                bad += 1;
            }
        }
    }
    assert_eq!(bad, 0, "each firmware word is a 1 ms tick at its system clock");
    f.ctsi.sys_hz = 13_000_000;
    f.ctsi.ctcwcr = 0x043A;
    f.ctsi.sssr = 0x0020;
    let ns = f.ctsi.call_timer_period();
    assert!(
        !(999_000..=1_001_000).contains(&ns),
        "the prescaler is keyed on the type"
    );
}

#[test]
fn calltimer_runs_on_cc1_bit11() {
    let mut f = Fix::timer("ctsi-ct-run");
    f.ctsi.sssr = 0x0042;
    assert_eq!(f.rd16(ctsi::CTCWCR), ctsi::CTCWCR_RESET);
    for k in 1..=50u64 {
        f.ctx.now = k * 1000;
        f.tick();
    }
    assert_eq!(f.ctsi.n_ct_ticks, 0);
    assert_eq!(f.latched2() & 0x0001, 0);
    f.wr16(ctsi::CTCWCR, 0x043A);
    f.wr16(pending(2), 0x0001);
    f.wr16(mask_clear(2), 0x0001);
    let t0 = f.ctx.now;
    f.wr16(0x0030, ctsi::CC1_CALL_TIMER);
    assert!(f.ctsi.ct_running);
    let p = f.ctsi.call_timer_period();
    assert_eq!(p, 1083 * 12 * T_MACHINE_HZ / 13_000_000);
    f.ctx.now = t0 + p - 1;
    f.tick();
    assert_eq!(f.ctsi.n_ct_ticks, 0);
    f.ctx.now = t0 + p;
    f.tick();
    assert_eq!(f.ctsi.n_ct_ticks, 1);
    assert_eq!(f.latched2(), 0x0001, "the call timer raises group 2 bit 0");
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_CALL_TIMER);
    f.wr16(pending(2), 0x0001);
    assert_eq!(f.latched2() & 0x0001, 0);
    f.ctx.now = t0 + 2 * p;
    f.tick();
    assert_eq!(f.ctsi.n_ct_ticks, 2);
    f.wr16(mask_set(2), 0x0001);
    f.wr16(0x0032, ctsi::CC1_CALL_TIMER);
    f.wr16(pending(2), 0x0001);
    assert!(!f.ctsi.ct_running);
    f.ctx.now = t0 + 10 * p;
    f.tick();
    assert_eq!(f.ctsi.n_ct_ticks, 2);
    assert_eq!(f.latched2() & 0x0001, 0);
    f.wr16(0x0030, 0x0230);
    assert!(!f.ctsi.ct_running);
    f.wr16(0x0030, ctsi::CC1_CALL_TIMER);
    f.wr16(0x0032, 0x0230);
    assert!(f.ctsi.ct_running);
}
