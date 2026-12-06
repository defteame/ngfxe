// SPDX-License-Identifier: MPL-2.0

//! MCUPLL, DSPPLL and ACCPLL: the three UPP8M clock PLLs, one implementation and three instances.
//!
//! The reset stub writes MCUPLL+0x0000 ← 0x0111 and spins until bit 0 reads 1. A PLLCR write deasserts LOCK and
//! restarts the settle \[D\]. LOCK returns at the holder's tick once the deadline is reached ([`Pll::tick`], due at
//! [`Pll::tick_due`]); the PLL posts no scheduler event. A zero settle is refused: a lock inside the write would make
//! the poll untestable.
//!
//! Bit 0 is LOCK on read and `cfgbit` on write, so a read returns what was written with bit 0 replaced by the lock
//! \[C\]; bits 1..15 read as written \[S\]. PLLFDIVR and PLLFDIVENR are storage (name and offset \[C\]). The table
//! spans the firmware's 0x028 window with nine reserved holes; `+0x18..+0x26` are absent.
//!
//! Time is the node's machine ticks, converted at the framework's boundary ([`crate::clock`]).
//!
//! # The DSP's side (LLE mode)
//!
//! The DSP reaches DSPPLL at port `0x4000` and MCUPLL at `0x4800`–`0x4813` (`o = 2p`) through [`DSP_REGS`]; the MCU
//! keeps [`REGS`]. `tests/hle_pins.rs` pins HLE mode's behaviour.
//!
//! - `PLLCR` is one register with two writers. The MCU programs DSPPLL; the DSP's `init` writes it once more, then
//!   polls bit 0 until it reads 0 and again until it reads 1 \[C: 04.08 `0x01E90D`–`0x01E928`, both RH-20 builds;
//!   RM-37's boot does not touch it\]. The idle routine polls it until 1 after its `IDLE` (04.08 `0x01F565`) \[C\].
//!   Either master's write restarts the settle (a write is a reprogramming \[D\]), 64 node ticks on the board \[S\];
//!   the silicon's lock time is not measured. So the DSP's first read after its write sees 0, and its second loop
//!   spins until the lock.
//! - The DSP clock domain's rate ([`Pll::dsp_domain`]) is set at each lock by `DspFacts`' formula over the fields then
//!   latched, `ref_hz × mult / (div + 1)` (`ngfxe_desc::PllFormula`, \[D\]). A lock at multiplier 0 (the
//!   programmer's idle step) sets no rate. The node applies the rate to agent 1's domain. Which value the firmware
//!   programs is \[U\]; on RH-20 the DSP's write is the last before the boot's first idle.
//! - MCUPLL `+0x24`/`+0x26` (DSP ports `0x4812`/`0x4813`) are read and written by the DSP \[C: `+0x26` read and
//!   written once each on the 04.08 boot\]. They are absent from the MCU's table ([`REGS`]) and from ESIM's list (its
//!   `+0x18`–`+0x1E` gaps, `+0x20`/`+0x22` behavioural slots without names). `+0x18`–`+0x26` are latches named by
//!   offset \[U\].

use core::fmt;

use ngfxe_emu_bus::{Device, Fidelity, RegTable, Rung, Side, regs};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, MasterId, ResetKind, Time, Timed, Width};
use ngfxe_emu_state::Visit;

use crate::clock;

/// PLLCR's offset \[C\].
pub const REG_PLLCR: u32 = 0x000;
/// PLLFDIVR's offset \[C:fw: ESIM's register map, the names and offsets the clean-room rule admits\].
pub const REG_PLLFDIVR: u32 = 0x014;
/// PLLFDIVENR's offset \[C:fw: ESIM's register map\].
pub const REG_PLLFDIVENR: u32 = 0x016;
/// The firmware's declared window \[C\].
pub const WINDOW_BYTES: u32 = 0x028;
/// The span Nokia's simulator models \[C:fw: ESIM's register map\].
pub const ESIM_SPAN_BYTES: u32 = 0x018;
/// Halfword slots in the window.
pub const NREGS: u32 = WINDOW_BYTES / 2;
/// DSPPLL's base \[C\].
pub const DSPPLL_BASE: u32 = 0x0600_8000;
/// MCUPLL's base \[C\].
pub const MCUPLL_BASE: u32 = 0x0600_9000;
/// ACCPLL's base \[C\].
pub const ACCPLL_BASE: u32 = 0x0600_A000;

