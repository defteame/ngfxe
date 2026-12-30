// SPDX-License-Identifier: MPL-2.0

//! **The translator's engine**: the IR, its builder and clean-up, the guest ABI, the safe executor, the block table and
//! the wire. Guest code becomes one structured IR per block, run by an executor in place of the interpreter's steps
//! wherever the core is in the state the block assumes. A guest comes in through **the guest ABI** ([`guest::Guest`]:
//! its register file and fields, its memory, its helpers, what its front end makes), so the engine and its executors
//! (the safe one here, `ngfxe-xlat-native` on the desktop, `ngfxe-xlat-wasm` in the browser) serve both front ends: the
//! C55x's (`ngfxe-xlat-c55x`) and the UPP MCU's ARM7TDMI (`ngfxe-xlat-arm`). The engine depends on no guest crate; the
//! IR operations only the C55x uses are optional guest services ([`guest`]).
//!
//! ```text
//! a guest's front end (ngfxe-xlat-c55x's: the Lead3's bundles)
//!       │  the builder (build): folds, the register cache, guards, exits, resume points
//!       ▼
//! the IR (ir): a structured program over i64 variables -- fields by the guest's table, memory by its ABI (a window,
//!       │      or a soft TLB with a precise miss), guards, exits, loops; cleaned up (opt, live)
//!       ├──► the safe-Rust executor (exec): the oracle and the portable fallback
//!       └──► Cranelift on the desktop, wasm in the browser: one lowering each, generic over the guest
//! the block table (blocks): slots with generations, keyed by the guest's code identity
//! the wire (wire): a making as bytes, the guest's tag in it, for a maker on another worker
//! ```
//!
//! | Module | Holds |
//! |---|---|
//! | [`guest`] | **the guest ABI** |
//! | [`ir`], [`field`] | the IR, and fields by index into the guest's table |
//! | [`frame`] | the frame: the engine's head, then the guest's part |
//! | [`mem`] | a guest's memory on the fast path: a window or a soft TLB |
//! | [`build`] | the builder: folds, the register cache, guards, exits, checkpoints, resume points |
//! | `forward` | what the builder knows of its variables: bounds, and whose low bits they hold |
//! | [`opt`], `live` | the clean-up, and dead definitions by liveness |
//! | [`exec`] | the `Executor` trait, the native code's ABI, links, the safe executor |
//! | [`blocks`] | the block table: slots with generations, keyed by a guest's code identity |
//! | [`wire`] | a block's making as bytes, and its result back |
//!
//! Each front end owns its dispatcher (`dispatch`), built on the engine's block table ([`blocks`]), links, the run
//! loop's lookup and makings ([`exec`]). The tests' ARM-shaped toy guest and its run loop (`ngfxe-xlat-testkit`) also
//! show the engine assumes no C55x.
//!
//! **Exact**: a block runs only in the state its translation assumed; each instruction's guards are checked before it
//! writes anything (a memory miss among them); every executor lowers the same IR to the same semantics
//! (`ir::fold_bin`, `ir::fold_un`). Each guest's lockstep tests hold it to its interpreter.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point, no `unsafe` (the native executors hold it).

#![no_std]

extern crate alloc;

pub mod blocks;
pub mod build;
pub mod exec;
pub mod field;
pub(crate) mod forward;
pub mod frame;
pub mod guest;
pub mod ir;
pub(crate) mod live;
pub mod mem;
pub mod opt;
pub mod util;
pub mod wire;
