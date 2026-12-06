// SPDX-License-Identifier: MPL-2.0

//! What every ARM core of the crate shares: the register numbers, the privilege modes and their banks, the PSR's bits,
//! the exception vectors, what a step did, the interrupt inputs, and the debug port's register names and breakpoints.

use ngfxe_emu_core::IrqInputs;

/// `ARM_SP`.
pub const SP: usize = 13;
/// `ARM_LR`.
pub const LR: usize = 14;
/// `ARM_PC`.
pub const PC: usize = 15;

/// The privilege modes (`enum PrivilegeMode`). A mode field may also hold an invalid value; the core stores and
/// banks it as mGBA does (no bank, "has an SPSR").
pub mod mode {
    /// User.
    pub const USER: u32 = 0x10;
    /// FIQ.
    pub const FIQ: u32 = 0x11;
    /// IRQ.
    pub const IRQ: u32 = 0x12;
    /// Supervisor.
    pub const SUPERVISOR: u32 = 0x13;
    /// Abort.
    pub const ABORT: u32 = 0x17;
    /// Undefined.
    pub const UNDEFINED: u32 = 0x1B;
    /// System.
    pub const SYSTEM: u32 = 0x1F;

    /// Whether `m` is one of the seven modes' values.
    #[must_use]
    #[inline]
    pub const fn is_valid(m: u32) -> bool {
        matches!(m, USER | FIQ | IRQ | SUPERVISOR | ABORT | UNDEFINED | SYSTEM)
    }
}

/// The exception vectors (`enum ExecutionVector`).
pub mod vector {
    /// Reset.
    pub const RESET: u32 = 0x00;
    /// Undefined instruction.
    pub const UNDEF: u32 = 0x04;
    /// SWI.
    pub const SWI: u32 = 0x08;
    /// Prefetch abort.
    pub const PABT: u32 = 0x0C;
    /// Data abort.
    pub const DABT: u32 = 0x10;
    /// IRQ.
    pub const IRQ: u32 = 0x18;
    /// FIQ.
    pub const FIQ: u32 = 0x1C;
}

/// CPSR bits.
pub mod psr {
    /// N.
    pub const N: u32 = 1 << 31;
    /// Z.
    pub const Z: u32 = 1 << 30;
    /// C.
    pub const C: u32 = 1 << 29;
    /// V.
    pub const V: u32 = 1 << 28;
    /// I (IRQ disable).
    pub const I: u32 = 1 << 7;
    /// F (FIQ disable).
    pub const F: u32 = 1 << 6;
    /// T (Thumb).
    pub const T: u32 = 1 << 5;
    /// The mode field.
    pub const MODE: u32 = 0x1F;
}

/// `enum RegisterBank` of a mode (`ARMSelectBank`): User, System and anything invalid have none (0).
#[must_use]
#[inline]
pub const fn select_bank(m: u32) -> usize {
    match m {
        mode::FIQ => 1,
        mode::IRQ => 2,
        mode::SUPERVISOR => 3,
        mode::ABORT => 4,
        mode::UNDEFINED => 5,
        _ => 0,
    }
}

/// `ARMSetPrivilegeMode`'s banking, shared by both cores: mode `from`'s r13, r14 and SPSR go to their bank and mode
/// `to`'s come out, and r8–r12 too where FIQ is on either side (slots 2–6 of the User and FIQ banks). Returns `true`
/// when the banks moved; two modes of one bank move nothing. The caller sets the mode field.
#[inline(always)]
pub(crate) fn switch_bank(
    r: &mut [u32; 16],
    spsr: &mut u32,
    banked: &mut [[u32; 7]; 6],
    banked_spsr: &mut [u32; 6],
    from: u32,
    to: u32,
) -> bool {
    let new_bank = select_bank(to);
    let old_bank = select_bank(from);
    if new_bank == old_bank {
        return false;
    }
    if to == mode::FIQ || from == mode::FIQ {
        let old_fiq = usize::from(old_bank == 1);
        let new_fiq = usize::from(new_bank == 1);
        banked[old_fiq][2..7].copy_from_slice(&r[8..13]);
        r[8..13].copy_from_slice(&banked[new_fiq][2..7]);
    }
    banked[old_bank][0] = r[SP];
    banked[old_bank][1] = r[LR];
    r[SP] = banked[new_bank][0];
    r[LR] = banked[new_bank][1];
    banked_spsr[old_bank] = *spsr;
    *spsr = banked_spsr[new_bank];
    true
}

/// `_ARMModeHasSPSR`: every mode but User and System, invalid ones included.
#[must_use]
#[inline]
pub(crate) const fn mode_has_spsr(m: u32) -> bool {
    m != mode::SYSTEM && m != mode::USER
}

/// What a core's step did ([`mgba::Arm7tdmi::step`](crate::mgba::Arm7tdmi::step), [`Arm::step`](crate::Arm::step)).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StepResult {
    /// One instruction ran.
    Ran,
    /// One instruction ran, one of its accesses was refused, and the data abort was taken after it.
    DataAbort,
    /// No instruction ran: its fetch had been refused, and the prefetch abort was taken in its place.
    PrefetchAbort,
}

/// The debug port's registers by index: r0–r15 (r15 the next instruction's address), the CPSR, the current mode's SPSR.
pub(crate) const REG_NAMES: [&str; 18] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc", "cpsr", "spsr",
];

/// How many execution breakpoints a core's debug port holds.
pub(crate) const BREAKPOINTS: usize = 8;

/// The ARM's interrupt inputs as bits of an [`IrqInputs`] mask: nIRQ.
pub const IRQ_LINE: IrqInputs = IrqInputs(1 << 0);
/// ... and nFIQ.
pub const FIQ_LINE: IrqInputs = IrqInputs(1 << 1);
