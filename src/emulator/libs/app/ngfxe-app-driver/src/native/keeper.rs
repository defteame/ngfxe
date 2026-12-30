// SPDX-License-Identifier: MPL-2.0

//! The keeper natively (`docs/architecture/apps.md#the-desktop-app`): the thread that writes a phone folder's files so
//! the core thread never waits for a disk. The kept state's files (the die, the SIM card, the clock, a memory card's pieces
//! at its file's end) change together or not at all (`ngfxe_host::files::write_and_add_together`), and other whole files go
//! through a temporary file and a rename (what a power cut would leave); text logs are appended; `session.log` holds what the last session printed (made anew by each
//! phone's first line). The driver names files by `/`-separated paths ([`crate::driver::Job`]).
//!
//! A refusal is the driver's to say, once for all of them ([`Keeper::kept_late`], [`Keeper::refusal`]): the core thread is
//! told there is one. The host's own words go to the phone's log. A snapshot the person saves is answered here.

use std::collections::VecDeque;
use std::collections::btree_map::{BTreeMap, Entry};
use std::io;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ngfxe_app_model::command::Notice;
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_proto::protocol::envelope::event_json;
use ngfxe_app_shell::native::folders::keep_together;
use ngfxe_emu_session::replay::supply_sha256;
use ngfxe_host::files;

use super::Outlet;
use crate::driver::{Job, supply_record};
use crate::keeper_wait::{Look, Wait};
use crate::refusals::Refusals;

/// How often a wait for the keeper looks at its progress ([`Keeper::wait_written`]).
const LOOK: Duration = Duration::from_millis(50);

/// Work for the keeper.
pub(crate) enum Work {
    /// A phone's session starts: its `session.log` is made anew by its first line.
    Session,
    /// The kept state, all of it or none.
    Persist {
        /// The phone's folder.
        dir: PathBuf,
        /// Its files that changed, each its path in the folder and its bytes.
        files: Vec<(String, Vec<u8>)>,
        /// What goes to the end of a file there with them (a memory card's pieces), each by its path in the folder.
        adds: Vec<(String, ngfxe_card::Addition)>,
        /// They are all of it. Else they go with the state given before, and are refused where that was.
        all: bool,
        /// When it was given, seconds since 1970.
        unix: i64,
    },
    /// A file of the driver's.
    Job(Job),
    /// Everything before this is on disk: answered when it is.
    Flush(Sender<()>),
}

/// What became of what the keeper was given, for the core thread to say.
#[derive(Default)]
struct Answers {
    /// The kept states', in order.
    late: VecDeque<Result<i64, String>>,
    /// The other files'.
    refusals: Refusals,
    /// What was to be added to a file beside the die was not.
    beside_lost: bool,
}

/// The answers, whatever a thread that held them did.
fn held(a: &Mutex<Answers>) -> std::sync::MutexGuard<'_, Answers> {
    a.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The keeper's thread and the way to it.
pub(crate) struct Keeper {
    tx: Sender<Work>,
    thread: Option<JoinHandle<()>>,
    answers: Arc<Mutex<Answers>>,
    /// The work it has done (each [`Work`] taken): its progress, for a wait ([`Keeper::wait_written`]).
    done: Arc<AtomicU64>,
}

impl Keeper {
    /// Starts the keeper, saying the person's snapshots on `outlet` and calling `refused` when a file was refused, or a
    /// state was kept again after one ([`Keeper::kept_late`], [`Keeper::refusal`]).
    ///
    /// # Errors
    /// The host would not start a thread.
    pub(crate) fn start(outlet: Arc<dyn Outlet>, refused: impl Fn() + Send + 'static) -> Result<Keeper, String> {
        let (tx, rx) = mpsc::channel();
        let done = Arc::new(AtomicU64::new(0));
        let answers = Arc::new(Mutex::new(Answers::default()));
        let writer = Writer {
            outlet,
            refused: Box::new(refused),
            done: Arc::clone(&done),
            answers: Arc::clone(&answers),
            logs: BTreeMap::new(),
            replay: None,
            before: None,
        };
        let thread = std::thread::Builder::new()
            .name("ngfxe-keeper".to_owned())
            .spawn(move || writer.run(&rx))
            .map_err(|e| format!("the keeper's thread did not start: {e}"))?;
        Ok(Keeper {
            tx,
            thread: Some(thread),
            answers,
            done,
        })
    }

