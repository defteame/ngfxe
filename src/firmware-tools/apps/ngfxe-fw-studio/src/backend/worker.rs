// SPDX-License-Identifier: MPL-2.0

//! The web backend (`wasm32`): requests go to the engine's worker one at a time; the rest wait here and are sent as
//! each answer arrives, in the same turn. A queued request is cancelled here; a running job only by terminating the
//! worker, which then restarts with its files reopened. It lives in the studio worker beside the core and starts the
//! engine's worker through the function its holder hands it (the page's bundler names the script).
//!
//! The wire, JSON inside `postMessage`, is `web::wire`'s: one encoder and one decoder for both ends.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use ngfxe_fw_proto::{Answer, Capabilities, Event, Lane, ReqId, Request, RequestEnvelope, RootSpec, Terminal};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{File, MessageEvent, Worker};

use super::{Backend, BackendMsg, Notice, Waker};
use crate::web::console_error;
use crate::web::wire::{Call, Reply};

/// Starts the engine's worker.
pub type Spawner = Rc<dyn Fn() -> Result<Worker, JsValue>>;

/// The files handed to the engine, by handle: kept so a restarted worker reopens them under the same names.
#[derive(Default)]
pub struct Files {
    next: u32,
    by_handle: BTreeMap<u32, (String, File)>,
}

impl Files {
    /// Keeps `f` and names it as a root to open.
    pub fn add(&mut self, f: File) -> RootSpec {
        let handle = self.next;
        self.next += 1;
        let name = f.name();
        self.by_handle.insert(handle, (name.clone(), f));
        RootSpec::File { name, handle }
    }
}

enum Incoming {
    Ready(Capabilities),
    Event(ReqId, Event),
    Result(ReqId, Terminal, Vec<Vec<u8>>),
    /// A request the worker never got (its post failed): answered as cancelled.
    Unsent(ReqId),
    Failed(String),
}

/// What the worker's message handler and the backend share: the worker, what arrived, the requests queued. The
/// handler takes each arrival and sends the next queued request at once, so the worker never waits for its owner.
struct Wire {
    worker: Worker,
    msgs: VecDeque<Incoming>,
    wake: Option<Waker>,
    queue: VecDeque<(ReqId, Request)>,
    running: Option<(ReqId, Lane)>,
    ready: bool,
    files: Rc<RefCell<Files>>,
}

impl Wire {
    fn arrive(&mut self, m: Incoming) {
        match &m {
            Incoming::Ready(_) => self.ready = true,
            Incoming::Result(id, ..) if self.running.is_some_and(|(r, _)| r == *id) => self.running = None,
            _ => {}
        }
        self.msgs.push_back(m);
        self.pump();
    }

    fn pump(&mut self) {
        while self.ready && self.running.is_none() {
            let Some((id, req)) = self.queue.pop_front() else {
                return;
            };
            let file = match &req {
                Request::Open {
                    root: RootSpec::File { handle, .. },
                } => self.files.borrow().by_handle.get(handle).map(|(_, f)| f.clone()),
                _ => None,
            };
            let msg = Call {
                request: RequestEnvelope::new(id, req.clone()),
                file,
            }
            .encode();
            match self.worker.post_message(&msg) {
                Ok(()) => self.running = Some((id, req.lane())),
                Err(e) => {
                    console_error(&format!("ngfxe-fw-studio: a request not sent: {e:?}"));
                    self.msgs.push_back(Incoming::Unsent(id));
                }
            }
        }
    }
}

/// Requests the backend itself sends (a restarted worker's reopening), never shown to its owner.
const INTERNAL: u64 = 1 << 52;

/// The web backend.
pub struct WorkerBackend {
    wire: Rc<RefCell<Wire>>,
    spawn: Spawner,
    next: u64,
    internal: u64,
    caps: Option<Arc<Capabilities>>,
    in_flight: BTreeSet<ReqId>,
    out: Vec<BackendMsg>,
}

/// The worker's handlers: each arrival to the wire, then the holder woken (after the wire is let go).
fn listen(worker: &Worker, wire: &Rc<RefCell<Wire>>) {
    let w = Rc::clone(wire);
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
        let wake = {
            let mut b = w.borrow_mut();
            if let Some(m) = parse(&ev.data()) {
                b.arrive(m);
            }
            b.wake.clone()
        };
        if let Some(f) = wake {
            f();
        }
    })
    .into_js_value();
    worker.set_onmessage(Some(on_message.unchecked_ref()));
    let w = Rc::clone(wire);
    let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
        let wake = {
            let mut b = w.borrow_mut();
            b.msgs
                .push_back(Incoming::Failed(String::from("the worker failed to load or crashed")));
            b.wake.clone()
        };
        if let Some(f) = wake {
            f();
        }
    })
    .into_js_value();
    worker.set_onerror(Some(on_error.unchecked_ref()));
}

