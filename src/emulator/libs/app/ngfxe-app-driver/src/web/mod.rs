// SPDX-License-Identifier: MPL-2.0

//! The web core (`docs/architecture/apps.md#the-web-app`): one dedicated Web Worker (under Node, one end of a
//! `MessageChannel`) runs the phone, never the page's main thread. [`start`] starts it on a port: anything with
//! `postMessage` and `onmessage`.
//!
//! - The wire: the protocol's envelopes (`ngfxe_app_proto::protocol`), written by the page's client `@ngfxe/core` (or a
//!   Node test on a `MessageChannel`).
//! - The event loop (`run::tick`): a slice of the session ([`crate::driver::Phone::step`]), then a yield through a
//!   `MessageChannel` (a nested `setTimeout` is clamped to 4 ms), or a sleep with `setTimeout` when guest time is ahead
//!   of the wall; the page's messages are taken between slices. A worker's timers are not throttled in a hidden tab.
//!   The channel's two ends alternate, so each holds one message at most and the page's port is served between slices.
//!   Node drains up to 1,000 port messages at once; posting from one end every time starved the page's port (measured:
//!   6 s at full speed).
//! - Requests that touch storage (list and identify, import, export, start, the key map) run one at a time as tasks
//!   (`run::serve_requests`); the phone's commands never wait for them.
//! - Storage ([`ngfxe_app_shell::web::store`]): OPFS through synchronous access handles, else IndexedDB, else memory
//!   (Node); a whole file is written at once (a temporary moved over it). The kept die is written whole when a phone
//!   opens and stays open while it runs; its changed blocks, the SIM card and the clock are committed through its journal
//!   ([`ngfxe_app_shell::journal`]: the folder never mixes two moments) and the blocks then written in place,
//!   synchronously, within the asking task; the card and the clock reach their own files when the phone closes, or at the
//!   next opening. IndexedDB puts the die whole with both in one transaction.
//! - The display ([`crate::display`]): the LCD drawn into the `OffscreenCanvas` the page transferred, at an integer
//!   scale, dimmed as the display's light leaves it. Sound goes to the audio worklet: through memory shared with it on a
//!   cross-origin isolated page, else over its `MessagePort`, also transferred here (`sink`).
//! - Live sources: the page's camera frames come beside `camera_frame` when the core asked for one (`need_frame`); a
//!   live microphone's worklet sends its sound to the port transferred with `live_mic`, queued (a second at most) until
//!   the phone's next slice. Both are kept across phones.
//! - A panic is posted to the page before the module traps (`panic = "abort"`): the page shows it and may start a new
//!   core; the origin's storage (the kept phones) stays.
//! - The PC's module (`docs/architecture/apps.md#content-install`): [`start`] returns the core's handle
//!   ([`CoreHandle`]), through which `@ngfxe/core`'s content layer asks who the running phone is and sets the hook the
//!   phone's driver calls once a slice while the PC has work ([`crate::driver::Host::pc`]). The page's `install` and
//!   `content` commands are the content layer's, answered before they reach this module.

mod exports;
mod host;
mod internet;
pub mod library;
mod live;
mod makers;
mod owner;
mod phone_files;
mod phones;
mod probe;
mod relay;
mod run;
#[cfg(feature = "second-core")]
mod second;
mod sink;
mod skin_check;
mod skin_open;
mod skin_save;
mod skin_svg;
pub mod skins;
mod storage;

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use js_sys::{Array, ArrayBuffer, Function, Object, Reflect, SharedArrayBuffer, Uint8Array};
use ngfxe_app_model::command::{Notice, PhoneCmd};
use ngfxe_app_model::recent::Recent;
use ngfxe_app_model::store::layout::PhoneDir;
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::protocol::{Command, Event, PROTOCOL, PhoneCommand};
use ngfxe_app_shell::image::PhoneImage;
use ngfxe_emu_session::line::Lines;
use ngfxe_hostlink::web::WsEndpoint;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;
use web_sys::{Blob, MessagePort, OffscreenCanvas};

