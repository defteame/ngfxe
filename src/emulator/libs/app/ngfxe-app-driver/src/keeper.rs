// SPDX-License-Identifier: MPL-2.0

//! The browser's keeper's queue (the desktop's keeper is its own thread, `native::keeper`): the folder's files a
//! running phone hands its host ([`Job`]), written one after another, appends to a file merged ([`Queue::take`]) and
//! batched at a pace of their own ([`keeper_due`]). Each job is numbered as it is given, so a wait for what was given
//! before it ([`Queue::caught_up`]) ends only once those are written, however appends given later were merged into
//! earlier jobs. A replay record may wait here without the hash it ends with, which the browser reckons meanwhile
//! ([`Queue::push_blank`]). Portable, so tested natively.

use std::collections::{BTreeSet, VecDeque};

use ngfxe_emu_session::replay::HASH;

use crate::driver::Job;

/// Whether `job` makes `path` anew (a whole file written, a replay log started): an append to `path` queued after it
/// must not be written before it.
fn remakes(job: &Job, path: &str) -> bool {
    match job {
        Job::Write { path: p, .. }
        | Job::Cache { path: p, .. }
        | Job::ReplayOpen { path: p, .. }
        | Job::Remove { path: p }
        | Job::Snapshot { path: p, .. }
        | Job::Capture { path: p, .. } => p == path,
        Job::Log { .. } | Job::Replay(_) | Job::Supplied { .. } | Job::Add { .. } => false,
    }
}

/// The jobs given and not yet written, each numbered in the order given.
#[derive(Default)]
pub(crate) struct Queue {
    jobs: VecDeque<(u64, Job)>,
    /// How many were ever given: the next one's number.
    given: u64,
    /// The number of the oldest job in the keeper's hand ([`Queue::take`]), until [`Queue::done`].
    in_hand: Option<u64>,
    /// The numbers of the replay records in the queue whose hash is still to come.
    blanks: BTreeSet<u64>,
    /// Where such hashes go in the bytes of the job taken last, each with its record's number.
    due: Vec<(usize, u64)>,
}

impl Queue {
    /// A job given, after all given before.
    pub(crate) fn push(&mut self, job: Job) {
        self.jobs.push_back((self.given, job));
        self.given += 1;
    }

    /// A replay record given like any job, but for the hash it ends with ([`ngfxe_emu_session::replay::supplied`]), left
    /// blank: its number, by which [`Queue::due`] asks for the hash.
    pub(crate) fn push_blank(&mut self, record: Vec<u8>) -> u64 {
        let n = self.given;
        self.blanks.insert(n);
        self.push(Job::Replay(record));
        n
    }

    /// Where the hashes still to come go in the bytes of the job taken last, each with its record's number, once.
    pub(crate) fn due(&mut self) -> Vec<(usize, u64)> {
        core::mem::take(&mut self.due)
    }

    /// How many jobs were ever given: a mark for [`Queue::caught_up`].
    pub(crate) const fn given(&self) -> u64 {
        self.given
    }

    /// Whether every job given before `mark` ([`Queue::given`] then) is written: none of them waits in the queue or in
    /// the keeper's hand. Counting the jobs written instead is wrong: an append given after the mark, merged into an
    /// earlier job ([`Queue::take`]), counts as written before jobs given before the mark are.
    pub(crate) fn caught_up(&self, mark: u64) -> bool {
        // the job in hand is older than every job queued
        self.in_hand
            .or_else(|| self.jobs.front().map(|(n, _)| *n))
            .is_none_or(|n| n >= mark)
    }

