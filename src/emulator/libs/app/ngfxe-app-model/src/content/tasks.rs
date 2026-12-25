// SPDX-License-Identifier: MPL-2.0

//! What a person asks of a phone's cable besides installs, as the PC module runs it ([`Tasks`]): lists of its personal
//! data read, and files deleted, one job each, one after another, between the install queue's items and never inside one.
//! The phone is asked first whether it is there (`Job::Present`), one short request at a time with the cable let go
//! between them, so a phone that is still starting is not slowed by a PC that waits for it. A list the SIM card keeps a
//! part of waits in the same way until the phone has got to the card, and what needs no card goes on meanwhile. So does a
//! list the phone refuses while it starts: it may not have got to it yet.

use std::collections::VecDeque;
use std::time::Duration;

use ngfxe_media::names::display_name;
use ngfxe_pc::fbus::files::{At, Deleted, FileDone, FileRef};
use ngfxe_pc::fbus::personal::List;
use ngfxe_pc::job::{Job, JobError, Outcome};
use ngfxe_pc::virtual_pc::RESTORED;
use ngfxe_pc::{JobId, Transport, Update, fbus};

use super::flow::PcPort;
use crate::files::{self, FileHeld, FilesDeleted, FilesDeleting, LeftOut};
use crate::personal::{NoSim, PersonalFound, PersonalList, PersonalRow, PersonalState, PersonalView, words};

/// How long a starting phone is asked again before its silence is an answer, of its own time.
const START: Duration = Duration::from_secs(120);
/// How long the cable is let go between two such requests.
pub(super) const BETWEEN: Duration = Duration::from_secs(2);
/// How long a phone that answers is given to get to its SIM card, of its own time: the phones take up to eight seconds.
const CARD: Duration = Duration::from_secs(30);
/// How long after its start a phone may refuse a list it gives later, of its own time: the phones answer from 0.3 s on, and
/// refuse their messages and calendar until 1.8 s at the latest. One that refuses a list after this gives it to no PC.
const YOUNG: Duration = Duration::from_secs(5);

fn few(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Whether the phone refused the whole list.
fn refused(result: &Result<Outcome, JobError>) -> bool {
    matches!(result, Err(JobError::Fbus(fbus::Error::NotServed(_))))
}

/// How many of `files` one job deletes: an app has one of its own, so a person who stops never leaves half of it.
fn one_job(files: &[FileHeld]) -> usize {
    match files.iter().position(|f| f.app.is_some()) {
        Some(0) => 1,
        Some(before) => before,
        None => files.len(),
    }
}

/// What a delete of `files` did, for people, after what it did before (`out`).
fn what_became(out: &mut FilesDeleted, files: &[FileHeld], d: &Deleted) {
    for (f, done) in files.iter().zip(&d.files) {
        let why = match done {
            FileDone::Deleted => {
                out.files += 1;
                continue;
            }
            FileDone::Gone => files::words::GONE,
            FileDone::Changed => files::words::CHANGED,
            FileDone::Refused(_) => files::words::REFUSED,
            FileDone::Part(_) => files::words::PART,
        };
        let name = f.app.as_ref().map_or_else(|| display_name(&f.name), |a| a.name.clone());
        out.left_out.push(LeftOut::new(name, why));
    }
}

/// The PC engine's list.
const fn list_of(l: PersonalList) -> List {
    match l {
        PersonalList::Contacts => List::Contacts,
        PersonalList::Messages => List::Messages,
        PersonalList::Calendar => List::Calendar,
        PersonalList::Calls => List::Calls,
    }
}

/// The PC engine's file.
fn ref_of(f: &FileHeld) -> FileRef {
    let folder: Vec<&str> = f.folder.iter().map(String::as_str).collect();
    let at = match f.id {
        Some(id) => At::Id(id),
        None if f.card => At::on_card(&folder, &f.name),
        None => At::path(&folder, &f.name),
    };
    let inside = |x: &FileHeld| FileRef {
        parent: f.id,
        ..ref_of(x)
    };
    FileRef {
        at,
        name: f.name.clone(),
        parent: None,
        store_type: f.store_type,
        size: f.size,
        time: f.time,
        crc: f.crc,
        holds: f.app.iter().flat_map(|a| &a.files).map(inside).collect(),
    }
}

/// Something to do.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Task {
    /// A list read.
    List(PersonalList),
    /// Files deleted: those that are left to.
    Delete(Vec<FileHeld>),
}

