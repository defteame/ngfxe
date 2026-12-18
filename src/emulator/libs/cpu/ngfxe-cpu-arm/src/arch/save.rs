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

use crate::arch::{ArchCounts, ArchRegs, Arm, Census};
use crate::bus::ArmBus;
use crate::cp::ti925t::Ti925tRegs;
use crate::variant::Ti925tLe;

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
