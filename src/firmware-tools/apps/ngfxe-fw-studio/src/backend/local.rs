// SPDX-License-Identifier: MPL-2.0

//! The native backend: the facade's dispatcher over one session, run by worker threads in this process (two for
//! interactive requests, where the page cancels what it no longer shows, and one for jobs). Each request has its own
//! cancel flag, and every event and completion calls the [`Waker`] it was given. Roots are host files opened through
//! `ngfxe-fw-host`, the only place the studio's engine touches the host; a test hands it its own opener.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender, unbounded};
use ngfxe_fw_core::ctx::{Cancel, DefaultCtx};
use ngfxe_fw_core::{Error, Limits};
use ngfxe_fw_facade::rpc::{Opened, Opener, Server};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_proto::{Answer, Capabilities, Lane, ReqId, Request, RootSpec};

use super::{Backend, BackendMsg, Notice, Waker};

/// Opens host files by path (private: the root is named by its path, shown locally, never exported).
#[derive(Clone, Debug, Default)]
pub struct HostOpener {
    /// The cache whose `dies/` holds the builds' factory images.
    pub cache: Option<PathBuf>,
}

/// The part of an image two phones of one firmware have alike: within its MCU software, past the header with the phone's
/// own identity.
const FIRMWARE: std::ops::Range<usize> = 0x1_0000..0x11_0000;

/// Whether the file at `path` starts with the firmware of `image`.
fn same_firmware(path: &Path, image: &[u8]) -> bool {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut there = vec![0; FIRMWARE.len()];
    let read = std::fs::File::open(path).and_then(|mut f| {
        f.seek(SeekFrom::Start(FIRMWARE.start as u64))?;
        f.read_exact(&mut there)
    });
    read.is_ok() && image.get(FIRMWARE) == Some(there.as_slice())
}

impl Opener for HostOpener {
    fn open(&self, root: &RootSpec) -> Result<Opened, Error> {
        match root {
            RootSpec::HostPath { path } => {
                let p = Path::new(path);
                if !p.is_file() {
                    return Err(Error::NotFound);
                }
                Ok(Opened {
                    source: ngfxe_fw_host::FileSource::source(p)?,
                    name: path.clone(),
                })
            }
            RootSpec::File { .. } => Err(Error::InvalidArg {
                what: "a browser file handle on the native studio",
            }),
        }
    }

    fn factory_of(&self, image: &[u8]) -> Option<Vec<u8>> {
        crate::native::host::cached_dies(self.cache.as_deref())
            .into_iter()
            .find(|(_, die)| same_firmware(Path::new(die), image))
            .and_then(|(_, die)| std::fs::read(die).ok())
    }
}

struct Job {
    id: ReqId,
    req: Request,
    cancel: Cancel,
}

/// Interactive worker threads.
const INTERACTIVE: usize = 2;

