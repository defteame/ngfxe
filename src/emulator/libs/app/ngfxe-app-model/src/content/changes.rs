// SPDX-License-Identifier: MPL-2.0

//! What a person changes in the folders of a running phone whose service shows its drives ([`ngfxe_pc::files`]), beside
//! what they install: a folder made, and files and folders deleted ([`Changes`]).
//!
//! A delete looks first, in a job of its own: a file that is gone or has another size since it was listed is left alone,
//! and a folder that holds anything the page did not show is left whole, with all there is in it. The delete goes after
//! it in one session, files first, then the folders from the innermost. The phone's own answer to each is what is said of
//! it. These jobs go between those of the install queue on the same link, so a program that waits for its person holds
//! nothing up.
//!
//! Of the phone's own memory only a person's folders are changed, and the ones the phone counts on stay
//! ([`crate::files::series60`]), whatever was asked for.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use ngfxe_content::{JobOptions, path_on};
use ngfxe_media::names::display_name;
use ngfxe_pc::files::{Entry, FileAnswer, FileStep, Service};
use ngfxe_pc::job::{Job, JobError, Outcome};
use ngfxe_pc::virtual_pc::RESTORED;
use ngfxe_pc::{JobId, Transport, Update};

use super::flow::PcPort;
use crate::files::{FileHeld, FilesDeleted, FilesDeleting, FolderHeld, FolderMade, LeftOut, plain, series60, words};
use crate::personal::words::{RESTORED as WENT_BACK, TOOL};

/// How long a job looks for the phone, of the phone's own time: it may still be starting.
const LOOKS: Duration = Duration::from_secs(60);

/// What a person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    /// A folder of this name made in the folder.
    Make { into: FolderHeld, name: String },
    /// The files and the folders deleted; a folder's own files and folders are among them.
    Delete {
        files: Vec<FileHeld>,
        folders: Vec<FolderHeld>,
    },
}

/// What the job under way does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Doing {
    /// Looks into the folder a new one goes into.
    Into { into: FolderHeld, name: String },
    /// Makes it.
    Makes { path: String },
    /// Looks into these folders before a delete.
    Looks {
        files: Vec<FileHeld>,
        folders: Vec<FolderHeld>,
        into: Vec<String>,
    },
    /// Deletes them: their names, as they are said, the files first.
    Deletes { names: Vec<String>, files: usize },
}

/// What was asked for (module head).
#[derive(Debug, Default)]
pub struct Changes {
    /// The link whose service shows the drives; `None`: the phone has none.
    on: Option<Transport>,
    /// The letter the phone has for its memory card's drive.
    drive: &'static str,
    left: VecDeque<Change>,
    running: Option<(JobId, Doing)>,
    /// The next job of the change under way.
    next: Option<(Doing, Vec<FileStep>)>,
    /// Work began since [`Changes::take_begun`].
    begun: bool,
    /// The phone took no notice of the USB cable for the job under way ([`Changes::unnoticed`]).
    unnoticed: bool,
    deleting: Option<FilesDeleting>,
    became: FilesDeleted,
    moved: bool,
    deleted: Vec<FilesDeleted>,
    made: Vec<FolderMade>,
}

/// Whether a phone's file system takes `a` and `b` for one name: it has no upper and lower case.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The folder a file is in, as a path with its drive: the memory card's is `drive`.
fn folder_of(drive: &str, f: &FileHeld) -> String {
    path_on(f.card.then_some(drive), &f.folder)
}

/// A folder as such a path.
fn path_of(drive: &str, f: &FolderHeld) -> String {
    path_on(f.card.then_some(drive), &f.path)
}

/// A folder's parent as one.
fn above(drive: &str, f: &FolderHeld) -> String {
    path_on(f.card.then_some(drive), f.path.split_last().map_or(&[], |(_, up)| up))
}

/// Whether something may be put into the folder `path` or deleted from it: on the memory card (`card`) into any.
fn open(card: bool, path: &[String]) -> bool {
    if card {
        path.iter().all(|f| plain(f))
    } else {
        series60::is_persons(path)
    }
}

