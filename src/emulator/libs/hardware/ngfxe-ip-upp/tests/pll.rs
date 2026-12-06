// SPDX-License-Identifier: MPL-2.0

//! The PLLs' device tests: the boot's lock poll, the register map and its contract, and a PLL restored mid-settle.
//!
//! The fixture builds three PLLs from the defaults and ticks each at every step of the context's clock, as the node's
//! device phase does ([`Pll::tick`]). Every access carries the reset stub's pc.

mod support;

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::{Contract, Device, Slot};
use ngfxe_emu_core::{FaultPolicy, ResetKind, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::pll::{self, Pll, PllConfig};
use support::bench;

/// The three instances in this test's order (the node's is DSPPLL, MCUPLL, ACCPLL).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[repr(u8)]
enum PllId {
    Mcu = 0,
    Dsp = 1,
    Acc = 2,
}

/// The defaults (1024-tick settle); ACCPLL is locked from reset \[D\] (never programmed).
fn default_for(id: PllId) -> PllConfig {
    let (name, base, locked_at_reset) = match id {
        PllId::Mcu => ("MCUPLL", pll::MCUPLL_BASE, false),
        PllId::Dsp => ("DSPPLL", pll::DSPPLL_BASE, false),
        PllId::Acc => ("ACCPLL", pll::ACCPLL_BASE, true),
    };
    PllConfig {
        name,
        base,
        settle_ticks: pll::SETTLE_TICKS_DEFAULT,
        locked_at_reset,
    }
}

const MCU: usize = PllId::Mcu as usize;
const DSP: usize = PllId::Dsp as usize;
const ACC: usize = PllId::Acc as usize;
const S: u64 = pll::SETTLE_TICKS_DEFAULT as u64;

struct Fix {
    bench: Bench,
    pll: [Pll; 3],
}

impl Fix {
    fn new() -> Fix {
        // the reset stub's pc on every access
        let bench = bench("pll").masked().origin(0x0109_004A, 0, 0);
        let pll = [PllId::Mcu, PllId::Dsp, PllId::Acc].map(|id| Pll::new(&default_for(id)).unwrap());
        Fix { bench, pll }
    }

    /// Time on by `n`, then each PLL ticked at the new time, as the device phase ticks them.
    fn advance(&mut self, n: u64) {
        self.bench.cx.now += n;
        let now = self.bench.cx.now;
        for p in &mut self.pll {
            p.tick(now);
        }
    }

    fn rd(&mut self, i: usize, off: u32) -> u16 {
        self.bench.rd16(&mut self.pll[i], off) as u16
    }

    fn wr(&mut self, i: usize, off: u32, v: u16) {
        self.bench.wr16(&mut self.pll[i], off, u32::from(v));
    }

    fn locked(&self, i: usize) -> bool {
        self.pll[i].locked
    }

    fn settling(&self, i: usize) -> bool {
        self.pll[i].settling
    }
}

// --- the block map, the names, and the window-vs-span fact -----------------------------------------------------------

#[test]
fn test_block_map_and_names() {
    let f = Fix::new();
    assert_eq!(pll::DSPPLL_BASE, 0x0600_8000);
    assert_eq!(pll::MCUPLL_BASE, 0x0600_9000);
    assert_eq!(pll::ACCPLL_BASE, 0x0600_A000);
    assert_eq!(pll::WINDOW_BYTES, 0x028);
    assert_eq!(pll::ESIM_SPAN_BYTES, 0x018);
    const { assert!(pll::WINDOW_BYTES > pll::ESIM_SPAN_BYTES) };
    assert_eq!(pll::NREGS, 20);
    let t = f.pll[MCU].table();
    match t.slot(pll::REG_PLLCR) {
        Some(Slot::Reg(s)) => {
            assert_eq!(s.name, "PLLCR");
            assert_eq!(s.off, 0x000);
            assert_eq!(s.legal_mask, u32::from(pll::PLLCR_LEGAL_MASK));
        }
        other => panic!("{other:?}"),
    }
    match t.slot(pll::REG_PLLFDIVR) {
        Some(Slot::Reg(s)) => {
            assert_eq!(s.name, "PLLFDIVR");
            assert_eq!(s.off, 0x014);
        }
        other => panic!("{other:?}"),
    }
    match t.slot(pll::REG_PLLFDIVENR) {
        Some(Slot::Reg(s)) => {
            assert_eq!(s.name, "PLLFDIVENR");
            assert_eq!(s.off, 0x016);
        }
        other => panic!("{other:?}"),
    }
    let holes = (0x002..=0x012)
        .step_by(2)
        .filter(|&o| matches!(t.slot(o), Some(Slot::Reserved)))
        .count();
    assert_eq!(holes, 9);
    for off in (0x018..pll::WINDOW_BYTES).step_by(2) {
        assert!(t.slot(off).is_none(), "+{off:#x} is the discovery hook");
    }
    // three instances, one const table
    assert!(core::ptr::eq(f.pll[0].table().slots, f.pll[1].table().slots));
    assert!(core::ptr::eq(f.pll[1].table().slots, f.pll[2].table().slots));
    assert_eq!(f.pll[MCU].table().name, "MCUPLL");
    assert_eq!(f.pll[DSP].table().name, "DSPPLL");
    assert_eq!(f.pll[ACC].table().name, "ACCPLL");
}

// --- the PLLCR field encoding ----------------------------------------------------------------------------------------

#[test]
fn test_pllcr_encoding() {
    assert_eq!(pll::pllcr_encode(0, 0, false), 0x2010);
    assert_eq!(pll::pllcr_encode(0, 0, true), 0x2011);
    assert_eq!(pll::PLLCR_BASE, 0x2010);
    assert_eq!(pll::pllcr_encode(2, 0, false), 0x2110);
    assert_eq!(pll::pllcr_encode(2, 0, true), 0x2111);
    assert_eq!(pll::pllcr_encode(2, 1, false), 0x2130);
    assert_eq!(pll::pllcr_encode(2, 3, true), 0x2171);
    assert_eq!(pll::pllcr_encode(4, 0, false), pll::PLLCR_FLASHMODE);
    assert_eq!(pll::PLLCR_FLASHMODE, 0x2210);
    assert_eq!(pll::pllcr_mult(pll::PLLCR_FLASHMODE), 4);
    assert_eq!(pll::pllcr_div(pll::PLLCR_FLASHMODE), 0);
    assert_eq!(pll::pllcr_encode(6, 0, false), 0x2310);
    assert_eq!(pll::pllcr_encode(21, 3, false), 0x2AF0);
    assert_eq!(pll::pllcr_encode(31, 3, false), 0x2FF0);
    assert_eq!(pll::pllcr_encode(10, 0, false), 0x2510);
    assert_eq!(pll::pllcr_encode(9, 0, false), 0x2490);
    assert_eq!(pll::PLLCR_BOOT_MCU, 0x0111);
    assert_eq!(pll::pllcr_mult(pll::PLLCR_BOOT_MCU), 2);
    assert_eq!(pll::pllcr_div(pll::PLLCR_BOOT_MCU), 0);
    assert_eq!(pll::PLLCR_BOOT_MCU & pll::PLLCR_PROG, 0);
    assert_eq!(pll::PLLCR_BOOT_MCU & pll::PLLCR_BIT4, pll::PLLCR_BIT4);
    assert_eq!(pll::PLLCR_IDLE, 0x2000);
    assert_eq!(pll::PLLCR_IDLE & pll::PLLCR_PROG, pll::PLLCR_PROG);
    assert_eq!(pll::PLLCR_MULT_MASK, 0x0F80);
    assert_eq!(pll::PLLCR_DIV_MASK, 0x0060);
    for m in 0..32u8 {
        for dv in 0..4u8 {
            let v = pll::pllcr_encode(m, dv, false);
            assert_eq!(pll::pllcr_mult(v), m);
            assert_eq!(pll::pllcr_div(v), dv);
        }
    }
}

// --- the lock poll: the lock is not instant --------------------------------------------------------------------------

#[test]
fn test_pllcr_reset_state() {
    let mut f = Fix::new();
    assert_eq!(f.rd(MCU, pll::REG_PLLCR), 0x0000);
    assert!(!f.locked(MCU));
    assert!(!f.settling(MCU));
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_BOOT_MCU);
    f.advance(S);
    assert!(f.locked(MCU));
    f.pll[MCU].reset(ResetKind::PowerOn, &mut f.bench.cx);
    assert!(!f.locked(MCU), "a cold reset must clear LOCK");
    assert_eq!(f.rd(MCU, pll::REG_PLLCR), 0x0000);
}

