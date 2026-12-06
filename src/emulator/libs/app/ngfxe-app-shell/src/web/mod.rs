// SPDX-License-Identifier: MPL-2.0

//! The shell in the browser (wasm32): the origin's storage ([`store`]: OPFS through synchronous access handles, else
//! IndexedDB, else memory), the files a page hands over ([`files`]), and what is read and written of the storage
//! without a machine: what it holds for the library ([`library`]), the phone folders' records and a new phone's place
//! ([`phones`]), the imported skins ([`skins`]). The web core's loop over them is the session driver's
//! (`ngfxe-app-driver`'s `web`), as the desktop's core thread is over `native`.

pub mod files;
pub mod library;
pub mod phones;
pub mod skins;
pub mod store;

use js_sys::{Function, Reflect};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast as _, JsValue};

#[wasm_bindgen]
extern "C" {
    /// The global `setTimeout` (a worker's, a page's, Node's).
    #[wasm_bindgen(js_name = setTimeout)]
    pub fn set_timeout(handler: &Function, ms: i32) -> JsValue;

    /// The global `clearTimeout`.
    #[wasm_bindgen(js_name = clearTimeout)]
    pub fn clear_timeout(id: &JsValue);
}

/// Node: `handle` (a port, a timer) no longer holds the process open; the page's port does, while its owner keeps it,
/// so a core whose owner released it ends with the process however its phone runs. A browser's handles have no `unref`
/// (its timers are numbers).
pub fn unref(handle: &JsValue) {
    if handle.is_object()
        && let Ok(f) = Reflect::get(handle, &"unref".into())
        && let Ok(f) = f.dyn_into::<Function>()
    {
        let _ = f.call0(handle);
    }
}