#[cfg(feature = "dsp-lle")]
pub use self::exports::xlat_make;
pub use self::exports::{CoreHandle, factory_revision, machine_behaviour, main, set_build, start};
use self::host::{Services, with_phone};
use self::live::{take_audio_port, to_phone};
use self::probe::{ProbeRun, start_probe};
use self::run::{
    display_blank, kick_keeper, opens_as, phone_command, phone_command_named, schedule, serve_requests, try_download,
    try_download_parts, try_downloads,
};
#[cfg(feature = "second-core")]
pub use self::second::second_serve;
use crate::driver::Phone;
use ngfxe_app_shell::web::store::{Store, js_err};
use ngfxe_app_shell::web::{files, set_timeout};

/// The page's way to lend a phone a line to its second worker, for every session opened here, a probe's too. `None` in a
/// build whose phones run no part of themselves there.
#[cfg(feature = "second-core")]
fn lines() -> Option<Lines> {
    Some(second::lines())
}
#[cfg(not(feature = "second-core"))]
const fn lines() -> Option<Lines> {
    None
}

#[wasm_bindgen]
extern "C" {
    /// Where the page's messages come from and the core's go: a worker's global scope or a `MessagePort`, anything with
    /// `postMessage` and `onmessage`.
    #[wasm_bindgen(extends = Object)]
    #[derive(Clone, Debug)]
    pub type Port;

    #[wasm_bindgen(method, catch, js_name = postMessage)]
    fn post_message(this: &Port, message: &JsValue, transfer: &Array) -> Result<(), JsValue>;

    #[wasm_bindgen(method, setter, js_name = onmessage)]
    fn set_onmessage(this: &Port, f: Option<&Function>);
}

/// What travelled beside a command: files (a `File`, a `Blob`, an `ArrayBuffer`, a typed array), the audio worklet's
/// port (or a live microphone worklet's) and the memory it shares, the display's canvas, a live camera frame's pixels.
#[derive(Default)]
pub struct Extras {
    /// The files of an import or a probe, in order.
    pub files: Vec<JsValue>,
    /// A `MessagePort`.
    pub port: Option<MessagePort>,
    /// The memory the page shared with its audio worklet.
    pub memory: Option<SharedArrayBuffer>,
    /// An `OffscreenCanvas`.
    pub canvas: Option<OffscreenCanvas>,
    /// A live camera frame's RGBA pixels.
    pub pixels: Option<ArrayBuffer>,
    /// The envelope's request id (`req`): the page waits for this command's answers, each sent with it.
    pub req: Option<u32>,
}

