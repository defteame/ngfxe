// SPDX-License-Identifier: MPL-2.0

//! The preview module's exports (wasm32), called by `@ngfxe/preview`'s worker (`src/worker.ts`).

use ngfxe_media_image::Picture;
use wasm_bindgen::JsError;
use wasm_bindgen::prelude::wasm_bindgen;

/// The binary's `main`: nothing to start, but calling it links this library's exports into the binary.
pub fn main() {}

/// A picture decoded: its frames are taken one by one.
#[wasm_bindgen]
pub struct Decoded(Picture);

#[wasm_bindgen]
impl Decoded {
    /// Its width.
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.0.width
    }

    /// Its height.
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.0.height
    }

    /// How many frames it has.
    #[wasm_bindgen(getter)]
    pub fn frames(&self) -> u32 {
        self.0.frames.len() as u32
    }

    /// How often it runs (0: without end).
    #[wasm_bindgen(getter)]
    pub fn loops(&self) -> u32 {
        self.0.loops
    }

    /// The file ends early: these are the frames before that.
    #[wasm_bindgen(getter)]
    pub fn cut(&self) -> bool {
        self.0.cut
    }

    /// It stands on a light ground: one bit a pixel, or seen through somewhere.
    #[wasm_bindgen(getter)]
    pub fn ground(&self) -> bool {
        self.0.ground()
    }

    /// How long frame `i` is shown, milliseconds.
    pub fn ms(&self, i: u32) -> u32 {
        self.0.frames.get(i as usize).map_or(0, |f| f.ms)
    }

    /// Frame `i`'s pixels, RGBA, let go here as they are given.
    pub fn pixels(&mut self, i: u32) -> Vec<u8> {
        self.0
            .frames
            .get_mut(i as usize)
            .map(|f| core::mem::take(&mut f.image.px).into_flattened())
            .unwrap_or_default()
    }
}

/// The picture a file of the kind `kind` holds.
///
/// # Errors
/// The refusal's word (`ngfxe_media_image::Refusal`).
#[wasm_bindgen]
pub fn decode(kind: &str, file: &[u8]) -> Result<Decoded, JsError> {
    crate::decode(kind, file)
        .map(Decoded)
        .map_err(|r| JsError::new(r.code()))
}
