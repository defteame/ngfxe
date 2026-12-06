// SPDX-License-Identifier: MPL-2.0

//! The web studio: two wasm modules from this crate.
//!
//! - `ngfxe_fw_studio_bg.wasm` (the `ngfxe-fw-studio` binary, built without the engine): the studio core in a
//!   dedicated worker ([`core_main`]: the core loop over the model and the
//!   [`WorkerBackend`](crate::backend::worker::WorkerBackend)).
//! - `ngfxe_fw_studio_worker_bg.wasm` (the engine, [`worker_main`]): the facade's dispatcher over the page's `File`s,
//!   read synchronously a megabyte block at a time (`FileReaderSync`), started by the core in a nested worker.
//!
//! The engine's messages are defined once, in `wire`; the core speaks the studio protocol (`ngfxe_fw_proto::studio`)
//! to the page.

mod core;
#[cfg(feature = "engine")]
mod engine;
pub(crate) mod wire;

pub use self::core::core_main;
#[cfg(feature = "engine")]
pub use engine::worker_main;

/// The `ngfxe-fw-studio` binary's `main` on `wasm32`: the studio core, in a dedicated worker.
pub fn main() {
    let in_worker = wasm_bindgen::JsCast::dyn_into::<web_sys::DedicatedWorkerGlobalScope>(js_sys::global()).is_ok();
    if in_worker {
        core_main();
        return;
    }
    console_error("ngfxe-fw-studio: the studio core runs in a dedicated worker (@ngfxe/fw-studio-client's worker.ts)");
}

use wasm_bindgen::JsValue;

/// Says `text` on the console, as an error.
pub(crate) fn console_error(text: &str) {
    web_sys::console::error_1(&JsValue::from_str(text));
}

/// Panics reach the console with their message (a wasm trap alone says only "unreachable").
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| console_error(&format!("ngfxe-fw-studio: {info}"))));
}

/// Sets a property of a JS object.
fn set(o: &js_sys::Object, k: &str, v: &JsValue) {
    let _ = js_sys::Reflect::set(o, &JsValue::from_str(k), v);
}
