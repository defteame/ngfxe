// SPDX-License-Identifier: MPL-2.0

//! The writer of the running phone's moment ([`Host::moment`](crate::driver::Host::moment),
//! `ngfxe_app_shell::resume`): a thread of its own with room for one. The keeper writes a phone's files in the order they
//! come, and a flash of 16 MB in front of a moment would hold it back past the time the system gives a program it puts
//! away. Of two moments that wait only the newer is written; one taken back is not written at all.
//!
//! A moment is written beside its place, brought to the disk, then named (`write_atomic`): the one before it is there
//! whole until then.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ngfxe_app_shell::native::folders::write_atomic;

use crate::driver::MomentFile;

/// What waits for the thread.
#[derive(Default)]
struct Waits {
    /// The files to take out, before the moment is written.
    gone: Vec<String>,
    /// The moment to write: its path, its head, its snapshot.
    keep: Option<(String, Vec<u8>, Vec<u8>)>,
    /// The thread is at work on what it took.
    busy: bool,
    /// Why the last moment was not written.
    refused: Option<String>,
    /// The thread ends once nothing waits.
    ended: bool,
}

impl Waits {
    fn idle(&self) -> bool {
        self.gone.is_empty() && self.keep.is_none() && !self.busy
    }
}

/// What waits, and the word that it changed.
#[derive(Default)]
struct Shared {
    waits: Mutex<Waits>,
    changed: Condvar,
}

impl Shared {
    /// What waits, whatever a thread that held it did.
    fn held(&self) -> MutexGuard<'_, Waits> {
        self.waits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, w: MutexGuard<'a, Waits>, limit: Duration) -> MutexGuard<'a, Waits> {
        self.changed
            .wait_timeout(w, limit)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }
}

/// The thread and the way to it.
pub(super) struct Moments {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Moments {
    /// Starts the thread.
    ///
    /// # Errors
    /// The host would not start one.
    pub(super) fn start() -> Result<Moments, String> {
        let shared = Arc::new(Shared::default());
        let its = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("ngfxe-resume".to_owned())
            .spawn(move || run(&its, |path, bytes| write_atomic(Path::new(path), bytes)))
            .map_err(|e| format!("the thread that keeps a phone's moment did not start: {e}"))?;
        Ok(Moments {
            shared,
            thread: Some(thread),
        })
    }

    /// A moment to write, or files to take out.
    pub(super) fn take(&self, m: MomentFile) {
        let mut w = self.shared.held();
        match m {
            MomentFile::Keep { path, head, snapshot } => w.keep = Some((path, head, snapshot)),
            MomentFile::Gone { paths } => {
                w.keep = None;
                w.gone.extend(paths);
            }
        }
        drop(w);
        self.shared.changed.notify_all();
    }

    /// Waits until nothing waits any more, `limit` at most: whether it does.
    pub(super) fn wait(&self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        let mut w = self.shared.held();
        while !w.idle() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            w = self.shared.wait(w, left);
        }
        true
    }

    /// Why the last moment was not written, once.
    pub(super) fn refused(&self) -> Option<String> {
        self.shared.held().refused.take()
    }
}

impl Drop for Moments {
    fn drop(&mut self) {
        // what waits is written first
        self.shared.held().ended = true;
        self.shared.changed.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The thread: what waits done as it comes, `write` writing a file whole.
fn run(shared: &Shared, write: impl Fn(&str, &[u8]) -> Result<(), String>) {
    loop {
        let mut w = shared.held();
        while w.idle() && !w.ended {
            w = shared.changed.wait(w).unwrap_or_else(PoisonError::into_inner);
        }
        let (gone, keep) = (std::mem::take(&mut w.gone), w.keep.take());
        if gone.is_empty() && keep.is_none() {
            return;
        }
        w.busy = true;
        drop(w);
        for path in gone {
            let _ = std::fs::remove_file(path);
        }
        let done = keep.map(|(path, mut file, snapshot)| {
            file.extend_from_slice(&snapshot);
            write(&path, &file)
        });
        let mut w = shared.held();
        w.busy = false;
        if let Some(r) = done {
            w.refused = r.err();
        }
        drop(w);
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    const LONG: Duration = Duration::from_secs(30);

    fn keep(path: &Path, n: u8) -> MomentFile {
        MomentFile::Keep {
            path: path.display().to_string(),
            head: b"head ".to_vec(),
            snapshot: vec![n; 3],
        }
    }

    #[test]
    fn a_moment_is_written_whole_in_place_of_the_one_before_and_taken_out() {
        let scratch = TempDir::new("moments").unwrap();
        let at = scratch.path().join("resume/resume.d4r");
        let mark = scratch.path().join("resume/resume.try");
        let m = Moments::start().unwrap();
        assert!(m.wait(LONG), "nothing to do");
        for n in [1, 2] {
            m.take(keep(&at, n));
            assert!(m.wait(LONG));
            assert_eq!(std::fs::read(&at).unwrap(), [b"head ".as_slice(), &[n; 3]].concat());
        }
        write_atomic(&mark, b"").unwrap();
        m.take(MomentFile::Gone {
            paths: [&at, &mark].map(|p| p.display().to_string()).to_vec(),
        });
        assert!(m.wait(LONG));
        assert_eq!(
            std::fs::read_dir(at.parent().unwrap()).unwrap().count(),
            0,
            "no temporary either"
        );
        // one gone already is no failure, and what waits at the end is written
        m.take(MomentFile::Gone {
            paths: vec![at.display().to_string()],
        });
        m.take(keep(&at, 3));
        drop(m);
        assert_eq!(std::fs::read(&at).unwrap(), b"head \x03\x03\x03");
    }

    /// Of what comes while one is being written only the newest is written, and none that was taken back since.
    #[test]
    fn only_the_newest_is_written_and_one_taken_back_is_not() {
        let moments = Moments {
            shared: Arc::default(),
            thread: None,
        };
        let shared = &moments.shared;
        let written = Mutex::new(Vec::new());
        moments.take(keep(Path::new("a"), 1));
        // on this thread, to its end: what comes meanwhile comes as a file is on its way to the disk
        run(shared, |_, b| {
            let n = b[b.len() - 1];
            written.lock().unwrap().push(n);
            match n {
                1 => {
                    moments.take(keep(Path::new("a"), 2));
                    moments.take(keep(Path::new("a"), 3));
                    Ok(())
                }
                _ => {
                    moments.take(keep(Path::new("a"), 4));
                    moments.take(MomentFile::Gone { paths: Vec::new() });
                    shared.held().ended = true;
                    Err("the disk is full".into())
                }
            }
        });
        assert_eq!(*written.lock().unwrap(), [1, 3]);
        assert_eq!(shared.held().refused.as_deref(), Some("the disk is full"));
    }
}
