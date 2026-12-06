// SPDX-License-Identifier: MPL-2.0

//! ARM interpreters: mGBA's ARM7TDMI, its quirks and trace hooks; the ARMv4T architecture core, the TI925T's MMU and CP15.
//!
//! - [`mgba`]: [`mgba::Arm7tdmi<V, B>`](mgba::Arm7tdmi), every UPP phone's MCU: mGBA's ARM7TDMI core with the DCT-4's
//!   changes and the binding around it, its records, tripwire, LST1 and the run-ahead's accelerators.
//! - [`arch`]: [`Arm<V, B>`], ARMv4T as the architecture manual writes it, with the variant's MMU and system control
//!   coprocessor; [`Ti925tLe`] is the TIKU phones' (the 6230) TI925T, with [`SectionMmu`] and [`Ti925tCp15`].
//! - The rest is what a core and its node share: the bus ([`ArmBus`]), the variants ([`CoreVariant`]), the MMU seam
//!   ([`Mmu`]), the coprocessor seam ([`Coprocessor`]), the abort record ([`abort`]) and the register numbers, modes,
//!   PSR bits, vectors and interrupt inputs ([`regs`]).

#![no_std]

extern crate alloc;

pub mod abort;
pub mod arch;
pub mod bus;
pub mod cp;
pub mod mgba;
pub mod mmu;
pub mod regs;
pub mod variant;

pub use crate::abort::{CpuAbort, SourceBuf};
pub use crate::arch::Arm;
pub use crate::bus::{Ack, ArmBus, Data, FetchRegion, WaitStates};
pub use crate::cp::{Coprocessor, CpReg, CpWrite, NoCoprocessor, Ti925tCp15};
pub use crate::mmu::{Mmu, NoMmu, SectionMmu};
pub use crate::regs::{FIQ_LINE, IRQ_LINE, LR, PC, SP, StepResult, mode, psr, select_bank, vector};
pub use crate::variant::{Arm7tdmiBe32, Arm7tdmiLe, CoreVariant, Endian, Ti925tLe};