/// Whether a person may delete all of `files` and `folders`.
fn theirs(files: &[FileHeld], folders: &[FolderHeld]) -> bool {
    files.iter().all(|f| open(f.card, &f.folder) && plain(&f.name))
        && folders
            .iter()
            .all(|f| open(f.card, &f.path) && !f.path.is_empty() && (f.card || !series60::stays(&f.path)))
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Changes {
    /// The changes over the link whose service shows the phone's drives, with the letter of its memory card's.
    #[must_use]
    pub fn over(by: Option<(Transport, &'static str)>) -> Changes {
        Changes {
            on: by.map(|(on, _)| on),
            drive: by.map_or("", |(_, drive)| drive),
            ..Changes::default()
        }
    }

    /// Whether the phone's folders are changed over a link of its.
    #[must_use]
    pub const fn there(&self) -> bool {
        self.on.is_some()
    }

    /// Whether that link is the USB cable, which is put in for the work.
    #[must_use]
    pub fn over_usb(&self) -> bool {
        self.on == Some(Transport::Usb)
    }

    /// Makes a folder `name` in `into`.
    pub fn make(&mut self, into: FolderHeld, name: String) {
        if !self.there() {
            self.made.push(FolderMade::not(words::NO_CABLE));
        } else if !open(into.card, &into.path) || !plain(&name) {
            self.made.push(FolderMade::not(words::NOT_THERE));
        } else {
            self.left.push_back(Change::Make { into, name });
        }
    }

    /// Deletes `files` and `folders`, each only while it is what was listed. One delete at a time: another is refused in its
    /// answer.
    pub fn delete(&mut self, files: Vec<FileHeld>, folders: Vec<FolderHeld>) {
        if self.deleting.is_some() {
            self.deleted.push(FilesDeleted::ended(words::BUSY));
            return;
        }
        if !theirs(&files, &folders) {
            self.deleted.push(FilesDeleted::ended(words::OWN));
            return;
        }
        self.deleting = Some(FilesDeleting {
            of: count(files.len() + folders.len()),
            ..FilesDeleting::default()
        });
        self.moved = true;
        self.left.push_back(Change::Delete { files, folders });
    }

    /// The person stopped the delete: the job to stop, where it runs. The file under way is done with first or not at all.
    pub fn stop_delete(&mut self) -> Option<(Transport, JobId)> {
        let before = self.left.len();
        self.left.retain(|c| !matches!(c, Change::Delete { .. }));
        let looked = self.next.take_if(|(d, _)| matches!(d, Doing::Deletes { .. }));
        if self.left.len() < before || looked.is_some() {
            self.ended(Some(words::STOPPED));
            return None;
        }
        let (id, doing) = self.running.as_ref()?;
        let deletes = matches!(doing, Doing::Looks { .. } | Doing::Deletes { .. });
        self.on.filter(|_| deletes).map(|on| (on, *id))
    }

    /// Whether something waits or is under way.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.next.is_some() || !self.left.is_empty()
    }

    /// Whether work began since the last call.
    pub fn take_begun(&mut self) -> bool {
        core::mem::take(&mut self.begun)
    }

    /// Runs what comes next; returns the job it queued.
    pub fn pump(&mut self, port: &mut dyn PcPort) -> Option<(Transport, JobId)> {
        let on = self.on?;
        if self.running.is_some() {
            return None;
        }
        if self.next.is_none() {
            let first = self.left.pop_front()?;
            self.next = Some(first.first(self.drive));
            self.begun = true;
        }
        let (doing, steps) = self.next.take()?;
        let job = Job::Files {
            on,
            service: Service::PcSuite,
            steps,
            obex_max: JobOptions::default().obex_max,
            timeout: LOOKS,
        };
        match port.run(job) {
            Ok(id) => {
                self.unnoticed = false;
                self.running = Some((id, doing));
                Some((on, id))
            }
            // no such link, the one thing a port refuses these jobs for
            Err(_) => {
                self.failed(&doing, words::NO_CABLE);
                None
            }
        }
    }

    /// The phone took no notice of the USB cable though it went in again, and may be asking its person something first: a
    /// change whose first look at the phone waits says so, and once more where it ends for it.
    pub fn unnoticed(&mut self) {
        if let Some((_, Doing::Into { .. } | Doing::Looks { .. })) = self.running {
            self.unnoticed = true;
            self.waits(Some(words::FIRST));
        }
    }

    /// The change `doing` ended for `why`.
    fn failed(&mut self, doing: &Doing, why: &str) {
        match doing {
            Doing::Into { .. } | Doing::Makes { .. } => self.made.push(FolderMade::not(why)),
            Doing::Looks { .. } | Doing::Deletes { .. } => self.ended(Some(why)),
        }
    }

    /// The delete ended, before its end for `why`.
    fn ended(&mut self, why: Option<&str>) {
        (self.deleting, self.moved) = (None, false);
        // what was deleted in a time the phone left is there again
        if why == Some(WENT_BACK) {
            self.became = FilesDeleted::default();
        }
        self.deleted.push(FilesDeleted {
            error: why.map(str::to_owned),
            ..core::mem::take(&mut self.became)
        });
    }

    /// The phone went back to a snapshot: what waits was asked of another time. A job under way is stopped and says so itself.
    pub fn restored(&mut self) {
        if self.running.is_some() {
            return;
        }
        if let Some((doing, _)) = self.next.take() {
            self.failed(&doing, WENT_BACK);
        }
        for c in core::mem::take(&mut self.left) {
            self.failed(&c.first(self.drive).0, WENT_BACK);
        }
    }

    /// The delete waits for `why`.
    fn waits(&mut self, why: Option<&str>) {
        if let Some(d) = self.deleting.as_mut()
            && d.why.as_deref() != why
        {
            d.why = why.map(str::to_owned);
            self.moved = true;
        }
    }

    /// A job's update from the virtual PC on `link` (the others' are not these).
    pub fn update(&mut self, link: Transport, u: &Update) {
        let Some((id, doing)) = self.running.as_ref().filter(|_| self.on == Some(link)) else {
            return;
        };
        let id = *id;
        match u {
            Update::Note { id: i, text } if *i == id && text.starts_with("waiting") => self.waits(Some(TOOL)),
            Update::Counted { id: i, done, .. } if *i == id => {
                let deletes = matches!(doing, Doing::Deletes { .. });
                self.waits(None);
                if let Some(d) = self.deleting.as_mut().filter(|_| deletes) {
                    d.done = self.became.dealt_with().saturating_add(count(*done as usize));
                    self.moved = true;
                }
            }
            Update::Finished { id: i, result } if *i == id => {
                if let Some((_, doing)) = self.running.take() {
                    self.finished(doing, result);
                }
            }
            _ => {}
        }
    }

    fn finished(&mut self, doing: Doing, result: &Result<Outcome, JobError>) {
        let answers = match result {
            Ok(Outcome::Files(a)) => a,
            Err(JobError::Stopped(why)) if why == RESTORED => {
                self.failed(&doing, WENT_BACK);
                self.restored();
                return;
            }
            Err(JobError::Stopped(_)) => return self.failed(&doing, words::STOPPED),
            _ if self.unnoticed => return self.failed(&doing, words::UNNOTICED),
            _ => return self.failed(&doing, words::SILENT),
        };
        match doing {
            Doing::Into { into, name } => {
                let there =
                    |a: &FileAnswer| matches!(a, FileAnswer::Entries(e) if e.iter().any(|e| same(&e.name, &name)));
                if answers.first().is_some_and(there) {
                    self.made.push(FolderMade::taken(&name));
                    return;
                }
                let mut at = into;
                at.path.push(name);
                let path = path_of(self.drive, &at);
                let made = at.path.join("/");
                self.next = Some((Doing::Makes { path: made }, vec![FileStep::MakeFolder { path }]));
            }
            Doing::Makes { path } => self.made.push(match answers.first() {
                Some(FileAnswer::Done) => FolderMade {
                    path: Some(path),
                    error: None,
                },
                _ => FolderMade::not(words::NOT_MADE),
            }),
            Doing::Looks { files, folders, into } => self.looked(files, folders, &into, answers),
            Doing::Deletes { names, files } => {
                for (k, (name, a)) in names.into_iter().zip(answers).enumerate() {
                    let why = match a {
                        FileAnswer::Done if k < files => {
                            self.became.files += 1;
                            continue;
                        }
                        FileAnswer::Done => {
                            self.became.folders += 1;
                            continue;
                        }
                        FileAnswer::InUse => words::IN_USE,
                        FileAnswer::Refused { code, .. } if code & 0x7F == 0x44 => words::GONE,
                        _ => words::REFUSED,
                    };
                    self.became.left_out.push(LeftOut::new(name, why));
                }
                self.ended(None);
            }
        }
    }

    /// What the folders hold now: what is still as it was listed is deleted next.
    fn looked(&mut self, files: Vec<FileHeld>, folders: Vec<FolderHeld>, into: &[String], answers: &[FileAnswer]) {
        let drive = self.drive;
        let holds: BTreeMap<&str, &[Entry]> = into
            .iter()
            .zip(answers)
            .filter_map(|(at, a)| match a {
                FileAnswer::Entries(e) => Some((at.as_str(), &e[..])),
                _ => None,
            })
            .collect();
        let entry = |at: &str, name: &str| holds.get(at).and_then(|e| e.iter().find(|e| same(&e.name, name)));
        // a folder is deleted while it holds what the page showed of it, and no less
        let shown = |at: &str, e: &Entry| {
            if e.folder {
                folders
                    .iter()
                    .any(|f| above(drive, f) == at && f.path.last().is_some_and(|n| same(n, &e.name)))
            } else {
                files
                    .iter()
                    .any(|f| folder_of(drive, f) == at && same(&f.name, &e.name))
            }
        };
        let other = folders.iter().any(|f| {
            let at = path_of(drive, f);
            holds.get(at.as_str()).is_some_and(|e| e.iter().any(|e| !shown(&at, e)))
        });
        if other {
            return self.ended(Some(words::FOLDER_CHANGED));
        }
        let (mut names, mut steps) = (Vec::new(), Vec::new());
        for f in &files {
            let at = folder_of(drive, f);
            let why = match entry(&at, &f.name) {
                None => words::GONE,
                Some(e) if e.folder => words::CHANGED,
                Some(e) if f.size.zip(e.size).is_some_and(|(was, is)| u64::from(was) != is) => words::CHANGED,
                Some(_) => {
                    names.push(display_name(&f.name));
                    steps.push(FileStep::Delete {
                        path: format!("{at}\\{}", f.name),
                    });
                    continue;
                }
            };
            self.became.left_out.push(LeftOut::new(display_name(&f.name), why));
        }
        // a folder goes with all that was listed, or not at all
        if !folders.is_empty() && self.became.left_out.iter().any(|l| l.why == words::CHANGED) {
            self.became = FilesDeleted::default();
            return self.ended(Some(words::FOLDER_CHANGED));
        }
        let mut inner: Vec<&FolderHeld> = folders.iter().collect();
        inner.sort_by_key(|f| core::cmp::Reverse(f.path.len()));
        let deleted = names.len();
        for f in inner {
            let name = f.path.last().cloned().unwrap_or_default();
            if entry(&above(drive, f), &name).is_none() {
                self.became
                    .left_out
                    .push(LeftOut::new(display_name(&name), words::GONE));
                continue;
            }
            names.push(display_name(&name));
            steps.push(FileStep::RemoveFolder {
                path: path_of(drive, f),
            });
        }
        if steps.is_empty() {
            return self.ended(None);
        }
        self.next = Some((Doing::Deletes { names, files: deleted }, steps));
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
}

impl Change {
    /// The change's first job; `drive` is the memory card's.
    fn first(self, drive: &str) -> (Doing, Vec<FileStep>) {
        let list = |path: &String| FileStep::List { path: path.clone() };
        match self {
            Change::Make { into, name } => {
                let at = path_of(drive, &into);
                (Doing::Into { into, name }, vec![list(&at)])
            }
            Change::Delete { files, folders } => {
                let mut into: Vec<String> = files.iter().map(|f| folder_of(drive, f)).collect();
                into.extend(folders.iter().map(|f| above(drive, f)));
                into.extend(folders.iter().map(|f| path_of(drive, f)));
                into.sort();
                into.dedup();
                let steps = into.iter().map(list).collect();
                (Doing::Looks { files, folders, into }, steps)
            }
        }
    }
}
