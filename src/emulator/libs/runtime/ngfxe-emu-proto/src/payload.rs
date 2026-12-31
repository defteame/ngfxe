// SPDX-License-Identifier: MPL-2.0

//! The plain data the session's commands, events, status and report carry ([`crate::api`]): printed lines, the inputs
//! a model asks for, snapshots and screenshots, how a run ends, and the network's asks and answers.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::common::Stream;

/// A printed line: its stream and its exact text without the newline. `ngfxe run` prints it as it is; the native
/// frontends render it or its event's fields as they like.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Line {
    /// The stream it is printed on.
    pub stream: Stream,
    /// The text, without the newline.
    pub text: String,
}

impl Line {
    /// A line on stdout.
    #[must_use]
    pub fn out(text: impl Into<String>) -> Line {
        Line {
            stream: Stream::Stdout,
            text: text.into(),
        }
    }

    /// A line on stderr.
    #[must_use]
    pub fn err(text: impl Into<String>) -> Line {
        Line {
            stream: Stream::Stderr,
            text: text.into(),
        }
    }
}

/// A power transition (the `power` and `reset` lines).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PowerEvent {
    /// The step count.
    pub step: u64,
    /// What happened.
    pub kind: PowerKind,
    /// The line.
    pub line: Line,
}

impl PowerEvent {
    /// Why the phone went off: a power-off line's words after the step. The line is
    /// `power     OFF at step N: <cause><then>` (the assembly's `machine_event_line`): the UEM's cause, which may hold
    /// a colon, then what happens next (` -- off until …`, ` -- the run ends here`). Empty for a line without them;
    /// `None` for any other transition.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        (self.kind == PowerKind::Off).then(|| self.line.text.split_once(": ").map_or("", |(_, why)| why))
    }
}

/// What a [`PowerEvent`] is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PowerKind {
    /// PURX released: the phone boots.
    On,
    /// The UEM switched the phone off.
    Off,
    /// A software reset (CTSIARR).
    Reset,
    /// Nothing can switch the phone on any more.
    NothingWakes,
}

/// A line of the virtual network (`NET  …`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NetEvent {
    /// The step count.
    pub step: u64,
    /// The line.
    pub line: Line,
}

/// A message of the firmware's OSMO trace.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OsmoLine {
    /// The step count.
    pub step: u64,
    /// The OSMO port.
    pub port: u8,
    /// The line.
    pub line: Line,
}

/// Any other line a model or the runner prints, in order with the rest (`ngfxe-emu-core`'s `DiagEvent`, the runner's
/// lines).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Diagnostic {
    /// The step count.
    pub step: u64,
    /// The line.
    pub line: Line,
}

/// A finding of `Shadow`'s comparator (`--dsp shadow`), which checks the DSP's records against the HLE's predictions
/// as they happen. A diagnostic event, never state; its line is the comparator's, after `SHADOW `.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ShadowEvent {
    /// The step count.
    pub step: u64,
    /// What was found.
    pub kind: ShadowKind,
    /// The line.
    pub line: Line,
}

/// What a [`ShadowEvent`] found (each kind counted apart).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShadowKind {
    /// A paired record differs in a compared (\[C\]) field.
    Mismatch,
    /// A pair lies outside its class's window.
    Window,
    /// A predicted record the DSP did not post within the window.
    Missing,
    /// A record the DSP posted that was not predicted within the window, or of no class.
    Extra,
    /// The model posted a record the evidence map has no class for.
    Unmapped,
}

/// A line of the scripted user (`SCN …`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScenarioEvent {
    /// The step count.
    pub step: u64,
    /// What happened.
    pub kind: ScenarioKind,
    /// The line.
    pub line: Line,
}

/// What a [`ScenarioEvent`] is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScenarioKind {
    /// `SCN ok`: a checkpoint's screen was seen.
    Checkpoint,
    /// `SCN mark`.
    Mark,
    /// `SCN key`: the script pressed a key.
    Key,
    /// `SCN FAIL`.
    Fail,
    /// `SCN result PASS|FAIL`: the script ended.
    Result {
        /// It passed.
        passed: bool,
    },
    /// Any other `SCN` line.
    Other,
}

/// A snapshot the session took: at a `--snapshot-at` point, for `Command::SaveSnapshot`, or at the run's end.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SnapshotTaken {
    /// The step count at whose top it was taken.
    pub step: u64,
    /// Why.
    pub cause: SnapshotCause,
    /// The D4SN file's bytes.
    pub bytes: Vec<u8>,
}

