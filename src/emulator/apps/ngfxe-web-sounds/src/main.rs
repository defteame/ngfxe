// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-web-sounds`: the browser's sounds module (`ngfxe_web_sounds_bg.wasm`, `profile.wasm-machine`). On `wasm32`
//! its `main` starts nothing (`@ngfxe/core`'s worker calls the decoder), but calling the library links its exports
//! into the module. Natively it prints its usage.

#![allow(clippy::print_stderr)] // an app: its usage is printed

#[cfg(target_arch = "wasm32")]
fn main() {
    ngfxe_web_sounds::web::main();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "ngfxe-web-sounds: a wasm32 module for the web app (built by `cargo xtask web`); nothing to run natively"
    );
    std::process::ExitCode::from(2)
}
