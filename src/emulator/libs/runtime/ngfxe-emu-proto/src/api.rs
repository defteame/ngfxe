// SPDX-License-Identifier: MPL-2.0

//! The session's API values: what a frontend sends ([`Command`]), what it drains ([`Event`]), the end-of-run report
//! ([`Report`]) and the replay log's header and records ([`ReplayHeader`], [`ReplayRecord`]). The session, the replay
//! log and `ngfxe run --json` use them as they are. Postcard writes no names, so the order of variants and fields is
//! the format (`tests/saved_formats.rs` pins the bytes).
//!
//! # Where a command lands
//!
//! The session's `run` stops only at the top of a step, before item 1. A command given there goes to the driver of its
//! scripted twin and lands in that driver's slot of the step (`docs/architecture/machine.md#the-host-side`). It is
//! logged with that step, and when it reaches a model it ends the quiet window (the runner rule). So an interactive
//! session converts one for one to `--keys`, `--sms-in` and the like, and a replay reproduces it exactly. Each variant
//! names its slot; "the top of the step" is the stop the command was given at.
//!
//! The host's answers for the network ([`Command::InternetAnswer`], [`Command::RelayAnswer`], [`Command::PocFrame`],
//! [`Command::MmsIn`], [`Command::OtaOffer`], [`Command::MailIn`], [`Command::MailboxBack`], [`Command::SyncIn`],
//! [`Command::SyncBack`]) are live sources. Each is logged whole when the network takes it, so the log alone replays
//! with no network or link; one it does not take is dropped with a line and not logged.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::common::{DisplayId, KeyId, LightChange, LinkId, MediaSlot, PlugAction, PlugAt, PoseId, RtcState, SensorId};
use crate::options::{BatteryOptions, SessionOptions, SettingsFormat};
use crate::payload::{
    Diagnostic, FrameFormat, HostPoint, InputKind, InputSupply, Line, Mailbox, MmsPart, NetAnswer, NetEvent,
    NetRequest, OsmoLine, OtaAnswer, PowerEvent, RelayAnswer, RelayAsk, ReportSection, RewindFailure, ScenarioEvent,
    ShadowEvent, Shot, SnapshotTaken, SoundAnswer, SyncEntry, SyncReport, Upload,
};
use crate::position::Notice;