/// A task, and since when it waits for the SIM card.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    task: Task,
    /// When the phone had not got to the card, the first time, and when it is asked again.
    card: Option<(Duration, Duration)>,
}

/// The job under way.
#[derive(Debug)]
struct Running {
    id: JobId,
    /// What it does; `None` asks whether the phone is there.
    task: Option<Waiting>,
    started: bool,
}

/// What was asked for (module head).
#[derive(Debug, Default)]
pub struct Tasks {
    left: VecDeque<Waiting>,
    rows: Vec<PersonalRow>,
    /// The delete that waits or is under way, what it did so far, and whether the person stopped it inside an app.
    deleting: Option<FilesDeleting>,
    became: FilesDeleted,
    stops: bool,
    deleted: Vec<FilesDeleted>,
    moved: bool,
    running: Option<Running>,
    /// The phone has answered since these lists were asked for.
    up: bool,
    /// When the phone was first asked, and when it is asked again.
    asked: Option<Duration>,
    again: Option<Duration>,
    /// There is a SIM card in the phone.
    card: bool,
    found: Vec<PersonalFound>,
    changed: bool,
}

impl Tasks {
    /// Something new after a pause: the phone may be another, or have restarted.
    fn anew(&mut self) {
        if !self.busy() {
            (self.up, self.asked, self.again) = (false, None, None);
        }
    }

    /// Asks for `lists`, in that order, behind what was already asked for. A list that waits or is being read already is
    /// not asked for twice.
    pub fn read(&mut self, lists: &[PersonalList]) {
        self.anew();
        let moving = |r: &PersonalRow| matches!(r.state, PersonalState::Waiting | PersonalState::Reading);
        if !self.rows.iter().any(moving) {
            self.rows.clear();
        }
        for &l in lists {
            let task = Task::List(l);
            let now = self.running.iter().filter_map(|r| r.task.as_ref());
            if now.chain(&self.left).any(|w| w.task == task) {
                continue;
            }
            self.rows.retain(|r| r.list != l);
            self.rows.push(PersonalRow {
                list: l,
                state: PersonalState::Waiting,
                done: 0,
                total: 0,
                why: None,
            });
            self.left.push_back(Waiting { task, card: None });
        }
        self.changed = true;
    }

    /// Deletes `files`, each only while it is the file that was listed. One delete at a time: another is refused in its
    /// answer.
    pub fn delete(&mut self, files: Vec<FileHeld>) {
        if self.deleting.is_some() {
            self.deleted.push(FilesDeleted::ended(files::words::BUSY));
            return;
        }
        self.anew();
        self.deleting = Some(FilesDeleting {
            of: few(files.len() as u64),
            ..FilesDeleting::default()
        });
        self.moved = true;
        let task = Task::Delete(files);
        self.left.push_back(Waiting { task, card: None });
    }

    /// The person stopped the delete: the job to stop, where it runs. The file under way is done with first or not at all;
    /// an app that was begun is finished.
    pub fn stop_delete(&mut self) -> Option<JobId> {
        let waiting = self.left.len();
        self.left.retain(|w| !matches!(w.task, Task::Delete(_)));
        if self.left.len() < waiting {
            self.delete_ended(Some(files::words::STOPPED));
        }
        let r = self.running.as_ref()?;
        let Task::Delete(files) = &r.task.as_ref()?.task else {
            return None;
        };
        if r.started && files.first().is_some_and(|f| f.app.is_some()) {
            self.stops = true;
            return None;
        }
        Some(r.id)
    }

    /// The delete ended, before its end for `why`.
    fn delete_ended(&mut self, why: Option<&str>) {
        self.deleting = None;
        (self.moved, self.stops) = (false, false);
        // what was deleted in a time the phone left is there again
        if why == Some(words::RESTORED) {
            self.became = FilesDeleted::default();
        }
        self.deleted.push(FilesDeleted {
            error: why.map(str::to_owned),
            ..std::mem::take(&mut self.became)
        });
    }