/// Why a [`SnapshotTaken`] was taken.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SnapshotCause {
    /// A `--snapshot-at` point (its index in the options' list).
    Point(u16),
    /// `Command::SaveSnapshot`.
    Command,
    /// `--snapshot-out` at the run's end.
    End,
    /// The rewind ring's capture.
    Rewind,
}

/// A frame copied out, RGB888, row-major, top row first: for `Command::Screenshot`, or where the runner writes a
/// screenshot ([`ShotCause`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shot {
    /// The display.
    pub display: crate::common::DisplayId,
    /// The step count it was taken at.
    pub step: u64,
    /// Pixels per row.
    pub width: u16,
    /// Rows.
    pub height: u16,
    /// `width × height × 3` bytes.
    pub rgb: Vec<u8>,
    /// Why: which file the runner writes it to, and whether it prints a line.
    pub cause: ShotCause,
}

/// Why a [`Shot`] was taken.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShotCause {
    /// `Command::Screenshot`: the frontend's to place.
    Command,
    /// `--shot-every` when the panel changed since the last (item 17's screenshot): the runner writes
    /// `<--screenshot>-<step>.png` and prints `screen wrote -> …` unless `--quiet`.
    Every,
    /// `--screenshot` at the end of the run: the runner writes the file `--screenshot` names.
    End,
    /// A scenario checkpoint's shot (`--scenario-shots`): the runner writes this path and prints a line only when the
    /// write fails.
    Scenario(String),
}

/// A failure that triggers the rewind ring (`--rewind`): an assert or an unplanned reset (the panic check at the
/// landmarks), the instruction's abort, a starved watchdog or a model's stop (item 20), a failed scenario (the end of
/// the run). The frontend writes the ring's oldest capture as a snapshot file, once per capture, and prints the ring's
/// lines, which depend on that write.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RewindFailure {
    /// What failed, as the line names it (`assert hw.c:432`, the firmware's module and line; `reset 0x0E UNDEF_ABORT`,
    /// `data abort`, `watchdog starved`, `model stop`, `scenario failed`).
    pub what: String,
    /// The step it failed at.
    pub step: u64,
    /// The firmware reset the phone by itself, for a reason of its own: no assert, abort or other failure.
    pub reset: bool,
    /// The run goes on where it would have ended: the phone restarts by its own reset
    /// ([`RunOptions::restarts`](crate::options::RunOptions::restarts)).
    pub restarts: bool,
    /// The ring's oldest capture; `None`: the ring holds none.
    pub capture: Option<RewindCapture>,
}

/// A capture of the rewind ring, as a snapshot file.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RewindCapture {
    /// The step it was taken at: the file is `<--rewind-out>` named for it.
    pub step: u64,
    /// Its number in the ring, monotone: a frontend writes each capture once.
    pub seq: u64,
    /// The D4SN file's bytes.
    pub bytes: Vec<u8>,
}

/// Where the runner does host work at the end of the run, between the report's tables. A frontend does its own work
/// there, so its lines print in the same place.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HostPoint {
    /// The sound is complete (`drain_audio` has every sample): the runner closes `--audio-out` here and prints its
    /// line.
    AudioEnd,
    /// The runner prints each host link's report here (`--fbus-tcp`, then `--ir-tcp`) and closes it.
    LinksEnd,
}

/// What the camera sees: a picture the frontend decoded (`--camera FILE`, the launcher's choice), RGB888 row-major.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Scene {
    /// Its name (from its file).
    pub name: String,
    /// Pixels per row.
    pub width: u16,
    /// Rows.
    pub height: u16,
    /// `width × height × 3` bytes.
    #[serde(with = "serde_bytes")]
    pub rgb: Vec<u8>,
}

/// What the microphone hears: mono signed 16-bit PCM at any rate (`--mic`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pcm {
    /// Samples per second.
    pub rate: u32,
    /// The samples.
    pub samples: Vec<i16>,
}