/// A command from the frontend to the session. Commands are applied in the order given, each in its slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// A key edge. Slot: item 17's inputs of the next step, as `--keys`. A key-up for a key the session does not hold
    /// is dropped and counted.
    Key {
        /// The key, from the board's key set.
        key: KeyId,
        /// Pressed or released.
        down: bool,
    },
    /// A press held for `ms` of guest time: the power key (1,500 ms), the headset button (300 ms), a tap (the
    /// `--keys` default hold, 3 M steps). Slot: item 17a of the next step for the press, and of the step `ms` later
    /// for the release, as `--keys STEP:KEY:HOLD`.
    Hold {
        /// The key.
        key: KeyId,
        /// How long, in ms of guest time.
        ms: u32,
    },
    /// A plug in or out, resolved against the machine's state at the applied step: the board's plug key that carries
    /// the accessory (`Board::connectors`) moves as `--keys`'s `charger`, `headset` and `simout` move it. A connector
    /// the board lacks, or an accessory it does not take, is unsupported. Slot: item 17a of the next step. On disk by
    /// its number in [`PlugAt::RECORDED`].
    Plug {
        /// The accessory at its connector.
        what: PlugAt,
        /// In, out, or the other way.
        action: PlugAction,
    },
    /// A touch on a display, refused on a board without a touch screen. Slot: item 17a.
    Pointer {
        /// The display.
        display: DisplayId,
        /// Column.
        x: u16,
        /// Row.
        y: u16,
        /// Touching.
        down: bool,
    },
    /// A sensor's reading (on the DCT-4 boards a UEM ADC channel, as `--adc`). Slot: item 17a.
    Sensor {
        /// Which.
        id: SensorId,
        /// The reading.
        value: i32,
    },
    /// The service centre has a short message for the phone. Slot: the network host pump (item 17) at its next
    /// 4,096-step point, as `--sms-in`.
    SmsIn {
        /// The originator: a number or a name ([`crate::sms::sender`]).
        from: String,
        /// The text.
        text: String,
    },
    /// A call for the phone. Slot: item 17g, as `--call-in`.
    CallIn {
        /// The caller.
        from: String,
    },
    /// The far end clears the call. Slot: item 17g, as `--hangup`.
    Hangup,
    /// The battery changes: pinned again, or a cell at a new charge. Refused with a line while the machine runs (the
    /// battery's sections are the build's); the options set it at the open.
    Battery(BatteryOptions),
    /// Stop guest time: the session's `run` returns `RunStop::Paused` until [`Command::Resume`]. Slot: the top of the
    /// step (item 1). Not logged: a replay does not pause.
    Pause,
    /// Let guest time run again. Slot: the top of the step; not logged.
    Resume,
    /// Copy out the frame of the display that is seen ([`Event::Screenshot`]): the main one, or a closed clamshell's
    /// cover. Slot: the top of the step; logged.
    Screenshot,
    /// Save the whole machine ([`Event::Snapshot`]), byte-identical to `--snapshot-at` at this step. Slot: the top of
    /// the step (item 2's); logged.
    SaveSnapshot,
    /// Load a snapshot in two phases: the current registry is kept and the load is tried; a refusal restores the kept
    /// copy, and a failed restore leaves the session broken (`RunStop::Broken`). After a load the host links are
    /// re-plugged, the held-key set is cleared without edges, the audio ring is flushed and [`Event::Restored`] starts
    /// a new epoch. Slot: the top of the step; logged as the file's SHA-256.
    LoadSnapshot(Vec<u8>),
    /// Bytes from a host link's peer to the phone. Slot: the link pump (item 17's host links) at its next 1 ms point.
    LinkBytes {
        /// The link.
        link: LinkId,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// The answer to an [`Event::Need`]. Slot: the top of the step where the model asked; logged as the blob's
    /// SHA-256. With it a replay gives back what a live session took in. A camera scene goes in front of the lens as a
    /// [`Command::CameraFrame`] does; one without pixels ends the live picture, and one named `options::PATTERN` puts
    /// the camera's test card there from then on (a frontend's choice while the phone runs). Microphone sound goes
    /// into the live microphone's stream as it is (8 kHz; another rate is refused with a line), whether or not the
    /// phone listens.
    Supply(InputSupply),
    /// A live camera's frame, pushed from the host. Slot: the top of the step. Converted once (to RGB888, cut to the
    /// sensor's aspect, a larger one area-averaged to its size) and put in front of the lens for the camera's next
    /// picture. Logged as a [`ReplayEntry::Supply`] of the converted picture once the camera has read it; a frame
    /// replaced unread is not logged. A frame with no pixels ends the live picture: the camera sees the session's
    /// opening scene again (black under `--camera live`). The camera asks for each next frame with [`Event::Need`], at
    /// most the sensor's 15 a second. Dropped with a line on a board without a camera or when the pixels do not match
    /// the size.
    CameraFrame {
        /// Pixels per row.
        width: u16,
        /// Rows.
        height: u16,
        /// The layout.
        format: FrameFormat,
        /// `width × height × format.bytes_per_pixel()` bytes, row-major, top row first.
        data: Vec<u8>,
    },
    /// A live microphone's sound, pushed from the host. Slot: the top of the step. Mixed to mono, resampled to 8 kHz
    /// (the ratio steered by at most ±0.5 % toward a 60 ms queue) and queued in the microphone's guest-time stream
    /// (`ngfxe-part-audio`'s `Mic`), which the DSP's speech port reads. Taken in only while the phone listens (a call,
    /// the recorder, a voice tag) and then logged as a [`ReplayEntry::Supply`] of the 8 kHz samples; other sound is
    /// dropped, unlogged. The first push makes the microphone live, even without `--mic live`; a push with no samples
    /// returns it to the `--mic` file's sound, or silence.
    MicPcm {
        /// Samples per second per channel.
        rate: u32,
        /// Interleaved channels.
        channels: u8,
        /// The samples.
        samples: Vec<i16>,
    },
    /// Opens a host link the session was not opened with (`--fbus-tcp` and `--ir-tcp` open the others) to a far end in
    /// process, such as the virtual PC (`docs/architecture/apps.md#content-install`), as a cable goes into a phone
    /// that is on. Slot: the top of the step; logged. From then on the link is pumped as any open one, its countdown
    /// to item 17's 1 ms points starting here, as at a restore's re-plug. What left the phone's pin with no cable
    /// plugged is dropped, as at a re-plug. A link already open is left as it is (nothing logged); IrDA on a board
    /// without a transceiver is dropped with a line. Only the pump is switched on: the machine's model does not
    /// change.
    OpenLink {
        /// The link.
        link: LinkId,
    },
    /// The operator sends the phone its internet settings, in `format`. Slot: item 17g, as `--settings-in`; a network
    /// without its internet option (`--net internet=`) refuses them with a line.
    SettingsIn {
        /// The provisioning format (`SettingsFormat::Network`: the network's).
        format: SettingsFormat,
    },
    /// The host's answer to an [`Event::InternetRequest`]. Slot: the top of the step. A page goes through the
    /// operator's gateway into the connection or WTP transaction waiting for it, a name's resolution to the phone's
    /// resolver, at the network pump's next point. Logged only when it reached a waiting request. An answer after the
    /// gateway gave up (its own 504 after `ngfxe-ipnet`'s `inet::WAIT_MS` of guest time), to a request from before a
    /// load, or with no request of its id is dropped.
    InternetAnswer(Box<NetAnswer>),
    /// A frame from the push-to-talk link for the network's service ([`Event::PocFrame`] the other way): the far side's
    /// hello, its users' groups, its bursts (a type octet and its fields, `ngfxe-ipnet`'s `poc::link`). Slot: the top
    /// of the step. The service takes it at the network's clock; its datagrams to the phone go at the network pump's
    /// next point. Without the service (`--net poc=on` not given) it is dropped.
    PocFrame(Vec<u8>),
    /// A multimedia message for the phone ([`Event::MmsSent`] the other way): the network's MMSC keeps it and pushes
    /// its notification, and the phone fetches it. Slot: the top of the step; its lines and notification go at the
    /// network pump's next point. Without an MMSC (a cell without GPRS or the operator's internet), or past what it
    /// holds, it is dropped with a line saying why.
    MmsIn {
        /// Who it is from: a number (`+15551234`) or an e-mail address.
        from: String,
        /// Its subject (empty: none).
        subject: String,
        /// Its parts, in order: a picture, a text, a sound (a presentation is made for it where it has none).
        parts: Vec<MmsPart>,
    },
    /// The MMSC's echo on or off: with it on, a message the phone sends comes back from its first recipient, with its
    /// parts. Slot: the top of the step; logged when an MMSC took it, else dropped with a line.
    MmsEcho(bool),
    /// The host's answer to [`Event::SoundRequest`]: a built-in sound, a decoding's samples or an item's frames
    /// (`ngfxe_sounds::find`). Slot: the top of the step. Checked against its SHA-256 (the samples' or the frames
    /// file's) and given to what asked for it, heard from this step on. Logged as a [`ReplayEntry::Supply`] of kind
    /// [`InputKind::Sound`] by its SHA-256 alone, and only when the machine waited for it: every build of the set holds
    /// it, so nothing is kept beside the log. Any other answer, or one whose content does not match its SHA-256, is
    /// dropped with a line and not logged.
    SoundAnswer(Box<SoundAnswer>),
    /// The host's answer to an [`Event::RelayAsk`]: the far end's octets or datagram for the phone's link, an open or
    /// a close. Slot: the top of the step; sent at the network pump's next point. Logged only when a link of its id
    /// took it. One for a link that has gone (closed, timed out, or from before a load) is dropped.
    RelayAnswer(Box<RelayAnswer>),
    /// A MIDlet suite the network's operator offers over the air, for the phone's browser to fetch and its installer
    /// to take (`ngfxe_ipnet::apps`): its descriptor (`jad`) at `http://apps.operator/<name>.jad` and its archive
    /// (`jar`) where the descriptor's `MIDlet-Jar-URL` points. Slot: the top of the step. Answered by
    /// [`Event::OtaOffered`], which names its address or says why it was dropped. Without an internet for the phone
    /// (`--net gprs=1,internet=operator`), or if the suite does not add up, it is dropped. The offered suites live on
    /// the operator's server, in no snapshot: a session that restores one offers its suites again.
    OtaOffer {
        /// Its descriptor (the JAD).
        jad: Vec<u8>,
        /// Its archive (the JAR).
        jar: Vec<u8>,
    },
    /// Of two calls (`--net services=on`), the far end with this number clears its own. Slot: item 17g, as `--hangup
    /// STEP:NUMBER`. With no call of that number a line says so.
    HangupOf {
        /// The far end's number, as it called or was called.
        peer: String,
    },
    /// The operator's push server sends the phone a service message. Slot: item 17g, as `--service-in`; a session
    /// without the push server (`--net push=on`) drops it with a line, and the network one whose address or length it
    /// does not take ([`crate::push::service`]).
    ServiceIn {
        /// The phone opens the page by itself; else it shows the text, and the page when its user asks for it.
        opens: bool,
        /// The page's address.
        url: String,
        /// The text (none is shown where the phone opens the page).
        text: String,
    },
    /// The cell broadcasts a text on a topic, over and over, in the place of the one on that topic. Slot: item 17g, as
    /// `--broadcast-in`; a session without cell broadcast (`--net broadcast=on`) drops it with a line, and the network
    /// one it cannot send ([`crate::broadcast::broadcast`]).
    BroadcastIn {
        /// The topic.
        topic: u16,
        /// The language, two small letters (ISO 639); empty where none is said.
        language: String,
        /// The text.
        text: String,
    },
    /// A text for a program in the phone that waits at a port, as a Java program does at `sms://:5000`. Slot: item 17g,
    /// as `--port-in`; a session without the push server (`--net push=on`) drops it with a line, and the network one it
    /// cannot send ([`crate::sms::port_parts`]).
    PortIn {
        /// The sender: a number or a name ([`crate::sms::sender`]).
        from: String,
        /// The port, not 0.
        port: u16,
        /// The text.
        text: String,
    },
    /// A mail for the phone ([`Event::MailSent`] the other way): the operator's mail service puts it into the mailbox,
    /// and the phone fetches it when it next looks. Slot: the top of the step; its line goes at the network pump's next
    /// point. Without the service (`--net mail=on` not given), or past what the mailbox holds, it is dropped with a
    /// line saying why.
    MailIn {
        /// Who it is from: an address, or `Name <address>`.
        from: String,
        /// Its subject (empty: none).
        subject: String,
        /// Its parts, in order: its text, then the files attached to it.
        parts: Vec<MmsPart>,
    },
    /// The network sends the phone a special text, a business card, a tone, a logo, a picture message or a bookmark, from
    /// a number or a name. Slot: item 17g, as `--smart-in`; a session without the push server (`--net push=on`) drops it
    /// with a line, and the network one it cannot send ([`crate::smart::smart`]).
    SmartIn {
        /// The sender.
        from: String,
        /// What it is ([`crate::smart::Smart::name`]).
        kind: crate::smart::Smart,
        /// What it holds.
        content: String,
    },
    /// Contacts, appointments and tasks for the phone: the operator's Sync service keeps them, and the phone gets them
    /// when its Sync program next synchronises. Slot: the top of the step. All of them or none: without the service
    /// (`--net sync=on` not given), or past what it keeps, they are dropped with a line saying why.
    SyncIn {
        /// The entries, each a card or a calendar of its own.
        entries: Vec<SyncEntry>,
        /// What may be at the phone already ([`SyncReport::unsure`]) goes to it too.
        again: bool,
    },
    /// The operator's Sync service as a computer at the phone brings it back from synchronising it
    /// (`Session::sync_service` gave the copy): its stores and its last session in its own octets, in place of what the
    /// service has. Slot: the top of the step. Without the service, or where the octets are none, it is dropped with a
    /// line saying why.
    SyncBack(Vec<u8>),
    /// The phone's mailbox at the operator's mail service as the host kept it from an earlier start
    /// ([`Event::Mailbox`]), each mail with its message. Slot: the top of the step, before the first one. All of it or
    /// none: in a session whose host doesn't keep the mailbox ([`crate::options::CellOptions::mailbox`]), once a mail
    /// has come, or past what the service holds, it is dropped with a line saying why.
    MailboxBack(Mailbox),
    /// A flash text, which the phone shows as it comes and does not keep by itself. Slot: item 17g, as `--flash-in`; a
    /// session without the push server (`--net push=on`) drops it with a line, and the network one it cannot send
    /// ([`crate::sms::parts`]).
    FlashIn {
        /// The sender: a number or a name ([`crate::sms::sender`]).
        from: String,
        /// The text.
        text: String,
    },
    /// Somebody asks where the phone is. Slot: item 17g, as `--position-in`. A network without the subscriber's
    /// services (`--net services=on`) drops it with a line.
    PositionIn {
        /// What the phone does with its user.
        notice: Notice,
        /// Who asks: a number or a name, as a text's sender ([`crate::sms::sender`]).
        from: String,
    },
    /// The phone brought in another of its positions: its lid opened or closed (`Board::poses`). A position the board
    /// lacks is unsupported. Slot: item 17a of the next step. A log needs no word at its start that it may hold one: only
    /// a board with positions gives it one, and no build without this command had such a board.
    Pose(PoseId),
    /// The network's clock is set anew, and a phone in the network is told, as after a time in which the phone stood
    /// still. Slot: item 17g, as `--time-in`; a session whose host doesn't do so
    /// ([`crate::options::CellOptions::clock_again`]) drops it with a line.
    TimeIn {
        /// The time, in seconds since 1970-01-01 00:00 UTC ([`crate::options::NetTime::clock`]).
        clock: u64,
        /// The local time zone in quarter hours east of UTC, daylight saving included.
        zone_q: i8,
        /// The hours of daylight saving in it.
        dst: u8,
        /// Whether the phone is paged for it. Otherwise it is told at the end of the connection it has next.
        page: bool,
    },
}

