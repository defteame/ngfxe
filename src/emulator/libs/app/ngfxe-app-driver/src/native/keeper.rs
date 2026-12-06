// SPDX-License-Identifier: MPL-2.0

//! The keeper natively (`docs/architecture/apps.md#the-desktop-app`): the thread that writes a phone folder's files so
//! the core thread never waits for a disk. The kept die, `rtc.txt` and other whole files go through a temporary file
//! and a rename (what a power cut would leave); text logs are appended; `session.log` holds what the last session
//! printed (made anew by each phone's first line). The driver names files by `/`-separated paths
//! ([`crate::driver::Job`]); a failure is reported as a notice.

use std::collections::BTreeMap;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ngfxe_app_model::command::Notice;
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_proto::protocol::envelope::event_json;
use ngfxe_app_shell::native::folders::write_atomic;

use super::Outlet;
use crate::driver::Job;
use crate::keeper_wait::{Look, Wait};

/// How often a wait for the keeper looks at its progress ([`Keeper::wait_written`]).
const LOOK: Duration = Duration::from_millis(50);

/// Work for the keeper.
pub(crate) enum Work {
    /// A phone's session starts: its `session.log` is made anew by its first line.
    Session,
    /// The kept state: the die (when a block of it changed) and the backup domain's text, each at its path.
    Persist {
        /// The die's path and bytes, when any of it changed since the last write.
        die: Option<(PathBuf, Vec<u8>)>,
        /// `rtc.txt`'s path and text.
        rtc: (PathBuf, Vec<u8>),
    },
    /// A file of the driver's.
    Job(Job),
    /// Everything before this is on disk: answered when it is.
    Flush(Sender<()>),
}

/// The keeper's thread and the way to it.
pub(crate) struct Keeper {
    tx: Sender<Work>,
    thread: Option<JoinHandle<()>>,
    /// The work it has done (each [`Work`] taken): its progress, for a wait ([`Keeper::wait_written`]).
    done: Arc<AtomicU64>,
}

