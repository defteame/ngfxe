// SPDX-License-Identifier: MPL-2.0

//! What a person asks of a phone's cable besides installs, as the PC module runs it ([`Tasks`]): lists of its personal
//! data read, files and folders deleted, and folders made, one job each, one after another, between the install queue's
//! items and never inside one. The phone is asked first whether it is there (`Job::Present`), one short request at a time
//! with the cable let go between them, so a phone that is still starting is not slowed by a PC that waits for it. A list
//! the SIM card keeps a part of waits in the same way until the phone has got to the card, and what needs no card goes on
//! meanwhile. So does a list the phone refuses while it starts: it may not have got to it yet.
//!
//! A phone that goes back to a snapshot is read from there on: the lists that wait, and the one under way, are begun
//! anew ([`Tasks::restored`]). A delete, or a folder to make, ends there: it was meant for the phone as it was.
//!
//! The contacts of a phone that a question for them can restart are no job: they are read from its memory
//! ([`Tasks::memory`]), whoever has the cable. A phone that is writing them is looked at again shortly after.

use std::collections::VecDeque;
use std::time::Duration;

use ngfxe_media::names::display_name;
use ngfxe_pc::fbus::files::{At, Deleted, FOLDER, FileDone, FileRef, FolderDone};
use ngfxe_pc::fbus::personal::List;
use ngfxe_pc::job::{Job, JobError, Outcome};
use ngfxe_pc::virtual_pc::RESTORED;
use ngfxe_pc::{JobId, Transport, Update, fbus};
use ngfxe_phonet::store;

use super::flow::PcPort;
use crate::files::{self, FileHeld, FilesDeleted, FilesDeleting, FolderHeld, FolderMade, LeftOut};
use crate::personal::{NoSim, Personal, PersonalFound, PersonalList, PersonalRow, PersonalState, PersonalView, words};

/// How long a starting phone is asked again before its silence is an answer, of its own time.
const START: Duration = Duration::from_secs(120);
/// How long the cable is let go between two such requests.
pub(super) const BETWEEN: Duration = Duration::from_secs(2);
/// How long a phone that answers is given to get to its SIM card, of its own time: the phones take up to eight seconds.
const CARD: Duration = Duration::from_secs(30);
/// How long after its start a phone may refuse a list it gives later, of its own time: the phones answer from 0.3 s on, and
/// refuse their messages and calendar until 1.8 s at the latest. One that refuses a list after this gives it to no PC.
const YOUNG: Duration = Duration::from_secs(5);
/// How long after a look that found the phone writing its contacts its memory is looked at again, of its own time.
const LOOK_AGAIN: Duration = Duration::from_millis(250);
/// How long it is looked at so before what is there is no store at rest.
const WRITING: Duration = Duration::from_secs(20);

fn few(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Whether the phone refused the whole list.
fn refused(result: &Result<Outcome, JobError>) -> bool {
    matches!(result, Err(JobError::Fbus(fbus::Error::NotServed(_))))
}

/// One thing a delete takes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Goes {
    /// A file, or an app.
    File(FileHeld),
    /// A folder, with the files and the folders that were listed in it.
    Folder {
        folder: FolderHeld,
        files: Vec<FileHeld>,
        folders: Vec<FolderHeld>,
    },
}

impl Goes {
    /// `files` and `folders`, a folder with all of them that are in it.
    fn all(mut files: Vec<FileHeld>, mut folders: Vec<FolderHeld>) -> Vec<Goes> {
        // a folder comes before those in it
        folders.sort_by_key(|f| f.path.len());
        let mut whole = Vec::new();
        while !folders.is_empty() {
            let top = folders.remove(0);
            let inside = |card: bool, at: &[String]| card == top.card && at.starts_with(&top.path);
            let (within, rest) = files.into_iter().partition(|f| inside(f.card, &f.folder));
            let (inner, other) = folders.into_iter().partition(|f| inside(f.card, &f.path));
            (files, folders) = (rest, other);
            whole.push(Goes::Folder {
                folder: top,
                files: within,
                folders: inner,
            });
        }
        files.into_iter().map(Goes::File).chain(whole).collect()
    }

    /// Whether it goes in a job of its own: a person who stops never leaves half of it.
    const fn alone(&self) -> bool {
        match self {
            Goes::File(f) => f.app.is_some(),
            Goes::Folder { .. } => true,
        }
    }

    /// The PC engine's.
    fn chosen(&self) -> FileRef {
        match self {
            Goes::File(f) => ref_of(f),
            Goes::Folder { folder, files, folders } => folder_ref(folder, files, folders),
        }
    }

