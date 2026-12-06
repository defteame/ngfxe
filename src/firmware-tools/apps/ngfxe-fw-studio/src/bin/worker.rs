// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-fw-studio-worker`: the web studio's engine module (`ngfxe_fw_studio_worker_bg.wasm`), answering the core's
//! requests over the browser's `File` handles (the library's `web` module). Natively the engine runs on threads of the
//! program's own process (`backend::local`).

#[cfg(target_arch = "wasm32")]
fn main() {
    ngfxe_fw_studio::web::worker_main();
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::print_stderr)] // says what it is
fn main() {
    eprintln!("ngfxe-fw-studio-worker: the web studio's worker; natively, run ngfxe-fw-studio");
}
