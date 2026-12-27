// SPDX-License-Identifier: MPL-2.0

//! **The maker on a second worker, as this worker reaches it** (wasm32-unknown-unknown only; what crosses is
//! [`crate::maker`]'s). A worker script that started one leaves a hook on the global scope, `ngfxeXlatMaker`:
//! `open(tag)` gives an executor a channel of its own and `close(channel)` drops it as the executor goes; `post(id,
//! job, channel)` hands a job over (whether it was taken), `take(channel)` gives an answer back (`[id, bytes]`, `bytes`
//! null for a making it can no longer answer) or `undefined`; `alive` says whether the maker still works, `ring` whether
//! its answers can be taken within a slice, and the optional `rounds` and `warmAhead` override whether a making may ask
//! for a further round and how many of a warm start's makings may be in flight ahead. The host then offers the maker to the executor
//! ([`Host::maker`](crate::exec::Host::maker)); without one, blocks are made in this worker.
//!
//! **A channel for each executor** (all the worker's translators share the makers): a host opens one as it is made, its
//! guest's tag ([`Guest::TAG`](ngfxe_xlat::guest::Guest::TAG)) beside a number the hook gives no other, names it in
//! both calls and closes it as it goes; the hook keeps each channel's makings and answers apart. A tag alone would not
//! do: an answer is paired with a making by its id alone, and each dispatcher numbers its makings from 0, so an
//! executor made again on the worker (a phone restarted, a snapshot restored, another phone started) would take its
//! predecessor's answers still in flight, as two executors of one guest would take each other's, and run a block made
//! from other code at the pc of its own making.
//!
//! **Warming** (a hook that has `warm` and `warmed`): `warm(ticket, bytes, channel)` hands a module the host would
//! compile over to a maker, which compiles it, calls each of its functions once with the warming entry
//! ([`crate::lower::WARM_ENTRY`]) and sends the compiled `WebAssembly.Module` back; `warmed(channel)` gives
//! `[ticket, module]` (`module` null where the maker could not) or `undefined`. A hook without them warms nothing.
//!
//! Calls into JavaScript alone: nothing here is part of the argument `js`'s `unsafe` rests on.

use alloc::vec::Vec;

use js_sys::{Array, Function, Object, Reflect, Uint8Array, WebAssembly};
use wasm_bindgen::{JsCast, JsValue};

/// The names of the hook's fields an executor reads at every making. Each made a JavaScript string once: made anew at
/// each read, its text is decoded out of this module's memory every time, which costs more than the read.
struct Names {
    alive: JsValue,
    rounds: JsValue,
    ring: JsValue,
    warm_ahead: JsValue,
    compile_ms: JsValue,
}

/// The second worker's hook `ngfxeXlatMaker`: the object, its `post`, `take` and `close`, its `warm` and `warmed` where
/// it has them, and the channel it opened for this host.
pub(crate) struct MakerHook {
    obj: Object,
    names: Names,
    post: Function,
    take: Function,
    close: Option<Function>,
    warm: Option<(Function, Function)>,
    channel: JsValue,
}

impl MakerHook {
    /// The global scope's `ngfxeXlatMaker`, when it is one, with a channel opened on it for an executor of the guest
    /// of tag `tag` (`open`). A hook that opens none is not used: blocks are then made in this worker.
    pub(crate) fn find(tag: u8) -> Option<MakerHook> {
        let obj: Object = Reflect::get(&js_sys::global(), &"ngfxeXlatMaker".into())
            .ok()
            .filter(JsValue::is_object)?
            .unchecked_into();
        let f = |name: &str| {
            Reflect::get(&obj, &name.into())
                .ok()
                .and_then(|f| f.dyn_into::<Function>().ok())
        };
        let channel = f("open")?
            .call1(&obj, &JsValue::from(tag))
            .ok()
            .filter(|c| c.as_f64().is_some())?;
        Some(MakerHook {
            post: f("post")?,
            take: f("take")?,
            close: f("close"),
            warm: f("warm").zip(f("warmed")),
            names: Names {
                alive: "alive".into(),
                rounds: "rounds".into(),
                ring: "ring".into(),
                warm_ahead: "warmAhead".into(),
                compile_ms: "compileMs".into(),
            },
            obj,
            channel,
        })
    }

