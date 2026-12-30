// SPDX-License-Identifier: MPL-2.0

//! An install plan carried out as the virtual PC's jobs (`ngfxe_pc::job`, `docs/architecture/apps.md#content-install`):
//! [`Install`] turns a plan's [`PcOp`]s into the [`Job`]s a PC runs on the phone's link one at a time, each built from
//! the answers to the ones before (a file-system put needs the ids the phone gives the folder and the files it makes),
//! and judges every answer, reporting a refusal in the phone's words. It is sans-IO like the engines:
//! [`Install::start`] gives the first [`Next`], and each job's result, handed to [`Install::next`], gives the one
//! after, until the content is installed or stopped.
//!
//! | The plan's operations | The jobs |
//! |---|---|
//! | [`PcOp::FsCheckFolder`], [`PcOp::FsNeedSpace`] | one [`Job::Script`]: the folder's details `0x14` (its name, and a folder), drive 1's free bytes `0x22` (at least the plan's bytes) |
//! | [`PcOp::FsMakeFolder`] | a script: the folder made, `0x04` (the id the phone answers, kept) |
//! | [`PcOp::FsWriteFile`] | a script: an empty file, `0x02` (its id kept); then a script: writes `0x0C` of the plan's chunk at rising offsets, then the file's CRC `0x42`, equal to [`PlanFile::fs_crc`] — its progress, the file's bytes |
//! | [`PcOp::FsPathCheckFolder`], [`PcOp::FsPathFree`] (by path) | in the checks' script: the folder's entry `0x68` (its name), the file's `0x68` (none) |
//! | [`PcOp::FsPathWriteFile`] (by path) | a script: the file made, `0x72` (its handle kept); then a script: writes `0x58` of the plan's chunk, the close `0x74`, and the file's entry `0x68`, its size the file's — its progress, the file's bytes |
//! | a write the phone refuses, or keeps otherwise than it was sent | [`Job::FsDelete`]: what the install made so far, the last first, each only while it is still what it made: its name, its folder, its type and the bytes the phone said it holds; then the refusal |
//! | [`PcOp::PhonebookWrite`] | [`Job::ReadPhonebook`], ten locations at a time, to the first empty one; [`Job::WritePhonebook`] there |
//! | [`PcOp::PcSuiteFile`] | [`Job::Files`] with PC Suite's service, one step in each ([`crate::drive`]): the drives, the folder's entries, the file, its opening, then the entries again or the file's delete |
//! | [`PcOp::ObexConnect`] (the inbox), [`PcOp::ObexPut`], [`PcOp::ObexDisconnect`] | [`Job::ObexPush`]: the name, the MIME type, the bytes |
//! | [`PcOp::ObexConnect`] (folder browsing), [`PcOp::ObexSetPath`]…, [`PcOp::ObexPut`]…, [`PcOp::ObexDisconnect`] | [`Job::FolderPut`] ([`FolderPut`]): down the aliases, the folder made, each file put |
//!
//! A script's request is a Phonet message of the file system's resource `0x6D` ([`ngfxe_phonet::fs`]'s bytes); the
//! answer it waits for is the next message id, or the resource's refusal [`phonet::REFUSED`], for
//! [`JobOptions::patience`]. Each job is a new gnokii session (`ngfxe_pc::job`): only the ids kept here pass from one
//! job to the next. The file system's messages, the inbox, folder browsing and the phonebook were measured \[C\].
//!
//! Folder browsing is PC Suite's file-transfer service (measured \[C\]): `ngfxe-pc`'s [`Job::FolderPut`], the IrDA
//! session of [`Job::ObexPush`] with a CONNECT to the Folder Browsing service
//! ([`ngfxe_pc::obex::FOLDER_BROWSING`]), SETPATH down the phone's aliases, SETPATH making the suite's folder, a
//! PUT of each file, DISCONNECT (`ngfxe_pc::irda::session`'s docs give the bytes). The phone shows and asks nothing;
//! its refusal is an OBEX response code, reported here in words ([`obex::response_words`]). [`Install::next`]
//! takes the job as done when every file was put.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_media::personal::When;
use ngfxe_pc::Transport as On;
use ngfxe_pc::error::{Error, Trouble};
use ngfxe_pc::fbus::Memory;
use ngfxe_pc::fbus::files::{At, Deleted, FileDone, FileRef};
use ngfxe_pc::fbus::seq::{Script, Step as Request};
use ngfxe_pc::files::{FileAnswer, FileStep, Service};
/// The folder-browsing put a plan's folder-browsing route becomes (`ngfxe-pc`'s).
pub use ngfxe_pc::job::FolderPut;
use ngfxe_pc::job::{Job, JobError, Outcome};
use ngfxe_pc::obex;

use ngfxe_bytes::hex::HexSpaced;
use ngfxe_desc::content::{InstallRecipe, Transport};

use crate::drive::{DrivePut, Then};
use crate::plan::{FsRef, InstallPlan, ObexTarget, PcOp, PlanFile};
use crate::why::Why;
use ngfxe_phonet::fs::{self as phonet, Answer, FsTime};

/// What to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Run the job on the link it names ([`Job::transport`]); hand its result to [`Install::next`].
    Run(Job),
    /// Nothing until the person says what becomes of the file of this name that the phone has ([`Install::named`]).
    Taken(String),
    /// The phone's installer asks its person. Whether they are done is looked at now and then ([`Install::look`]).
    Person,
    /// The phone does not take the last job's step yet. It is asked again after a while ([`Install::look`]).
    Later,
    /// Done: where the content is, and what the person does on the phone now.
    Done(String),
    /// Stopped: why, in the phone's words ([`Install::why`] is the kind of it). What was written of it was taken off the
    /// phone again, where the phone still answered and has it as it was written ([`Install::left`]).
    Stopped(String),
}

