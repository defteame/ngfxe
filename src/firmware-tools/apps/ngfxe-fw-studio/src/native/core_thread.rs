// SPDX-License-Identifier: MPL-2.0

//! The desktop program's core: a thread per `core_start` running the core loop ([`Studio`]) over the model and its
//! [`LocalBackend`]. It blocks on one channel carrying the page's envelopes, the backend's wake-ups and the host's
//! answers (a dialog's paths, a write's result); each batch is applied, then the core pumps. The host's services
//! ([`NativeStudioHost`]):
//!
//! - dialogs: the system's ([`Dialogs`], the shell's `rfd` parented to the window), one at a time on their own thread;
//! - exports, written off the core thread (a 300 MB export must not stall the tree) under a temporary name and renamed,
//!   refused inside a git work tree unless `allow_git_tree`; an existing file is replaced only after the save dialog
//!   asked the person;
//! - the recent inputs in `<settings>/studio.json` ([`crate::model::recent`]), never a key or a byte;
//! - the die cache's dies, and the window closed for *Quit*.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, unbounded};
use ngfxe_fw_proto::studio::{CachedDie, Capability, Event, STUDIO_PROTOCOL};
use serde::Serialize;

use super::host::{cached_dies, delivered, write_file};
use crate::backend::Waker;
use crate::backend::local::LocalBackend;
use crate::core::{Outlet, Studio, StudioHost};
use crate::model::explorer::{Dest, Explorer, Finished};
use crate::model::recent::{self, Recent};

/// The system's file dialogs, as the shell asks them (parented to its window), or a test's script.
pub trait Dialogs: Send + Sync {
    /// The open dialog (several files): what was picked; none when the person gave up.
    fn pick_files(&self, title: &str) -> Vec<PathBuf>;
    /// The save dialog, offering `suggested`: where to; none when the person gave up.
    fn save_file(&self, title: &str, suggested: &str) -> Option<PathBuf>;
}

/// The shell's window, as *Quit* closes it.
pub trait Window: Send + Sync {
    /// Closes it (the program then ends as when the person closes it).
    fn close(&self);
}

/// Where the core's events go: the page's channel (JSON envelopes).
pub trait Sink: Send {
    /// An event envelope's JSON.
    fn event(&self, json: String);
    /// An event envelope with bytes beside it, as one message ([`beside`]).
    fn bytes(&self, message: Vec<u8>);
}

/// `json` with `bytes` beside it, as the desktop's channel carries them (`@ngfxe/host-web/tauri`'s blob message): `B`,
/// three zeros, the JSON's length (little-endian), the JSON, the bytes.
#[must_use]
pub fn beside(json: &str, bytes: &[u8]) -> Vec<u8> {
    let len = u32::try_from(json.len()).unwrap_or(u32::MAX);
    [b"B\0\0\0", &len.to_le_bytes()[..], json.as_bytes(), bytes].concat()
}

/// What the desktop program's core is told.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Exports may go inside a git work tree.
    pub allow_git_tree: bool,
    /// The studio's settings folder (`<config>/ngfxe/studio`, or `DIR/studio` under `--data`): the recent inputs.
    pub settings_dir: Option<PathBuf>,
    /// The cache root whose `dies/` the File menu lists.
    pub cache: Option<PathBuf>,
}

/// What the core thread is sent.
enum Msg {
    /// The page's envelope (JSON).
    Envelope(String),
    /// The backend has something.
    Wake,
    /// The open dialog's answer.
    Picked(Vec<String>),
    /// The save dialog's answer.
    SaveTo(Option<String>),
    /// A write's result: the job and what it came to.
    Written(u64, Result<String, String>),
    /// The core ends.
    Stop,
}

/// An event as the wire carries it.
#[derive(Serialize)]
struct Env<'a> {
    protocol: u32,
    event: &'a Event,
}

