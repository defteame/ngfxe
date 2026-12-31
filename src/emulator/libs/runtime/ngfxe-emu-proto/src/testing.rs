// SPDX-License-Identifier: MPL-2.0

//! Seeded values of the protocol's API types (feature `testing`, never in a product build), shared by this crate's
//! `tests/roundtrip.rs` and `ngfxe-emu-session`'s `tests/replay.rs`.
//!
//! A value is a function of its seed alone ([`G`], SplitMix64), so proptest supplies the seed and reports it on a
//! failure. [`command_variant`] and [`event_variant`] number the variants of [`Command`] and [`Event`], and
//! `every_variant_is_drawn` checks that 512 seeds draw each of the [`COMMAND_VARIANTS`] and [`EVENT_VARIANTS`]
//! numbers. A field's enumerations are drawn from their `ALL` lists where the protocol has one ([`G::pick`]), so a
//! value added to one is drawn without an edit here.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_digest::mix::SplitMix64;

use crate::api::{BlobKind, Command, Event, ReplayEntry, ReplayHeader, ReplayRecord, Report};
use crate::common::{
    DisplayId, HostPath, KeyId, LightChange, LinkId, MediaSlot, PlugAction, PlugAt, PoseId, RtcState, SensorId, Stream,
};
use crate::options::{
    AbortAt, AirOptions, BootromDiscovery, CellOptions, Content, DspChoice, FarSpeech, FbusScript, FbusSend, FbusUntil,
    FbusWalk, ImageSource, Internet, JedecId, MicOptions, MmioWindow, NetHost, NetHostEvent, NetTime, PdchCoding,
    PdchSlots, PhoneFolderRef, Rewind, SessionOptions, SettingsFormat, SnapEvent, SnapshotPoint, SpeechCodec, Watchdog,
};
use crate::payload::{
    Diagnostic, FrameFormat, HostPoint, InputKind, InputSupply, KeptMail, Line, Mailbox, MmsPart, NetAnswer, NetAsk,
    NetEvent, NetFailure, NetMethod, NetOutcome, NetRequest, OsmoLine, OtaAnswer, Pcm, PowerEvent, PowerKind,
    RelayAnswer, RelayAsk, RelayFailure, ReportSection, ReportValue, RewindCapture, RewindFailure, ScenarioEvent,
    ScenarioKind, Scene, ShadowEvent, ShadowKind, Shot, ShotCause, SnapshotCause, SnapshotTaken, SoundAnswer,
    SoundData, SyncCounts, SyncEntry, SyncReport, SyncStage, SyncStore, Upload,
};
use crate::position::Notice;

/// The seeded source of every value: `ngfxe-digest`'s SplitMix64.
#[derive(Clone, Debug)]
pub struct G(SplitMix64);

impl G {
    /// The source seeded with `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> G {
        G(SplitMix64(seed))
    }

    /// The next 64 bits.
    pub fn u(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// A number below `k` (`k` > 0).
    pub fn n(&mut self, k: u64) -> u64 {
        self.u() % k
    }

    /// A coin.
    pub fn b(&mut self) -> bool {
        self.u() & 1 == 1
    }

    /// One of `all` (not empty).
    pub fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.n(all.len() as u64) as usize]
    }

    /// Up to 11 pieces of text: letters, a digit, separators, a line break, two- and four-byte UTF-8, an empty piece.
    pub fn s(&mut self) -> String {
        const P: &[&str] = &["a", "Z", "0", " ", ",", ":", "é", "ж", "\n", "\u{1F4F1}", ""];
        (0..self.n(12)).map(|_| P[self.n(P.len() as u64) as usize]).collect()
    }

    /// Up to `max` bytes.
    pub fn bytes(&mut self, max: u64) -> Vec<u8> {
        (0..self.n(max + 1)).map(|_| self.u() as u8).collect()
    }

    /// Nothing, or a value of `f`.
    pub fn opt<T>(&mut self, f: impl FnOnce(&mut G) -> T) -> Option<T> {
        if self.b() { Some(f(self)) } else { None }
    }

    /// Up to `max` values of `f`.
    pub fn vec<T>(&mut self, max: u64, mut f: impl FnMut(&mut G) -> T) -> Vec<T> {
        (0..self.n(max + 1)).map(|_| f(self)).collect()
    }

    /// A host path.
    pub fn path(&mut self) -> HostPath {
        HostPath(self.s())
    }

    /// A SHA-256's 32 bytes.
    pub fn hash(&mut self) -> [u8; 32] {
        core::array::from_fn(|_| self.u() as u8)
    }

    /// A printed line, on either stream.
    pub fn line(&mut self) -> Line {
        Line {
            stream: if self.b() { Stream::Stdout } else { Stream::Stderr },
            text: self.s(),
        }
    }

    /// A snapshot's RTC.
    pub fn rtc(&mut self) -> RtcState {
        RtcState {
            seconds: self.u(),
            mar: self.u() as u8,
            har: self.u() as u8,
            cal: self.u() as u8,
        }
    }
}