/// Bit 0 on read: LOCK (the bit the reset stub polls).
pub const PLLCR_LOCK: u16 = 0x0001;
/// Bit 0 on write: `cfgbit`, part of the fixed base.
pub const PLLCR_CFGBIT: u16 = 0x0001;
/// The bits a read returns as written.
pub const PLLCR_WRITTEN_MASK: u16 = 0xFFFE;
/// The RAM programmer's fixed base \[C\].
pub const PLLCR_BASE: u16 = 0x2010;
/// Bit 4: set in every programmed value.
pub const PLLCR_BIT4: u16 = 0x0010;
/// The divider's shift.
pub const PLLCR_DIV_SHIFT: u32 = 5;
/// The divider, bits 5..6 (asserted < 4).
pub const PLLCR_DIV_MASK: u16 = 0x0060;
/// The multiplier's shift.
pub const PLLCR_MULT_SHIFT: u32 = 7;
/// The multiplier, bits 7..11 (asserted < 32).
pub const PLLCR_MULT_MASK: u16 = 0x0F80;
/// Bit 13: set when programming; written alone as the idle step.
pub const PLLCR_PROG: u16 = 0x2000;
/// The L1c contract: every bit the firmware is known to write.
pub const PLLCR_LEGAL_MASK: u16 = PLLCR_PROG | PLLCR_MULT_MASK | PLLCR_DIV_MASK | PLLCR_BIT4 | PLLCR_CFGBIT;
/// The reset stub's literal: mult 2, div 0, bit 13 clear \[C\].
pub const PLLCR_BOOT_MCU: u16 = 0x0111;
/// The RAM programmer's idle step.
pub const PLLCR_IDLE: u16 = 0x2000;
/// MCU_PLLCR in Nokia's HW_CONFIG_BYTE blob: the flashing-mode clock, mult 4 div 0 (value \[C\], decode \[D\]).
///
/// Flash mode \[C\]: a prommer latches an 8-bit password into the UEM over `FBUS_RX` on a BSI falling edge, the UEM
/// enters flash-programming mode (watchdogs off, PURX low 20 ms), and the prommer holds MBUS low for the boot ROM to
/// sample at reset; a secondary loader then runs from `0x00000020` at this setting. None of it is modelled: the boot
/// ROM's HLE always runs the flash, and the phones' firmware never runs in flash mode.
pub const PLLCR_FLASHMODE: u16 = 0x2210;
/// The default settle: 1024 ticks \[S\] (the board configures 64).
pub const SETTLE_TICKS_DEFAULT: u32 = 1024;

/// The multiplier field.
#[must_use]
pub const fn pllcr_mult(v: u16) -> u8 {
    ((v & PLLCR_MULT_MASK) >> PLLCR_MULT_SHIFT) as u8
}

/// The divider field.
#[must_use]
pub const fn pllcr_div(v: u16) -> u8 {
    ((v & PLLCR_DIV_MASK) >> PLLCR_DIV_SHIFT) as u8
}

/// The RAM programmer's value, `0x2010 | (mult << 7) | (div << 5) | cfgbit` \[C\] (not the reset stub's shape). The
/// driver checks `(mult < 32) && (div < 4)` (`hw_pll.c:175`) \[C\]; the block does not.
#[must_use]
pub const fn pllcr_encode(mult: u8, div: u8, cfgbit: bool) -> u16 {
    PLLCR_BASE
        | (((mult as u32) << PLLCR_MULT_SHIFT) as u16 & PLLCR_MULT_MASK)
        | (((div as u32) << PLLCR_DIV_SHIFT) as u16 & PLLCR_DIV_MASK)
        | if cfgbit { PLLCR_CFGBIT } else { 0 }
}

