// SPDX-License-Identifier: MPL-2.0

//! The CTSI's device tests: the MCU timer.

use super::*;

#[test]
fn timer_clock_is_a_parameter() {
    let mut f = Fix::new("ctsi-clock");
    assert_eq!(ctsi::TIMER_INPUT_HZ_DEFAULT, 32_768);
    assert_eq!(ctsi::PRESCALER_9F, 0x009F);
    assert_eq!(ctsi::DIVIDE_9F, 160);
    assert_eq!(f.ctsi.set_clock(T_MACHINE_HZ, T_INPUT_HZ), Ok(()));
    assert_eq!(u64::from(f.ctsi.input_period), T_PERIOD);
    assert!(f.ctsi.set_clock(1000, 32_768).is_err());
    assert!(f.ctsi.set_clock(T_MACHINE_HZ, 0).is_err());
    assert_eq!(u64::from(f.ctsi.input_period), T_PERIOD, "unchanged by a refusal");
    f.reset();
    assert_eq!(u64::from(f.ctsi.input_period), T_PERIOD);
    assert_eq!(f.ctsi.mtplr, ctsi::MTPLR_RESET_DEFAULT);
    assert_eq!(f.ctsi.mtpcr, 0);
}

#[test]
fn timer_can_wait_for_a_guest_reload_after_reset() {
    let mut f = Fix::timer("ctsi-timer-start-on-reload");
    let mut config = ctsi::CtsiConfig::machine(T_MACHINE_HZ);
    config.timer_hz = T_INPUT_HZ;
    config.timer_start_on_reload = true;
    f.ctsi = Ctsi::build(&config, 0).unwrap();
    f.ctx.now = 2 * DIV * T_PERIOD;
    assert_eq!(f.rd16(ctsi::MTCR), 0);
    f.wr16(ctsi::MTPLR, 3);
    f.wr16(ctsi::MTITR, 1);
    assert_eq!(f.rd16(ctsi::MTPCR), 3);
    f.ctx.now += 3 * T_PERIOD;
    assert_eq!(f.rd16(ctsi::MTCR), 0);
    f.ctx.now += T_PERIOD;
    assert_eq!(f.rd16(ctsi::MTCR), 1);
    assert_eq!(f.ctsi.n_match, 1);
    f.reset();
    f.ctx.now += 2 * DIV * T_PERIOD;
    assert_eq!(f.rd16(ctsi::MTCR), 0);
}

#[test]
fn timer_prescaler_divides_by_160() {
    let mut f = Fix::timer("ctsi-timer-160");
    let (mut mismatches, mut seen_reload, mut seen_zero) = (0, 0, 0);
    for e in 1..=400u64 {
        f.ctx.now = e * T_PERIOD;
        let pcnt = f.rd16(ctsi::MTPCR);
        let cnt = f.rd16(ctsi::MTCR);
        let want_pcnt = (u64::from(ctsi::PRESCALER_9F) - (e - 1) % DIV) as u16;
        let want_cnt = (1 + (e - 1) / DIV) as u16;
        if pcnt != want_pcnt || cnt != want_cnt {
            mismatches += 1;
        }
        if pcnt == ctsi::PRESCALER_9F {
            seen_reload += 1;
        }
        if pcnt == 0 {
            seen_zero += 1;
        }
    }
    assert_eq!(
        mismatches, 0,
        "MTPCR counts down and reloads, MTCR advances once per reload (the calibration's timer)"
    );
    assert_eq!((seen_reload, seen_zero), (3, 2));
    assert_eq!(f.ctsi.n_input_edges, 400);
    assert_eq!(f.ctsi.n_mtcr_incs, 3);
    let mut g = Fix::timer("ctsi-timer-160-points");
    g.ctx.now = T_PERIOD;
    assert_eq!(g.rd16(ctsi::MTPCR), 0x009F);
    assert_eq!(g.rd16(ctsi::MTCR), 1);
    g.ctx.now = 160 * T_PERIOD;
    assert_eq!(g.rd16(ctsi::MTPCR), 0, "MTPCR takes the value 0");
    assert_eq!(g.rd16(ctsi::MTCR), 1);
    g.ctx.now = 161 * T_PERIOD;
    assert_eq!(g.rd16(ctsi::MTPCR), 0x009F);
    assert_eq!(g.rd16(ctsi::MTCR), 2);
    assert_eq!(g.ctsi.n_input_edges, 161);
    assert_eq!(g.ctsi.n_mtcr_incs, 2);
    let ro_before = g.ctx.fx.counters().n_ro_writes;
    g.wr16(ctsi::MTPCR, 0x1234);
    g.wr16(ctsi::MTCR, 0x1234);
    assert_eq!(g.ctx.fx.counters().n_ro_writes, ro_before + 2);
    assert_eq!(g.rd16(ctsi::MTCR), 2);
}

