// SPDX-License-Identifier: MPL-2.0

//! The factory module's exports (wasm32), called by `@ngfxe/core`'s factory worker
//! (`src/emulator/libs/app/ngfxe-core/src/factory/worker.ts`).

use std::cell::RefCell;

use js_sys::{Function, Object, Reflect, Uint8Array};
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::module;

/// The binary's `main`: nothing to start, but calling it links this library's exports into the binary.
pub fn main() {}

thread_local! {
    /// The callback for a build's progress. The factory's host is `Sync` and a JavaScript function is not, so it is
    /// kept here: the worker has one thread and a build runs on it to its end.
    static PROGRESS: RefCell<Option<Function>> = const { RefCell::new(None) };
}

/// Reports a build's progress to its callback.
pub(crate) fn tell(stage: &str, done: u32, of: u32) {
    PROGRESS.with(|p| {
        if let Some(f) = p.borrow().as_ref() {
            let _ = f.call3(
                &JsValue::NULL,
                &JsValue::from_str(stage),
                &JsValue::from(done),
                &JsValue::from(of),
            );
        }
    });
}

fn set(o: &Object, k: &str, v: &JsValue) {
    let _ = Reflect::set(o, &JsValue::from_str(k), v);
}

/// What the file `name` is: the protocol's `FirmwareFile` as JSON.
#[wasm_bindgen]
#[must_use]
pub fn identify(name: &str, bytes: &[u8]) -> String {
    module::identify(name, bytes).to_string()
}

/// The files `names` and `files` (`Uint8Array`s, in the order of `names`) as `(name, bytes)`.
fn named(names: Vec<String>, files: &js_sys::Array) -> Vec<(String, Vec<u8>)> {
    names
        .into_iter()
        .zip(files.iter())
        .map(|(n, f)| (n, Uint8Array::new(&f).to_vec()))
        .collect()
}

/// What the folder `name` given whole is: its `files` (`Uint8Array`s), named by their paths under it in `names`,
/// identified as one set; `identify`'s JSON.
#[wasm_bindgen]
#[must_use]
pub fn identify_files(name: &str, names: Vec<String>, files: js_sys::Array) -> String {
    module::identify_files(name, named(names, &files)).to_string()
}

/// Why this module does not build `build` (`ngfxe_emu_factory::runs_here`), or none; the worker loads the factory's
/// LLE module for such a build.
#[wasm_bindgen]
#[must_use]
pub fn refusal(build: &str) -> Option<String> {
    module::refusal(build)
}

/// The variants that `build` from the given `files` (`Uint8Array`s, named in `names`) offers: the protocol's
/// `firmware_variants` event's `{ build, entries, why? }` as JSON.
#[wasm_bindgen]
#[must_use]
pub fn variants(build: &str, names: Vec<String>, files: js_sys::Array) -> String {
    module::variants(build, &named(names, &files)).to_string()
}

/// Builds the image of `build` from the person's `files` (`Uint8Array`s, named in `names`; a folder's by their paths
/// under it): the installer or a package's loose files, and the product file if given. `variant` is a variant's slug
/// (none: the reference variant); `progress(stage, done, of)` is called as it goes. Resolves to
/// `{ die_rel, die, stamp_rel, stamp, sha256, reference }`.
///
/// # Errors
/// Why not.
#[wasm_bindgen]
pub fn build(
    build: &str,
    variant: Option<String>,
    names: Vec<String>,
    files: js_sys::Array,
    progress: Function,
) -> Result<Object, JsValue> {
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&JsValue::from_str(&format!("ngfxe factory module: {info}")));
    }));
    PROGRESS.with(|p| *p.borrow_mut() = Some(progress));
    let r = module::build(build, variant.as_deref(), named(names, &files), &tell);
    PROGRESS.with(|p| *p.borrow_mut() = None);
    let out = r.map_err(|e| JsValue::from_str(&e))?;
    let o = Object::new();
    set(&o, "die_rel", &JsValue::from_str(&out.die_rel));
    set(&o, "die", &Uint8Array::from(out.die.as_slice()).into());
    set(&o, "stamp_rel", &JsValue::from_str(&out.stamp_rel));
    set(&o, "stamp", &Uint8Array::from(out.stamp.as_slice()).into());
    set(&o, "sha256", &JsValue::from_str(&out.sha256));
    set(&o, "reference", &JsValue::from_bool(out.reference));
    #[cfg(any(feature = "wd2", feature = "upp-omap1"))]
    set(&o, "asks", &JsValue::from_bool(out.asks));
    #[cfg(any(feature = "tiku", feature = "upp-omap1"))]
    set(&o, "media", &media(out.media));
    Ok(o)
}

/// The image's other media (`module::Output::media`) as an array of `{ rel, bytes }`, each path beside the die's
/// (`<die id>/r<N>/final.nand`); empty for a die of one medium. With the family, `build`'s result carries it as
/// `media` (its doc comment, which the glue keeps, stays today's).
#[cfg(any(feature = "tiku", feature = "upp-omap1"))]
fn media(m: Vec<(String, Vec<u8>)>) -> JsValue {
    let out = js_sys::Array::new();
    for (rel, bytes) in m {
        let o = Object::new();
        set(&o, "rel", &JsValue::from_str(&rel));
        set(&o, "bytes", &Uint8Array::from(bytes.as_slice()).into());
        out.push(&o);
    }
    out.into()
}