    /// What became of a kept state given before, once (the driver's `Host::kept_late`).
    pub(crate) fn kept_late(&self) -> Option<Result<i64, String>> {
        held(&self.answers).late.pop_front()
    }

    /// Whether a file beside the die was not added to (the driver's `Host::beside_lost`).
    pub(crate) fn beside_lost(&self) -> bool {
        std::mem::take(&mut held(&self.answers).beside_lost)
    }

    /// Why another of the phone's files is refused (the driver's `Host::refusal`).
    pub(crate) fn refusal(&self) -> Option<String> {
        held(&self.answers).refusals.look()
    }

    /// A phone's session starts, what it was given before all written: its `session.log` made anew, and nothing refused
    /// but `already`, a file of its folder refused as it started, and why.
    pub(crate) fn session(&self, already: Option<String>) {
        let mut a = held(&self.answers);
        *a = Answers::default();
        if let Some(why) = already {
            a.refusals.file(why);
        }
        drop(a);
        self.send(Work::Session);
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
    /// Tells the core thread a file was refused.
    refused: Box<dyn Fn() + Send>,
    /// The work done, counted (`Keeper::done`).
    done: Arc<AtomicU64>,
    answers: Arc<Mutex<Answers>>,
    /// The text logs open for appending, by path (`session.log`: made anew once a session).
    logs: BTreeMap<String, BufWriter<std::fs::File>>,
    /// The replay log being written.
    replay: Option<BufWriter<std::fs::File>>,
    /// Why the last state was refused: until one comes whole, the changes since would go with files it did not leave.
    before: Option<String>,
}

impl Writer {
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

    fn say(&self, n: Notice) {
        self.outlet.event(event_json(&Event::Notice(n), None));
    }

    /// `what` was refused for `e`: the host's words to the phone's log, where it has one open.
    fn note(&mut self, what: &str, e: &dyn std::fmt::Display) {
        if let Some(l) = self.logs.values_mut().next() {
            let _ = writeln!(l, "KEEP      {what} not written: {e}");
        }
    }

    /// A file that is not tried again was refused.
    fn file(&mut self, what: &str, e: &io::Error) {
        self.note(what, e);
        held(&self.answers).refusals.file(files::refusal(e).to_owned());
        (self.refused)();
    }

    /// The logs' lines on disk. What a disk refuses stays in its buffer for the next time; a log is said to be refused
    /// while any does.
    fn flush(&mut self) {
        let mut refused = false;
        let mut answers = held(&self.answers);
        for (path, l) in &mut self.logs {
            let r = l.flush().map_err(|e| files::refusal(&e).to_owned());
            refused |= answers.refusals.log(path, 0, r);
        }
        drop(answers);
        if let Some(e) = self.replay.as_mut().and_then(|w| w.flush().err()) {
            self.end_replay(&e);
        }
        if refused {
            (self.refused)();
        }
    }

    /// The replay log ends at its last whole write: records after a gap would replay another run.
    fn end_replay(&mut self, e: &io::Error) {
        if let Some(w) = self.replay.take() {
            // its buffer is not for the disk any more
            let _ = w.into_parts();
        }
        self.file("the replay log, which ends here,", e);
    }

    fn work(&mut self, w: Work) {
        match w {
            Work::Session => {
                self.flush();
                // what a disk refused of the last phone's is let go, never written into the next one's files
                for (_, l) in std::mem::take(&mut self.logs) {
                    let _ = l.into_parts();
                }
                self.replay = None;
                self.before = None;
            }
            Work::Persist {
                dir,
                files,
                adds,
                all,
                unix,
            } => {
                // a log that is refused is tried again, at the state's pace
                let again = held(&self.answers).refusals.again();
                for path in again {
                    self.log(path, &[]);
                }
                let was = self.before.is_some();
                let r = match self.before.take().filter(|_| !all) {
                    Some(why) => Err(why),
                    None => keep(&dir, &files, &adds).map_err(|e| {
                        self.note("the kept state", &e);
                        files::refusal(&e.error).to_owned()
                    }),
                };
                self.before = r.as_ref().err().cloned();
                held(&self.answers).late.push_back(r.map(|()| unix));
                if was || self.before.is_some() {
                    (self.refused)();
                }
            }
            Work::Job(j) => self.job(j),
            Work::Flush(done) => {
                self.flush();
                let _ = done.send(());
            }
        }
    }

