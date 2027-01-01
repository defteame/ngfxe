// SPDX-License-Identifier: MPL-2.0

//! What a running phone asks of its host ([`Host`]: the clock, the page, the canvas, the sound, the storage, the
//! microphone, the PC's module, the internet, the relay, the built-in sounds) and the folder's files it hands the
//! keeper ([`Job`]). Each core's services answer it (the web core's in its worker, the desktop's on its core thread,
//! `crate::native`); a test's host does natively.

use ngfxe_app_model::threads::{Lent, Parts};
use ngfxe_emu_proto::payload::{InputKind, InputSupply, NetAnswer, NetRequest};
use ngfxe_emu_session::Spawner;

use super::PageEvent;
use super::files::FilesFeed;
use super::pc::{PcIn, PcOut};

/// A frame of a display as a phone hands it to its host ([`Host::frame`]), beside its RGB888 pixels: `width × height`,
/// row-major, top row first.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FrameHeader {
    /// The display, by its index in the face's `displays`: 0 the main one.
    pub display: u8,
    /// Pixels per row.
    pub width: u16,
    /// Rows.
    pub height: u16,
    /// Counts the display's frames; a host that sees a jump knows frames were superseded before it drew them.
    pub generation: u64,
    /// Guest time at which the frame was completed, microseconds.
    pub guest_us: u64,
}

/// Where the translator's blocks are made, for the slices' length ([`Host::makings`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Makings {
    /// On the machine's own thread or worker (natively, or no maker): the slices as before.
    Here,
    /// On a second worker, none waiting: full-speed slices of [`super::SLICE_MAKER`].
    Away,
    /// On a second worker, with makings waiting on the loop (handed over since the last slice, or held): slices of
    /// [`super::SLICE_MAKING`] at full speed, [`super::SLICE_MAKING_US`] paced.
    Waiting,
}

