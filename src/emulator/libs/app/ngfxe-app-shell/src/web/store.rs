// SPDX-License-Identifier: MPL-2.0

//! The core's storage: the origin-private file system through synchronous access handles (which exist only in dedicated
//! workers, the reason the phone's files live here and not on the page); where they are missing (an older engine, a
//! private window), IndexedDB, one record per file, the kept die mirrored in memory and put whole when it changes;
//! where neither is (Node, a test), memory ([`MemoryStorage`]), nothing outliving the core. Each is a [`Storage`]
//! ([`crate::storage`]).
//!
//! Paths are [`ngfxe_app_model::store::layout`]'s, `/`-separated, under the root folder `ngfxe/`. Opening a folder or
//! file is asynchronous in both; reading and writing an open file ([`SyncFile`]) is synchronous in OPFS, so the kept
//! state is written within the asking task (a pause, a close, a page going away): what a power cut at that step leaves.
//!
//! One handle per file: OPFS gives a file one synchronous access handle at a time, refusing a second request while one
//! is open or merely in flight ([`Owners`]' measurements), and refusing to remove a file with one open. The core's
//! tasks interleave at every `await` (the keeper writing the phone's files, *Export phone instance*, the launcher's
//! list, an import, the kept state held open while the phone runs), so each opening goes through the store's
//! [`Owners`]: a file open or opening is shared (the same handle, never a second request) and closed when its last user
//! closes it ([`SyncFile::close`], or dropping it), one the browser has deleted meanwhile never (`OpfsFile::close`).
//! Every access handle is asked for in `Opfs::handle` only, its file handle kept referenced while open (a request whose
//! file handle is collected may never be answered), and no answer is awaited past 30 s. IndexedDB and memory lock
//! nothing.
//!
//! A whole file is written all at once ([`Store::write`], [`Store::begin`]): in OPFS its bytes go into a temporary
//! under [`WRITING`], then moved over the file, so a tab closing mid-write leaves the old file or the new one, never a
//! truncated one. The file replaced is emptied first, for the browser's count (`Opfs::empty_taken`), the temporary
//! named for it beforehand, so a start after a cut between the two finishes the move (`Opfs::clear_stale`). A move the
//! storage refuses once the file was emptied is written in place; refused that too (full), a small file gets its old
//! bytes back (`KEEP_MAX`). IndexedDB records are atomic already; memory is gone with the core. Where the engine moves
//! no file (it has no `move`, or refuses it: tried as the core starts, `Opfs::can_move`), and for a file open here
//! (the running phone's kept die), a file is written in place.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{Array, Function, Promise, Reflect, Uint8Array};
use ngfxe_app_proto::protocol::StoreChoice;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    FileSystemDirectoryHandle, FileSystemFileHandle, FileSystemGetDirectoryOptions, FileSystemGetFileOptions,
    FileSystemHandle, FileSystemHandleKind, FileSystemReadWriteOptions, FileSystemRemoveOptions,
    FileSystemSyncAccessHandle, IdbDatabase, IdbFactory, IdbObjectStore, IdbRequest, IdbTransactionMode,
};

use crate::storage::{
    MemoryStorage, Owners, Recovery, Share, Silence, Storage, Turns, bound_name, bound_to, last_bound, normal, parts,
    recovery,
};
use crate::web::files;

/// The root folder in the origin's storage.
const ROOT: &str = "ngfxe";
/// IndexedDB's database and object store.
const IDB_NAME: &str = "ngfxe";
const IDB_STORE: &str = "files";
/// The first part of the key of a folder's mark ([`Store::claim`]): beside the files' keys, which are strings, so no
/// listing, copy or count of a folder's files has it, in no version of the core.
const IDB_MARK: &str = "mark";
/// Why a write is refused into a folder another context marked as its own.
const MARKED: &str = "the folder is another tab's now";

/// The names of a refusal to open a file (OPFS) that another context has open: the specification's, which Chrome gives,
/// and WebKit's (its `FileSystemStorageHandle::createSyncAccessHandle`), so Safari's. The second has other causes too:
/// it is taken for this one only where a file is opened, and only for as long as a file held is waited for.
const HELD: [&str; 2] = ["NoModificationAllowedError", "InvalidStateError"];

/// The bytes of a file read at a time for its hash ([`Store::sha256`]).
const HASHED: usize = 1 << 20;

/// The folder (under the root) where a whole file is written before it is moved into place; no listing of the core's
/// reads it.
pub const WRITING: &str = ".writing";

/// A JavaScript error.
#[must_use]
pub fn js_err(e: &JsValue) -> String {
    if let Some(s) = e.as_string() {
        return s;
    }
    Reflect::get(e, &JsValue::from_str("message"))
        .ok()
        .and_then(|m| m.as_string())
        .unwrap_or_else(|| format!("{e:?}"))
}

/// The storage. A clone is the same storage (its open files shared).
#[derive(Clone)]
pub enum Store {
    /// The origin-private file system, through synchronous access handles.
    Opfs(Opfs),
    /// IndexedDB.
    Idb(Idb),
    /// Memory (Node, tests).
    Memory(MemoryStorage),
}

/// The origin-private file system: the core's folder in it, and the files open — one handle a file.
#[derive(Clone)]
pub struct Opfs {
    root: FileSystemDirectoryHandle,
    /// Each open file's opening — the browser's promise of its handle, answered or not — and who shares it.
    owners: Rc<RefCell<Owners<Opening>>>,
    /// The files on their way to be closed ([`OpfsFile::close`]), each with the promise that it is done with.
    closing: Closing,
    /// A whole file is written in a temporary moved into place: this engine's file handles can be moved
    /// ([`Self::can_move`]; `[C]` Chrome 153: over an existing file and from another folder; refused while either has
    /// an access handle open).
    moves: bool,
    /// This core's temporaries: their names' prefix (its own, so two tabs' never meet) and the next one's number.
    temps: Rc<(String, Cell<u64>)>,
    /// When the core connected (`Date.now()`): a file held elsewhere is waited for a moment after ([`LETTING_GO_MS`]).
    started: f64,
}

/// What is being closed: each file's last share, and the promise that ends once it is closed, or left as it is.
type Closing = Rc<RefCell<Vec<(Share, Promise)>>>;

/// How long a file is open before it is looked for ahead of its close, milliseconds ([`OpfsFile::close`]): one opened
/// for a small read or write is closed at once.
const LOOK_FROM_MS: f64 = 100.0;

/// A file's access handle as requested: the browser's promise, and the file handle it was asked of, kept referenced
/// while the file is open. A request whose file handle is collected before the answer may never be answered (`[C]`
/// Chrome 153: with the file handle dropped at once every run had a request unanswered for good within 20 s; kept, none
/// in 150 s, the slowest answer 4.9 s).
#[derive(Clone)]
struct Opening {
    promise: Promise,
    file: FileSystemFileHandle,
    /// When it was asked for (`Date.now()`).
    since: f64,
    /// The storage worker owns this handle until it reports the append and closes the file.
    appending: bool,
}

/// How long an access handle is waited for before the request is given up (a request the browser never answers would
/// otherwise hold every task waiting on the file, and the core's requests behind them). The slowest answer measured
/// took 4.9 s (`[C]` Chrome 153, a loaded host).
const ANSWER_MS: i32 = 30_000;

/// How long after a core starts a file another context holds is waited for, milliseconds: the previous page in this
/// tab, or a tab just closed, ends its core as it goes (`pagehide`), and that core's worker releases its files a moment
/// later; a file still held past this is another tab's and refused at once from then on.
const LETTING_GO_MS: f64 = 5_000.0;

/// The largest file whose bytes a whole write keeps in memory while it replaces it (`Opfs::move_into`), so that a
/// replacement the storage refuses at every step puts them back. The core's own records (a phone's options, its record
/// of the image, the launcher's list, a skin's manifest) are a few KiB, a copy that costs nothing. A die, a flash image
/// or a snapshot (4 MiB and up) is not copied: the worker's WebAssembly memory never shrinks, so a copy that size would
/// keep the worker that much larger until it ends. Such a file refused at every step is said to be lost.
const KEEP_MAX: u64 = 1 << 20;

/// How many more times a file another context holds is read as it stands after a refused read, 25 ms apart
/// ([`Store::read_unheld`]): its `File` is refused once that context has written to it since it was taken.
const UNHELD_TRIES: u32 = 4;

impl Opfs {
    /// `path`'s synchronous access handle, shared: the one open or being opened, else a new one, asked for in the same
    /// turn as the file's lookup ends and only when no other is open or asked for, so never two at once. With `create`,
    /// a missing file (and its folders) is made; without, `Ok(None)`. Refused because another context holds the file,
    /// it is asked for again while the core is young ([`LETTING_GO_MS`]).
    ///
    /// # Errors
    /// The browser's (another context, a second tab, holding the file; a file that cannot be made); no answer in
    /// [`ANSWER_MS`] (the request is given up: the next opening asks anew, and a late answer is closed at once).
    async fn handle(&self, path: &str, create: bool) -> Result<Option<SyncFile>, String> {
        self.handle_until(path, create, self.started + LETTING_GO_MS).await
    }

    /// [`Self::handle`], a file another context holds asked for again until `until` (`Date.now()`, ms).
    async fn handle_until(&self, path: &str, create: bool, until: f64) -> Result<Option<SyncFile>, String> {
        loop {
            match self.ask(path, create).await {
                Err((_, true)) if js_sys::Date::now() < until => sleep_ms(25).await,
                r => return r.map_err(|(e, _)| e),
            }
        }
    }

    /// Join the current operation or start an open, once an earlier one is closed. A lookup may yield to another
    /// caller.
    async fn opening(&self, path: &str, create: bool) -> Result<Option<(Opening, Share)>, String> {
        loop {
            let joined = self.owners.borrow_mut().join(path);
            if joined.is_some() {
                return Ok(joined);
            }
            let closed = self.closed(path).await;
            let fh = match Store::file(&self.root, path, create).await {
                Ok(fh) => fh,
                Err(e) if create => return Err(e),
                Err(_) => return Ok(None),
            };
            if closed && self.is_closing(path).is_some() {
                continue;
            }
            return Ok(Some(self.owners.borrow_mut().claim(path, || Opening {
                promise: fh.create_sync_access_handle(),
                file: fh,
                since: js_sys::Date::now(),
                appending: false,
            })));
        }
    }

    /// The promise of a file at `path`, or under it, that is on its way to be closed ([`OpfsFile::close`]).
    fn is_closing(&self, path: &str) -> Option<Promise> {
        let path = normal(path);
        let under = format!("{path}/");
        let closing = self.closing.borrow();
        let on = |p: &str| path.is_empty() || p == path || p.starts_with(&under);
        closing.iter().find(|(s, _)| on(s.path())).map(|(_, done)| done.clone())
    }

    /// Ends once no file at `path`, or under it, is on its way to be closed; `false`: one still is, its browser silent
    /// for [`ANSWER_MS`].
    async fn closed(&self, path: &str) -> bool {
        while let Some(done) = self.is_closing(path) {
            if answer_within(&done, ANSWER_MS).await.is_none() {
                return false;
            }
        }
        true
    }

