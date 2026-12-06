// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-fw-studio`: natively its window ([`shell`]) or the headless `--out`; on `wasm32` the studio core's worker
//! module. A release build has no console, so a refused start that would open the window shows a message box.

#![cfg_attr(all(not(debug_assertions), feature = "shell"), windows_subsystem = "windows")]

#[cfg(all(not(target_arch = "wasm32"), feature = "shell"))]
mod shell;

#[cfg(all(not(target_arch = "wasm32"), feature = "engine"))]
fn main() -> std::process::ExitCode {
    ngfxe_fw_studio::native::main_with(std::env::args_os().collect(), &window, &refuse)
}

/// A refused start, in a message box.
#[cfg(all(not(target_arch = "wasm32"), feature = "shell"))]
fn refuse(what: &str) {
    shell::refuse(what);
}

/// Built without its window: the refusal is printed alone.
#[cfg(all(not(target_arch = "wasm32"), feature = "engine", not(feature = "shell")))]
fn refuse(_: &str) {}

/// The desktop program's window, until it closes.
#[cfg(all(not(target_arch = "wasm32"), feature = "shell"))]
fn window(start: ngfxe_fw_studio::native::Start) -> Result<(), String> {
    shell::run(start)
}

/// Built without its window: only the headless `--out`.
#[cfg(all(not(target_arch = "wasm32"), feature = "engine", not(feature = "shell")))]
fn window(_: ngfxe_fw_studio::native::Start) -> Result<(), String> {
    Err(String::from(
        "built without its window (the feature `shell`): only the headless --out",
    ))
}

#[cfg(all(not(target_arch = "wasm32"), not(feature = "engine")))]
#[allow(clippy::print_stderr)] // says why it does nothing
fn main() -> std::process::ExitCode {
    eprintln!("ngfxe-fw-studio: built without its engine (feature `engine`): natively it has nothing to explore with");
    std::process::ExitCode::from(1)
}

#[cfg(target_arch = "wasm32")]
fn main() {
    ngfxe_fw_studio::web::main();
}
