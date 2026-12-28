// SPDX-License-Identifier: MPL-2.0

//! The storage the web core keeps its phones in (`docs/architecture/apps.md#the-apps-crates`): one tree of files named
//! by relative `/`-separated paths (the origin's storage: OPFS through its synchronous handles, else IndexedDB, else
//! memory: `web::store`), laid out by [`ngfxe_app_model::store::layout`] and reached through one trait, [`Storage`].
//! (The desktop keeps the same layout in a folder through `std::fs`, `native::folders`, with no `Storage`.)
//!
//! The trait is asynchronous because the browser's storage is: opening a folder or a file in OPFS or IndexedDB answers
//! later. A storage that answers at once (memory) returns ready futures. [`MemoryStorage`] is the storage of a core
//! with no other (Node, the tests) and the reference the others are held to. [`Owners`] tracks the browser storage's
//! open files, one handle per file. Nothing here needs the browser: it is built and tested everywhere.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

/// How many seconds a storage answers nothing, while it is asked, before it counts as silent ([`Silence`]).
pub const SILENT_S: u32 = 15;

/// Whether a storage that answers later (IndexedDB) has fallen silent: requests wait, and none was answered for
/// [`SILENT_S`] seconds. The seconds are counted one by one, as the core's own timer brings them, so the time a page
/// was put away or a computer slept isn't counted; and any answer starts the count anew, so a slow storage that
/// answers one request after another never counts as silent.
#[derive(Debug, Default)]
pub struct Silence {
    /// Requests without an answer yet.
    waiting: u32,
    /// Seconds since the last answer, or since the first of these requests.
    seconds: u32,
    /// Said to be silent ([`Silence::second`]), and not answering since.
    said: bool,
}

impl Silence {
    /// A request is made.
    pub fn asked(&mut self) {
        if self.waiting == 0 {
            self.seconds = 0;
        }
        self.waiting += 1;
    }

    /// A request is answered. True where the storage was said to be silent: it no longer is.
    pub fn answered(&mut self) -> bool {
        self.waiting = self.waiting.saturating_sub(1);
        self.seconds = 0;
        core::mem::take(&mut self.said)
    }

    /// A second passes (the first after a request may be a part of one). True as the storage falls silent, once.
    pub fn second(&mut self) -> bool {
        if self.waiting == 0 || self.said {
            return false;
        }
        self.seconds += 1;
        self.said = self.seconds > SILENT_S;
        self.said
    }

    /// Whether a request waits.
    #[must_use]
    pub const fn waits(&self) -> bool {
        self.waiting > 0
    }
}

/// One after another: what is asked for begins at once where nothing is under way, else in the order it was asked in, each
/// once the one before is over ([`Turns::over`]).
#[derive(Debug)]
pub struct Turns<T> {
    /// One is under way.
    busy: bool,
    waiting: VecDeque<T>,
}

impl<T> Default for Turns<T> {
    fn default() -> Self {
        Self {
            busy: false,
            waiting: VecDeque::new(),
        }
    }
}

impl<T> Turns<T> {
    /// `what` is asked for: given back where it begins now.
    pub fn ask(&mut self, what: T) -> Option<T> {
        if self.busy {
            self.waiting.push_back(what);
            return None;
        }
        self.busy = true;
        Some(what)
    }

    /// The one under way is over: the next, which begins now.
    pub fn over(&mut self) -> Option<T> {
        let next = self.waiting.pop_front();
        self.busy = next.is_some();
        next
    }
}

/// A tree of files under one root, named by relative `/` paths. No path starts with `/`; a folder exists while a file
/// is under it.
#[allow(
    async_fn_in_trait,
    reason = "the web's storage is neither Send nor Sync: no bound to promise"
)]
pub trait Storage {
    /// What it is, for people (`OPFS (synchronous access handles)`, `IndexedDB`, `memory`).
    fn kind(&self) -> &'static str;

    /// A file's bytes; `None` when there is none.
    ///
    /// # Errors
    /// It exists and does not read.
    async fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String>;

    /// Writes `bytes` as the whole of `path`, its folders made as needed, all at once where the storage can (the
    /// browser's OPFS: a temporary moved over the file), so a core stopped part-way leaves the file as it was, never
    /// truncated.
    ///
    /// # Errors
    /// The storage's.
    async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String>;