    /// One request for `path`'s handle. Only an open refused by another context may be retried.
    async fn ask(&self, path: &str, create: bool) -> Result<Option<SyncFile>, (String, bool)> {
        let (opening, share) = loop {
            let Some((opening, share)) = self.opening(path, create).await.map_err(|e| (e, false))? else {
                return Ok(None);
            };
            if !opening.appending {
                break (opening, share);
            }
            // The appender alone receives the outcome. A reader opens the file as it stands afterwards.
            let _ = JsFuture::from(opening.promise).await;
            self.owners.borrow_mut().finished(&share);
        };
        let answer = answer_within(&opening.promise, ANSWER_MS).await;
        let h = match answer {
            Some(r) => r.and_then(|h| {
                h.dyn_into::<FileSystemSyncAccessHandle>()
                    .map_err(|_| JsValue::from_str("not a sync handle"))
            }),
            None => {
                // given up: a late grant is let go at once, so the file is not left locked
                let close = wasm_bindgen::closure::Closure::<dyn FnMut(JsValue)>::new(|h: JsValue| {
                    if let Ok(h) = h.dyn_into::<FileSystemSyncAccessHandle>() {
                        h.close();
                    }
                });
                let _ = opening.promise.then(&close);
                // called at most once, when (if ever) the answer comes
                close.forget();
                Err(JsValue::from_str(&format!(
                    "the browser did not answer in {} s",
                    ANSWER_MS / 1_000
                )))
            }
        };
        match h {
            Ok(handle) => Ok(Some(SyncFile::Opfs(Rc::new(OpfsFile {
                handle,
                file: opening.file,
                since: opening.since,
                share,
                owners: Rc::clone(&self.owners),
                closing: Rc::clone(&self.closing),
                closed: Cell::new(false),
            })))),
            Err(e) => {
                self.owners.borrow_mut().failed(&share);
                let held = error_name(&e).is_some_and(|n| HELD.contains(&n.as_str()));
                Err((unopened(path, held, &e), held))
            }
        }
    }

    /// Append on the storage worker. False means the caller still owns the bytes and must do
    /// the append locally. An issued write is never repeated after an uncertain outcome.
    async fn try_append(&self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        let until = self.started + LETTING_GO_MS;
        loop {
            let Some(send) = Reflect::get(&js_sys::global(), &"ngfxeAppend".into())
                .ok()
                .and_then(|h| h.dyn_into::<Function>().ok())
            else {
                return Ok(false);
            };
            if self.owners.borrow().users(path) != 0 {
                return Ok(false);
            }
            let file = Store::file(&self.root, path, true).await?;
            // From this second check through dispatch and reservation there is no yield. Never
            // compete with a local file that was opened while the browser looked up the path,
            // or is on its way to be closed.
            if self.owners.borrow().users(path) != 0 || self.is_closing(path).is_some() {
                return Ok(false);
            }
            let answer = send
                .call3(&JsValue::UNDEFINED, &file, &Uint8Array::from(bytes), &ANSWER_MS.into())
                .map_err(|e| js_err(&e))?;
            if answer.is_undefined() {
                return Ok(false);
            }
            let promise = answer.dyn_into::<Promise>().map_err(|_| "invalid append request")?;
            let (job, share) = self.owners.borrow_mut().claim(path, || Opening {
                promise,
                file,
                since: js_sys::Date::now(),
                appending: true,
            });
            let result = JsFuture::from(job.promise).await;
            self.owners.borrow_mut().finished(&share);
            let Err(e) = result else { return Ok(true) };
            let flag = |name: &str| Reflect::get(&e, &name.into()).ok().and_then(|v| v.as_bool()) == Some(true);
            if !flag("opening") {
                return Err(js_err(&e));
            }
            let held = flag("held");
            if !held || js_sys::Date::now() >= until {
                return Err(unopened(path, held, &e));
            }
            sleep_ms(25).await;
        }
    }

    /// A new temporary's path, under [`WRITING`].
    fn temp(&self) -> String {
        let (prefix, next) = &*self.temps;
        let n = next.get();
        next.set(n + 1);
        format!("{WRITING}/{prefix}-{n}")
    }

    /// Whether this engine moves files, tried on a temporary: one may have `move` and refuse every call of it (`[C]`
    /// Android's web view 124: `NotAllowedError`), where nothing could be written whole.
    async fn can_move(&self) -> bool {
        let (from, to) = (self.temp(), self.temp());
        let s = Store::Opfs(self.clone());
        match s.open(&from).await {
            Ok(f) => f.close_now(),
            // no file made, so nothing learnt: a write goes the way that leaves the file there as it was
            Err(_) => return true,
        }
        let moved = self.rename_plain(&from, &to).await.is_ok();
        let _ = s.remove(if moved { &to } else { &from }).await;
        moved
    }

    /// Moves the closed file `src` (a whole write's temporary, or a file renamed) over `path` (making its folders), so
    /// the file at `path` becomes it, whole, at once. Where a file is there, `src` is first named for it in [`WRITING`]
    /// ([`bound_name`]: written and flushed already, so whole), then the file there is emptied ([`Self::empty_taken`])
    /// and the move asked for in the same turn: a page closed between those two steps leaves the file empty and the
    /// bound temporary whole beside it, and the next start finishes the move ([`Self::clear_stale`]), or whoever holds
    /// the file's folder before that ([`Store::finish`]). A move refused because a handle is open on `path` for a
    /// moment (a listing reading it, an export) is retried once it is released, 5 s at most; one refused before
    /// anything was emptied names `src` back. One refused after the file there was emptied has the new bytes written in
    /// its place. Where the storage refuses that too (full), the old bytes go back, kept in memory up to [`KEEP_MAX`],
    /// and `src` is named back: the file as it was, never an empty one. A larger file is then said to be lost: it stays
    /// empty, and its new bytes, in the bound temporary, go in its place at the next start.
    async fn move_into(&self, src: &str, path: &str) -> Result<(), String> {
        let _ = self.closed(src).await;
        let ps = parts(path);
        let (name, dirs) = ps.split_last().ok_or("an empty path")?;
        let dir = Store::dir(&self.root, dirs, true).await?;
        // a file there: the source named for it first, in the temporaries' folder
        let bound = if Store::file(&self.root, path, false).await.is_ok() {
            let own = if parts(src).first() == Some(&WRITING) {
                src.rsplit('/').next().unwrap_or(src).to_owned()
            } else {
                let t = self.temp();
                t.rsplit('/').next().unwrap_or(&t).to_owned()
            };
            let b = format!("{WRITING}/{}", bound_name(&own, path));
            self.rename_plain(src, &b).await?;
            Some(b)
        } else {
            None
        };
        let from = bound.as_deref().unwrap_or(src);
        let file = Store::file(&self.root, from, false).await?;
        let mv: Function = Reflect::get(&file, &JsValue::from_str("move"))
            .ok()
            .and_then(|f| f.dyn_into().ok())
            .ok_or("this browser cannot move a file")?;
        // asked again every 10 ms while a handle is open on the file, 500 times at most (5 s)
        let mut left = 500;
        let mut emptied = false;
        // the bytes of the file there, read before it is emptied (up to `KEEP_MAX`)
        let mut old: Option<Vec<u8>> = None;
        let refused = loop {
            let held = self.owners.borrow().users(path) > 0;
            let taken = if held { Err(None) } else { self.take(path).await };
            let r = match taken {
                // emptied and moved in one turn: no task of this core opens the file between
                Ok(there) => {
                    if !emptied && let [f] = there.as_slice() {
                        old = f.size().ok().filter(|n| *n <= KEEP_MAX).and_then(|_| f.read_all().ok());
                    }
                    emptied |= !there.is_empty();
                    Self::empty_taken(&there);
                    mv.call2(&file, &dir, &JsValue::from_str(name)).and_then(|p| {
                        p.dyn_into::<Promise>()
                            .map_err(|_| JsValue::from_str("move gave no promise"))
                    })
                }
                Err(None) => Err(JsValue::from_str("in use here")),
                Err(Some(e)) => Err(JsValue::from_str(&e)),
            };
            let r = match r {
                Ok(p) => JsFuture::from(p).await.map(|_| ()),
                Err(e) => Err(e),
            };
            match r {
                Ok(()) => return Ok(()),
                // a full storage stays full: only a handle let go is waited for
                Err(e)
                    if left > 0
                        && (self.owners.borrow().users(path) > 0 || emptied)
                        && error_name(&e).as_deref() != Some("QuotaExceededError") =>
                {
                    sleep_ms(10).await;
                    left -= 1;
                }
                Err(e) => break e,
            }
        };
        if !emptied {
            // nothing emptied: the source as it was
            if let Some(b) = &bound {
                let _ = self.rename_plain(b, src).await;
            }
            return Err(format!("{path}: {}", js_err(&refused)));
        }
        // emptied: the new bytes written in its place
        let written = match Store::Opfs(self.clone()).read(from).await {
            Ok(Some(bytes)) => self.put_in_place(path, &bytes).await,
            Ok(None) => Err(format!("{from}: gone")),
            Err(e) => Err(e),
        };
        let Err(e) = written else {
            let _ = self.remove_emptied(from).await;
            return Ok(());
        };
        let e = e.trim_end_matches('.');
        // refused too: the old bytes back, the source named back
        if let Some(old) = old
            && self.put_in_place(path, &old).await.is_ok()
        {
            if let Some(b) = &bound {
                let _ = self.rename_plain(b, src).await;
            }
            return Err(format!("{path}: {e}. The file is as it was."));
        }
        // lost: left empty, so the next start puts the bound temporary in its place (`Self::clear_stale`)
        Err(match bound {
            Some(_) => format!("{path}: {e}. The file is lost; its new bytes go in its place when ngfxe next starts."),
            None => format!("{path}: {e}. The file is lost."),
        })
    }

    /// Moves the file `from` to `to` (making its folders) as it is, emptying nothing: to a name where no file is, or
    /// over an empty file.
    async fn rename_plain(&self, from: &str, to: &str) -> Result<(), String> {
        let ps = parts(to);
        let (name, dirs) = ps.split_last().ok_or("an empty path")?;
        let dir = Store::dir(&self.root, dirs, true).await?;
        let file = Store::file(&self.root, from, false).await?;
        let mv: Function = Reflect::get(&file, &JsValue::from_str("move"))
            .ok()
            .and_then(|f| f.dyn_into().ok())
            .ok_or("this browser cannot move a file")?;
        let p: Promise = mv
            .call2(&file, &dir, &JsValue::from_str(name))
            .map_err(|e| js_err(&e))?
            .dyn_into()
            .map_err(|_| "move gave no promise".to_owned())?;
        JsFuture::from(p)
            .await
            .map(|_| ())
            .map_err(|e| format!("{to}: {}", js_err(&e)))
    }

    /// `bytes` written as the whole of `path` in place, through its handle (a move over it refused after it was
    /// emptied). Refused, the file is left empty, never part of them, so the next start can tell it ([`recovery`]).
    async fn put_in_place(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let f = Store::Opfs(self.clone()).open(path).await?;
        let r = f
            .truncate(0)
            .and_then(|()| f.write_at(0, bytes))
            .and_then(|()| f.flush());
        if r.is_err() {
            let _ = f.truncate(0).and_then(|()| f.flush());
        }
        f.close();
        r
    }

