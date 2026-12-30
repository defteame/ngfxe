// SPDX-License-Identifier: MPL-2.0

//! The translator's C55x front end: Lead3 bundles to the engine's IR, the guest ABI, and the dispatcher with its block
//! cache. Blocks of the engine's IR ([`ngfxe_xlat`]) run in place of the interpreter's steps wherever the core stands
//! in a state the block assumes; the interpreter is the reference and the fallback.
//!
//! ```text
//! the core's bundles (ngfxe_cpu_c55x::Lead3::decode_at: its own decode and semantics table)
//!       │  front: a block per (pc, variant key), the rows' semantics specialised (front::rows, ::ea, ::dp)
//!       ▼
//! the engine's IR (ngfxe_xlat::ir): a structured program over i64 variables -- fields, guards, exits, loops
//!       ├──► the safe-Rust executor (ngfxe_xlat::exec::Safe): the oracle and the portable fallback
//!       └──► Cranelift on the desktop (ngfxe-xlat-native), wasm generated at run time in the browser (ngfxe-xlat-wasm)
//! the cache (cache): blocks by (pc, key), keyed by content (a hash of their bytes), a per-image profile
//! the dispatcher (dispatch): blocks entered between the core's steps, linked to their successors, within a budget
//! ```
//!
//! | Module | Holds |
//! |---|---|
//! | `guest` | [`C55x`], the engine's guest ABI for the Lead3: its ports ([`Ports`], [`NoPorts`]), the out-of-line helpers (`Guest::fill`, `Guest::cross`, `Guest::cross_past`), the aliases [`Ctx`], [`Made`], [`Job`] |
//! | [`field`] | the register file's and the frame's fields by index, named by [`field::C55xFields`] |
//! | [`frame`] | the frame's C55x part and the internal RAM's geometry per DSP instance ([`Geometry`]) |
//! | [`front`] | the front end: blocks, loops, pairs, soft-dual packets, `XCC`, the commit rule, the variant key, the rows |
//! | [`cache`] | the translation cache: by (pc, key), content-keyed, invalidated by the code epoch, with the profile |
//! | [`phone_profile`] | the profiles of a phone's several DSPs in one file |
//! | [`dispatch`] | the dispatcher: entry, links, the budget, the statistics, the entry records |
//! | [`wire`] | a block's making as bytes, for a second worker |
//! | `words` | the registers a link checks, several side by side in a word (`Guest::state_word`) |
//!
//! **Generic**: nothing here is per model or per image: the front end translates any image's bundles by their rows,
//! the keys are run-time state, and the cache keys by content. **Exact**: a block runs only in the steady state its
//! translation assumed, each bundle's guards are checked before it writes anything, and every row mirrors the
//! interpreter's handler; the lockstep test (`ngfxe-tests`' `xlat_lockstep`, over `ngfxe-xlat-testkit`'s recorded
//! worlds) holds it all to the interpreter.
//!
//! **Two core models**: the Lead3 and TI's revision 2 ([`front::CoreModel`]). The dispatcher takes the model from its
//! core's configuration and leaves any other configuration to the interpreter.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point, no `unsafe`.

#![no_std]

extern crate alloc;

pub mod cache;
pub mod dispatch;
pub mod field;
pub mod frame;
pub mod front;
mod guest;
pub mod phone_profile;
pub mod wire;
mod words;

pub use frame::{Geometry, Ram64K, Ram80K};
pub use guest::{C55x, Ctx, Job, LONG_WORD, Made, NoPorts, Ports, READ_BESIDE, origin};