    /// The person stopped the reads: the job to stop, where one runs.
    pub fn stop_reads(&mut self) -> Option<JobId> {
        for r in &mut self.rows {
            if matches!(r.state, PersonalState::Waiting | PersonalState::Reading) {
                r.state = PersonalState::Stopped;
                r.why = None;
            }
        }
        self.left.retain(|w| !matches!(w.task, Task::List(_)));
        self.changed = true;
        // a phone asked whether it is there for a list that is no longer wanted may be asked for a delete
        let wanted = |r: &&Running| match r.task.as_ref().map(|w| &w.task) {
            Some(Task::List(_)) => true,
            Some(Task::Delete(_)) => false,
            None => self.left.is_empty(),
        };
        self.running.as_ref().filter(wanted).map(|r| r.id)
    }

    /// Whether something waits or is under way.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.left.is_empty()
    }

    /// Whether a job of these has the cable, or waits for it.
    #[must_use]
    pub const fn running(&self) -> bool {
        self.running.is_some()
    }

    fn row(&mut self, l: PersonalList) -> Option<&mut PersonalRow> {
        self.rows.iter_mut().find(|r| r.list == l)
    }

    /// The first of what is left that does not wait for the card at the phone's time `now`.
    fn next(&self, now: Duration) -> Option<usize> {
        self.left
            .iter()
            .position(|w| w.card.is_none_or(|(_, again)| now >= again))
    }

    /// Whether the next turn at the cable is wanted: not while all that is left waits for the card.
    #[must_use]
    pub fn wants(&self, now: Duration) -> bool {
        self.next(now).is_some()
    }

    /// `task` waits for `why`.
    fn waits(&mut self, task: &Task, why: Option<&str>) {
        match task {
            Task::Delete(_) => {
                if let Some(d) = self.deleting.as_mut()
                    && d.why.as_deref() != why
                {
                    d.why = why.map(str::to_owned);
                    self.moved = true;
                }
            }
            Task::List(l) => {
                if let Some(r) = self.row(*l)
                    && r.state == PersonalState::Waiting
                    && r.why.as_deref() != why
                {
                    r.why = why.map(str::to_owned);
                    self.changed = true;
                }
            }
        }
    }

    /// What the job under way is for, or what comes next, waits for `why`.
    fn next_waits(&mut self, why: Option<&str>) {
        let now = self.running.as_ref().and_then(|r| r.task.as_ref());
        if let Some(t) = now.or(self.left.front()).map(|w| w.task.clone()) {
            self.waits(&t, why);
        }
    }

    /// Runs what can run at the phone's time `now`. `taken`: why the cable is not free, for people; nothing runs then.
    /// `card`: there is a SIM card in the phone. Returns the job it queued.
    pub fn pump(
        &mut self,
        port: &mut dyn PcPort,
        now: Duration,
        taken: Option<&'static str>,
        card: bool,
    ) -> Option<JobId> {
        self.card = card;
        if self.running.is_some() {
            return None;
        }
        let k = self.next(now)?;
        if let Some(why) = taken {
            let task = self.left[k].task.clone();
            self.waits(&task, Some(why));
            return None;
        }
        if self.again.is_some_and(|t| now < t) {
            return None;
        }
        self.again = None;
        let next = self.left.get(k).cloned().filter(|_| self.up);
        let job = match next.as_ref() {
            Some(Waiting {
                task: Task::List(l),
                card,
            }) => Job::ReadPersonal {
                list: list_of(*l),
                wait: self.card && card.is_none_or(|(since, _)| now.saturating_sub(since) < CARD),
            },
            Some(Waiting {
                task: Task::Delete(files),
                ..
            }) => Job::FsDelete(files[..one_job(files)].iter().map(ref_of).collect()),
            // one attempt: a starting phone is asked again after a pause
            None => Job::Present,
        };
        match port.run(job) {
            Ok(id) => {
                if next.is_some() {
                    self.left.remove(k);
                }
                self.running = Some(Running {
                    id,
                    task: next,
                    started: false,
                });
                Some(id)
            }
            // no such link, the one thing a port refuses these jobs for
            Err(_) => {
                self.fail_all(words::NO_CABLE, files::words::NO_CABLE);
                None
            }
        }
    }

    /// The phone went back to a snapshot, and its time with it. A job under way is stopped and says so itself; what waits
    /// was asked of another time, and the moment it waited for may be long off.
    pub fn restored(&mut self) {
        if self.running.is_none() {
            self.fail_all(words::RESTORED, words::RESTORED);
            (self.up, self.asked, self.again) = (false, None, None);
        }
    }

    /// Everything left fails: the lists for `list`, a delete for `delete`.
    fn fail_all(&mut self, list: &str, delete: &str) {
        for w in std::mem::take(&mut self.left) {
            match w.task {
                Task::List(l) => self.end(l, PersonalState::Failed, Some(list)),
                Task::Delete(_) => self.delete_ended(Some(delete)),
            }
        }
    }

    fn end(&mut self, l: PersonalList, state: PersonalState, why: Option<&str>) {
        if let Some(r) = self.row(l)
            && r.state != PersonalState::Stopped
        {
            r.state = state;
            r.why = why.map(str::to_owned);
        }
        self.changed = true;
    }

    /// A job's update from the virtual PC on `link`, at the phone's time `now` (the others' are not these).
    pub fn update(&mut self, link: Transport, u: &Update, now: Duration) {
        let Some(cur) = self.running.as_mut().filter(|_| link == Transport::Fbus) else {
            return;
        };
        let (id, asking) = (cur.id, cur.task.is_none());
        let list = match &cur.task {
            Some(Waiting {
                task: Task::List(l), ..
            }) => Some(*l),
            _ => None,
        };
        match u {
            Update::Started { id: i, .. } if *i == id => {
                cur.started = true;
                if cur.task.is_none() {
                    self.asked.get_or_insert(now);
                }
                // a phone that was starting may still not be there, or not have got to the card: a list is read once there
                // is something to count; a delete runs on a phone that answered
                let starts = match list {
                    Some(l) => self.row(l).is_some_and(|r| r.why.as_deref() == Some(words::STARTING)),
                    None => asking && self.asked.is_some_and(|t| t < now),
                };
                self.next_waits(starts.then_some(words::STARTING));
            }
            // why it has not the cable yet (`ngfxe_hostlink::far`)
            Update::Note { id: i, text } if *i == id && !cur.started && text.starts_with("waiting") => {
                self.next_waits(Some(words::TOOL));
            }
            Update::Counted { id: i, done, total } if *i == id => {
                if let Some(l) = list {
                    self.reads(l);
                    if let Some(r) = self.row(l) {
                        (r.done, r.total) = (few(*done), few(*total));
                    }
                    self.changed = true;
                } else if let Some(d) = self.deleting.as_mut() {
                    d.done = self.became.dealt_with().saturating_add(few(*done));
                    self.moved = true;
                }
            }
            Update::Finished { id: i, result } if *i == id => {
                let task = self.running.take().and_then(|r| r.task);
                match task {
                    None => self.answered(result, now),
                    Some(Waiting {
                        task: Task::List(l),
                        card,
                    }) if matches!(result, Ok(Outcome::CardNotReady)) || (now < YOUNG && refused(result)) => {
                        self.waits_again(l, card.map_or(now, |(since, _)| since), now);
                    }
                    Some(Waiting {
                        task: Task::List(l), ..
                    }) => self.read_ended(l, result),
                    Some(Waiting {
                        task: Task::Delete(files),
                        ..
                    }) => self.deleted_ended(files, result),
                }
            }
            _ => {}
        }
    }

    /// `l` is being read, where it waited.
    fn reads(&mut self, l: PersonalList) {
        if let Some(r) = self.row(l)
            && r.state == PersonalState::Waiting
        {
            (r.state, r.why) = (PersonalState::Reading, None);
            self.changed = true;
        }
    }

    /// The phone has not got to the SIM card, or to `l` itself, which waits for it since `since`: it is read after a pause,
    /// behind what needs no such wait.
    fn waits_again(&mut self, l: PersonalList, since: Duration, now: Duration) {
        let Some(r) = self.row(l).filter(|r| r.state != PersonalState::Stopped) else {
            return;
        };
        (r.state, r.why) = (PersonalState::Waiting, Some(words::STARTING.to_owned()));
        self.changed = true;
        self.left.push_back(Waiting {
            task: Task::List(l),
            card: Some((since, now + BETWEEN)),
        });
    }

    /// The phone answered that it is there, or nothing.
    fn answered(&mut self, result: &Result<Outcome, JobError>, now: Duration) {
        match result {
            Ok(_) => self.up = true,
            Err(JobError::Stopped(why)) if why == RESTORED => self.fail_all(words::RESTORED, words::RESTORED),
            // stopped by the person: what is left, if anything, asks again
            Err(JobError::Stopped(_)) => {}
            Err(_) if self.asked.is_some_and(|t| now.saturating_sub(t) < START) => {
                self.again = Some(now + BETWEEN);
                self.next_waits(Some(words::STARTING));
            }
            Err(_) => self.fail_all(words::SILENT, files::words::SILENT),
        }
    }

    fn read_ended(&mut self, l: PersonalList, result: &Result<Outcome, JobError>) {
        match result {
            Ok(Outcome::Personal(r)) => {
                let stopped = self.row(l).is_some_and(|r| r.state == PersonalState::Stopped);
                if !stopped {
                    // whether a card is in, the phone may not know yet, or know no longer
                    let why = |w: NoSim| match (self.card, w) {
                        (false, _) => NoSim::Out,
                        (true, NoSim::Out) => NoSim::Unread,
                        (true, w) => w,
                    };
                    self.found.push(PersonalFound {
                        list: l,
                        found: r.found.clone(),
                        no_sim: r.no_sim.map(why),
                        lost: r.lost,
                    });
                }
                self.end(l, PersonalState::Ready, None);
            }
            Err(JobError::Stopped(why)) if why == RESTORED => {
                // what is left would be another time's
                self.end(l, PersonalState::Failed, Some(words::RESTORED));
                self.fail_all(words::RESTORED, words::RESTORED);
            }
            Err(JobError::Stopped(_)) => self.end(l, PersonalState::Stopped, None),
            _ => {
                self.end(l, PersonalState::Failed, Some(words::SILENT));
                self.silent();
            }
        }
    }

    /// The job that deleted the first of `files` ended: the rest is the next one's.
    fn deleted_ended(&mut self, mut files: Vec<FileHeld>, result: &Result<Outcome, JobError>) {
        let why = match result {
            Ok(Outcome::Deleted(d)) => {
                let rest = files.split_off(one_job(&files));
                what_became(&mut self.became, &files, d);
                if rest.is_empty() {
                    None
                } else if self.stops {
                    Some(files::words::STOPPED)
                } else {
                    let task = Task::Delete(rest);
                    self.left.push_front(Waiting { task, card: None });
                    return;
                }
            }
            Err(JobError::Stopped(why)) if why == RESTORED => {
                self.fail_all(words::RESTORED, words::RESTORED);
                Some(words::RESTORED)
            }
            Err(JobError::Stopped(_)) => Some(files::words::STOPPED),
            _ => {
                self.silent();
                Some(files::words::SILENT)
            }
        };
        self.delete_ended(why);
    }

    /// The phone stopped answering: the next task asks first whether it is there.
    fn silent(&mut self) {
        (self.up, self.asked) = (false, None);
    }

    /// The delete that waits or is under way, when it moved since the last call.
    pub fn deleting_changed(&mut self) -> Option<FilesDeleting> {
        let moved = core::mem::take(&mut self.moved);
        self.deleting.clone().filter(|_| moved)
    }

    /// The deletes that ended since the last call.
    pub fn take_deleted(&mut self) -> Vec<FilesDeleted> {
        core::mem::take(&mut self.deleted)
    }

    /// How far the reads are, when that changed since the last call.
    pub fn view_changed(&mut self) -> Option<PersonalView> {
        core::mem::take(&mut self.changed).then(|| PersonalView {
            rows: self.rows.clone(),
        })
    }

    /// The lists read since the last call.
    pub fn take_found(&mut self) -> Vec<PersonalFound> {
        core::mem::take(&mut self.found)
    }
}
