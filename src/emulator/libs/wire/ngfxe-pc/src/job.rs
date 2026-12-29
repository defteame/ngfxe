// SPDX-License-Identifier: MPL-2.0

//! PC operations as jobs (`docs/architecture/apps.md#content-install`), run one at a time on one link.
//!
//! [`Job`] is plain data, so it can cross a thread or worker boundary. [`Pc`] is the engine of one link, driven on the
//! caller's clock ([`Pc::input`], [`Pc::output`], [`Pc::tick`], [`Pc::deadline`]); its [`Update`]s report each job's
//! steps, progress and [`Outcome`] or [`JobError`].
//!
//! Each job is a new session, as each run of a tool is: an FBUS job resets the sequence counter; an IrDA job is a new
//! station that discovers the phone again. The line's input is cleared when a job starts. However an FBUS job ends, its
//! last frame leaves the phone ready for another tool ([`closing_frame`]).

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use serde::Serialize;

use crate::bluetooth::session::{self as bt, Found, Offered};
use crate::bluetooth::{Device, Event, Radio, Station};
use crate::error::Error;
use crate::fbus::decode::PhonebookEntry;
use crate::fbus::files::{self, Deleted, FileRead, FileRef, FolderDone};
use crate::fbus::link::closing_frame;
use crate::fbus::packets::Packets;
use crate::fbus::personal::{self, List, PersonalRead};
use crate::fbus::pipe;
use crate::fbus::seq::{
    self, Conformance, Exchange, GammuIdentity, GnokiiIdentity, Script, ScriptResult, SmsRead, WriteResult,
};
use crate::fbus::{self, Dialect, Link, Memory};
use crate::files::{FileAnswer, FileStep, Service};
pub use crate::io::{Arrival, Ask};
use crate::io::{Io, Task, Waiting};
use crate::irda::serve::{MROUTER, serve};
use crate::irda::session::{self as ir, Discovery, FolderPutResult, ObexConnection, ReceiveResult, SendResult};
use crate::irda::{Options, Peer};
use crate::mrouter;
use crate::mrouter::calendar::{CalendarAnswer, CalendarStep};
use crate::mrouter::contacts::{ContactAnswer, ContactStep};
use crate::sync::version::{self, Given};
use crate::sync::{Standing, Synced};
use crate::usb;

/// The link a job needs.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum Transport {
    /// The Pop-Port's FBUS cable (a DKU-5).
    Fbus,
    /// Infrared.
    Irda,
    /// Bluetooth.
    Bluetooth,
    /// The USB cable.
    Usb,
}

impl Transport {
    /// Its display name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Transport::Fbus => "FBUS",
            Transport::Irda => "IrDA",
            Transport::Bluetooth => "Bluetooth",
            Transport::Usb => "USB",
        }
    }

    /// Its name in a sentence.
    const fn words(self) -> &'static str {
        match self {
            Transport::Fbus => "the cable",
            Transport::Irda => "infrared",
            Transport::Bluetooth => "Bluetooth",
            Transport::Usb => "USB",
        }
    }
}

/// PC Suite's folder browsing over infrared (`irda::session::folder_put`): down the phone's folder aliases, into a
/// folder made there, each file put into it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FolderPut {
    /// Folder aliases to go down from the service's root, in order (`predefjava`, `predefgames`).
    pub path: Vec<String>,
    /// A folder to make there and go into (a suite's own), or none.
    pub make: Option<String>,
    /// The files to put there, in order: OBEX Name and bytes.
    pub objects: Vec<(String, Vec<u8>)>,
    /// The largest OBEX packet; the phone's limit also applies (1,024 by folder browsing).
    pub obex_max: usize,
    /// How long to look for the phone.
    pub timeout: Duration,
}

impl FolderPut {
    /// Where the files go: `predefjava/predefgames/Game`.
    #[must_use]
    pub fn folder(&self) -> String {
        let mut path = self.path.join("/");
        if let Some(m) = &self.make {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(m);
        }
        path
    }
}