/// What a phone's host gives it and does for it: the core's services it runs in, or a test's.
pub trait Host {
    /// The host's wall clock, microseconds from an arbitrary origin (the worker's `performance.now()`; natively the
    /// core's start).
    fn wall_us(&self) -> u64;
    /// Seconds since 1970 (the system's clock, the browser's `Date.now()`): `rtc.txt`'s `saved_unix`, the snapshots'
    /// names.
    fn unix(&self) -> i64;
    /// The computer's time zone now: minutes east of UTC, daylight saving included, and how many of them are daylight
    /// saving. UTC unless the host says.
    fn zone(&self) -> (i32, i32) {
        (0, 0)
    }
    /// An event for the page (`ngfxe_app_proto::protocol`).
    fn post(&mut self, e: PageEvent);
    /// A frame of one of the phone's displays, for the page's canvas of that display (drawn into it in the browser, sent
    /// to the page's transport natively).
    fn frame(&mut self, header: &FrameHeader, rgb: &[u8]);
    /// PCM for the sound's output (the browser's audio worklet, the desktop's device): the index of the first sample in
    /// the session's stream, the samples (16 kHz) and, where the phone's two channels differ in them, half its left
    /// channel less its right for each: the left is the sample and that half added, the right the sample less it.
    /// Otherwise `side` is empty and the sound is one channel.
    fn pcm(&mut self, first: u64, samples: &[i16], side: &[i16]);
    /// The output's queued sound dropped (a pause, a restore: stale sound is latency).
    fn audio_flush(&mut self);
    /// A sound begins with the samples handed on next, and all of it waits for the output's queue, as after a slowdown,
    /// though an adaptive queue plays one at once after a flush (a fast start's sounds, each said once). Nothing changes
    /// where no queue is set.
    fn audio_queue_next(&mut self) {}
    /// The kept state now, all of it or none: the die (its changed blocks, 64 KiB each, or whole) with the SIM card's
    /// contents, the clock, the die's other media and what a memory card's and a DiskOnChip's files are added. Whatever
    /// stops it, the folder holds the last state kept, whole, and the phone starts from that. In the browser's OPFS the
    /// die's blocks, the NAND's, the SIM card, the clock and what is added are one record of the journal, written at once
    /// (a memory card's that has to be written whole follows it; with a DiskOnChip's the state is kept once that is
    /// there, answered later); in IndexedDB all are one transaction, and natively
    /// one write together by the keeper (what is added laid in it), both answered later ([`Host::kept_late`]).
    ///
    /// # Errors
    /// Why it was not kept, in a person's words.
    fn persist(&mut self, p: &Persist<'_>) -> Result<Given, String>;
    /// What became of a state given before ([`Given::Later`]), once: when it was given ([`Persist::unix`]), or why it was
    /// not kept, in a person's words.
    fn kept_late(&mut self) -> Option<Result<i64, String>> {
        None
    }
    /// Whether this host adds to the end of a file beside the die ([`Persist::added`]), where the file is long and little of
    /// it changed.
    fn adds(&self) -> bool {
        false
    }
    /// Whether this host keeps a NAND by its changed blocks, with the die's ([`Persist::nand`]): the folder has it
    /// whole from the phone's start on.
    fn nand_by_blocks(&self) -> bool {
        false
    }
    /// Whether a file beside the die given before was not written, once: what was given is not in the folder.
    fn beside_lost(&mut self) -> bool {
        false
    }
    /// Why another of the phone's files (its log, a sound) is refused now, or was since this was last asked, in a person's
    /// words. A log is tried again at each [`Host::persist`].
    fn refusal(&mut self) -> Option<String> {
        None
    }
    /// The running phone's flash for the reader of its files, while they are open: in the browser posted to the page's
    /// files worker, natively given to the desktop's files helper. Nothing by default.
    fn files(&mut self, f: &FilesFeed<'_>) {
        let _ = f;
    }
    /// A file for the phone's folder, written when the host's keeper is free (snapshots, screenshots, logs, the replay
    /// log).
    fn job(&mut self, job: Job);
    /// Whether this host reckons a camera picture's hash for the replay log itself, away from the phone
    /// ([`Job::Supplied`]); otherwise the driver does, on the phone's thread.
    fn hashes_apart(&self) -> bool {
        false
    }
    /// The running phone's moment ([`super::Launch::moment`]), on a way of its own: a long write of the phone's memory in
    /// front of it must not hold it back, and of two that wait only the newer is written. Nothing by default.
    fn moment(&mut self, m: MomentFile) {
        let _ = m;
    }
    /// Why the last moment was not written, once, for the phone's log: the one before it is there still.
    fn moment_refused(&mut self) -> Option<String> {
        None
    }
    /// A file for the person, at once (a screenshot, a snapshot, a sound kept whole), never behind the folder's files
    /// ([`Host::job`]), which a phone at full speed keeps busy. The browser hands it to the page; natively the file is
    /// in the phone's folder, and only a sound kept whole goes to the page too, which lists it to play and save.
    fn download(&mut self, name: &str, bytes: Vec<u8>);
    /// A screenshot for the person, its file on the way to `path` in the phone's folder ([`Host::job`]). `true`: the host
    /// takes it to a place of its own and says where; else the driver says its path.
    fn screenshot(&mut self, path: &str, png: Vec<u8>) -> bool {
        self.download(ngfxe_app_model::store::layout::name_of(path), png);
        false
    }
    /// The PC's module, once a slice while it has work: the cables' news in, its bytes, wants and lines out; the page's
    /// content layer's in the browser, the desktop core's own natively. `None`: there is none (nothing installed on
    /// this phone, a page with no hook), and the cables stay the tools'.
    fn pc(&mut self, x: &PcIn) -> Option<PcOut> {
        let _ = x;
        None
    }
    /// Whether the host's storage work waits on the loop now (in the browser a page request: an export, an import, a
    /// phone opening; never natively): full-speed slices are then short ([`super::SLICE_IO`]).
    fn storage_waits(&self) -> bool;
    /// Where the translator's blocks are made, and whether makings wait on the loop, which sets the slices' length
    /// ([`Makings`]). [`Makings::Here`] by default (natively the compiler's thread answers within a slice).
    fn makings(&self) -> Makings {
        Makings::Here
    }
    /// The translator's blocks that came back from the makers so far (for the timeline): the browser's second worker's
    /// answers; 0 where blocks are made within a slice (natively).
    fn makings_done(&self) -> u64 {
        0
    }
    /// A key went down or up, or the buzzer got its other sound: the output cuts its queue short, so a key's own sound
    /// and that change are heard at once, never after the queue.
    fn audio_key(&mut self) {}
    /// The sink the sound goes to now, by its own number: 0 none (the default: a host that plays the sound itself, or a
    /// page whose sink is not attached yet), another for each sink attached; the motor's state is sent again to each
    /// new one ([`Host::audio_vibra`]).
    fn audio_sink(&self) -> u32 {
        0
    }
    /// The motor's state in the sound stream, in order with its sound (`@ngfxe/core`'s `src/motor.ts`): `Some(on)` from
    /// the sound sent so far on, `None` where the sound stops carrying it (paused, full speed, the phone ended or
    /// closed). The sink applies it where that sound plays, so what follows the motor follows it as heard. Nothing by
    /// default.
    fn audio_vibra(&mut self, on: Option<bool>) {
        let _ = on;
    }
    /// Whether a call is connected, from the sound sent so far on: the output keeps a call's rules meanwhile
    /// (`sound_ring::talk`). Nothing by default.
    fn audio_talk(&mut self, on: bool) {
        let _ = on;
    }
    /// The engine's compile time for generated modules on the running thread so far, microseconds (for the timeline:
    /// the browser's; 0 natively, where compiler threads make the code).
    fn compile_us(&self) -> u64 {
        0
    }
    /// The live microphone's sound queued since the last call, appended to `out` interleaved: its rate and channels, or
    /// `None` when none is attached (the default).
    fn mic(&mut self, out: &mut Vec<i16>) -> Option<(u32, u8)> {
        let _ = out;
        None
    }
    /// Drops the live microphone's queued sound: what it heard before the phone listened, or before a pause ended, is
    /// not the phone's.
    fn mic_flush(&mut self) {}
    /// The internet port's request (`--net internet=host`): the host fetches it (natively its own fetcher, in the
    /// browser the relay the page's environment names, `ngfxe-gateway`) and its answer comes back through
    /// [`Host::internet_answers`].
    ///
    /// # Errors
    /// This host has no internet for the phone, and why (the default).
    fn internet(&mut self, r: NetRequest) -> Result<(), String> {
        let _ = r;
        Err(String::from("this host has no internet for the phone"))
    }
    /// The internet's answers that have come since the last call, appended to `out`.
    fn internet_answers(&mut self, out: &mut Vec<NetAnswer>) {
        let _ = out;
    }
    /// Whether the host gives the built-in sounds (answers [`Host::sound`]): the desktop from the sounds' folder beside
    /// the program, the browser's worker by fetching them. No by default.
    fn sounds_given(&self) -> bool {
        false
    }
    /// The machine wants the built-in sound `sha256` (`ngfxe_sounds::find` says what it is): the host reads or fetches
    /// and decodes it, and its answer comes back through [`Host::sound_answers`].
    ///
    /// # Errors
    /// The host cannot give it, and why (the default).
    fn sound(&mut self, sha256: [u8; 32]) -> Result<(), String> {
        let _ = sha256;
        Err(String::from("this host has no built-in sounds"))
    }
    /// The built-in sounds the host has made ready since the last call, appended to `out`.
    fn sound_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::SoundAnswer>) {
        let _ = out;
    }
    /// The relay's ask (`--net relay=on`): the host carries the phone's own connection (natively its sockets, in the
    /// browser through the site's gateway) and the answers come back through [`Host::relay_answers`].
    ///
    /// # Errors
    /// This host has no relay, and why (the default).
    fn relay(&mut self, a: ngfxe_emu_proto::payload::RelayAsk) -> Result<(), String> {
        let _ = a;
        Err(String::from(ngfxe_app_model::internet::NO_RELAY))
    }
    /// The relay's answers that have come since the last call, appended to `out`.
    fn relay_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::RelayAnswer>) {
        let _ = out;
    }
    /// Another run begins, or this one ends: a phone opened, gone back to a snapshot, or closed. What was asked before of
    /// the internet and the relay is awaited no more: no answer to it comes out of [`Host::internet_answers`] or
    /// [`Host::relay_answers`], one still on its way neither, and the relay's links close. A phone's network numbers its
    /// requests and links itself, so another run's answer would pass for one of its own. Nothing by default (a host
    /// without either).
    fn network_flush(&mut self) {}
    /// How many of the opening phone's `parts` (its speed switches of [`ngfxe_app_model::threads::PARTS`]) may run on a
    /// thread of their own; the others stay on the main thread for the whole run. Asked once, before the first step;
    /// `core` starts such a thread. All of them by default: a host that starts none, or one that decides at every moment
    /// (the browser's worker, whose page lends its other workers).
    fn threads_most(&mut self, parts: Parts, core: Option<&Spawner>) -> u8 {
        let _ = core;
        parts.count
    }
    /// The threads the running phone's `parts` have now, and why no more; `lost` have ended by the phone's own count.
    /// None by default.
    fn threads_lent(&self, parts: Parts, lost: u8) -> Lent {
        let _ = (parts, lost);
        Lent::NONE
    }
    /// Where the host's pages come from, for people: [`ngfxe_app_model::internet::THROUGH_HOST`] by default (natively),
    /// a relay's in the browser.
    fn internet_through(&self) -> &'static str {
        ngfxe_app_model::internet::THROUGH_HOST
    }
}