/// What the engine posted, read through the wire's decoder.
fn parse(data: &JsValue) -> Option<Incoming> {
    match Reply::decode(data)? {
        Reply::Ready(c) => Some(Incoming::Ready(c)),
        Reply::Event(id, e) => Some(Incoming::Event(id, e)),
        Reply::Result(id, terminal, data) => Some(Incoming::Result(id, terminal, data)),
        Reply::Failed(e) => Some(Incoming::Failed(e)),
    }
}

impl WorkerBackend {
    /// A backend whose engine `spawn` starts, its roots' files in `files`, waking `wake` on every arrival.
    ///
    /// # Errors
    /// The worker could not start.
    pub fn new(files: Rc<RefCell<Files>>, spawn: Spawner, wake: Option<Waker>) -> Result<WorkerBackend, JsValue> {
        let worker = spawn()?;
        let wire = Rc::new(RefCell::new(Wire {
            worker: worker.clone(),
            msgs: VecDeque::new(),
            wake,
            queue: VecDeque::new(),
            running: None,
            ready: false,
            files,
        }));
        listen(&worker, &wire);
        Ok(WorkerBackend {
            wire,
            spawn,
            next: 1,
            internal: INTERNAL,
            caps: None,
            in_flight: BTreeSet::new(),
            out: Vec::new(),
        })
    }

    fn done(&mut self, id: ReqId, a: Answer) {
        if id.0 >= INTERNAL {
            return;
        }
        self.in_flight.remove(&id);
        self.out.push(BackendMsg::Done(id, a));
    }

    /// Terminates the worker and starts another, its files reopened first (a running export's cancel). What the old
    /// worker answered before it was stopped is still delivered.
    fn restart(&mut self) {
        let worker = match (self.spawn)() {
            Ok(w) => w,
            Err(e) => {
                self.out.push(BackendMsg::Notice(Notice::Failed(format!("{e:?}"))));
                return;
            }
        };
        listen(&worker, &self.wire);
        let mut w = self.wire.borrow_mut();
        w.worker.set_onmessage(None);
        w.worker.set_onerror(None);
        w.worker.terminate();
        w.worker = worker;
        w.ready = false;
        w.running = None;
        let reopen: Vec<Request> = w
            .files
            .borrow()
            .by_handle
            .iter()
            .map(|(h, (name, _))| Request::Open {
                root: RootSpec::File {
                    name: name.clone(),
                    handle: *h,
                },
            })
            .collect();
        for r in reopen.into_iter().rev() {
            self.internal += 1;
            w.queue.push_front((ReqId(self.internal), r));
        }
        self.out.push(BackendMsg::Notice(Notice::WorkerRestarted));
    }
}

impl Backend for WorkerBackend {
    fn send(&mut self, req: Request) -> ReqId {
        let id = ReqId(self.next);
        self.next += 1;
        self.in_flight.insert(id);
        let mut w = self.wire.borrow_mut();
        w.queue.push_back((id, req));
        w.pump();
        id
    }

    fn poll(&mut self) -> Vec<BackendMsg> {
        loop {
            let m = self.wire.borrow_mut().msgs.pop_front();
            let Some(m) = m else { break };
            match m {
                Incoming::Ready(c) => {
                    let c = Arc::new(c);
                    self.caps = Some(Arc::clone(&c));
                    self.out.push(BackendMsg::Notice(Notice::Ready(c)));
                }
                Incoming::Event(id, e) => {
                    if id.0 < INTERNAL {
                        self.out.push(BackendMsg::Event(id, e));
                    }
                }
                Incoming::Result(id, terminal, data) => self.done(id, Answer { terminal, data }),
                Incoming::Unsent(id) => self.done(id, Answer::cancelled()),
                Incoming::Failed(e) => self.out.push(BackendMsg::Notice(Notice::Failed(e))),
            }
        }
        std::mem::take(&mut self.out)
    }

    fn cancel(&mut self, id: ReqId) {
        let running = {
            let mut w = self.wire.borrow_mut();
            if let Some(k) = w.queue.iter().position(|(q, _)| *q == id) {
                let _ = w.queue.remove(k);
                None
            } else {
                Some(w.running)
            }
        };
        match running {
            // queued: dropped here, never sent
            None => self.done(id, Answer::cancelled()),
            // a running job: only terminating the worker stops it (no SharedArrayBuffer flag without isolation)
            Some(Some((r, Lane::Job))) if r == id => {
                self.restart();
                self.done(id, Answer::cancelled());
                self.wire.borrow_mut().pump();
            }
            // running interactively (a moment's work) or already answered: its answer comes
            Some(_) => {}
        }
    }

    fn capabilities(&self) -> Option<Arc<Capabilities>> {
        self.caps.clone()
    }

    fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    fn describe(&self) -> String {
        String::from("Web · 1 worker")
    }
}