/// An instance's configuration from its node: what differs between the three instances.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PllConfig {
    /// Nokia's name: `MCUPLL`, `DSPPLL`, `ACCPLL` (in every diagnostic and the section name).
    pub name: &'static str,
    /// The base, for diagnostics only.
    pub base: u32,
    /// The settle \[S\]; 0 is refused.
    pub settle_ticks: u32,
    /// Locked from reset \[D\] (ACCPLL, never programmed).
    pub locked_at_reset: bool,
}

/// [`Pll::new`]'s refusal of a zero settle (the lock poll's guard).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ZeroSettle;

impl fmt::Display for ZeroSettle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a PLL settle of 0 is refused: the PLL would lock inside the write")
    }
}

impl core::error::Error for ZeroSettle {}

/// One PLL; its fields are in the state visit's order. Its section is [`SECTION`] with the PLL's name as instance.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "p->")]
pub struct Pll {
    /// Nokia's name (wiring: the section's name carries it).
    #[skip(wiring)]
    pub name: &'static str,
    /// The base.
    #[schema(name = "p->cfg.base")]
    #[fact("the PLL's base")]
    pub base: u32,
    /// The settle.
    #[schema(name = "p->cfg.settle_ticks")]
    #[fact("the PLL's settle time")]
    pub settle_ticks: u32,
    /// Locked from reset.
    #[schema(name = "p->cfg.locked_at_reset")]
    #[fact("whether the PLL is locked at reset")]
    pub locked_at_reset: bool,
    /// The last value written (bit 0 = `cfgbit`).
    #[state]
    pub pllcr: u16,
    /// PLLFDIVR storage \[S\].
    #[state]
    pub pllfdivr: u16,
    /// PLLFDIVENR storage \[S\].
    #[state]
    pub pllfdivenr: u16,
    /// What bit 0 reads.
    #[state]
    pub locked: bool,
    /// Programmed, not yet locked.
    #[state]
    pub settling: bool,
    /// When `settling` becomes `locked`.
    #[state]
    pub lock_deadline: u64,
    /// When it last locked.
    #[state]
    pub locked_at: u64,
    /// PLLCR writes.
    #[state]
    pub n_pllcr_writes: u64,
    /// PLLCR reads.
    #[state]
    pub n_pllcr_reads: u64,
    /// Locks.
    #[state]
    pub n_lock_events: u64,
    /// Writes that found it locked.
    #[state]
    pub n_relocks: u64,
    /// The DSP's side (`None` in HLE mode); its state is the [`LLE_SECTION`] section.
    #[skip(wiring)]
    pub lle: Option<LlePart<PllLle>>,
}

/// The high slots the DSP side latches: `+0x018`–`+0x026`.
pub const LLE_HIGH: usize = 8;
/// The first high slot's offset.
pub const LLE_HIGH_BASE: u32 = 0x018;

/// How LLE mode builds an instance's DSP side; the node passes it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PllLleConfig {
    /// The DSP agent's bus master.
    pub dsp: MasterId,
    /// The formula's reference, Hz (`ngfxe_desc::PllFormula`'s `ref_hz`): a board fact, 13 MHz on the UPP8M.
    pub ref_hz: u32,
}