/// The kept state at a moment ([`Host::persist`]).
pub struct Persist<'a> {
    /// The phone's folder.
    pub dir: &'a str,
    /// The die's path in storage.
    pub die_path: &'a str,
    /// The whole die.
    pub die: &'a [u8],
    /// The file holds another die than these blocks are told against: it is to be written whole.
    pub whole: bool,
    /// The 64 KiB blocks that changed since the last write (all of them with `whole`).
    pub blocks: &'a [usize],
    /// What is small and kept with it, whole each time: the SIM card's contents and the clock
    /// (`ngfxe_host::rtc::format`), each by its path in storage.
    pub with: &'a [(String, Vec<u8>)],
    /// The die's other media that changed, each whole by its path in storage.
    pub media: &'a [(String, Vec<u8>)],
    /// The NAND whole, and its 64 KiB blocks that changed since the last state kept, where the host keeps it by them
    /// ([`Host::nand_by_blocks`]): it is none of [`Persist::media`] then.
    pub nand: Option<(&'a [u8], &'a [usize])>,
    /// What changed on a memory card, and on a DiskOnChip, since its file was written, for that file's end, by its path in
    /// storage: kept with the rest, where the host adds to a file ([`Host::adds`]).
    pub added: &'a [(String, ngfxe_card::Addition)],
    /// The time, seconds since 1970.
    pub unix: i64,
}