/// A PC operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Whether the phone is there, asked once: for its version alone, as gnokii begins. The 1100 and the 2300 answer that,
    /// and not the rest of gnokii's identify, whose two requests together stall their link.
    Present,
    /// gnokii's or Gammu's identify, asked again every 3 s for up to `boot_timeout` while the phone is still starting.
    Identify {
        /// Whose sequence.
        dialect: Dialect,
        /// How long to retry while the phone starts.
        boot_timeout: Duration,
    },
    /// gnokii's `--getphonebook MEMORY FIRST LAST`.
    ReadPhonebook {
        /// The memory.
        memory: Memory,
        /// The first location.
        first: u16,
        /// The last.
        last: u16,
    },
    /// gnokii's `--writephonebook`: one entry, a name and a general number.
    WritePhonebook {
        /// The memory.
        memory: Memory,
        /// The location.
        location: u16,
        /// The name.
        name: String,
        /// The number.
        number: String,
    },
    /// gnokii's `--getsms IN`.
    ReadSms,
    /// The Level 0–1 probes.
    Conformance,
    /// One request and the phone's answer of the same type.
    Exchange {
        /// The message type.
        typ: u8,
        /// Its payload.
        payload: Vec<u8>,
    },
    /// The phone made ready for any tool, whatever the last one left behind.
    Reset,
    /// Phonet requests on a gnokii session, such as an install plan's file-system put.
    Script(Script),
    /// One of the phone's lists read whole: its contacts, messages, calendar or calls.
    ReadPersonal {
        /// The list.
        list: List,
        /// There is a SIM card in the phone: while the phone has not got to it, the job ends at once with
        /// [`Outcome::CardNotReady`] and the list is asked for again.
        wait: bool,
    },
    /// A file read whole, while it is the one that was chosen.
    FsRead {
        /// The file.
        file: FileRef,
        /// The most bytes taken.
        limit: usize,
    },
    /// Files deleted, each only while it is the one that was chosen.
    FsDelete(Vec<FileRef>),
    /// A folder made.
    FsMakeFolder {
        /// The folder it goes into, while it is the one that was chosen (boxed: a job stays small).
        into: Box<FileRef>,
        /// Its name.
        name: String,
    },
    /// A job of the FBUS cable's done over the USB cable, where the phone gives the same services
    /// ([`crate::fbus::packets`]). The probes of FBUS itself ([`Job::Conformance`]) have nothing to ask there.
    OnUsb {
        /// The job.
        job: Box<Job>,
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// Finds the phone over infrared for up to `timeout`.
    Discover {
        /// How long to look.
        timeout: Duration,
    },
    /// Opens an OBEX session with the phone and closes it, nothing put.
    ObexConnect {
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// Pushes a named object to the phone's OBEX inbox (an install plan's OBEX push).
    ObexPush {
        /// The link it goes over: infrared or Bluetooth.
        on: Transport,
        /// Its OBEX Name (RM-37 files a picture only under a Gallery folder).
        name: String,
        /// Its OBEX Type; `None`: from the name's extension.
        mime: Option<String>,
        /// The bytes.
        data: Vec<u8>,
        /// The largest OBEX packet; the phone's limit also applies.
        obex_max: usize,
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// Puts files into the phone's folders (an install plan's folder-browsing route).
    FolderPut(FolderPut),
    /// Infrared on, waiting for what the phone pushes, for up to `timeout`.
    ObexReceive {
        /// How long the whole exchange may take.
        timeout: Duration,
    },
    /// Work on the phone's files, step by step in one session with one of its services.
    Files {
        /// The link.
        on: Transport,
        /// The service.
        service: Service,
        /// What to do, in order.
        steps: Vec<FileStep>,
        /// The largest OBEX packet; the phone's limit also applies.
        obex_max: usize,
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// Work on the contacts of a Series 60 phone, step by step in one session with its PC Suite service
    /// ([`Service::MRouter`]), over infrared or Bluetooth.
    Contacts {
        /// The link.
        on: Transport,
        /// What to do, in order.
        steps: Vec<ContactStep>,
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// Changes to the calendar of a Series 60 phone, as [`Job::Contacts`].
    Calendar {
        /// The link.
        on: Transport,
        /// What to do, in order.
        steps: Vec<CalendarStep>,
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// A hardware version given to a phone that has none, which is then switched off: what a synchronisation that ended
    /// with [`Synced::NoVersion`] needs. The version is the board's, or [`version::ASSUMED`].
    GiveVersion(String),
    /// The phone asked whether it has a hardware version, which its own Sync program needs too.
    HasVersion,
    /// The phone's contacts and calendar synchronised with the PC's.
    Sync {
        /// The link: the cable, USB or infrared, where the phone can also be asked for its version first.
        on: Transport,
        /// The PC's stores.
        service: Box<ngfxe_syncml::Service>,
        /// Those to synchronise, by their addresses (`contacts`, `calendar`).
        stores: Vec<String>,
        /// What the PC calls itself and its stores when it begins.
        names: Box<ngfxe_syncml::Names>,
        /// The phone needs a hardware version for it ([`crate::sync`]): it is asked for one first, over USB and infrared
        /// where it can say it, over the cable always.
        versioned: bool,
        /// The largest OBEX packet; the phone's limit also applies.
        obex_max: usize,
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// Finds the phone over Bluetooth, while it shows itself, for up to `timeout`.
    Find {
        /// How long to look.
        timeout: Duration,
    },
    /// Reads what the phone offers over Bluetooth, from its service records.
    Services {
        /// How long to look for the phone.
        timeout: Duration,
    },
    /// Pairs with the phone over Bluetooth: its person enters the PC's code.
    Pair {
        /// How long to look for the phone.
        timeout: Duration,
    },
}

impl Job {
    /// The link it needs.
    #[must_use]
    pub const fn transport(&self) -> Transport {
        match self {
            Job::Present
            | Job::Identify { .. }
            | Job::ReadPhonebook { .. }
            | Job::WritePhonebook { .. }
            | Job::ReadSms
            | Job::Conformance
            | Job::Exchange { .. }
            | Job::Reset
            | Job::Script(_)
            | Job::GiveVersion(_)
            | Job::HasVersion
            | Job::ReadPersonal { .. }
            | Job::FsRead { .. }
            | Job::FsDelete(_)
            | Job::FsMakeFolder { .. } => Transport::Fbus,
            Job::Discover { .. } | Job::ObexConnect { .. } | Job::FolderPut(_) | Job::ObexReceive { .. } => {
                Transport::Irda
            }
            Job::OnUsb { .. } => Transport::Usb,
            Job::ObexPush { on, .. }
            | Job::Files { on, .. }
            | Job::Contacts { on, .. }
            | Job::Calendar { on, .. }
            | Job::Sync { on, .. } => *on,
            Job::Find { .. } | Job::Services { .. } | Job::Pair { .. } => Transport::Bluetooth,
        }
    }

    /// What it does, for the log.
    #[must_use]
    pub fn what(&self) -> String {
        match self {
            Job::Present => String::from("ask whether the phone is there"),
            Job::Identify { dialect, .. } => format!(
                "identify the phone ({})",
                match dialect {
                    Dialect::Gnokii => "gnokii",
                    Dialect::Gammu => "Gammu",
                }
            ),
            Job::ReadPhonebook { first, last, .. } => format!("read the phonebook, locations {first} to {last}"),
            Job::WritePhonebook { location, .. } => format!("write phonebook location {location}"),
            Job::ReadSms => String::from("read the Inbox"),
            Job::Conformance => String::from("the FBUS Level 0-1 probes"),
            Job::Exchange { typ, .. } => format!("a request of type {typ:02X}"),
            Job::Reset => String::from("make the phone's cable ready for another tool"),
            Job::Script(s) => format!("{} request(s)", s.steps.len()),
            Job::ReadPersonal { list, .. } => format!("read the phone's {}", list.name()),
            Job::FsRead { file, .. } => format!("read {}", file.at),
            Job::FsDelete(f) => format!("delete {} file(s)", f.len()),
            Job::FsMakeFolder { .. } => String::from("make a folder"),
            Job::OnUsb { job, .. } => format!("{}, over USB", job.what()),
            Job::Discover { .. } => String::from("find the phone over infrared"),
            Job::ObexConnect { .. } => String::from("open an OBEX session with the phone"),
            Job::ObexPush { on, name, data, .. } => {
                format!("push '{name}' ({} bytes) over {}", data.len(), on.words())
            }
            Job::FolderPut(f) => format!("put {} file(s) into {} over infrared", f.objects.len(), f.folder()),
            Job::ObexReceive { .. } => String::from("receive what the phone sends over infrared"),
            Job::Files { on, service, steps, .. } => {
                format!("{} step(s) with {} over {}", steps.len(), service.name(), on.words())
            }
            Job::Contacts { on, steps, .. } => format!("{} step(s) on the contacts over {}", steps.len(), on.words()),
            Job::Calendar { on, steps, .. } => format!("{} step(s) on the calendar over {}", steps.len(), on.words()),
            Job::GiveVersion(_) => String::from("give the phone a hardware version"),
            Job::HasVersion => String::from("ask the phone for its hardware version"),
            Job::Sync { on, stores, .. } => format!("synchronise {} over {}", stores.join(" and "), on.words()),
            Job::Find { .. } => String::from("find the phone over Bluetooth"),
            Job::Services { .. } => String::from("ask the phone for its services over Bluetooth"),
            Job::Pair { .. } => String::from("pair with the phone"),
        }
    }
}

/// What a job found or did.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[allow(
    clippy::large_enum_variant,
    reason = "one outcome a job, moved once: boxing its variants buys nothing"
)]
pub enum Outcome {
    /// The phone is there.
    Present,
    /// gnokii's identify.
    GnokiiIdentity(GnokiiIdentity),
    /// Gammu's.
    GammuIdentity(GammuIdentity),
    /// The phonebook's locations.
    Phonebook(Vec<PhonebookEntry>),
    /// A phonebook write.
    PhonebookWrite(WriteResult),
    /// The Inbox.
    Sms(SmsRead),
    /// The Level 0–1 probes.
    Conformance(Conformance),
    /// One request's answer.
    Exchange(Exchange),
    /// The phone is ready for any tool.
    Reset,
    /// A script's answers.
    Script(ScriptResult),
    /// One of the phone's lists.
    Personal(PersonalRead),
    /// The phone has not got to its SIM card yet, and the list was not read.
    CardNotReady,
    /// A file's bytes, or why not.
    File(FileRead),
    /// What became of files to be deleted.
    Deleted(Deleted),
    /// What became of a folder to be made.
    FolderMade(FolderDone),
    /// The phone, found.
    Discovered(Discovery),
    /// An OBEX session, opened and closed.
    ObexConnected(ObexConnection),
    /// An object pushed.
    Pushed(SendResult),
    /// Files put by folder browsing.
    FolderPut(FolderPutResult),
    /// What the phone pushed.
    Received(ReceiveResult),
    /// What became of each step with the phone's files.
    Files(Vec<FileAnswer>),
    /// What came of each step on the contacts, in order.
    Contacts(Vec<ContactAnswer>),
    /// What came of each change to the calendar, in order.
    Calendar(Vec<CalendarAnswer>),
    /// How a synchronisation ended.
    Synced(Synced),
    /// What became of the hardware version.
    Version(Given),
    /// Whether it has one.
    HasVersion(bool),
    /// The phone, found over Bluetooth.
    Found(Found),
    /// The phone's services.
    Services(Vec<Offered>),
    /// The phone and the PC are paired.
    Paired,
}

/// Why a job failed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JobError {
    /// An FBUS failure (no answer, or a short one).
    Fbus(fbus::Error),
    /// An IrDA failure (phone not found, a refusal, silence).
    Irda(Error),
    /// A failure over Bluetooth or USB, or of OBEX on the cable.
    Link(Error),
    /// Stopped before it ended, with the reason (a snapshot restored, the queue cleared).
    Stopped(String),
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JobError::Fbus(e) => write!(f, "{e}"),
            JobError::Irda(e) | JobError::Link(e) => write!(f, "{e}"),
            JobError::Stopped(s) => f.write_str(s),
        }
    }
}

impl core::error::Error for JobError {}

/// A job's number in its engine's queue, from 1.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct JobId(pub u32);

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// What happened to a job.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "a finished job carries its outcome, once a job"
)]
pub enum Update {
    /// Queued behind the running one.
    Queued {
        /// The job.
        id: JobId,
        /// What it does ([`Job::what`]).
        what: String,
    },
    /// Started: it has the link.
    Started {
        /// The job.
        id: JobId,
        /// What it does.
        what: String,
    },
    /// A step, as a protocol-log line.
    Note {
        /// The job.
        id: JobId,
        /// The step.
        text: String,
    },
    /// The content's bytes the phone has taken so far.
    Progress {
        /// The job.
        id: JobId,
        /// Bytes taken.
        done: u64,
        /// The content's size.
        total: u64,
    },
    /// The entries read, or the files dealt with, so far.
    Counted {
        /// The job.
        id: JobId,
        /// How many.
        done: u64,
        /// Of how many.
        total: u64,
    },
    /// The phone waits for its person, as far as the PC can tell, or it goes on.
    Asks {
        /// The job.
        id: JobId,
        /// What the person has to do; `None`: nothing any more.
        what: Option<Ask>,
    },
    /// The PC's stores as a synchronisation has them so far, before its next answer to the phone: what to keep if it
    /// does not come to its end. None of a synchronisation: the phone has said nothing, and nothing went to it.
    Service {
        /// The job.
        id: JobId,
        /// The stores.
        service: Standing,
    },
    /// Something happened between the phone and the PC over Bluetooth, whether a job runs or not: a link, a pairing.
    Bluetooth(Event),
    /// The phone sends the PC a file by itself: over Bluetooth, or over infrared while the PC listens
    /// ([`Pc::listen`]).
    Arrival(Arrival),
    /// The same between the phone and the headset beside the PC ([`Pc::set_headset`]).
    Headset(Event),
    /// Done: what it found, or why it failed.
    Finished {
        /// The job.
        id: JobId,
        /// Its outcome.
        result: Result<Outcome, JobError>,
    },
}

