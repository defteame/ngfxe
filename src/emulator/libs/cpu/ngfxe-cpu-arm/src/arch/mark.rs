// SPDX-License-Identifier: MPL-2.0

//! The core between two instructions, taken and set again: for a node that runs the core ahead of its steps and sets it
//! back, or sets it where a recorded pass of a loop leaves it.
//!
//! A mark ([`ArchMark`]) holds what an ordinary instruction moves: the current mode's registers, CPSR, the current SPSR
//! and the counts that grow with every instruction (the instructions run, which the state section saves; the clock's
//! count since its origin, in eighths of a cycle; the eighths of the memory's fold among them, the census's). What else
//! a run can move is in [`ArchEvents`]: an exception taken, the bank's mode, the wait, a coprocessor write, a write to
//! another mode's registers, the MMU's regime, what a regime lag keeps. Setting a mark again is exact over instructions that moved none of these,
//! which the caller checks by comparing the events before and after. The memory they wrote is the caller's: the bus is
//! the node's. The census ([`Census`](crate::arch::Census)) moves with the mark: by the instructions and the eighths
//! between the core and the mark, its fold to the mark's.
//!
//! Neither is state. The fetch window and the MMU's TLB, which are not state either, need nothing: the window is derived
//! again when the pc leaves it, and a TLB entry stays what the table holds.

use crate::arch::Arm;
use crate::bus::ArmBus;
use crate::mmu::Mmu;
use crate::regs::psr;
use crate::variant::CoreVariant;

/// What an ordinary instruction moves ([`Arm::mark`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct ArchMark {
    /// r0–r15 of the current mode, r15 the next instruction's address.
    pub r: [u32; 16],
    /// CPSR.
    pub cpsr: u32,
    /// The current mode's SPSR.
    pub spsr: u32,
    /// The instructions run, as the state section saves them (`ArchCounts::steps`).
    pub steps: u64,
    /// The eighths of a cycle run (or idled) since the clock's origin ([`Arm::count`]).
    pub since: u64,
    /// The eighths of the memory's fold the core charged since it was made or loaded (the census's,
    /// [`Census::fold`](crate::arch::Census::fold)).
    pub fold: u64,
}

/// What a run can move besides its marks ([`Arm::events`]). Equal before and after a run: its instructions moved their
/// marks and memory alone.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct ArchEvents {
    /// The exceptions taken: undefined instructions, SWIs, prefetch aborts, data aborts, IRQs, FIQs.
    pub exceptions: [u64; 6],
    /// The mode whose registers are current.
    pub bank_mode: u32,
    /// The core waits for an interrupt.
    pub waiting: bool,
    /// The coprocessor's writes (`MCR`), whatever they wrote.
    pub cp_writes: u64,
    /// The writes to another mode's registers: a user-bank `LDM^` in a mode with its own bank.
    pub bank_writes: u64,
    /// The MMU's generation: its regime.
    pub regime: u32,
    /// The instructions the regime lag keeps (always 0 without one, [`CoreVariant::REGIME_LAG`]).
    pub kept: u8,
}

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// The core's mark now, between two instructions.
    #[must_use]
    #[inline]
    pub fn mark(&self) -> ArchMark {
        ArchMark {
            r: self.regs.r,
            cpsr: self.regs.cpsr,
            spsr: self.regs.spsr,
            steps: self.counts.steps,
            since: self.run.since,
            fold: self.census.fold,
        }
    }

    /// Sets the core to mark `m`, its counts with it, and the census by what lies between: the instructions and the
    /// eighths, the fold to `m`'s. Exact where the instructions since `m` (or up to it) moved no [`ArchEvents`]; the bank
    /// is switched to `m`'s mode, so a mark of another mode leaves the banks consistent, not as they were.
    #[inline]
    pub fn set_mark(&mut self, m: &ArchMark) {
        self.switch_bank(m.cpsr & psr::MODE);
        self.regs.r = m.r;
        self.regs.cpsr = m.cpsr;
        self.regs.spsr = m.spsr;
        let c = &mut self.census;
        c.insns = c.insns.wrapping_add(m.steps.wrapping_sub(self.counts.steps));
        c.units = c.units.wrapping_add(m.since.wrapping_sub(self.run.since));
        c.fold = m.fold;
        self.counts.steps = m.steps;
        self.run.since = m.since;
        self.dabt = None;
        self.branched = false;
    }

    /// What a run can move besides its marks, now.
    #[must_use]
    #[inline]
    pub fn events(&self) -> ArchEvents {
        let c = &self.counts;
        ArchEvents {
            exceptions: [c.undef, c.swi, c.pabt, c.dabt, c.irq, c.fiq],
            bank_mode: self.regs.bank_mode,
            waiting: self.waiting,
            cp_writes: self.cp_writes,
            bank_writes: self.bank_writes,
            regime: self.mmu.generation(),
            kept: self.prefetched.count,
        }
    }
}