impl Keeper {
    /// Starts the keeper, reporting its failures on `outlet`.
    ///
    /// # Errors
    /// The host would not start a thread.
    pub(crate) fn start(outlet: Arc<dyn Outlet>) -> Result<Keeper, String> {
        let (tx, rx) = mpsc::channel();
        let done = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&done);
        let thread = std::thread::Builder::new()
            .name("ngfxe-keeper".to_owned())
            .spawn(move || Writer::new(outlet, counted).run(&rx))
            .map_err(|e| format!("the keeper's thread did not start: {e}"))?;
        Ok(Keeper {
            tx,
            thread: Some(thread),
            done,
        })
    }

    /// Work, in order.
    pub(crate) fn send(&self, w: Work) {
        let _ = self.tx.send(w);
    }

    /// Waits until everything given before is on disk, `limit` at most: whether it is.
    pub(crate) fn flush(&self, limit: Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        self.send(Work::Flush(tx));
        rx.recv_timeout(limit).is_ok()
    }

    /// Waits as *Export phone instance* and a duplicate wait for the keeper (both hosts' rule, [`crate::keeper_wait`]):
    /// until everything given before is on disk ([`Look::CaughtUp`]), or returns the look that gave up (nothing written
    /// for a while, or not caught up in time).
    pub(crate) fn wait_written(&self) -> Look {
        let (tx, rx) = mpsc::channel();
        self.send(Work::Flush(tx));
        let begun = Instant::now();
        let mut wait = Wait::new(0, self.done.load(Ordering::Relaxed));
        loop {
            let caught_up = match rx.recv_timeout(LOOK) {
                Ok(()) => true,
                Err(RecvTimeoutError::Timeout) => false,
                // the keeper gone (its thread ended): it writes nothing more, a stall
                Err(RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(LOOK);
                    false
                }
            };
            let now = begun.elapsed().as_millis() as u64;
            match wait.look(now, self.done.load(Ordering::Relaxed), caught_up) {
                Look::Writing => {}
                l => return l,
            }
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        // the channel's end ends the thread once it has written what it was given
        let (tx, _) = mpsc::channel();
        drop(core::mem::replace(&mut self.tx, tx));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The keeper's state, on its thread.
struct Writer {
    outlet: Arc<dyn Outlet>,
    /// The work done, counted (`Keeper::done`).
    done: Arc<AtomicU64>,
    /// The text logs open for appending, by path (`session.log`: made anew once a session).
    logs: BTreeMap<PathBuf, BufWriter<std::fs::File>>,
    /// The replay log being written.
    replay: Option<(PathBuf, BufWriter<std::fs::File>)>,
}

impl Writer {
    fn new(outlet: Arc<dyn Outlet>, done: Arc<AtomicU64>) -> Writer {
        Writer {
            outlet,
            done,
            logs: BTreeMap::new(),
            replay: None,
        }
    }

    fn run(mut self, rx: &Receiver<Work>) {
        while let Ok(w) = rx.recv() {
            self.work(w);
            self.done.fetch_add(1, Ordering::Relaxed);
            // what queued meanwhile before the text files are flushed
            while let Ok(w) = rx.try_recv() {
                self.work(w);
                self.done.fetch_add(1, Ordering::Relaxed);
            }
            self.flush();
        }
        self.flush();
    }

    fn fail(&self, what: &str, why: &str) {
        self.say(Notice::error(format!("{what} NOT written: {why}")));
    }

    fn say(&self, n: Notice) {
        self.outlet.event(event_json(&Event::Notice(n), None));
    }

    fn flush(&mut self) {
        for w in self.logs.values_mut() {
            let _ = w.flush();
        }
        if let Some((_, w)) = self.replay.as_mut() {
            let _ = w.flush();
        }
    }

    fn work(&mut self, w: Work) {
        match w {
            Work::Session => {
                self.flush();
                self.logs.clear();
                self.replay = None;
            }
            Work::Persist { die, rtc } => {
                if let Some((path, bytes)) = die
                    && let Err(e) = write_atomic(&path, &bytes)
                {
                    self.fail("The phone's die", &e);
                }
                if let Err(e) = write_atomic(&rtc.0, &rtc.1) {
                    self.fail("The phone's clock", &e);
                }
            }
            Work::Job(j) => self.job(j),
            Work::Flush(done) => {
                self.flush();
                let _ = done.send(());
            }
        }
    }

    fn job(&mut self, j: Job) {
        match j {
            Job::Write { path, bytes } => {
                if let Err(e) = write_atomic(Path::new(&path), &bytes) {
                    self.fail(&path, &e);
                }
            }
            Job::Log { path, lines } => {
                let p = PathBuf::from(&path);
                if !self.logs.contains_key(&p) {
                    match create(&p) {
                        Ok(f) => {
                            self.logs.insert(p.clone(), BufWriter::new(f));
                        }
                        Err(e) => return self.fail(&path, &e),
                    }
                }
                if let Some(w) = self.logs.get_mut(&p) {
                    for l in lines {
                        if writeln!(w, "{l}").is_err() {
                            self.logs.remove(&p);
                            return self.fail(&path, "a line");
                        }
                    }
                }
            }
            Job::ReplayOpen { path, header } => {
                let p = PathBuf::from(&path);
                match create(&p) {
                    Ok(f) => {
                        let mut w = BufWriter::new(f);
                        if w.write_all(&header).is_err() {
                            return self.fail(&path, "its header");
                        }
                        self.replay = Some((p, w));
                    }
                    Err(e) => {
                        self.replay = None;
                        self.fail(&path, &e);
                    }
                }
            }
            // a file let go (an old sound kept whole): one that stays is no loss, and not said
            Job::Remove { path } => {
                let _ = std::fs::remove_file(&path);
            }
            // the person's snapshot: said saved once it is on disk (the core thread lists it again after a flush)
            Job::Snapshot { path, bytes, name } => match write_atomic(Path::new(&path), &bytes) {
                Ok(()) => {
                    if let Some(n) = name {
                        let file = ngfxe_app_model::folder::snapshot_name_file(&path);
                        if let Err(e) = write_atomic(Path::new(&file), n.as_bytes()) {
                            self.fail(&file, &e);
                        }
                    }
                    self.say(Notice::info("Snapshot saved"));
                }
                Err(e) => self.say(Notice::error(format!("The snapshot was not saved: {e}"))),
            },
            Job::Replay(bytes) => {
                if let Some((p, w)) = self.replay.as_mut()
                    && w.write_all(&bytes).is_err()
                {
                    let path = p.display().to_string();
                    self.replay = None;
                    self.fail(&path, "a record");
                }
            }
        }
    }
}

/// A file made anew (its folders too).
fn create(p: &Path) -> Result<std::fs::File, String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    std::fs::File::create(p).map_err(|e| format!("cannot create {}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    #[derive(Default)]
    struct Said(Mutex<Vec<String>>);

    impl Outlet for Said {
        fn event(&self, envelope: String) {
            self.0.lock().unwrap().push(envelope);
        }
        fn frame(&self, _: Vec<u8>) {}
    }

    fn slash(p: &Path) -> String {
        p.display().to_string().replace('\\', "/")
    }

    #[test]
    fn the_folders_files_are_written_whole_and_the_logs_in_order() {
        let scratch = TempDir::new("native-keeper-files").unwrap();
        let d = scratch.path().join("files");
        let said = Arc::new(Said::default());
        let k = Keeper::start(said.clone()).unwrap();
        let log = slash(&d.join("p").join("session.log"));
        let snap = slash(&d.join("p").join("snapshots").join("snap-1.snap"));
        let replay = slash(&d.join("p").join("replays").join("1").join("session.ngrl"));
        k.send(Work::Session);
        k.send(Work::Job(Job::Log {
            path: log.clone(),
            lines: vec!["a".into(), "b".into()],
        }));
        k.send(Work::Job(Job::Write {
            path: snap.clone(),
            bytes: vec![7; 3],
        }));
        k.send(Work::Job(Job::ReplayOpen {
            path: replay.clone(),
            header: vec![1],
        }));
        k.send(Work::Job(Job::Replay(vec![2, 3])));
        k.send(Work::Persist {
            die: Some((d.join("p").join("media").join("upp.nor"), vec![9; 4])),
            rtc: (d.join("p").join("rtc.txt"), b"x\n".to_vec()),
        });
        k.send(Work::Job(Job::Log {
            path: log.clone(),
            lines: vec!["c".into()],
        }));
        assert!(k.flush(Duration::from_secs(10)));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "a\nb\nc\n");
        assert_eq!(std::fs::read(&snap).unwrap(), vec![7; 3]);
        assert_eq!(std::fs::read(&replay).unwrap(), vec![1, 2, 3]);
        assert_eq!(
            std::fs::read(d.join("p").join("media").join("upp.nor")).unwrap(),
            vec![9; 4]
        );
        // the next session's log is made anew: what the last session printed
        k.send(Work::Session);
        k.send(Work::Job(Job::Log {
            path: log.clone(),
            lines: vec!["new".into()],
        }));
        drop(k);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "new\n");
        assert!(said.0.lock().unwrap().is_empty(), "nothing failed");
    }

    #[test]
    fn a_file_that_cannot_be_written_is_said() {
        let scratch = TempDir::new("native-keeper-fail").unwrap();
        let d = scratch.path().join("fail");
        std::fs::create_dir_all(&d).unwrap();
        // a folder where the file would go
        std::fs::create_dir_all(d.join("taken")).unwrap();
        let said = Arc::new(Said::default());
        let k = Keeper::start(said.clone()).unwrap();
        k.send(Work::Job(Job::Write {
            path: slash(&d.join("taken")),
            bytes: vec![1],
        }));
        assert!(k.flush(Duration::from_secs(10)));
        let s = said.0.lock().unwrap();
        assert_eq!(s.len(), 1);
        assert!(
            s[0].contains("NOT written") && s[0].contains(r#""error":true"#),
            "{}",
            s[0]
        );
        drop(s);
    }

    #[test]
    fn a_snapshot_is_said_saved_once_on_disk_with_its_name_or_said_not_saved() {
        let scratch = TempDir::new("native-keeper-snapshot").unwrap();
        let d = scratch.path().join("p").join("snapshots");
        let said = Arc::new(Said::default());
        let k = Keeper::start(said.clone()).unwrap();
        let snap = slash(&d.join("snap-1.snap"));
        k.send(Work::Job(Job::Snapshot {
            path: snap.clone(),
            bytes: vec![5; 4],
            name: Some("Moment".into()),
        }));
        assert!(k.flush(Duration::from_secs(10)));
        assert_eq!(std::fs::read(&snap).unwrap(), vec![5; 4]);
        assert_eq!(std::fs::read_to_string(format!("{snap}.name")).unwrap(), "Moment");
        {
            let s = said.0.lock().unwrap();
            assert_eq!(s.len(), 1, "{s:?}");
            assert!(
                s[0].contains("Snapshot saved") && s[0].contains(r#""error":false"#),
                "{}",
                s[0]
            );
        }
        // a folder where the file would go: not saved, and said so, never "Snapshot saved"
        std::fs::create_dir_all(d.join("taken.snap")).unwrap();
        k.send(Work::Job(Job::Snapshot {
            path: slash(&d.join("taken.snap")),
            bytes: vec![1],
            name: Some("Lost".into()),
        }));
        assert!(k.flush(Duration::from_secs(10)));
        let s = said.0.lock().unwrap();
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(
            s[1].contains("The snapshot was not saved") && s[1].contains(r#""error":true"#),
            "{}",
            s[1]
        );
        assert!(
            !d.join("taken.snap.name").exists(),
            "no name kept for a snapshot not saved"
        );
    }

    #[test]
    fn export_s_wait_ends_once_the_keeper_has_written_what_it_was_given() {
        let scratch = TempDir::new("native-keeper-export").unwrap();
        let log = slash(&scratch.path().join("p").join("session.log"));
        let k = Keeper::start(Arc::new(Said::default())).unwrap();
        k.send(Work::Job(Job::Log {
            path: log.clone(),
            lines: vec!["a".into()],
        }));
        assert_eq!(k.wait_written(), Look::CaughtUp);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "a\n");
    }

    #[test]
    fn export_s_wait_gives_a_keeper_that_writes_nothing_up_as_the_web_s_does() {
        // a keeper that takes its work and never does it (its thread stuck on a disk that does not answer)
        let (tx, rx) = mpsc::channel();
        let k = Keeper {
            tx,
            thread: None,
            done: Arc::new(AtomicU64::new(0)),
        };
        let begun = Instant::now();
        let look = k.wait_written();
        let took = begun.elapsed();
        assert_eq!(look, Look::Stalled);
        assert!(
            took >= Duration::from_millis(crate::keeper_wait::STALL_MS)
                && took < Duration::from_millis(crate::keeper_wait::STALL_MS + 2_000),
            "{took:?}"
        );
        assert_eq!(
            crate::keeper_wait::given_up(look).as_deref(),
            Some("Export: keeping the phone's last changes did not answer in 5 s: nothing exported")
        );
        drop(rx);
    }
}