/// An option set with every field drawn.
pub fn options(g: &mut G) -> SessionOptions {
    let mut o = SessionOptions::default();
    o.media.image = g.opt(|g| {
        if g.b() {
            ImageSource::Firmware(g.path())
        } else {
            ImageSource::Flash(g.path())
        }
    });
    o.media.ppm = g.opt(G::path);
    o.media.pmm = g.opt(G::path);
    o.media.pmm_base = g.u() as u32;
    o.media.nor_out = g.opt(G::path);
    o.media.expect_sha256 = g.opt(G::s);
    o.board.id = g.opt(G::s);
    o.board.flash_id = g.opt(|g| JedecId {
        mfr: g.u() as u32,
        dev: g.u() as u32,
        ext: g.u() as u32,
    });
    o.board.lcd = g.opt(G::s);
    o.net.cell = CellOptions {
        on: g.b(),
        arfcn: g.u() as u16,
        bsic: g.u() as u8,
        mcc: g.u() as u16,
        mnc: g.u() as u16,
        mnc3: g.b(),
        lac: g.u() as u16,
        ci: g.u() as u16,
        rxlev_dbm: g.u() as i32,
        name: g.s(),
        short_name: g.s(),
        answer_ms: g.u() as u32,
        gprs: g.b(),
        rac: g.u() as u8,
        air: AirOptions {
            ber_ppm: g.u() as u32,
            seed: g.u() as u32,
            speech: g.pick(&FarSpeech::ALL),
            codec: g.pick(&SpeechCodec::ALL),
            cs: g.pick(&PdchCoding::ALL),
            slots: g.pick(&PdchSlots::ALL),
        },
        internet: g.pick(&Internet::ALL),
        content: g.pick(&Content::ALL),
        poc: false,
        relay: false,
        stream: false,
        services: false,
        mail: false,
        sync: false,
        mailbox: false,
        clock_again: false,
        time: NetTime {
            on: g.b(),
            clock: g.opt(|g| g.u()),
            zone_q: g.u() as i8,
            dst: g.u() as u8,
        },
        settings: g.b(),
        push: g.b(),
        broadcast: g.b(),
    };
    // the push-to-talk service: only with the internet (written as off without it)
    o.net.cell.poc = o.net.cell.internet != Internet::Off && g.b();
    // the relay: only with the internet through the host (written as off without it)
    o.net.cell.relay = o.net.cell.internet == Internet::Host && g.b();
    // the streaming server: only with the operator's internet on a GPRS cell that is on (written as off without it)
    o.net.cell.stream = o.net.cell.mms_on() && g.b();
    // held by name, so written as they are
    o.net.cell.mail = g.b();
    o.net.cell.sync = g.b();
    o.net.cell.mailbox = g.b();
    o.net.cell.clock_again = g.b();
    o.net.host = g.vec(16, |g| NetHostEvent {
        at: g.u(),
        what: match g.n(12) {
            0 => NetHost::Sms {
                from: g.s(),
                text: g.s(),
            },
            1 => NetHost::Call { from: g.s() },
            2 => NetHost::Settings {
                format: g.pick(&SettingsFormat::NAMED),
            },
            3 => NetHost::HangupOf { peer: g.s() },
            4 => NetHost::Service {
                opens: g.b(),
                url: g.s(),
                text: g.s(),
            },
            5 => NetHost::Broadcast {
                topic: g.u() as u16,
                language: g.s(),
                text: g.s(),
            },
            6 => NetHost::Port {
                from: g.s(),
                port: g.u() as u16,
                text: g.s(),
            },
            7 => NetHost::Smart {
                from: g.s(),
                kind: g.pick(&crate::smart::Smart::ALL),
                content: g.s(),
            },
            8 => NetHost::Flash {
                from: g.s(),
                text: g.s(),
            },
            9 => NetHost::Position {
                notice: g.pick(&Notice::ALL),
                from: g.s(),
            },
            10 => NetHost::Time {
                clock: g.u(),
                zone_q: g.u() as i8,
                dst: g.u() as u8,
                page: g.b(),
            },
            _ => NetHost::Hangup,
        },
    });
    o.sim.spec = g.s();
    o.battery.cell = g.opt(G::s);
    o.battery.adc = g.opt(G::s);
    o.camera.scene = g.opt(G::s);
    o.mic = g.opt(|g| MicOptions { wav: g.path() });
    o.links.fbus_script = g.opt(|g| FbusScript {
        sends: g.vec(4, |g| FbusSend {
            at: g.u(),
            msg_type: g.u() as u8,
            payload: g.bytes(20),
        }),
        until: g.opt(|g| FbusUntil {
            msg_type: g.u() as u8,
            msg_id: g.u() as u8,
            grace: g.u(),
        }),
        walk: g.opt(|g| FbusWalk {
            at: g.u(),
            id: g.u() as u16,
        }),
    });
    o.links.fbus_tcp = g.opt(G::s);
    o.links.ir_tcp = g.opt(G::s);
    o.links.link_log = g.b();
    o.rtc.file = g.opt(G::path);
    o.keep = g.opt(|g| PhoneFolderRef { folder: g.s() });
    let i = &mut o.instruments;
    i.trace = g.opt(G::path);
    i.lstrace = g.opt(G::path);
    i.lstrace_from = g.u();
    i.lstrace_steps = g.u();
    i.fold_at = g.opt(G::s);
    i.signatures = g.opt(G::path);
    i.probes.mmio_windows = g.vec(8, |g| MmioWindow {
        lo: g.u() as u32,
        hi: g.u() as u32,
    });
    i.probes.log_max = g.u();
    i.probes.uem_regs = g.u() as u32;
    i.probes.mmio_hist = g.b();
    i.probes.watch = g.vec(8, |g| g.u() as u32);
    i.probes.watch_max = g.u() as u32;
    i.probes.pc_hist = g.b();
    i.probes.watch_pc = g.u() as u32;
    i.probes.report_top = g.u() as u32;
    i.swi_log = g.b();
    i.dsp_log = g.b();
    i.poll_k = g.u() as u32;
    i.speed_every = g.u();
    o.scripts.keys = g.opt(G::s);
    o.scripts.scenario = g.opt(G::path);
    o.scripts.scenario_shots = g.opt(G::path);
    o.snapshots.at = g.vec(16, |g| SnapshotPoint {
        event: g.opt(|g| g.pick(&SnapEvent::ALL)),
        at: g.u(),
    });
    o.snapshots.out = g.opt(G::path);
    o.snapshots.restore = g.opt(G::path);
    o.snapshots.rewind = g.opt(|g| Rewind {
        every: g.u(),
        slots: g.u() as u32,
    });
    o.snapshots.rewind_out = g.path();
    let m = &mut o.machine;
    m.watchdog = if g.b() { Watchdog::Strict } else { Watchdog::Permissive };
    m.irq_deliver = g.b();
    m.abort_at = g.opt(|g| AbortAt {
        step: g.u(),
        fetch: g.b(),
    });
    m.swi_nop = g.b();
    m.nor_instant = g.b();
    m.osmo = g.b();
    m.bootrom_legacy = g.b();
    m.bootrom_discovery = g.opt(|g| BootromDiscovery {
        memcpy: g.b(),
        r0: g.u() as u32,
    });
    m.power_hold = g.opt(G::u);
    m.dsp = match g.n(5) {
        0 => DspChoice::Hle,
        1 => DspChoice::Lle,
        2 => DspChoice::Shadow,
        3 => DspChoice::Null,
        _ => DspChoice::Replay(g.path()),
    };
    o.outputs.screenshot = g.opt(G::path);
    o.outputs.shot_every = g.u();
    o.outputs.shot_scale = g.u() as u32;
    o.outputs.audio_out = g.opt(G::path);
    o.outputs.mute = g.b();
    o.outputs.quiet = g.b();
    o.run.steps = g.u();
    o.run.entry_only = g.b();
    o.run.interactive = g.b();
    o.run.restarts = g.b();
    o
}