type Running = (JobId, Task<Result<Outcome, JobError>>);

/// The PC's engine on one link.
pub struct Pc {
    transport: Transport,
    io: Io,
    /// The device on the phone's air, over Bluetooth.
    radio: Option<Radio>,
    /// A headset on the same air; few links have one.
    headset: Option<Box<Station>>,
    /// What a headset that has gone still said.
    farewell: Vec<u8>,
    seed: u64,
    next: u32,
    queue: VecDeque<(JobId, Job)>,
    running: Option<Running>,
    /// It is there for the phone over infrared while no job runs.
    listening: bool,
    /// What is there then; made at the next poll.
    listener: Option<Task<Error>>,
    updates: Vec<Update>,
}

impl fmt::Debug for Pc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pc")
            .field("transport", &self.transport)
            .field("queued", &self.queue.len())
            .field("running", &self.running.as_ref().map(|r| r.0))
            .finish_non_exhaustive()
    }
}

impl Pc {
    /// An engine for the `transport` link at `now`. Each job's infrared station derives its addresses from `seed` and
    /// the job's number.
    #[must_use]
    pub fn new(transport: Transport, now: Duration, seed: u64) -> Pc {
        let radio = (transport == Transport::Bluetooth).then(|| Radio::new(Device::default(), now));
        Pc::on(transport, now, seed, radio)
    }