/// A PLL's DSP side (LLE mode).
#[derive(Clone, PartialEq, Eq, Debug, Hash, Visit)]
pub struct PllLle {
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// The formula's reference clock, Hz.
    #[fact("the PLL formula's reference clock")]
    pub ref_hz: u32,
    /// The output at the last rated lock, as `rate_num / rate_den` Hz (`ref_hz × mult`, `div + 1`); 0 before one.
    #[state]
    pub rate_num: u64,
    /// See [`PllLle::rate_num`].
    #[state]
    pub rate_den: u64,
    /// Locks that set a rate.
    #[state]
    pub locks_rated: u64,
    /// Locks at multiplier 0 (no rate).
    #[state]
    pub locks_unrated: u64,
    /// The DSP's PLLCR writes.
    #[state]
    pub n_dsp_writes: u64,
    /// The DSP's PLLCR reads.
    #[state]
    pub n_dsp_reads: u64,
    /// The DSP's PLLCR reads that saw LOCK clear.
    #[state]
    pub n_dsp_unlocked_reads: u64,
    /// The latches of `+0x018`–`+0x026`.
    #[state]
    pub high: [u16; LLE_HIGH],
    /// The DSP's accesses to the other slots (FDIVR, FDIVENR, the high latches).
    #[state]
    pub n_dsp_other: u64,
}

impl PllLle {
    /// The DSP side, before any lock.
    #[must_use]
    pub const fn new(cfg: &PllLleConfig) -> PllLle {
        PllLle {
            dsp: cfg.dsp,
            ref_hz: cfg.ref_hz,
            rate_num: 0,
            rate_den: 0,
            locks_rated: 0,
            locks_unrated: 0,
            n_dsp_writes: 0,
            n_dsp_reads: 0,
            n_dsp_unlocked_reads: 0,
            high: [0; LLE_HIGH],
            n_dsp_other: 0,
        }
    }

    /// A lock with `pllcr` latched: the formula's rate, unless the multiplier is 0.
    fn on_lock(&mut self, pllcr: u16) {
        let mult = u64::from(pllcr_mult(pllcr));
        if mult == 0 {
            self.locks_unrated += 1;
            return;
        }
        self.rate_num = u64::from(self.ref_hz) * mult;
        self.rate_den = u64::from(pllcr_div(pllcr)) + 1;
        self.locks_rated += 1;
    }

    /// The rate the last rated lock set, in Hz rounded down; `None` before one.
    #[must_use]
    pub const fn rate_hz(&self) -> Option<u64> {
        self.rate_num.checked_div(self.rate_den)
    }
}

/// The PLL sections' version.
pub const STATE_VERSION: u32 = 2;
/// A PLL's section leaf; the node adds the PLL's name as instance (`upp.pll.DSPPLL`, `upp.pll.MCUPLL`,
/// `upp.pll.ACCPLL` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("pll", STATE_VERSION);
/// The DSP side's section (LLE mode only): the same leaf and instance, sub-section `lle` (`upp.pll.DSPPLL.lle`), at
/// [`crate::lle::LLE_STATE_VERSION`].
pub const LLE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("pll", "lle", crate::lle::LLE_STATE_VERSION);

regs! {
    /// The PLL register table, shared by the three instances. Its name is a placeholder; each instance dispatches
    /// under its own ([`Pll::table`]).
    pub const REGS: RegTable<Pll> = "pll" {
        0x000 PLLCR      L2 warn(PLLCR_LEGAL_MASK as u32) rw(Pll::pllcr_rd, Pll::pllcr_wr);
        0x002 reserved;
        0x004 reserved;
        0x006 reserved;
        0x008 reserved;
        0x00A reserved;
        0x00C reserved;
        0x00E reserved;
        0x010 reserved;
        0x012 reserved;
        0x014 PLLFDIVR   L0 off rw(Pll::pllfdivr_rd, Pll::pllfdivr_wr);
        0x016 PLLFDIVENR L0 off rw(Pll::pllfdivenr_rd, Pll::pllfdivenr_wr);
    }
}