impl Persist<'_> {
    /// `path`'s place in the phone's folder.
    #[must_use]
    pub fn within<'p>(&self, path: &'p str) -> &'p str {
        path.strip_prefix(self.dir).map_or(path, |p| p.trim_start_matches('/'))
    }
}

/// The file of a running phone's moment ([`Host::moment`], `ngfxe_app_shell::resume`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MomentFile {
    /// Written whole or not at all, in place of the one there.
    Keep {
        /// Its path in storage.
        path: String,
        /// What it begins with: whose moment it is.
        head: Vec<u8>,
        /// The machine's snapshot, after it.
        snapshot: Vec<u8>,
    },
    /// Taken out, whatever still waits to be written (one gone already is none to take out).
    Gone {
        /// The files' paths in storage.
        paths: Vec<String>,
    },
}

/// How a state was taken ([`Host::persist`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Given {
    /// It is kept.
    Kept,
    /// [`Host::kept_late`] says once it is, or why it is not.
    Later,
}

/// A file job ([`Host::job`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// A whole file.
    Write {
        /// Its path in storage.
        path: String,
        /// Its bytes.
        bytes: Vec<u8>,
    },
    /// A cache's file written whole (the translators' store, LLE mode's DSP translator profile): one the storage refuses
    /// is no loss (the phone's next start is colder) and is not said to the person; the host notes it in its log.
    Cache {
        /// Its path in storage.
        path: String,
        /// Its bytes.
        bytes: Vec<u8>,
    },
    /// What changed on the memory card or the DiskOnChip since its file was written, at the file's end: the web's, after
    /// the state it belongs to ([`Persist::added`]).
    Add {
        /// The file's path in storage.
        path: String,
        /// Where, and what.
        add: ngfxe_card::Addition,
    },
    /// Lines for `session.log` (the folder's path).
    Log {
        /// The log's path.
        path: String,
        /// The lines.
        lines: Vec<String>,
    },
    /// A replay log starts: its file and its header.
    ReplayOpen {
        /// The log's path.
        path: String,
        /// Its header's bytes.
        header: Vec<u8>,
    },
    /// A replay record's bytes, appended to the open log.
    Replay(Vec<u8>),
    /// A camera picture's record for the open log (`supply_record`), to be made away from the phone: given only to a host
    /// that does ([`Host::hashes_apart`]).
    Supplied {
        /// The record's epoch.
        epoch: u32,
        /// The record's step.
        step: u64,
        /// The picture.
        input: InputSupply,
    },
    /// A file taken out (one gone already is none to take out).
    Remove {
        /// Its path in storage.
        path: String,
    },
    /// A snapshot the person saved: written whole, then its name beside it (`<file>.name`). Only then is the person
    /// told it is saved, and the phone's snapshots listed again; a snapshot the storage refuses is said not saved.
    Snapshot {
        /// Its path in storage.
        path: String,
        /// Its bytes.
        bytes: Vec<u8>,
        /// The name the person gave it, if any.
        name: Option<String>,
    },
    /// A capture from before a failure: written whole; only then do the folder's oldest go, so that it keeps
    /// [`ngfxe_app_model::folder::CAPTURES_KEPT`] ([`ngfxe_app_model::folder::captures_let_go`]), and the phone's
    /// snapshots are listed again.
    Capture {
        /// Its path in storage.
        path: String,
        /// Its bytes.
        bytes: Vec<u8>,
    },
}