    /// A PC with Bluetooth that is `device`, on the phone's air from `now` on.
    #[must_use]
    pub fn bluetooth(device: Device, now: Duration) -> Pc {
        Pc::on(Transport::Bluetooth, now, 0, Some(Radio::new(device, now)))
    }

    fn on(transport: Transport, now: Duration, seed: u64, radio: Option<Radio>) -> Pc {
        let io = Io::new(now);
        io.keep_notes(true);
        Pc {
            transport,
            io,
            radio,
            headset: None,
            farewell: Vec::new(),
            seed,
            next: 1,
            queue: VecDeque::new(),
            running: None,
            listening: false,
            listener: None,
            updates: Vec::new(),
        }
    }

    /// Its link.
    #[must_use]
    pub const fn transport(&self) -> Transport {
        self.transport
    }

    /// Queues `job` behind the others; it starts at the next poll when none runs.
    ///
    /// # Errors
    ///
    /// Returns the job when it needs the other link.
    pub fn push(&mut self, job: Job) -> Result<JobId, Job> {
        if job.transport() != self.transport {
            return Err(job);
        }
        let id = JobId(self.next);
        self.next = self.next.wrapping_add(1).max(1);
        if self.running.is_some() || !self.queue.is_empty() || self.io.held() {
            self.updates.push(Update::Queued { id, what: job.what() });
        }
        self.queue.push_back((id, job));
        Ok(id)
    }

    /// Whether the PC is there for the phone over infrared while no job runs, as one with its port on is: the phone finds
    /// it and sends it files ([`Update::Arrival`]). A job begins at once while the phone does nothing with the PC, and
    /// after it otherwise; the PC is there again when the job is over. The other links need no word: Bluetooth is always
    /// there, and over the cable a phone sends nothing by itself.
    pub fn listen(&mut self, on: bool) {
        self.listening = on && self.transport == Transport::Irda;
        if !self.listening {
            self.stop_listening("the PC stopped listening");
        }
    }