/// The native backend.
pub struct LocalBackend {
    interactive: Option<Sender<Job>>,
    jobs: Option<Sender<Job>>,
    out: Receiver<BackendMsg>,
    next: u64,
    in_flight: BTreeSet<ReqId>,
    cancels: Arc<Mutex<BTreeMap<ReqId, Cancel>>>,
    caps: Arc<Capabilities>,
    threads: Vec<JoinHandle<()>>,
    ready_sent: bool,
    ready_tx: Sender<BackendMsg>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LocalBackend {
    /// A backend over host files, the builds' factory images in `cache`, calling `wake` whenever something arrives.
    ///
    /// # Errors
    /// The session could not start (a registry defect).
    pub fn native(cache: Option<PathBuf>, wake: Option<Waker>) -> Result<LocalBackend, String> {
        LocalBackend::with_opener(Box::new(HostOpener { cache }), wake)
    }

    /// A backend whose roots come from `opener` (a test's synthesised files).
    ///
    /// # Errors
    /// The session could not start (a registry defect).
    pub fn with_opener(opener: Box<dyn Opener>, wake: Option<Waker>) -> Result<LocalBackend, String> {
        let session = Session::new(Config::default(), HostServices::default()).map_err(|e| e.to_string())?;
        let server = Arc::new(Server::new(session, opener));
        let caps = Arc::new(server.capabilities());
        let (itx, irx) = unbounded::<Job>();
        let (jtx, jrx) = unbounded::<Job>();
        let (otx, orx) = unbounded::<BackendMsg>();
        let cancels: Arc<Mutex<BTreeMap<ReqId, Cancel>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let mut threads = Vec::new();
        for (k, rx) in (0..INTERACTIVE)
            .map(|k| (format!("ngfxe-fw-studio-i{k}"), irx.clone()))
            .chain(std::iter::once((String::from("ngfxe-fw-studio-job"), jrx)))
        {
            let (server, out, cancels, wake) = (Arc::clone(&server), otx.clone(), Arc::clone(&cancels), wake.clone());
            let t = std::thread::Builder::new()
                .name(k)
                .spawn(move || work(&server, &rx, &out, &cancels, wake.as_ref()))
                .map_err(|e| format!("cannot start a worker thread: {e}"))?;
            threads.push(t);
        }
        Ok(LocalBackend {
            interactive: Some(itx),
            jobs: Some(jtx),
            out: orx,
            next: 1,
            in_flight: BTreeSet::new(),
            cancels,
            caps,
            threads,
            ready_sent: false,
            ready_tx: otx,
        })
    }
}

fn work(
    server: &Server,
    rx: &Receiver<Job>,
    out: &Sender<BackendMsg>,
    cancels: &Mutex<BTreeMap<ReqId, Cancel>>,
    wake: Option<&Waker>,
) {
    while let Ok(job) = rx.recv() {
        let d = DefaultCtx {
            cancel: job.cancel.clone(),
            ..DefaultCtx::with_limits(Limits::desktop())
        };
        let ctx = d.ctx();
        let id = job.id;
        let a = if job.cancel.is_cancelled() {
            Answer::cancelled()
        } else {
            let mut events = |e| {
                let _ = out.send(BackendMsg::Event(id, e));
                if let Some(w) = wake {
                    w();
                }
            };
            server.dispatch(&job.req, &ctx, &mut events)
        };
        lock(cancels).remove(&id);
        let _ = out.send(BackendMsg::Done(id, a));
        if let Some(w) = wake {
            w();
        }
    }
}

impl Backend for LocalBackend {
    fn send(&mut self, req: Request) -> ReqId {
        let id = ReqId(self.next);
        self.next += 1;
        let cancel = Cancel::new();
        lock(&self.cancels).insert(id, cancel.clone());
        self.in_flight.insert(id);
        let lane = match req.lane() {
            Lane::Job => &self.jobs,
            Lane::Interactive => &self.interactive,
        };
        let job = Job { id, req, cancel };
        if lane.as_ref().is_none_or(|l| l.send(job).is_err()) {
            // the workers are gone (shutting down): the request still ends with its one terminal
            let _ = self.ready_tx.send(BackendMsg::Done(id, Answer::cancelled()));
        }
        id
    }

    fn poll(&mut self) -> Vec<BackendMsg> {
        let mut v = Vec::new();
        if !self.ready_sent {
            self.ready_sent = true;
            v.push(BackendMsg::Notice(Notice::Ready(Arc::clone(&self.caps))));
        }
        while let Ok(m) = self.out.try_recv() {
            if let BackendMsg::Done(id, _) = &m {
                self.in_flight.remove(id);
            }
            v.push(m);
        }
        v
    }

    fn cancel(&mut self, id: ReqId) {
        if let Some(c) = lock(&self.cancels).get(&id) {
            c.cancel();
        }
    }

    fn capabilities(&self) -> Option<Arc<Capabilities>> {
        Some(Arc::clone(&self.caps))
    }

    fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    fn describe(&self) -> String {
        format!("Native · {} workers", self.threads.len())
    }
}

impl Drop for LocalBackend {
    fn drop(&mut self) {
        for c in lock(&self.cancels).values() {
            c.cancel();
        }
        self.interactive = None;
        self.jobs = None;
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
