// SPDX-License-Identifier: MPL-2.0

//! The coprocessor seam: what a core variant's coprocessor answers to the instructions addressed to it.
//!
//! A variant names its system control coprocessor (`CoreVariant::Cp15`). The core decodes `MCR`/`MRC` into a
//! [`CpReg`] and asks it, taking the undefined instruction exception where it answers `None`. The coprocessor is
//! generic over the variant's [`Mmu`]: a concrete coprocessor names its concrete MMU and writes the registers a
//! translation obeys through that type's methods. The mGBA core asks no coprocessor and refuses a variant that has
//! one (`mgba::Arm7tdmi::new`).

use crate::mmu::Mmu;

pub mod ti925t;

pub use self::ti925t::{Ti915tIds, Ti925tCp15, Ti925tIds, TiIds};

/// The coprocessor register an `MCR` or `MRC` names: `MCR p<cp>, <opc1>, Rd, c<crn>, c<crm>, <opc2>`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CpReg {
    /// The coprocessor's number (bits 11:8).
    pub cp: u8,
    /// The first opcode (bits 23:21).
    pub opc1: u8,
    /// The primary register (bits 19:16).
    pub crn: u8,
    /// The additional register (bits 3:0).
    pub crm: u8,
    /// The second opcode (bits 7:5).
    pub opc2: u8,
}

impl CpReg {
    /// The register an `MCR` or `MRC` opcode names (its condition, direction and `Rd` aside).
    #[must_use]
    #[inline]
    pub const fn of(op: u32) -> Self {
        Self {
            cp: ((op >> 8) & 0xF) as u8,
            opc1: ((op >> 21) & 7) as u8,
            crn: ((op >> 16) & 0xF) as u8,
            crm: (op & 0xF) as u8,
            opc2: ((op >> 5) & 7) as u8,
        }
    }

    /// The system control coprocessor's register `p15, opc1, c<crn>, c<crm>, opc2`.
    #[must_use]
    pub const fn p15(opc1: u8, crn: u8, crm: u8, opc2: u8) -> Self {
        Self {
            cp: 15,
            opc1,
            crn,
            crm,
            opc2,
        }
    }
}

/// What a coprocessor write changed that a core keeps a copy of.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CpWrite {
    /// Nothing a core keeps: carry on.
    Done,
    /// The translation regime (the table base, the domains, a TLB entry invalidated, the FCSE id): the core drops its
    /// fetch window.
    Regime,
    /// The control register (the MMU on or off, its fetch permissions, the vectors): the core drops its fetch window,
    /// and where the MMU's generation moved, a variant with a regime lag
    /// ([`CoreVariant::REGIME_LAG`](crate::CoreVariant::REGIME_LAG)) runs the instructions after the write as fetched
    /// before it.
    Control,
    /// The instruction cache invalidated over `len` bytes from `va` (`len` 0: the whole cache): a hint for whatever
    /// keeps code made from memory (the code pages, a translator).
    Code {
        /// The first virtual address.
        va: u32,
        /// The bytes, 0 for every address.
        len: u32,
    },
    /// Wait for an interrupt: the core executes nothing more until an interrupt input is asserted (whether or not
    /// the CPSR masks it), then goes on, taking the interrupt if it is unmasked.
    Wait,
}

/// A core variant's coprocessor.
pub trait Coprocessor<M: Mmu>: Clone + Default + 'static {
    /// Whether it answers at all: `false` (only [`NoCoprocessor`]) lets a core leave every call out at compile time.
    const PRESENT: bool = true;

    /// `MRC`: the register's value, or `None` when the instruction is undefined. `privileged`: the mode is not User.
    fn read(&mut self, mmu: &M, reg: CpReg, privileged: bool) -> Option<u32>;

    /// `MCR`: what the write changed, or `None` when the instruction is undefined.
    fn write(&mut self, mmu: &mut M, reg: CpReg, value: u32, privileged: bool) -> Option<CpWrite>;

    /// `CDP`, `LDC` or `STC` (`opcode` whole): whether the coprocessor took it; `false` (the default) is undefined.
    fn other(&mut self, opcode: u32) -> bool {
        let _ = opcode;
        false
    }

    /// The exception vectors' base: 0 (the default), or `0xFFFF0000` for high vectors.
    fn vectors(&self) -> u32 {
        0
    }

    /// Every register to its reset value (a reset of the part).
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// No coprocessor: every coprocessor instruction is undefined, at no cost.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NoCoprocessor;

impl<M: Mmu> Coprocessor<M> for NoCoprocessor {
    const PRESENT: bool = false;

    #[inline(always)]
    fn read(&mut self, mmu: &M, reg: CpReg, privileged: bool) -> Option<u32> {
        let _ = (mmu, reg, privileged);
        None
    }

    #[inline(always)]
    fn write(&mut self, mmu: &mut M, reg: CpReg, value: u32, privileged: bool) -> Option<CpWrite> {
        let _ = (mmu, reg, value, privileged);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mmu::NoMmu;

    #[test]
    fn an_mcr_names_its_register() {
        // MCR p15, 0, r0, c7, c10, 4 (drain the write buffer) and MRC p15, 0, r1, c1, c0, 0 (the control register)
        assert_eq!(CpReg::of(0xEE07_0F9A), CpReg::p15(0, 7, 10, 4));
        assert_eq!(CpReg::of(0xEE11_1F10), CpReg::p15(0, 1, 0, 0));
        // a coprocessor other than 15, every field at its top
        let r = CpReg::of(0xEEFF_EEFF);
        assert_eq!((r.cp, r.opc1, r.crn, r.crm, r.opc2), (14, 7, 15, 15, 7));
    }

    #[test]
    fn no_coprocessor_answers_nothing() {
        let mut c = NoCoprocessor;
        let mut m = NoMmu;
        let reg = CpReg::p15(0, 0, 0, 0);
        assert_eq!(c.read(&m, reg, true), None);
        assert_eq!(c.write(&mut m, reg, 1, true), None);
        assert!(!Coprocessor::<NoMmu>::other(&mut c, 0xEE00_0000));
        const { assert!(!<NoCoprocessor as Coprocessor<NoMmu>>::PRESENT) };
        assert_eq!(size_of::<NoCoprocessor>(), 0);
    }
}