/// An input a model asked for: a camera scene or microphone sound.
pub fn supply(g: &mut G) -> InputSupply {
    if g.b() {
        InputSupply::Camera(Scene {
            name: g.s(),
            width: g.u() as u16,
            height: g.u() as u16,
            rgb: g.bytes(30),
        })
    } else {
        InputSupply::Mic(Pcm {
            rate: g.u() as u32,
            samples: g.vec(20, |g| g.u() as i16),
        })
    }
}

/// A request of the internet port.
pub fn net_request(g: &mut G) -> NetRequest {
    NetRequest {
        id: g.u() as u32,
        ask: match g.n(3) {
            0 => NetAsk::Fetch {
                method: g.pick(&[NetMethod::Get, NetMethod::Head, NetMethod::Post]),
                url: g.s(),
                headers: g.vec(3, |g| (g.s(), g.s())),
                body: g.bytes(40),
            },
            1 => NetAsk::Resolve { name: g.s() },
            _ => NetAsk::Lookup { name: g.s() },
        },
    }
}

/// The host's answer to one.
pub fn net_answer(g: &mut G) -> NetAnswer {
    NetAnswer {
        id: g.u() as u32,
        outcome: match g.n(4) {
            0 => NetOutcome::Page {
                status: g.u() as u16,
                url: g.s(),
                content_type: g.s(),
                body: g.bytes(64),
                set_cookies: g.vec(2, G::s),
            },
            1 => NetOutcome::Resolved,
            2 => NetOutcome::Address {
                addr: [g.u() as u8, g.u() as u8, g.u() as u8, g.u() as u8],
            },
            _ => NetOutcome::Failed {
                why: g.pick(&[
                    NetFailure::NoSuchName,
                    NetFailure::Refused,
                    NetFailure::Timeout,
                    NetFailure::TooLarge,
                    NetFailure::Redirects,
                    NetFailure::Blocked,
                    NetFailure::Tls,
                    NetFailure::Busy,
                    NetFailure::Off,
                    NetFailure::Other,
                ]),
                detail: g.s(),
            },
        },
    }
}