    /// Ends what the listener has under way, for `why`.
    fn stop_listening(&mut self, why: &str) {
        if self.listener.take().is_some() {
            self.io.break_off(why);
            self.io.hold(false);
            self.arrivals();
            let _ = self.io.output();
            self.io.clear_input();
        }
    }

    /// Whether it is there for the phone though no job runs: over Bluetooth, and over infrared while it listens, the phone
    /// finds the PC and sends it files.
    #[must_use]
    pub const fn present(&self) -> bool {
        self.radio.is_some() || self.listening
    }

    /// Whether something is under way with the phone, a job or not: a call, a link with more on it than a line kept for
    /// the next job.
    #[must_use]
    pub fn active(&self) -> bool {
        self.busy() || self.io.held() || self.radio.as_ref().is_some_and(|r| r.with(|s| s.busy() && !s.rests()))
    }

    /// Whether a job runs or waits.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.queue.is_empty()
    }

    /// The running job.
    #[must_use]
    pub fn running(&self) -> Option<JobId> {
        self.running.as_ref().map(|r| r.0)
    }

    /// Whether a phone is on the USB cable, as the port has said since the last job over it began; `None` before it has.
    /// A phone takes a moment to come after the cable goes in, and may have taken no notice of a cable that was in before.
    #[must_use]
    pub fn connected(&self) -> Option<bool> {
        self.io.connected()
    }

    /// The job that starts next.
    #[must_use]
    pub fn next(&self) -> Option<JobId> {
        self.queue.front().map(|(id, _)| *id)
    }

    /// Adds a note to the next job saying why it waits.
    pub fn note_waiting(&mut self, text: &str) {
        if let Some(id) = self.next() {
            self.updates.push(Update::Note {
                id,
                text: String::from(text),
            });
        }
    }

    /// Bytes from the phone that arrived at `now`.
    pub fn input(&mut self, now: Duration, bytes: &[u8]) {
        if let Some(r) = &self.radio {
            r.with(|s| s.hears(now, bytes));
            if let Some(h) = &mut self.headset {
                h.hears(now, bytes);
            }
            return self.tick(now);
        }
        if self.running.is_none() && self.queue.is_empty() && !self.listening {
            return; // nobody listens: an open cable
        }
        self.io.input(now, bytes);
        self.advance();
    }

    /// Runs what is due at `now`.
    pub fn tick(&mut self, now: Duration) {
        self.io.tick(now);
        if let Some(r) = &self.radio {
            r.with(|s| s.advance(now));
        }
        if let Some(h) = &mut self.headset {
            h.advance(now);
        }
        self.advance();
        if let Some(r) = &self.radio {
            let events = r.with(|s| s.events());
            self.updates.extend(events.into_iter().map(|e| match e {
                Event::Receiving { name, done, length } => Update::Arrival(Arrival::Coming {
                    name,
                    done: done as u64,
                    total: length.map(u64::from),
                }),
                Event::Received(o) => Update::Arrival(o.into()),
                Event::Broken { name } => Update::Arrival(Arrival::Broken {
                    name,
                    why: String::from("the link broke off"),
                }),
                e => Update::Bluetooth(e),
            }));
        }
        if let Some(h) = &mut self.headset {
            self.updates.extend(h.events().into_iter().map(Update::Headset));
        }
    }

    /// A headset comes into the phone's reach, or goes. It is there beside the PC and needs no job; the phone finds it,
    /// pairs with it and calls it. False on a link without Bluetooth.
    pub fn set_headset(&mut self, there: bool, now: Duration) -> bool {
        if self.radio.is_none() {
            return false;
        }
        if there != self.headset.is_some() {
            match self.headset.take() {
                // its frames are the last thing the phone hears of it
                Some(mut h) => {
                    h.leave();
                    self.updates.extend(h.events().into_iter().map(Update::Headset));
                    self.farewell.extend(h.output());
                }
                None => self.headset = Some(Box::new(Station::new(Device::headset(), now))),
            }
        }
        true
    }

    /// The headset, when it is there: its button and its volumes ([`Station::press`]).
    pub const fn headset(&mut self) -> Option<&mut Station> {
        match &mut self.headset {
            Some(h) => Some(h),
            None => None,
        }
    }

    /// The bytes for the phone, as of `now`.
    pub fn output(&mut self, now: Duration) -> Vec<u8> {
        self.tick(now);
        match &self.radio {
            // whole frames from each, one after the other
            Some(r) => {
                let mut out = core::mem::take(&mut self.farewell);
                out.extend(r.with(|s| s.output()));
                out.extend(self.headset.iter_mut().flat_map(|h| h.output()));
                out
            }
            None => self.io.output(),
        }
    }

    /// Whether bytes wait to go out.
    #[must_use]
    pub fn has_output(&self) -> bool {
        self.io.has_output()
            || self.radio.as_ref().is_some_and(|r| r.with(|s| s.has_output()))
            || self.headset.as_ref().is_some_and(|h| h.has_output())
            || !self.farewell.is_empty()
    }

    /// When the engine must be ticked again though nothing arrives.
    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        let polled = self.running.is_some() || self.listener.is_some();
        let job = self.io.deadline().filter(|_| polled);
        let radio = self.radio.as_ref().and_then(|r| r.with(|s| s.deadline()));
        let headset = self.headset.as_ref().and_then(|h| h.deadline());
        job.into_iter().chain(radio).chain(headset).min()
    }

    /// Stops the running job and the queued ones, each finished with `why` ([`JobError::Stopped`]); pending input and
    /// output are dropped.
    pub fn stop_all(&mut self, why: &str) {
        let talking = self.running.is_some();
        if let Some((id, _)) = self.running.take() {
            self.updates.push(Update::Finished {
                id,
                result: Err(JobError::Stopped(String::from(why))),
            });
        }
        for (id, _) in core::mem::take(&mut self.queue) {
            self.updates.push(Update::Finished {
                id,
                result: Err(JobError::Stopped(String::from(why))),
            });
        }
        if self.listener.is_none() {
            let _ = self.io.output();
            self.io.clear_input();
        }
        self.close_session(talking);
    }

    /// The phone went back to an earlier moment: what was between it and the PC is lost. The running job stops with
    /// `why`; the queued ones stay.
    pub fn restored(&mut self, why: &str) {
        if self.running.is_some() {
            self.stop_running(why);
        }
        self.stop_listening(why);
        if let Some(r) = &self.radio {
            r.with(|s| s.replug());
        }
        if let Some(h) = &mut self.headset {
            h.replug();
        }
        self.farewell.clear();
    }

    /// An FBUS session that has begun (`talking`) ends with its closing frame; what a job left open over Bluetooth is
    /// closed.
    fn close_session(&mut self, talking: bool) {
        if let Some(r) = &self.radio {
            r.with(|s| s.end_job());
        }
        if talking && self.transport == Transport::Fbus {
            self.io.send(&closing_frame());
        }
    }

    /// Stops the running job with `why`; the queued ones stay and the next starts at the next poll.
    pub fn stop_running(&mut self, why: &str) {
        let talking = self.running.is_some();
        if let Some((id, _)) = self.running.take() {
            self.updates.push(Update::Finished {
                id,
                result: Err(JobError::Stopped(String::from(why))),
            });
        }
        let _ = self.io.output();
        self.io.clear_input();
        self.close_session(talking);
    }

    /// Stops the job `id` with `why`, whether it runs or waits for its turn; one that ended stays as it ended.
    pub fn stop(&mut self, id: JobId, why: &str) {
        if self.running() == Some(id) {
            self.stop_running(why);
        } else if let Some(k) = self.queue.iter().position(|(i, _)| *i == id) {
            self.queue.remove(k);
            self.updates.push(Update::Finished {
                id,
                result: Err(JobError::Stopped(String::from(why))),
            });
        }
    }

    /// Everything that happened since the last call, in order.
    pub fn drain(&mut self, out: &mut Vec<Update>) {
        out.append(&mut self.updates);
    }

    /// What the phone sent by itself.
    fn arrivals(&mut self) {
        self.updates
            .extend(self.io.take_arrivals().into_iter().map(Update::Arrival));
    }

    /// Runs the listener to its next wait.
    fn hear(&mut self) {
        if !self.listening {
            return;
        }
        let (io, seed) = (&self.io, self.seed);
        let listener = self.listener.get_or_insert_with(|| {
            let mut p = station(io.clone(), seed);
            Task::new(async move { ir::listen(&mut p).await })
        });
        let over = listener.poll(io).is_some();
        // its notes are no job's
        let _ = io.take_notes();
        self.arrivals();
        if over {
            self.listener = None;
        }
    }

    /// Runs the running job to its next wait; when it ends, the next job starts at the same instant. While none runs the
    /// listener does.
    fn advance(&mut self) {
        loop {
            if self.running.is_none() {
                self.hear();
                if self.io.held() {
                    return; // the phone first
                }
                let Some((id, job)) = self.queue.pop_front() else {
                    return;
                };
                self.listener = None;
                self.io.clear_input();
                self.updates.push(Update::Started { id, what: job.what() });
                let seed = self.seed ^ u64::from(id.0).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let task = match self.radio.clone() {
                    Some(radio) => air(self.io.clone(), radio, job),
                    None => run(self.io.clone(), job, seed),
                };
                self.running = Some((id, Task::boxed(task)));
            }
            let Some((id, task)) = self.running.as_mut() else {
                return;
            };
            let id = *id;
            let done = task.poll(&self.io);
            for text in self.io.take_notes() {
                self.updates.push(Update::Note { id, text });
            }
            if let Some((done, total)) = self.io.take_progress() {
                self.updates.push(Update::Progress { id, done, total });
            }
            if let Some((done, total)) = self.io.take_counted() {
                self.updates.push(Update::Counted { id, done, total });
            }
            if let Some(what) = self.io.take_asked() {
                self.updates.push(Update::Asks { id, what });
            }
            if let Some(service) = self.io.take_standing() {
                self.updates.push(Update::Service { id, service });
            }
            match done {
                Some(result) => {
                    self.running = None;
                    self.io.clear_input();
                    self.close_session(true);
                    self.updates.push(Update::Finished { id, result });
                }
                None => return,
            }
        }
    }
}