    /// Every file at `path` (a file, or a folder and all in it), by its path.
    async fn files_at(&self, path: &str) -> Vec<String> {
        if Store::file(&self.root, path, false).await.is_ok() {
            return vec![normal(path)];
        }
        let base = normal(path);
        Storage::walk(&Store::Opfs(self.clone()), &base)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|rel| if base.is_empty() { rel } else { format!("{base}/{rel}") })
            .collect()
    }

    /// Every file at `path` taken, each through its own access handle and opened by nothing else here, before it is
    /// emptied ([`Self::empty_taken`]): all or none. `Err(None)`: one is open in this core; `Err(Some(why))`: another
    /// context holds one.
    async fn take(&self, path: &str) -> Result<Vec<SyncFile>, Option<String>> {
        let mut taken = Vec::new();
        let mut refused = None;
        for p in self.files_at(path).await {
            match self.handle(&p, false).await {
                Ok(Some(f)) if self.owners.borrow().users(&p) == 1 => taken.push(f),
                Ok(Some(f)) => {
                    f.close();
                    refused = Some(None);
                }
                Ok(None) => {}
                Err(e) => refused = Some(Some(e)),
            }
            if refused.is_some() {
                break;
            }
        }
        match refused {
            None => Ok(taken),
            Some(why) => {
                for f in &taken {
                    f.close();
                }
                Err(why)
            }
        }
    }

    /// Empties the files taken ([`Self::take`]) and lets them go, before they are removed or replaced. Chrome never
    /// counts the bytes a synchronous access handle writes in the usage it keeps for the origin, yet subtracts a file's
    /// size when it is removed or replaced: a file removed whole leaves that usage below zero, which the browser reads
    /// back after a restart as nearly 4 GiB (`[C]` Chrome 153 and 158: 16 MiB written through a handle, closed and
    /// removed reads 4080 MiB after a restart, with no file left). Emptied through a handle, which it does not count
    /// either, the file subtracts nothing. Every file of this store is written through a handle.
    fn empty_taken(files: &[SyncFile]) {
        for f in files {
            let _ = f.truncate(0).and_then(|()| f.flush());
            f.close_now();
        }
    }

    /// Removes `path` (a file, or a folder and all in it), every file in it emptied first ([`Self::empty_taken`]); a
    /// missing one is no error. A removal the browser refuses just after the files were let go is asked again a moment
    /// later.
    ///
    /// # Errors
    /// A file another context holds (nothing removed or emptied), or the browser's.
    async fn remove_emptied(&self, path: &str) -> Result<(), String> {
        let ps = parts(path);
        let Some((name, dirs)) = ps.split_last() else {
            return Ok(());
        };
        let Ok(d) = Store::dir(&self.root, dirs, false).await else {
            return Ok(());
        };
        let taken = match self.take(path).await {
            Ok(t) => t,
            Err(None) => return Err(format!("{path}: in use (a file of it is open)")),
            Err(Some(e)) => return Err(e),
        };
        Self::empty_taken(&taken);
        let opts = FileSystemRemoveOptions::new();
        opts.set_recursive(true);
        let mut left = 40;
        loop {
            match JsFuture::from(d.remove_entry_with_options(name, &opts)).await {
                Ok(_) => return Ok(()),
                Err(e) => match error_name(&e).as_deref() {
                    // NotFoundError: nothing to remove
                    Some("NotFoundError") => return Ok(()),
                    Some("NoModificationAllowedError") if left > 0 && !taken.is_empty() => {
                        sleep_ms(25).await;
                        left -= 1;
                    }
                    _ => return Err(js_err(&e)),
                },
            }
        }
    }

    /// The temporaries in [`WRITING`], newest first: each name, and when it was last written; no time for one that does
    /// not read (another tab writes it now).
    async fn temporaries(&self) -> Result<Vec<(String, Option<f64>)>, String> {
        let mut out = Vec::new();
        for (name, _) in Store::Opfs(self.clone()).entries(WRITING, true).await? {
            let Ok(fh) = Store::file(&self.root, &format!("{WRITING}/{name}"), false).await else {
                continue;
            };
            let file = JsFuture::from(fh.get_file()).await.ok();
            let modified = file.and_then(|f| f.dyn_into::<web_sys::File>().ok());
            out.push((name, modified.map(|f| f.last_modified())));
        }
        out.sort_by(|a, b| b.1.unwrap_or(f64::MAX).total_cmp(&a.1.unwrap_or(f64::MAX)));
        Ok(out)
    }

    /// Temporaries left in [`WRITING`] by a core cut off, older than [`crate::storage::STALE_MS`] (a younger one may be
    /// another tab's, being written or moved): one bound for a file that is there and empty is moved over it, its new
    /// bytes whole (the cut came after the file was emptied and before the move); any other is removed, emptied first
    /// (a write cut before it was whole, or one whose file was never emptied: the old file stands). The newest first, so
    /// of two bound for one empty file the last written goes in its place. [`recovery`] decides.
    async fn clear_stale(&self) {
        let now = js_sys::Date::now();
        for (name, modified) in self.temporaries().await.unwrap_or_default() {
            // a file another tab writes now does not read: left to it
            let Some(modified) = modified else { continue };
            let at = format!("{WRITING}/{name}");
            let size = match bound_to(&name) {
                Some(t) => Store::Opfs(self.clone()).size(&t).await.ok().flatten(),
                None => None,
            };
            match recovery(&name, now - modified, |_| size) {
                Recovery::Leave => {}
                Recovery::Remove => {
                    let _ = self.remove_emptied(&at).await;
                }
                // the empty file takes nothing off the count as it is replaced
                Recovery::Restore(t) => {
                    let _ = self.rename_plain(&at, &t).await;
                }
            }
        }
    }
}

/// A JavaScript error's name (`NotFoundError`).
fn error_name(e: &JsValue) -> Option<String> {
    Reflect::get(e, &JsValue::from_str("name"))
        .ok()
        .and_then(|n| n.as_string())
}

/// Whether the storage says with `e` that what was asked for is not there.
fn not_found(e: &JsValue) -> bool {
    error_name(e).is_some_and(|n| n == "NotFoundError")
}

/// Why `path` did not open, for the error `e`: a file another context has open ([`HELD`]) in the same words whatever
/// the browser says of it.
fn unopened(path: &str, held: bool, e: &JsValue) -> String {
    let raw = js_err(e);
    if held {
        format!("{path}: another tab has it open ({raw})")
    } else {
        format!("{path}: {raw}")
    }
}

/// Waits `ms` (a worker's timer; under Node one that holds nothing open).
async fn sleep_ms(ms: i32) {
    let p = Promise::new(&mut |ok, _| {
        let timer = super::set_timeout(&ok, ms);
        super::unref(&timer);
    });
    let _ = JsFuture::from(p).await;
}

/// Whether the browser still has `file`: it does unless it says that there is none, whatever else it answers.
async fn is_there(file: &FileSystemFileHandle) -> bool {
    match JsFuture::from(file.get_file()).await {
        Ok(_) => true,
        Err(e) => !not_found(&e),
    }
}

/// A timer and its handler, which is hardly ever called: both go when this is dropped (a handler made by
/// `Closure::once_into_js` is freed by its call alone, so each one never called would stay, with what it holds).
struct Timer {
    id: JsValue,
    _rings: wasm_bindgen::closure::Closure<dyn FnMut()>,
}

impl Drop for Timer {
    fn drop(&mut self) {
        super::clear_timeout(&self.id);
    }
}

/// `promise`'s answer, or `None` when it has none within `ms` (the timer is cleared when it answers; under Node it
/// holds nothing open).
async fn answer_within(promise: &Promise, ms: i32) -> Option<Result<JsValue, JsValue>> {
    let late = JsValue::from_str("ngfxe: no answer");
    let mut timer = None;
    let timeout = Promise::new(&mut |ok, _| {
        let late = late.clone();
        let rings = wasm_bindgen::closure::Closure::once(move || {
            let _ = ok.call1(&JsValue::NULL, &late);
        });
        let id = super::set_timeout(rings.as_ref().unchecked_ref(), ms);
        super::unref(&id);
        timer = Some(Timer { id, _rings: rings });
    });
    let r = JsFuture::from(Promise::race(&Array::of2(promise, &timeout))).await;
    drop(timer);
    match r {
        Ok(v) if v == late => None,
        r => Some(r),
    }
}

/// IndexedDB, as a store holds it: the database, whose transactions it runs one after another ([`Turns`]).
///
/// WebKit's lies still for good when a worker ends with a reading and a writing transaction of one connection under way:
/// the writing one is never ended, and whatever the origin asks of the database after it waits, in every tab, until the
/// first tab's process has ended (WebKit bug 324094: `[C]` WebKitGTK 2.52.6; that Safari has it is read in WebKit's
/// sources, whose release branches had no repair in December 2026). A page that goes ends its worker at any moment,
/// so two are never under way here. Little is lost: the files are in one object store, where a writing transaction has
/// the others wait anyway.
#[derive(Clone)]
pub struct Idb {
    db: IdbDatabase,
    on: Rc<Connection>,
}

/// What every copy of an [`Idb`] shares.
struct Connection {
    heard: Heard,
    turns: RefCell<Turns<Waiting>>,
    /// The folders this context marked as its own.
    claims: RefCell<Vec<Rc<Mark>>>,
    /// What it marks them with: its own, so that what it still writes of an earlier claim is not another's.
    context: String,
    /// The browser closed the connection by itself, and has no such database any more: it deleted the site's files.
    deleted: Cell<bool>,
}

impl Connection {
    /// Why no transaction begins, for the browser's error `e`: it says of a database it deleted only that the connection
    /// is closed.
    fn refused(&self, e: &JsValue) -> String {
        if self.deleted.get() {
            "the database could not be found: the browser deleted it".to_owned()
        } else {
            js_err(e)
        }
    }

    /// Has the browser's own closing of `db` looked into ([`Connection::deleted`]): it closes one it deletes, and one
    /// whose files fail it.
    fn watch(self: &Rc<Self>, db: &IdbDatabase, factory: &IdbFactory) {
        let (on, factory) = (Rc::clone(self), factory.clone());
        let closed = wasm_bindgen::closure::Closure::once_into_js(move || {
            wasm_bindgen_futures::spawn_local(async move {
                on.deleted.set(has_none(&factory).await.unwrap_or(false));
            });
        });
        db.set_onclose(Some(closed.unchecked_ref()));
    }
}

/// Whether the browser has no database of the core's now; `None` where it does not say.
async fn has_none(factory: &IdbFactory) -> Option<bool> {
    let ask: Function = Reflect::get(factory, &JsValue::from_str("databases"))
        .ok()?
        .dyn_into()
        .ok()?;
    let all = ask.call0(factory).ok()?.dyn_into::<Promise>().ok()?;
    let all = Array::from(&JsFuture::from(all).await.ok()?);
    let name = |d: JsValue| Reflect::get(&d, &JsValue::from_str("name")).ok()?.as_string();
    Some(!all.iter().any(|d| name(d).as_deref() == Some(IDB_NAME)))
}

/// A folder's mark: which context writes into it.
struct Mark {
    folder: String,
    /// A file outside the folder that is written for what runs in it.
    beside: String,
    /// Another was found there, or none: the folder was given to another context, or removed.
    lost: Cell<bool>,
    /// Told so, once, while the folder is claimed.
    told: Cell<Option<Box<dyn FnOnce()>>>,
}

impl Mark {
    /// Its key.
    fn key(folder: &str) -> JsValue {
        Array::of2(&JsValue::from_str(IDB_MARK), &JsValue::from_str(folder)).into()
    }

    /// Whether a write of `path` is the folder's.
    fn covers(&self, path: &str) -> bool {
        path == self.beside || under(path, &self.folder)
    }

    /// Has the transaction of `files`, a writing one whose first request this makes, look at the mark: where it is no
    /// longer that of the context `on`, all that the transaction writes is undone.
    fn look(self: &Rc<Self>, on: &Rc<Connection>, files: &IdbObjectStore) -> Result<(), String> {
        let asked = files.get(&Mark::key(&self.folder)).map_err(|e| js_err(&e))?;
        let (mark, on, t, answer) = (Rc::clone(self), Rc::clone(on), files.transaction(), asked.clone());
        // for both answers, as in `idb_wait`; a look that fails ends its transaction by itself
        let looked = wasm_bindgen::closure::Closure::once_into_js(move |e: JsValue| {
            if failed(&e) {
                return;
            }
            let there = answer.result().ok().and_then(|v| v.as_string());
            if there.as_ref() != Some(&on.context) {
                mark.lost.set(true);
                let _ = t.abort();
            }
        });
        asked.set_onsuccess(Some(looked.unchecked_ref()));
        asked.set_onerror(Some(looked.unchecked_ref()));
        Ok(())
    }
}

/// A folder marked as this context's own ([`Store::claim`]), until this is dropped.
pub struct Claim {
    on: Rc<Connection>,
    mark: Rc<Mark>,
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.mark.told.take();
        self.on.claims.borrow_mut().retain(|m| !Rc::ptr_eq(m, &self.mark));
    }
}

/// Whether `path` is `folder` or in it.
fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What waits for its turn: its place among the unanswered, and what begins it.
type Waiting = (Asked, Box<dyn FnOnce(Turn)>);

/// A turn at the database ([`Idb`]): the next one's begins as it is dropped.
struct Turn {
    on: Rc<Connection>,
    /// Unanswered from the asking for the turn to its end, so a transaction that never ends is heard of
    /// ([`Silence`]) by what waits behind it.
    _asked: Asked,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let next = self.on.turns.borrow_mut().over();
        if let Some(next) = next {
            Turn::begin(&self.on, next);
        }
    }
}