/// Something the session tells the frontend, drained in order. Every printed line is an event carrying the run's exact
/// text ([`Event::lines`]); a frontend prints them byte for byte.
///
/// The asks for the host ([`Event::InternetRequest`], [`Event::SoundRequest`], [`Event::RelayAsk`]) are emitted at a
/// stop, each once, for what was asked during the slice before it; `run` does not stop for them. A replay emits them
/// too and answers from its log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// A display finished a frame: read it from the session's `frames()`.
    FrameReady {
        /// The display.
        display: DisplayId,
    },
    /// Sound is ready to drain.
    Sound,
    /// The lights changed: each change of a light's level since the last such event, oldest first. Sent after every
    /// stretch of the machine in which one changed. A node keeps a bounded number between two stretches
    /// (`PhoneIo::light_edges`); a restore starts again from the restored lights (the session's `lights`).
    Lights(Vec<LightChange>),
    /// The vibra started (`true`) or stopped.
    Vibra(bool),
    /// A power transition, with its line.
    Power(PowerEvent),
    /// A line of the virtual network.
    Net(NetEvent),
    /// A message of the firmware's OSMO trace.
    Osmo(OsmoLine),
    /// Any other line a model or the runner printed.
    Diagnostic(Diagnostic),
    /// A line of the scripted user.
    Scenario(ScenarioEvent),
    /// Bytes that crossed a host link at its pump (item 17's host links): the phone's to the peer, which the frontend
    /// sends, or the peer's from [`Command::LinkBytes`] that the pump took into the phone's line (logged `>>` there).
    LinkBytes {
        /// The link.
        link: LinkId,
        /// Towards the phone (the peer's, taken in) or from it (to send to the peer).
        to_phone: bool,
        /// The pump's step count.
        step: u64,
        /// The pump's guest tick (the machine clock's `now`): the link log's time.
        tick: u64,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// A model needs an input: answer with [`Command::Supply`] (`run` also stops with `RunStop::Need`). For a live
    /// source the host pushes its next input instead, and `run` does not stop: [`InputKind::CameraScene`] when the
    /// camera has read the latest live frame (it keeps the last until the next [`Command::CameraFrame`]),
    /// [`InputKind::Mic`] when the phone starts listening (its [`Command::MicPcm`] pushes are taken in from then on).
    Need(InputKind),
    /// A replay-log record: the frontend appends it to the session's log.
    Replay(ReplayRecord),
    /// A snapshot was loaded; `epoch` is the new epoch.
    Restored {
        /// The epoch the load started.
        epoch: u32,
    },
    /// A snapshot was taken (a `--snapshot-at` point, [`Command::SaveSnapshot`], the run's end, a rewind capture).
    Snapshot(SnapshotTaken),
    /// A part of the end-of-run report, its tables in print order. The host's work falls between the parts
    /// ([`Event::Host`], [`Event::Rewind`], an end [`Event::Screenshot`]); the session's `Finish::report` holds every
    /// part.
    Report(Report),
    /// The answer to [`Command::Screenshot`].
    Screenshot(Shot),
    /// stdout is flushed here (the `listening` lines the host-link checkers poll for, the periodic flush while a host
    /// link is plugged). A renderer that buffers must flush.
    Flush,
    /// A failure the rewind ring takes the run back before (`--rewind`): the frontend writes the ring's oldest capture
    /// (once per capture) and prints the ring's lines, which depend on that write.
    Rewind(RewindFailure),
    /// Where the host's work falls at the end of the run, between the report's parts: the frontend closes its WAV or
    /// reports its links there.
    Host(HostPoint),
    /// The `--speed-every` report falls here: the host's speed over the last period, or over the whole run. The
    /// frontend measures it with its own clock (the session reads none) and prints the `speed` line.
    Speed {
        /// The step count.
        steps: u64,
        /// The whole run's line (`speed     the run, …`) rather than a period's.
        whole: bool,
    },
    /// A live input the machine took in: the blob a [`ReplayEntry::Supply`] record names by `sha256`, for the replay
    /// log's store. Not given again while it is among the last blobs given (the session's `live::GIVEN_RECALL`); the
    /// record then comes alone. Emitted only while the session keeps live inputs (`keep_live_inputs`): live media are
    /// personal data, written only when the user asked for a replay log with them.
    LiveInput {
        /// Its SHA-256 (the session's `replay::supply_sha256`).
        sha256: [u8; 32],
        /// The input.
        input: InputSupply,
    },
    /// A finding of `Shadow`'s comparator (`--dsp shadow`): a line the node printed after `SHADOW `, its kind read from
    /// its first word. A diagnostic event, never state.
    Shadow(ShadowEvent),
    /// The internet port asks the host (with `--net internet=host`) for a page or a name's resolution, under the id
    /// [`Command::InternetAnswer`] names. Also emitted after a load for every request the loaded machine waits on.
    InternetRequest(Box<NetRequest>),
    /// A frame of the network's push-to-talk service for the link's far side, emitted at a stop for each frame the
    /// service made during the slice before it, oldest first, each once. None until the far side's hello has come in
    /// ([`Command::PocFrame`]). A replay emits them too, and nothing takes them.
    PocFrame(Vec<u8>),
    /// A multimedia message the phone sent through the network's MMSC, for the host to show and save. Emitted at a
    /// stop for each one the MMSC took during the slice before it (its `m-send-req`, answered Ok), oldest first, each
    /// once. A replay emits them too.
    MmsSent {
        /// The MMSC's number for it.
        id: u32,
        /// Its recipients, as the phone addressed them.
        to: Vec<String>,
        /// Its subject.
        subject: String,
        /// Its parts, in order, as the phone sent them.
        parts: Vec<MmsPart>,
    },
    /// The machine wants a built-in sound: a station, a call's far end or the microphone's default asked for it by its
    /// SHA-256 (`ngfxe_sounds::find` says what it is). The host answers with [`Command::SoundAnswer`] when it has it
    /// (natively at once, a browser once fetched); the machine hears silence until then. Also emitted after a load for
    /// every sound the loaded machine still waits for.
    SoundRequest {
        /// The SHA-256 the machine named.
        sha256: [u8; 32],
    },
    /// The relay asks the host (with `--net relay=on`): a link opened, the phone's octets, a close, a datagram, under
    /// the id [`Command::RelayAnswer`] names. Emitted oldest first.
    RelayAsk(Box<RelayAsk>),
    /// What the network made of a suite offered over the air ([`Command::OtaOffer`]): its descriptor's address on the
    /// operator, or why it was not offered. Emitted at the stop that applied the offer, with its line (stdout naming
    /// the address, stderr saying why not). A replay emits it too.
    OtaOffered(OtaAnswer),
    /// A mail the phone sent through the operator's mail service, for the host to show and save; it goes nowhere else.
    /// Emitted at a stop for each one the service took during the slice before it, oldest first, each once. A replay
    /// emits them too.
    MailSent {
        /// The service's number for it.
        id: u32,
        /// The sender's address, as the phone named it to the service.
        from: String,
        /// Its recipients' addresses, hidden copies among them.
        to: Vec<String>,
        /// Its subject.
        subject: String,
        /// Its parts, in order, decoded; a text in UTF-8.
        parts: Vec<MmsPart>,
    },
    /// What the operator's Sync service has to tell: how the phone's synchronisation goes, and what the service keeps.
    /// Emitted at a stop when that changed during the slice before it, and after [`Command::SyncIn`]. A replay emits it
    /// too.
    Sync(SyncReport),
    /// The phone's mailbox at the operator's mail service, for a host that keeps it
    /// ([`crate::options::CellOptions::mailbox`]): what it holds, a message only the first time it is told. Emitted at
    /// a stop when that changed during the slice before it, after [`Command::MailboxBack`], and whole after a load. A
    /// replay emits it too.
    Mailbox(Mailbox),
    /// A multimedia message the phone would not take, as the phone itself told the network's MMSC (its
    /// `m-notifyresp-ind`). Emitted at the stop after it said so, oldest first, each once; never for a message the
    /// phone has not answered. A replay emits them too.
    MmsRefused {
        /// The MMSC's number for it.
        id: u32,
        /// Its parts' octets.
        octets: u32,
        /// The phone did not know what it was asked to fetch, where it otherwise rejected the message.
        unknown: bool,
    },
    /// A picture the phone uploads to the operator's picture server, as it comes. Emitted at the stop after some of it
    /// came: how far it is by then, once. A replay emits it too.
    Upload(Upload),
    /// A camera picture the machine took in, in place of its [`Event::Replay`]: where the frontend keeps a log, it makes
    /// the record itself (the session's `replay::supplied`), at this place among the others. Emitted only where it asked
    /// (`hand_over_pictures`): a phone that films takes some fifteen a second, and the hash is over every point.
    Supplied {
        /// The record's epoch.
        epoch: u32,
        /// The record's step.
        step: u64,
        /// The picture.
        input: InputSupply,
    },
}