#[test]
fn timer_counter_wraps_at_ffff() {
    let mut f = Fix::timer("ctsi-timer-wrap");
    let edge_ffff = 1 + 0xFFFE * DIV;
    f.ctx.now = edge_ffff * T_PERIOD;
    assert_eq!(f.rd16(ctsi::MTCR), 0xFFFF);
    assert_eq!(f.ctsi.n_mtcr_incs, 0xFFFF);
    let edge_wrap = 1 + 0xFFFF * DIV;
    f.ctx.now = edge_wrap * T_PERIOD;
    assert_eq!(f.rd16(ctsi::MTCR), 0x0000, "MTCR wraps 0xFFFF -> 0x0000");
    assert_eq!(f.ctsi.n_mtcr_incs, 0x10000);
    f.ctx.now = (edge_wrap + DIV) * T_PERIOD;
    assert_eq!(f.rd16(ctsi::MTCR), 0x0001);
}

#[test]
fn timer_match_raises_group2_bit7() {
    let mut f = Fix::timer("ctsi-timer-match");
    f.wr16(mask_clear(2), 0x0080);
    f.wr16(ctsi::IMMR, 0x0008);
    f.ctx.now = T_PERIOD;
    let base = f.rd16(ctsi::MTCR);
    assert_eq!(base, 1);
    f.wr16(ctsi::MTITR, base + 4);
    assert_eq!(f.rd16(ctsi::MTITR), 5);
    f.ctx.now = (1 + 3 * DIV) * T_PERIOD;
    f.tick();
    assert_eq!(f.rd16(ctsi::MTCR), 4);
    assert_eq!(f.ctsi.n_match, 0);
    assert_eq!(f.latched2(), 0);
    f.ctx.now = (1 + 4 * DIV) * T_PERIOD;
    f.tick();
    assert_eq!(f.rd16(ctsi::MTCR), 5);
    assert_eq!(f.ctsi.n_match, 1);
    assert_eq!(f.latched2(), 0x0080, "a match raises group 2 bit 7");
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_MCU_TIMER);
    assert_eq!(ctsi::IRQ_MCU_TIMER, 0x408);
    assert!(f.ctsi.irq_active());
    assert_eq!(pending(2), 0x0100);
    f.wr16(0x0100, 0x0080);
    assert_eq!(f.latched2(), 0);
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
    assert!(!f.ctsi.irq_active());
    f.ctx.now = (1 + 6 * DIV) * T_PERIOD;
    f.tick();
    assert_eq!(f.ctsi.n_match, 1, "an un-reprogrammed match does not re-fire");
    assert_eq!(f.latched2(), 0);
    let now_cnt = f.rd16(ctsi::MTCR);
    f.wr16(ctsi::MTITR, now_cnt + 1);
    f.ctx.now = (1 + 7 * DIV) * T_PERIOD;
    f.tick();
    assert_eq!(f.ctsi.n_match, 2);
    assert_eq!(f.latched2(), 0x0080);
}