impl Pll {
    /// The instance at its reset state.
    ///
    /// # Errors
    ///
    /// [`ZeroSettle`] for a zero settle (the lock poll's guard).
    pub fn new(p: &PllConfig) -> Result<Pll, ZeroSettle> {
        if p.settle_ticks == 0 {
            return Err(ZeroSettle);
        }
        let mut pll = Pll {
            name: p.name,
            base: p.base,
            settle_ticks: p.settle_ticks,
            locked_at_reset: p.locked_at_reset,
            pllcr: 0,
            pllfdivr: 0,
            pllfdivenr: 0,
            locked: false,
            settling: false,
            lock_deadline: 0,
            locked_at: 0,
            n_pllcr_writes: 0,
            n_pllcr_reads: 0,
            n_lock_events: 0,
            n_relocks: 0,
            lle: None,
        };
        pll.reset_state();
        Ok(pll)
    }

    /// [`Pll::new`]'s instance with its DSP side (LLE mode).
    ///
    /// # Errors
    ///
    /// [`ZeroSettle`], as [`Pll::new`].
    pub fn with_lle(p: &PllConfig, lle: &PllLleConfig) -> Result<Pll, ZeroSettle> {
        let mut pll = Pll::new(p)?;
        pll.lle = ngfxe_emu_core::lle::part(PllLle::new(lle));
        Ok(pll)
    }

    /// The DSP clock domain the last rated lock set, on a master clock of `master_hz`: exact, `master_hz × (div + 1) /
    /// (ref_hz × mult)` master ticks a cycle (the core's `set_rate`). `None` in HLE mode and before a rated lock.
    #[must_use]
    pub fn dsp_domain(&self, master_hz: u64) -> Option<ClockDomain> {
        let l = self.lle.as_deref()?;
        if l.rate_den == 0 {
            return None;
        }
        ClockDomain::new(master_hz.checked_mul(l.rate_den)?, l.rate_num)
    }

    /// The DSP clock domain at this moment, on a master clock of `master_hz`: [`Pll::dsp_domain`]'s rate while the PLL
    /// is locked with a nonzero multiplier, else the formula's reference with the PLL bypassed \[S\] (from reset to
    /// the first rated lock, while it settles, and after a lock at multiplier 0). `None` in HLE mode. It changes only
    /// with the PLL's state (a write, a lock at its due tick), so it adds no due time.
    #[must_use]
    pub fn dsp_clock(&self, master_hz: u64) -> Option<ClockDomain> {
        let l = self.lle.as_deref()?;
        if self.locked && pllcr_mult(self.pllcr) != 0 && l.rate_den != 0 {
            return ClockDomain::new(master_hz.checked_mul(l.rate_den)?, l.rate_num);
        }
        ClockDomain::new(master_hz, u64::from(l.ref_hz))
    }

    /// The side `a` comes from: the DSP's only in LLE mode ([`Side::of_part`]).
    fn side(&self, a: &Access) -> Side {
        Side::of_part(a, self.lle.as_deref().map(|l| l.dsp))
    }

    /// The register table under this instance's name (what every diagnostic and abort names).
    #[must_use]
    pub const fn table(&self) -> RegTable<Pll> {
        RegTable::new(self.name, REGS.slots)
    }

    /// Unprogrammed, counters cleared, LOCK as configured for reset; the same for every reset kind.
    pub fn reset_state(&mut self) {
        self.pllcr = 0;
        self.pllfdivr = 0;
        self.pllfdivenr = 0;
        self.settling = false;
        self.lock_deadline = 0;
        self.locked_at = 0;
        self.locked = self.locked_at_reset;
        self.n_pllcr_writes = 0;
        self.n_pllcr_reads = 0;
        self.n_lock_events = 0;
        self.n_relocks = 0;
    }

    /// Locks at tick `now` if the settle's deadline has passed. Idempotent and monotonic: a stale call finds the
    /// deadline moved and does nothing.
    pub fn tick(&mut self, now: u64) {
        if !self.settling || now < self.lock_deadline {
            return;
        }
        self.settling = false;
        self.locked = true;
        self.locked_at = now;
        self.n_lock_events = self.n_lock_events.wrapping_add(1);
        if let Some(l) = self.lle.as_deref_mut() {
            l.on_lock(self.pllcr);
        }
    }