impl Event {
    /// The firmware trace transport's port of a line, if it is one (a host may leave a port's traffic out of its log).
    #[must_use]
    pub fn trace_port(&self) -> Option<u8> {
        match self {
            Event::Osmo(e) => Some(e.port),
            _ => None,
        }
    }

    /// The lines this event prints, in order (none for the events that print nothing).
    #[must_use]
    pub fn lines(&self) -> Vec<&Line> {
        match self {
            Event::Power(e) => alloc::vec![&e.line],
            Event::Net(e) => alloc::vec![&e.line],
            Event::Osmo(e) => alloc::vec![&e.line],
            Event::Diagnostic(e) => alloc::vec![&e.line],
            Event::Scenario(e) => alloc::vec![&e.line],
            Event::Shadow(e) => alloc::vec![&e.line],
            Event::OtaOffered(e) => alloc::vec![&e.line],
            Event::Report(r) => r.sections.iter().flat_map(|s| s.lines.iter()).collect(),
            Event::FrameReady { .. }
            | Event::Sound
            | Event::Lights(_)
            | Event::Vibra(_)
            | Event::LinkBytes { .. }
            | Event::Need(_)
            | Event::Replay(_)
            | Event::Restored { .. }
            | Event::Snapshot(_)
            | Event::Screenshot(_)
            | Event::Flush
            | Event::Speed { .. }
            | Event::Rewind(_)
            | Event::Host(_)
            | Event::LiveInput { .. }
            | Event::Supplied { .. }
            | Event::InternetRequest(_)
            | Event::PocFrame(_)
            | Event::MmsSent { .. }
            | Event::MailSent { .. }
            | Event::Sync(_)
            | Event::Mailbox(_)
            | Event::MmsRefused { .. }
            | Event::Upload(_)
            | Event::SoundRequest { .. }
            | Event::RelayAsk(_) => Vec::new(),
        }
    }
}

