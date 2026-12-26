// SPDX-License-Identifier: MPL-2.0

//! The browser's keeper's queue (the desktop's keeper is its own thread, `native::keeper`): the folder's files a
//! running phone hands its host ([`Job`]), written one after another, appends to a file merged ([`Queue::take`]) and
//! batched at most once a second ([`keeper_due`]). Each job is numbered as it is given, so a wait for what was given
//! before it ([`Queue::caught_up`]) ends only once those are written, however appends given later were merged into
//! earlier jobs. Portable, so tested natively.

use std::collections::VecDeque;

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
        Job::Log { .. } | Job::Replay(_) | Job::Add { .. } => false,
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
}

impl Queue {
    /// A job given, after all given before.
    pub(crate) fn push(&mut self, job: Job) {
        self.jobs.push_back((self.given, job));
        self.given += 1;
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
            Job::Replay(bytes) => self.jobs.retain_mut(|(_, j)| match j {
                Job::Replay(more) if open => {
                    bytes.append(more);
                    n += 1;
                    false
                }
                j => {
                    open = open && !matches!(j, Job::ReplayOpen { .. });
                    true
                }
            }),
            Job::Write { .. }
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

/// The appends' cadence in the browser's storage, milliseconds ([`keeper_due`]).
pub(crate) const APPEND_EVERY_MS: f64 = 1_000.0;

/// Whether the keeper should start on `jobs` now, at `now_ms`, its appends last started at `last_ms`. A job that writes
/// a whole file goes at once (the die, a snapshot, a kept file, with the appends before it), and so does everything
/// when `forced` (a stop, a pause, a snapshot, the page hidden: nothing a person leaves is lost); appends alone wait
/// [`APPEND_EVERY_MS`] since the last, merged meanwhile ([`Queue::take`]). In OPFS each append opens, sizes, writes,
/// flushes and closes its file on the core's thread (the census measured a slice's replay appends at 3-7.5 % of the
/// core's time in a tune). A crash loses at most the last second of the session log and replay records.
#[must_use]
pub(crate) fn keeper_due<'a>(jobs: impl IntoIterator<Item = &'a Job>, now_ms: f64, last_ms: f64, forced: bool) -> bool {
    let mut jobs = jobs.into_iter().peekable();
    jobs.peek().is_some() && (forced || now_ms - last_ms >= APPEND_EVERY_MS || jobs.any(|j| !j.appends()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keeper_batches_appends_alone_and_writes_whole_files_and_forced_flushes_at_once() {
        let appends: VecDeque<Job> = [log("p/session.log", "a"), Job::Replay(vec![1])].into();
        assert!(!keeper_due(&VecDeque::new(), 5_000.0, 0.0, true), "nothing to write");
        assert!(!keeper_due(&appends, 1_500.0, 1_000.0, false), "appends wait");
        assert!(keeper_due(&appends, 2_000.0, 1_000.0, false), "a second since the last");
        assert!(
            keeper_due(&appends, 1_001.0, 1_000.0, true),
            "forced: a stop, a pause, the page hidden"
        );
        let mut with_file = appends.clone();
        with_file.push_back(Job::Write {
            path: "p/data.nor".into(),
            bytes: vec![0],
        });
        assert!(keeper_due(&with_file, 1_001.0, 1_000.0, false), "a whole file at once");
        let opened: VecDeque<Job> = [Job::ReplayOpen {
            path: "p/r.replay".into(),
            header: vec![],
        }]
        .into();
        assert!(
            keeper_due(&opened, 1_001.0, 1_000.0, false),
            "a replay log started at once"
        );
    }

    fn queue<const N: usize>(jobs: [Job; N]) -> Queue {
        let mut q = Queue::default();
        for j in jobs {
            q.push(j);
        }
        q
    }

    #[test]
    fn a_wait_ends_once_every_job_given_before_it_is_written_whatever_was_merged() {
        let snap = Job::Snapshot {
            path: "p/snapshots/a.snap".into(),
            bytes: vec![1],
            name: None,
        };
        let mut q = queue([log("p/session.log", "a"), Job::Replay(vec![1]), snap.clone()]);
        assert!(keeper_due(q.iter(), 1.0, 0.0, false), "a snapshot is written at once");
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
