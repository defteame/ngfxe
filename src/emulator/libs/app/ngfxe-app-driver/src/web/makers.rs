// SPDX-License-Identifier: MPL-2.0

//! Where the LLE module's translator makes its blocks: the hook `@ngfxe/core`'s worker script leaves (`ngfxeXlatMaker`,
//! the page's `useMaker`) read for the slices' length ([`makings`]), the timeline ([`makings_done`], [`compile_us`])
//! and the counters ([`maker_busy_ms`]).

use js_sys::{Function, Reflect};
use wasm_bindgen::{JsCast as _, JsValue};

/// Where the LLE module's translator makes its blocks, from the hook `@ngfxe/core`'s worker script left
/// (`ngfxeXlatMaker`): here, if no maker is alive or its answers are read within a slice through shared memory
/// (`ring`); away, if a maker's answers come on this loop between slices, and waiting while any making was handed over
/// since the last slice or is held (its `busy()`).
pub(super) fn makings() -> crate::driver::Makings {
    makings_of(maker_hook())
}

/// The block makers' hook (`ngfxeXlatMaker`, the page's `useMaker`), when the page set one.
fn maker_hook() -> Option<JsValue> {
    Reflect::get(&js_sys::global(), &"ngfxeXlatMaker".into())
        .ok()
        .filter(JsValue::is_object)
}

/// The block makers' answers taken so far, through the ring and as messages (the hook's `answers`, for the timeline); 0
/// without a hook.
pub(super) fn makings_done() -> u64 {
    let Some(a) = maker_hook().and_then(|h| Reflect::get(&h, &"answers".into()).ok()) else {
        return 0;
    };
    let n = |k: &str| Reflect::get(&a, &k.into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    (n("ring") + n("messages")).max(0.0) as u64
}

/// The engine's compile time for generated modules on this worker so far, microseconds (the hook's `compileMs`, which
/// the executors add to; for the timeline); 0 without a hook.
pub(super) fn compile_us() -> u64 {
    maker_hook()
        .and_then(|h| Reflect::get(&h, &"compileMs".into()).ok())
        .and_then(|v| v.as_f64())
        .map_or(0, |ms| (ms * 1_000.0).max(0.0) as u64)
}

/// The block makers' time spent so far, milliseconds (the hook's `busyMs`, as last reported); 0 without a hook.
pub(super) fn maker_busy_ms() -> f64 {
    maker_hook()
        .and_then(|h| Reflect::get(&h, &"busyMs".into()).ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

/// [`makings`] for the hook `h`.
fn makings_of(h: Option<JsValue>) -> crate::driver::Makings {
    use crate::driver::Makings;
    let Some(h) = h else {
        return Makings::Here;
    };
    // no maker alive, or its answers read within a slice (shared memory): the slices as before
    let flag = |name: &str| Reflect::get(&h, &name.into()).is_ok_and(|v| v.is_truthy());
    if !flag("alive") || flag("ring") {
        return Makings::Here;
    }
    let waiting = Reflect::get(&h, &"busy".into())
        .ok()
        .and_then(|f| f.dyn_into::<Function>().ok())
        .and_then(|f| f.call0(&h).ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    if waiting >= 1.0 {
        Makings::Waiting
    } else {
        Makings::Away
    }
}