/// A relay's ask.
pub fn relay_ask(g: &mut G) -> RelayAsk {
    let addr = |g: &mut G| [g.u() as u8, g.u() as u8, g.u() as u8, g.u() as u8];
    match g.n(4) {
        0 => RelayAsk::Open {
            id: g.u() as u32,
            addr: addr(g),
            port: g.u() as u16,
        },
        1 => RelayAsk::Send {
            id: g.u() as u32,
            data: g.bytes(64),
        },
        2 => RelayAsk::Close { id: g.u() as u32 },
        _ => RelayAsk::Datagram {
            id: g.u() as u32,
            addr: addr(g),
            port: g.u() as u16,
            data: g.bytes(64),
        },
    }
}

/// The host's relay answer.
pub fn relay_answer(g: &mut G) -> RelayAnswer {
    match g.n(5) {
        0 => RelayAnswer::Opened { id: g.u() as u32 },
        1 => RelayAnswer::Failed {
            id: g.u() as u32,
            why: g.pick(&[
                RelayFailure::Refused,
                RelayFailure::Timeout,
                RelayFailure::Blocked,
                RelayFailure::Limit,
                RelayFailure::Off,
                RelayFailure::Gone,
                RelayFailure::Other,
            ]),
            detail: g.s(),
        },
        2 => RelayAnswer::Data {
            id: g.u() as u32,
            data: g.bytes(64),
        },
        3 => RelayAnswer::Closed { id: g.u() as u32 },
        _ => RelayAnswer::Datagram {
            id: g.u() as u32,
            data: g.bytes(64),
        },
    }
}