/// The bytes a replay log holds for an input of `kind` the phone took in at `(epoch, step)`, by its hash.
pub(crate) fn supply_record((epoch, step): (u32, u64), kind: InputKind, sha256: [u8; 32]) -> Vec<u8> {
    let record = ngfxe_emu_session::replay::supplied(epoch, step, kind, sha256);
    ngfxe_emu_proto::encode_replay_record(&record).unwrap_or_default()
}

impl Job {
    /// Whether it appends to a file (the session log's lines, a replay record), which the browser's keeper batches
    /// (`crate::keeper`).
    #[must_use]
    pub fn appends(&self) -> bool {
        matches!(self, Job::Log { .. } | Job::Replay(_) | Job::Supplied { .. })
    }

    /// Its file's path in storage; none for a replay record, which goes to the open log.
    #[must_use]
    pub fn path(&self) -> Option<&str> {
        match self {
            Job::Write { path, .. }
            | Job::Cache { path, .. }
            | Job::Add { path, .. }
            | Job::Log { path, .. }
            | Job::ReplayOpen { path, .. }
            | Job::Remove { path }
            | Job::Snapshot { path, .. }
            | Job::Capture { path, .. } => Some(path),
            Job::Replay(_) | Job::Supplied { .. } => None,
        }
    }
}

/// A `ngfxe_host::files::Store` that turns the session's writes into jobs (the rewind ring's captures through
/// `RewindFiles`): nothing is read or created in place.
#[derive(Default)]
pub(super) struct JobStore {
    jobs: core::cell::RefCell<Vec<Job>>,
}

impl JobStore {
    pub(super) fn take(&self) -> Vec<Job> {
        core::mem::take(&mut *self.jobs.borrow_mut())
    }
}

impl ngfxe_host::files::Store for JobStore {
    type File = std::io::Cursor<Vec<u8>>;

    fn read(&self, _path: &str, _limit: Option<u64>) -> Result<Vec<u8>, ngfxe_host::files::ReadError> {
        Err(ngfxe_host::files::ReadError::Missing)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.jobs.borrow_mut().push(Job::Capture {
            path: path.to_owned(),
            bytes: bytes.to_vec(),
        });
        Ok(())
    }

    fn create(&self, _path: &str) -> std::io::Result<Self::File> {
        Err(std::io::Error::other("the web keeps no file open for writing in place"))
    }
}
