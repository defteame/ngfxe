// SPDX-License-Identifier: MPL-2.0

//! The sounds module's exports (wasm32), called by `@ngfxe/core`'s worker (`src/sounds/layer.ts`).

use wasm_bindgen::JsError;
use wasm_bindgen::prelude::wasm_bindgen;

/// The binary's `main`: nothing to start, but calling it links this library's exports into the binary.
pub fn main() {}

/// The samples of an Ogg Opus file at `rate` with `channels` (interleaved): an `Int16Array`.
///
/// # Errors
/// The decoder's refusal.
#[wasm_bindgen]
pub fn decode(file: &[u8], rate: u32, channels: u8) -> Result<Vec<i16>, JsError> {
    crate::decode(file, rate, channels).map_err(|e| JsError::new(&e))
}