#[test]
fn test_lock_is_not_instant() {
    let mut f = Fix::new();
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_BOOT_MCU);
    assert_eq!(f.rd(MCU, pll::REG_PLLCR), 0x0110);
    assert_eq!(f.rd(MCU, pll::REG_PLLCR) & pll::PLLCR_LOCK, 0);
    assert!(f.settling(MCU));
    assert!(!f.locked(MCU));
    f.advance(S - 1);
    assert_eq!(f.rd(MCU, pll::REG_PLLCR) & pll::PLLCR_LOCK, 0);
    f.advance(1);
    assert_eq!(f.rd(MCU, pll::REG_PLLCR) & pll::PLLCR_LOCK, pll::PLLCR_LOCK);
    assert_eq!(f.rd(MCU, pll::REG_PLLCR), 0x0111);
    assert!(f.locked(MCU));
    assert!(!f.settling(MCU));
    assert_eq!(f.pll[MCU].n_lock_events, 1);
    assert_eq!(f.pll[MCU].n_pllcr_writes, 1);
}

#[test]
fn test_lock_poll_terminates() {
    const POLL_CYCLES: u64 = 7;
    const POLL_BUDGET: u32 = 4096;
    let mut f = Fix::new();
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_BOOT_MCU);
    let (mut iters, mut saw_zero, mut saw_one) = (0u32, false, false);
    while iters < POLL_BUDGET {
        let v = f.rd(MCU, pll::REG_PLLCR);
        if v & pll::PLLCR_LOCK != 0 {
            saw_one = true;
            break;
        }
        saw_zero = true;
        iters += 1;
        f.advance(POLL_CYCLES);
    }
    assert!(saw_one, "the lock poll must terminate");
    assert!(iters < POLL_BUDGET, "and it must terminate bounded");
    assert!(iters > 1, "and not on the first read");
    assert!(
        saw_zero && saw_one,
        "PLLCR bit 0 observed 0 and then 1 in a single poll"
    );
    assert!(iters >= 8);
    assert!(iters <= 1024);
}