/// The FBUS cable's `job` in the session `l`, over whichever cable it runs.
fn session(l: &mut Link, job: Job) -> Waiting<'_, Result<Outcome, JobError>> {
    match job {
        Job::Present => Box::pin(async move {
            seq::get_model(l, Duration::ZERO)
                .await
                .map(|()| Outcome::Present)
                .map_err(JobError::Fbus)
        }),
        Job::GiveVersion(text) => Box::pin(async move {
            version::give(l, &text)
                .await
                .map(Outcome::Version)
                .map_err(JobError::Fbus)
        }),
        Job::HasVersion => Box::pin(async move {
            version::ask(l, version::PATIENCE)
                .await
                .map(Outcome::HasVersion)
                .map_err(JobError::Fbus)
        }),
        Job::Sync {
            on: Transport::Fbus,
            service,
            stores,
            names,
            obex_max,
            timeout,
            ..
        } => Box::pin(async move {
            pipe::synchronise(l, service, &stores, &names, timeout, obex_max)
                .await
                .map(Outcome::Synced)
                .map_err(JobError::Link)
        }),
        Job::Identify { dialect, boot_timeout } => Box::pin(async move {
            match dialect {
                Dialect::Gnokii => seq::gnokii_identify(l, boot_timeout)
                    .await
                    .map(Outcome::GnokiiIdentity)
                    .map_err(JobError::Fbus),
                Dialect::Gammu => seq::gammu_identify(l, boot_timeout)
                    .await
                    .map(Outcome::GammuIdentity)
                    .map_err(JobError::Fbus),
            }
        }),
        Job::ReadPhonebook { memory, first, last } => Box::pin(async move {
            seq::read_phonebook(l, memory, first, last)
                .await
                .map(Outcome::Phonebook)
                .map_err(JobError::Fbus)
        }),
        Job::WritePhonebook {
            memory,
            location,
            name,
            number,
        } => Box::pin(async move {
            seq::write_phonebook(l, memory, location, &name, &number)
                .await
                .map(Outcome::PhonebookWrite)
                .map_err(JobError::Fbus)
        }),
        Job::ReadSms => Box::pin(async move { seq::read_sms(l).await.map(Outcome::Sms).map_err(JobError::Fbus) }),
        Job::Conformance => Box::pin(async move {
            seq::conformance(l, Some(seq::SMS_FOLDER_LIST))
                .await
                .map(Outcome::Conformance)
                .map_err(JobError::Fbus)
        }),
        Job::Exchange { typ, payload } => Box::pin(async move {
            seq::exchange(l, typ, &payload)
                .await
                .map(Outcome::Exchange)
                .map_err(JobError::Fbus)
        }),
        Job::Reset => Box::pin(async move { seq::reset(l).await.map(|()| Outcome::Reset).map_err(JobError::Fbus) }),
        Job::Script(s) => {
            Box::pin(async move { seq::script(l, &s).await.map(Outcome::Script).map_err(JobError::Fbus) })
        }
        Job::ReadPersonal { list, wait } => Box::pin(async move {
            personal::read(l, list, wait)
                .await
                .map(|r| r.map_or(Outcome::CardNotReady, Outcome::Personal))
                .map_err(JobError::Fbus)
        }),
        Job::FsRead { file, limit } => Box::pin(async move {
            files::read(l, &file, limit)
                .await
                .map(Outcome::File)
                .map_err(JobError::Fbus)
        }),
        Job::FsDelete(list) => Box::pin(async move {
            files::delete(l, &list)
                .await
                .map(Outcome::Deleted)
                .map_err(JobError::Fbus)
        }),
        Job::FsMakeFolder { into, name } => Box::pin(async move {
            files::make_folder(l, &into, &name)
                .await
                .map(Outcome::FolderMade)
                .map_err(JobError::Fbus)
        }),
        job => Box::pin(async move { Err(not_there(&job)) }),
    }
}