    /// `lines` for the log at `path`, after a word on those missing before them.
    fn log(&mut self, path: String, lines: &[String]) {
        let (gap, mut missing) = held(&self.answers).refusals.gap(&path);
        let l = match self.logs.entry(path.clone()) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => create(Path::new(&path)).map(|f| e.insert(BufWriter::new(f))),
        };
        let mut left = lines.iter();
        let r = l.and_then(|l| {
            l.write_all(gap.as_bytes())?;
            missing = 0;
            left.try_for_each(|line| writeln!(l, "{line}").inspect_err(|_| missing += 1))
        });
        // what reached the buffer is on disk once it is flushed
        if let Err(e) = r {
            missing += left.len() as u64;
            let why = files::refusal(&e).to_owned();
            if held(&self.answers).refusals.log(&path, missing, Err(why)) {
                (self.refused)();
            }
        }
    }

    /// A record at the open replay log's end.
    fn record(&mut self, bytes: &[u8]) {
        if let Some(e) = self.replay.as_mut().and_then(|w| w.write_all(bytes).err()) {
            self.end_replay(&e);
        }
    }

    fn job(&mut self, j: Job) {
        match j {
            // a capture's oldest go once the core thread finds it on disk (`Core::captured`)
            Job::Write { path, bytes } | Job::Capture { path, bytes } => {
                if let Err(e) = whole(&path, &bytes) {
                    self.file(&path, &e);
                }
            }
            // a cache's file: one refused is no loss, noted in the log alone
            Job::Cache { path, bytes } => {
                if let Err(e) = whole(&path, &bytes) {
                    self.note(&path, &e);
                }
            }
            Job::Add { path, add } => {
                if let Err(e) = added(&path, &add) {
                    held(&self.answers).beside_lost = true;
                    self.file(&path, &e);
                }
            }
            Job::Log { path, lines } => self.log(path, &lines),
            Job::ReplayOpen { path, header } => {
                let opened = create(Path::new(&path)).and_then(|f| {
                    let mut w = BufWriter::new(f);
                    w.write_all(&header).map(|()| w)
                });
                match opened {
                    Ok(w) => self.replay = Some(w),
                    Err(e) => {
                        self.replay = None;
                        self.file(&path, &e);
                    }
                }
            }
            // a file let go (an old sound kept whole): one that stays is no loss, and not said
            Job::Remove { path } => {
                let _ = std::fs::remove_file(&path);
            }
            // the person's snapshot: said saved once it is on disk (the core thread lists it again after a flush)
            Job::Snapshot { path, bytes, name } => match whole(&path, &bytes) {
                Ok(()) => {
                    if let Some(n) = name {
                        let file = ngfxe_app_model::folder::snapshot_name_file(&path);
                        if let Err(e) = whole(&file, n.as_bytes()) {
                            self.note(&file, &e);
                            let why = files::refusal(&e);
                            self.say(Notice::error(format!("The snapshot's name was not kept: {why}")));
                        }
                    }
                    self.say(Notice::info("Snapshot saved"));
                }
                Err(e) => {
                    self.note(&path, &e);
                    let why = files::refusal(&e);
                    self.say(Notice::error(format!("The snapshot was not saved: {why}")));
                }
            },
            Job::Replay(bytes) => self.record(&bytes),
            // hashed here, on the keeper's own thread; a log that has ended asks for none
            Job::Supplied { epoch, step, input } => {
                if self.replay.is_some() {
                    let sha256 = supply_sha256(&input);
                    self.record(&supply_record((epoch, step), input.kind(), sha256));
                }
            }
        }
    }
}