// --- re-programming, and a rewrite's deadline ------------------------------------------------------------------------

#[test]
fn test_reprogram_relocks() {
    let mut f = Fix::new();
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_IDLE);
    f.advance(S);
    assert!(f.locked(MCU));
    f.wr(MCU, pll::REG_PLLCR, pll::pllcr_encode(6, 0, false));
    assert!(!f.locked(MCU), "a PLLCR write must deassert lock");
    assert_eq!(f.pll[MCU].n_relocks, 1);
    f.advance(S);
    assert!(f.locked(MCU));
    assert_eq!(f.rd(MCU, pll::REG_PLLCR), 0x2311);
    assert_eq!(f.pll[MCU].n_lock_events, 2);
}

#[test]
fn test_rewrite_moves_the_deadline() {
    let mut f = Fix::new();
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_IDLE);
    assert_eq!(f.pll[MCU].tick_due(), S);
    f.advance(100);
    f.wr(MCU, pll::REG_PLLCR, pll::pllcr_encode(31, 3, false));
    assert_eq!(
        f.pll[MCU].tick_due(),
        S + 100,
        "the second write's deadline replaces the first's"
    );
    f.advance(S - 100); // now == S: the first write's deadline
    assert!(
        !f.locked(MCU),
        "the deadline of a write rewritten since must not lock the PLL early"
    );
    assert_eq!(f.pll[MCU].n_lock_events, 0);
    f.advance(100);
    assert!(f.locked(MCU));
    assert_eq!(f.pll[MCU].n_lock_events, 1);
    assert_eq!(f.pll[MCU].tick_due(), u64::MAX);
}

// --- three instances, one implementation -----------------------------------------------------------------------------

#[test]
fn test_three_instances() {
    let mut f = Fix::new();
    assert_eq!(f.rd(ACC, pll::REG_PLLCR) & pll::PLLCR_LOCK, pll::PLLCR_LOCK);
    assert_eq!(f.pll[ACC].n_pllcr_writes, 0);
    assert!(!f.settling(ACC));
    assert!(!f.locked(MCU));
    assert!(!f.locked(DSP));
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_BOOT_MCU);
    f.advance(S);
    assert!(f.locked(MCU));
    assert!(!f.locked(DSP), "programming MCUPLL must not lock DSPPLL");
    f.wr(DSP, pll::REG_PLLCR, pll::pllcr_encode(10, 0, false));
    assert!(!f.locked(DSP));
    f.advance(S);
    assert!(f.locked(DSP));
    assert_eq!(f.rd(DSP, pll::REG_PLLCR), 0x2511);
    assert_eq!(f.pll[MCU].n_pllcr_writes, 1);
    assert_eq!(f.pll[MCU].n_lock_events, 1);
}

