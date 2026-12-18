// SPDX-License-Identifier: MPL-2.0

//! The translator's browser executor on recorded worlds in JS engines: the lockstep test and measurements in V8 and
//! WebKit.
//!
//! `ngfxe-xlat-web`: on wasm32 a wasm-bindgen module whose `Harness` (`web`) replays a world — the interpreter alone,
//! the translator over `ngfxe-xlat-wasm`'s executor, the lockstep test — for `js/`'s drivers: Node and Bun from the
//! command line (`js/run.mjs`), a page in a browser's worker (`js/index.html`: Chrome through the DevTools protocol,
//! WebKit, Safari, an iPhone); the ARM-shaped toy guest's leg (`toy`: the engine's proof over this executor); the
//! 80 K preset's leg (`wide`: a window past page 0 over this executor); the hardware extensions' leg (`copr`: their
//! bundles in blocks, the coprocessor called from the generated code); and the front end's legs over this executor:
//! soft-dual packets reading MMRs through a pointer known at a block's entry (`mmr`) and conditional single repeats
//! (`rptcc`), each block and step held to a shadow interpreter.
//! Natively it only says what it is.

#![allow(clippy::print_stderr)] // a development tool: its usage is printed

#[cfg(target_arch = "wasm32")]
mod copr;
#[cfg(target_arch = "wasm32")]
mod entry;
#[cfg(any(target_arch = "wasm32", test))]
mod json;
#[cfg(target_arch = "wasm32")]
mod mmr;
#[cfg(target_arch = "wasm32")]
mod prog;
#[cfg(target_arch = "wasm32")]
mod rptcc;
#[cfg(target_arch = "wasm32")]
mod toy;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
mod wide;

#[cfg(target_arch = "wasm32")]
use json::gate_json;

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "ngfxe-xlat-web: the translator's browser executor over the recorded worlds, a wasm32 module (`cargo xtask \
         xlat-web` builds it and runs its gate in Node and Chrome); natively nothing"
    );
    std::process::ExitCode::from(2)
}
