// SPDX-License-Identifier: MPL-2.0

//! **The maker on a second worker, as this worker reaches it** (wasm32-unknown-unknown only; what crosses is
//! [`crate::maker`]'s). A worker script that started one leaves a hook on the global scope, `ngfxeXlatMaker`:
//! `post(id, job, tag)` hands a job over (whether it was taken), `take(tag)` gives an answer back (`[id, bytes]`,
//! `bytes` null for a making it can no longer answer) or `undefined`, `alive` says whether the maker still works, and
//! the optional `rounds` and `warmAhead` override whether a making may ask for a further round and how many of a warm
//! start's makings may be in flight ahead. The host then offers the maker to the executor
//! ([`Host::maker`](crate::exec::Host::maker)); without one, blocks are made in this worker.
//!
//! **One hook for every guest** (the DSP's and the MCU's executors share the makers): a host names its guest's tag
//! ([`Guest::TAG`](ngfxe_xlat::guest::Guest::TAG)) in both calls, and the hook keeps each guest's makings and answers
//! apart (each dispatcher has its own ids, so one id may be in flight for two guests).
//!
//! Calls into JavaScript alone: nothing here is part of the argument `js`'s `unsafe` rests on.

use alloc::vec::Vec;

use js_sys::{Array, Function, Object, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};

/// The second worker's hook `ngfxeXlatMaker`: the object, its `post` and `take`.
pub(crate) struct MakerHook {
    obj: Object,
    post: Function,
    take: Function,
}

impl MakerHook {
    /// The global scope's `ngfxeXlatMaker`, when it is one.
    pub(crate) fn find() -> Option<MakerHook> {
        let obj: Object = Reflect::get(&js_sys::global(), &"ngfxeXlatMaker".into())
            .ok()
            .filter(JsValue::is_object)?
            .unchecked_into();
        let f = |name: &str| {
            Reflect::get(&obj, &name.into())
                .ok()
                .and_then(|f| f.dyn_into::<Function>().ok())
        };
        Some(MakerHook {
            post: f("post")?,
            take: f("take")?,
            obj,
        })
    }

    /// Whether the maker still works (`alive`).
    pub(crate) fn alive(&self) -> bool {
        Reflect::get(&self.obj, &"alive".into()).is_ok_and(|v| v.is_truthy())
    }

    /// Whether a making may ask for a further round (`rounds`).
    pub(crate) fn rounds(&self) -> bool {
        Reflect::get(&self.obj, &"rounds".into()).is_ok_and(|v| v.is_truthy())
    }

    /// How many of a warm start's makings may be in flight ahead (`warmAhead`), when the hook says.
    pub(crate) fn warm_ahead(&self) -> Option<u32> {
        let v = Reflect::get(&self.obj, &"warmAhead".into()).ok()?.as_f64()?;
        (v >= 0.0).then_some(v as u32)
    }

    /// `ms` more of the engine's compiles on this thread, added to the hook's `compileMs` (what a host's timeline
    /// reads).
    pub(crate) fn compiled(&self, ms: f64) {
        let key = JsValue::from_str("compileMs");
        let was = Reflect::get(&self.obj, &key)
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let _ = Reflect::set(&self.obj, &key, &JsValue::from_f64(was + ms));
    }

    /// Making `id`'s `job` handed over for the guest of tag `tag` (`post`): whether the maker took it.
    pub(crate) fn post(&self, id: u64, job: &[u8], tag: u8) -> bool {
        // an id is below 2^53, so a JavaScript number holds it exactly
        let bytes = Uint8Array::from(job);
        self.post
            .call3(&self.obj, &JsValue::from_f64(id as f64), &bytes, &JsValue::from(tag))
            .is_ok_and(|v| v.is_truthy())
    }

    /// An answer for the guest of tag `tag` (`take`): a making's id and its bytes (none for a making the maker can no
    /// longer answer), or none yet.
    pub(crate) fn take(&self, tag: u8) -> Option<(u64, Vec<u8>)> {
        let got = self.take.call1(&self.obj, &JsValue::from(tag)).ok()?;
        if !Array::is_array(&got) {
            return None;
        }
        let a: Array = got.unchecked_into();
        let id = a.get(0).as_f64()? as u64;
        let bytes = a.get(1);
        let bytes = if bytes.is_instance_of::<Uint8Array>() {
            bytes.unchecked_into::<Uint8Array>().to_vec()
        } else {
            Vec::new()
        };
        Some((id, bytes))
    }
}