/// The end-of-run report: the tables printed after the run, as data (the CLI renders text or JSON).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Report {
    /// The step count at the end.
    pub steps: u64,
    /// The tables, in print order.
    pub sections: Vec<ReportSection>,
}

/// What a replay log starts with: everything a session started from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayHeader {
    /// The board can record a dedicated headset jack. Format 19 implies it. Later formats carry it after the header.
    #[serde(skip)]
    pub headset_jack: bool,
    /// The session's options.
    pub options: SessionOptions,
    /// The SHA-256 of each start medium (the phone folder keeps each logged session's start media, or a D4SN at its
    /// first step).
    pub start_media: Vec<(MediaSlot, [u8; 32])>,
    /// The RTC state actually used (`--rtc` advances by host time, so the header pins what the machine saw).
    pub rtc: Option<RtcState>,
    /// The SHA-256 of every host blob the session was opened with, by kind.
    pub blobs: Vec<(BlobKind, [u8; 32])>,
    /// The machine behaviour the session ran with (the session's `MACHINE_BEHAVIOUR`): a replay on a machine that
    /// behaves otherwise is refused. `None`: none recorded (ngfxe always writes one); a replay then warns that it
    /// cannot check it.
    pub machine_behaviour: Option<u32>,
}

/// A host input the replay header pins by its hash.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BlobKind {
    /// The image (`--firmware`, `--flash`).
    Image,
    /// `--ppm`.
    Ppm,
    /// `--pmm`.
    Pmm,
    /// `--signatures`.
    Signatures,
    /// `--scenario`.
    Scenario,
    /// `--camera FILE`, decoded.
    Camera,
    /// `--mic`, decoded.
    Mic,
    /// `--snapshot-in`.
    Restore,
    /// `--rtc`'s file, as the runner reads it (the RTC state used is the header's `rtc`).
    Rtc,
    /// `--dsp replay:FILE`: the MDI transcript replayed into the mailbox.
    DspScript,
    /// The built-in sounds the session's host can give, by the set's identity (`ngfxe_sounds::SET_SHA256`). Records
    /// name each sound given by its own SHA-256.
    Sounds,
}