    /// Appends `bytes` to `path` (made when missing).
    ///
    /// # Errors
    /// The storage's.
    async fn append(&self, path: &str, bytes: &[u8]) -> Result<(), String>;

    /// A folder's entries, each name and whether it is a folder, sorted; empty when the folder does not exist.
    ///
    /// # Errors
    /// The storage's.
    async fn list(&self, dir: &str) -> Result<Vec<(String, bool)>, String>;

    /// Removes a file, or a folder and everything in it; a missing one is no error.
    ///
    /// # Errors
    /// The storage's.
    async fn remove(&self, path: &str) -> Result<(), String>;

    /// Whether a file exists.
    async fn exists(&self, path: &str) -> bool;

    /// Moves the file `from` to `to`, over a file there (its folders made): at once where the storage can (memory, the
    /// browser's OPFS and IndexedDB), else read, written and removed; `to` is whole either way, never truncated.
    ///
    /// # Errors
    /// No file `from`, or the storage's.
    async fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        let bytes = self.read(from).await?.ok_or_else(|| format!("{from}: no such file"))?;
        self.write(to, &bytes).await?;
        self.remove(from).await
    }

    /// A file's size in bytes, `None` where there is none: from what the storage knows without reading it where it can
    /// (memory, the browser's OPFS), else from its bytes.
    ///
    /// # Errors
    /// The storage's.
    async fn size(&self, path: &str) -> Result<Option<u64>, String> {
        Ok(self.read(path).await?.map(|b| b.len() as u64))
    }

    /// [`Storage::list`], where a folder that cannot be looked up is an error and none that is not there.
    ///
    /// # Errors
    /// The storage's.
    async fn list_sure(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
        self.list(dir).await
    }

    /// Every file under `dir`, as paths below it (`media/upp.nor`), sorted: all of them, or an error.
    ///
    /// # Errors
    /// The storage's.
    async fn walk(&self, dir: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        let mut todo = vec![String::new()];
        while let Some(rel) = todo.pop() {
            let here = if rel.is_empty() {
                dir.to_owned()
            } else {
                format!("{dir}/{rel}")
            };
            for (name, is_dir) in self.list_sure(&here).await? {
                let p = if rel.is_empty() { name } else { format!("{rel}/{name}") };
                if is_dir {
                    todo.push(p);
                } else {
                    out.push(p);
                }
            }
        }
        out.sort();
        Ok(out)
    }
}

/// A path's parts, empty ones (a doubled or an outer `/`) left out.
#[must_use]
pub fn parts(path: &str) -> Vec<&str> {
    path.split('/').filter(|p| !p.is_empty()).collect()
}

/// A path as the tree keys it: its parts joined by `/`.
#[must_use]
pub fn normal(path: &str) -> String {
    parts(path).join("/")
}

/// How old a temporary of a whole-file write must be before a starting core finishes or removes it, milliseconds: one
/// that old was cut off (a younger one may be another tab's, being written or moved).
pub const STALE_MS: f64 = 60_000.0;

/// What separates a temporary's own name from the path it replaces ([`bound_name`]).
const BOUND: char = '~';

/// The name a whole temporary takes once it is written and flushed, just before the file it replaces is emptied and it
/// is moved over it (the browser's store, `web::store`): its own name, then the path it is for, so a start after a cut
/// between those two steps can finish the move ([`recovery`]). `/` and `~` in the path are written `%2F` and `%7E`
/// (and `%` itself `%25`): a file's name holds no `/`.
#[must_use]
pub fn bound_name(own: &str, path: &str) -> String {
    let path = path.replace('%', "%25").replace('/', "%2F").replace(BOUND, "%7E");
    format!("{own}{BOUND}{path}")
}

/// The path a temporary's name says it is bound for ([`bound_name`]); `None` for a temporary still being written.
#[must_use]
pub fn bound_to(name: &str) -> Option<String> {
    let (_, path) = name.split_once(BOUND)?;
    Some(path.replace("%2F", "/").replace("%7E", "~").replace("%25", "%"))
}