#[test]
fn timer_match_raise_is_deferred() {
    let mut f = Fix::timer("ctsi-timer-defer");
    f.wr16(mask_clear(2), 0x0080);
    f.ctx.now = T_PERIOD;
    let m = f.rd16(ctsi::MTCR) + 2;
    f.wr16(ctsi::MTITR, m);
    f.ctx.now = (1 + 3 * DIV) * T_PERIOD;
    let posted_before = f.ctx.fx.counters().n_defer_posted;
    let raises_before = f.spy.n_raise;
    let v = f.rd16(ctsi::MTCR);
    assert_eq!(v, 4);
    assert_eq!(
        f.ctx.fx.counters().n_defer_posted,
        posted_before + 1,
        "the timer raise was not queued inside the read"
    );
    assert_eq!(f.ctx.fx.counters().n_defer_drained, f.ctx.fx.counters().n_defer_posted);
    assert_eq!(f.spy.n_raise, raises_before + 1);
    assert_eq!(f.spy.last_src, ctsi::IRQ_MCU_TIMER);
    assert_eq!(f.latched2(), 0x0080);
    f.wr16(pending(2), 0x0080);
    let m = f.rd16(ctsi::MTCR) + 1;
    f.wr16(ctsi::MTITR, m);
    let posted_before = f.ctx.fx.counters().n_defer_posted;
    f.ctx.now += DIV * T_PERIOD;
    f.tick();
    assert_eq!(
        f.ctx.fx.counters().n_defer_posted,
        posted_before,
        "the tick queues nothing"
    );
    assert_eq!(f.spy.n_raise, raises_before + 2);
    assert_eq!(f.latched2(), 0x0080);
}

#[test]
fn timer_peek_is_side_effect_free() {
    let mut f = Fix::timer("ctsi-timer-peek");
    f.wr16(mask_clear(2), 0x0080);
    f.ctx.now = T_PERIOD;
    let m = f.rd16(ctsi::MTCR) + 2;
    f.wr16(ctsi::MTITR, m);
    f.ctx.now = (1 + 5 * DIV) * T_PERIOD;
    let mtcr_peek = f.peek(ctsi::MTCR) as u16;
    let mtpcr_peek = f.peek(ctsi::MTPCR) as u16;
    assert_eq!(mtcr_peek, 6);
    assert_eq!(mtpcr_peek, 0x009F);
    assert_eq!(f.ctsi.n_match, 0);
    assert_eq!(f.ctsi.n_input_edges, 1, "still where the write left it");
    assert_eq!(f.latched2(), 0);
    assert_eq!(f.rd16(ctsi::MTCR), mtcr_peek);
    assert_eq!(f.ctsi.n_match, 1);
    assert_eq!(f.latched2(), 0x0080);
    // the peek of IIDR3 is its read's: the latch with the four level-high software interrupts
    assert_eq!(f.peek(0x0100), 0x0080 | u32::from(ctsi::SWINT_MASK));
    assert_eq!(f.latched2(), 0x0080);
}

/// The firmware's calibration loops, transcribed.
struct Cal {
    zero_model: bool,
    t_read: u64,
    t_delay31: u64,
    t_delay0: u64,
    spilled_r3: u32,
    n_loop1: u32,
    n_loop2: u32,
    n_loop3: u32,
    s_final: u32,
    hung: bool,
}

const CAL_HANG_BUDGET: u32 = 1_000_000;

impl Cal {
    fn new(zero_model: bool) -> Cal {
        Cal {
            zero_model,
            t_read: 8,
            t_delay31: 32,
            t_delay0: 24,
            spilled_r3: 0x1234,
            n_loop1: 0,
            n_loop2: 0,
            n_loop3: 0,
            s_final: 0,
            hung: false,
        }
    }

    fn rd(&self, f: &mut Fix, off: u32) -> u16 {
        f.ctx.now += self.t_read;
        if self.zero_model { 0 } else { f.rd16(off) }
    }

    fn run(&mut self, f: &mut Fix) -> u32 {
        let k_preseed = 0x20;
        let plr = self.rd(f, ctsi::MTPLR);
        self.n_loop1 = 0;
        while self.rd(f, ctsi::MTPCR) != plr {
            self.n_loop1 += 1;
            if self.n_loop1 > CAL_HANG_BUDGET {
                self.hung = true;
                return k_preseed;
            }
        }
        let half = plr >> 1;
        self.n_loop2 = 0;
        while self.rd(f, ctsi::MTPCR) > half {
            self.n_loop2 += 1;
            f.ctx.now += self.t_delay31;
            if self.n_loop2 > CAL_HANG_BUDGET {
                self.hung = true;
                return k_preseed;
            }
        }
        let mut s = self.spilled_r3;
        self.n_loop3 = 0;
        while self.n_loop3 < self.n_loop2 {
            f.ctx.now += self.t_delay0;
            s = u32::from(self.rd(f, ctsi::MTPCR));
            self.n_loop3 += 1;
        }
        self.s_final = s;
        // __rt_udiv by zero returns 0
        ((self.n_loop2 << 5) + s).checked_div(s).unwrap_or(0)
    }
}