/// How many variants [`Command`] has: [`command`] draws each, numbered as [`command_variant`] numbers them.
pub const COMMAND_VARIANTS: u64 = 39;
/// A command, any of its [`COMMAND_VARIANTS`] variants.
pub fn command(g: &mut G) -> Command {
    let key = |g: &mut G| KeyId(g.u() as u16);
    match g.n(COMMAND_VARIANTS) {
        0 => Command::Key {
            key: key(g),
            down: g.b(),
        },
        1 => Command::Hold {
            key: key(g),
            ms: g.u() as u32,
        },
        2 => Command::Plug {
            // a plug the replay log records (`PlugAt::RECORDED`)
            what: {
                let (c, a) = g.pick(&PlugAt::RECORDED);
                PlugAt::new(c, a)
            },
            action: g.pick(&[PlugAction::Toggle, PlugAction::In, PlugAction::Out]),
        },
        3 => Command::Pointer {
            display: DisplayId(g.u() as u8),
            x: g.u() as u16,
            y: g.u() as u16,
            down: g.b(),
        },
        4 => Command::Sensor {
            id: SensorId(g.u() as u16),
            value: g.u() as i32,
        },
        5 => Command::SmsIn {
            from: g.s(),
            text: g.s(),
        },
        6 => Command::CallIn { from: g.s() },
        7 => Command::Hangup,
        8 => Command::Battery(options(g).battery),
        9 => Command::Pause,
        10 => Command::Resume,
        11 => Command::Screenshot,
        12 => Command::SaveSnapshot,
        13 => Command::LoadSnapshot(g.bytes(64)),
        14 => Command::LinkBytes {
            link: LinkId(g.u() as u8),
            bytes: g.bytes(64),
        },
        15 => Command::Supply(supply(g)),
        16 => Command::CameraFrame {
            width: g.u() as u16,
            height: g.u() as u16,
            format: g.pick(&[FrameFormat::Rgb888, FrameFormat::Rgba8888, FrameFormat::Bgra8888]),
            data: g.bytes(48),
        },
        17 => Command::MicPcm {
            rate: g.u() as u32,
            channels: g.u() as u8,
            samples: g.vec(20, |g| g.u() as i16),
        },
        18 => Command::OpenLink {
            link: LinkId(g.u() as u8),
        },
        19 => Command::InternetAnswer(Box::new(net_answer(g))),
        20 => Command::SettingsIn {
            format: g.pick(&[
                SettingsFormat::Network,
                SettingsFormat::Ota,
                SettingsFormat::Oma,
                SettingsFormat::OmaNetwpin,
                SettingsFormat::OmaUserpin,
            ]),
        },
        21 => Command::PocFrame(g.bytes(64)),
        22 => Command::MmsIn {
            from: g.s(),
            subject: g.s(),
            parts: mms_parts(g),
        },
        23 => Command::MmsEcho(g.b()),
        24 => Command::SoundAnswer(Box::new(SoundAnswer {
            sha256: g.hash(),
            data: if g.b() {
                SoundData::Pcm(g.vec(20, |g| g.u() as i16))
            } else {
                SoundData::Frames(g.bytes(64))
            },
        })),
        25 => Command::RelayAnswer(Box::new(relay_answer(g))),
        26 => Command::OtaOffer {
            jad: g.bytes(64),
            jar: g.bytes(64),
        },
        27 => Command::HangupOf { peer: g.s() },
        28 => Command::ServiceIn {
            opens: g.b(),
            url: g.s(),
            text: g.s(),
        },
        29 => Command::BroadcastIn {
            topic: g.u() as u16,
            language: g.s(),
            text: g.s(),
        },
        30 => Command::PortIn {
            from: g.s(),
            port: g.u() as u16,
            text: g.s(),
        },
        31 => Command::MailIn {
            from: g.s(),
            subject: g.s(),
            parts: mms_parts(g),
        },
        32 => Command::SmartIn {
            from: g.s(),
            kind: g.pick(&crate::smart::Smart::ALL),
            content: g.s(),
        },
        33 => Command::SyncIn {
            entries: sync_entries(g),
            again: g.b(),
        },
        34 => Command::SyncBack(g.bytes(64)),
        35 => Command::MailboxBack(mailbox(g)),
        36 => Command::FlashIn {
            from: g.s(),
            text: g.s(),
        },
        37 => Command::PositionIn {
            notice: g.pick(&Notice::ALL),
            from: g.s(),
        },
        38 => Command::Pose(PoseId(g.s())),
        _ => Command::TimeIn {
            clock: g.u(),
            zone_q: g.u() as i8,
            dst: g.u() as u8,
            page: g.b(),
        },
    }
}