/// What the core holds (one per core; shared by its event handlers as `Rc<RefCell<…>>`).
pub struct Core {
    /// The host services the running phone uses (the page's port, the clock, the sound, the kept die and its journal,
    /// the keeper's queue, the display, the microphone, the hooks, the internet, the relay).
    services: Services,
    store: Option<Store>,
    /// Requests waiting for their turn, with what travelled beside them.
    requests: VecDeque<(Command, Extras)>,
    /// The request being served (its id, `Extras::req`): its answers carry it ([`answer`], [`failed`]); none between
    /// requests, nor for what the running phone sends meanwhile.
    serving: Option<u32>,
    /// The sound's queue the page chose (its worklet's: `audio_queue`, milliseconds), for its phones' model rings.
    audio_queue: u32,
    /// What a key leaves queued of a held cushion, milliseconds (`audio_queue`'s `floor_ms`: a run's own setting).
    audio_floor: u32,
    /// Whether the page's queue is adaptive (`audio_queue`'s `adaptive`).
    audio_adaptive: bool,
    /// Whether the firmware trace transport's message-port lines are kept in the browser's log: off unless the page's
    /// `hello` names `trace-ports` in `log` (`?trace-ports=on`).
    trace_ports: bool,
    /// Whether the phones' live media are kept beside their replay logs: only where the page's `hello` asks
    /// (`keep_live_inputs`: a log-taking tool's test entry, the live trial's), never an app's.
    keep_live: bool,
    phone: Option<Phone<WsEndpoint>>,
    /// What the running phone's folder has that is not made from its session: its record, its options
    /// (`library::from_memory`).
    own_files: library::OwnFiles,
    /// Where the running phone's session opened from a flash image of the library itself (`library::FromImage`).
    from_image: Option<library::FromImage>,
    /// A phone is being opened: its commands wait, and its face is this.
    opening: Option<Face>,
    /// The commands that wait for it, each with the name of the snapshot it asks for, where it has one.
    pending: Vec<(PhoneCmd, Option<String>)>,
    /// What the page asks of a phone whose start it asked for and whose face is not known yet ([`run::opens_as`]);
    /// `None`: no start waits or begins.
    early: Option<Vec<PhoneCommand>>,
    /// The running (or opening) phone's lock across the origin's tabs (`owner`): one owner a phone folder.
    owned: Option<owner::Owned>,
    /// The phones stopped here whose locks are not let go yet.
    letting_go: u32,
    /// The phone folders this tab holds for its own writes (`owner::hold`), each with what holds it.
    writing: Vec<(String, std::rc::Weak<owner::Owned>)>,
    /// The phone another tab took over from this one last, and when (`Date.now`): that tab is starting it.
    taken: Option<(PhoneDir, f64)>,
    /// Whether the copies the phones' sessions started from are being packed, or wait for it (`library::starts`).
    packing: bool,
    keeping: bool,
    /// The keeper's appends (`crate::keeper::keeper_due`): when it last started on some (`Performance::now`, ms), and
    /// whether the next kick writes them regardless of time (a stop, a pause, the page hidden).
    appends_at: f64,
    appends_forced: bool,
    /// A kick of the keeper armed for when a held-back batch of appends is due.
    appends_timer: bool,
    /// Jobs the keeper has written (or given up on): its progress, for the waits that give up on a keeper that writes
    /// nothing (`library::keeper_caught_up`, `library::wait_for_keeper`). Whether what was given before a moment is
    /// written is the queue's to say (`crate::keeper::Queue::caught_up`).
    jobs_done: u64,
    replay_path: Option<String>,
    /// The loop's channel: its two ends, which take turns carrying the next turn, and which posts next.
    tick_ports: (MessagePort, MessagePort),
    tick_first: bool,
    tick_fn: Option<Function>,
    scheduled: bool,
    /// When the loop last asked for a turn by a timer (`Performance::now`, ms).
    timer_at: f64,
    probe: Option<Box<ProbeRun>>,
    /// Images identified, by path: their size then, and what they are.
    images: BTreeMap<String, (u64, PhoneImage)>,
    recent: Recent,
    links: String,
    worklet: ngfxe_app_proto::protocol::AudioStats,
    /// The key map: the text as stored, the map in use and its bindings (the shell's, both hosts' one rule).
    keys: ngfxe_app_shell::keys::Keys,
    /// The live camera the page attached, by name: kept across phones (its live microphone is the services').
    live_camera: Option<String>,
    /// The phones whose own files are open, by the key they were opened with, each with the port of its files worker
    /// (`phone_files`).
    files: BTreeMap<String, MessagePort>,
    /// The phones powered on so far: the PC module knows a new phone by it ([`CoreHandle::pc_ident`]).
    phones: u32,
    /// The installed skin packages ([`skins`]): each face lists those that fit it; those it cannot use, with why.
    skins: Rc<ngfxe_app_shell::skin::Installed>,
    /// The running phone's board, whose skins are fitted again when the library changes ([`skins::library`]).
    running_board: Option<String>,
    /// LLE mode's DSP translator on; the page's `hello` turns it off (`xlat: false`, `?xlat=off`: the DSP's code
    /// interpreted alone, diagnostic) for its phones and probes.
    xlat: bool,
    /// The node's speed switches as the page's `hello` set them (`?mcuxlat=on|off`), for its phones and probes; none:
    /// the node as built.
    speed: Vec<ngfxe_app_proto::protocol::SpeedSwitch>,
}