    /// The jobs waiting, in order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().map(|(_, j)| j)
    }

    /// Whether none waits.
    pub(crate) fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    /// The jobs waiting dropped, never written (a phone taken over in another tab).
    pub(crate) fn clear(&mut self) {
        self.jobs.clear();
        self.blanks.clear();
    }

    /// The keeper's next job and how many given jobs it stands for: the queue's first, with every later append to the
    /// same file merged into it (the session log's lines, the replay records) up to a job that makes the file anew;
    /// other jobs keep their places. At full speed a phone queues an append a slice, and each costs an opening of the
    /// file (`[C]` Chrome 153: ~150 appends a second after the boot, ~25 ms each, 20 of them the opening): unmerged
    /// they fall behind without bound and a snapshot waits behind them. Merged, the keeper writes all that waits in one
    /// go. It is in the keeper's hand until [`Queue::done`].
    pub(crate) fn take(&mut self) -> Option<(Job, u64)> {
        let (first, mut job) = self.jobs.pop_front()?;
        self.in_hand = Some(first);
        let mut n = 1;
        // taking in later appends to the same file until one makes the file anew (for replay records: until the next
        // log starts)
        let mut open = true;
        let (blanks, due) = (&mut self.blanks, &mut self.due);
        due.clear();
        // a record's hash is its end, so the end of what was merged so far
        let mut blank = |n: u64, bytes: &[u8]| {
            if blanks.remove(&n) {
                due.push((bytes.len().saturating_sub(HASH), n));
            }
        };
        match &mut job {
            Job::Log { path, lines } => self.jobs.retain_mut(|(_, j)| match j {
                Job::Log { path: p, lines: more } if open && p == path => {
                    lines.append(more);
                    n += 1;
                    false
                }
                j => {
                    open = open && !remakes(j, path);
                    true
                }
            }),
            Job::Replay(bytes) => {
                blank(first, bytes);
                self.jobs.retain_mut(|(m, j)| match j {
                    Job::Replay(more) if open => {
                        bytes.append(more);
                        blank(*m, bytes);
                        n += 1;
                        false
                    }
                    j => {
                        open = open && !matches!(j, Job::ReplayOpen { .. });
                        true
                    }
                });
            }
            Job::Supplied { .. }
            | Job::Write { .. }
            | Job::Cache { .. }
            | Job::Add { .. }
            | Job::ReplayOpen { .. }
            | Job::Remove { .. }
            | Job::Snapshot { .. }
            | Job::Capture { .. } => {}
        }
        Some((job, n))
    }

    /// The job in hand written (or given up on).
    pub(crate) fn done(&mut self) {
        self.in_hand = None;
    }
}

/// The appends' cadence in the browser's storage, milliseconds ([`keeper_due`]): a second where an append adds to its
/// file; where the storage takes a file only `whole` (IndexedDB), an append reads and writes all of it again, and they go
/// at the pace of the kept state, which such a storage takes whole too.
pub(crate) const fn append_every_ms(whole: bool) -> f64 {
    if whole { 10_000.0 } else { 1_000.0 }
}

