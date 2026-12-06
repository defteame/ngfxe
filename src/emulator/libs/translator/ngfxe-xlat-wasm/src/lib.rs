// SPDX-License-Identifier: MPL-2.0

//! **The translator's browser executor**: the engine's IR as wasm modules generated at run time, over the core's memory
//! and table. Generating wasm at run time is the only code generation a browser allows (Safari on the iPhone included);
//! the browser's engine compiles it, and the blocks run under the guest's dispatcher like every other executor's.
//!
//! ```text
//! the IR (ngfxe_xlat::ir::Func)
//!       │  lower: one wasm function a block (i64 locals, structured control, fields at their offsets)
//!       ▼
//! a module of a batch of blocks (lower::module: the core's memory, table and trampolines imported)
//!       │  Host::instantiate (js::JsHost: new WebAssembly.Module, its element segment into the core's table)
//!       ▼
//! a table index: the block called through the table (call_indirect), as a function pointer of the core's module
//! ```
//!
//! **Exact**: a block's wasm has the IR's own semantics (`ngfxe_xlat::ir::fold_bin`, `fold_un`; the safe executor's
//! masks). The translator's lockstep test holds it to the interpreter: its wasm half runs the recorded worlds in Node
//! and in Chrome (`tools/lab/ngfxe-xlat-web`).
//!
//! `no_std` + `alloc`; no host access but the engine's compiler, no global state; `unsafe` only in `js` (the call through
//! the table and the trampolines' context, listed in `repo-policy.toml`).

#![no_std]

extern crate alloc;

pub mod exec;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub mod js;
pub mod lower;
pub mod maker;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod maker_hook;