/// How the jobs are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobOptions {
    /// How long a file-system request waits for its answer (\[S\]: gnokii's 10 s; a 4,096-byte write takes under 1 s
    /// at the cable's pace \[C\]).
    pub patience: Duration,
    /// How long an infrared job looks for the phone (\[S\]: the virtual PC's trial's 30 s).
    pub discover: Duration,
    /// OBEX packets no larger than this (the phone's own limit applies: 1,024 by folder browsing).
    pub obex_max: usize,
    /// The phonebook a card goes to (the phone's own: gnokii's write, as measured).
    pub memory: Memory,
    /// The time written into the files made (`None`: none, as the phone's own folders).
    pub time: Option<FsTime>,
    /// When the person's file was last changed (UTC), for a phone that is told so with the file: one whose drives a PC
    /// reaches.
    pub modified: Option<When>,
}

impl Default for JobOptions {
    fn default() -> Self {
        JobOptions {
            patience: Duration::from_secs(10),
            discover: Duration::from_secs(30),
            obex_max: 65_535,
            memory: Memory::Phone,
            time: None,
            modified: None,
        }
    }
}

/// How many phonebook locations one read asks for (\[S\]).
pub const PHONEBOOK_BATCH: u16 = 10;

/// The job whose result is awaited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// The checks of the next `n` operations.
    Checks(usize),
    /// A folder made, for the slot.
    Folder(u8),
    /// A file made, empty.
    File,
    /// A file's writes and its CRC: the plan's file.
    Filled(usize),
    /// By path: a file opened, made.
    Opened,
    /// By path: a file's writes, its close and its entry: the plan's file.
    PathFilled(usize),
    /// The phonebook's locations `first..=last` read.
    Read(u16, u16),
    /// The phonebook entry written.
    Written,
    /// What a stopped install wrote, deleted.
    Cleaned,
    /// A cancelled install's file cut short, measured (by path closed first): the plan's file.
    Measured(usize),
    /// A step of a file's way onto a drive.
    Drive,
    /// What a stopped one of these wrote, deleted.
    Undone,
    /// An OBEX job: the operations it carried, the files it puts.
    Obex {
        /// The plan's operations the job carries.
        ops: usize,
        /// The files it puts.
        files: usize,
    },
}

/// An install under way.
#[derive(Clone, Debug)]
pub struct Install {
    plan: InstallPlan,
    opts: JobOptions,
    /// The operation being carried out.
    k: usize,
    /// The job whose result is awaited.
    wait: Option<Wait>,
    /// What that job does (a failure says it).
    doing: String,
    /// The folders made, by slot.
    made: Vec<Option<u32>>,
    /// The file made and not yet written.
    file: Option<u32>,
    /// By path: the handle of the file made and not yet written.
    handle: Option<[u8; 6]>,
    /// The file on its way onto a drive.
    drive: Option<DrivePut>,
    /// What was made on the phone, in order, as the phone has it: deleted again when the install stops half way.
    wrote: Vec<FileRef>,
    /// Why it stops, while what it wrote is being deleted.
    stops: Option<String>,
    /// The kind of it, and whether something written is still on the phone.
    why: Why,
    left: bool,
    /// The person cancelled it ([`Install::cancel`]).
    cancelled: bool,
    /// What the clean-up asked the phone to delete, in its order.
    cleaning: Vec<FileRef>,
    /// The file a cancel cut short, measured.
    short: Option<String>,
    /// A file or folder whose making a cancel cut short, by number: whether the phone made it is not known.
    maybe: Option<String>,
    /// The next phonebook location to read, and the empty one found.
    read_from: u16,
    location: Option<u16>,
    started: bool,
    end: Option<Next>,
}

impl Install {
    /// An install of `plan` with jobs made as `opts` says.
    #[must_use]
    pub fn new(plan: InstallPlan, opts: JobOptions) -> Install {
        Install {
            plan,
            opts,
            k: 0,
            wait: None,
            doing: String::new(),
            made: Vec::new(),
            file: None,
            handle: None,
            drive: None,
            wrote: Vec::new(),
            stops: None,
            why: Why::Other,
            left: false,
            cancelled: false,
            cleaning: Vec::new(),
            short: None,
            maybe: None,
            read_from: 1,
            location: None,
            started: false,
            end: None,
        }
    }

    /// The plan.
    #[must_use]
    pub fn plan(&self) -> &InstallPlan {
        &self.plan
    }