    /// Its name, as it may be shown.
    fn name(&self) -> String {
        match self {
            Goes::File(f) => f.app.as_ref().map_or_else(|| display_name(&f.name), |a| a.name.clone()),
            Goes::Folder { folder, .. } => display_name(folder.path.last().map_or("", String::as_str)),
        }
    }
}

/// How many of `all` one job deletes.
fn one_job(all: &[Goes]) -> usize {
    match all.iter().position(Goes::alone) {
        Some(0) => 1,
        Some(before) => before,
        None => all.len(),
    }
}

/// What a delete of `all` did, for people, after what it did before (`out`).
fn what_became(out: &mut FilesDeleted, all: &[Goes], d: &Deleted) {
    for (g, done) in all.iter().zip(&d.files) {
        let folder = matches!(g, Goes::Folder { .. });
        let why = match done {
            FileDone::Deleted => {
                let (n, of_folders) = match g {
                    Goes::File(_) => (1, 0),
                    Goes::Folder { files, folders, .. } => (files.len(), 1 + folders.len()),
                };
                out.files += few(n as u64);
                out.folders += few(of_folders as u64);
                continue;
            }
            FileDone::Gone => files::words::GONE,
            FileDone::Changed if folder => files::words::FOLDER_CHANGED,
            FileDone::Changed => files::words::CHANGED,
            FileDone::Refused(_) => files::words::REFUSED,
            FileDone::Part(_) => files::words::PART,
        };
        out.left_out.push(LeftOut::new(g.name(), why));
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

/// Where the file or folder `name` in `folder` is.
fn at(id: Option<u32>, card: bool, folder: &[String], name: &str) -> At {
    let folder: Vec<&str> = folder.iter().map(String::as_str).collect();
    match id {
        Some(id) => At::Id(id),
        None if card => At::on_card(&folder, name),
        None => At::path(&folder, name),
    }
}

/// The PC engine's folder, with those of `files` and `folders` that are in it.
fn folder_ref(f: &FolderHeld, files: &[FileHeld], folders: &[FolderHeld]) -> FileRef {
    let (name, above) = f
        .path
        .split_last()
        .map_or(("", &[][..]), |(n, above)| (n.as_str(), above));
    let theirs = files.iter().filter(|x| x.folder == f.path).map(ref_of);
    let inner = folders
        .iter()
        .filter(|x| x.path.split_last().is_some_and(|(_, above)| above == f.path))
        .map(|x| folder_ref(x, files, folders));
    FileRef {
        at: at(f.id, f.card, above, name),
        name: name.to_owned(),
        parent: None,
        store_type: Some(FOLDER),
        size: None,
        time: None,
        crc: None,
        holds: theirs.chain(inner).collect(),
    }
}

/// The PC engine's file.
fn ref_of(f: &FileHeld) -> FileRef {
    let inside = |x: &FileHeld| FileRef {
        parent: f.id,
        ..ref_of(x)
    };
    FileRef {
        at: at(f.id, f.card, &f.folder, &f.name),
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
    /// Files and folders deleted: those that are left to.
    Delete(Vec<Goes>),
    /// A folder of this name made in the folder.
    Make(FolderHeld, String),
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

/// The contacts, to be read from the phone's memory.
#[derive(Clone, Copy, Debug, Default)]
struct Look {
    /// When the phone was first found writing them, and when they are looked at again.
    writing: Option<(Duration, Duration)>,
}

/// What was asked for (module head).
#[derive(Debug, Default)]
pub struct Tasks {
    /// The phone's contacts are read from its memory, and never asked for.
    in_memory: bool,
    /// They are to be read there.
    look: Option<Look>,
    left: VecDeque<Waiting>,
    rows: Vec<PersonalRow>,
    /// The delete that waits or is under way, what it did so far, and whether the person stopped it inside an app.
    deleting: Option<FilesDeleting>,
    became: FilesDeleted,
    stops: bool,
    deleted: Vec<FilesDeleted>,
    made: Vec<FolderMade>,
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
    /// Nothing asked for yet, of a phone whose contacts are read from its memory (`in_memory`) or over its cable.
    #[must_use]
    pub fn new(in_memory: bool) -> Tasks {
        Tasks {
            in_memory,
            ..Tasks::default()
        }
    }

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
            let from_memory = self.in_memory && l == PersonalList::Contacts;
            let now = self.running.iter().filter_map(|r| r.task.as_ref());
            if now.chain(&self.left).any(|w| w.task == task) || (from_memory && self.look.is_some()) {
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
            if from_memory {
                self.look = Some(Look::default());
            } else {
                self.left.push_back(Waiting { task, card: None });
            }
        }
        self.changed = true;
    }

    /// Whether the part of the phone's flash that has its contacts is wanted at the phone's time `now`.
    #[must_use]
    pub fn wants_memory(&self, now: Duration) -> bool {
        let due = |l: Look| l.writing.is_none_or(|(_, again)| now >= again);
        self.look.is_some_and(due)
    }

    /// The part of the phone's flash that has its contacts (`flash`), as it was at the phone's time `now`: they are read.
    /// What the phone's log is told of it, never what a contact says.
    pub fn memory(&mut self, flash: &[u8], now: Duration) -> Option<String> {
        const LIST: PersonalList = PersonalList::Contacts;
        let look = self.look.as_mut()?;
        let read = store::contacts(flash);
        if read.is_none() {
            let (since, _) = *look.writing.get_or_insert((now, now));
            if now.saturating_sub(since) < WRITING {
                look.writing = Some((since, now + LOOK_AGAIN));
                return None;
            }
        }
        self.look = None;
        let Some((contacts, lost)) = read else {
            self.end(LIST, PersonalState::Failed, Some(words::UNREAD));
            return Some("its contacts can't be read from its memory".to_owned());
        };
        let n = few(contacts.len() as u64);
        self.found.push(PersonalFound {
            list: LIST,
            found: Personal {
                contacts: Some(contacts),
                ..Personal::default()
            },
            // the phone's own alone are there, and the card's it gives to no computer
            no_sim: Some(if self.card { NoSim::NotGiven } else { NoSim::Out }),
            lost,
        });
        if let Some(r) = self.row(LIST) {
            (r.done, r.total) = (n, n);
        }
        self.end(LIST, PersonalState::Ready, None);
        Some(format!(
            "contacts read from its memory: {n}, and {lost} that could not be read"
        ))
    }

    /// Makes a folder `name` in `into`.
    pub fn make(&mut self, into: FolderHeld, name: String) {
        if !files::plain(&name) {
            self.made.push(FolderMade::not(files::words::NOT_THERE));
            return;
        }
        self.anew();
        let task = Task::Make(into, name);
        self.left.push_back(Waiting { task, card: None });
    }

    /// Deletes `files` and `folders`, each only while it is what was listed, a folder with all of them that are in it. One
    /// delete at a time: another is refused in its answer.
    pub fn delete(&mut self, files: Vec<FileHeld>, folders: Vec<FolderHeld>) {
        if self.deleting.is_some() {
            self.deleted.push(FilesDeleted::ended(files::words::BUSY));
            return;
        }
        // a drive's top is no one's to delete, nor is a folder of the phone's own that it doesn't mark
        if folders
            .iter()
            .any(|f| f.path.is_empty() || files::predefined::unnamed(&f.path))
        {
            self.deleted.push(FilesDeleted::ended(files::words::OWN));
            return;
        }
        self.anew();
        self.deleting = Some(FilesDeleting {
            of: few((files.len() + folders.len()) as u64),
            ..FilesDeleting::default()
        });
        self.moved = true;
        let task = Task::Delete(Goes::all(files, folders));
        self.left.push_back(Waiting { task, card: None });
    }

    /// The person stopped the delete: the job to stop, where it runs. The file under way is done with first or not at all;
    /// an app or a folder that was begun is finished.
    pub fn stop_delete(&mut self) -> Option<JobId> {
        let waiting = self.left.len();
        self.left.retain(|w| !matches!(w.task, Task::Delete(_)));
        if self.left.len() < waiting {
            self.delete_ended(Some(files::words::STOPPED));
        }
        let r = self.running.as_ref()?;
        let Task::Delete(all) = &r.task.as_ref()?.task else {
            return None;
        };
        if r.started && all.first().is_some_and(Goes::alone) {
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
        self.look = None;
        self.changed = true;
        // a phone asked whether it is there for a list that is no longer wanted may be asked for a delete
        let wanted = |r: &&Running| match r.task.as_ref().map(|w| &w.task) {
            Some(Task::List(_)) => true,
            Some(Task::Delete(_) | Task::Make(..)) => false,
            None => self.left.is_empty(),
        };
        self.running.as_ref().filter(wanted).map(|r| r.id)
    }

    /// Whether something waits or is under way.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.left.is_empty() || self.look.is_some()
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
            Task::Make(..) => {}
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
                task: Task::Delete(all),
                ..
            }) => Job::FsDelete(all[..one_job(all)].iter().map(Goes::chosen).collect()),
            Some(Waiting {
                task: Task::Make(into, name),
                ..
            }) => Job::FsMakeFolder {
                into: Box::new(folder_ref(into, &[], &[])),
                name: name.clone(),
            },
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

    /// The phone went back to a snapshot, and its time with it. A job under way is stopped and says so itself.
    pub fn restored(&mut self) {
        if self.running.is_none() {
            self.went_back(None);
        }
    }

    /// The phone is as it was at another time, and no job runs any more; `cut`: the list that was being read. The lists
    /// asked for are read from the phone as it is now, begun anew: the moment one waited for may be long off. An idle PC
    /// hears of the snapshot with the first question after it, so a list may also have been asked for since. Where one of
    /// them was read before, the others would be another time's, and fail. What changes the phone ends.
    fn went_back(&mut self, cut: Option<PersonalList>) {
        let read = self.rows.iter().any(|r| r.state == PersonalState::Ready);
        let left = std::mem::take(&mut self.left);
        let first = cut.map(|l| Waiting {
            task: Task::List(l),
            card: None,
        });
        for w in first.into_iter().chain(left) {
            match w.task {
                Task::List(l) if self.anew_or_fails(l, read) => self.left.push_back(Waiting {
                    task: Task::List(l),
                    card: None,
                }),
                Task::List(_) => {}
                Task::Delete(_) => self.delete_ended(Some(words::RESTORED)),
                Task::Make(..) => self.made.push(FolderMade::not(words::RESTORED)),
            }
        }
        if self.look.take().is_some() && self.anew_or_fails(PersonalList::Contacts, read) {
            self.look = Some(Look::default());
        }
        (self.up, self.asked, self.again) = (false, None, None);
    }

    /// Whether `l` is read anew after a snapshot: not one the person stopped, nor where another was `read` before.
    fn anew_or_fails(&mut self, l: PersonalList, read: bool) -> bool {
        if read {
            self.end(l, PersonalState::Failed, Some(words::RESTORED));
            return false;
        }
        self.changed = true;
        let Some(r) = self.row(l).filter(|r| r.state != PersonalState::Stopped) else {
            return false;
        };
        *r = PersonalRow {
            list: l,
            state: PersonalState::Waiting,
            done: 0,
            total: 0,
            why: None,
        };
        true
    }

    /// Everything left fails: the lists for `list`, a delete or a folder to make for `delete`.
    fn fail_all(&mut self, list: &str, delete: &str) {
        for w in std::mem::take(&mut self.left) {
            match w.task {
                Task::List(l) => self.end(l, PersonalState::Failed, Some(list)),
                Task::Delete(_) => self.delete_ended(Some(delete)),
                Task::Make(..) => self.made.push(FolderMade::not(delete)),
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
                        task: Task::Delete(all),
                        ..
                    }) => self.deleted_ended(all, result),
                    Some(Waiting {
                        task: Task::Make(into, name),
                        ..
                    }) => self.make_ended(&into, &name, result),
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
            Err(JobError::Stopped(why)) if why == RESTORED => self.went_back(None),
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
            Err(JobError::Stopped(why)) if why == RESTORED => self.went_back(Some(l)),
            Err(JobError::Stopped(_)) => self.end(l, PersonalState::Stopped, None),
            _ => {
                self.end(l, PersonalState::Failed, Some(words::SILENT));
                self.silent();
            }
        }
    }

    /// The job that was to make the folder `name` in `into` ended.
    fn make_ended(&mut self, into: &FolderHeld, name: &str, result: &Result<Outcome, JobError>) {
        let made = match result {
            Ok(Outcome::FolderMade(FolderDone::Made)) => FolderMade {
                path: Some(format!("{}/{name}", into.path.join("/"))),
                error: None,
            },
            Ok(Outcome::FolderMade(FolderDone::Taken)) => FolderMade::taken(name),
            Ok(Outcome::FolderMade(FolderDone::Gone)) => FolderMade::not(files::words::INTO_GONE),
            Ok(_) => FolderMade::not(files::words::NOT_MADE),
            Err(JobError::Stopped(why)) if why == RESTORED => {
                self.went_back(None);
                FolderMade::not(words::RESTORED)
            }
            Err(JobError::Stopped(_)) => FolderMade::not(files::words::STOPPED),
            Err(_) => {
                self.silent();
                FolderMade::not(files::words::SILENT)
            }
        };
        self.made.push(made);
    }

    /// The job that deleted the first of `all` ended: the rest is the next one's.
    fn deleted_ended(&mut self, mut all: Vec<Goes>, result: &Result<Outcome, JobError>) {
        let why = match result {
            Ok(Outcome::Deleted(d)) => {
                let rest = all.split_off(one_job(&all));
                what_became(&mut self.became, &all, d);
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
                self.went_back(None);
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

    /// What became of the folders to make since the last call.
    pub fn take_made(&mut self) -> Vec<FolderMade> {
        core::mem::take(&mut self.made)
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