/// Of the temporaries `temps`, each with when it was last written, the newest bound for the file at `path`: that of the
/// write that left the file empty. An older one was cut off before the file was emptied.
#[must_use]
pub fn last_bound<'a>(temps: &'a [(String, f64)], path: &str) -> Option<&'a str> {
    let path = normal(path);
    temps
        .iter()
        .filter(|(name, _)| bound_to(name).is_some_and(|p| normal(&p) == path))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(name, _)| name.as_str())
}

/// What a starting core does with a temporary of a whole-file write ([`recovery`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// Nothing: it may be another tab's, being written or moved now.
    Leave,
    /// Moved over the file at this path: it was cut off after the file was emptied and before the move (the file is
    /// empty, the temporary whole).
    Restore(String),
    /// Removed: a write cut off before it was whole, or one whose file was never emptied (the old file stands).
    Remove,
}

/// What to do with the temporary `name`, `age_ms` old: one bound for a file that is there and empty is moved over it
/// (the file's new bytes, whole); any other old enough goes. `size_of`: the size of the file at a path, `None` where
/// there is none.
#[must_use]
pub fn recovery(name: &str, age_ms: f64, size_of: impl FnOnce(&str) -> Option<u64>) -> Recovery {
    if age_ms <= STALE_MS {
        return Recovery::Leave;
    }
    match bound_to(name) {
        Some(path) if size_of(&path) == Some(0) => Recovery::Restore(path),
        _ => Recovery::Remove,
    }
}

/// One owner per path: the files open in a storage whose files take one handle at a time, so a path is opened once
/// however many want it. The first to open a path opens it; everyone after, while it is open or its opening is in
/// flight, shares that handle; the last to release it closes it. `H` is what an opener is given (the web core's: the
/// browser's promise of the handle), cloned to each.
///
/// Why (`[C]`, Chrome 153 in a dedicated worker): OPFS gives a file one synchronous access handle at a time; a request
/// made while another is open is refused (`NoModificationAllowedError`), and so is one made while another is still in
/// flight, however soon that one is closed (500 of 500 simultaneous pairs: one refused); a request after `close()`
/// never is (0 of 2,500). Without this, two tasks wanting one file at once collided: the keeper appending the session's
/// log while *Export phone instance* read it.
#[derive(Debug)]
pub struct Owners<H> {
    /// The open paths (a handful: a list).
    open: Vec<Owned<H>>,
    serial: u64,
}

/// An open path's handle and its sharers.
#[derive(Debug)]
struct Owned<H> {
    path: String,
    handle: H,
    users: u32,
    serial: u64,
}

/// A share of one path's handle ([`Owners::claim`], [`Owners::join`]): given back once, by [`Owners::release`], or by
/// [`Owners::failed`] when the opening failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    path: String,
    serial: u64,
}

impl Share {
    /// The path, as the owners key it ([`normal`]).
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }
}

impl<H> Default for Owners<H> {
    fn default() -> Self {
        Owners {
            open: Vec::new(),
            serial: 0,
        }
    }
}

impl<H: Clone> Owners<H> {
    /// Nothing open.
    #[must_use]
    pub fn new() -> Self {
        Owners::default()
    }

    /// The entry of a share (its opening, not a later one of the same path).
    fn of(&self, share: &Share) -> Option<usize> {
        self.open
            .iter()
            .position(|o| o.serial == share.serial && o.path == share.path)
    }

    /// A share of `path`'s handle if it has one (open, or opening): nothing is opened.
    pub fn join(&mut self, path: &str) -> Option<(H, Share)> {
        let path = normal(path);
        let o = self.open.iter_mut().find(|o| o.path == path)?;
        o.users += 1;
        Some((o.handle.clone(), Share { path, serial: o.serial }))
    }

    /// A share of `path`'s handle: the existing one, else the one `open` makes, called only then and at once, so no
    /// path is ever opened twice at a time.
    pub fn claim(&mut self, path: &str, open: impl FnOnce() -> H) -> (H, Share) {
        if let Some(j) = self.join(path) {
            return j;
        }
        self.serial += 1;
        let (path, serial) = (normal(path), self.serial);
        let handle = open();
        self.open.push(Owned {
            path: path.clone(),
            handle: handle.clone(),
            users: 1,
            serial,
        });
        (handle, Share { path, serial })
    }

