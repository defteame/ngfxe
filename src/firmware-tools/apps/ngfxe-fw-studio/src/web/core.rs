// SPDX-License-Identifier: MPL-2.0

//! The studio worker: the core loop ([`Studio`]) over the model, its backend the engine's worker nested in this one.
//! `@ngfxe/fw-studio-client`'s `worker.ts` leaves a function on the worker's global, `__ngfxeStudioEngine`, that starts
//! the engine's worker (the bundler names its script), then loads this module, whose `main` installs the message
//! handler and takes what arrived before.
//!
//! - In: the page's envelope `{ protocol, command, files? }`; each `File` is kept by the backend ([`Files`]) and named
//!   as a root beside the command.
//! - Out: `{ protocol, event, bytes? }`, a download's bytes transferred.
//! - A command is applied and the core pumped at once; the engine's answers wake the core, which pumps in a microtask
//!   (once per turn), so nothing runs while nothing arrives.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::{Array, Function, JSON, Uint8Array};
use ngfxe_fw_proto::RootSpec;
use ngfxe_fw_proto::studio::{Capability, Event, STUDIO_PROTOCOL};
use serde::Serialize;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{DedicatedWorkerGlobalScope, File, MessageEvent, Worker, WorkerOptions, WorkerType};

use super::{console_error, install_panic_hook, set};
use crate::backend::Waker;
use crate::backend::worker::{Files, Spawner, WorkerBackend};
use crate::core::{Outlet, Studio, StudioHost};
use crate::model::explorer::Explorer;

thread_local! {
    static CORE: RefCell<Option<Studio>> = const { RefCell::new(None) };
    static FILES: RefCell<Option<Rc<RefCell<Files>>>> = const { RefCell::new(None) };
    static SCHEDULED: Cell<bool> = const { Cell::new(false) };
}

/// The browser's host: the page's files, downloads, the test drivers' probe.
struct WebHost;

impl StudioHost for WebHost {
    fn capabilities(&self) -> Vec<Capability> {
        vec![Capability::PageFiles, Capability::Downloads, Capability::Probe]
    }

    fn about(&self) -> Vec<String> {
        vec![String::from("Web · the core and the engine in this tab's workers")]
    }
}

/// An event as the wire carries it.
#[derive(Serialize)]
struct Env<'a> {
    protocol: u32,
    event: &'a Event,
}

/// The core's events to the page.
struct PostOutlet {
    scope: DedicatedWorkerGlobalScope,
}

impl Outlet for PostOutlet {
    fn send(&mut self, event: &Event, bytes: Option<Vec<u8>>) {
        let json = serde_json::to_string(&Env {
            protocol: STUDIO_PROTOCOL,
            event,
        })
        .unwrap_or_default();
        let msg = match JSON::parse(&json) {
            Ok(m) => m,
            Err(e) => {
                console_error(&format!("ngfxe-fw-studio: an event that does not parse: {e:?}"));
                return;
            }
        };
        let r = match bytes {
            Some(b) => {
                let buf = Uint8Array::from(b.as_slice()).buffer();
                if let Ok(o) = msg.clone().dyn_into::<js_sys::Object>() {
                    set(&o, "bytes", &buf);
                }
                self.scope.post_message_with_transfer(&msg, &Array::of1(&buf))
            }
            None => self.scope.post_message(&msg),
        };
        if let Err(e) = r {
            console_error(&format!("ngfxe-fw-studio: an event not posted: {e:?}"));
        }
    }
}

/// Pumps the core in a microtask, once a turn.
fn schedule(scope: &DedicatedWorkerGlobalScope) {
    if SCHEDULED.with(|s| s.replace(true)) {
        return;
    }
    let cb = Closure::once_into_js(|| {
        SCHEDULED.with(|s| s.set(false));
        CORE.with(|c| {
            if let Ok(mut b) = c.try_borrow_mut()
                && let Some(s) = b.as_mut()
            {
                s.pump();
            }
        });
    });
    scope.queue_microtask(cb.unchecked_ref());
}

/// The engine's worker, started by the script's function, or from `./engine.js` beside this module.
fn spawner(scope: &DedicatedWorkerGlobalScope) -> Spawner {
    let f = js_sys::Reflect::get(scope, &JsValue::from_str("__ngfxeStudioEngine"))
        .ok()
        .and_then(|v| v.dyn_into::<Function>().ok());
    Rc::new(move || match &f {
        Some(f) => f.call0(&JsValue::NULL)?.dyn_into::<Worker>(),
        None => {
            let opts = WorkerOptions::new();
            opts.set_type(WorkerType::Module);
            Worker::new_with_options("./engine.js", &opts)
        }
    })
}

/// A page's message: its command applied, the core pumped.
fn on_message(data: &JsValue) {
    let get = |k: &str| js_sys::Reflect::get(data, &JsValue::from_str(k)).unwrap_or(JsValue::UNDEFINED);
    let protocol = get("protocol").as_f64().unwrap_or(-1.0);
    let command = JSON::stringify(&get("command"))
        .ok()
        .and_then(|s| s.as_string())
        .unwrap_or_else(|| String::from("null"));
    let json = format!("{{\"protocol\":{protocol},\"command\":{command}}}");
    let files: Vec<File> = get("files")
        .dyn_into::<Array>()
        .map(|a| a.iter().filter_map(|f| f.dyn_into::<File>().ok()).collect())
        .unwrap_or_default();
    let roots: Vec<RootSpec> = FILES.with(|fs| match &*fs.borrow() {
        Some(fs) => files.into_iter().map(|f| fs.borrow_mut().add(f)).collect(),
        None => Vec::new(),
    });
    CORE.with(|c| {
        if let Ok(mut b) = c.try_borrow_mut()
            && let Some(s) = b.as_mut()
        {
            s.envelope(&json, roots);
            s.pump();
        }
    });
}

fn start(scope: &DedicatedWorkerGlobalScope) -> Result<(), JsValue> {
    let files = Rc::new(RefCell::new(Files::default()));
    let s2 = scope.clone();
    let wake: Waker = Rc::new(move || schedule(&s2));
    let backend = WorkerBackend::new(Rc::clone(&files), spawner(scope), Some(wake))?;
    let mut e = Explorer::new(Box::new(backend));
    if let Some(perf) = scope.performance() {
        e.set_clock(Box::new(move || perf.now()));
    }
    let studio = Studio::new(e, Box::new(WebHost), Box::new(PostOutlet { scope: scope.clone() }));
    FILES.with(|f| *f.borrow_mut() = Some(files));
    CORE.with(|c| *c.borrow_mut() = Some(studio));
    let on = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| on_message(&ev.data())).into_js_value();
    scope.set_onmessage(Some(on.unchecked_ref()));
    Ok(())
}

/// The studio worker's entry point.
pub fn core_main() {
    let Ok(scope) = js_sys::global().dyn_into::<DedicatedWorkerGlobalScope>() else {
        return;
    };
    install_panic_hook();
    if let Err(e) = start(&scope) {
        console_error(&format!("ngfxe-fw-studio: the core cannot start: {e:?}"));
        PostOutlet { scope }.send(
            &Event::Panic {
                message: format!("The studio's core did not start: {e:?}"),
            },
            None,
        );
    }
}