/// Whether the keeper should start on `jobs` now, at `now_ms`, its appends last started at `last_ms`. A job that writes
/// a whole file goes at once (the die, a snapshot, a kept file, with the appends before it), and so does everything
/// when `forced` (a stop, a pause, a snapshot, the page hidden: nothing a person leaves is lost); appends alone wait
/// `every_ms` ([`append_every_ms`]) since the last, merged meanwhile ([`Queue::take`]). In OPFS each append opens, sizes,
/// writes, flushes and closes its file on the core's thread (the census measured a slice's replay appends at 3-7.5 % of
/// the core's time in a tune). A crash loses at most the last `every_ms` of the session log and replay records.
///
/// The keeper asks this again once what was given before it began is written ([`Queue::caught_up`]): what a phone gave
/// while it wrote is another batch, with its own wait. A storage slower than the appends come (a live microphone's, 23 a
/// second) would otherwise have it write them one after another without end.
#[must_use]
pub(crate) fn keeper_due<'a>(
    jobs: impl IntoIterator<Item = &'a Job>,
    now_ms: f64,
    last_ms: f64,
    every_ms: f64,
    forced: bool,
) -> bool {
    let mut jobs = jobs.into_iter().peekable();
    jobs.peek().is_some() && (forced || now_ms - last_ms >= every_ms || jobs.any(|j| !j.appends()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: f64 = append_every_ms(false);

    #[test]
    fn the_keeper_batches_appends_alone_and_writes_whole_files_and_forced_flushes_at_once() {
        let appends: VecDeque<Job> = [log("p/session.log", "a"), Job::Replay(vec![1])].into();
        assert!(
            !keeper_due(&VecDeque::new(), 5_000.0, 0.0, SECOND, true),
            "nothing to write"
        );
        assert!(!keeper_due(&appends, 1_500.0, 1_000.0, SECOND, false), "appends wait");
        assert!(
            keeper_due(&appends, 2_000.0, 1_000.0, SECOND, false),
            "a second since the last"
        );
        assert!(
            keeper_due(&appends, 1_001.0, 1_000.0, SECOND, true),
            "forced: a stop, a pause, the page hidden"
        );
        let mut with_file = appends.clone();
        with_file.push_back(Job::Write {
            path: "p/data.nor".into(),
            bytes: vec![0],
        });
        assert!(
            keeper_due(&with_file, 1_001.0, 1_000.0, SECOND, false),
            "a whole file at once"
        );
        let opened: VecDeque<Job> = [Job::ReplayOpen {
            path: "p/r.replay".into(),
            header: vec![],
        }]
        .into();
        assert!(
            keeper_due(&opened, 1_001.0, 1_000.0, SECOND, false),
            "a replay log started at once"
        );
    }

    #[test]
    fn appends_given_while_the_keeper_writes_wait_for_their_time() {
        for (every, ms) in [(SECOND, 1_000.0), (append_every_ms(true), 10_000.0)] {
            let mut q = queue([Job::Replay(vec![1])]);
            // the batch begun at 0, its write 70 ms long, a live microphone's records given meanwhile
            let mark = q.given();
            assert_eq!(q.take(), Some((Job::Replay(vec![1]), 1)));
            q.push(Job::Replay(vec![2]));
            q.push(Job::Replay(vec![3]));
            q.done();
            assert!(q.caught_up(mark), "what the batch began with is written");
            assert!(
                !keeper_due(q.iter(), 70.0, 0.0, every, false),
                "the rest is no part of it"
            );
            assert!(!keeper_due(q.iter(), ms - 1.0, 0.0, every, false));
            assert!(keeper_due(q.iter(), ms, 0.0, every, false));
            assert!(
                keeper_due(q.iter(), 70.0, 0.0, every, true),
                "asked for meanwhile: at once"
            );
            assert_eq!(
                q.take(),
                Some((Job::Replay(vec![2, 3]), 2)),
                "one write for all of them"
            );
        }
    }

    fn queue<const N: usize>(jobs: [Job; N]) -> Queue {
        let mut q = Queue::default();
        for j in jobs {
            q.push(j);
        }
        q
    }

    /// Records whose hashes come later keep their places among the others, whatever is merged, and each hash goes to the
    /// end of its own record; a queue that is dropped asks for none.
    #[test]
    fn a_record_waits_for_its_hash_in_its_place() {
        let record = |head: u8, hash: u8| [vec![head], vec![hash; HASH]].concat();
        let mut q = queue([Job::Replay(vec![1])]);
        let a = q.push_blank(record(2, 0));
        q.push(log("p/session.log", "a"));
        q.push(Job::Replay(vec![3, 4]));
        let b = q.push_blank(record(5, 0));
        q.push(Job::Replay(vec![6]));
        let opens = Job::ReplayOpen {
            path: "p/2/log".into(),
            header: vec![],
        };
        q.push(opens.clone());
        let c = q.push_blank(record(7, 0));
        let filled = |q: &mut Queue, n: u64| {
            let Some((Job::Replay(mut bytes), jobs)) = q.take() else {
                panic!("records are due");
            };
            assert_eq!(jobs, n);
            for (at, of) in q.due() {
                bytes[at..at + HASH].fill(100 + of as u8);
            }
            assert!(q.due().is_empty(), "asked for once");
            q.done();
            bytes
        };
        let hash = |n: u64| 100 + n as u8;
        assert_eq!(
            filled(&mut q, 5),
            [vec![1], record(2, hash(a)), vec![3, 4], record(5, hash(b)), vec![6]].concat()
        );
        assert_eq!(q.take(), Some((log("p/session.log", "a"), 1)));
        assert_eq!(q.take(), Some((opens, 1)));
        assert!(q.due().is_empty());
        // a blank first in the queue
        assert_eq!(filled(&mut q, 1), record(7, hash(c)));
        q.push_blank(record(8, 0));
        q.clear();
        q.push(Job::Replay(vec![9]));
        assert_eq!(filled(&mut q, 1), vec![9]);
    }

    #[test]
    fn a_wait_ends_once_every_job_given_before_it_is_written_whatever_was_merged() {
        let snap = Job::Snapshot {
            path: "p/snapshots/a.snap".into(),
            bytes: vec![1],
            name: None,
        };
        let mut q = queue([log("p/session.log", "a"), Job::Replay(vec![1]), snap.clone()]);
        assert!(
            keeper_due(q.iter(), 1.0, 0.0, SECOND, false),
            "a snapshot is written at once"
        );
        let mark = q.given();
        assert!(!q.caught_up(mark));
        // a phone at full speed gives more appends while the keeper writes: merged into the first, ahead of the
        // snapshot given before the mark (four jobs written, as many as were waiting at the mark)
        for _ in 0..3 {
            q.push(log("p/session.log", "more"));
        }
        assert_eq!(q.take().map(|(_, n)| n), Some(4));
        q.done();
        assert!(!q.caught_up(mark), "the snapshot given before the mark still waits");
        assert_eq!(q.take().map(|(_, n)| n), Some(1));
        q.done();
        assert!(!q.caught_up(mark));
        assert_eq!(q.take(), Some((snap, 1)));
        assert!(!q.caught_up(mark), "in the keeper's hand");
        q.done();
        assert!(q.caught_up(mark));
        // a job given after the mark does not hold it
        q.push(log("p/session.log", "later"));
        assert!(q.caught_up(mark));
        assert!(!q.caught_up(q.given()));
        // dropped jobs are none to wait for
        q.clear();
        assert!(q.is_empty());
        assert!(q.caught_up(q.given()));
    }

    fn log(path: &str, line: &str) -> Job {
        Job::Log {
            path: path.to_owned(),
            lines: vec![line.to_owned()],
        }
    }

    #[test]
    fn the_keeper_writes_a_files_queued_appends_in_one_go() {
        let snap = Job::Write {
            path: "p/snapshots/a.snap".into(),
            bytes: vec![1],
        };
        let mut q = queue([
            log("p/session.log", "a"),
            Job::Replay(vec![1]),
            log("p/session.log", "b"),
            snap.clone(),
            log("q/session.log", "other"),
            Job::Replay(vec![2]),
            log("p/session.log", "c"),
        ]);
        // every line of the log in order, merged into the first; the other jobs keep their places
        assert_eq!(
            q.take(),
            Some((
                Job::Log {
                    path: "p/session.log".into(),
                    lines: vec!["a".into(), "b".into(), "c".into()],
                },
                3
            ))
        );
        assert_eq!(q.take(), Some((Job::Replay(vec![1, 2]), 2)));
        assert_eq!(q.take(), Some((snap, 1)));
        assert_eq!(q.take(), Some((log("q/session.log", "other"), 1)));
        assert_eq!(q.take(), None);
    }

    #[test]
    fn an_append_waits_for_its_file_made_anew() {
        let header = Job::ReplayOpen {
            path: "p/replays/2/session.ngrl".into(),
            header: vec![9],
        };
        let remade = Job::Write {
            path: "p/session.log".into(),
            bytes: b"x\n".to_vec(),
        };
        let mut q = queue([
            Job::Replay(vec![1]),
            log("p/session.log", "a"),
            remade.clone(),
            log("p/session.log", "b"),
            header.clone(),
            Job::Replay(vec![2]),
        ]);
        // a replay record past the next log's start belongs to that log; a line past the file's rewrite to the new one
        assert_eq!(q.take(), Some((Job::Replay(vec![1]), 1)));
        assert_eq!(q.take(), Some((log("p/session.log", "a"), 1)));
        assert_eq!(q.take(), Some((remade, 1)));
        assert_eq!(q.take(), Some((log("p/session.log", "b"), 1)));
        assert_eq!(q.take(), Some((header, 1)));
        assert_eq!(q.take(), Some((Job::Replay(vec![2]), 1)));
    }
}
