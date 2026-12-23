// SPDX-License-Identifier: MPL-2.0

//! The TI925T core but its TLB, taken and set again: for a node that runs the core ahead of its steps and must put it
//! back across an instruction that moved an event ([`ArchEvents`](super::ArchEvents)).
//!
//! A mark ([`ArchMark`](super::ArchMark)) holds what an ordinary instruction moves. An exception writes besides another
//! mode's LR and SPSR, its count and, for an abort, the fault registers; a coprocessor write moves CP15 or the MMU; a
//! mode change swaps the banks. A save holds all of it: every register the state section saves ([`super::state`]),
//! the wait, the instructions and the eighths since the clock's origin, and the census ([`Census`]), which is not state
//! but moves with a mark. So a run that kept only ordinary instructions after a save is set back to any of its marks by
//! the save, then the mark ([`Arm::set_mark`]), whatever the instruction after that mark moved.
//!
//! The TLB and the fetch window are not state: a save set again empties the TLB only where the MMU's registers differ
//! from the save's, as a load does, and the window is derived again.

use ngfxe_emu_core::Breakpoints;

use crate::arch::{ArchCounts, ArchRegs, Arm, Census, Prefetched};
use crate::bus::ArmBus;
use crate::cp::ti925t::Ti925tRegs;
use crate::mmu::TlbCounts;
use crate::regs::BREAKPOINTS;
use crate::variant::{Ti915tLe, Ti925tLe};

/// The TI925T core between two instructions, its TLB aside ([`Arm::save`]).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ArchSave {
    /// Every mode's registers, the bank's mode with them.
    regs: ArchRegs,
    /// The counts the state section saves.
    counts: ArchCounts,
    /// The core waits for an interrupt.
    waiting: bool,
    /// The eighths of a cycle run (or idled) since the clock's origin ([`Arm::count`]).
    since: u64,
    /// What the core charged ([`Census`]).
    census: Census,
    /// CP15's registers.
    cp15: Ti925tRegs,
    /// The MMU's control, TTB, DACR, FSR, FAR and FCSE.
    mmu: [u32; 6],
}

impl<B: ArmBus> Arm<Ti925tLe, B> {
    /// The core now, between two instructions.
    #[must_use]
    pub fn save(&self) -> ArchSave {
        ArchSave {
            regs: self.regs.clone(),
            counts: self.counts.clone(),
            waiting: self.waiting,
            since: self.run.since,
            census: self.census,
            cp15: self.cp15.regs(),
            mmu: self.mmu_regs(),
        }
    }

    /// Sets the core to save `s`, taken from it between two instructions: every mode's registers, the counts, the wait,
    /// the census, CP15 and the MMU's registers (the TLB emptied only where these differ).
    pub fn restore(&mut self, s: &ArchSave) {
        self.regs.clone_from(&s.regs);
        self.counts.clone_from(&s.counts);
        self.waiting = s.waiting;
        self.run.since = s.since;
        self.census = s.census;
        if self.cp15.regs() != s.cp15 {
            self.cp15.set_regs(s.cp15);
        }
        if self.mmu_regs() != s.mmu {
            let [control, ttb, dacr, fsr, far, fcse] = s.mmu;
            self.mmu.load(control, ttb, dacr, fsr, far, fcse);
        }
        self.dabt = None;
        self.branched = false;
        self.drop_window();
    }

    /// Whether CP15's and the MMU's registers are save `s`'s: a coprocessor write since it that left them so (a cache's
    /// or the TLB's operation) moved nothing [`Arm::restore`] puts back.
    #[must_use]
    pub fn coprocessors_as(&self, s: &ArchSave) -> bool {
        self.cp15.regs() == s.cp15 && self.mmu_regs() == s.mmu
    }

    /// The MMU's registers, in [`ArchSave::mmu`]'s order.
    fn mmu_regs(&self) -> [u32; 6] {
        let m = &self.mmu;
        [m.control(), m.ttb(), m.dacr(), m.fsr(), m.far(), m.fcse()]
    }
}

/// The TI915T core between two instructions, its TLB aside: the TI925T's [`ArchSave`], and what that core has beside
/// (the TLB lockdown, what the regime lag keeps). The TLB's counts stand for its entries.
#[derive(Clone, Debug)]
pub struct Ti915tSave {
    regs: ArchRegs,
    counts: ArchCounts,
    waiting: bool,
    since: u64,
    census: Census,
    cp15: Ti925tRegs,
    lockdown: [u32; 2],
    mmu: [u32; 6],
    prefetched: Prefetched,
    tlb: TlbCounts,
    /// The breakpoint just reported, whose instruction runs next.
    bps: Breakpoints<BREAKPOINTS>,
}

impl<B: ArmBus> Arm<Ti915tLe, B> {
    /// The core now, between two instructions.
    #[must_use]
    pub fn save(&self) -> Ti915tSave {
        Ti915tSave {
            regs: self.regs.clone(),
            counts: self.counts.clone(),
            waiting: self.waiting,
            since: self.run.since,
            census: self.census,
            cp15: self.cp15.regs(),
            lockdown: self.cp15.tlb_lockdown(),
            mmu: self.page_mmu_regs(),
            prefetched: self.prefetched,
            tlb: self.mmu.counts(),
            bps: self.run.bps,
        }
    }

    /// Sets the core to save `s`, taken from it between two instructions, as [`Arm::<Ti925tLe, B>::restore`] does. The
    /// TLB empties where it took an entry or lost one since, as the tables it was filled from may be put back with the
    /// core; else it is as it was.
    pub fn restore(&mut self, s: &Ti915tSave) {
        self.regs.clone_from(&s.regs);
        self.counts.clone_from(&s.counts);
        self.waiting = s.waiting;
        self.run.since = s.since;
        self.census = s.census;
        if self.cp15.regs() != s.cp15 {
            self.cp15.set_regs(s.cp15);
        }
        if self.cp15.tlb_lockdown() != s.lockdown {
            self.cp15.set_tlb_lockdown(s.lockdown);
        }
        let [control, ttb, dacr, fsr, far, fcse] = s.mmu;
        if self.mmu.counts() != s.tlb {
            self.mmu.load(control, ttb, dacr, fsr, far, fcse);
        } else if self.page_mmu_regs() != s.mmu {
            // no write of the table base or the control register: either empties the TLB
            self.mmu.set_dacr(dacr);
            self.mmu.set_fsr(fsr);
            self.mmu.set_far(far);
            self.mmu.set_fcse(fcse);
            if self.page_mmu_regs() != s.mmu {
                self.mmu.load(control, ttb, dacr, fsr, far, fcse);
            }
        }
        self.prefetched = s.prefetched;
        self.run.bps = s.bps;
        self.dabt = None;
        self.branched = false;
        self.drop_window();
    }

    /// The page MMU's registers, in [`Ti915tSave::mmu`]'s order.
    fn page_mmu_regs(&self) -> [u32; 6] {
        let m = &self.mmu;
        [m.control(), m.ttb(), m.dacr(), m.fsr(), m.far(), m.fcse()]
    }
}