impl Turn {
    fn begin(on: &Rc<Connection>, (asked, begin): Waiting) {
        begin(Turn {
            on: Rc::clone(on),
            _asked: asked,
        });
    }
}

impl Idb {
    /// Has `begin` called with its turn: now where no transaction is under way, else once those asked before have ended.
    fn ask(&self, begin: impl FnOnce(Turn) + 'static) {
        let now = self
            .on
            .turns
            .borrow_mut()
            .ask((self.on.heard.asked(), Box::new(begin) as Box<dyn FnOnce(Turn)>));
        if let Some(now) = now {
            Turn::begin(&self.on, now);
        }
    }

    /// The next turn.
    async fn turn(&self) -> Result<Turn, String> {
        let got = Rc::new(Cell::new(None));
        let mut begun = None;
        let waits = Promise::new(&mut |ok, _| begun = Some(ok));
        let into = Rc::clone(&got);
        self.ask(move |turn| {
            into.set(Some(turn));
            if let Some(ok) = begun {
                let _ = ok.call0(&JsValue::NULL);
            }
        });
        if let Some(turn) = got.take() {
            return Ok(turn);
        }
        JsFuture::from(waits).await.map_err(|e| js_err(&e))?;
        got.take().ok_or_else(|| "no turn at the database".to_owned())
    }

    /// The mark a write of one of `paths` is held to: that of the folder they are in, where this context marked it.
    fn mark_of(&self, paths: &[&str]) -> Option<Rc<Mark>> {
        let claims = self.on.claims.borrow();
        claims.iter().rev().find(|m| paths.iter().any(|p| m.covers(p))).cloned()
    }

    /// The files in a transaction of their own, which has `turn` until the browser has ended it; `ended` is told then,
    /// with why where it was aborted (as one that fails is). One that writes is held to the mark it was asked with, if
    /// any: in the same transaction, so no other context's mark can come between the look and the write.
    fn begin(
        &self,
        what: Access,
        turn: Turn,
        ended: impl FnOnce(Result<(), String>) + 'static,
    ) -> Result<IdbObjectStore, String> {
        let (mode, mark) = match what {
            Access::Read => (IdbTransactionMode::Readonly, None),
            Access::Write(mark) => (IdbTransactionMode::Readwrite, mark),
        };
        if mark.as_ref().is_some_and(|m| m.lost.get()) {
            return Err(MARKED.to_owned());
        }
        let t = self
            .db
            .transaction_with_str_and_mode(IDB_STORE, mode)
            .map_err(|e| self.on.refused(&e))?;
        let files = t.object_store(IDB_STORE).map_err(|e| js_err(&e))?;
        if let Some(m) = &mark {
            m.look(&self.on, &files)?;
        }
        // one of the two comes, once: a listener of its own for each would leave the other one's behind every time
        let over = wasm_bindgen::closure::Closure::once_into_js(move |e: JsValue| {
            let of = |v: &JsValue, name: &str| Reflect::get(v, &JsValue::from_str(name)).unwrap_or_default();
            let lost = mark.filter(|m| m.lost.get());
            // the phone stops before anything it asked for is answered
            if let Some(told) = lost.as_ref().and_then(|m| m.told.take()) {
                told();
            }
            ended(if lost.is_some() {
                Err(MARKED.to_owned())
            } else if of(&e, "type") == "abort" {
                Err(abort_words(&of(&e, "target")))
            } else {
                Ok(())
            });
            drop(turn);
        });
        t.set_oncomplete(Some(over.unchecked_ref()));
        t.set_onabort(Some(over.unchecked_ref()));
        Ok(files)
    }

    /// The files to be read, in a transaction of their own, begun once those asked before have ended.
    async fn files(&self) -> Result<IdbObjectStore, String> {
        let turn = self.turn().await?;
        self.begin(Access::Read, turn, |_| ())
    }

    /// [`Idb::files`], to write `paths` or what is in them.
    async fn files_of(&self, paths: &[&str]) -> Result<IdbObjectStore, String> {
        let mark = self.mark_of(paths);
        let turn = self.turn().await?;
        self.begin(Access::Write(mark), turn, |_| ())
    }

    /// Puts `files` in `turn`, all of them or none, held to `mark`; `told` hears what became of them, unless this is
    /// refused at once.
    fn put<F: FnOnce(Result<(), String>) + 'static>(
        &self,
        turn: Turn,
        mark: Option<Rc<Mark>>,
        files: &[(String, Uint8Array)],
        told: F,
    ) -> Result<(), String> {
        let hears: Rc<Cell<Option<F>>> = Rc::default();
        let hearer = Rc::clone(&hears);
        let st = self.begin(Access::Write(mark), turn, move |r| {
            if let Some(told) = hearer.take() {
                told(r);
            }
        })?;
        for (path, bytes) in files {
            if let Err(e) = st.put_with_key(bytes, &JsValue::from_str(path)) {
                let _ = st.transaction().abort();
                return Err(js_err(&e));
            }
        }
        hears.set(Some(told));
        Ok(())
    }
}

/// What a transaction is for ([`Idb::begin`]).
enum Access {
    Read,
    /// To write, held to a folder's mark.
    Write(Option<Rc<Mark>>),
}

/// Why the browser aborted the transaction `t`: the error's words, else its name (a quota's `QuotaExceededError` may come with none).
fn abort_words(t: &JsValue) -> String {
    Reflect::get(t, &JsValue::from_str("error"))
        .ok()
        .filter(|e| !e.is_null() && !e.is_undefined())
        .map(|e| {
            let m = js_err(&e);
            if m.trim().is_empty() || m.starts_with("JsValue(") {
                Reflect::get(&e, &JsValue::from_str("name"))
                    .ok()
                    .and_then(|n| n.as_string())
                    .unwrap_or_default()
            } else {
                m
            }
        })
        .filter(|w| !w.trim().is_empty())
        .unwrap_or_else(|| "the browser's storage refused the write".to_owned())
}

/// IndexedDB's requests that wait for an answer: told to [`Store::connect`]'s `silent` as it falls silent
/// ([`Silence`]), and as it answers again.
#[derive(Clone)]
struct Heard(Rc<RefCell<Hearing>>);

/// [`Heard`]'s count.
struct Hearing {
    silence: Silence,
    /// A second is running ([`Heard::next_second`]).
    counts: bool,
    silent: Rc<dyn Fn(bool)>,
}

impl Heard {
    fn new(silent: Rc<dyn Fn(bool)>) -> Heard {
        Heard(Rc::new(RefCell::new(Hearing {
            silence: Silence::default(),
            counts: false,
            silent,
        })))
    }

    /// A request is made: its answer has come once what this gives is dropped.
    fn asked(&self) -> Asked {
        let counted = {
            let mut h = self.0.borrow_mut();
            h.silence.asked();
            core::mem::replace(&mut h.counts, true)
        };
        if !counted {
            self.next_second();
        }
        Asked(self.clone())
    }

    /// Counts the next second of the requests that wait, and the ones after it while any does.
    fn next_second(&self) {
        let heard = self.clone();
        let passed = wasm_bindgen::closure::Closure::once_into_js(move || {
            let (said, waits) = {
                let mut h = heard.0.borrow_mut();
                let said = h.silence.second().then(|| Rc::clone(&h.silent));
                h.counts = h.silence.waits();
                (said, h.counts)
            };
            if waits {
                heard.next_second();
            }
            if let Some(silent) = said {
                silent(true);
            }
        });
        super::unref(&super::set_timeout(&passed.unchecked_into(), 1000));
    }
}

/// A request of IndexedDB under way ([`Heard::asked`]).
struct Asked(Heard);

impl Drop for Asked {
    fn drop(&mut self) {
        let said = {
            let mut h = self.0.0.borrow_mut();
            h.silence.answered().then(|| Rc::clone(&h.silent))
        };
        if let Some(silent) = said {
            silent(false);
        }
    }
}

/// Whether the event `e` says that a request of IndexedDB failed.
fn failed(e: &JsValue) -> bool {
    Reflect::get(e, &JsValue::from_str("type")).is_ok_and(|t| t == "error")
}

/// An IndexedDB request's result.
async fn idb_wait(r: &IdbRequest) -> Result<JsValue, String> {
    let p = Promise::new(&mut |ok, fail| {
        let asked = r.clone();
        // one of the two comes, once: a handler of its own for each would leave the other one's behind every time, and
        // with it the promise and the whole file read
        let answered = wasm_bindgen::closure::Closure::once_into_js(move |e: JsValue| {
            let _ = if failed(&e) {
                fail.call1(&JsValue::NULL, &JsValue::from_str("an IndexedDB request failed"))
            } else {
                ok.call1(&JsValue::NULL, &asked.result().unwrap_or(JsValue::UNDEFINED))
            };
        });
        r.set_onsuccess(Some(answered.unchecked_ref()));
        r.set_onerror(Some(answered.unchecked_ref()));
    });
    JsFuture::from(p).await.map_err(|e| js_err(&e))
}

impl Store {
    /// The origin's storage as `choice` asks: for `auto`, OPFS when its synchronous handles work here (tried on a
    /// scratch file), else IndexedDB, else memory; `idb` forces IndexedDB (a page's `?store=idb`, a test's).
    ///
    /// `silent` is told when IndexedDB falls silent (true: [`Silence`]) and when it answers again (false), from its
    /// opening on; the other storages never call it. A page of an older version can still have left a transaction that
    /// never ends ([`Idb`]).
    ///
    /// # Errors
    /// The requested storage is not available.
    pub async fn connect(choice: StoreChoice, silent: impl Fn(bool) + 'static) -> Result<Store, String> {
        let heard = Heard::new(Rc::new(silent));
        match choice {
            // boxed, here and below, so a caller's frame stays small
            StoreChoice::Opfs => Box::pin(Store::opfs()).await,
            StoreChoice::Idb => Store::idb(heard).await,
            StoreChoice::Memory => Ok(Store::Memory(MemoryStorage::new())),
            StoreChoice::Auto => {
                match Box::pin(Store::opfs()).await {
                    Ok(s) => return Ok(s),
                    Err(e) => web_sys::console::warn_1(&JsValue::from_str(&format!(
                        "ngfxe core: OPFS unavailable ({e}); trying IndexedDB"
                    ))),
                }
                match Store::idb(heard).await {
                    Ok(s) => Ok(s),
                    Err(e) => {
                        web_sys::console::warn_1(&JsValue::from_str(&format!(
                            "ngfxe core: IndexedDB unavailable ({e}); keeping things in memory"
                        )));
                        Ok(Store::Memory(MemoryStorage::new()))
                    }
                }
            }
        }
    }

    /// A value of the global scope by its path (`navigator.storage`), if there is one.
    fn global(path: &[&str]) -> Option<JsValue> {
        let mut v: JsValue = js_sys::global().into();
        for p in path {
            v = Reflect::get(&v, &JsValue::from_str(p)).ok()?;
            if v.is_undefined() || v.is_null() {
                return None;
            }
        }
        Some(v)
    }