/// The layout of a live camera's frame (`Command::CameraFrame`) as the host's capture hands it over: row-major, top
/// row first, no padding between rows.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FrameFormat {
    /// Three bytes a pixel, red first (a native capture's RGB24, turned right way up).
    Rgb888,
    /// Four bytes a pixel, red first, alpha last and ignored (a canvas's `getImageData`, a `VideoFrame` copied as
    /// RGBA).
    Rgba8888,
    /// Four bytes a pixel, blue first, the fourth ignored (Windows' RGB32, a `VideoFrame` in BGRA or BGRX).
    Bgra8888,
}

impl FrameFormat {
    /// Bytes a pixel.
    #[must_use]
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            FrameFormat::Rgb888 => 3,
            FrameFormat::Rgba8888 | FrameFormat::Bgra8888 => 4,
        }
    }
}

/// An input a model asks for while the machine runs (`Event::Need`), answered by `Command::Supply`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum InputKind {
    /// The camera's scene.
    CameraScene,
    /// The microphone's sound.
    Mic,
    /// A built-in sound, answered by `Command::SoundAnswer` and logged by its SHA-256 alone.
    Sound,
}

/// A built-in sound from the host, the answer to the session's `SoundRequest` (`ngfxe_sounds::find` says what a
/// SHA-256 names).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SoundAnswer {
    /// The SHA-256 the machine named.
    pub sha256: [u8; 32],
    /// The sound.
    pub data: SoundData,
}

/// A built-in sound's content: a decoding's samples (interleaved, at the rate and channels the set names for it), or
/// an item's frames as stored.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoundData {
    /// Samples.
    Pcm(Vec<i16>),
    /// Frames.
    Frames(Vec<u8>),
}

/// The answer to an input need.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputSupply {
    /// A camera scene.
    Camera(Scene),
    /// Microphone sound.
    Mic(Pcm),
}

impl InputSupply {
    /// Which need it answers.
    #[must_use]
    pub fn kind(&self) -> InputKind {
        match self {
            InputSupply::Camera(_) => InputKind::CameraScene,
            InputSupply::Mic(_) => InputKind::Mic,
        }
    }
}

/// A value of a report section, for the structured renderers (JSON).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReportValue {
    /// A count or an unsigned quantity.
    U64(u64),
    /// A signed quantity.
    I64(i64),
    /// A flag.
    Bool(bool),
    /// Text.
    Text(String),
}

/// One table of the end-of-run report: its lines and, for the structured renderers, the values they show.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReportSection {
    /// The section's name: its lines' prefix (`steps`, `cpu`, `aborts`, `upp8m`, `uem-wdog`, …).
    pub name: String,
    /// Its lines, in order.
    pub lines: Vec<Line>,
    /// The values, named.
    pub values: Vec<(String, ReportValue)>,
}

/// Whether the phone has power.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PowerState {
    /// Switched off (the UEM's `PWR_OFF`).
    #[default]
    Off,
    /// The power-up sequence runs; PURX not yet released.
    PoweringUp,
    /// On.
    On,
}

/// The battery as the status shows it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct BatteryStatus {
    /// A Li-ion cell's charge in ‰; `None`: VBAT pinned at the board's (or `--adc`'s) reading.
    pub cell_permille: Option<u32>,
    /// What VBAT reads, mV (by the phone's default calibration).
    pub vbat_mv: u32,
    /// The charge switch is closed.
    pub charging: bool,
}

/// What is plugged in.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Plugs {
    /// A charger.
    pub charger: bool,
    /// A headset.
    pub headset: bool,
    /// The USB cable.
    pub usb: bool,
    /// A SIM card is in the holder.
    pub sim: bool,
}

/// The network as the status shows it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct NetworkStatus {
    /// There is a cell (`--net off`: none).
    pub cell: bool,
    /// The phone has registered (a location update was accepted).
    pub registered: bool,
    /// The cell offers GPRS.
    pub gprs: bool,
}

/// The call, as the network sees it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CallState {
    /// No call.
    #[default]
    Idle,
    /// A call for the phone is ringing.
    Incoming {
        /// The caller.
        from: String,
    },
    /// The phone is calling out.
    Outgoing {
        /// The number called.
        to: String,
    },
    /// A call is up.
    Active,
}

/// How a run ends, given as its exit status (`ngfxe` maps it onto the host services' table).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExitKind {
    /// Success; an abort taken or a guest reset still exits 0.
    Ok,
    /// A malformed option or a refused combination.
    Usage,
    /// A file cannot be read or created.
    Io,
    /// The machine cannot be built as asked: an illegal board, an image that does not fit, an unknown panel.
    Refused,
    /// The image does not decode as a DCT-4 MCU image.
    Undecodable,
    /// The scenario failed.
    ScenarioFailed,
    /// Out of memory, or a model's build failed.
    Internal,
    /// `--snapshot-in` was refused.
    SnapshotRefused,
    /// The flash check failed.
    FlashCheckFailed,
}

