// SPDX-License-Identifier: MPL-2.0

//! What the module exports to `@ngfxe/core`'s worker script: the core started on a port ([`start`]) and its handle
//! ([`CoreHandle`]), the two versions a pre-built die is judged by, and in the LLE module the translator's blocks made
//! on a second worker.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use js_sys::{Function, Reflect};
use ngfxe_app_model::recent::Recent;
use ngfxe_app_proto::protocol::{Event, PcPhone};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{MessageChannel, MessageEvent, Performance};

use super::Port;
use super::host::Services;
use super::run::{on_message, schedule, tick};
use super::{Core, Shared, console_error, post_on, to_js};
use ngfxe_app_shell::web::unref;

/// The module's `main` (the binary's): nothing to start, since whoever loads the module starts the core on a port
/// ([`start`]), but calling it links this library and its exports into the binary (an executable links no crate it does
/// not name).
pub fn main() {}

/// The factory revision this ngfxe makes dies with ([`crate::FACTORY_REV`]), by which `@ngfxe/core`'s worker script
/// judges a pre-built image's fit.
#[wasm_bindgen]
#[must_use]
pub fn factory_revision() -> u32 {
    crate::FACTORY_REV
}

/// The machine behaviour this module runs (`ngfxe_emu_session::MACHINE_BEHAVIOUR`): the other half of a pre-built
/// image's fit.
#[wasm_bindgen]
#[must_use]
pub fn machine_behaviour() -> u32 {
    ngfxe_emu_session::MACHINE_BEHAVIOUR
}