    async fn opfs() -> Result<Store, String> {
        let storage = Store::global(&["navigator", "storage"]).ok_or("no navigator.storage here")?;
        let get: Function = Reflect::get(&storage, &JsValue::from_str("getDirectory"))
            .ok()
            .and_then(|f| f.dyn_into().ok())
            .ok_or("no navigator.storage.getDirectory here")?;
        let promise: Promise = get
            .call0(&storage)
            .map_err(|e| js_err(&e))?
            .dyn_into()
            .map_err(|_| "getDirectory gave no promise".to_owned())?;
        let root: FileSystemDirectoryHandle = JsFuture::from(promise)
            .await
            .map_err(|e| js_err(&e))?
            .dyn_into()
            .map_err(|_| "not a directory handle".to_owned())?;
        let opts = FileSystemGetDirectoryOptions::new();
        opts.set_create(true);
        let dir: FileSystemDirectoryHandle = JsFuture::from(root.get_directory_handle_with_options(ROOT, &opts))
            .await
            .map_err(|e| js_err(&e))?
            .dyn_into()
            .map_err(|_| "not a directory handle".to_owned())?;
        // this core's temporaries' prefix: its own, so another tab's core never writes into one of them
        let prefix = format!(
            "{:x}-{:08x}",
            js_sys::Date::now() as u64,
            (js_sys::Math::random() * f64::from(u32::MAX)) as u32
        );
        let mut o = Opfs {
            root: dir,
            owners: Rc::new(RefCell::new(Owners::new())),
            closing: Rc::default(),
            moves: false,
            temps: Rc::new((prefix, Cell::new(0))),
            started: js_sys::Date::now(),
        };
        // a synchronous handle must open here (a worker of a secure context): tried on a scratch file. It is one of
        // this core's temporaries: under a name all cores share, another that starts at this moment removes it between
        // the look-up and the opening, and this one would go on without the phones, in IndexedDB. One left by a page
        // closed here goes at a later start, as any temporary does (`clear_stale`)
        let s = Store::Opfs(o.clone());
        let scratch = o.temp();
        let f = match s.open(&scratch).await {
            Ok(f) => f,
            Err(e) => {
                // the file is made by then, and empty: removed as it is, since no handle opens to empty it through, and
                // beside the start, which goes on in IndexedDB however long the storage takes
                let root = o.root.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    if let Some((folder, name)) = scratch.rsplit_once('/')
                        && let Ok(d) = Store::dir(&root, &[folder], false).await
                    {
                        let _ = JsFuture::from(d.remove_entry(name)).await;
                    }
                });
                return Err(e);
            }
        };
        f.close();
        let _ = s.remove(&scratch).await;
        o.moves = o.can_move().await;
        o.clear_stale().await;
        Ok(Store::Opfs(o))
    }

    async fn idb(heard: Heard) -> Result<Store, String> {
        let factory: IdbFactory = Store::global(&["indexedDB"])
            .ok_or("no IndexedDB here")?
            .dyn_into()
            .map_err(|_| "indexedDB is not an IDBFactory".to_owned())?;
        let req = factory.open_with_u32(IDB_NAME, 1).map_err(|e| js_err(&e))?;
        let req2 = req.clone();
        let on_upgrade = wasm_bindgen::closure::Closure::once_into_js(move || {
            if let Ok(db) = req2.result().and_then(|r| r.dyn_into::<IdbDatabase>()) {
                let _ = db.create_object_store(IDB_STORE);
            }
        });
        req.set_onupgradeneeded(Some(on_upgrade.unchecked_ref()));
        let opens = heard.asked();
        let db: IdbDatabase = idb_wait(&req)
            .await?
            .dyn_into()
            .map_err(|_| "not a database".to_owned())?;
        drop(opens);
        let context = format!(
            "{:x}-{:x}",
            js_sys::Date::now() as u64,
            (js_sys::Math::random() * 1e15) as u64
        );
        let on = Rc::new(Connection {
            heard,
            turns: RefCell::default(),
            claims: RefCell::default(),
            context,
            deleted: Cell::default(),
        });
        on.watch(&db, &factory);
        Ok(Store::Idb(Idb { db, on }))
    }

    /// Which storage, for people.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Store::Opfs(_) => "OPFS (synchronous access handles)",
            Store::Idb(_) => "IndexedDB",
            Store::Memory(m) => m.kind(),
        }
    }

    /// Whether a whole file takes its place at once here and leaves at once ([`Store::remove_whole`]): OPFS where the
    /// engine moves files.
    #[must_use]
    pub const fn moves_files(&self) -> bool {
        matches!(self, Store::Opfs(o) if o.moves)
    }

    /// How many more bytes the browser lets this origin keep, by its own estimate (`navigator.storage.estimate`: its
    /// quota less the use it counts); `None` where the engine says nothing. A storage may be full before that.
    pub async fn room(&self) -> Option<u64> {
        let storage = Store::global(&["navigator", "storage"])?;
        let ask: Function = Reflect::get(&storage, &JsValue::from_str("estimate"))
            .ok()?
            .dyn_into()
            .ok()?;
        let said = JsFuture::from(ask.call0(&storage).ok()?.dyn_into::<Promise>().ok()?)
            .await
            .ok()?;
        let number = |name: &str| Reflect::get(&said, &JsValue::from_str(name)).ok()?.as_f64();
        Some((number("quota")? - number("usage")?).max(0.0) as u64)
    }

    async fn dir(
        root: &FileSystemDirectoryHandle,
        parts: &[&str],
        create: bool,
    ) -> Result<FileSystemDirectoryHandle, String> {
        let mut d = root.clone();
        let opts = FileSystemGetDirectoryOptions::new();
        opts.set_create(create);
        for p in parts {
            d = JsFuture::from(d.get_directory_handle_with_options(p, &opts))
                .await
                .map_err(|e| js_err(&e))?
                .dyn_into()
                .map_err(|_| "not a directory handle".to_owned())?;
        }
        Ok(d)
    }

    /// The folder `ps` under `root`; `None` only where the storage itself says that there is none.
    async fn folder(
        root: &FileSystemDirectoryHandle,
        ps: &[&str],
    ) -> Result<Option<FileSystemDirectoryHandle>, String> {
        let mut d = root.clone();
        for p in ps {
            match JsFuture::from(d.get_directory_handle(p)).await {
                Ok(h) => d = h.dyn_into().map_err(|_| "not a directory handle".to_owned())?,
                Err(e) if not_found(&e) => return Ok(None),
                Err(e) => return Err(js_err(&e)),
            }
        }
        Ok(Some(d))
    }

    async fn file(root: &FileSystemDirectoryHandle, path: &str, create: bool) -> Result<FileSystemFileHandle, String> {
        let ps = parts(path);
        let (name, dirs) = ps.split_last().ok_or("an empty path")?;
        let d = Store::dir(root, dirs, create).await?;
        let opts = FileSystemGetFileOptions::new();
        opts.set_create(create);
        JsFuture::from(d.get_file_handle_with_options(name, &opts))
            .await
            .map_err(|e| js_err(&e))?
            .dyn_into()
            .map_err(|_| "not a file handle".to_owned())
    }

    /// A file's bytes; `None` when it does not exist.
    ///
    /// # Errors
    /// It exists and does not read.
    pub async fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        match self {
            Store::Opfs(o) => {
                // an open file (the running phone's die, the log being written) is read through its handle; one another
                // context holds (a phone another tab runs) is read as it stands, without one
                match o.handle(path, false).await {
                    Ok(Some(f)) => {
                        let r = f.read_all();
                        f.close();
                        r.map(Some)
                    }
                    Ok(None) => Ok(None),
                    Err(_) => Box::pin(self.read_unheld(path)).await,
                }
            }
            Store::Idb(db) => {
                let st = db.files().await?;
                let v = idb_wait(&st.get(&JsValue::from_str(path)).map_err(|e| js_err(&e))?).await?;
                Ok(v.dyn_ref::<Uint8Array>().map(Uint8Array::to_vec))
            }
            Store::Memory(m) => Ok(m.get(path)),
        }
    }

    /// A file's size and its SHA-256, read a part at a time: a file as large as a phone's flash is not held whole for
    /// it, in a memory that never gives back what it once grew by. `None` when it does not exist.
    ///
    /// # Errors
    /// It exists and does not read.
    pub async fn sha256(&self, path: &str) -> Result<Option<(u64, [u8; 32])>, String> {
        let held = match self {
            Store::Opfs(o) => match o.handle(path, false).await {
                Ok(Some(f)) => {
                    let r = f.sha256();
                    f.close();
                    return r.map(Some);
                }
                Ok(None) => return Ok(None),
                Err(_) => self.read_unheld(path).await?,
            },
            Store::Idb(_) | Store::Memory(_) => self.read(path).await?,
        };
        Ok(held.map(|b| (b.len() as u64, ngfxe_digest::sha256(&b))))
    }

    /// A file's first `n` bytes (all of it where it is shorter); `None` when it does not exist. In OPFS a file no
    /// handle of this core holds is read that far through its `File` and no further (a snapshot's head, among a
    /// folder's snapshots of megabytes each); else as [`Store::read`] reads it, then cut.
    ///
    /// # Errors
    /// It exists and does not read.
    pub async fn head(&self, path: &str, n: usize) -> Result<Option<Vec<u8>>, String> {
        if let Store::Opfs(o) = self
            && o.owners.borrow().users(path) == 0
        {
            let Ok(fh) = Store::file(&o.root, path, false).await else {
                return Ok(None);
            };
            let file: web_sys::File = JsFuture::from(fh.get_file())
                .await
                .map_err(|e| js_err(&e))?
                .dyn_into()
                .map_err(|_| "not a file".to_owned())?;
            let part = file.slice_with_f64_and_f64(0.0, n as f64).map_err(|e| js_err(&e))?;
            let buf = JsFuture::from(part.array_buffer()).await.map_err(|e| js_err(&e))?;
            return Ok(Some(Uint8Array::new(&buf).to_vec()));
        }
        Ok(self.read(path).await?.map(|mut b| {
            b.truncate(n);
            b
        }))
    }

    /// Writes `bytes` as the whole of `path` (folders made as needed), all at once.
    ///
    /// # Errors
    /// The storage's.
    pub async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let w = self.begin(path).await?;
        match w.file().write_at(0, bytes) {
            Ok(()) => w.commit().await,
            Err(e) => {
                w.abandon().await;
                Err(e)
            }
        }
    }

    /// Whether it is IndexedDB, whose files change together in one transaction ([`Store::put_together`]).
    #[must_use]
    pub const fn is_idb(&self) -> bool {
        matches!(self, Store::Idb(_))
    }

    /// Writes `files` (each a path and its bytes whole): in IndexedDB all of them or none. Elsewhere one after another.
    ///
    /// # Errors
    /// The storage's.
    pub async fn put_together(&self, files: &[(&str, &[u8])]) -> Result<(), String> {
        let Store::Idb(db) = self else {
            for (path, bytes) in files {
                self.write(path, bytes).await?;
            }
            return Ok(());
        };
        let Some(((path, bytes), rest)) = files.split_first() else {
            return Ok(());
        };
        let f = IdbFile::new(db, path, db.mark_of(&[path]), bytes.to_vec());
        let mut told = None;
        let answered = Promise::new(&mut |ok, fail| told = Some((ok, fail)));
        f.put_later(rest, move |r| {
            if let Some((ok, fail)) = told {
                let _ = match r {
                    Ok(()) => ok.call0(&JsValue::NULL),
                    Err(why) => fail.call1(&JsValue::NULL, &JsValue::from_str(&why)),
                };
            }
        });
        JsFuture::from(answered).await.map(|_| ()).map_err(|e| js_err(&e))
    }

    /// Marks `folder` as this context's own, for as long as what it gives is kept, in place of whichever context's mark
    /// was there: every write into it from then on that was asked for here (and of the file `beside`) is refused once
    /// another context has marked it, whatever that context has read by then, and `lost` is told, once. Where files are
    /// held open (OPFS), and where no other context reaches (memory), there is no mark: the browser keeps two from one
    /// file.
    ///
    /// Two tabs know from each other by a lock who runs a phone; the one it is taken from hears of it only once its
    /// step is over, and a page the system puts to sleep stands still in the middle of one for as long as it likes.
    ///
    /// # Errors
    /// The storage's: there is no mark then, and no write is held to one.
    pub async fn claim(
        &self,
        folder: &str,
        beside: &str,
        lost: impl FnOnce() + 'static,
    ) -> Result<Option<Claim>, String> {
        let Store::Idb(db) = self else {
            return Ok(None);
        };
        let turn = db.turn().await?;
        let mut told = None;
        let answered = Promise::new(&mut |ok, fail| told = Some((ok, fail)));
        let st = db.begin(Access::Write(None), turn, move |r| {
            if let Some((ok, fail)) = told {
                let _ = match r {
                    Ok(()) => ok.call0(&JsValue::NULL),
                    Err(why) => fail.call1(&JsValue::NULL, &JsValue::from_str(&why)),
                };
            }
        })?;
        st.put_with_key(&JsValue::from_str(&db.on.context), &Mark::key(folder))
            .map_err(|e| js_err(&e))?;
        JsFuture::from(answered).await.map_err(|e| js_err(&e))?;
        let mark = Rc::new(Mark {
            folder: folder.to_owned(),
            beside: beside.to_owned(),
            lost: Cell::new(false),
            told: Cell::new(Some(Box::new(lost))),
        });
        db.on.claims.borrow_mut().push(Rc::clone(&mark));
        Ok(Some(Claim {
            on: Rc::clone(&db.on),
            mark,
        }))
    }

    /// Begins a whole file at `path`: written into [`Whole::file`], made the file at `path` all at once by
    /// [`Whole::commit`], or dropped by [`Whole::abandon`], leaving the file as it was. In OPFS a temporary under
    /// [`WRITING`]; where a file cannot be moved here, or `path` is open in this core, the file itself, emptied.
    ///
    /// # Errors
    /// The storage's.
    pub async fn begin(&self, path: &str) -> Result<Whole, String> {
        if let Store::Opfs(o) = self
            && o.moves
            && !parts(path).is_empty()
            && o.owners.borrow().users(path) == 0
        {
            let tmp = o.temp();
            let file = self.open(&tmp).await?;
            return Ok(Whole {
                store: self.clone(),
                path: path.to_owned(),
                tmp: Some(tmp),
                file,
            });
        }
        let file = match self {
            // written whole, so what it held is not read: the read would wait for every write before it, and a phone taken
            // over by another tab meanwhile would still be written to
            Store::Idb(db) => SyncFile::Idb(Rc::new(IdbFile::new(db, path, db.mark_of(&[path]), Vec::new()))),
            _ => self.open(path).await?,
        };
        if let Err(e) = file.truncate(0) {
            file.close();
            return Err(e);
        }
        Ok(Whole {
            store: self.clone(),
            path: path.to_owned(),
            tmp: None,
            file,
        })
    }

    /// Adds `bytes` to the file `path` at `at`, where the eight bytes before them are `after`; what lay there of a write that was
    /// cut short goes.
    ///
    /// # Errors
    /// The storage's, and a file that is not the one they were made for.
    pub async fn add(&self, path: &str, (at, after): (u64, u64), bytes: &[u8]) -> Result<(), String> {
        let f = self
            .open_existing(path)
            .await
            .ok_or_else(|| format!("{path}: not there"))?;
        let before = f.read_at(at.saturating_sub(8), 8).map(|b| b == after.to_le_bytes());
        let r = match before {
            Ok(true) => match f.truncate(at).and_then(|()| f.write_at(at, bytes)) {
                Ok(()) => f.flush_begun().await,
                Err(e) => Err(e),
            },
            Ok(false) => Err(format!("{path}: another file than it was")),
            Err(e) => Err(e),
        };
        self.close_asked(path, &f).await;
        r
    }

    /// Appends `bytes` to `path` (made when missing).
    ///
    /// # Errors
    /// The storage's.
    pub async fn append(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if let Store::Opfs(o) = self
            && o.try_append(path, bytes).await?
        {
            return Ok(());
        }
        let f = self.open(path).await?;
        let r = match f.size().and_then(|n| f.write_at(n, bytes)) {
            Ok(()) => f.flush_begun().await,
            Err(e) => Err(e),
        };
        self.close_asked(path, &f).await;
        r
    }

    /// Closes `f`, the file at `path` a few bytes were added to, the browser asked for it first however short it was open
    /// (`OpfsFile::close`): a running phone's log is added to every second, so a deletion of the site's files meets such
    /// a write sooner or later. Ends once it is closed, or left as it is.
    async fn close_asked(&self, path: &str, f: &SyncFile) {
        match (self, f) {
            (Store::Opfs(o), SyncFile::Opfs(file)) => {
                file.close(0.0);
                let _ = o.closed(path).await;
            }
            _ => f.close(),
        }
    }

    /// An open file, made with its folders when missing: read and written synchronously until [`SyncFile::close`]. In
    /// OPFS a file already open is shared, not opened again.
    ///
    /// # Errors
    /// The storage's (in OPFS, a file another context, a second tab, holds).
    pub async fn open(&self, path: &str) -> Result<SyncFile, String> {
        match self {
            Store::Opfs(o) => o.handle(path, true).await?.ok_or_else(|| format!("{path}: not made")),
            Store::Idb(db) => {
                let mark = db.mark_of(&[path]);
                let data = Box::pin(self.read(path)).await?.unwrap_or_default();
                Ok(SyncFile::Idb(Rc::new(IdbFile::new(db, path, mark, data))))
            }
            Store::Memory(m) => {
                if parts(path).is_empty() {
                    return Err("an empty path".to_owned());
                }
                m.with(path, |_| ());
                Ok(SyncFile::Memory {
                    store: m.clone(),
                    path: normal(path),
                })
            }
        }
    }

    /// [`Store::open`], asking again for up to `ms` from now for a file another context holds (OPFS), not only while
    /// the core is young: a phone's files at start, which a tab that ended releases a moment after.
    ///
    /// # Errors
    /// As [`Store::open`]'s.
    pub async fn open_waiting(&self, path: &str, ms: f64) -> Result<SyncFile, String> {
        match self {
            Store::Opfs(o) => o
                .handle_until(path, true, js_sys::Date::now() + ms)
                .await?
                .ok_or_else(|| format!("{path}: not made")),
            _ => self.open(path).await,
        }
    }

    /// [`Store::open_existing`], asking again for up to `ms` from now for a file another context holds
    /// ([`Store::open_waiting`]).
    pub async fn open_existing_waiting(&self, path: &str, ms: f64) -> Option<SyncFile> {
        match self {
            Store::Opfs(o) => o
                .handle_until(path, false, js_sys::Date::now() + ms)
                .await
                .ok()
                .flatten(),
            _ => self.open_existing(path).await,
        }
    }

    /// A file's bytes as they stand, asking for no handle (OPFS: its `File`): how a core reads a file another context
    /// holds open (a phone another tab runs: its die identified for its card, its record read for its name;
    /// [`Store::read`] where the file's handle is refused). Elsewhere [`Store::read`].
    ///
    /// # Errors
    /// The storage's.
    pub async fn read_unheld(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let Store::Opfs(o) = self else {
            return self.read(path).await;
        };
        let mut tries = 0;
        loop {
            let Ok(fh) = Store::file(&o.root, path, false).await else {
                return Ok(None);
            };
            match Self::bytes_of(&fh).await {
                Ok(b) => return Ok(Some(b)),
                // a `File` the other context wrote to before it was read through is refused (`NotReadableError`): its
                // bytes are asked for again
                Err(_) if tries < UNHELD_TRIES => {
                    tries += 1;
                    sleep_ms(25).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// A file's bytes through its `File` (no handle), a block at a time ([`files::whole`]): a phone's flash or its
    /// memory card may be larger than Safari's engine reads at once.
    async fn bytes_of(fh: &FileSystemFileHandle) -> Result<Vec<u8>, String> {
        let file = Self::file_of(fh).await?;
        files::whole(&file, None).await
    }

    /// The `File` of a handle.
    async fn file_of(fh: &FileSystemFileHandle) -> Result<web_sys::File, String> {
        let file = JsFuture::from(fh.get_file()).await.map_err(|e| js_err(&e))?;
        file.dyn_into().map_err(|_| "not a file".to_owned())
    }

    /// The first `n` bytes of a file, fewer where it is shorter, and its whole length, with no handle asked for and the rest not
    /// read (OPFS); `None` where there is none.
    ///
    /// # Errors
    /// The storage's.
    pub async fn read_head(&self, path: &str, n: usize) -> Result<Option<(Vec<u8>, u64)>, String> {
        let Store::Opfs(o) = self else {
            let all = self.read(path).await?;
            return Ok(all.map(|b| (b.get(..n).unwrap_or(&b).to_vec(), b.len() as u64)));
        };
        let Ok(fh) = Store::file(&o.root, path, false).await else {
            return Ok(None);
        };
        let file = Self::file_of(&fh).await?;
        let head = file.slice_with_f64_and_f64(0.0, n as f64).map_err(|e| js_err(&e))?;
        let buf = JsFuture::from(head.array_buffer()).await.map_err(|e| js_err(&e))?;
        Ok(Some((Uint8Array::new(&buf).to_vec(), file.size() as u64)))
    }

    /// The file at `path` as the browser hands it out, to be read in parts beside other work: no handle is asked for,
    /// so it is in nobody's way, and once the file is written to or gone it no longer reads. `None` outside OPFS, or
    /// where there is none.
    pub async fn as_file(&self, path: &str) -> Option<web_sys::File> {
        let Store::Opfs(o) = self else { return None };
        let fh = Store::file(&o.root, path, false).await.ok()?;
        Self::file_of(&fh).await.ok()
    }

    /// An open file that already exists (in OPFS, shared if open); `None` when it does not, or cannot be opened.
    pub async fn open_existing(&self, path: &str) -> Option<SyncFile> {
        match self {
            Store::Opfs(o) => o.handle(path, false).await.ok().flatten(),
            Store::Idb(db) => {
                let mark = db.mark_of(&[path]);
                let data = Box::pin(self.read(path)).await.ok()??;
                Some(SyncFile::Idb(Rc::new(IdbFile::new(db, path, mark, data))))
            }
            Store::Memory(m) => m.get(path).map(|_| SyncFile::Memory {
                store: m.clone(),
                path: normal(path),
            }),
        }
    }

    /// A folder's entries: each name and whether it is a folder; empty when the folder does not exist, or cannot be
    /// looked up now ([`Storage::list_sure`] tells the two apart).
    ///
    /// # Errors
    /// The storage's.
    pub async fn list(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
        self.entries(dir, false).await
    }

    /// [`Store::list`]; where `sure`, a folder that cannot be looked up is an error.
    async fn entries(&self, dir: &str, sure: bool) -> Result<Vec<(String, bool)>, String> {
        match self {
            Store::Opfs(o) => {
                let d = match Store::folder(&o.root, &parts(dir)).await {
                    Ok(Some(d)) => d,
                    Err(e) if sure => return Err(e),
                    Ok(None) | Err(_) => return Ok(Vec::new()),
                };
                let it = d.values();
                let mut out = Vec::new();
                loop {
                    let r = JsFuture::from(it.next().map_err(|e| js_err(&e))?)
                        .await
                        .map_err(|e| js_err(&e))?;
                    if Reflect::get(&r, &JsValue::from_str("done"))
                        .ok()
                        .and_then(|d| d.as_bool())
                        .unwrap_or(true)
                    {
                        break;
                    }
                    let Ok(v) = Reflect::get(&r, &JsValue::from_str("value")) else {
                        break;
                    };
                    let Ok(h) = v.dyn_into::<FileSystemHandle>() else {
                        continue;
                    };
                    out.push((h.name(), h.kind() == FileSystemHandleKind::Directory));
                }
                out.sort();
                Ok(out)
            }
            Store::Idb(db) => {
                let prefix = if dir.is_empty() {
                    String::new()
                } else {
                    format!("{dir}/")
                };
                let st = db.files().await?;
                let keys = idb_wait(&st.get_all_keys().map_err(|e| js_err(&e))?).await?;
                let mut out: Vec<(String, bool)> = Vec::new();
                for k in Array::from(&keys).iter() {
                    let Some(k) = k.as_string() else { continue };
                    let Some(rest) = k.strip_prefix(&prefix) else { continue };
                    let (name, is_dir) = match rest.split_once('/') {
                        Some((n, _)) => (n.to_owned(), true),
                        None => (rest.to_owned(), false),
                    };
                    if !out.iter().any(|(n, _)| *n == name) {
                        out.push((name, is_dir));
                    }
                }
                out.sort();
                Ok(out)
            }
            Store::Memory(m) => m.list(dir).await,
        }
    }

    /// Whether a file exists.
    pub async fn exists(&self, path: &str) -> bool {
        match self {
            Store::Opfs(o) => {
                let open = o.owners.borrow().users(path) > 0;
                open || Store::file(&o.root, path, false).await.is_ok()
            }
            Store::Idb(_) => self.read(path).await.ok().flatten().is_some(),
            Store::Memory(m) => m.get(path).is_some(),
        }
    }

    /// Whether there is no file at `path`, by the storage's own word: a lookup that failed for another reason says nothing
    /// of it ([`Store::exists`] and [`Store::read`] take it for a file that is not there).
    ///
    /// # Errors
    /// The storage's, where it cannot say.
    pub async fn missing(&self, path: &str) -> Result<bool, String> {
        let Store::Opfs(o) = self else {
            return self.read(path).await.map(|b| b.is_none());
        };
        if o.owners.borrow().users(path) > 0 {
            return Ok(false);
        }
        let ps = parts(path);
        let (name, dirs) = ps.split_last().ok_or("an empty path")?;
        let Some(d) = Store::folder(&o.root, dirs).await? else {
            return Ok(true);
        };
        match JsFuture::from(d.get_file_handle(name)).await {
            Ok(_) => Ok(false),
            Err(e) if not_found(&e) => Ok(true),
            Err(e) => Err(js_err(&e)),
        }
    }

    /// The whole-file writes a core cut off, finished or removed (`Opfs::clear_stale`, as a core starts): before the
    /// temporaries are counted as leftovers. Nothing outside OPFS.
    pub async fn recover(&self) {
        if let Store::Opfs(o) = self {
            o.clear_stale().await;
        }
    }

    /// A whole write of the file at `path` that was cut off after that file was emptied, finished now: the file is what
    /// was written, not empty. For one who holds the file's folder: however young the temporary is, no other tab writes
    /// it. Nothing to do for a file that has bytes, for one nothing was written for, and outside OPFS, whose writes are
    /// whole. `wait`: how long the file is waited for where another context has it open, ms.
    ///
    /// # Errors
    /// The storage's: the file is still empty, and what was written for it still there.
    pub async fn finish(&self, path: &str, wait: f64) -> Result<(), String> {
        let Store::Opfs(o) = self else { return Ok(()) };
        // whether it is empty: a size that can't be read now says nothing, and whoever opens the file hears of it
        if !matches!(self.size(path).await, Ok(Some(0))) {
            return Ok(());
        }
        let temps = o.temporaries().await?;
        let temps: Vec<_> = temps.into_iter().map(|(n, at)| (n, at.unwrap_or(f64::MAX))).collect();
        let Some(name) = last_bound(&temps, path) else {
            return Ok(());
        };
        if let Some(f) = self.open_existing_waiting(path, wait).await {
            f.close();
            let _ = o.closed(path).await;
        }
        match o.rename_plain(&format!("{WRITING}/{name}"), path).await {
            // moved meanwhile, by a core that starts
            Err(_) if !matches!(self.size(path).await, Ok(Some(0))) => Ok(()),
            moved => moved,
        }
    }

    /// Ends once every file closed so far has let its lock go ([`SyncFile::close`]), so another context may open it.
    pub async fn closed(&self) {
        if let Store::Opfs(o) = self {
            let _ = o.closed("").await;
        }
    }

    /// Removes a file, or a folder and everything in it; a missing one is no error.
    ///
    /// # Errors
    /// The storage's.
    pub async fn remove(&self, path: &str) -> Result<(), String> {
        match self {
            Store::Opfs(o) => {
                // the browser refuses to remove a file with a handle open (the running phone's): said plainly
                let open = o.owners.borrow().in_use(path);
                if open {
                    return Err(format!("{path}: in use (a file of it is open)"));
                }
                // its files emptied first (`Opfs::empty_taken`); boxed, so a caller's frame stays small
                Box::pin(o.remove_emptied(path)).await
            }
            Store::Idb(db) => {
                let prefix = format!("{path}/");
                let st = db.files_of(&[path]).await?;
                let keys = idb_wait(&st.get_all_keys().map_err(|e| js_err(&e))?).await?;
                for k in Array::from(&keys).iter() {
                    // a folder's mark goes with it
                    let marks = || {
                        let k = k.dyn_ref::<Array>()?;
                        (k.get(0) == IDB_MARK).then(|| k.get(1).as_string())?
                    };
                    if k.as_string()
                        .or_else(marks)
                        .is_some_and(|s| s == path || s.starts_with(&prefix))
                    {
                        let _ = st.delete(&k);
                    }
                }
                Ok(())
            }
            Store::Memory(m) => m.remove(path).await,
        }
    }

    /// Removes the file `path` at once: a page closed meanwhile leaves it whole or not there, never the empty file
    /// [`Store::remove`] may leave for a moment. In OPFS where files move ([`Store::moves_files`]) it goes to the
    /// temporaries first, which a later start removes if this one is cut off.
    ///
    /// # Errors
    /// The storage's: the file is then as it was, or a temporary.
    pub async fn remove_whole(&self, path: &str) -> Result<(), String> {
        let Store::Opfs(o) = self else {
            return self.remove(path).await;
        };
        if !o.moves {
            return self.remove(path).await;
        }
        let tmp = o.temp();
        o.rename_plain(path, &tmp).await?;
        Box::pin(o.remove_emptied(&tmp)).await
    }

    /// Moves the file `from` to `to`, over a file there (its folders made), at once where this storage can: in OPFS the
    /// file itself is moved, as a whole write's temporary is (`Opfs::move_into`: where this engine moves files and
    /// neither is open in this core); in IndexedDB its record is put under `to` and removed from `from` in one
    /// transaction; else read, written whole and removed.
    ///
    /// # Errors
    /// No file `from`, or the storage's.
    pub async fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        match self {
            Store::Opfs(o) if o.moves && o.owners.borrow().users(from) == 0 => {
                if Store::file(&o.root, from, false).await.is_err() {
                    return Err(format!("{from}: no such file"));
                }
                Box::pin(o.move_into(from, to)).await
            }
            Store::Idb(db) => {
                let st = db.files_of(&[from, to]).await?;
                let key = JsValue::from_str(from);
                let v = idb_wait(&st.get(&key).map_err(|e| js_err(&e))?).await?;
                if v.is_undefined() || v.is_null() {
                    return Err(format!("{from}: no such file"));
                }
                st.put_with_key(&v, &JsValue::from_str(to)).map_err(|e| js_err(&e))?;
                idb_wait(&st.delete(&key).map_err(|e| js_err(&e))?).await.map(|_| ())
            }
            Store::Memory(m) => m.rename(from, to).await,
            Store::Opfs(_) => {
                let bytes = self.read(from).await?.ok_or_else(|| format!("{from}: no such file"))?;
                self.write(to, &bytes).await?;
                self.remove(from).await
            }
        }
    }

    /// A file's size in bytes, `None` where there is none: in OPFS its `File`'s (or an open file's, through this core's
    /// handle), never its bytes read; in IndexedDB its record's.
    ///
    /// # Errors
    /// The storage's.
    pub async fn size(&self, path: &str) -> Result<Option<u64>, String> {
        match self {
            Store::Opfs(o) => {
                if o.owners.borrow().users(path) > 0
                    && let Ok(Some(f)) = o.handle(path, false).await
                {
                    let n = f.size();
                    f.close();
                    return n.map(Some);
                }
                let Ok(fh) = Store::file(&o.root, path, false).await else {
                    return Ok(None);
                };
                let file: web_sys::File = JsFuture::from(fh.get_file())
                    .await
                    .map_err(|e| js_err(&e))?
                    .dyn_into()
                    .map_err(|_| "not a file".to_owned())?;
                Ok(Some(file.size() as u64))
            }
            Store::Idb(_) => Ok(self.read(path).await?.map(|b| b.len() as u64)),
            Store::Memory(m) => m.size(path).await,
        }
    }
}

/// The store as the trait sees it: its own methods (moving a file and a file's size among them), and the trait's `walk`
/// (every file under a folder), which the web core's `library` and `phones` call through it.
impl Storage for Store {
    fn kind(&self) -> &'static str {
        Store::kind(self)
    }

    async fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        Store::read(self, path).await
    }

    async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        Store::write(self, path, bytes).await
    }

    async fn append(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        Store::append(self, path, bytes).await
    }

    async fn list(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
        Store::list(self, dir).await
    }

    async fn list_sure(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
        self.entries(dir, true).await
    }

    async fn remove(&self, path: &str) -> Result<(), String> {
        Store::remove(self, path).await
    }

    async fn exists(&self, path: &str) -> bool {
        Store::exists(self, path).await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        Store::rename(self, from, to).await
    }

    async fn size(&self, path: &str) -> Result<Option<u64>, String> {
        Store::size(self, path).await
    }
}

