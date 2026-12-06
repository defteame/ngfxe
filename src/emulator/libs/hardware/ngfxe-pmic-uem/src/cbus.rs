// SPDX-License-Identifier: MPL-2.0

//! The target side of the CBUS: what a CBUS target is handed when the master retires a transfer. The master (the UIF's
//! registers, engine and completion barrier) and the port it retires into belong to the UIF (`ngfxe-ip-upp`); the node
//! implements that port with [`Uem::cbus_read`](crate::Uem::cbus_read) and [`Uem::cbus_write`](crate::Uem::cbus_write).
//! The UEM checks a transfer against [`CBUS_DEVICE`](crate::CBUS_DEVICE) and [`NREGS`](crate::NREGS).
//!
//! A target is keyed on `(device, register, bits)`. It is entered at the transfer's completion from the CBUS tick,
//! never from inside a register callback (the tick refuses to retire while one runs). The target opens its own device
//! bracket there, so what it raises or posts is deferred and counted although the step is in its device phase
//! (`docs/architecture/machine.md#effects`). A watchdog kick therefore costs two counted posts: the master's barrier in
//! the CPU's bracket and the watchdog's wake-up in this one.
//!
//! `bits` is the actual width (8, 16 or 32), not `UIFCBDLR`'s encoded `actual − 1`. A write's `value` and a read's
//! result are right-justified, and the master masks both to `bits`. `origin` is the access context of the CPU store
//! that set the start bit, replayed so the `(pc, addr)` key survives the seam. Its time is the launch instant (the
//! context's `now` is the completion instant), and the CPU never takes an abort on it.

use ngfxe_emu_core::AccessCtx;

/// One transfer as the master hands it to its target at completion.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Transfer {
    /// The access context of the store that set the start bit (`from_cpu` false).
    pub origin: AccessCtx,
    /// The CBUS device addressed.
    pub device: u8,
    /// The register.
    pub reg: u8,
    /// The actual width in bits.
    pub bits: u8,
}