thread_local! {
    /// This build's identity for its translators' stores ([`set_build`]), once the worker script hands it over.
    static BUILD: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// This module's identity for its translators' stores (`ngfxe_app_shell::xlat_store`): `@ngfxe/core`'s worker script
/// hands over the SHA-256 of the module's `.wasm` (as lower-case hex) once it runs, and stores are kept and taken
/// under it with ngfxe's version, so a store another build of the module wrote is never read. A phone that opens before
/// keeps none.
#[wasm_bindgen]
pub fn set_build(module_sha256: &str) {
    let ok = module_sha256.len() == 64 && module_sha256.bytes().all(|b| b.is_ascii_hexdigit());
    if ok {
        let id = format!("ngfxe {}+{module_sha256}", env!("CARGO_PKG_VERSION"));
        BUILD.with(|b| *b.borrow_mut() = Some(id));
    }
}

/// This build's identity for its translators' stores ([`set_build`]); `None` before the worker script handed it over.
#[must_use]
pub(crate) fn build_identity() -> Option<String> {
    BUILD.with(|b| b.borrow().clone())
}

#[cfg(feature = "dsp-lle")]
thread_local! {
    /// The maker of [`xlat_make`], in a worker that makes blocks.
    static XLAT_MAKER: RefCell<Option<ngfxe_emu_session::XlatMaker>> = const { RefCell::new(None) };
}

/// LLE mode's blocks made on a second worker (LLE module only): this module, instantiated again in a worker beside the
/// core's (`@ngfxe/core`'s maker worker), makes a block from the job the core's executor handed over (the frontend over
/// the making's copies, the block lowered once) and answers it (`ngfxe-xlat-wasm`'s `maker`). It touches nothing of a
/// core: no phone, no storage, no port.
#[cfg(feature = "dsp-lle")]
#[wasm_bindgen]
#[must_use]
pub fn xlat_make(job: &[u8]) -> Vec<u8> {
    XLAT_MAKER.with(|m| m.borrow_mut().get_or_insert_with(Default::default).make(job))
}

/// The core as `@ngfxe/core`'s worker script holds it (`start`'s answer): what its content layer asks of the running
/// phone for the PC's module, and the hook it gives the phone's driver; nothing of the page's protocol.
#[wasm_bindgen]
pub struct CoreHandle {
    w: Shared,
}

#[wasm_bindgen]
impl CoreHandle {
    /// The running phone as the PC module needs it (the protocol's `PcPhone`: its image's identity, its board's links,
    /// the phone's number since the core started, a new phone being a new PC's), or none while no phone runs.
    #[must_use]
    pub fn pc_ident(&self) -> Option<JsValue> {
        let wb = self.w.borrow();
        let p = wb.phone.as_ref()?;
        to_js(serde_json::to_string(&PcPhone::new(p.pc_ident(), wb.phones)))
    }

    /// The PC module's hook (null: none): the running phone's driver calls it once a slice while the PC has work
    /// ([`crate::driver::Host::pc`] says with what, and what it answers). It must call nothing of this module (the core
    /// is borrowed).
    pub fn set_pc_hook(&self, hook: Option<Function>) {
        let set = hook.is_some();
        self.w.borrow_mut().services.pc_hook = hook;
        if set {
            self.pc_wake();
        }
    }

    /// The built-in sounds' hook (null: none): called with the sound the machine asks for (the protocol's `SoundAsk`:
    /// the SHA-256 it named, the file's path under the sounds' folder, its SHA-256 and length, and for a decoding its
    /// rate and channels, 0 and 0 for frames). The layer answers later with [`CoreHandle::supply_sound`]; the hook must
    /// call nothing of this module (the core is borrowed).
    pub fn set_sound_hook(&self, hook: Option<Function>) {
        self.w.borrow_mut().services.sound_hook = hook;
    }

    /// A built-in sound the sounds layer has ready: `sha256` (64 hex digits) and either the decoded samples (`pcm`) or
    /// the frames file's bytes (`frames`), given to the running phone at its next slice, where the session checks them
    /// against the SHA-256 before the machine hears them.
    pub fn supply_sound(&self, sha256: &str, pcm: Option<Vec<i16>>, frames: Option<Vec<u8>>) {
        let Some(sha) = ngfxe_digest::unhex::<32>(sha256) else {
            return;
        };
        let data = match (pcm, frames) {
            (Some(p), _) => ngfxe_emu_proto::payload::SoundData::Pcm(p),
            (None, Some(f)) => ngfxe_emu_proto::payload::SoundData::Frames(f),
            (None, None) => return,
        };
        let ready = Rc::clone(&self.w.borrow().services.sounds_ready);
        ready
            .borrow_mut()
            .push_back(ngfxe_emu_proto::payload::SoundAnswer { sha256: sha, data });
        schedule(&self.w);
    }

    /// The PC module was given work (files, a command): the running phone's next slice exchanges with it.
    pub fn pc_wake(&self) {
        if let Some(p) = self.w.borrow_mut().phone.as_mut() {
            p.pc_wake();
        }
        schedule(&self.w);
    }
}

/// Starts the core on `port`: the `self` of a dedicated worker (`@ngfxe/core`'s worker), or a `MessageChannel`'s end (a
/// Node test, `@ngfxe/core`'s `test/node-core.ts`). Returns the core's handle for the worker script ([`CoreHandle`]).
///
/// # Errors
/// Neither a clock nor a `MessageChannel` here.
#[wasm_bindgen]
pub fn start(port: JsValue) -> Result<CoreHandle, JsValue> {
    let port: Port = port.unchecked_into();
    let p2 = port.clone();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("{info}");
        console_error(&format!("ngfxe core: {msg}"));
        post_on(&p2, &Event::Panic { message: msg }, None);
    }));
    let perf: Performance = Reflect::get(&js_sys::global(), &"performance".into())?
        .dyn_into()
        .map_err(|_| JsValue::from_str("no performance clock here"))?;
    let channel = MessageChannel::new()?;
    let gateway = super::internet::Gateway::new(port.clone(), perf.clone());
    let w: Shared = Rc::new(RefCell::new(Core {
        services: Services::new(port.clone(), perf, gateway),
        store: None,
        requests: VecDeque::new(),
        serving: None,
        audio_queue: 0,
        audio_floor: ngfxe_app_proto::protocol::sound_ring::KEY_FLOOR_MS,
        audio_adaptive: false,
        trace_ports: false,
        keep_live: false,
        phone: None,
        own_files: super::library::OwnFiles::default(),
        from_image: None,
        opening: None,
        pending: Vec::new(),
        early: None,
        owned: None,
        letting_go: 0,
        packing: false,
        writing: Vec::new(),
        taken: None,
        keeping: false,
        appends_at: 0.0,
        appends_forced: false,
        appends_timer: false,
        jobs_done: 0,
        replay_path: None,
        tick_ports: (channel.port1(), channel.port2()),
        tick_first: false,
        tick_fn: None,
        scheduled: false,
        timer_at: 0.0,
        probe: None,
        images: BTreeMap::new(),
        recent: Recent::default(),
        links: String::new(),
        worklet: ngfxe_app_proto::protocol::AudioStats::default(),
        keys: ngfxe_app_shell::keys::Keys::new(),
        live_camera: None,
        files: BTreeMap::new(),
        phones: 0,
        skins: Rc::default(),
        running_board: None,
        xlat: true,
        speed: Vec::new(),
    }));
    let w2 = Rc::clone(&w);
    let tick_fn: Function = Closure::<dyn FnMut()>::new(move || tick(&w2))
        .into_js_value()
        .unchecked_into();
    channel.port1().set_onmessage(Some(&tick_fn));
    channel.port2().set_onmessage(Some(&tick_fn));
    // under Node a port with a listener holds the process open: the core's own tick must not (the page's port does,
    // while its owner keeps it); a browser's ports have no `unref`
    unref(&channel.port1());
    unref(&channel.port2());
    w.borrow_mut().tick_fn = Some(tick_fn);
    let w2 = Rc::clone(&w);
    let on_message: Function = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
        on_message(&w2, &ev.data());
    })
    .into_js_value()
    .unchecked_into();
    port.set_onmessage(Some(&on_message));
    Ok(CoreHandle { w })
}