/// A whole file being written ([`Store::begin`]).
pub struct Whole {
    store: Store,
    /// The file it becomes.
    path: String,
    /// The temporary it is written in; `None`: the file itself, in place.
    tmp: Option<String>,
    file: SyncFile,
}

impl Whole {
    /// Where its bytes go (empty at first).
    #[must_use]
    pub const fn file(&self) -> &SyncFile {
        &self.file
    }

    /// Makes what was written the file at its path, all at once (the temporary flushed, closed and moved over it).
    ///
    /// # Errors
    /// The storage's; the file then stays as it was (the temporary removed), except where the storage refused every
    /// step, the old bytes back included (always so above [`KEEP_MAX`]): lost, its new bytes kept for the next start
    /// (`Opfs::move_into`).
    pub async fn commit(self) -> Result<(), String> {
        let flushed = self.file.flush_begun().await;
        self.file.close();
        let Some(tmp) = self.tmp.as_deref() else {
            return flushed;
        };
        let moved = match (&self.store, flushed) {
            (Store::Opfs(o), Ok(())) => Box::pin(o.move_into(tmp, &self.path)).await,
            (_, Err(e)) => Err(e),
            (_, Ok(())) => Err("a temporary outside OPFS".to_owned()),
        };
        if moved.is_err() {
            let _ = self.store.remove(tmp).await;
        }
        moved
    }