/// A job's future, owning a new session on `io`.
fn run(io: Io, job: Job, seed: u64) -> Waiting<'static, Result<Outcome, JobError>> {
    match job {
        Job::Discover { timeout } => Box::pin(async move {
            let mut p = station(io, seed);
            ir::discover(&mut p, timeout)
                .await
                .map(Outcome::Discovered)
                .map_err(JobError::Irda)
        }),
        Job::ObexConnect { timeout } => Box::pin(async move {
            let mut p = station(io, seed);
            ir::connect_obex(&mut p, timeout)
                .await
                .map(Outcome::ObexConnected)
                .map_err(JobError::Irda)
        }),
        Job::ObexPush {
            on: Transport::Irda,
            name,
            mime,
            data,
            obex_max,
            timeout,
        } => Box::pin(async move {
            let mut p = station(io, seed);
            ir::send(&mut p, &data, &name, mime.as_deref(), timeout, obex_max)
                .await
                .map(Outcome::Pushed)
                .map_err(JobError::Irda)
        }),
        Job::FolderPut(f) => Box::pin(async move {
            let mut p = station(io, seed);
            ir::folder_put(&mut p, &f.path, f.make.as_deref(), &f.objects, f.timeout, f.obex_max)
                .await
                .map(Outcome::FolderPut)
                .map_err(JobError::Irda)
        }),
        Job::ObexReceive { timeout } => Box::pin(async move {
            let mut p = station(io, seed);
            // kept in the outcome: the caller decides where the objects go
            let mut keep = |name: &str, _: &[u8]| -> Result<String, String> { Ok(String::from(name)) };
            ir::receive(&mut p, timeout, &mut keep)
                .await
                .map(Outcome::Received)
                .map_err(JobError::Irda)
        }),
        job @ (Job::Files {
            on: Transport::Irda,
            service: Service::MRouter,
            ..
        }
        | Job::Contacts {
            on: Transport::Irda, ..
        }
        | Job::Calendar {
            on: Transport::Irda, ..
        }) => called(io, job, seed),
        Job::Sync {
            on: Transport::Irda,
            service,
            stores,
            names,
            versioned,
            obex_max,
            timeout,
        } => Box::pin(async move {
            let mut p = station(io, seed);
            ir::synchronise(&mut p, service, (&stores, &names), versioned, timeout, obex_max)
                .await
                .map(Outcome::Synced)
                .map_err(JobError::Irda)
        }),
        job if job.transport() == Transport::Usb => cable(io, job),
        job if job.transport() == Transport::Fbus => Box::pin(async move {
            let dialect = match job {
                Job::Identify { dialect, .. } => dialect,
                _ => Dialect::Gnokii,
            };
            session(&mut Link::new(io, dialect), job).await
        }),
        job => Box::pin(async move { Err(not_there(&job)) }),
    }
}