    /// Gives a share back: `true` when it was the last, so the handle should be closed now. A share of a failed opening
    /// is given back by [`Owners::failed`] instead (this is then a no-op).
    pub fn release(&mut self, share: &Share) -> bool {
        let Some(i) = self.of(share) else {
            return false;
        };
        let o = &mut self.open[i];
        o.users = o.users.saturating_sub(1);
        if o.users > 0 {
            return false;
        }
        self.open.swap_remove(i);
        true
    }

    /// The opening a share waited for failed: forgotten, so the next to open the path tries anew (every share of it
    /// failed with it, and none is released).
    pub fn failed(&mut self, share: &Share) {
        self.finished(share);
    }

    /// An operation that handed out no open handle has finished. Every waiter can retire the same
    /// reservation. Its serial protects a newer operation on the same path from a late waiter.
    pub(crate) fn finished(&mut self, share: &Share) {
        if let Some(i) = self.of(share) {
            self.open.swap_remove(i);
        }
    }

    /// Whether `path`, or a file under it, is open (or opening).
    #[must_use]
    pub fn in_use(&self, path: &str) -> bool {
        let path = normal(path);
        let under = format!("{path}/");
        self.open
            .iter()
            .any(|o| path.is_empty() || o.path == path || o.path.starts_with(&under))
    }

    /// How many share `path`'s handle (0: closed).
    #[must_use]
    pub fn users(&self, path: &str) -> u32 {
        let path = normal(path);
        self.open.iter().find(|o| o.path == path).map_or(0, |o| o.users)
    }
}

/// Files in memory: a clone shares them. Also the synchronous twin the web core's memory files use
/// ([`MemoryStorage::get`], [`MemoryStorage::put`]).
#[derive(Clone, Debug, Default)]
pub struct MemoryStorage {
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
}

impl MemoryStorage {
    /// An empty tree.
    #[must_use]
    pub fn new() -> MemoryStorage {
        MemoryStorage::default()
    }

    fn files(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A file's bytes, now.
    #[must_use]
    pub fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.files().get(&normal(path)).cloned()
    }

    /// A file's bytes replaced, now.
    pub fn put(&self, path: &str, bytes: Vec<u8>) {
        self.files().insert(normal(path), bytes);
    }

    /// Runs `f` on a file's bytes (made empty when missing), now.
    pub fn with<R>(&self, path: &str, f: impl FnOnce(&mut Vec<u8>) -> R) -> R {
        let mut files = self.files();
        f(files.entry(normal(path)).or_default())
    }

    /// Every file's path, sorted.
    #[must_use]
    pub fn paths(&self) -> Vec<String> {
        self.files().keys().cloned().collect()
    }
}