    /// Lets it go: the file is as it was (written in place: as far as it was written).
    pub async fn abandon(self) {
        self.file.close();
        if let Some(tmp) = &self.tmp {
            let _ = self.store.remove(tmp).await;
        }
    }
}

/// A file of IndexedDB held in memory while open.
pub struct IdbFile {
    db: Idb,
    path: String,
    data: RefCell<Vec<u8>>,
    /// What became of the puts the browser has answered, in order, until asked ([`SyncFile::answered`]).
    answers: Rc<RefCell<VecDeque<Result<(), String>>>>,
    /// Its puts that wait for their turn are not begun any more ([`SyncFile::keep_off`]).
    off: Rc<Cell<bool>>,
    /// The mark its folder had here as it was opened, before it was read: what is written through it is held to that
    /// one.
    mark: Option<Rc<Mark>>,
}

impl IdbFile {
    fn new(db: &Idb, path: &str, mark: Option<Rc<Mark>>, data: Vec<u8>) -> IdbFile {
        IdbFile {
            db: db.clone(),
            path: path.to_owned(),
            data: RefCell::new(data),
            answers: Rc::default(),
            off: Rc::default(),
            mark,
        }
    }

    /// Its record as it is now, to be put.
    fn record(&self) -> (String, Uint8Array) {
        (self.path.clone(), Uint8Array::from(self.data.borrow().as_slice()))
    }

