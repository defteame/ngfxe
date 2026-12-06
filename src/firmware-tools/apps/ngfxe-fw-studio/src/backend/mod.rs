// SPDX-License-Identifier: MPL-2.0

//! The `Backend` trait: how the studio's core reaches the engine. The core sends `ngfxe-fw-proto` requests addressed by
//! VFS path and drains, once a frame, what came back: per request zero or more events, then exactly one `Done`. It
//! never waits.
//!
//! - [`local::LocalBackend`] (native, feature `engine`): the facade's dispatcher (`ngfxe_fw_facade::rpc::Server`) on
//!   worker threads in this process (two for interactive requests, one for jobs), each request with its own cancel
//!   flag.
//! - `worker::WorkerBackend` (`wasm32`, in the studio worker beside the core): the same requests as JSON to the
//!   engine's worker, which runs the same dispatcher over the browser's `File` handles; bytes come back as transferred
//!   `ArrayBuffer`s.
//!
//! Both call a [`Waker`] when something arrives, so the holder polls only then.

#[cfg(all(feature = "engine", not(target_arch = "wasm32")))]
pub mod local;
#[cfg(target_arch = "wasm32")]
pub mod worker;

/// What a backend calls when something arrived (natively from its worker threads).
#[cfg(not(target_arch = "wasm32"))]
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// What a backend calls when something arrived (on `wasm32`, from the engine worker's message handler).
#[cfg(target_arch = "wasm32")]
pub type Waker = std::rc::Rc<dyn Fn()>;

use std::sync::Arc;

use ngfxe_fw_proto::{Answer, Capabilities, Event, ReqId, Request};

/// Something the backend says that belongs to no request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The engine is ready: what it offers.
    Ready(Arc<Capabilities>),
    /// The web worker was restarted (a running request was cancelled by terminating it); its roots are reopened.
    WorkerRestarted,
    /// The engine failed to start or died (the web worker's error).
    Failed(String),
}

/// What [`Backend::poll`] yields. Per [`ReqId`]: zero or more `Event`s, then exactly one `Done`; nothing after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendMsg {
    /// An event of a request (its progress).
    Event(ReqId, Event),
    /// A request's terminal.
    Done(ReqId, Answer),
    /// A backend-wide notice.
    Notice(Notice),
}

/// How the studio's core reaches the engine.
pub trait Backend {
    /// Queues `req`; never blocks, never fails here (failures arrive as its `Done`).
    fn send(&mut self, req: Request) -> ReqId;
    /// Everything that arrived since the last call, in arrival order; never blocks.
    fn poll(&mut self) -> Vec<BackendMsg>;
    /// Best-effort cancel of a request (idempotent): it still gets exactly one `Done` — cancelled, or its result if it
    /// finished first.
    fn cancel(&mut self, id: ReqId);
    /// What the engine offers, once it said.
    fn capabilities(&self) -> Option<Arc<Capabilities>>;
    /// Requests sent whose `Done` has not been polled yet.
    fn in_flight(&self) -> usize;
    /// A short description for the status line (`Native · 3 workers`, `Web · 1 worker`).
    fn describe(&self) -> String;
}
