// SPDX-License-Identifier: MPL-2.0

//! Devices: what answers an MMIO access.
//!
//! A [`Device`]'s `read` and `write` get `&mut self` and `&mut Effects` and nothing else of the machine; its `reset`
//! runs outside any callback with the whole context (a reset posts to and cancels from the scheduler directly). The
//! node's [`DeviceSet`] dispatches with a `match` on a [`DevId`] over statically composed devices, so no access pays a
//! `dyn` call.

use ngfxe_emu_core::{Access, AccessCtx, Ctx, Effects, Fidelity, NetId, ResetKind, Width};

use crate::store::Stores;

/// A device of one node: an index the node's [`DeviceSet`] matches on.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct DevId(pub u16);

/// One device model.
///
/// Every model declares its fidelity as a literal
/// (`const FIDELITY: Fidelity = Fidelity { device: "…", rung: Rung::L1, target: Rung::L2 };`). Where none was
/// declared, `rung` is the rung the port stands on and `target` equals it, with a comment saying so.
/// `cargo xtask check-debt` holds the fidelity-debt register to these literals.
pub trait Device {
    /// The model's declared fidelity (its name is the fidelity-debt register's key).
    const FIDELITY: Fidelity;
    /// A read of `a.width` at device offset `a.off`.
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32;
    /// A write of `value` (in the low `a.width` bytes) at device offset `a.off`.
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects);
    /// A side-effect-free read for debuggers only: never clears a W1C bit, pops a FIFO or counts. `None` where the
    /// model cannot say without a side effect.
    fn peek(&self, off: u32, width: Width) -> Option<u32>;
    /// A peek that counts, for a device whose peeks are counted state (the NOR's `n_peek`).
    fn peek_counted(&mut self, off: u32, width: Width) -> Option<u32> {
        self.peek(off, width)
    }
    /// A reset of `kind`, outside any callback.
    fn reset(&mut self, kind: ResetKind, cx: &mut Ctx);
}

/// Why an access reached the fault path; the part answers per kind.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum BusFaultKind {
    /// No region decodes the address.
    Undecoded = 0,
    /// A write to a region that is not writable.
    ReadOnly = 1,
    /// A width the region does not accept.
    Width = 2,
    /// An instruction fetch no executable region backs.
    Fetch = 3,
}

/// The silicon's answer to one faulting access.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BusFault {
    /// The bus aborts it: the processor takes the abort into the guest's vector.
    pub abort: bool,
    /// Why, in the part's words, for the report.
    pub source: &'static str,
}

/// The node's devices, dispatched by id.
pub trait DeviceSet {
    /// A read of device `dev`. `stores` is the node's stores, for a device that owns one.
    fn read(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32;
    /// A write to device `dev`.
    fn write(&mut self, dev: DevId, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects);
    /// A drain applies a raise: the node's interrupt fabric sets the source's latch at once. Every raise is applied,
    /// repeats included.
    fn raise(&mut self, net: NetId);
    /// A drain applies a lower: the fabric clears the source's latch.
    fn lower(&mut self, net: NetId);
    /// The part's answer to a faulting access (the bus-fault hook), asked only for [`AccessCtx::from_cpu`] accesses
    /// and fetches. `None`: the fault policy decides.
    fn bus_fault(
        &mut self,
        kind: BusFaultKind,
        ac: &AccessCtx,
        addr: u32,
        size: u8,
        is_write: bool,
    ) -> Option<BusFault> {
        let _ = (kind, ac, addr, size, is_write);
        None
    }
    /// A side-effect-free read of device `dev` for debuggers.
    fn peek(&self, dev: DevId, off: u32, width: Width) -> Option<u32> {
        let _ = (dev, off, width);
        None
    }
}