/// A multimedia message's parts.
fn mms_parts(g: &mut G) -> Vec<MmsPart> {
    g.vec(4, |g| MmsPart {
        content_type: g.s(),
        name: g.s(),
        data: g.bytes(64),
    })
}

fn mailbox(g: &mut G) -> Mailbox {
    Mailbox {
        next: g.u() as u32,
        mails: g.vec(3, |g| KeptMail {
            number: g.u() as u32,
            flags: g.u() as u8,
            date: g.u(),
            message: g.opt(|g| g.bytes(64)),
        }),
    }
}

fn sync_entries(g: &mut G) -> Vec<SyncEntry> {
    g.vec(4, |g| SyncEntry {
        content_type: g.s(),
        data: g.bytes(64),
    })
}

fn upload(g: &mut G) -> Upload {
    match g.u() % 3 {
        0 => Upload::Coming {
            name: g.s(),
            done: g.u() as u32,
            total: g.u() as u32,
        },
        1 => Upload::Here {
            name: g.s(),
            data: g.bytes(64),
        },
        _ => Upload::Broken,
    }
}

fn sync_report(g: &mut G) -> SyncReport {
    SyncReport {
        stage: match g.u() % 5 {
            0 => SyncStage::None,
            1 => SyncStage::Running,
            2 => SyncStage::Done,
            3 => SyncStage::Ended,
            _ => SyncStage::Silent,
        },
        counts: g.vec(2, |g| SyncCounts {
            store: match g.u() % 3 {
                0 => SyncStore::Contacts,
                1 => SyncStore::Calendar,
                _ => SyncStore::Notes,
            },
            added: g.u() as u32,
            changed: g.u() as u32,
            deleted: g.u() as u32,
            sent: g.u() as u32,
            refused: g.u() as u32,
        }),
        entries: g.b().then(|| sync_entries(g)),
        unsure: g.vec(2, |g| g.u() as u32),
        refused: sync_entries(g),
        short: g.b(),
    }
}

/// A command's variant, numbered as [`command`] draws them. The match is exhaustive, so a variant added to [`Command`]
/// does not compile here until it has a number, and `every_variant_is_drawn` fails until [`command`] draws it.
#[must_use]
pub fn command_variant(c: &Command) -> u64 {
    match c {
        Command::Key { .. } => 0,
        Command::Hold { .. } => 1,
        Command::Plug { .. } => 2,
        Command::Pointer { .. } => 3,
        Command::Sensor { .. } => 4,
        Command::SmsIn { .. } => 5,
        Command::CallIn { .. } => 6,
        Command::Hangup => 7,
        Command::Battery(_) => 8,
        Command::Pause => 9,
        Command::Resume => 10,
        Command::Screenshot => 11,
        Command::SaveSnapshot => 12,
        Command::LoadSnapshot(_) => 13,
        Command::LinkBytes { .. } => 14,
        Command::Supply(_) => 15,
        Command::CameraFrame { .. } => 16,
        Command::MicPcm { .. } => 17,
        Command::OpenLink { .. } => 18,
        Command::InternetAnswer(_) => 19,
        Command::SettingsIn { .. } => 20,
        Command::PocFrame(_) => 21,
        Command::MmsIn { .. } => 22,
        Command::MmsEcho(_) => 23,
        Command::SoundAnswer(_) => 24,
        Command::RelayAnswer(_) => 25,
        Command::OtaOffer { .. } => 26,
        Command::HangupOf { .. } => 27,
        Command::ServiceIn { .. } => 28,
        Command::BroadcastIn { .. } => 29,
        Command::PortIn { .. } => 30,
        Command::MailIn { .. } => 31,
        Command::SmartIn { .. } => 32,
        Command::SyncIn { .. } => 33,
        Command::SyncBack(_) => 34,
        Command::MailboxBack(_) => 35,
        Command::FlashIn { .. } => 36,
        Command::PositionIn { .. } => 37,
        Command::Pose(_) => 38,
        Command::TimeIn { .. } => 39,
    }
}