/// `job` with a phone that calls the PC by itself, over infrared: its files, contacts or calendar behind mRouter.
fn called(io: Io, job: Job, seed: u64) -> Waiting<'static, Result<Outcome, JobError>> {
    Box::pin(async move {
        let (Job::Files { timeout, .. } | Job::Contacts { timeout, .. } | Job::Calendar { timeout, .. }) = job else {
            return Err(not_there(&job));
        };
        let line = Box::pin(serve(station(io, seed), MROUTER, timeout))
            .await
            .map_err(JobError::Irda)?;
        let seed = seed as u32;
        match job {
            Job::Contacts { steps, .. } => mrouter::contacts::on(line, seed, &steps, timeout)
                .await
                .map(Outcome::Contacts),
            Job::Calendar { steps, .. } => mrouter::calendar::on(line, seed, &steps, timeout)
                .await
                .map(Outcome::Calendar),
            Job::Files { steps, .. } => mrouter::files::on(line, seed, &steps, timeout)
                .await
                .map(Outcome::Files),
            job => return Err(not_there(&job)),
        }
        .map_err(JobError::Irda)
    })
}

/// `job` cannot be done on its link.
fn not_there(job: &Job) -> JobError {
    JobError::Link(Error::Protocol(format!(
        "the PC cannot do this over {} yet: {}",
        job.transport().words(),
        job.what()
    )))
}

/// The future of a job over Bluetooth, by the device `radio`.
fn air(io: Io, radio: Radio, job: Job) -> Waiting<'static, Result<Outcome, JobError>> {
    Box::pin(async move {
        match job {
            Job::Find { timeout } => bt::find(&io, &radio, timeout).await.map(Outcome::Found),
            Job::Services { timeout } => bt::services(&io, &radio, timeout).await.map(Outcome::Services),
            Job::Pair { timeout } => bt::pair(&io, &radio, timeout).await.map(|()| Outcome::Paired),
            Job::ObexPush {
                name,
                mime,
                data,
                obex_max,
                timeout,
                ..
            } => bt::push(&io, &radio, &data, &name, mime.as_deref(), timeout, obex_max)
                .await
                .map(Outcome::Pushed),
            Job::Files {
                service,
                steps,
                obex_max,
                timeout,
                ..
            } => bt::files(&io, &radio, &service, &steps, timeout, obex_max)
                .await
                .map(Outcome::Files),
            Job::Contacts { steps, timeout, .. } => {
                bt::contacts(&io, &radio, &steps, timeout).await.map(Outcome::Contacts)
            }
            Job::Calendar { steps, timeout, .. } => {
                bt::calendar(&io, &radio, &steps, timeout).await.map(Outcome::Calendar)
            }
            Job::Sync {
                service,
                stores,
                names,
                obex_max,
                timeout,
                ..
            } => Box::pin(bt::synchronise(
                &io,
                &radio,
                service,
                (&stores, &names),
                timeout,
                obex_max,
            ))
            .await
            .map(Outcome::Synced),
            job => return Err(not_there(&job)),
        }
        .map_err(JobError::Link)
    })
}

/// The future of a job over the USB cable. Each kind is a future of its own, so that a frame stays small.
fn cable(io: Io, job: Job) -> Waiting<'static, Result<Outcome, JobError>> {
    match job {
        Job::Files {
            service,
            steps,
            obex_max,
            timeout,
            ..
        } => Box::pin(async move {
            usb::session::files(&io, &service, &steps, timeout, obex_max)
                .await
                .map(Outcome::Files)
                .map_err(JobError::Link)
        }),
        Job::Sync {
            service,
            stores,
            names,
            versioned,
            obex_max,
            timeout,
            ..
        } => Box::pin(async move {
            usb::session::synchronise(&io, service, (&stores, &names), versioned, timeout, obex_max)
                .await
                .map(Outcome::Synced)
                .map_err(JobError::Link)
        }),
        Job::OnUsb { job, timeout } if job.transport() == Transport::Fbus && !matches!(*job, Job::Conformance) => {
            Box::pin(async move {
                let phone = Packets::open(&io, timeout).await.map_err(JobError::Link)?;
                let mut l = Link::on_usb(io, phone);
                let done = session(&mut l, *job).await;
                match (done, l.close().await) {
                    // the phone went: that is why it did not answer
                    (Err(_), Err(e)) => Err(JobError::Link(e)),
                    (done, _) => done,
                }
            })
        }
        job => Box::pin(async move { Err(not_there(&job)) }),
    }
}

/// A job's infrared station: addresses from `seed`; no protocol log, as its steps are the job's notes.
fn station(io: Io, seed: u64) -> Peer {
    Peer::new(
        io,
        Options {
            seed,
            log: None,
            raw: false,
        },
    )
}
