// SPDX-License-Identifier: MPL-2.0

//! The speed bench: classes in interleaved A/B against a base commit, A/A floors, wasm and browser builds, CPU time per
//! class. Natively `ngfxe-bench` is a command line (its usage: `cli::USAGE`; `cargo xtask bench …` runs it in the
//! `measure` profile). On `wasm32` the same package is the bench's wasm module (`src/wasm.rs`): `run`'s machine,
//! stepped by Node in 1 M-step calls (`cargo xtask bench --wasm`). [`machine`] is what both run.

#![allow(clippy::print_stdout, clippy::print_stderr)]

#[cfg(not(target_arch = "wasm32"))]
mod ab;
#[cfg(not(target_arch = "wasm32"))]
mod calib;
#[cfg(not(target_arch = "wasm32"))]
mod class_file;
#[cfg(not(target_arch = "wasm32"))]
mod classes;
#[cfg(not(target_arch = "wasm32"))]
mod cli;
#[cfg(not(target_arch = "wasm32"))]
mod exact;
mod machine;
#[cfg(all(feature = "upp-omap1", not(target_arch = "wasm32")))]
mod pages;
#[cfg(feature = "upp-omap1")]
mod phone;
#[cfg(not(target_arch = "wasm32"))]
mod prep;
#[cfg(not(target_arch = "wasm32"))]
mod run;
#[cfg(all(feature = "tiku", not(target_arch = "wasm32")))]
mod same;
#[cfg(not(target_arch = "wasm32"))]
mod scene;
#[cfg(not(target_arch = "wasm32"))]
mod sounds;
#[cfg(all(feature = "tiku", not(target_arch = "wasm32")))]
mod tiku;
#[cfg(target_arch = "wasm32")]
pub mod wasm;
#[cfg(not(target_arch = "wasm32"))]
mod xtime;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    cli::main()
}

/// On `wasm32` nothing runs at load: Node calls `wasm::Bench`.
#[cfg(target_arch = "wasm32")]
fn main() {}