    /// The deadline while it settles, else never (`u64::MAX`).
    #[must_use]
    pub const fn tick_due(&self) -> u64 {
        if self.settling { self.lock_deadline } else { u64::MAX }
    }

    /// PLLCR as a read returns it: bit 0 the lock.
    #[must_use]
    const fn pllcr_read_value(&self) -> u16 {
        (self.pllcr & PLLCR_WRITTEN_MASK) | if self.locked { PLLCR_LOCK } else { 0 }
    }

    /// A PLLCR write by either side: latches the value, deasserts LOCK and restarts the settle from the access's tick
    /// \[D\]. The holder's tick locks it at the deadline.
    fn restart_settle(&mut self, a: &Access, v: u32) {
        self.pllcr = v as u16;
        self.locked = false;
        self.settling = true;
        self.lock_deadline = clock::ticks(a.time).wrapping_add(u64::from(self.settle_ticks));
    }

    fn pllcr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_pllcr_reads = self.n_pllcr_reads.wrapping_add(1);
        u32::from(self.pllcr_read_value())
    }

    fn pllcr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if self.locked {
            self.n_relocks = self.n_relocks.wrapping_add(1);
        }
        self.n_pllcr_writes = self.n_pllcr_writes.wrapping_add(1);
        self.restart_settle(a, v);
    }

    fn pllfdivr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.pllfdivr)
    }

    fn pllfdivr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.pllfdivr = v as u16;
    }

    fn pllfdivenr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.pllfdivenr)
    }

    fn pllfdivenr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.pllfdivenr = v as u16;
    }

    // --- the DSP's rows (LLE mode) -------------------------------------------------------------------------------

    /// The DSP's PLLCR read: the value as the MCU's reads it (bit 0 the lock), counted on the DSP's side.
    fn dsp_pllcr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        let v = self.pllcr_read_value();
        if let Some(l) = self.lle.as_deref_mut() {
            l.n_dsp_reads += 1;
            if v & PLLCR_LOCK == 0 {
                l.n_dsp_unlocked_reads += 1;
            }
        }
        u32::from(v)
    }

    /// The DSP's PLLCR write, under the MCU's rule (LOCK deasserted, settle restarted), counted on the DSP's side.
    fn dsp_pllcr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if let Some(l) = self.lle.as_deref_mut() {
            l.n_dsp_writes += 1;
        }
        self.restart_settle(a, v);
    }

    fn dsp_other(&mut self) {
        if let Some(l) = self.lle.as_deref_mut() {
            l.n_dsp_other += 1;
        }
    }

    fn dsp_fdivr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.dsp_other();
        self.pllfdivr_rd(a, fx)
    }

    fn dsp_fdivr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.dsp_other();
        self.pllfdivr_wr(a, fx, v);
    }

    fn dsp_fdivenr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.dsp_other();
        self.pllfdivenr_rd(a, fx)
    }

    fn dsp_fdivenr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.dsp_other();
        self.pllfdivenr_wr(a, fx, v);
    }

    /// A high latch (`+0x018`–`+0x026`) read by the DSP.
    fn dsp_high_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.dsp_other();
        let i = ((a.off - LLE_HIGH_BASE) >> 1) as usize;
        self.lle.as_deref().map_or(0, |l| u32::from(l.high[i]))
    }

    /// A high latch written by the DSP.
    fn dsp_high_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.dsp_other();
        let i = ((a.off - LLE_HIGH_BASE) >> 1) as usize;
        if let Some(l) = self.lle.as_deref_mut() {
            l.high[i] = v as u16;
        }
    }

    /// The DSP side's report line (LLE mode); nothing in HLE mode.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report_lle(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let Some(l) = self.lle.as_deref() else {
            return Ok(());
        };
        write!(
            f,
            "{}.dsp  the DSP's PLLCR writes {}, reads {} ({} unlocked), other accesses {}; ",
            self.name, l.n_dsp_writes, l.n_dsp_reads, l.n_dsp_unlocked_reads, l.n_dsp_other
        )?;
        match l.rate_hz() {
            Some(hz) => writeln!(
                f,
                "rate {} Hz ({} x {} / {}) at the last of {} rated lock(s), {} unrated",
                hz,
                l.ref_hz,
                l.rate_num / u64::from(l.ref_hz.max(1)),
                l.rate_den,
                l.locks_rated,
                l.locks_unrated
            ),
            None => writeln!(f, "no rated lock yet ({} unrated)", l.locks_unrated),
        }
    }
}