impl Storage for MemoryStorage {
    fn kind(&self) -> &'static str {
        "memory (nothing is kept after the core)"
    }

    async fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.get(path))
    }

    async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if parts(path).is_empty() {
            return Err("an empty path".to_owned());
        }
        self.put(path, bytes.to_vec());
        Ok(())
    }

    async fn append(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if parts(path).is_empty() {
            return Err("an empty path".to_owned());
        }
        self.with(path, |f| f.extend_from_slice(bytes));
        Ok(())
    }

    async fn list(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
        let dir = normal(dir);
        let prefix = if dir.is_empty() { dir } else { format!("{dir}/") };
        let mut out: Vec<(String, bool)> = Vec::new();
        for k in self.files().keys() {
            let Some(rest) = k.strip_prefix(&prefix) else { continue };
            let (name, is_dir) = match rest.split_once('/') {
                Some((n, _)) => (n, true),
                None => (rest, false),
            };
            if !out.iter().any(|(n, _)| n == name) {
                out.push((name.to_owned(), is_dir));
            }
        }
        out.sort();
        Ok(out)
    }

    async fn remove(&self, path: &str) -> Result<(), String> {
        let path = normal(path);
        let prefix = format!("{path}/");
        self.files().retain(|k, _| *k != path && !k.starts_with(&prefix));
        Ok(())
    }

    async fn exists(&self, path: &str) -> bool {
        self.files().contains_key(&normal(path))
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        if parts(to).is_empty() {
            return Err("an empty path".to_owned());
        }
        let mut files = self.files();
        let bytes = files
            .remove(&normal(from))
            .ok_or_else(|| format!("{from}: no such file"))?;
        files.insert(normal(to), bytes);
        Ok(())
    }

    async fn size(&self, path: &str) -> Result<Option<u64>, String> {
        Ok(self.files().get(&normal(path)).map(|b| b.len() as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a future that never waits (a [`MemoryStorage`]'s) to its end, for a test that is not itself asynchronous.
    /// `None` if the future does wait.
    fn now<F: Future>(f: F) -> Option<F::Output> {
        let mut f = core::pin::pin!(f);
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        match f.as_mut().poll(&mut cx) {
            core::task::Poll::Ready(v) => Some(v),
            core::task::Poll::Pending => None,
        }
    }

    /// `n` seconds pass; how often the storage was said to have fallen silent in them.
    fn seconds(s: &mut Silence, n: u32) -> u32 {
        (0..n).map(|_| u32::from(s.second())).sum()
    }

    #[test]
    fn a_storage_is_silent_when_it_answers_nothing_for_its_seconds() {
        let mut s = Silence::default();
        assert_eq!(seconds(&mut s, 100), 0, "nothing asked: nothing to answer");
        s.asked();
        assert!(s.waits());
        assert_eq!(
            seconds(&mut s, SILENT_S),
            0,
            "not yet: the first second may be a part of one"
        );
        assert!(s.second(), "silent");
        assert_eq!(seconds(&mut s, 100), 0, "said once");
        assert!(s.answered(), "it answers after all: taken back");
        assert!(!s.waits());
        assert_eq!(seconds(&mut s, 100), 0);
        // the seconds before a request are none of its own
        s.asked();
        assert_eq!(seconds(&mut s, SILENT_S), 0);
        assert!(!s.answered(), "answered in time: nothing to take back");
    }

    #[test]
    fn a_slow_storage_that_answers_is_not_silent() {
        let mut s = Silence::default();
        // a start's many requests, each almost as long as a silence, two at a time
        s.asked();
        for _ in 0..100 {
            s.asked();
            assert_eq!(seconds(&mut s, SILENT_S), 0);
            assert!(!s.answered());
        }
        // the one left over is answered no more
        assert!(s.waits());
        assert_eq!(seconds(&mut s, SILENT_S + 1), 1);
        // one more asked meanwhile changes nothing, and any answer ends the silence
        s.asked();
        assert_eq!(seconds(&mut s, 100), 0);
        assert!(s.answered());
        assert!(s.waits(), "the other still waits");
        assert_eq!(seconds(&mut s, SILENT_S + 1), 1, "and may fall silent again");
    }

    #[test]
    fn what_is_asked_for_has_its_turn_in_order_and_alone() {
        let mut t = Turns::default();
        assert_eq!(t.ask(1), Some(1), "nothing under way: now");
        assert_eq!(t.ask(2), None);
        assert_eq!(t.ask(3), None);
        assert_eq!(t.over(), Some(2));
        assert_eq!(t.ask(4), None, "the second is under way");
        assert_eq!(t.over(), Some(3));
        assert_eq!(t.over(), Some(4));
        assert_eq!(t.over(), None);
        assert_eq!(t.ask(5), Some(5), "all over: now again");
    }

    #[test]
    fn a_path_is_opened_once_however_many_want_it() {
        let mut o: Owners<u32> = Owners::new();
        let mut opened = 0;
        let mut open = || {
            opened += 1;
            opened
        };
        // the first opens; the second, while the first holds it, shares that handle (a request in flight included)
        let (h1, s1) = o.claim("phones/p/session.log", &mut open);
        let (h2, s2) = o.claim("/phones//p/session.log", &mut open);
        assert_eq!((h1, h2), (1, 1), "one handle, shared");
        assert_eq!(o.users("phones/p/session.log"), 2);
        let (h3, s3) = o.join("phones/p/session.log").expect("open");
        assert_eq!((h3, o.users("phones/p/session.log")), (1, 3), "joined, not opened");
        // the last to let go closes it; after that a path is opened anew
        assert!(!o.release(&s1));
        assert!(!o.release(&s2));
        assert!(o.release(&s3), "the last share closes it");
        assert_eq!(o.users("phones/p/session.log"), 0);
        assert!(o.join("phones/p/session.log").is_none());
        let (h4, s4) = o.claim("phones/p/session.log", &mut open);
        assert_eq!(h4, 2, "opened anew once closed");
        // other paths are their own
        let (h5, s5) = o.claim("phones/p/rtc.txt", &mut open);
        assert_eq!(h5, 3);
        assert!(o.in_use("phones/p") && o.in_use("phones") && o.in_use("phones/p/rtc.txt"));
        assert!(!o.in_use("phones/q") && !o.in_use("phones/p/rtc"));
        assert!(o.release(&s4) && o.release(&s5));
        assert!(!o.in_use("") && !o.in_use("phones"));
    }

    #[test]
    fn a_writer_reserves_its_file_until_close_and_late_waiters_leave_the_next_open_alone() {
        let mut o = Owners::new();
        let path = "phones/p/session.log";
        let (_, writer) = o.claim(path, || "appending");
        let (action, reader) = o.claim("/phones//p/session.log", || unreachable!());
        let (_, export) = o.join(path).unwrap();
        assert_eq!((action, o.users(path)), ("appending", 3));
        assert!(o.in_use("phones/p"));
        o.finished(&writer);
        let (next, read) = o.claim(path, || "reading");
        assert_eq!(next, "reading");
        o.finished(&reader);
        o.finished(&export);
        assert_eq!(o.users(path), 1);
        assert!(o.release(&read));
        assert!(!o.in_use("phones/p"));
    }

    #[test]
    fn an_opening_that_failed_is_tried_anew() {
        let mut o: Owners<&str> = Owners::new();
        let (_, a) = o.claim("x", || "refused");
        let (_, b) = o.claim("x", || unreachable!("shared: no second opening in flight"));
        // the opening failed: each share learns it; the next opener opens anew, and the old shares change nothing
        o.failed(&a);
        let (h, c) = o.claim("x", || "opened");
        assert_eq!(h, "opened");
        o.failed(&b);
        assert!(!o.release(&a), "a failed share holds nothing");
        assert_eq!(o.users("x"), 1, "the new opening is untouched by the old one's shares");
        assert!(o.release(&c));
    }

    #[test]
    fn a_temporary_names_the_file_it_replaces() {
        let n = bound_name("ab12-3", "phones/a~b/replays/1/start.nor");
        assert!(!n.contains('/'), "{n}");
        assert_eq!(bound_to(&n).as_deref(), Some("phones/a~b/replays/1/start.nor"));
        assert_eq!(bound_to(&bound_name("x-1", "a%2F/b")).as_deref(), Some("a%2F/b"));
        assert_eq!(bound_to("ab12-3"), None);
    }

    #[test]
    fn a_cut_between_emptying_and_moving_is_finished_at_the_next_start() {
        let t = bound_name("ab12-3", "phones/p/phone.toml");
        // cut after the file was emptied: the whole temporary goes over it
        assert_eq!(
            recovery(&t, STALE_MS + 1.0, |p| (p == "phones/p/phone.toml").then_some(0)),
            Recovery::Restore("phones/p/phone.toml".into())
        );
        // cut before: the old file stands, whole, and the temporary goes
        assert_eq!(recovery(&t, STALE_MS + 1.0, |_| Some(120)), Recovery::Remove);
        assert_eq!(recovery(&t, STALE_MS + 1.0, |_| None), Recovery::Remove);
        // a write cut before it was whole never replaces a good file, even an empty one
        assert_eq!(recovery("ab12-4", STALE_MS + 1.0, |_| Some(0)), Recovery::Remove);
        // another tab's, now
        assert_eq!(recovery(&t, 10.0, |_| Some(0)), Recovery::Leave);
    }

    #[test]
    fn a_file_left_empty_gets_what_was_written_for_it_last() {
        let [old, new, other] = [("zz-9", "phones/p/a"), ("aa-1", "phones/p/a"), ("mm-4", "phones/p/b")]
            .map(|(own, path)| bound_name(own, path));
        let temps = [
            (other, 30.0),
            (new.clone(), 20.0),
            (old, 10.0),
            ("ab-2".to_owned(), 40.0),
        ];
        assert_eq!(last_bound(&temps, "/phones/p/a"), Some(new.as_str()));
        assert_eq!(last_bound(&temps, "phones/p"), None);
    }

    #[test]
    fn memory_keeps_a_tree() {
        let s = MemoryStorage::new();
        now(s.write("phones/p/media/upp.nor", b"die")).unwrap().unwrap();
        now(s.write("phones/p/rtc.txt", b"1")).unwrap().unwrap();
        now(s.append("phones/p/session.log", b"a\n")).unwrap().unwrap();
        now(s.append("phones/p/session.log", b"b\n")).unwrap().unwrap();
        now(s.write("images/x.nor", b"img")).unwrap().unwrap();
        assert_eq!(
            now(s.read("phones/p/session.log")).unwrap().unwrap().unwrap(),
            b"a\nb\n"
        );
        assert_eq!(now(s.read("nothing")).unwrap().unwrap(), None);
        assert_eq!(
            now(s.list("")).unwrap().unwrap(),
            vec![("images".to_owned(), true), ("phones".to_owned(), true)]
        );
        assert_eq!(
            now(s.list("phones/p")).unwrap().unwrap(),
            vec![
                ("media".to_owned(), true),
                ("rtc.txt".to_owned(), false),
                ("session.log".to_owned(), false)
            ]
        );
        assert_eq!(
            now(s.walk("phones/p")).unwrap().unwrap(),
            vec!["media/upp.nor", "rtc.txt", "session.log"]
        );
        assert!(now(s.exists("/phones//p/rtc.txt")).unwrap(), "paths are normalised");
        now(s.remove("phones/p/media")).unwrap().unwrap();
        assert!(!now(s.exists("phones/p/media/upp.nor")).unwrap());
        now(s.remove("phones")).unwrap().unwrap();
        assert_eq!(s.paths(), vec!["images/x.nor"]);
        assert!(now(s.write("/", b"x")).unwrap().is_err());
        let shared = s.clone();
        shared.put("config/keymap.ini", b"[keys]".to_vec());
        assert_eq!(s.get("config/keymap.ini").as_deref(), Some(&b"[keys]"[..]));
    }

    /// A store with the trait's own `rename` and `size` (read, written and removed; its bytes counted), otherwise
    /// memory's.
    struct Plain(MemoryStorage);

    impl Storage for Plain {
        fn kind(&self) -> &'static str {
            "plain"
        }
        async fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
            self.0.read(path).await
        }
        async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.write(path, bytes).await
        }
        async fn append(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.append(path, bytes).await
        }
        async fn list(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
            self.0.list(dir).await
        }
        async fn remove(&self, path: &str) -> Result<(), String> {
            self.0.remove(path).await
        }
        async fn exists(&self, path: &str) -> bool {
            self.0.exists(path).await
        }
    }

    #[test]
    fn a_file_moves_over_another_and_its_size_is_known() {
        let memory = MemoryStorage::new();
        let plain = Plain(MemoryStorage::new());
        for s in [&memory, &plain.0] {
            s.put("skins/.a.new/skin.json", b"new".to_vec());
            s.put("skins/a/skin.json", b"old one".to_vec());
        }
        // memory's own, and the trait's
        now(memory.rename("skins/.a.new/skin.json", "skins/a/skin.json"))
            .unwrap()
            .unwrap();
        now(plain.rename("skins/.a.new/skin.json", "skins/a/skin.json"))
            .unwrap()
            .unwrap();
        for (s, kind) in [(&memory, "memory"), (&plain.0, "plain")] {
            assert_eq!(s.paths(), vec!["skins/a/skin.json"], "{kind}");
            assert_eq!(s.get("skins/a/skin.json").as_deref(), Some(&b"new"[..]), "{kind}");
        }
        // into a folder that is not there yet; a file that is none refused
        now(memory.rename("skins/a/skin.json", "skins/b/c/skin.json"))
            .unwrap()
            .unwrap();
        assert_eq!(memory.paths(), vec!["skins/b/c/skin.json"]);
        assert!(now(memory.rename("nothing", "skins/x")).unwrap().is_err());
        assert!(now(plain.rename("nothing", "skins/x")).unwrap().is_err());
        assert!(now(memory.rename("skins/b/c/skin.json", "/")).unwrap().is_err());
        // a size: of a file, none of a missing one
        assert_eq!(now(memory.size("skins/b/c/skin.json")).unwrap().unwrap(), Some(3));
        assert_eq!(now(plain.size("skins/a/skin.json")).unwrap().unwrap(), Some(3));
        assert_eq!(now(memory.size("nothing")).unwrap().unwrap(), None);
    }
}
