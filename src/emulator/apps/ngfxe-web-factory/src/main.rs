// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-web-factory`: the browser's firmware image builds (`ngfxe_web_factory_bg.wasm`, `profile.wasm-machine`). On
//! `wasm32` its `main` starts nothing (`@ngfxe/core`'s factory worker calls the exports), but calling the library links
//! its exports into the module. Natively it prints its usage.

#![allow(clippy::print_stderr)] // an app: its usage is printed

#[cfg(target_arch = "wasm32")]
fn main() {
    ngfxe_web_factory::web::main();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "ngfxe-web-factory: a wasm32 module for the web app (built by `cargo xtask web`); nothing to run natively"
    );
    std::process::ExitCode::from(2)
}
