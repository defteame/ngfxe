// SPDX-License-Identifier: MPL-2.0

//! The line sink for a cable session's trace (`ngfxe fbus --trace`) and an IrDA peer's protocol log (`ngfxe irda`),
//! bytes in `ngfxe_bytes::hex`'s spaced hex. `fbus::Trace` and `irda::Log` are this type under their modules' names.

use alloc::boxed::Box;

/// A line sink the caller provides, handed each line as it is made.
pub type Log = Box<dyn FnMut(&str) + Send>;
