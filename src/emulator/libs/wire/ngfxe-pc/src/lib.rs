// SPDX-License-Identifier: MPL-2.0

//! The PC's sans-IO protocol engines: FBUS v2 and Phonet, the IrDA and Bluetooth stacks with OBEX, PC operations as jobs
//! (`docs/architecture/apps.md#content-install`).
//!
//! **Driven, never driving.** The caller owns the wire and the clock: it feeds an engine ([`io::Io::input`]), drains
//! it ([`io::Io::output`]) and polls it again at its deadline ([`io::Io::deadline`]). An operation is an `async fn`
//! whose only waits are [`io`]'s two leaf futures, so it reads as the tool's sequence it reproduces. It sends the same
//! frames in the same order, with the same timeouts and retries, on the wall clock (`ngfxe-pc-tcp`, checked by the
//! host-link tests) and on guest time (`ngfxe-hostlink`'s `virtual_pc`, natively and in the browser's worker).
//! Nothing here reads a clock, a socket, a file or the environment: the crate builds for `wasm32v1-none`, which has
//! no std.
//!
//! **Layer `wire`, class `ns`** (`repo-policy.toml`): it depends only on the codecs beside it (FBUS: `ngfxe-phonet`; the
//! air around a Bluetooth controller: `ngfxe-bluetooth`) and the base layer, and knows nothing of the machine it talks to.
//! It stays out of `host-adapters`, a layer that may touch the host.
//!
//! **Clean room** (`CONTRIBUTING.md#data-and-the-clean-room`). gnokii and Gammu (GPL) and the Linux IrDA stack were
//! read for the wire's facts only (frame layouts, message ids, the order of requests, timeouts); nothing is copied
//! from them. The IrDA layers follow the IrDA Association's published specifications (IrPHY 1.4, IrLAP 1.1, IrLMP 1.1,
//! Tiny TP 1.1, IrOBEX 1.2), the Bluetooth layers the core specification 1.1 and its profiles; pairing is its outcome
//! alone, with no key computed and nothing ciphered. PPP follows its RFCs. What a Symbian phone says over it was read
//! in the phone's own software, and plptools (GPL) for the numbers and layouts of the older protocol it grew from.

#![no_std]

extern crate alloc;

pub mod bluetooth;
pub mod error;
pub mod fbus;
pub mod files;
pub mod io;
pub mod irda;
pub mod job;
pub mod mrouter;
pub mod obex;
pub mod ppp;
pub mod sync;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod trace;
pub mod usb;
pub mod virtual_pc;

pub use error::{Error, Trouble};
pub use io::Io;
pub use job::{Arrival, Ask, FolderPut, Job, JobId, Outcome, Pc, Transport, Update};

/// `b[i..j]` clamped to `b` (empty past the end): a field an answer may cut short.
pub(crate) fn sl(b: &[u8], i: usize, j: usize) -> &[u8] {
    let j = j.min(b.len());
    &b[i.min(j)..j]
}