    /// Whether it ended.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.end.is_some()
    }

    /// Why it stopped, once it has ([`Next::Stopped`]).
    #[must_use]
    pub fn why(&self) -> Why {
        self.why
    }

    /// Whether something it wrote is known to be on the phone still, once it stopped.
    #[must_use]
    pub fn left(&self) -> bool {
        self.left
    }

    /// The first job (once; again, the end if it ended, else a refusal to start twice, nothing changed).
    pub fn start(&mut self) -> Next {
        if let Some(end) = &self.end {
            return end.clone();
        }
        if self.started {
            return Next::Stopped(String::from(
                "the install has started: each job's result goes to next()",
            ));
        }
        self.started = true;
        self.advance()
    }

    /// The job after the one whose `result` this is (after the end, the end again).
    pub fn next(&mut self, result: &Result<Outcome, JobError>) -> Next {
        if let Some(end) = &self.end {
            return end.clone();
        }
        if self.drive.is_some() {
            return self.driven(result);
        }
        if self.wait == Some(Wait::Cleaned) {
            // deleted or not: the install stops for what stopped it; a cancelled one says what the phone keeps
            let why = self.stops.take().unwrap_or_default();
            let why = if self.cancelled { self.kept(result) } else { why };
            self.left = !self.still(result).is_empty();
            return self.finish(Next::Stopped(why));
        }
        if let Some(Wait::Measured(file)) = self.wait {
            self.wait = None;
            self.measured(file, result);
            return Next::Run(self.clean_up());
        }
        let at = self.wait;
        match self.judge(result) {
            Ok(()) => self.advance(),
            // a phone that answered takes back what was written: a file cut short would stand in the Gallery, and a
            // suite's folder in the way of the next try
            Err(why) if result.is_ok() && !self.wrote.is_empty() => {
                self.stops = Some(why);
                Next::Run(self.clean_up())
            }
            // the USB cable came out on the way. The FBUS cable is in its place at once, and over it the phone gives up what
            // it has
            Err(why)
                if self.plan.transport == Transport::Fbus
                    && matches!(result, Err(JobError::Link(_)))
                    && (!self.wrote.is_empty() || at == Some(Wait::Opened)) =>
            {
                self.why = Why::Stopped;
                self.stops = Some(why);
                self.take_off(at)
            }
            Err(why) => {
                // a phone back at a snapshot may never have had it
                self.left = !self.wrote.is_empty() && !matches!(result, Err(JobError::Stopped(_)));
                self.finish(Next::Stopped(why))
            }
        }
    }

    /// The person said what becomes of the name the phone has ([`Next::Taken`]): its file replaced, or this one under a
    /// name with a number.
    pub fn named(&mut self, replace: bool) -> Next {
        match &mut self.drive {
            Some(d) if self.wait.is_none() && self.end.is_none() && !d.given() => {
                d.named(replace);
                Next::Run(self.drive_job())
            }
            _ => self.look(),
        }
    }

    /// The job after a while: whether the phone's person is done with its installer ([`Next::Person`]), or the step that the
    /// phone did not take yet ([`Next::Later`]).
    pub fn look(&mut self) -> Next {
        match (&self.end, &self.drive, self.wait) {
            (Some(end), ..) => end.clone(),
            (None, Some(_), None) => Next::Run(self.drive_job()),
            _ => Next::Person,
        }
    }

    /// Whether the phone's installer may not have the file yet that the phone was told to open: a look ([`Install::look`])
    /// would take it away. A phone that deletes the file by itself is looked at at any time.
    #[must_use]
    pub fn starts(&self) -> bool {
        self.drive.as_ref().is_some_and(DrivePut::starts)
    }

    /// Whether the phone's installer is still up with another program and waits for its person: the phone opens this one only
    /// then.
    #[must_use]
    pub fn queues(&self) -> bool {
        self.drive.as_ref().is_some_and(DrivePut::queues)
    }

    /// The job that deletes the file its installer was given and did not install; `None` where nothing is known to be left.
    #[must_use]
    pub fn leftover(&self) -> Option<Job> {
        let d = self.drive.as_ref().filter(|d| d.given())?;
        Some(self.files(d.undo()?))
    }

    /// Whether all that is known at its end is that the phone was given it: what goes into an Inbox, and a program whose
    /// opened file stays, which its installer is done with then.
    #[must_use]
    pub fn hands_over(&self) -> bool {
        let stays = |o: &PcOp| {
            matches!(
                o,
                PcOp::PcSuiteFile {
                    open: true,
                    stays: true,
                    ..
                }
            )
        };
        matches!(self.plan.recipe, InstallRecipe::ObexInbox { .. }) || self.plan.ops.iter().any(stays)
    }

    /// Whether a progress to `whole` bytes in all is of the plan's bytes; the PC tells that of a list it fetches too.
    #[must_use]
    pub fn sends(&self, whole: u64) -> bool {
        self.drive.as_ref().is_none_or(|d| d.sends(whole))
    }

    /// Whether the job under way, its first, never reached the phone where it ends with `e`: the phone has nothing of the
    /// plan, and its person was shown nothing. An error that may come later too, with the file on its way, doesn't say so.
    #[must_use]
    pub fn unmet(&self, e: &JobError) -> bool {
        match e {
            JobError::Irda(Error::NotFound(_))
            | JobError::Link(Error::Bluetooth(Trouble::NotFound | Trouble::NotTaken)) => true,
            JobError::Link(Error::Timeout(_)) => self.drive.as_ref().is_some_and(DrivePut::looks),
            _ => false,
        }
    }

    /// Steps with PC Suite's service.
    fn files(&self, steps: Vec<FileStep>) -> Job {
        Job::Files {
            on: self.on(),
            service: Service::PcSuite,
            steps,
            obex_max: self.opts.obex_max,
            timeout: self.opts.discover,
        }
    }

    /// The link the plan goes by.
    const fn on(&self) -> On {
        match self.plan.transport {
            Transport::Fbus => On::Fbus,
            Transport::Irda => On::Irda,
            Transport::Bluetooth => On::Bluetooth,
            Transport::Usb => On::Usb,
        }
    }

    /// The next step of the file's way onto its drive.
    fn drive_job(&mut self) -> Job {
        let bytes = self.plan.files.first().map(|f| f.bytes.as_slice()).unwrap_or_default();
        let steps = self.drive.as_mut().map(|d| d.steps(bytes)).unwrap_or_default();
        self.wait = Some(Wait::Drive);
        self.files(steps)
    }

    /// A step's `result` taken.
    fn driven(&mut self, result: &Result<Outcome, JobError>) -> Next {
        let undone = self.wait.take() == Some(Wait::Undone);
        let Some(d) = self.drive.as_mut() else {
            return Next::Person;
        };
        if undone {
            // by the phone's word on the delete; without one, a file it had whole
            self.left = match result {
                Ok(Outcome::Files(a)) => match a.first() {
                    Some(FileAnswer::Done) => false,
                    // the phone has none of that name (OBEX's Not Found)
                    Some(FileAnswer::Refused { code, .. }) => code & 0x7F != 0x44,
                    Some(_) => true,
                    None => d.whole(),
                },
                Err(JobError::Stopped(_)) => false,
                _ => d.whole(),
            };
            let mut why = self.stops.take().unwrap_or_default();
            if self.cancelled && self.left {
                why = format!("{} is still on the phone: delete it in Phone content", d.name());
            }
            return self.finish(Next::Stopped(why));
        }
        let answers = match result {
            Ok(Outcome::Files(a)) => a.as_slice(),
            Ok(_) => &[],
            // its person is at it, and the phone may be too busy for the PC; its going back to a snapshot ends it
            Err(e) if d.given() && !matches!(e, JobError::Stopped(_)) => return Next::Person,
            Err(e) => {
                self.why = Why::of(e);
                self.left = d.whole() && !matches!(e, JobError::Stopped(_));
                let mut why = format!("{}: {e}", d.doing());
                // all of it was sent, and nothing asks its person to install it
                if self.left && matches!(self.why, Why::NoAnswer | Why::Stopped) {
                    self.why = Why::Other;
                    why = format!("the phone stopped answering before it opened {}", d.name());
                }
                return self.finish(Next::Stopped(why));
            }
        };
        match d.take(answers) {
            Ok(Then::Job) => Next::Run(self.drive_job()),
            Ok(Then::Taken(name)) => Next::Taken(name),
            Ok(Then::Person) => Next::Person,
            Ok(Then::Later) => Next::Later,
            Ok(Then::Done) => {
                self.k += 1;
                self.advance()
            }
            Err((why, words)) => {
                self.why = why;
                let undo = d.undo();
                self.take_back(undo, words)
            }
        }
    }

    /// Stops the way onto a drive for `why`, what it wrote deleted first.
    fn take_back(&mut self, undo: Option<Vec<FileStep>>, why: String) -> Next {
        let Some(steps) = undo else {
            return self.finish(Next::Stopped(why));
        };
        self.stops = Some(why);
        self.wait = Some(Wait::Undone);
        Next::Run(self.files(steps))
    }

    /// The job that deletes what was made, the last first.
    fn clean_up(&mut self) -> Job {
        self.wait = Some(Wait::Cleaned);
        self.doing = String::from("deleting what was written");
        let mut made = core::mem::take(&mut self.wrote);
        made.reverse();
        self.cleaning.clone_from(&made);
        Job::FsDelete(made)
    }

    /// The person cancelled the install, the job under way stopped first (its result is not handed to
    /// [`Install::next`]): what was written is taken off the phone, as for a refusal. Each job's result goes to
    /// [`Install::next`]. It ends [`Next::Stopped`] with what the phone still keeps of it in words, empty where it keeps
    /// nothing.
    pub fn cancel(&mut self) -> Next {
        if let Some(end) = &self.end {
            return end.clone();
        }
        self.cancelled = true;
        if let Some(d) = &self.drive {
            let undo = d.undo();
            return self.take_back(undo, String::new());
        }
        self.stops = Some(String::new());
        let wait = self.wait.take();
        self.maybe = match (wait, self.plan.ops.get(self.k)) {
            (Some(Wait::File), Some(PcOp::FsWriteFile { file, .. })) => {
                self.plan.files.get(*file).map(|f| f.name.clone())
            }
            (Some(Wait::Folder(_)), Some(PcOp::FsMakeFolder { name, .. })) => Some(name.clone()),
            _ => None,
        };
        self.take_off(wait)
    }

    /// Takes what was written off the phone after the job that awaited `wait` ended half way. A file cut short is measured
    /// first (by path closed, then its entry read; by number its details), so the delete knows it as the phone holds it,
    /// the first bytes of the plan's file, and deletes it only while it is that. By path a file stays open in the phone
    /// after its cable came out, and an open one is not deleted \[C:run: the 6230\].
    fn take_off(&mut self, wait: Option<Wait>) -> Next {
        // a file being made when the job stopped may be there, empty: by path it is known by its place
        if wait == Some(Wait::Opened)
            && let Some(PcOp::FsPathWriteFile { path, .. }) = self.plan.ops.get(self.k)
        {
            let (path, name) = (path.clone(), path.rsplit('\\').next().unwrap_or_default().to_owned());
            self.made(At::Path(path), &name, None, None);
        }
        if self.wrote.is_empty() {
            let why = self.kept(&Ok(Outcome::Deleted(Deleted { files: Vec::new() })));
            return self.finish(Next::Stopped(why));
        }
        let measure = match (wait, self.file, self.handle, self.plan.ops.get(self.k)) {
            (Some(Wait::Filled(file)), Some(id), _, _) => Some((
                file,
                alloc::vec![self.request(String::from("measure what was written"), phonet::details(id), 0)],
            )),
            (Some(Wait::PathFilled(file)), _, Some(h), Some(PcOp::FsPathWriteFile { path, .. })) => Some((
                file,
                alloc::vec![
                    self.request(String::from("close what was written"), phonet::close(h), 0),
                    self.request(String::from("measure what was written"), phonet::list(path), 0),
                ],
            )),
            _ => None,
        };
        let job = match measure {
            Some((file, steps)) => self.script(
                Wait::Measured(file),
                String::from("measuring what was written"),
                steps,
                0,
            ),
            None => self.clean_up(),
        };
        Next::Run(job)
    }

    /// Whether the job awaited takes back what was written: stopped, it would leave that on the phone.
    #[must_use]
    pub fn cleaning(&self) -> bool {
        matches!(self.wait, Some(Wait::Cleaned | Wait::Measured(_) | Wait::Undone))
    }

    /// The file being written when the install was cancelled, as the phone holds it now (`result`: the measure's
    /// answers): its size, and the checksum of the plan's bytes up to it. Not measured, it stays as it was made, deleted
    /// only while it is empty.
    fn measured(&mut self, file: usize, result: &Result<Outcome, JobError>) {
        let size = match result {
            Ok(Outcome::Script(s)) => match s.answers.last().and_then(|e| phonet::answer(&e.payload)) {
                Some(Answer::Details { result: 1, size, .. } | Answer::Listed { result: 0, size, .. }) => Some(size),
                _ => None,
            },
            _ => None,
        };
        let bytes = self
            .plan
            .files
            .get(file)
            .map(|f| f.bytes.as_slice())
            .unwrap_or_default();
        let (Some(size), Some(f)) = (size, self.wrote.last_mut()) else {
            return;
        };
        let Some(there) = bytes.get(..size as usize) else {
            return;
        };
        f.size = Some(size);
        f.crc = (!there.is_empty()).then(|| phonet::fs_crc16(there));
        if there.len() < bytes.len() {
            self.short = Some(f.name.clone());
        }
    }

    /// What the clean-up's `result` leaves on the phone.
    fn still(&self, result: &Result<Outcome, JobError>) -> Vec<&FileRef> {
        match result {
            Ok(Outcome::Deleted(d)) => self
                .cleaning
                .iter()
                .zip(&d.files)
                .filter(|(_, done)| !matches!(done, FileDone::Deleted | FileDone::Gone))
                .map(|(f, _)| f)
                .collect(),
            // back at a snapshot, the phone may never have had them
            Err(JobError::Stopped(_)) => Vec::new(),
            _ => self.cleaning.iter().collect(),
        }
    }

    /// What the phone keeps of a cancelled install after the clean-up's `result`, in words; empty where nothing.
    fn kept(&self, result: &Result<Outcome, JobError>) -> String {
        let left = self.still(result);
        let mut said = Vec::new();
        match left.as_slice() {
            [] => {}
            [one] => {
                let part = if self.short.as_ref() == Some(&one.name) {
                    ", cut short"
                } else {
                    ""
                };
                said.push(format!(
                    "{} is still on the phone{part}: delete it in Phone content",
                    one.name
                ));
            }
            all => {
                let names: Vec<&str> = all.iter().map(|f| f.name.as_str()).collect();
                said.push(format!(
                    "{} are still on the phone: delete them in Phone content",
                    names.join(", ")
                ));
            }
        }
        if let Some(name) = &self.maybe {
            said.push(format!("{name} may be on the phone, empty: delete it in Phone content"));
        }
        said.join("; ")
    }

    /// `name` of the type `store_type` was made at `at`, in the folder `parent`, with nothing in it yet.
    fn made(&mut self, at: At, name: &str, parent: Option<u32>, store_type: Option<u32>) {
        let time = self
            .opts
            .time
            .filter(|_| store_type != Some(phonet::FOLDER) && parent.is_some());
        self.wrote.push(FileRef {
            at,
            name: String::from(name),
            parent,
            store_type,
            size: None,
            time: time.and_then(|t| When::new(t.year, t.month, t.day, t.hour, t.minute, t.second)),
            crc: None,
            holds: Vec::new(),
        });
    }

    /// The file made last holds the bytes of the checksum `crc`.
    fn holds(&mut self, crc: u16) {
        if let Some(f) = self.wrote.last_mut() {
            f.crc = Some(crc);
        }
    }

    fn finish(&mut self, n: Next) -> Next {
        self.wait = None;
        self.end = Some(n.clone());
        n
    }

    fn advance(&mut self) -> Next {
        match self.job() {
            Ok(Some(job)) => Next::Run(job),
            Ok(None) => {
                let words = self.done();
                self.finish(Next::Done(words))
            }
            Err(why) => self.finish(Next::Stopped(why)),
        }
    }

    /// Where the content lands, in the phone's words: a file that goes by its kind, on the drive it went to.
    #[must_use]
    pub fn lands(&self) -> &str {
        let on_card = self.drive.as_ref().is_some_and(DrivePut::on_card);
        let card = self.plan.recipe.card_folder().filter(|_| on_card);
        card.map_or(self.plan.lands.as_str(), |c| c.lands)
    }

    /// Where the content is, and the person's steps; what the phone's installer asked them is answered by now.
    fn done(&self) -> String {
        let p = &self.plan;
        let mut s = if self.hands_over() {
            format!("{}: sent to the phone", p.title)
        } else {
            format!("{}: in {}", p.title, self.lands())
        };
        let asked = matches!(p.recipe, InstallRecipe::PcSuiteFile { open: true, .. });
        if !asked && !p.after.is_empty() {
            s.push_str(" — on the phone: ");
            s.push_str(&p.after.join(" "));
        }
        s
    }

    /// A file-system request: `payload` (message `msg`) and the answer `msg + 1` or the refusal.
    fn request(&self, what: String, payload: Vec<u8>, carries: u64) -> Request {
        let msg = payload.get(3).copied().unwrap_or(0);
        Request {
            what,
            typ: phonet::PN_FILE,
            payload,
            reply: None,
            msgids: Some(alloc::vec![msg.wrapping_add(1), phonet::REFUSED]),
            timeout: self.opts.patience,
            carries,
        }
    }

    fn script(&mut self, wait: Wait, doing: String, steps: Vec<Request>, total: u64) -> Job {
        self.wait = Some(wait);
        self.doing = doing;
        Job::Script(Script { steps, total })
    }

    /// A folder's id.
    fn id(&self, r: FsRef) -> Result<u32, String> {
        match r {
            FsRef::Folder(id) => Ok(id),
            FsRef::Made(slot) => self
                .made
                .get(usize::from(slot))
                .copied()
                .flatten()
                .ok_or_else(|| format!("{}: a folder the plan had not made yet", self.plan.title)),
        }
    }

    fn plan_file(&self, file: usize) -> Result<&PlanFile, String> {
        self.plan
            .files
            .get(file)
            .ok_or_else(|| format!("{}: the plan names a file it does not carry", self.plan.title))
    }

    /// The job for the operation at hand; `None` when every one is done.
    fn job(&mut self) -> Result<Option<Job>, String> {
        let Some(op) = self.plan.ops.get(self.k).cloned() else {
            return Ok(None);
        };
        let job = match op {
            PcOp::FsCheckFolder { .. }
            | PcOp::FsNeedSpace { .. }
            | PcOp::FsPathCheckFolder { .. }
            | PcOp::FsPathFree { .. } => {
                let n = self.plan.ops[self.k..].iter().take_while(|o| o.is_check()).count();
                let steps = self.plan.ops[self.k..self.k + n]
                    .iter()
                    .map(|o| match o {
                        PcOp::FsCheckFolder { id, name } => {
                            self.request(format!("check the folder {name}"), phonet::details(*id), 0)
                        }
                        PcOp::FsPathCheckFolder { path, .. } => {
                            self.request(format!("check the folder {path}"), phonet::list(path), 0)
                        }
                        PcOp::FsPathFree { path } => {
                            self.request(format!("check that {path} is free"), phonet::list(path), 0)
                        }
                        _ => self.request(String::from("check the phone's free memory"), phonet::free(), 0),
                    })
                    .collect();
                self.script(
                    Wait::Checks(n),
                    String::from("checking the phone before writing"),
                    steps,
                    0,
                )
            }
            PcOp::FsMakeFolder { parent, name, slot } => {
                let parent = self.id(parent)?;
                let step = self.request(format!("make the folder {name}"), phonet::make_folder(parent, &name), 0);
                self.script(
                    Wait::Folder(slot),
                    format!("making the folder {name}"),
                    alloc::vec![step],
                    0,
                )
            }
            PcOp::FsWriteFile {
                parent,
                file,
                fs_type,
                chunk,
            } => match self.file {
                None => {
                    let parent = self.id(parent)?;
                    let f = self.plan_file(file)?;
                    let step = self.request(
                        format!("make the file {}", f.name),
                        phonet::create(parent, &f.name, fs_type, self.opts.time),
                        0,
                    );
                    let doing = format!("making the file {}", f.name);
                    self.script(Wait::File, doing, alloc::vec![step], 0)
                }
                Some(id) => {
                    let f = self.plan_file(file)?;
                    let chunk = usize::try_from(chunk).unwrap_or(usize::MAX).max(1);
                    let mut steps = Vec::new();
                    for (i, piece) in f.bytes.chunks(chunk).enumerate() {
                        let at = i * chunk;
                        steps.push(self.request(
                            format!("write {}: {} bytes at {at}", f.name, piece.len()),
                            phonet::write(id, at as u32, piece),
                            piece.len() as u64,
                        ));
                    }
                    steps.push(self.request(format!("check {} (its CRC)", f.name), phonet::crc(id), 0));
                    let (doing, total) = (format!("writing {}", f.name), f.bytes.len() as u64);
                    self.script(Wait::Filled(file), doing, steps, total)
                }
            },
            PcOp::FsPathWriteFile { path, file, chunk } => match self.handle {
                None => {
                    let step = self.request(format!("make the file {path}"), phonet::open_new(&path), 0);
                    let doing = format!("making the file {}", self.plan_file(file)?.name);
                    self.script(Wait::Opened, doing, alloc::vec![step], 0)
                }
                Some(h) => {
                    let f = self.plan_file(file)?;
                    let chunk = usize::try_from(chunk).unwrap_or(usize::MAX).max(1);
                    let mut steps = Vec::new();
                    for (i, piece) in f.bytes.chunks(chunk).enumerate() {
                        steps.push(self.request(
                            format!("write {}: {} bytes at {}", f.name, piece.len(), i * chunk),
                            phonet::path_write(h, piece),
                            piece.len() as u64,
                        ));
                    }
                    steps.push(self.request(format!("close {}", f.name), phonet::close(h), 0));
                    steps.push(self.request(format!("check {} (its size)", f.name), phonet::list(&path), 0));
                    let (doing, total) = (format!("writing {}", f.name), f.bytes.len() as u64);
                    self.script(Wait::PathFilled(file), doing, steps, total)
                }
            },
            PcOp::PhonebookWrite { name, number } => match self.location {
                Some(location) => {
                    self.wait = Some(Wait::Written);
                    self.doing = format!("writing phonebook location {location}");
                    Job::WritePhonebook {
                        memory: self.opts.memory,
                        location,
                        name,
                        number,
                    }
                }
                None => {
                    let first = self.read_from;
                    let last = first.saturating_add(PHONEBOOK_BATCH - 1);
                    self.wait = Some(Wait::Read(first, last));
                    self.doing = format!("reading phonebook locations {first} to {last}");
                    Job::ReadPhonebook {
                        memory: self.opts.memory,
                        first,
                        last,
                    }
                }
            },
            PcOp::PcSuiteFile { to, file, open, stays } => {
                let f = self.plan_file(file)?;
                let put = DrivePut::new(to, (&f.name, f.bytes.len() as u64), open);
                self.drive = Some(put.dated(self.opts.modified).staying(stays));
                self.drive_job()
            }
            PcOp::ObexConnect { target } => self.obex(target)?,
            PcOp::ObexSetPath { .. } | PcOp::ObexPut { .. } | PcOp::ObexDisconnect => {
                return Err(format!(
                    "{}: the plan's OBEX operations do not start with a CONNECT",
                    self.plan.title
                ));
            }
        };
        Ok(Some(job))
    }

    /// The OBEX job of the operations from the CONNECT at hand to its DISCONNECT.
    fn obex(&mut self, target: ObexTarget) -> Result<Job, String> {
        let title = self.plan.title.clone();
        let bad = |what: &str| format!("{title}: {what}");
        let end = self.plan.ops[self.k..]
            .iter()
            .position(|o| *o == PcOp::ObexDisconnect)
            .ok_or_else(|| bad("the plan's OBEX session has no DISCONNECT"))?;
        let body = &self.plan.ops[self.k + 1..self.k + end];
        let mut path = Vec::new();
        let mut make = None;
        let mut objects = Vec::new();
        let mut mime = None;
        for o in body {
            match o {
                PcOp::ObexSetPath { name, create: false } if make.is_none() && objects.is_empty() => {
                    path.push(name.clone());
                }
                PcOp::ObexSetPath { name, create: true } if make.is_none() && objects.is_empty() => {
                    make = Some(name.clone());
                }
                PcOp::ObexPut { file, mime: m } => {
                    let f = self.plan_file(*file)?;
                    objects.push((f.name.clone(), f.bytes.clone()));
                    mime.clone_from(m);
                }
                _ => return Err(bad("an OBEX session this install does not carry")),
            }
        }
        let job = match target {
            ObexTarget::Inbox => {
                if objects.len() != 1 || !path.is_empty() || make.is_some() {
                    return Err(bad("an inbox push is one object, with no folder"));
                }
                let (name, data) = objects.remove(0);
                self.doing = format!("pushing {name} over {}", self.plan.transport.words());
                Job::ObexPush {
                    on: self.on(),
                    name,
                    mime,
                    data,
                    obex_max: self.opts.obex_max,
                    timeout: self.opts.discover,
                }
            }
            ObexTarget::FolderBrowsing => {
                if objects.is_empty() {
                    return Err(bad("a folder put of nothing"));
                }
                let p = FolderPut {
                    path,
                    make,
                    objects,
                    obex_max: self.opts.obex_max,
                    timeout: self.opts.discover,
                };
                self.doing = format!("putting {} file(s) over infrared", p.objects.len());
                Job::FolderPut(p)
            }
        };
        let files = match &job {
            Job::FolderPut(p) => p.objects.len(),
            _ => 1,
        };
        self.wait = Some(Wait::Obex { ops: end + 1, files });
        Ok(job)
    }

    /// A script's answers, each read: `n` of them.
    fn answers(&self, o: &Outcome, n: usize) -> Result<Vec<Answer>, String> {
        let Outcome::Script(s) = o else {
            return Err(format!("{}: the job gave no answers of the phone's", self.doing));
        };
        if s.answers.len() != n {
            return Err(format!(
                "{}: {} answer(s) for {n} request(s)",
                self.doing,
                s.answers.len()
            ));
        }
        s.answers
            .iter()
            .map(|e| {
                phonet::answer(&e.payload)
                    .ok_or_else(|| format!("{}: an answer cut short ({})", self.doing, HexSpaced(&e.payload)))
            })
            .collect()
    }

    /// The phone's refusal.
    fn refused(&mut self, a: &Answer) -> String {
        // memory full, by number and by path
        if let Answer::Made { result: 0x15, .. }
        | Answer::Written { result: 0x15 }
        | Answer::Opened { result: 0x08, .. }
        | Answer::Path { result: 0x08, .. } = a
        {
            self.why = Why::NoRoom;
        }
        match a {
            Answer::Made { result, .. }
            | Answer::Written { result }
            | Answer::Free { result, .. }
            | Answer::Crc { result, .. }
            | Answer::Read { result, .. }
            | Answer::Removed { result }
            | Answer::Details { result, .. } => format!(
                "{}: {} (the phone's result {result:#04x})",
                self.doing,
                phonet::fs_result_words(*result)
            ),
            Answer::Listed { result, .. } | Answer::Opened { result, .. } | Answer::Path { result, .. } => format!(
                "{}: {} (the phone's result {result:#04x})",
                self.doing,
                phonet::path_result_words(*result)
            ),
            Answer::Other(phonet::REFUSED) => format!("{}: the phone does not serve the request", self.doing),
            Answer::Other(m) => format!("{}: the phone answered message {m:#04x}", self.doing),
        }
    }

    /// Takes the awaited job's result: what it made kept, what the phone refused said.
    fn judge(&mut self, r: &Result<Outcome, JobError>) -> Result<(), String> {
        let wait = self
            .wait
            .take()
            .ok_or_else(|| format!("{}: a result, and no job was running", self.plan.title))?;
        if let Err(e) = r {
            self.why = match e {
                // into its Inbox a phone lets a file by its person's word
                JobError::Irda(Error::Refused { code: 0xC1 | 0xC3, .. })
                | JobError::Link(Error::Refused { code: 0xC1 | 0xC3, .. })
                    if matches!(self.plan.recipe, InstallRecipe::ObexInbox { .. }) =>
                {
                    Why::Declined
                }
                e => Why::of(e),
            };
        }
        let o = r.as_ref().map_err(|e| match e {
            // folder browsing's refusal: the phone's response code in words
            JobError::Irda(Error::Refused { what, code }) => format!(
                "{}: {} (the phone's answer to OBEX {what}: {code:#04x})",
                self.doing,
                obex::response_words(*code)
            ),
            e => format!("{}: {e}", self.doing),
        })?;
        match wait {
            Wait::Checks(n) => {
                let answers = self.answers(o, n)?;
                for (op, a) in self.plan.ops[self.k..self.k + n].iter().zip(&answers) {
                    match (op, a) {
                        (
                            PcOp::FsCheckFolder { id, name },
                            Answer::Details {
                                result: 1,
                                name: got,
                                fs_type,
                                ..
                            },
                        ) => {
                            if got != name || *fs_type != phonet::FOLDER {
                                return Err(format!(
                                    "the phone's object {id:#010x} is {got:?} (type {fs_type:#x}), not the folder \
                                     {name:?} this build's content caps name"
                                ));
                            }
                        }
                        (PcOp::FsNeedSpace { bytes }, Answer::Free { result: 1, bytes: free }) => {
                            if u64::from(*free) < *bytes {
                                let full = format!("the phone's memory is full: {free} bytes free, {bytes} needed");
                                self.why = Why::NoRoom;
                                return Err(full);
                            }
                        }
                        (
                            PcOp::FsPathCheckFolder { name, .. },
                            Answer::Listed {
                                result: 0, name: got, ..
                            },
                        ) => {
                            if got != name {
                                return Err(format!(
                                    "the phone has {got:?} in the place of the folder {name:?} this build's content \
                                     caps name"
                                ));
                            }
                        }
                        (
                            PcOp::FsPathFree { .. },
                            Answer::Listed {
                                result: phonet::NONE, ..
                            },
                        ) => {}
                        (PcOp::FsPathFree { path }, Answer::Listed { result: 0, .. }) => {
                            let name = path.rsplit('\\').next().unwrap_or_default();
                            return Err(format!(
                                "{name}: a file of that name is on the phone already — it would be replaced (delete \
                                 or rename it on the phone, or rename the file)"
                            ));
                        }
                        (_, a) => return Err(self.refused(a)),
                    }
                }
                self.k += n;
            }
            Wait::Folder(slot) => match self.answers(o, 1)?.remove(0) {
                Answer::Made { result: 1, id } => {
                    let slot = usize::from(slot);
                    if self.made.len() <= slot {
                        self.made.resize(slot + 1, None);
                    }
                    self.made[slot] = Some(id);
                    if let Some(PcOp::FsMakeFolder { parent, name, .. }) = self.plan.ops.get(self.k).cloned() {
                        let parent = self.id(parent).ok();
                        self.made(At::Id(id), &name, parent, Some(phonet::FOLDER));
                    }
                    self.k += 1;
                }
                Answer::Made { result: 0x0A, .. } => {
                    return Err(format!(
                        "{}: a folder of that name is there already — the suite may be installed (delete it on \
                         the phone, or rename it)",
                        self.doing
                    ));
                }
                a => return Err(self.refused(&a)),
            },
            Wait::File => match self.answers(o, 1)?.remove(0) {
                Answer::Made { result: 1, id } => {
                    self.file = Some(id);
                    if let Some(PcOp::FsWriteFile {
                        parent, file, fs_type, ..
                    }) = self.plan.ops.get(self.k).cloned()
                    {
                        let (parent, name) = (self.id(parent).ok(), self.plan_file(file)?.name.clone());
                        self.made(At::Id(id), &name, parent, Some(fs_type));
                    }
                }
                a => return Err(self.refused(&a)),
            },
            Wait::Filled(file) => {
                let f = self.plan_file(file)?;
                let (name, want) = (f.name.clone(), f.fs_crc);
                let writes = match self.plan.ops.get(self.k) {
                    Some(PcOp::FsWriteFile { chunk, .. }) => f.bytes.chunks((*chunk).max(1) as usize).count(),
                    _ => return Err(format!("{}: the plan moved under the install", self.plan.title)),
                };
                let answers = self.answers(o, writes + 1)?;
                // what is there now, as sent or not, is what the phone says
                if let Answer::Crc { result: 1, crc } = answers[writes] {
                    self.holds(crc);
                }
                for a in &answers[..writes] {
                    if !matches!(a, Answer::Written { result: 1 }) {
                        return Err(self.refused(a));
                    }
                }
                match &answers[writes] {
                    Answer::Crc { result: 1, crc } if *crc == want => {}
                    Answer::Crc { result: 1, crc } => {
                        return Err(format!(
                            "the phone's copy of {name} differs from what was sent (its CRC {crc:04X}, the file's \
                             {want:04X})"
                        ));
                    }
                    a => return Err(self.refused(a)),
                }
                self.file = None;
                self.k += 1;
            }
            Wait::Opened => match self.answers(o, 1)?.remove(0) {
                Answer::Opened { result: 0, handle } => {
                    self.handle = Some(handle);
                    if let Some(PcOp::FsPathWriteFile { path, .. }) = self.plan.ops.get(self.k) {
                        let (path, name) = (path.clone(), path.rsplit('\\').next().unwrap_or_default().to_owned());
                        self.made(At::Path(path), &name, None, None);
                    }
                }
                a => return Err(self.refused(&a)),
            },
            Wait::PathFilled(file) => {
                let f = self.plan_file(file)?;
                let (name, want) = (f.name.clone(), f.bytes.len() as u64);
                let writes = match self.plan.ops.get(self.k) {
                    Some(PcOp::FsPathWriteFile { chunk, .. }) => f.bytes.chunks((*chunk).max(1) as usize).count(),
                    _ => return Err(format!("{}: the plan moved under the install", self.plan.title)),
                };
                let answers = self.answers(o, writes + 2)?;
                // by path the phone was not asked: the pieces it took, one after another
                let taken = |a: &Answer| matches!(a, Answer::Path { msg: 0x59, result: 0 });
                let pieces: Vec<u8> = match (self.plan.ops.get(self.k), self.plan_file(file)) {
                    (Some(PcOp::FsPathWriteFile { chunk, .. }), Ok(f)) => {
                        let all = f.bytes.chunks((*chunk).max(1) as usize);
                        let there = all.zip(&answers).filter(|(_, a)| taken(a));
                        there.flat_map(|(b, _)| b.iter().copied()).collect()
                    }
                    _ => Vec::new(),
                };
                if !pieces.is_empty() {
                    self.holds(phonet::fs_crc16(&pieces));
                }
                for a in &answers[..writes] {
                    if !taken(a) {
                        return Err(self.refused(a));
                    }
                }
                if !matches!(answers[writes], Answer::Path { msg: 0x75, result: 0 }) {
                    return Err(self.refused(&answers[writes]));
                }
                match &answers[writes + 1] {
                    Answer::Listed { result: 0, size, .. } if u64::from(*size) == want => {}
                    Answer::Listed { result: 0, size, .. } => {
                        return Err(format!(
                            "the phone's copy of {name} holds {size} bytes, the file {want}"
                        ));
                    }
                    a => return Err(self.refused(a)),
                }
                self.handle = None;
                self.k += 1;
            }
            Wait::Cleaned | Wait::Measured(_) | Wait::Drive | Wait::Undone => {}
            Wait::Read(_, last) => {
                let Outcome::Phonebook(entries) = o else {
                    return Err(format!("{}: the job read no phonebook", self.doing));
                };
                let error = |e: &ngfxe_pc::fbus::decode::PhonebookEntry| e.error.clone().unwrap_or_default();
                if let Some(e) = entries.iter().find(|e| error(e) == "empty") {
                    self.location = Some(e.location);
                } else if entries.is_empty() || entries.iter().any(|e| error(e) == "invalid location") {
                    self.why = Why::NoRoom;
                    return Err(String::from("the phone's phonebook is full"));
                } else if let Some(e) = entries.iter().find(|e| e.error.is_some()) {
                    return Err(format!(
                        "{}: the phone did not read location {} ({})",
                        self.doing,
                        e.location,
                        error(e)
                    ));
                } else if last == u16::MAX {
                    self.why = Why::NoRoom;
                    return Err(String::from("the phone's phonebook is full"));
                } else {
                    self.read_from = last + 1;
                }
            }
            Wait::Written => {
                let Outcome::PhonebookWrite(w) = o else {
                    return Err(format!("{}: the job wrote no phonebook entry", self.doing));
                };
                if !w.ok {
                    return Err(format!(
                        "{}: the phone refused the entry (its answer {})",
                        self.doing, w.answer
                    ));
                }
                self.location = None;
                self.read_from = 1;
                self.k += 1;
            }
            Wait::Obex { ops, files } => {
                match o {
                    Outcome::Pushed(s) if s.sent.is_none() => {
                        return Err(format!("{}: the phone took nothing", self.doing));
                    }
                    Outcome::FolderPut(f) if f.put.len() != files => {
                        return Err(format!(
                            "{}: the phone took {} of {files} file(s)",
                            self.doing,
                            f.put.len()
                        ));
                    }
                    Outcome::Pushed(_) | Outcome::FolderPut(_) => {}
                    _ => return Err(format!("{}: the job put nothing on the phone", self.doing)),
                }
                self.k += ops;
            }
        }
        Ok(())
    }
}