    /// Puts its record as it is now with `also` in one transaction, once its turn comes; `told` hears what became of it.
    fn put_later(&self, also: &[(&str, &[u8])], told: impl FnOnce(Result<(), String>) + 'static) {
        let mut files = vec![self.record()];
        files.extend(also.iter().map(|(p, b)| ((*p).to_owned(), Uint8Array::from(*b))));
        let (db, off, mark) = (self.db.clone(), Rc::clone(&self.off), self.mark.clone());
        self.db.ask(move |turn| {
            if off.get() {
                return;
            }
            let told = Rc::new(Cell::new(Some(told)));
            let hears = Rc::clone(&told);
            let tell = move |r| {
                if let Some(told) = hears.take() {
                    told(r);
                }
            };
            if let Err(why) = db.put(turn, mark, &files, tell)
                && let Some(told) = told.take()
            {
                told(Err(why));
            }
        });
    }
}

/// An open file. A clone is the same open file: closing either closes it.
#[derive(Clone)]
pub enum SyncFile {
    /// OPFS's synchronous access handle, shared with every user of the file.
    Opfs(Rc<OpfsFile>),
    /// IndexedDB's record, mirrored.
    Idb(Rc<IdbFile>),
    /// A file in memory.
    Memory {
        /// The tree it is in.
        store: MemoryStorage,
        /// Its path.
        path: String,
    },
}

impl SyncFile {
    /// Its size.
    ///
    /// # Errors
    /// The storage's.
    pub fn size(&self) -> Result<u64, String> {
        match self {
            SyncFile::Opfs(f) => f.handle.get_size().map(|n| n as u64).map_err(|e| js_err(&e)),
            SyncFile::Idb(f) => Ok(f.data.borrow().len() as u64),
            SyncFile::Memory { store, path } => Ok(store.with(path, |d| d.len() as u64)),
        }
    }

    /// Writes `bytes` at `at`.
    ///
    /// # Errors
    /// The storage's.
    pub fn write_at(&self, at: u64, bytes: &[u8]) -> Result<(), String> {
        match self {
            SyncFile::Opfs(f) => {
                let o = FileSystemReadWriteOptions::new();
                o.set_at(at as f64);
                let n = f
                    .handle
                    .write_with_u8_array_and_options(bytes, &o)
                    .map_err(|e| js_err(&e))?;
                if n as usize == bytes.len() {
                    Ok(())
                } else {
                    Err(format!("wrote {n} of {} bytes (the origin's quota?)", bytes.len()))
                }
            }
            SyncFile::Idb(f) => {
                let mut d = f.data.borrow_mut();
                let at = usize::try_from(at).map_err(|_| "past the address space".to_owned())?;
                if d.len() < at + bytes.len() {
                    d.resize(at + bytes.len(), 0);
                }
                d[at..at + bytes.len()].copy_from_slice(bytes);
                Ok(())
            }
            SyncFile::Memory { store, path } => {
                let at = usize::try_from(at).map_err(|_| "past the address space".to_owned())?;
                store.with(path, |d| {
                    if d.len() < at + bytes.len() {
                        d.resize(at + bytes.len(), 0);
                    }
                    d[at..at + bytes.len()].copy_from_slice(bytes);
                });
                Ok(())
            }
        }
    }

    /// Cuts or extends it to `n` bytes.
    ///
    /// # Errors
    /// The storage's.
    pub fn truncate(&self, n: u64) -> Result<(), String> {
        match self {
            SyncFile::Opfs(f) => f.handle.truncate_with_f64(n as f64).map_err(|e| js_err(&e)),
            SyncFile::Idb(f) => {
                f.data
                    .borrow_mut()
                    .resize(usize::try_from(n).map_err(|_| "past the address space".to_owned())?, 0);
                Ok(())
            }
            SyncFile::Memory { store, path } => {
                let n = usize::try_from(n).map_err(|_| "past the address space".to_owned())?;
                store.with(path, |d| d.resize(n, 0));
                Ok(())
            }
        }
    }

    /// Makes what was written durable (OPFS: `flush`; IndexedDB: the whole record put, in the background).
    ///
    /// # Errors
    /// The storage's.
    pub fn flush(&self) -> Result<(), String> {
        match self {
            SyncFile::Opfs(f) => f.handle.flush().map_err(|e| js_err(&e)),
            SyncFile::Idb(f) => {
                f.put_later(&[], |_| ());
                Ok(())
            }
            SyncFile::Memory { .. } => Ok(()),
        }
    }

    /// [`SyncFile::flush`], begun by the time this returns: in IndexedDB the put has had its turn, so what another tab asks
    /// for from then on finds it.
    ///
    /// # Errors
    /// The storage's.
    pub async fn flush_begun(&self) -> Result<(), String> {
        let SyncFile::Idb(f) = self else {
            return self.flush();
        };
        let turn = f.db.turn().await?;
        f.db.put(turn, f.mark.clone(), &[f.record()], |_| ())
    }

    /// The file is another tab's from now on: what this one gave IndexedDB and has had no turn yet is not written.
    pub fn keep_off(&self) {
        if let SyncFile::Idb(f) = self {
            f.off.set(true);
        }
    }

    /// Its `n` bytes from `at` on, fewer where it ends before.
    ///
    /// # Errors
    /// The storage's.
    pub fn read_at(&self, at: u64, n: usize) -> Result<Vec<u8>, String> {
        let part = |all: &[u8]| {
            let rest = usize::try_from(at)
                .ok()
                .and_then(|at| all.get(at..))
                .unwrap_or_default();
            rest.get(..n).unwrap_or(rest).to_vec()
        };
        match self {
            SyncFile::Opfs(f) => {
                let mut b = vec![0u8; n];
                let o = FileSystemReadWriteOptions::new();
                o.set_at(at as f64);
                let got = f.handle.read_with_u8_array_and_options(&mut b, &o);
                b.truncate(got.map_err(|e| js_err(&e))? as usize);
                Ok(b)
            }
            SyncFile::Idb(f) => Ok(part(&f.data.borrow())),
            SyncFile::Memory { store, path } => Ok(part(&store.get(path).unwrap_or_default())),
        }
    }

    /// The whole file.
    ///
    /// # Errors
    /// The storage's.
    pub fn read_all(&self) -> Result<Vec<u8>, String> {
        match self {
            SyncFile::Opfs(f) => {
                let h = &f.handle;
                let n = usize::try_from(h.get_size().map_err(|e| js_err(&e))? as u64).unwrap_or(0);
                let mut b = vec![0u8; n];
                let o = FileSystemReadWriteOptions::new();
                o.set_at(0.0);
                let got = h.read_with_u8_array_and_options(&mut b, &o).map_err(|e| js_err(&e))? as usize;
                b.truncate(got);
                Ok(b)
            }
            SyncFile::Idb(f) => Ok(f.data.borrow().clone()),
            SyncFile::Memory { store, path } => Ok(store.get(path).unwrap_or_default()),
        }
    }

    /// Its size and its SHA-256, read a part at a time.
    ///
    /// # Errors
    /// The storage's.
    fn sha256(&self) -> Result<(u64, [u8; 32]), String> {
        let (mut sum, mut at) = (ngfxe_digest::Sha256::new(), 0u64);
        loop {
            let part = self.read_at(at, HASHED)?;
            if part.is_empty() {
                return Ok((at, sum.finalize()));
            }
            sum.update(&part);
            at = at.saturating_add(part.len() as u64);
        }
    }

    /// Whether it is a record of IndexedDB (put whole: its puts all at once already, no journal needed).
    #[must_use]
    pub fn is_idb(&self) -> bool {
        matches!(self, SyncFile::Idb(_))
    }

    /// IndexedDB: puts the file whole with `also` (each a path and its bytes) in one transaction, all or none (the
    /// running phone's die, its SIM card and its clock). The put is answered later ([`SyncFile::answered`]). Elsewhere the
    /// caller writes each of `also`, and the file is flushed alone.
    ///
    /// # Errors
    /// The storage's, for one it does not begin.
    pub fn put_with(&self, also: &[(&str, &[u8])]) -> Result<(), String> {
        let SyncFile::Idb(f) = self else {
            return self.flush();
        };
        let answers = Rc::clone(&f.answers);
        f.put_later(also, move |r| answers.borrow_mut().push_back(r));
        Ok(())
    }

    /// What became of the oldest put ([`SyncFile::put_with`]) the browser has answered since this was last asked.
    #[must_use]
    pub fn answered(&self) -> Option<Result<(), String>> {
        match self {
            SyncFile::Idb(f) => f.answers.borrow_mut().pop_front(),
            SyncFile::Opfs(_) | SyncFile::Memory { .. } => None,
        }
    }

    /// Closes it: in OPFS this user's share of the file's handle given back, the handle closed (its lock released) when
    /// it was the last, at once or in a moment ([`Store::closed`]). Dropping it does the same.
    pub fn close(&self) {
        if let SyncFile::Opfs(f) = self {
            f.close(LOOK_FROM_MS);
        }
    }

    /// Closes it as [`Self::close`] does, at once: a file opened only to be emptied, then moved over or removed in the
    /// same turn.
    fn close_now(&self) {
        if let SyncFile::Opfs(f) = self {
            f.close(f64::INFINITY);
        }
    }
}

impl crate::journal::JournalFile for SyncFile {
    fn size(&self) -> Result<u64, String> {
        SyncFile::size(self)
    }

    fn read_all(&self) -> Result<Vec<u8>, String> {
        SyncFile::read_all(self)
    }

    fn read_at(&self, at: u64, n: usize) -> Result<Vec<u8>, String> {
        SyncFile::read_at(self, at, n)
    }

    fn write_at(&self, at: u64, bytes: &[u8]) -> Result<(), String> {
        SyncFile::write_at(self, at, bytes)
    }

    fn truncate(&self, n: u64) -> Result<(), String> {
        SyncFile::truncate(self, n)
    }

    fn flush(&self) -> Result<(), String> {
        SyncFile::flush(self)
    }
}

/// A share of an OPFS file's one access handle (`Opfs::handle`).
pub struct OpfsFile {
    handle: FileSystemSyncAccessHandle,
    /// The file it is of, and when its handle was asked for, by whoever shares it (`Date.now()`).
    file: FileSystemFileHandle,
    since: f64,
    share: Share,
    owners: Rc<RefCell<Owners<Opening>>>,
    closing: Closing,
    closed: Cell<bool>,
}

impl OpfsFile {
    /// The share given back, once; the handle closed when it was the last, one open for `look_from` milliseconds or
    /// longer only once the browser has said the file is there.
    ///
    /// A browser can delete a site's files while they are open: on a full disk, or as a person clears the site's data.
    /// Every call of such a file's handle returns but `close()`, from which Chrome never comes back, so the worker and
    /// the phone in it stand still for good (`[C]` Chrome 159; its `CleanupAccessHandleCapacityAllocationImpl` gives no
    /// answer for a file it doesn't find). So a file that was open for a while is asked for first and closed in the turn
    /// the browser answers, unless the answer is that there is none: that one is left as it is, and its handle goes with
    /// the worker. Nothing here opens the path again before that ([`Opfs::closed`]), and what was written is in the file
    /// already, whatever the answer. Left open to chance: a file deleted between the answer and the close (about 1 ms),
    /// and one deleted within `look_from` of its opening, which is closed unasked; what a running phone adds to its files
    /// again and again is asked for each time (`Store::close_asked`).
    fn close(&self, look_from: f64) {
        if self.closed.replace(true) {
            return;
        }
        // never borrowed across this (a drop inside the owners' own calls would find it borrowed: the share is then
        // kept, and the handle stays open for the others)
        let last = self.owners.try_borrow_mut().is_ok_and(|mut o| o.release(&self.share));
        if !last {
            return;
        }
        if js_sys::Date::now() - self.since < look_from {
            self.handle.close();
            return;
        }
        let (handle, file) = (self.handle.clone(), self.file.clone());
        let (closing, share) = (Rc::clone(&self.closing), self.share.clone());
        let done = wasm_bindgen_futures::future_to_promise(async move {
            if is_there(&file).await {
                handle.close();
            }
            closing.borrow_mut().retain(|(s, _)| *s != share);
            Ok(JsValue::UNDEFINED)
        });
        self.closing.borrow_mut().push((self.share.clone(), done));
    }
}

impl Drop for OpfsFile {
    fn drop(&mut self) {
        self.close(LOOK_FROM_MS);
    }
}