/// Events as JSON envelopes to the sink, a preview's bytes beside its own (an export is written by the host).
struct SinkOutlet(Box<dyn Sink>);

impl Outlet for SinkOutlet {
    fn send(&mut self, event: &Event, bytes: Option<Vec<u8>>) {
        let json = serde_json::to_string(&Env {
            protocol: STUDIO_PROTOCOL,
            event,
        })
        .unwrap_or_default();
        match bytes {
            Some(b) => self.0.bytes(beside(&json, &b)),
            None => self.0.event(json),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The desktop program's host.
pub struct NativeStudioHost {
    tx: Sender<Msg>,
    dialogs: Arc<dyn Dialogs>,
    window: Arc<dyn Window>,
    opts: Options,
    recent: Mutex<Recent>,
    asking: Arc<AtomicBool>,
}

impl NativeStudioHost {
    fn recent_file(&self) -> Option<PathBuf> {
        self.opts.settings_dir.as_ref().map(|d| d.join(recent::FILE))
    }

    /// Asks one dialog at a time on a thread of its own; false while another is open.
    fn ask(&self, f: impl FnOnce(&dyn Dialogs) -> Msg + Send + 'static) -> bool {
        if self.asking.swap(true, Ordering::AcqRel) {
            return false;
        }
        let (dialogs, tx, asking) = (Arc::clone(&self.dialogs), self.tx.clone(), Arc::clone(&self.asking));
        let spawned = std::thread::Builder::new()
            .name(String::from("ngfxe-fw-studio-dialog"))
            .spawn(move || {
                let m = f(&*dialogs);
                asking.store(false, Ordering::Release);
                let _ = tx.send(m);
            });
        if spawned.is_err() {
            self.asking.store(false, Ordering::Release);
        }
        spawned.is_ok()
    }
}

/// The recent list in `file` (empty when there is none or it does not read).
fn load_recent(file: Option<&Path>) -> Recent {
    let text = file.and_then(|f| std::fs::read_to_string(f).ok());
    Recent::from_text(text.as_deref())
}

impl StudioHost for NativeStudioHost {
    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::HostDialogs,
            Capability::HostPaths,
            Capability::Saves,
            Capability::Recent,
            Capability::DieCache,
            Capability::Quit,
            Capability::Probe,
        ]
    }

    fn about(&self) -> Vec<String> {
        let mut v = vec![String::from(
            "Native · the system's web view (Tauri) · the core in this process",
        )];
        if let Some(p) = &self.opts.settings_dir {
            v.push(format!("Settings: {}", p.display()));
        }
        if let Some(c) = &self.opts.cache {
            v.push(format!("Die cache: {}", c.join("dies").display()));
        }
        v
    }

    fn pick_open(&mut self) -> bool {
        self.ask(|d| {
            Msg::Picked(
                d.pick_files("Open a firmware file")
                    .into_iter()
                    .map(|p| p.display().to_string())
                    .collect(),
            )
        })
    }

    fn pick_save(&mut self, suggested: &str) -> bool {
        let name = suggested.to_owned();
        self.ask(move |d| Msg::SaveTo(d.save_file("Export", &name).map(|p| p.display().to_string())))
    }

    fn deliver(&mut self, f: Finished) {
        let tx = self.tx.clone();
        let allow = self.opts.allow_git_tree;
        let id = f.id.0;
        let spawned = std::thread::Builder::new()
            .name(String::from("ngfxe-fw-studio-write"))
            .spawn(move || {
                let r = match &f.dest {
                    // the save dialog asked the person about an existing file: replace it
                    Dest::File(p) => write_file(Path::new(p), &f.bytes, true, allow).map(|()| delivered(&f, p)),
                    Dest::Download => Err(String::from("a download on the desktop")),
                };
                let _ = tx.send(Msg::Written(id, r));
            });
        if spawned.is_err() {
            let _ = self
                .tx
                .send(Msg::Written(id, Err(String::from("Cannot start a thread to write it"))));
        }
    }

    fn recent(&self) -> Vec<String> {
        lock(&self.recent).recent.clone()
    }

    fn is_file(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    fn touch_recent(&mut self, path: &str) -> bool {
        let text = {
            let mut r = lock(&self.recent);
            if !r.touch(path) {
                return false;
            }
            r.to_text()
        };
        if let Some(f) = self.recent_file() {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            // the recent list is a convenience: a failed write is not reported
            let _ = std::fs::write(&f, text);
        }
        true
    }

    fn cached(&self) -> Vec<CachedDie> {
        cached_dies(self.opts.cache.as_deref())
            .into_iter()
            .map(|(build, path)| CachedDie { build, path })
            .collect()
    }

    fn close_window(&mut self) -> bool {
        self.window.close();
        true
    }
}

/// A clock in milliseconds from now (the explorer's timings).
fn clock() -> Box<dyn Fn() -> f64> {
    let t0 = Instant::now();
    Box::new(move || t0.elapsed().as_secs_f64() * 1_000.0)
}

/// The core thread.
pub struct CoreThread {
    tx: Sender<Msg>,
    join: Option<JoinHandle<()>>,
}

fn apply(studio: &mut Studio, m: Msg) -> bool {
    match m {
        Msg::Envelope(json) => studio.envelope(&json, Vec::new()),
        Msg::Wake => {}
        Msg::Picked(paths) => studio.picked(paths),
        Msg::SaveTo(p) => studio.save_to(p),
        Msg::Written(id, r) => studio.delivered(id, r),
        Msg::Stop => return false,
    }
    true
}

fn run(rx: &Receiver<Msg>, tx: &Sender<Msg>, sink: Box<dyn Sink>, host: NativeStudioHost) {
    let wake_tx = tx.clone();
    let wake: Waker = Arc::new(move || {
        let _ = wake_tx.send(Msg::Wake);
    });
    let backend = match LocalBackend::native(host.opts.cache.clone(), Some(wake)) {
        Ok(b) => b,
        Err(e) => {
            SinkOutlet(sink).send(
                &Event::Panic {
                    message: format!("The studio's engine did not start: {e}"),
                },
                None,
            );
            return;
        }
    };
    let mut e = Explorer::new(Box::new(backend));
    e.set_clock(clock());
    let mut studio = Studio::new(e, Box::new(host), Box::new(SinkOutlet(sink)));
    while let Ok(m) = rx.recv() {
        if !apply(&mut studio, m) {
            return;
        }
        while let Ok(m) = rx.try_recv() {
            if !apply(&mut studio, m) {
                return;
            }
        }
        studio.pump();
    }
}

impl CoreThread {
    /// A core on its own thread, its events to `sink`.
    ///
    /// # Errors
    /// The thread could not start.
    pub fn start(
        sink: Box<dyn Sink>,
        opts: Options,
        dialogs: Arc<dyn Dialogs>,
        window: Arc<dyn Window>,
    ) -> Result<CoreThread, String> {
        let (tx, rx) = unbounded::<Msg>();
        let file = opts.settings_dir.as_ref().map(|d| d.join(recent::FILE));
        let host = NativeStudioHost {
            tx: tx.clone(),
            dialogs,
            window,
            recent: Mutex::new(load_recent(file.as_deref())),
            opts,
            asking: Arc::new(AtomicBool::new(false)),
        };
        let tx2 = tx.clone();
        let join = std::thread::Builder::new()
            .name(String::from("ngfxe-fw-studio-core"))
            .spawn(move || run(&rx, &tx2, sink, host))
            .map_err(|e| format!("cannot start the core's thread: {e}"))?;
        Ok(CoreThread { tx, join: Some(join) })
    }

    /// The page's envelope (JSON).
    pub fn post(&self, envelope: String) {
        let _ = self.tx.send(Msg::Envelope(envelope));
    }
}

impl Drop for CoreThread {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}