/// Where in the machine's build an open was refused. A session reports the first refusal in this order. The image,
/// die, `--pmm` and `--ppm` stages lay the die.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OpenStage {
    /// The image: cannot be read, empty or too large.
    Image,
    /// Two identity blocks and no `--board`.
    Identity,
    /// The board: unknown, illegal for the image.
    Board,
    /// The silicon's backend or flash base.
    Silicon,
    /// `--keys` against the board's key names.
    Keys,
    /// The image against the NOR: too large, `--flash` not a whole die.
    Die,
    /// `--pmm`.
    Pmm,
    /// `--ppm`.
    Ppm,
    /// The entry point does not decode.
    Entry,
    /// Memory regions, the NOR attach, the chipset build.
    Build,
    /// `--lcd`.
    Panel,
    /// `--camera`.
    Camera,
    /// `--adc`.
    Adc,
    /// `--battery`.
    Battery,
    /// `--rtc`.
    Rtc,
    /// `--sim`.
    Sim,
    /// `--mic`.
    Mic,
    /// The OSMO window.
    Osmo,
    /// `--trace` cannot be written.
    Trace,
    /// The flash check.
    FlashCheck,
    /// `--fold-at`.
    FoldAt,
    /// `--scenario`.
    Scenario,
    /// `--fbus-tcp`.
    FbusTcp,
    /// `--ir-tcp`.
    IrTcp,
    /// `--audio-out` could not be created.
    AudioOut,
    /// The state registry.
    Registry,
    /// `--snapshot-in` refused.
    Restore,
    /// `--rewind`'s first capture refused.
    Rewind,
    /// `--dsp`: a mode this build does not run, refused before anything is read. Listed last so the other stages
    /// keep their places.
    Dsp,
}

/// How a run came to its end (the run is over; `finish` it).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RunEnd {
    /// The phone is off and nothing can switch it on ("the run ends"); an interactive session gets `RunStop::Off`
    /// instead and waits for the power key.
    NothingWakes,
    /// The scenario ended.
    Scenario {
        /// It passed.
        passed: bool,
    },
    /// The FBUS script is done (`--fbus-until`'s grace ran out, the walk finished).
    FbusScript,
    /// A model stopped the run (the node's report line).
    ModelStop(String),
    /// The step agent halted before its count moved (a breakpoint, a watchpoint, a halt).
    Halted(String),
}

/// A request's method (the internet port).
pub type NetMethod = ngfxe_net_vocab::internet::Method;

/// What the operator's gateway asks the host (the internet port).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NetAsk {
    /// A page: `url` fetched with `method`, the `headers` the gateway sends upstream (the phone's `User-Agent`,
    /// `Accept` …) and a Post's `body`. The host upgrades `http://` to `https://` where the site offers it and follows
    /// redirects; the answer names the URL the page came from.
    Fetch {
        /// The method.
        method: NetMethod,
        /// The URL, absolute (`http://` or `https://`), ASCII (other octets percent-encoded).
        url: String,
        /// The headers, `(name, value)`.
        headers: Vec<(String, String)>,
        /// A Post's body.
        #[serde(with = "serde_bytes")]
        body: Vec<u8>,
    },
    /// Whether `name` exists on the internet (the operator's DNS answers the phone).
    Resolve {
        /// The name, dotted.
        name: String,
    },
    /// `name`'s address on the internet, answered [`NetOutcome::Address`]. Asked only with the relay on, when the
    /// operator's DNS gives the phone the site's own address.
    Lookup {
        /// The name, dotted.
        name: String,
    },
}

/// A request for the host (`Event::InternetRequest`): its id, which the answer names, and what it asks.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NetRequest {
    /// Its id.
    pub id: u32,
    /// What.
    pub ask: NetAsk,
}

/// Why the host has no page; the gateway's page tells the phone.
pub type NetFailure = ngfxe_net_vocab::internet::Failure;

/// A failed request: [`NetOutcome::Failed`]'s fields, as a host's steps return them before it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetFailed {
    /// Why.
    pub why: NetFailure,
    /// The host's words (a line).
    pub detail: String,
}

