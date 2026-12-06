// SPDX-License-Identifier: MPL-2.0

//! `NullDsp`: nothing behind the MDI.
//!
//! As a [`MailboxModel`] it never services the rings, announces itself or answers: the MCU's own reaction (its
//! device-sync reset `0x18`, its liveness reset `0x09`) is the measurement. As an agent ([`Processor`], [`RunOn`]) it
//! is gated for good; the goldens run with one registered beside the UPP node's MCU and must not move. It has no state
//! and saves no section.

use ngfxe_emu_core::{AddrRange, DebugPort, IrqInputs, Leaf, Processor, ResetKind, RunExit, RunOn, Time};
use ngfxe_emu_state::Visitor;

use crate::mdi::MdiPort;
use crate::model::MailboxModel;
use crate::ports::{DspPorts, Wiring};
use ngfxe_emu_core::DspImpl;

/// Nothing behind the mailbox; a permanently gated agent.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NullDsp;

impl MailboxModel for NullDsp {
    fn kind(&self) -> DspImpl {
        DspImpl::Null
    }
    fn dspmif_write<W: Wiring + ?Sized>(&mut self, _: u32, _: u32, _: u64, _: &mut DspPorts<'_, W>) -> bool {
        false
    }
    fn regevent(&mut self, _: u32) {}
    fn silence<W: Wiring + ?Sized>(&mut self, _: u64, _: &mut DspPorts<'_, W>) {}
    fn reset<W: Wiring + ?Sized>(&mut self, _: u64, _: &mut DspPorts<'_, W>) {}
    fn tick<W: Wiring + ?Sized>(&mut self, _: u64, _: &mut DspPorts<'_, W>) {}
    fn tick_due<M: MdiPort + ?Sized>(&self, _: &M, _: Option<u16>) -> u64 {
        u64::MAX
    }
    fn section(&self) -> Option<Leaf> {
        None
    }
    fn visit(&mut self, _: &mut dyn Visitor) {}
}

impl DebugPort for NullDsp {
    fn reg_count(&self) -> usize {
        0
    }
    fn reg_name(&self, _: usize) -> &str {
        ""
    }
    fn reg(&self, _: usize) -> Option<u64> {
        None
    }
    fn set_reg(&mut self, _: usize, _: u64) -> bool {
        false
    }
    fn pc(&self) -> u64 {
        0
    }
    fn add_breakpoint(&mut self, _: u64, _: bool) -> bool {
        false
    }
    fn remove_breakpoint(&mut self, _: u64, _: bool) -> bool {
        false
    }
}

impl Processor for NullDsp {
    fn set_irq_inputs(&mut self, _: IrqInputs) {}
    fn reset(&mut self, _: ResetKind) {}
    fn invalidate_code(&mut self, _: AddrRange) {}
    fn visit(&mut self, _: &mut dyn Visitor) {}
    fn debug(&mut self) -> &mut dyn DebugPort {
        self
    }
}

impl<B: ?Sized> RunOn<B> for NullDsp {
    /// Never runs: its gate is closed for good.
    fn run(&mut self, _: &mut B, _: Time) -> RunExit {
        RunExit::Gated
    }
}