/// A replay-log record: a command, a snapshot load or a supplied input.
pub fn record(g: &mut G) -> ReplayRecord {
    ReplayRecord {
        epoch: g.u() as u32,
        step: g.u(),
        entry: match g.n(3) {
            0 => ReplayEntry::Command(command(g)),
            1 => ReplayEntry::Load { sha256: g.hash() },
            _ => ReplayEntry::Supply {
                kind: g.pick(&[InputKind::CameraScene, InputKind::Mic, InputKind::Sound]),
                sha256: g.hash(),
            },
        },
    }
}

/// An end-of-run report: up to four sections of lines and values.
pub fn report(g: &mut G) -> Report {
    Report {
        steps: g.u(),
        sections: g.vec(4, |g| ReportSection {
            name: g.s(),
            lines: g.vec(3, G::line),
            values: g.vec(3, |g| {
                let v = match g.n(4) {
                    0 => ReportValue::U64(g.u()),
                    1 => ReportValue::I64(g.u() as i64),
                    2 => ReportValue::Bool(g.b()),
                    _ => ReportValue::Text(g.s()),
                };
                (g.s(), v)
            }),
        }),
    }
}

/// How many variants [`Event`] has: [`event`] draws each, numbered as [`event_variant`] numbers them.
pub const EVENT_VARIANTS: u64 = 34;

/// An event, any of its [`EVENT_VARIANTS`] variants.
pub fn event(g: &mut G) -> Event {
    match g.n(EVENT_VARIANTS) {
        0 => Event::FrameReady {
            display: DisplayId(g.u() as u8),
        },
        1 => Event::Sound,
        2 => Event::Lights(
            (0..g.n(3))
                .map(|_| LightChange {
                    step: g.u(),
                    light: g.s(),
                    level: g.u() as u8,
                })
                .collect(),
        ),
        3 => Event::Vibra(g.b()),
        4 => Event::Power(PowerEvent {
            step: g.u(),
            kind: g.pick(&[PowerKind::On, PowerKind::Off, PowerKind::Reset, PowerKind::NothingWakes]),
            line: g.line(),
        }),
        5 => Event::Net(NetEvent {
            step: g.u(),
            line: g.line(),
        }),
        6 => Event::Osmo(OsmoLine {
            step: g.u(),
            port: g.u() as u8,
            line: g.line(),
        }),
        7 => Event::Diagnostic(Diagnostic {
            step: g.u(),
            line: g.line(),
        }),
        8 => Event::Scenario(ScenarioEvent {
            step: g.u(),
            kind: match g.n(6) {
                0 => ScenarioKind::Checkpoint,
                1 => ScenarioKind::Mark,
                2 => ScenarioKind::Key,
                3 => ScenarioKind::Fail,
                4 => ScenarioKind::Result { passed: g.b() },
                _ => ScenarioKind::Other,
            },
            line: g.line(),
        }),
        9 => Event::LinkBytes {
            link: LinkId(g.u() as u8),
            to_phone: g.b(),
            step: g.u(),
            tick: g.u(),
            bytes: g.bytes(40),
        },
        10 => Event::Need(g.pick(&[InputKind::CameraScene, InputKind::Mic])),
        11 => Event::Replay(record(g)),
        12 => Event::Restored { epoch: g.u() as u32 },
        13 => Event::Snapshot(SnapshotTaken {
            step: g.u(),
            cause: match g.n(4) {
                0 => SnapshotCause::Point(g.u() as u16),
                1 => SnapshotCause::Command,
                2 => SnapshotCause::End,
                _ => SnapshotCause::Rewind,
            },
            bytes: g.bytes(64),
        }),
        14 => Event::Report(report(g)),
        15 => Event::Screenshot(Shot {
            display: DisplayId(g.u() as u8),
            step: g.u(),
            width: g.u() as u16,
            height: g.u() as u16,
            rgb: g.bytes(48),
            cause: match g.n(4) {
                0 => ShotCause::Command,
                1 => ShotCause::Every,
                2 => ShotCause::End,
                _ => ShotCause::Scenario(g.s()),
            },
        }),
        16 => Event::Flush,
        17 => Event::Rewind(RewindFailure {
            what: g.s(),
            step: g.u(),
            reset: g.b(),
            restarts: g.b(),
            capture: g.opt(|g| RewindCapture {
                step: g.u(),
                seq: g.u(),
                bytes: g.bytes(64),
            }),
        }),
        18 => Event::Host(g.pick(&[HostPoint::AudioEnd, HostPoint::LinksEnd])),
        19 => Event::Speed {
            steps: g.u(),
            whole: g.b(),
        },
        20 => Event::LiveInput {
            sha256: g.hash(),
            input: supply(g),
        },
        21 => Event::InternetRequest(Box::new(net_request(g))),
        22 => Event::Shadow(ShadowEvent {
            step: g.u(),
            kind: g.pick(&[
                ShadowKind::Mismatch,
                ShadowKind::Window,
                ShadowKind::Missing,
                ShadowKind::Extra,
                ShadowKind::Unmapped,
            ]),
            line: g.line(),
        }),
        23 => Event::PocFrame(g.bytes(64)),
        24 => Event::MmsSent {
            id: g.u() as u32,
            to: g.vec(3, G::s),
            subject: g.s(),
            parts: mms_parts(g),
        },
        25 => Event::SoundRequest { sha256: g.hash() },
        26 => Event::RelayAsk(Box::new(relay_ask(g))),
        27 => Event::OtaOffered(OtaAnswer {
            step: g.u(),
            offered: if g.b() { Ok(g.s()) } else { Err(g.s()) },
            line: g.line(),
        }),
        28 => Event::MailSent {
            id: g.u() as u32,
            from: g.s(),
            to: g.vec(3, G::s),
            subject: g.s(),
            parts: mms_parts(g),
        },
        29 => Event::Sync(sync_report(g)),
        30 => Event::Mailbox(mailbox(g)),
        31 => Event::MmsRefused {
            id: g.u() as u32,
            octets: g.u() as u32,
            unknown: g.b(),
        },
        32 => Event::Upload(upload(g)),
        _ => Event::Supplied {
            epoch: g.u() as u32,
            step: g.u(),
            input: supply(g),
        },
    }
}