impl NetFailed {
    /// A failure `why`, with the host's `detail`.
    #[must_use]
    pub fn new(why: NetFailure, detail: impl Into<String>) -> NetFailed {
        NetFailed {
            why,
            detail: detail.into(),
        }
    }
}

impl From<NetFailed> for NetOutcome {
    fn from(f: NetFailed) -> NetOutcome {
        NetOutcome::Failed {
            why: f.why,
            detail: f.detail,
        }
    }
}

/// What the host answered.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NetOutcome {
    /// A page, after the host's redirects.
    Page {
        /// The HTTP status.
        status: u16,
        /// The URL it came from.
        url: String,
        /// Its `Content-Type` (empty: none).
        content_type: String,
        /// Its body.
        #[serde(with = "serde_bytes")]
        body: Vec<u8>,
        /// Its `Set-Cookie` values, for the gateway's cookie jar (the gateway keeps the phone's cookies; the phone
        /// never sees them).
        set_cookies: Vec<String>,
    },
    /// The name exists (a [`NetAsk::Resolve`]).
    Resolved,
    /// Nothing: why, and the host's words (a line).
    Failed {
        /// Why.
        why: NetFailure,
        /// The host's words.
        detail: String,
    },
    /// A name's first IPv4 address (a [`NetAsk::Lookup`]). Only a log of a session with the relay holds one.
    Address {
        /// The address.
        addr: [u8; 4],
    },
}

/// The host's answer to request `id` (`Command::InternetAnswer`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NetAnswer {
    /// The request's id.
    pub id: u32,
    /// What.
    pub outcome: NetOutcome,
}

/// One part of a multimedia message between the host and the network's MMSC: a picture, a text, a sound, the
/// presentation ([`crate::Command::MmsIn`], [`crate::Event::MmsSent`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct MmsPart {
    /// Its media type, with its `charset` where it names one (`text/plain; charset=utf-8`, `image/jpeg`).
    pub content_type: String,
    /// Its name (`photo.jpg`; empty: the MMSC names it).
    pub name: String,
    /// Its octets.
    pub data: Vec<u8>,
}

/// A mail in the phone's mailbox at the operator's mail service ([`Mailbox`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct KeptMail {
    /// Its number, never given twice.
    pub number: u32,
    /// Its flags, as the service has them (`ngfxe-ipnet`'s `mail::flag`).
    pub flags: u8,
    /// When it came, seconds since 1970-01-01 by the network's clock.
    pub date: u64,
    /// The message (RFC 5322); `None` for one the host was told before.
    pub message: Option<Vec<u8>>,
}

/// The phone's mailbox at the operator's mail service, as a host keeps it ([`crate::Event::Mailbox`],
/// [`crate::Command::MailboxBack`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Mailbox {
    /// The next mail's number.
    pub next: u32,
    /// The mails, oldest first.
    pub mails: Vec<KeptMail>,
}

/// An entry of the operator's Sync service: a contact, an appointment, a task or a note
/// ([`crate::Command::SyncIn`], [`SyncReport`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct SyncEntry {
    /// Its media type (`text/x-vcard`, `text/x-vcalendar`, `text/plain`).
    pub content_type: String,
    /// The card or the calendar that holds it alone, or a note's text.
    pub data: Vec<u8>,
}

/// Which store of the Sync service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncStore {
    /// The contacts.
    Contacts,
    /// The calendar, with the tasks.
    Calendar,
    /// The notes.
    Notes,
}

/// What a synchronisation did to one store so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SyncCounts {
    /// The store.
    pub store: SyncStore,
    /// Entries that came from the phone.
    pub added: u32,
    /// Entries the phone changed.
    pub changed: u32,
    /// Entries the phone deleted.
    pub deleted: u32,
    /// Changes the phone took.
    pub sent: u32,
    /// Changes it refused.
    pub refused: u32,
}

/// Where a synchronisation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncStage {
    /// The phone has not synchronised.
    None,
    /// It is at it.
    Running,
    /// It finished.
    Done,
    /// It stopped before the end: it said so, or closed its connection.
    Ended,
    /// It fell silent before the end.
    Silent,
}