type Shared = Rc<RefCell<Core>>;

fn console_error(t: &str) {
    web_sys::console::error_1(&JsValue::from_str(t));
}

/// A `Blob` of bytes.
fn blob_of(bytes: &[u8], kind: &str) -> Option<Blob> {
    let parts = Array::of1(&Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(kind);
    Blob::new_with_u8_array_sequence_and_options(&parts, &opts).ok()
}

/// A protocol value as JavaScript reads it, from its JSON (the handle's typed answers to the worker script: the
/// protocol's `PcPhone`, `SoundAsk`); none where the JSON is none.
fn to_js(json: Result<String, serde_json::Error>) -> Option<JsValue> {
    js_sys::JSON::parse(&json.ok()?).ok()
}

/// Posts an event to the page in its envelope, `blob` beside it (a download's).
fn post_on(port: &Port, e: &Event, blob: Option<&JsValue>) {
    post_req(port, e, blob, None);
}

/// Posts an event to the page in its envelope, `blob` beside it, and `req` where it answers that request.
fn post_req(port: &Port, e: &Event, blob: Option<&JsValue>, req: Option<u32>) {
    let Ok(json) = e.to_json() else {
        console_error("ngfxe core: an event did not encode");
        return;
    };
    let Ok(ev) = js_sys::JSON::parse(&json) else {
        console_error("ngfxe core: an event's JSON did not parse");
        return;
    };
    let env = Object::new();
    let _ = Reflect::set(&env, &"protocol".into(), &JsValue::from(PROTOCOL));
    let _ = Reflect::set(&env, &"event".into(), &ev);
    if let Some(b) = blob {
        let _ = Reflect::set(&env, &"blob".into(), b);
    }
    if let Some(r) = req {
        let _ = Reflect::set(&env, &"req".into(), &JsValue::from(r));
    }
    if let Err(e) = port.post_message(&env, &Array::new()) {
        console_error(&format!("ngfxe core: post failed: {}", js_err(&e)));
    }
}

/// Posts an event to the page with bytes beside it (`blob`, of media type `kind`): an installed skin's picture.
fn post_blob(w: &Shared, e: &Event, bytes: &[u8], kind: &str) {
    let port = w.borrow().services.port.clone();
    match blob_of(bytes, kind) {
        Some(b) => post_on(&port, e, Some(&b)),
        None => post_on(
            &port,
            &Event::Notice(Notice::error(
                "the browser would not make a file of a skin's picture".to_owned(),
            )),
            None,
        ),
    }
}

/// Posts an event to the page.
fn post(w: &Shared, e: Event) {
    let port = w.borrow().services.port.clone();
    post_on(&port, &e, None);
}

/// An answer of the request being served (`Core::serving`), posted with its id.
fn answer(w: &Shared, e: Event) {
    let req = w.borrow().serving;
    answer_to(w, req, e);
}

/// An answer of the request `req`, posted with its id.
fn answer_to(w: &Shared, req: Option<u32>, e: Event) {
    let port = w.borrow().services.port.clone();
    post_req(&port, &e, None, req);
}

/// An answer of the request being served with bytes beside it (`blob`, of media type `kind`): a memory card's file
/// ([`Event::CardRead`]). False where the browser would not make a file of them.
fn answer_blob(w: &Shared, e: &Event, bytes: &[u8], kind: &str) -> bool {
    let Some(b) = blob_of(bytes, kind) else {
        return false;
    };
    let (port, req) = {
        let wb = w.borrow();
        (wb.services.port.clone(), wb.serving)
    };
    post_req(&port, e, Some(&b), req);
    true
}

/// The request being served failed: its only failure answer (the page shows it as an error notice and refuses the
/// request).
fn failed(w: &Shared, message: impl Into<String>) {
    answer(
        w,
        Event::Failed {
            message: message.into(),
        },
    );
}

/// A notice for the page.
fn notice(w: &Shared, n: Notice) {
    post(w, Event::Notice(n));
}