/// An event's variant, numbered as [`event`] draws them; exhaustive, as [`command_variant`] is.
#[must_use]
pub fn event_variant(e: &Event) -> u64 {
    match e {
        Event::FrameReady { .. } => 0,
        Event::Sound => 1,
        Event::Lights(_) => 2,
        Event::Vibra(_) => 3,
        Event::Power(_) => 4,
        Event::Net(_) => 5,
        Event::Osmo(_) => 6,
        Event::Diagnostic(_) => 7,
        Event::Scenario(_) => 8,
        Event::LinkBytes { .. } => 9,
        Event::Need(_) => 10,
        Event::Replay(_) => 11,
        Event::Restored { .. } => 12,
        Event::Snapshot(_) => 13,
        Event::Report(_) => 14,
        Event::Screenshot(_) => 15,
        Event::Flush => 16,
        Event::Rewind(_) => 17,
        Event::Host(_) => 18,
        Event::Speed { .. } => 19,
        Event::LiveInput { .. } => 20,
        Event::InternetRequest(_) => 21,
        Event::Shadow(_) => 22,
        Event::PocFrame(_) => 23,
        Event::MmsSent { .. } => 24,
        Event::SoundRequest { .. } => 25,
        Event::RelayAsk(_) => 26,
        Event::OtaOffered(_) => 27,
        Event::MailSent { .. } => 28,
        Event::Sync(_) => 29,
        Event::Mailbox(_) => 30,
        Event::MmsRefused { .. } => 31,
        Event::Upload(_) => 32,
        Event::Supplied { .. } => 33,
    }
}

/// A replay log's header: the options, up to two start media and four blobs, an RTC and a machine behaviour or none.
pub fn header(g: &mut G) -> ReplayHeader {
    ReplayHeader {
        headset_jack: false,
        options: options(g),
        start_media: g.vec(2, |g| (MediaSlot(g.s()), g.hash())),
        rtc: g.opt(G::rtc),
        blobs: g.vec(4, |g| {
            let k = g.pick(&[
                BlobKind::Image,
                BlobKind::Ppm,
                BlobKind::Pmm,
                BlobKind::Signatures,
                BlobKind::Scenario,
                BlobKind::Camera,
                BlobKind::Mic,
                BlobKind::Restore,
                BlobKind::Rtc,
                BlobKind::DspScript,
                BlobKind::Sounds,
            ]);
            (k, g.hash())
        }),
        machine_behaviour: g.opt(|g| g.u() as u32),
    }
}