    /// Whether the hook warms modules (`warm` and `warmed`) and a maker still works.
    pub(crate) fn warms(&self) -> bool {
        self.warm.is_some() && self.alive()
    }

    /// A module handed over to be compiled and warmed on this host's channel (`warm`): whether a maker took it.
    pub(crate) fn warm(&self, ticket: u32, module: &[u8]) -> bool {
        let Some((warm, _)) = &self.warm else {
            return false;
        };
        let bytes = Uint8Array::from(module);
        warm.call3(&self.obj, &JsValue::from(ticket), &bytes, &self.channel)
            .is_ok_and(|v| v.is_truthy())
    }

    /// A warmed module on this host's channel (`warmed`): its ticket and the compiled module (none where the maker
    /// could not compile or warm it, or stopped), or none yet.
    pub(crate) fn warmed(&self) -> Option<(u32, Option<WebAssembly::Module>)> {
        let (_, warmed) = self.warm.as_ref()?;
        let got = warmed.call1(&self.obj, &self.channel).ok()?;
        if !Array::is_array(&got) {
            return None;
        }
        let a: Array = got.unchecked_into();
        let ticket = a.get(0).as_f64()? as u32;
        let module = a.get(1).dyn_into::<WebAssembly::Module>().ok();
        Some((ticket, module))
    }

    /// The host gone (`close`): the hook drops its channel's answers, those still to come too.
    pub(crate) fn close(&self) {
        if let Some(c) = &self.close {
            let _ = c.call1(&self.obj, &self.channel);
        }
    }

    /// Whether the hook's field `name` is set.
    fn is(&self, name: &JsValue) -> bool {
        Reflect::get(&self.obj, name).is_ok_and(|v| v.is_truthy())
    }

    /// Whether the maker still works (`alive`).
    pub(crate) fn alive(&self) -> bool {
        self.is(&self.names.alive)
    }

    /// Whether a making may ask for a further round (`rounds`).
    pub(crate) fn rounds(&self) -> bool {
        self.is(&self.names.rounds)
    }

    /// Whether the answers come through shared memory, taken within a slice (`ring`).
    pub(crate) fn ring(&self) -> bool {
        self.is(&self.names.ring)
    }

    /// How many of a warm start's makings may be in flight ahead (`warmAhead`), when the hook says.
    pub(crate) fn warm_ahead(&self) -> Option<u32> {
        let v = Reflect::get(&self.obj, &self.names.warm_ahead).ok()?.as_f64()?;
        (v >= 0.0).then_some(v as u32)
    }

    /// `ms` more of the engine's compiles on this thread, added to the hook's `compileMs` (what a host's timeline
    /// reads).
    pub(crate) fn compiled(&self, ms: f64) {
        let key = &self.names.compile_ms;
        let was = Reflect::get(&self.obj, key)
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let _ = Reflect::set(&self.obj, key, &JsValue::from_f64(was + ms));
    }

    /// Making `id`'s `job` handed over on this host's channel (`post`): whether the maker took it.
    pub(crate) fn post(&self, id: u64, job: &[u8]) -> bool {
        // an id is below 2^53, so a JavaScript number holds it exactly
        let bytes = Uint8Array::from(job);
        self.post
            .call3(&self.obj, &JsValue::from_f64(id as f64), &bytes, &self.channel)
            .is_ok_and(|v| v.is_truthy())
    }

    /// An answer on this host's channel (`take`): a making's id and its bytes (none for a making the maker can no
    /// longer answer), or none yet.
    pub(crate) fn take(&self) -> Option<(u64, Vec<u8>)> {
        let got = self.take.call1(&self.obj, &self.channel).ok()?;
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