/// The kept state written into the folder `dir`: `files` whole and `adds` at their files' ends, all of it or none.
fn keep(
    dir: &Path,
    files: &[(String, Vec<u8>)],
    adds: &[(String, ngfxe_card::Addition)],
) -> Result<(), files::AtomicError> {
    let checks: Vec<[u8; 8]> = adds.iter().map(|(_, a)| a.after.to_le_bytes()).collect();
    let adds: Vec<files::Added<'_>> = adds
        .iter()
        .zip(&checks)
        .map(|((rel, a), check)| files::Added {
            rel,
            at: a.at,
            before: check,
            bytes: &a.bytes,
        })
        .collect();
    keep_together(dir, files, &adds)
}

/// `bytes` written as the whole of `path`, or the file as it was.
fn whole(path: &str, bytes: &[u8]) -> io::Result<()> {
    let p = Path::new(path);
    files::write_atomic(p, &files::sibling(p, ".tmp"), bytes).map_err(|e| e.error)
}

/// What changed on a card at the end of its file `path`, where that is the file it was made for; what lay there of a write that was
/// cut short goes.
fn added(path: &str, a: &ngfxe_card::Addition) -> io::Result<()> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let mut before = [0; 8];
    f.seek(SeekFrom::Start(a.at.saturating_sub(8)))?;
    f.read_exact(&mut before)?;
    if before != a.after.to_le_bytes() {
        return Err(io::Error::other("another file than it was"));
    }
    f.set_len(a.at)?;
    f.seek(SeekFrom::Start(a.at))?;
    f.write_all(&a.bytes)?;
    f.sync_data()
}