// --- a write posts nothing: the settle is the PLL's due time ---------------------------------------------------------

#[test]
fn test_write_posts_no_deferred_action() {
    let mut f = Fix::new();
    assert_eq!(f.pll[MCU].tick_due(), u64::MAX);
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_BOOT_MCU);
    assert_eq!(f.bench.cx.fx.counters().n_defer_posted, 0);
    assert!(!f.bench.cx.fx.in_callback());
    assert_eq!(f.bench.cx.sched.pending(), 0, "no scheduler event: its holder ticks it");
    assert_eq!(f.pll[MCU].tick_due(), S);
    assert!(!f.locked(MCU), "the write handler must not lock synchronously");
    assert!(f.bench.fab.log.is_empty(), "no IRQ was moved");
}

// --- the discovery hook, and the declared holes ----------------------------------------------------------------------

#[test]
fn test_discovery_hook() {
    let mut f = Fix::new();
    assert_eq!(f.bench.cx.fx.fault_policy(), FaultPolicy::Abort);
    let v = f.rd(MCU, 0x018);
    assert_eq!(v, 0);
    assert_eq!(f.bench.cx.fx.counters().n_unknown_reads, 1);
    let ab = f.bench.cx.fx.take_abort().expect("an unmodelled abort");
    assert!(ab.unmodelled);
    assert_eq!(ab.region, "MCUPLL");
    assert_eq!(ab.pc, 0x0109_004A);
    let _ = f.rd(MCU, 0x002);
    assert_eq!(f.bench.cx.fx.counters().n_unknown_reads, 1);
    assert_eq!(f.bench.cx.fx.counters().n_wo_reads, 0);
    assert_eq!(f.bench.cx.fx.counters().n_reserved_access, 1);
    assert!(f.bench.cx.fx.pending_abort().is_none());
}

// --- the L1c contract ------------------------------------------------------------------------------------------------

#[test]
fn test_l1c_contract() {
    let mut f = Fix::new();
    assert_eq!(pll::PLLCR_LEGAL_MASK, 0x2FF1);
    assert_eq!(pll::PLLCR_BOOT_MCU & !pll::PLLCR_LEGAL_MASK, 0);
    assert_eq!(pll::PLLCR_IDLE & !pll::PLLCR_LEGAL_MASK, 0);
    assert_eq!(pll::PLLCR_FLASHMODE & !pll::PLLCR_LEGAL_MASK, 0);
    assert_eq!(pll::pllcr_encode(31, 3, true) & !pll::PLLCR_LEGAL_MASK, 0);
    match f.pll[MCU].table().slot(pll::REG_PLLCR) {
        Some(Slot::Reg(s)) => assert_eq!(s.contract, Contract::Warn),
        other => panic!("{other:?}"),
    }
    f.wr(MCU, pll::REG_PLLCR, 0x8000);
    assert!(f.bench.cx.fx.pending_abort().is_none());
    assert_eq!(f.pll[MCU].n_pllcr_writes, 1);
    assert!(f.settling(MCU));
}

// --- PLLFDIVR / PLLFDIVENR -------------------------------------------------------------------------------------------

#[test]
fn test_fdiv_registers() {
    let mut f = Fix::new();
    f.wr(MCU, pll::REG_PLLFDIVR, 0x1234);
    assert_eq!(f.rd(MCU, pll::REG_PLLFDIVR), 0x1234);
    f.wr(MCU, pll::REG_PLLFDIVENR, 0x00FF);
    assert_eq!(f.rd(MCU, pll::REG_PLLFDIVENR), 0x00FF);
    assert_eq!(f.rd(MCU, pll::REG_PLLFDIVR), 0x1234);
    assert!(!f.locked(MCU));
    assert!(!f.settling(MCU));
    assert_eq!(f.pll[MCU].n_pllcr_writes, 0);
    assert_eq!(f.pll[MCU].tick_due(), u64::MAX, "only PLLCR arms the settle");
    assert_eq!(f.rd(DSP, pll::REG_PLLFDIVR), 0x0000);
}