regs! {
    /// The DSP's rows (LLE mode): PLLCR, FDIVR and FDIVENR shared with the MCU's rows, and `+0x018`–`+0x026` latches
    /// named by offset \[U\]. No contract checks the DSP's values. Each instance dispatches under its own name.
    pub const DSP_REGS: RegTable<Pll> = "pll/dsp" {
        0x000 PLLCR       L2 off rw(Pll::dsp_pllcr_rd, Pll::dsp_pllcr_wr);
        0x002 reserved;
        0x004 reserved;
        0x006 reserved;
        0x008 reserved;
        0x00A reserved;
        0x00C reserved;
        0x00E reserved;
        0x010 reserved;
        0x012 reserved;
        0x014 PLLFDIVR    L0 off rw(Pll::dsp_fdivr_rd, Pll::dsp_fdivr_wr);
        0x016 PLLFDIVENR  L0 off rw(Pll::dsp_fdivenr_rd, Pll::dsp_fdivenr_wr);
        0x018 "PLL+0x018" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
        0x01A "PLL+0x01A" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
        0x01C "PLL+0x01C" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
        0x01E "PLL+0x01E" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
        0x020 "PLL+0x020" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
        0x022 "PLL+0x022" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
        0x024 "PLL+0x024" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
        0x026 "PLL+0x026" L0 off rw(Pll::dsp_high_rd, Pll::dsp_high_wr);
    }
}

impl Device for Pll {
    // The settle is the L2 content; the DSP's side shares it, with the formula's rate at lock.
    const FIDELITY: Fidelity = Fidelity {
        device: "pll",
        rung: Rung::L2,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if self.side(a) == Side::Dsp {
            return RegTable::new(self.name, DSP_REGS.slots).read(self, a, fx);
        }
        self.table().read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        if self.side(a) == Side::Dsp {
            RegTable::new(self.name, DSP_REGS.slots).write(self, a, v, fx);
            return;
        }
        self.table().write(self, a, v, fx);
    }

    /// Side-effect free.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(match off {
            REG_PLLCR => u32::from(self.pllcr_read_value()),
            REG_PLLFDIVR => u32::from(self.pllfdivr),
            REG_PLLFDIVENR => u32::from(self.pllfdivenr),
            _ => 0,
        })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}

impl Timed for Pll {
    fn next_due(&self) -> Time {
        clock::time(self.tick_due())
    }

    fn advance(&mut self, now: Time, _: &mut Ctx) {
        self.tick(clock::ticks(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_the_recorded_one() {
        let (mut regs, mut holes) = (0, 0);
        for off in (0..WINDOW_BYTES).step_by(2) {
            match REGS.slot(off) {
                Some(ngfxe_emu_bus::Slot::Reg(_)) => regs += 1,
                Some(ngfxe_emu_bus::Slot::Reserved) => holes += 1,
                _ => {}
            }
        }
        assert_eq!((regs, holes), (3, 9));
        assert_eq!(PLLCR_LEGAL_MASK, 0x2FF1);
        assert_eq!(NREGS, 20);
    }
}