/// What the operator's Sync service tells the host ([`crate::Event::Sync`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SyncReport {
    /// Where the last synchronisation stands.
    pub stage: SyncStage,
    /// What it did, for each store it is about.
    pub counts: Vec<SyncCounts>,
    /// Every entry the service keeps, contacts first, where they may have changed; `None` while the phone is at it.
    pub entries: Option<Vec<SyncEntry>>,
    /// Those of `entries`, by their places there, that went to the phone without a word of it since: it may have them,
    /// and they go again only when asked to ([`crate::Command::SyncIn`]'s `again`).
    pub unsure: Vec<u32>,
    /// What the phone didn't take in the last synchronisation: it hasn't it, or not as it is here.
    pub refused: Vec<SyncEntry>,
    /// The phone went off in the middle of a synchronisation and no longer knows what is new or changed on it: what is here
    /// may lack some of its entries.
    pub short: bool,
}

/// A picture the phone uploads to the operator's picture server ([`crate::Event::Upload`]). One comes at a time: the next
/// word is about the same picture until it is here or broken off.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Upload {
    /// It is coming.
    Coming {
        /// Its file's name, as the phone gives it.
        name: String,
        /// The octets of its request that are here.
        done: u32,
        /// Of.
        total: u32,
    },
    /// It is here, whole.
    Here {
        /// Its file's name, as the phone gives it.
        name: String,
        /// Its octets.
        data: Vec<u8>,
    },
    /// Not all of it came: the phone stopped, or its connection ended.
    Broken,
}

/// The result of a suite offered over the air ([`crate::Command::OtaOffer`]): its descriptor's address on the
/// operator, or why it was not offered, and the line printed.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OtaAnswer {
    /// The step count.
    pub step: u64,
    /// The descriptor's address (`http://apps.operator/GPS.jad`), or why the suite was not offered.
    pub offered: Result<String, String>,
    /// The line: on stdout naming the address, on stderr saying why not.
    pub line: Line,
}

/// Why a relay link failed or never opened.
pub type RelayFailure = ngfxe_net_vocab::relay::Failure;

/// What the operator's gateway asks the host for the relay (`Event::RelayAsk`): a phone's TCP connection to the
/// internet opened, written to or closed, or a datagram.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RelayAsk {
    /// Open link `id`: TCP to `addr`:`port`.
    Open {
        /// The link's id.
        id: u32,
        /// The far address.
        addr: [u8; 4],
        /// The far port.
        port: u16,
    },
    /// Octets the phone sent on TCP link `id`.
    Send {
        /// The link's id.
        id: u32,
        /// The octets.
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
    /// Close link `id` (the phone closed or reset it, or it reached a gateway limit).
    Close {
        /// The link's id.
        id: u32,
    },
    /// A datagram the phone sent on UDP flow `id`, for `addr`:`port`.
    Datagram {
        /// The flow's id.
        id: u32,
        /// The far address.
        addr: [u8; 4],
        /// The far port.
        port: u16,
        /// The datagram.
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
}

/// What the host answers the relay (`Command::RelayAnswer`, logged whole).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RelayAnswer {
    /// TCP link `id` is open.
    Opened {
        /// The link's id.
        id: u32,
    },
    /// Link `id` failed, or never opened.
    Failed {
        /// The link's id.
        id: u32,
        /// Why.
        why: RelayFailure,
        /// The host's words (a line).
        detail: String,
    },
    /// Octets from the far end on TCP link `id`.
    Data {
        /// The link's id.
        id: u32,
        /// The octets.
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
    /// The far end closed TCP link `id`.
    Closed {
        /// The link's id.
        id: u32,
    },
    /// A datagram from the far end on UDP flow `id`.
    Datagram {
        /// The flow's id.
        id: u32,
        /// The datagram.
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
}

impl RelayAsk {
    /// The link it is for.
    #[must_use]
    pub const fn id(&self) -> u32 {
        match self {
            RelayAsk::Open { id, .. }
            | RelayAsk::Send { id, .. }
            | RelayAsk::Close { id }
            | RelayAsk::Datagram { id, .. } => *id,
        }
    }
}

impl RelayAnswer {
    /// The link it is for.
    #[must_use]
    pub const fn id(&self) -> u32 {
        match self {
            RelayAnswer::Opened { id }
            | RelayAnswer::Failed { id, .. }
            | RelayAnswer::Data { id, .. }
            | RelayAnswer::Closed { id }
            | RelayAnswer::Datagram { id, .. } => *id,
        }
    }
}