/// A file made anew (its folders too).
fn create(p: &Path) -> io::Result<std::fs::File> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::File::create(p)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use ngfxe_emu_proto::payload::{InputSupply, Scene};
    use ngfxe_testkit::scratch::TempDir;

    /// What changed on a card goes to its file's end, over the rest of a write that was cut short, and to no other file.
    #[test]
    fn a_card_s_file_is_added_to() {
        let d = TempDir::new("native-added").unwrap();
        let path = d.path().join("card.mmc");
        let mut now = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
        let (mut w, file) = ngfxe_card::Written::whole(&now);
        files::write(&path.display().to_string(), &[file.as_slice(), &[7; 100]].concat()).unwrap();
        now.write(5, &[5; 512]);
        let a = w.add(&now).unwrap();
        let at = path.display().to_string();
        added(&at, &a).unwrap();
        assert_eq!(ngfxe_card::Image::open(&std::fs::read(&path).unwrap()), Ok(now.clone()));
        let before = std::fs::read(&path).unwrap();
        now.write(6, &[6; 512]);
        let mut other = w.add(&now).unwrap();
        other.after ^= 1;
        assert!(added(&at, &other).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_file(&path).unwrap();
        assert!(added(&at, &a).is_err() && !path.exists());
    }

    /// What changed on a memory card goes to its file's end with the kept state, all of it or none: an addition made for
    /// another file than the one there refuses the whole state, and the folder holds the state before.
    #[test]
    fn a_card_s_pieces_are_kept_with_the_state() {
        let scratch = TempDir::new("native-keeper-adds").unwrap();
        let d = scratch.path().join("p");
        let k = Keeper::start(Arc::new(Said::default()), || {}).unwrap();
        let mut card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
        let (mut w, file) = ngfxe_card::Written::whole(&card);
        let (die, mmc) = ("media/die.nor", "media/die.mmc");
        let state = |n: u8, adds: Vec<(String, ngfxe_card::Addition)>| Work::Persist {
            dir: d.clone(),
            files: vec![(die.to_owned(), vec![n; 3])],
            adds,
            all: true,
            unix: i64::from(n),
        };
        let flush = || assert!(k.flush(Duration::from_secs(10)));
        let held = |rel: &str| std::fs::read(d.join(rel)).unwrap();
        k.send(Work::Persist {
            dir: d.clone(),
            files: vec![(die.to_owned(), vec![1; 3]), (mmc.to_owned(), file)],
            adds: Vec::new(),
            all: true,
            unix: 1,
        });
        flush();
        assert_eq!(k.kept_late(), Some(Ok(1)));
        card.write(5, &[5; 512]);
        let piece = w.add(&card).unwrap();
        k.send(state(2, vec![(mmc.to_owned(), piece)]));
        flush();
        assert_eq!(k.kept_late(), Some(Ok(2)));
        assert_eq!(held(die), vec![2; 3]);
        assert_eq!(ngfxe_card::Image::open(&held(mmc)), Ok(card.clone()));
        let before = held(mmc);
        card.write(6, &[6; 512]);
        let mut other = w.add(&card).unwrap();
        other.after ^= 1;
        k.send(state(3, vec![(mmc.to_owned(), other)]));
        flush();
        assert!(matches!(k.kept_late(), Some(Err(_))));
        assert_eq!((held(die), held(mmc)), (vec![2; 3], before), "the state before, whole");
    }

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
        let k = Keeper::start(said.clone(), || {}).unwrap();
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
        let input = InputSupply::Camera(Scene {
            name: "live".into(),
            width: 2,
            height: 1,
            rgb: vec![1, 2, 3, 4, 5, 6],
        });
        let picture = supply_record((1, 2), input.kind(), supply_sha256(&input));
        k.send(Work::Job(Job::Supplied {
            epoch: 1,
            step: 2,
            input,
        }));
        k.send(Work::Job(Job::Replay(vec![4])));
        k.send(Work::Persist {
            dir: d.join("p"),
            files: vec![
                ("media/upp.nor".into(), vec![9; 4]),
                ("media/card.sim".into(), vec![8; 2]),
                ("rtc.txt".into(), b"x\n".to_vec()),
            ],
            adds: Vec::new(),
            all: true,
            unix: 12,
        });
        k.send(Work::Job(Job::Log {
            path: log.clone(),
            lines: vec!["c".into()],
        }));
        assert!(k.flush(Duration::from_secs(10)));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "a\nb\nc\n");
        assert_eq!(std::fs::read(&snap).unwrap(), vec![7; 3]);
        assert_eq!(
            std::fs::read(&replay).unwrap(),
            [vec![1, 2, 3], picture, vec![4]].concat()
        );
        assert_eq!(
            std::fs::read(d.join("p").join("media").join("upp.nor")).unwrap(),
            vec![9; 4]
        );
        assert_eq!(
            std::fs::read(d.join("p").join("media").join("card.sim")).unwrap(),
            vec![8; 2]
        );
        assert_eq!((k.kept_late(), k.kept_late(), k.refusal()), (Some(Ok(12)), None, None));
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

    /// A disk that refuses a file: nothing said here, the core thread told, the state before whole in the folder, and
    /// the log marked where its lines are missing.
    #[test]
    fn a_refused_file_is_for_the_driver_to_say_and_the_state_before_stays_whole() {
        let scratch = TempDir::new("native-keeper-fail").unwrap();
        let d = scratch.path().join("p");
        let said = Arc::new(Said::default());
        let told = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&told);
        let k = Keeper::start(said.clone(), move || {
            counted.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        let state = |n: u8| Work::Persist {
            dir: d.clone(),
            files: ["media/die.nor", "media/card.sim", "rtc.txt"]
                .map(|f| (f.to_owned(), vec![n; 3]))
                .to_vec(),
            adds: Vec::new(),
            all: true,
            unix: i64::from(n),
        };
        let now = || ["media/die.nor", "media/card.sim", "rtc.txt"].map(|f| std::fs::read(d.join(f)).unwrap());
        let flush = || assert!(k.flush(Duration::from_secs(10)));
        k.send(state(1));
        flush();
        assert_eq!((k.kept_late(), now()), (Some(Ok(1)), [1, 1, 1].map(|n| vec![n; 3])));
        // the clock's temporary cannot be made: the die's and the card's are not taken either
        let taken = d.join("rtc.txt.next.tmp");
        std::fs::create_dir(&taken).unwrap();
        k.send(state(2));
        flush();
        let late = k.kept_late().expect("an answer").expect_err("refused");
        assert!(
            !late.contains("rtc") && !late.contains('\\') && !late.contains("os error"),
            "{late}"
        );
        assert_eq!(now(), [1, 1, 1].map(|n| vec![n; 3]), "the state before, whole");
        assert_eq!(told.load(Ordering::Relaxed), 1);
        std::fs::remove_dir(&taken).unwrap();
        // a card and a clock given before that answer was heard go with the die that was refused: they are refused too,
        // whatever the disk takes now, until a state comes whole
        let card = |n: u8| Work::Persist {
            dir: d.clone(),
            files: ["media/card.sim", "rtc.txt"]
                .map(|f| (f.to_owned(), vec![n; 3]))
                .to_vec(),
            adds: Vec::new(),
            all: false,
            unix: i64::from(n),
        };
        for _ in 0..2 {
            k.send(card(2));
            flush();
            assert_eq!(k.kept_late(), Some(Err(late.clone())));
        }
        assert_eq!(now(), [1, 1, 1].map(|n| vec![n; 3]));
        k.send(state(3));
        flush();
        assert_eq!((k.kept_late(), now()), (Some(Ok(3)), [3, 3, 3].map(|n| vec![n; 3])));
        k.send(card(4));
        flush();
        assert_eq!((k.kept_late(), now()), (Some(Ok(4)), [3, 4, 4].map(|n| vec![n; 3])));

        // a log whose place is taken: refused until it is written, then marked
        let log = d.join("session.log");
        std::fs::create_dir(&log).unwrap();
        let lines = |l: &[&str]| {
            Work::Job(Job::Log {
                path: slash(&log),
                lines: l.iter().map(|l| (*l).to_owned()).collect(),
            })
        };
        k.send(lines(&["a", "b"]));
        flush();
        assert!(k.refusal().is_some() && k.refusal().is_some());
        std::fs::remove_dir(&log).unwrap();
        // tried again as the state is kept
        k.send(lines(&[]));
        k.send(lines(&["c"]));
        flush();
        assert_eq!(k.refusal(), None);
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "\nKEEP      2 lines are missing here: the storage refused them\nc\n"
        );
        // another file: said once, its path and the host's words in the log alone
        let sound = d.join("media").join("die.nor").join("x.wav");
        k.send(Work::Job(Job::Write {
            path: slash(&sound),
            bytes: vec![1],
        }));
        flush();
        assert!(k.refusal().is_some_and(|w| !w.contains("wav")));
        assert_eq!(k.refusal(), None);
        assert!(std::fs::read_to_string(&log).unwrap().contains("x.wav not written: "));
        assert!(said.0.lock().unwrap().is_empty(), "no notice of its own");
        // a cache's file refused (a translators' store): nothing for the driver to say, a line in the log alone
        let store = d.join("media").join("die.nor").join("p+0123456789abcdef+1.store");
        k.send(Work::Job(Job::Cache {
            path: slash(&store),
            bytes: vec![1],
        }));
        flush();
        assert_eq!(k.refusal(), None);
        assert!(std::fs::read_to_string(&log).unwrap().contains(".store not written: "));
        assert!(said.0.lock().unwrap().is_empty(), "no notice of its own");
        // the next phone's keeper has nothing to answer for
        k.send(Work::Job(Job::Write {
            path: slash(&sound),
            bytes: vec![1],
        }));
        flush();
        k.session(None);
        assert_eq!((k.kept_late(), k.refusal()), (None, None));
        k.session(Some("the disk is full".to_owned()));
        assert_eq!(k.refusal().as_deref(), Some("the disk is full"));
    }

    #[test]
    fn a_snapshot_is_said_saved_once_on_disk_with_its_name_or_said_not_saved() {
        let scratch = TempDir::new("native-keeper-snapshot").unwrap();
        let d = scratch.path().join("p").join("snapshots");
        let said = Arc::new(Said::default());
        let k = Keeper::start(said.clone(), || {}).unwrap();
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
        let k = Keeper::start(Arc::new(Said::default()), || {}).unwrap();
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
            answers: Arc::default(),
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