/// One replay-log record: what was applied, in which epoch, at which step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayRecord {
    /// The epoch: 0 from the start, one more after each load.
    pub epoch: u32,
    /// The step count of the step the command was applied in (its slot's step, not the step it was given at).
    pub step: u64,
    /// What.
    pub entry: ReplayEntry,
}

/// What a replay record holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplayEntry {
    /// A command, applied in its slot of the record's step. Never [`Command::LoadSnapshot`] (logged as
    /// [`ReplayEntry::Load`]), [`Command::Supply`], [`Command::CameraFrame`], [`Command::MicPcm`] or
    /// [`Command::SoundAnswer`] (logged as a [`ReplayEntry::Supply`]), nor [`Command::Pause`] or [`Command::Resume`]
    /// (not logged): the session's `replay::entry_of` decides.
    Command(Command),
    /// A snapshot load: the loaded file's SHA-256 (the file stays in the phone folder's `snapshots/`).
    Load {
        /// The SHA-256 of the loaded snapshot.
        sha256: [u8; 32],
    },
    /// An input supplied: its blob's SHA-256 (the session's `replay::supply_sha256`).
    Supply {
        /// What it answered.
        kind: InputKind,
        /// The SHA-256 of the blob.
        sha256: [u8; 32],
    },
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::vec;

    use super::*;
    use crate::common::Stream;

    #[test]
    fn an_events_lines_are_the_recorded_ones_in_order() {
        let l = |t: &str| Line {
            stream: Stream::Stdout,
            text: t.to_owned(),
        };
        let e = Event::Report(Report {
            steps: 5,
            sections: vec![
                ReportSection {
                    name: "steps".into(),
                    lines: vec![l("steps     5")],
                    values: vec![],
                },
                ReportSection {
                    name: "cpu".into(),
                    lines: vec![l("cpu       a"), l("cpu       b")],
                    values: vec![],
                },
            ],
        });
        let texts: Vec<&str> = e.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["steps     5", "cpu       a", "cpu       b"]);
        assert!(Event::Flush.lines().is_empty());
        let e = Event::Diagnostic(Diagnostic {
            step: 1,
            line: Line {
                stream: Stream::Stderr,
                text: "SCRATCH x".into(),
            },
        });
        assert_eq!(e.lines()[0].stream, Stream::Stderr);
    }
}
