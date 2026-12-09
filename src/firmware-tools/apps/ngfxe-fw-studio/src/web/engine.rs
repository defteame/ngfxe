// SPDX-License-Identifier: MPL-2.0

//! The engine's worker: the facade's dispatcher over one session whose roots are the page's `File` handles, each read
//! through a [`BlobSource`] (`FileReaderSync` over `Blob.slice`, a megabyte block at a time with a small cache;
//! sequential 1 MiB slices read ~7× faster than 64 KiB ones). The engine is synchronous: one request runs to its end
//! before the next message is taken, and the core's backend queues the rest. Answers go back as JSON with their bytes
//! transferred.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use js_sys::Uint8Array;
use ngfxe_bytes::{Cost, IoError, ReadAt, Source};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{Error, Limits};
use ngfxe_fw_facade::rpc::{Opened, Opener, Server};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_proto::{RequestEnvelope, RootSpec};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{DedicatedWorkerGlobalScope, File, FileReaderSync, MessageEvent};

use super::wire::{Call, Reply};
use super::{console_error, install_panic_hook};

/// The block a `File` is read in.
const BLOCK: u64 = 1 << 20;
/// Blocks kept per file.
const BLOCKS_KEPT: usize = 32;

/// The blocks read, by number, and the order they came in (the oldest dropped first).
type Blocks = (BTreeMap<u64, Vec<u8>>, VecDeque<u64>);

/// A browser `File` as a source of the engine: positional reads through `FileReaderSync` (worker-only), in
/// [`BLOCK`]-sized slices, the last [`BLOCKS_KEPT`] kept.
struct BlobSource {
    file: File,
    len: u64,
    reader: FileReaderSync,
    cache: RefCell<Blocks>,
}

impl BlobSource {
    fn new(file: File) -> Result<BlobSource, JsValue> {
        let len = file.size() as u64;
        Ok(BlobSource {
            file,
            len,
            reader: FileReaderSync::new()?,
            cache: RefCell::new((BTreeMap::new(), VecDeque::new())),
        })
    }

    fn block(&self, k: u64) -> Result<(), IoError> {
        if self.cache.borrow().0.contains_key(&k) {
            return Ok(());
        }
        let a = k * BLOCK;
        let b = (a + BLOCK).min(self.len);
        let err = |e: JsValue| IoError::Backend {
            code: -1,
            message: format!("the browser's file read: {e:?}").into_boxed_str(),
        };
        let slice = self.file.slice_with_f64_and_f64(a as f64, b as f64).map_err(err)?;
        let buf = self.reader.read_as_array_buffer(&slice).map_err(err)?;
        let bytes = Uint8Array::new(&buf).to_vec();
        let mut c = self.cache.borrow_mut();
        c.0.insert(k, bytes);
        c.1.push_back(k);
        while c.1.len() > BLOCKS_KEPT {
            if let Some(old) = c.1.pop_front() {
                c.0.remove(&old);
            }
        }
        Ok(())
    }
}

impl ReadAt for BlobSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len {
            return Ok(0);
        }
        let n = (self.len - off).min(buf.len() as u64) as usize;
        let mut done = 0usize;
        while done < n {
            let pos = off + done as u64;
            let k = pos / BLOCK;
            self.block(k)?;
            let c = self.cache.borrow();
            let Some(b) = c.0.get(&k) else {
                return Err(IoError::Backend {
                    code: -1,
                    message: "a block went missing".into(),
                });
            };
            let at = (pos - k * BLOCK) as usize;
            let take = (b.len() - at).min(n - done);
            if let (Some(dst), Some(src)) = (buf.get_mut(done..done + take), b.get(at..at + take)) {
                dst.copy_from_slice(src);
            }
            done += take;
        }
        Ok(n)
    }

    fn cost(&self) -> Cost {
        Cost::Local
    }
}

/// Opens the page's files by handle (the page posts each `File` beside the `open` that names it).
struct FileOpener {
    files: Rc<RefCell<BTreeMap<u32, File>>>,
}

impl Opener for FileOpener {
    fn open(&self, root: &RootSpec) -> Result<Opened, Error> {
        match root {
            RootSpec::File { name, handle } => {
                let f = self.files.borrow().get(handle).cloned().ok_or(Error::NotFound)?;
                let src = BlobSource::new(f).map_err(|_| {
                    Error::Io(IoError::Backend {
                        code: -1,
                        message: "no FileReaderSync here".into(),
                    })
                })?;
                // one thread: the engine shares its sources by `Arc`, and a browser `File` is not `Send`
                #[allow(clippy::arc_with_non_send_sync)]
                let s: Source = Arc::new(src);
                Ok(Opened {
                    source: s,
                    name: name.clone(),
                })
            }
            RootSpec::HostPath { .. } => Err(Error::InvalidArg {
                what: "a host path in the browser",
            }),
        }
    }
}

struct State {
    scope: DedicatedWorkerGlobalScope,
    server: Server,
    files: Rc<RefCell<BTreeMap<u32, File>>>,
}

/// Posts `m` to the core (the wire's form), its buffers transferred.
fn post(scope: &DedicatedWorkerGlobalScope, m: &Reply) {
    let (msg, transfer) = m.encode();
    if let Err(e) = scope.post_message_with_transfer(&msg, &transfer) {
        console_error(&format!("ngfxe-fw-studio worker: a post failed: {e:?}"));
    }
}

impl State {
    /// Answers one request: its events, then its result, posted as they come.
    fn call(&self, env: RequestEnvelope, file: Option<File>) {
        let id = env.id;
        if let (
            Some(f),
            ngfxe_fw_proto::Request::Open {
                root: RootSpec::File { handle, .. },
            },
        ) = (file, &env.request)
        {
            self.files.borrow_mut().insert(*handle, f);
        }
        let d = DefaultCtx::with_limits(Limits::web());
        let ctx = d.ctx();
        let scope = self.scope.clone();
        let mut events = move |e| post(&scope, &Reply::Event(id, e));
        let a = self.server.dispatch(&env.request, &ctx, &mut events);
        post(&self.scope, &Reply::Result(id, a.terminal, a.data));
    }
}

fn start(scope: DedicatedWorkerGlobalScope) -> Result<(), JsValue> {
    let files: Rc<RefCell<BTreeMap<u32, File>>> = Rc::new(RefCell::new(BTreeMap::new()));
    let cfg = Config {
        limits: Limits::web(),
        ..Config::default()
    };
    let session = Session::new(cfg, HostServices::default()).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let server = Server::new(
        session,
        Box::new(FileOpener {
            files: Rc::clone(&files),
        }),
    );
    let caps = server.capabilities();
    let state = Rc::new(State {
        scope: scope.clone(),
        server,
        files,
    });
    let st = Rc::clone(&state);
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
        if let Some(Call { request, file }) = Call::decode(&ev.data()) {
            st.call(request, file);
        }
    })
    .into_js_value();
    scope.set_onmessage(Some(on_message.unchecked_ref()));
    post(&scope, &Reply::Ready(caps));
    Ok(())
}

/// The worker's entry point (`main` of the `ngfxe-fw-studio-worker` binary). Outside a dedicated worker it returns.
pub fn worker_main() {
    let Ok(scope) = js_sys::global().dyn_into::<DedicatedWorkerGlobalScope>() else {
        return;
    };
    install_panic_hook();
    if let Err(e) = start(scope.clone()) {
        console_error(&format!("ngfxe-fw-studio worker: cannot start: {e:?}"));
        post(&scope, &Reply::Failed(format!("{e:?}")));
    }
}