// --- peek is not read ------------------------------------------------------------------------------------------------

#[test]
fn test_peek_is_side_effect_free() {
    let mut f = Fix::new();
    f.wr(MCU, pll::REG_PLLCR, pll::PLLCR_BOOT_MCU);
    let reads = f.pll[MCU].n_pllcr_reads;
    assert_eq!(f.pll[MCU].peek(pll::REG_PLLCR, Width::W16), Some(0x0110));
    assert_eq!(f.pll[MCU].n_pllcr_reads, reads, "peek must be side-effect free");
    assert!(!f.locked(MCU));
    f.advance(S);
    assert_eq!(f.pll[MCU].peek(pll::REG_PLLCR, Width::W16), Some(0x0111));
}

// --- the zero settle refused -----------------------------------------------------------------------------------------

#[test]
fn test_zero_settle_is_refused() {
    let mut prm = default_for(PllId::Mcu);
    assert_eq!(prm.name, "MCUPLL");
    assert_eq!(prm.base, pll::MCUPLL_BASE);
    assert_eq!(prm.settle_ticks, pll::SETTLE_TICKS_DEFAULT);
    assert!(!prm.locked_at_reset);
    assert!(default_for(PllId::Acc).locked_at_reset);
    prm.settle_ticks = 0;
    assert_eq!(Pll::new(&prm), Err(pll::ZeroSettle));
    prm.settle_ticks = 1;
    let p = Pll::new(&prm).unwrap();
    assert_eq!(<Pll as Device>::FIDELITY.rung, ngfxe_emu_bus::Rung::L2);
    assert_eq!(
        p.table().slots.len() as u32,
        0x018 / 2,
        "the table stops at +0x16; +0x18..+0x26 absent"
    );
}

// --- the state: a PLL restored mid-settle locks on time --------------------------------------------------------------

#[test]
fn test_state_roundtrip_mid_settle() {
    let mut a = Fix::new();
    a.wr(MCU, pll::REG_PLLCR, pll::PLLCR_BOOT_MCU);
    a.advance(S / 2);
    let deadline = a.pll[MCU].lock_deadline;
    assert!(a.settling(MCU));
    let mut b = Fix::new();
    // the context's clock travels with it; no event is pending: the deadline is in the PLL's section
    assert_eq!(a.bench.cx.sched.pending(), 0);
    let bytes = save("ctx", &mut a.bench.cx).unwrap();
    load("ctx", &mut b.bench.cx, &bytes).unwrap();
    assert_eq!(save("ctx", &mut b.bench.cx).unwrap(), bytes);
    for i in 0..3 {
        let section = fixture::wiring::section(&pll::SECTION, a.pll[i].name);
        let bytes = save(&section, &mut a.pll[i]).unwrap();
        load(&section, &mut b.pll[i], &bytes).unwrap();
        assert_eq!(save(&section, &mut b.pll[i]).unwrap(), bytes);
        assert_eq!(a.pll[i], b.pll[i]);
    }
    let now = b.bench.cx.now;
    b.advance(deadline - now - 1);
    assert_eq!(b.rd(MCU, pll::REG_PLLCR) & pll::PLLCR_LOCK, 0);
    b.advance(1);
    assert_eq!(b.rd(MCU, pll::REG_PLLCR), 0x0111);
    assert_eq!(b.pll[MCU].n_lock_events, 1);
    assert_eq!(b.pll[MCU].locked_at, deadline);
}

/// The section byte for byte (version 2): three facts (the base, the settle, locked at reset), then 56 bytes of state.
#[test]
fn the_section_is_the_recorded_one() {
    assert_eq!(pll::STATE_VERSION, 2);
    let [_, mut mcu, _] = fixture::wiring::plls(64).map(|p| Pll::new(&p).unwrap());
    let section = fixture::wiring::section(&pll::SECTION, mcu.name);
    assert_eq!(section, "upp.pll.MCUPLL");
    let bytes = save(&section, &mut mcu).unwrap();
    assert_eq!(bytes.len(), 3 * 8 + 3 * 2 + 2 + 6 * 8);
    // a machine built with another settle refuses it, naming the fact
    let mut other = Pll::new(&fixture::wiring::plls(1024)[1]).unwrap();
    let e = load(&section, &mut other, &bytes).unwrap_err();
    assert!(e.why.contains("the PLL's settle time"), "{}", e.why);
}
