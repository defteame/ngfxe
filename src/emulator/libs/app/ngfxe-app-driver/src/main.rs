// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-app-driver`'s binary `ngfxe-web-core`: the web core's module (`ngfxe_web_core_bg.wasm`,
//! `profile.wasm-machine`). On `wasm32` its `main` starts nothing (`ngfxe_app_driver::web::main`): whoever loads the
//! module starts the core on a port (`@ngfxe/core`'s worker calls `start(self)`, a Node test `start(port)` on a
//! `MessageChannel`'s end); naming the library links its export `start` into the module. Natively it only says what it
//! is, and with the `native` layer is the files helper this crate's trials start (`--files-helper`, as the desktop app
//! starts its own program), or one that takes what it is asked and never says a word (`--mute-helper`).

#![allow(clippy::print_stderr)] // an app: its usage is printed

#[cfg(target_arch = "wasm32")]
fn main() {
    ngfxe_app_driver::web::main();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    #[cfg(feature = "native")]
    match asked().as_deref() {
        Some("--files-helper") => {
            ngfxe_app_driver::native::files_helper::serve();
            return std::process::ExitCode::SUCCESS;
        }
        Some("--mute-helper") => {
            say_nothing();
            return std::process::ExitCode::SUCCESS;
        }
        _ => {}
    }
    eprintln!(
        "ngfxe-web-core: the web core, a wasm32 module (`cargo xtask web` builds it into src/emulator/libs/app/ngfxe-core/wasm and \
         target/web; `npm run preview` serves the web app that runs it); natively the desktop app (ngfxe-desktop) runs the \
         core"
    );
    std::process::ExitCode::from(2)
}

/// What the command line asks for.
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[allow(clippy::disallowed_methods, reason = "a program: its command line")]
fn asked() -> Option<String> {
    std::env::args().nth(1)
}

/// A helper that takes what it is asked and never says a word.
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[allow(clippy::disallowed_methods, reason = "a program: its standard input")]
fn say_nothing() {
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
}