#[test]
fn timer_calibration_against_a_zero_timer() {
    let mut f_live = Fix::timer("ctsi-calibrate-live");
    let mut live = Cal::new(false);
    let k_live = live.run(&mut f_live);
    assert!(!live.hung, "the calibration did not terminate");
    assert!(live.n_loop1 > 0, "loop 1 exited immediately");
    let half_ticks = (u64::from(ctsi::PRESCALER_9F) / 2 + 1) * T_PERIOD;
    let expect_l2 = (half_ticks / (live.t_read + live.t_delay31)) as u32;
    assert!(
        live.n_loop2 >= expect_l2 * 3 / 4 && live.n_loop2 <= expect_l2 * 5 / 4,
        "loop 2's iteration count is outside the computed band"
    );
    assert_eq!(live.n_loop3, live.n_loop2);
    assert!(live.s_final > 0);
    assert!(live.s_final <= u32::from(ctsi::PRESCALER_9F));
    assert_ne!(live.s_final, live.spilled_r3);
    assert!(k_live != 0 && k_live != 1 && k_live != 0x20);
    let k_lo = (live.n_loop2 * 32) / u32::from(ctsi::PRESCALER_9F);
    let k_hi = live.n_loop2 * 32 + 1;
    assert!(
        k_live >= k_lo && k_live <= k_hi,
        "K is outside the band its own loop counters imply"
    );
    assert!(k_lo > 1);
    let mut f_zero = Fix::timer("ctsi-calibrate-zero");
    let mut zero = Cal::new(true);
    let k_zero = zero.run(&mut f_zero);
    assert!(!zero.hung);
    assert_eq!((zero.n_loop1, zero.n_loop2, zero.n_loop3), (0, 0, 0));
    assert_eq!(zero.s_final, zero.spilled_r3);
    assert_eq!(k_zero, 1, "the all-zero model produces K = 1");
    assert_ne!(k_live, k_zero, "THE DISCRIMINATOR");
}

#[test]
fn timer_edges_are_exact() {
    let mut f = Fix::new("ctsi-exact");
    assert_eq!(f.ctsi.set_clock(26_000_000, 32_768), Ok(()));
    assert_eq!(f.ctsi.input_period, 793, "whole ticks: a report");
    assert_eq!(f.ctsi.edge_ratio(), (26_000_000, 32_768));
    assert_eq!(f.ctsi.scc_peek(26_000_000 - 1), 32_767);
    assert_eq!(f.ctsi.scc_peek(26_000_000), 32_768);
    let mut bad = 0;
    for e in 1..=4096u64 {
        let t_true_num = e * 26_000_000;
        let t_edge = t_true_num.div_ceil(32_768);
        if u64::from(f.ctsi.scc_peek(t_edge)) != e
            || u64::from(f.ctsi.scc_peek(t_edge - 1)) != e - 1
            || t_edge * 32_768 - t_true_num >= 32_768
        {
            bad += 1;
        }
    }
    assert_eq!(bad, 0);
    f.ctx.now = 26_000_000;
    f.tick();
    assert_eq!(f.ctsi.n_input_edges, 32_768);
    assert_eq!(f.ctsi.scc, 32_768);
    assert_eq!(f.ctsi.n_mtcr_incs, 205, "reload at edge 1, then /160");
    f.ctx.now = 832_000_000 - 1;
    f.tick();
    assert_eq!(f.ctsi.scc, 0xF_FFFF);
    f.ctx.now = 832_000_000;
    f.tick();
    assert_eq!(f.ctsi.scc, 0);
    assert_eq!(f.ctsi.n_input_edges, 1_048_576);
    f.ctx.now = 832_000_400;
    f.tick();
    assert_eq!(f.ctsi.set_clock(26_000_000, 32_768), Ok(()));
    assert_eq!(f.ctsi.scc_peek(832_000_794 - 1), 0);
    assert_eq!(f.ctsi.scc_peek(832_000_794), 1);
    let g = Fix::timer("ctsi-exact-int");
    assert_eq!(g.ctsi.scc_peek(5 * T_PERIOD - 1), 4);
    assert_eq!(g.ctsi.scc_peek(5 * T_PERIOD), 5);
}
