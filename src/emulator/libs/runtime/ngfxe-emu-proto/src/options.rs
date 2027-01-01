// SPDX-License-Identifier: MPL-2.0

//! The session options as data: every option of the command line is a field. `ngfxe-args` fills them from `ngfxe run`'s
//! command line and the apps from their launcher; `ngfxe-emu-session` opens a session from them. They live here because
//! a frontend builds options without linking a machine. [`Default`] is the run with no flag.
//!
//! Most flags are checked as they are read and typed here. The rest can only be judged once the image is read and the
//! board resolved: `--keys` (against the board's key names), `--lcd`, `--camera`, `--adc`, `--battery`, `--sim`,
//! `--fold-at`, `--expect-flash-sha256`, `--fbus-tcp`, `--ir-tcp`. Those keep the user's spelling as a string, and the
//! session parses them when it opens, in a fixed order (`ngfxe-emu-spec`). The spellings of `--lcd`, `--sim`,
//! `--camera`, `--battery` and `--adc` are also hashed raw into the snapshot's options identity: `--battery 50` and
//! `--battery 50.0` are two machines to a snapshot.
//!
//! Paths are data ([`HostPath`]): nothing here opens a file.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::common::HostPath;
use crate::position::Notice;
use crate::saved::CellWire8;

/// Everything a session is opened with, one group per concern.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SessionOptions {
    /// The image and what is laid on the die with it.
    pub media: MediaOptions,
    /// Which machine: the board, the NOR's JEDEC triple, the panel, the accessories fitted.
    pub board: BoardOptions,
    /// The virtual cell and the network's host script.
    pub net: NetOptions,
    /// The SIM in the holder.
    pub sim: SimOptions,
    /// The battery and the ADC readings around it.
    pub battery: BatteryOptions,
    /// What the camera sees.
    pub camera: CameraOptions,
    /// What the microphone hears (`--mic FILE.wav|live|none`); `None`: the built-in sample.
    pub mic: Option<MicOptions>,
    /// The cable and the air: the FBUS script, the host links.
    pub links: LinkOptions,
    /// The RTC's backup cell.
    pub rtc: RtcOptions,
    /// The kept phone this session runs as (the apps' phone folder); no command-line flag.
    pub keep: Option<PhoneFolderRef>,
    /// Observers: traces, folds, probes, logs.
    pub instruments: InstrumentOptions,
    /// The scripted user: keys and scenarios.
    pub scripts: ScriptOptions,
    /// Snapshots and the rewind ring.
    pub snapshots: SnapshotOptions,
    /// The modes that change the machine (each announced by the run).
    pub machine: MachineOptions,
    /// The files and the chatter a run produces.
    pub outputs: OutputOptions,
    /// How long, and in which mode, the run goes.
    pub run: RunOptions,
}

// ---------------------------------------------------------------------------------------------------------------
// media

/// The image and what is laid on the die with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaOptions {
    /// `--firmware PATH` or `--flash PATH`: the image the machine boots. The command line requires one; an app's
    /// session with a kept phone may take its media from the phone folder instead.
    pub image: Option<ImageSource>,
    /// `--ppm PATH`: erase the image's PPM window and lay this window image there (a language pack or a UCP, starting
    /// `PPM\0` or `PPMV`). The window is at its header's `+0x8C` where that lies on the die, else
    /// `0x01800000..0x019FFFFF` (`ngfxe_fw_write::layout::DieLayout::of_image`).
    pub ppm: Option<HostPath>,
    /// `--pmm PATH`: a flat PMM image laid on the die at [`MediaOptions::pmm_base`].
    pub pmm: Option<HostPath>,
    /// `--pmm-base A`: where `--pmm` is laid; default [`PMM_BASE_DEFAULT`].
    pub pmm_base: u32,
    /// `--nor-out PATH`: save the whole die, with every program and erase the firmware did, when the run ends.
    pub nor_out: Option<HostPath>,
    /// `--expect-flash-sha256 H`, as spelled: the SHA-256 the guest's view of the MCU span must have at reset
    /// (malformed or different: exit 6; empty: none).
    pub expect_sha256: Option<String>,
}

/// The default PMM base: the start of PMM category 2.
pub const PMM_BASE_DEFAULT: u32 = 0x01A0_0000;

impl Default for MediaOptions {
    fn default() -> Self {
        MediaOptions {
            image: None,
            ppm: None,
            pmm: None,
            pmm_base: PMM_BASE_DEFAULT,
            nor_out: None,
            expect_sha256: None,
        }
    }
}

/// Which flag gave the image, and so what it may be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageSource {
    /// `--firmware PATH`: a decrypted MCU image laid at `0x01000000` (a whole die is accepted too).
    Firmware(HostPath),
    /// `--flash PATH`: a whole die, exactly the board's NOR size.
    Flash(HostPath),
}

impl ImageSource {
    /// The file.
    #[must_use]
    pub fn path(&self) -> &HostPath {
        match self {
            ImageSource::Firmware(p) | ImageSource::Flash(p) => p,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// board

/// Which machine.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BoardOptions {
    /// `--board ID`: a board revision the build is legal on (`ngfxe board list`); none: the first board the image's
    /// identity block pairs with, resolved when the session opens.
    pub id: Option<String>,
    /// `--flash-id M:D:E`: the JEDEC triple the NOR answers instead of the board's.
    pub flash_id: Option<JedecId>,
    /// `--lcd PANEL|none`, as spelled: the panel on the UIF 9-bit link; none: the board's first. Judged against the
    /// display model's panels when the session opens.
    pub lcd: Option<String>,
    /// `--fit CONNECTOR=ACCESSORY` (repeatable): the accessories with models fitted when the phone is made, in the
    /// order given (the 3220's Fun Shell at its `cover`), judged against the board's connectors when the session opens.
    /// Empty: none, and a replay log can keep format 10, its options format 6 ([`crate::OPTIONS_FORMAT`]).
    pub fitted: Vec<Fitted>,
    /// The board takes a USB cable: the session sets it from its board as it opens, whatever stood here. A cable may
    /// then be put in or taken out while it runs, so its log holds this by name (`saved::named`).
    #[serde(skip)]
    pub usb_cable: bool,
    /// The board takes the stereo headset that names itself on the Pop-Port's line: set and held likewise.
    #[serde(skip)]
    pub stereo_headset: bool,
}

/// An accessory with a model, fitted at a connector when the phone is made (`--fit CONNECTOR=ACCESSORY`;
/// `ngfxe_desc::AccessoryKind::Model`), both by id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Fitted {
    /// The connector.
    pub connector: crate::common::ConnectorId,
    /// The accessory.
    pub accessory: crate::common::AccessoryId,
}

impl Fitted {
    /// The accessory `accessory` fitted at the connector `connector`.
    #[must_use]
    pub fn new(connector: &str, accessory: &str) -> Fitted {
        Fitted {
            connector: crate::common::ConnectorId(String::from(connector)),
            accessory: crate::common::AccessoryId(String::from(accessory)),
        }
    }

    /// As `--fit` spells it: `CONNECTOR=ACCESSORY`.
    #[must_use]
    pub fn spelling(&self) -> String {
        alloc::format!("{}={}", self.connector.0, self.accessory.0)
    }
}

/// A JEDEC triple as `--flash-id` reads it (`%x:%x:%x`): 32 bits each, so the options identity prints what was typed
/// (`%04X`) while the NOR answers the low 16 bits.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct JedecId {
    /// The manufacturer id.
    pub mfr: u32,
    /// The device id.
    pub dev: u32,
    /// The extended id.
    pub ext: u32,
}

// ---------------------------------------------------------------------------------------------------------------
// net

/// The virtual cell and the network's host script.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NetOptions {
    /// `--net off|KEY=VAL,…`: the cell the radio hears. Repeated `--net` flags edit one cell in turn.
    pub cell: CellOptions,
    /// `--sms-in`, `--call-in`, `--hangup` in the order given (at most [`NET_HOST_MAX`]); the network fires them in
    /// step order, equal steps in this order.
    pub host: Vec<NetHostEvent>,
}

/// The cap on the network's host script.
pub const NET_HOST_MAX: usize = 16;

/// The cell a network operator would configure: the network's host-settable fields and the burst-level network's keys
/// ([`AirOptions`]). [`Default`] is the default cell with the air's defaults.
///
/// In a replay log's header (options formats 6 to 8) the fields keep this order, but [`CellOptions::content`],
/// [`CellOptions::poc`] and [`CellOptions::relay`] ride in the internet field's value (the private `CellWire` and
/// `InternetWire`): an option set that uses none of them keeps format 6's bytes. [`CellOptions::stream`] follows the
/// cell in format 8 alone (`CellWire8`); a log without the streaming server keeps format 7 or 6
/// ([`crate::encode_replay_header`]). [`CellOptions::time`] follows the header in replay format 21; a log of an earlier
/// format ran with the time off ([`NetTime::BEFORE`]). [`CellOptions::settings`] follows the time in replay format 22,
/// written only where it is off, and always in format 23. An option added since goes into format 23's list by name
/// (`saved::named`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "CellWire8", into = "CellWire8")]
pub struct CellOptions {
    /// There is a cell at all (`--net off`: none, the radio hears nothing).
    pub on: bool,
    /// `arfcn`: the BCCH carrier, 1..124 (GSM 900).
    pub arfcn: u16,
    /// `bsic`: NCC << 3 | BCC, 0..63.
    pub bsic: u8,
    /// `plmn`'s MCC.
    pub mcc: u16,
    /// `plmn`'s MNC.
    pub mnc: u16,
    /// The MNC was written with three digits.
    pub mnc3: bool,
    /// `lac`: the location area code, 1..0xFFFD.
    pub lac: u16,
    /// `ci`: the cell identity, 0..0xFFFF.
    pub ci: u16,
    /// `rxlev`: what a handset receives, −120..−20 dBm.
    pub rxlev_dbm: i32,
    /// `name`: the full network name (at most 31 bytes).
    pub name: String,
    /// `short`: the short network name (at most 15 bytes).
    pub short_name: String,
    /// `answer`: a party the phone calls answers after this much ringing, in ms (`answer=S` seconds, 0..600; 0 =
    /// never answers).
    pub answer_ms: u32,
    /// `gprs=1`: the cell offers GPRS.
    pub gprs: bool,
    /// `rac`: the routing area code, 0..255.
    pub rac: u8,
    /// `ber`, `seed`, `speech`, `codec`, `cs`, `slots`: the air between the cell and the handset, the far end's speech,
    /// a call's codec, the PDCH's coding scheme and its timeslots. Only an LLE session's burst-level network reads them.
    pub air: AirOptions,
    /// `internet`: the phone's internet, through the operator or the host; off by default.
    pub internet: Internet,
    /// `content`: what the operator's gateway does with another site's page: adapted for the phone (the default) or
    /// `served` as the site served it.
    pub content: Content,
    /// `poc=on`: the operator's push-to-talk service; off by default. It needs the operator's internet (`internet` not
    /// `off`) and is written as off without it.
    pub poc: bool,
    /// `relay=on`: the phone's own connections to the internet go through the host; off by default. It needs
    /// `internet=host` and is written as off without it.
    pub relay: bool,
    /// `stream=on`: the operator's streaming server (RTSP); off by default. It needs the operator's internet on a GPRS
    /// cell ([`CellOptions::stream_on`]) and is written as off without it.
    pub stream: bool,
    /// `services=on`: the network answers what the phone's menus and service codes ask of it without a call (divert,
    /// call waiting, barring, `*100#`); off by default, when it refuses the request.
    pub services: bool,
    /// `mail=on`: the operator's mail service (SMTP, POP3 and IMAP4, one mailbox, nothing outside the machine); off by
    /// default. It needs the operator's internet on a GPRS cell ([`CellOptions::mail_on`]).
    pub mail: bool,
    /// `sync=on`: the operator's Sync service (SyncML over HTTP: contacts, calendar and tasks, nothing outside the
    /// machine); off by default. It needs what the mail service needs ([`CellOptions::sync_on`]).
    pub sync: bool,
    /// The host keeps the phone's mailbox from one start of the phone to the next: it hears of each change
    /// ([`crate::api::Event::Mailbox`]) and may put the mailbox back ([`crate::api::Command::MailboxBack`]). Off by
    /// default, and nothing without the mail service ([`CellOptions::mailbox_on`]). No `--net` key: `ngfxe run
    /// --mailbox` and the apps set it.
    pub mailbox: bool,
    /// The host may set the network's clock anew while the phone runs ([`NetHost::Time`],
    /// [`crate::api::Command::TimeIn`]), as after a time in which the phone stood still. Off by default. No `--net` key:
    /// `--time-in` and the apps set it.
    pub clock_again: bool,
    /// `time=`, `clock=`, `zone=`, `dst=`: the network's time, which MM INFORMATION carries after each registration.
    pub time: NetTime,
    /// `settings=on` (the default) or `off`: the operator sends the phone its settings by itself after it first
    /// registers. Off for a phone that has had them, as the apps start one from its kept memory: they come only when
    /// asked for. Nothing without the internet.
    pub settings: bool,
    /// `push=on` or `off` (the default): the operator's push server. The phone gets its service messages
    /// ([`NetHost::Service`], [`crate::api::Command::ServiceIn`]), with the internet, and a program in the phone the
    /// texts for its port ([`NetHost::Port`], [`crate::api::Command::PortIn`]); special texts too ([`NetHost::Smart`],
    /// [`crate::api::Command::SmartIn`]), and flash texts ([`NetHost::Flash`], [`crate::api::Command::FlashIn`]).
    pub push: bool,
    /// `broadcast=on`: cell broadcast; off by default. The cell sends its texts to every phone in it, the area's name
    /// first ([`NetHost::Broadcast`], [`crate::api::Command::BroadcastIn`]).
    pub broadcast: bool,
}

/// The network's time (`--net time= clock= zone= dst=`): whether MM INFORMATION carries it after each registration, when
/// the network's clock starts and its zone. The clock runs from its start with the machine's, so a run and its replay
/// see the same time; the text messages' time stamps read it too. [`Default`]: on, from 2026-01-01 00:00 UTC (the
/// cell's epoch), in UTC, as the command line and the tests run. The apps give the computer's clock and offset as the
/// phone starts, which a replay log's header then holds.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetTime {
    /// `time=on` (the default) or `off`: MM INFORMATION carries the time zone, the universal time and the daylight
    /// saving (24.008 10.5.3.8, 10.5.3.9, 10.5.3.12).
    pub on: bool,
    /// `clock=SECONDS`: the network's clock as the run begins (from a boot, or from a snapshot restored), in seconds
    /// since 1970-01-01 00:00 UTC, from [`NetTime::CLOCK_MIN`] to [`NetTime::CLOCK_MAX`] (the years a time stamp's two
    /// digits hold); none: the cell's epoch, 2026-01-01 00:00 UTC, at the machine's tick 0.
    pub clock: Option<u64>,
    /// `zone=±HH:MM`: the network's local time zone, daylight saving included, in quarter hours east of UTC, from
    /// −48 (−12:00) to 56 (+14:00).
    pub zone_q: i8,
    /// `dst=0`, `1` or `2`: the hours of daylight saving the zone holds.
    pub dst: u8,
}

impl NetTime {
    /// The time as a replay log before format 21 ran it: no time in MM INFORMATION, the clock from the epoch, in UTC.
    pub const BEFORE: NetTime = NetTime {
        on: false,
        clock: None,
        zone_q: 0,
        dst: 0,
    };
    /// The earliest clock: 2000-01-01 00:00:00 UTC.
    pub const CLOCK_MIN: u64 = 946_684_800;
    /// The latest clock: 2099-12-31 23:59:59 UTC.
    pub const CLOCK_MAX: u64 = 4_102_444_799;
    /// The zones' range in quarter hours: −12:00 to +14:00.
    pub const ZONE_Q: core::ops::RangeInclusive<i8> = -48..=56;

    /// The network's clock as it starts, in seconds after 2000-01-01 00:00 UTC (what the network counts from); none for
    /// the cell's epoch.
    #[must_use]
    pub fn start_2000(&self) -> Option<u64> {
        self.clock.map(|c| c.saturating_sub(Self::CLOCK_MIN))
    }
}

impl Default for NetTime {
    fn default() -> Self {
        NetTime {
            on: true,
            clock: None,
            zone_q: 0,
            dst: 0,
        }
    }
}

impl CellOptions {
    /// The operator's push-to-talk service runs (`poc=on` with the operator's internet): the session's log may hold the
    /// link's frames.
    #[must_use]
    pub fn poc_on(&self) -> bool {
        self.poc && self.internet != Internet::Off
    }

    /// The phone has the operator's internet (a GPRS cell, on, with the internet on): the MMSC, the suites offered over
    /// the air.
    #[must_use]
    pub fn mms_on(&self) -> bool {
        self.on && self.gprs && self.internet != Internet::Off
    }

    /// The relay could carry the phone's own connections: the internet through the host, on a GPRS cell. Elsewhere the
    /// command line refuses `relay=on` and the session ignores it.
    #[must_use]
    pub fn relay_possible(&self) -> bool {
        self.internet == Internet::Host && self.gprs
    }

    /// The relay carries a phone's own connections (`relay=on` where it can, on a cell that is on).
    #[must_use]
    pub fn relay_on(&self) -> bool {
        self.mms_on() && self.relay && self.relay_possible()
    }

    /// The operator's streaming server could run: the operator's internet (`internet` not `off`) on a GPRS cell.
    /// Elsewhere the command line refuses `stream=on` and the session runs no server.
    #[must_use]
    pub fn stream_possible(&self) -> bool {
        self.internet != Internet::Off && self.gprs
    }

    /// The operator's streaming server runs (`stream=on` where it can, on a cell that is on): the session's log is
    /// written in options format 8.
    #[must_use]
    pub fn stream_on(&self) -> bool {
        self.mms_on() && self.stream && self.stream_possible()
    }

    /// The operator's mail and Sync services could run: the operator's internet (`internet` not `off`) on a GPRS cell.
    /// Elsewhere the command line refuses `mail=on` and `sync=on` and the session runs neither.
    #[must_use]
    pub fn mail_possible(&self) -> bool {
        self.internet != Internet::Off && self.gprs
    }

    /// The operator's mail service runs (`mail=on` where it can, on a cell that is on).
    #[must_use]
    pub fn mail_on(&self) -> bool {
        self.mms_on() && self.mail && self.mail_possible()
    }

    /// The host keeps the phone's mailbox: asked for, and the mail service runs.
    #[must_use]
    pub fn mailbox_on(&self) -> bool {
        self.mailbox && self.mail_on()
    }

    /// The operator's Sync service runs (`sync=on` where it can, on a cell that is on).
    #[must_use]
    pub fn sync_on(&self) -> bool {
        self.mms_on() && self.sync && self.mail_possible()
    }
}

impl Default for CellOptions {
    fn default() -> Self {
        CellOptions {
            on: true,
            arfcn: 62,
            bsic: (1 << 3) | 5,
            mcc: 1,
            mnc: 1,
            mnc3: false,
            lac: 1,
            ci: 1,
            rxlev_dbm: -62,
            name: String::from("ngfxe"),
            short_name: String::from("ngfxe"),
            answer_ms: 3000,
            gprs: false,
            rac: 1,
            air: AirOptions::default(),
            internet: Internet::Off,
            content: Content::Adapted,
            poc: false,
            relay: false,
            stream: false,
            services: false,
            mail: false,
            sync: false,
            mailbox: false,
            clock_again: false,
            time: NetTime::default(),
            settings: true,
            push: false,
            broadcast: false,
        }
    }
}

/// The `--net` options' choices and their names, from `ngfxe-net-vocab`. Their order and defaults are part of the saved
/// options (written by variant index).
pub use ngfxe_net_vocab::net_options::{
    Content, FarSpeech, Internet, PdchCoding, PdchSlots, SettingsFormat, SpeechCodec,
};

/// The burst-level network's keys: what an LLE session's radio meets on the air, what the far end says on a call, the
/// codec the network assigns it, the coding scheme of the PDCH's data blocks and the timeslots that carry them. HLE
/// mode's network exchanges layer-2 blocks with the DSP model and reads none of them. [`Default`]: an error-free channel
/// of seed 0, the far end playing what the call's number plays (`number`), the full rate, CS-1 on one timeslot.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct AirOptions {
    /// `ber=PPM`: raw bit errors injected on the downlink's coded bits, in parts per million, 0..=1,000,000 (what
    /// 45.008's RXQUAL measures).
    pub ber_ppm: u32,
    /// `seed=N`: the channel's seed, 0..=2,147,483,647 (the noise it draws; replayed with the session).
    pub seed: u32,
    /// `speech=number|idle|echo|seq`: the far end's speech on a call (`number`, the default: what the call's number
    /// plays, the built-in sounds' dial plan).
    pub speech: FarSpeech,
    /// `codec=fr|efr|amr12.2|…|amr4.75`: the speech codec the network assigns a call's TCH/F.
    pub codec: SpeechCodec,
    /// `cs=1..4`: the coding scheme of the PDCH's data blocks both ways: what the network's uplink assignments command
    /// and its downlink data blocks use (45.003 §5.1).
    pub cs: PdchCoding,
    /// `slots=1..4`: the timeslots that carry packet data. A replay log holds it by name (`saved::named`); one that
    /// does not name it ran with one.
    #[serde(skip)]
    pub slots: PdchSlots,
}

/// One event of the network's host script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetHostEvent {
    /// The step count it happens at (the network pump's first 4,096-step point at or after it).
    pub at: u64,
    /// What happens.
    pub what: NetHost,
}

/// What a host event does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetHost {
    /// `--sms-in STEP:FROM:TEXT`: the service centre has a text for the phone.
    Sms {
        /// The originator: a number or a name ([`crate::sms::sender`]).
        from: String,
        /// The text, of at most [`crate::sms::PARTS_MAX`] messages: a longer one than a message holds goes in parts.
        text: String,
    },
    /// `--call-in STEP:FROM`: a call for the phone.
    Call {
        /// The caller: digits, `+` first when international.
        from: String,
    },
    /// `--hangup STEP`: the far end clears the call.
    Hangup,
    /// `--settings-in STEP[:FORMAT]`: the operator sends the phone its internet settings (the network needs its
    /// internet option, `--net internet=`).
    Settings {
        /// The provisioning format.
        format: SettingsFormat,
    },
    /// `--hangup STEP:NUMBER`: of two calls (`--net services=on`), the far end with this number clears its own.
    HangupOf {
        /// The far end's number, as it called or was called.
        peer: String,
    },
    /// `--service-in STEP:show|open:URL[ TEXT]`: the operator's push server sends the phone a service message (the
    /// network needs `push=on`, which the flag switches on).
    Service {
        /// The phone opens the page by itself; else it shows the text, and the page when its user asks for it.
        opens: bool,
        /// The page's address ([`crate::push::service`]).
        url: String,
        /// The text (none is shown where the phone opens the page).
        text: String,
    },
    /// `--broadcast-in STEP:TOPIC[/LANGUAGE]:TEXT`: the cell broadcasts a text on a topic (the network needs
    /// `broadcast=on`, which the flag switches on).
    Broadcast {
        /// The topic.
        topic: u16,
        /// The language, two small letters (ISO 639); empty where none is said.
        language: String,
        /// The text ([`crate::broadcast::broadcast`]).
        text: String,
    },
    /// `--port-in STEP:FROM:PORT:TEXT`: the service centre has a text for a program in the phone that waits at a port
    /// (the network needs `push=on`, which the flag switches on).
    Port {
        /// The originator: a number or a name ([`crate::sms::sender`]).
        from: String,
        /// The port, not 0.
        port: u16,
        /// The text, of at most [`crate::sms::PARTS_MAX`] messages ([`crate::sms::port_parts`]).
        text: String,
    },
    /// `--smart-in STEP:FROM:KIND:CONTENT`: the network sends the phone a special text (the network needs `push=on`,
    /// which the flag switches on).
    Smart {
        /// The sender, a number or a name.
        from: String,
        /// What it is.
        kind: crate::smart::Smart,
        /// What it holds ([`crate::smart::smart`]).
        content: String,
    },
    /// `--flash-in STEP:FROM:TEXT`: the service centre has a flash text for the phone, one it shows as it comes (the
    /// network needs `push=on`, which the flag switches on).
    Flash {
        /// The originator: a number or a name ([`crate::sms::sender`]).
        from: String,
        /// The text, of at most [`crate::sms::PARTS_MAX`] messages ([`crate::sms::parts`]).
        text: String,
    },
    /// `--position-in STEP:NOTICE:FROM`: somebody asks where the phone is (the network needs `services=on`).
    Position {
        /// What the phone does with its user.
        notice: Notice,
        /// Who asks: a number or a name, as a text's sender ([`crate::sms::sender`]).
        from: String,
    },
    /// `--time-in STEP:CLOCK[,ZONE[,DST[,wait]]]`: the network's clock is set anew, and a phone in the network is told
    /// (the network needs [`CellOptions::clock_again`], which the flag switches on).
    Time {
        /// The time, in seconds since 1970-01-01 00:00 UTC, as [`NetTime::clock`].
        clock: u64,
        /// The local time zone, as [`NetTime::zone_q`].
        zone_q: i8,
        /// The hours of daylight saving in it, as [`NetTime::dst`].
        dst: u8,
        /// Whether the phone is paged for it. Otherwise it is told at the end of the connection it has next.
        page: bool,
    },
}

// ---------------------------------------------------------------------------------------------------------------
// the world around the phone

/// The SIM in the holder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimOptions {
    /// `--sim mini|none|pin:NNNN|full[:NNNN]`, as spelled (default `mini`: the built-in test card, PIN disabled).
    pub spec: String,
}

impl Default for SimOptions {
    fn default() -> Self {
        SimOptions {
            spec: String::from("mini"),
        }
    }
}

/// The battery and the ADC readings around it, set when the session opens (also by `Command::Battery`, which the
/// session refuses while the machine runs).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BatteryOptions {
    /// `--battery PCT`, as spelled: the board's pack as a Li-ion cell PCT % full; none: VBAT pinned at the board's
    /// reading.
    pub cell: Option<String>,
    /// `--adc CH=VAL[,CH=VAL…]`, as spelled: UEM ADC readings (10-bit) over the board's defaults.
    pub adc: Option<String>,
}

/// What the camera sees.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CameraOptions {
    /// `--camera pattern|none|live|FILE`, as spelled; none: `pattern`, the built-in moving test card. `FILE` is a PNG,
    /// BMP or binary PPM the frontend reads; `live` is the host's camera, its frames pushed while the machine runs
    /// (`Command::CameraFrame`), and a file named `live` is `./live`.
    pub scene: Option<String>,
}

/// The spelling that makes the camera or the microphone the host's live one (`--camera live`, `--mic live`).
pub const LIVE: &str = "live";
/// `--camera pattern`: the camera's moving test card, the default; also the name of a supplied scene that puts the card
/// in front of the lens.
pub const PATTERN: &str = "pattern";
/// `--camera none`: no picture. The microphone's [`SILENT`] is spelled alike but is another constant.
pub const CAMERA_NONE: &str = "none";

impl CameraOptions {
    /// `--camera live`: the host's camera, live.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.scene.as_deref() == Some(LIVE)
    }

    /// The picture's file `--camera` names, if it names one (not `pattern`, `none` or `live`): what a frontend reads.
    #[must_use]
    pub fn file(&self) -> Option<&str> {
        self.scene
            .as_deref()
            .filter(|s| !matches!(*s, PATTERN | CAMERA_NONE | LIVE))
    }

    /// `--camera` as spelled, or [`PATTERN`] when none is given: what the options identity and a snapshot's words name.
    #[must_use]
    pub fn spelling(&self) -> &str {
        self.scene.as_deref().unwrap_or(PATTERN)
    }
}

/// What the microphone hears.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicOptions {
    /// `--mic FILE.wav`: mono 16-bit PCM at any rate, heard from its start each time the DSP listens. `live`: the
    /// host's microphone, its sound pushed while the machine runs (`Command::MicPcm`) and heard in guest time. `none`:
    /// silence (no `--mic` is the built-in sample). A file named `live` or `none` is `./live` or `./none`.
    pub wav: HostPath,
}

/// The spelling that makes the microphone silent (`--mic none`).
pub const SILENT: &str = "none";

impl MicOptions {
    /// `--mic live`: the host's microphone, live.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.wav.as_str() == LIVE
    }

    /// `--mic none`: silence.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.wav.as_str() == SILENT
    }

    /// The WAV file `--mic` names, unless it is `live` or `none`: what a frontend reads.
    #[must_use]
    pub fn file(&self) -> Option<&str> {
        (!self.is_live() && !self.is_silent()).then(|| self.wav.as_str())
    }
}

/// The RTC's backup cell.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RtcOptions {
    /// `--rtc FILE`: restored at the start (advanced by the host time that passed), saved at the end.
    pub file: Option<HostPath>,
}

/// A kept phone: the session starts from its media and RTC and persists them incrementally.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneFolderRef {
    /// The phone folder's name under the data root: `<product>-<version>-<hash>`.
    pub folder: String,
}

// ---------------------------------------------------------------------------------------------------------------
// links

/// The cable and the air.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LinkOptions {
    /// The scripted PC on the FBUS cable: present as soon as any of `--fbus-send`, `--fbus-until`, `--fbus-log`,
    /// `--fbus-walk` is given. Exclusive with [`LinkOptions::fbus_tcp`].
    pub fbus_script: Option<FbusScript>,
    /// `--fbus-tcp [ADDR:]PORT`, as spelled: the cable to a host tool over TCP.
    pub fbus_tcp: Option<String>,
    /// `--ir-tcp [ADDR:]PORT`, as spelled: the IrDA air to a host peer over TCP.
    pub ir_tcp: Option<String>,
    /// `--link-log`: decode the FBUS and IrLAP frames crossing the TCP links.
    pub link_log: bool,
}

/// The cap on scripted FBUS sends.
pub const FBUS_SEND_MAX: usize = 16;
/// The cap on one send's payload.
pub const FBUS_PAYLOAD_MAX: usize = 1024;

/// The scripted PC on the FBUS cable.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FbusScript {
    /// `--fbus-send STEP:TYPE:HEX`, in step order, equal steps in the order given (at most [`FBUS_SEND_MAX`]).
    pub sends: Vec<FbusSend>,
    /// `--fbus-until TYPE:MSG[:GRACE]`: the last one given.
    pub until: Option<FbusUntil>,
    /// `--fbus-walk STEP[:ID]`: the last one given.
    pub walk: Option<FbusWalk>,
}

/// One scripted message to the phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FbusSend {
    /// The step count it is sent at (the FBUS script's first 256-step point at or after it).
    pub at: u64,
    /// The PhoNet message type.
    pub msg_type: u8,
    /// The payload, framed as gnokii frames it (1..[`FBUS_PAYLOAD_MAX`] bytes).
    pub payload: Vec<u8>,
}

/// Stop the run `grace` steps after the phone sends `msg_type` with message id `msg_id` (byte 3).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FbusUntil {
    /// The message type to wait for.
    pub msg_type: u8,
    /// The message id (payload byte 3).
    pub msg_id: u8,
    /// Steps to run on after it (default 5 M).
    pub grace: u64,
}

/// List the FileManager tree by PN_FILE `0x14` from object `id`, starting at step `at`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FbusWalk {
    /// The step count the walk starts at.
    pub at: u64,
    /// The object to start from (default `0x0001`).
    pub id: u16,
}

// ---------------------------------------------------------------------------------------------------------------
// instruments

/// Observers. None changes what the guest sees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentOptions {
    /// `--trace FILE`: the DR4T MMIO/memory trace.
    pub trace: Option<HostPath>,
    /// `--lstrace FILE`: the LST1 lockstep trace.
    pub lstrace: Option<HostPath>,
    /// `--lstrace-from N`: open the lockstep trace at step N (default 0).
    pub lstrace_from: u64,
    /// `--lstrace-steps N`: close it after N steps (0: at the run's end).
    pub lstrace_steps: u64,
    /// `--fold-at N[,N…]`, as spelled: the boot guard's FNV-1a folds of {pc, r0–r15, cpsr} before these steps.
    pub fold_at: Option<String>,
    /// `--signatures FILE`: the landmark set (TOML) that resolves `assert_fail` and `hw_reset_generate`.
    pub signatures: Option<HostPath>,
    /// The probes.
    pub probes: ProbeOptions,
    /// `--swi-log`: every SWI, where, its immediate, r0/r1 at entry and r0 when the caller resumes.
    pub swi_log: bool,
    /// `--dsp-log`: print the MDI dialogue and the cell's protocol.
    pub dsp_log: bool,
    /// `--poll-k K`: the poll detector's threshold (default 1,000; hashed into the options identity).
    pub poll_k: u32,
    /// `--speed-every N`: the host's speed every N steps and for the run (0: off).
    pub speed_every: u64,
}

/// The poll detector's default threshold.
pub const POLL_K_DEFAULT: u32 = 1000;

impl Default for InstrumentOptions {
    fn default() -> Self {
        InstrumentOptions {
            trace: None,
            lstrace: None,
            lstrace_from: 0,
            lstrace_steps: 0,
            fold_at: None,
            signatures: None,
            probes: ProbeOptions::default(),
            swi_log: false,
            dsp_log: false,
            poll_k: POLL_K_DEFAULT,
            speed_every: 0,
        }
    }
}

/// The probes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeOptions {
    /// `--mmio-log A..B|A+LEN|A[,…]`: print every MMIO access inside these windows (at most [`MMIO_WINDOWS_MAX`] over
    /// every `--mmio-log` flag).
    pub mmio_windows: Vec<MmioWindow>,
    /// `--mmio-log-max N`: stop printing after N lines (default 4,000; `--uem-log` shares the budget).
    pub log_max: u64,
    /// `--uem-log REGS`: the UEM registers whose accesses are printed, as a bit mask (`all`: every bit).
    pub uem_regs: u32,
    /// `--mmio-hist`: the histogram of MMIO accesses by (block, offset, direction).
    pub mmio_hist: bool,
    /// `--watch PC[,PC…]`: registers at the first `watch_max` hits of each pc, bit 0 cleared (at most
    /// [`WATCH_MAX`] over every `--watch` flag).
    pub watch: Vec<u32>,
    /// `--watch-max N` (default 8).
    pub watch_max: u32,
    /// `--pc-hist`: the executed-pc histogram in 16-byte buckets.
    pub pc_hist: bool,
    /// `--watch-pc PC`: the register file the first time PC executes (0: off).
    pub watch_pc: u32,
    /// `--report-top N`: rows per probe table (default 40).
    pub report_top: u32,
    /// `--coverage`: the coverage table at the end of the report, what the run touched that nothing models. A report,
    /// not part of the run's identity: no replay log holds it, and neither the options identity nor a snapshot reads
    /// it.
    #[serde(skip)]
    pub coverage: bool,
    /// `--coverage-out FILE`: every row of the coverage table, tab-separated (it also turns the table on). A report,
    /// like `--coverage`.
    #[serde(skip)]
    pub coverage_out: Option<HostPath>,
}

/// The cap on `--mmio-log` windows.
pub const MMIO_WINDOWS_MAX: usize = 8;
/// The cap on `--watch` pcs.
pub const WATCH_MAX: usize = 64;

impl Default for ProbeOptions {
    fn default() -> Self {
        ProbeOptions {
            mmio_windows: Vec::new(),
            log_max: 4000,
            uem_regs: 0,
            mmio_hist: false,
            watch: Vec::new(),
            watch_max: 8,
            pc_hist: false,
            watch_pc: 0,
            report_top: 40,
            coverage: false,
            coverage_out: None,
        }
    }
}

/// An inclusive address window of `--mmio-log`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MmioWindow {
    /// The first address.
    pub lo: u32,
    /// The last address.
    pub hi: u32,
}

// ---------------------------------------------------------------------------------------------------------------
// scripts, snapshots

/// The scripted user.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScriptOptions {
    /// `--keys STEP:KEY[:HOLD],…`, as spelled: judged against the board's key names when the session opens. Only the
    /// last `--keys` counts.
    pub keys: Option<String>,
    /// `--scenario FILE`: a scripted user (exit 3 when it fails).
    pub scenario: Option<HostPath>,
    /// `--scenario-shots DIR`: save each checkpoint's screen there as `NAME.png`.
    pub scenario_shots: Option<HostPath>,
}

/// Snapshots and the rewind ring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotOptions {
    /// `--snapshot-at WHEN[,…]` over every such flag (at most [`SNAPSHOT_AT_MAX`]); needs [`SnapshotOptions::out`].
    pub at: Vec<SnapshotPoint>,
    /// `--snapshot-out FILE`: the whole machine at the run's end; `--snapshot-at` files are named after it.
    pub out: Option<HostPath>,
    /// `--snapshot-in FILE`: restore, then run `--steps` more.
    pub restore: Option<HostPath>,
    /// `--rewind N[:K]`: a capture every N steps, the last K kept.
    pub rewind: Option<Rewind>,
    /// `--rewind-out FILE`: where a failure writes the ring's oldest capture (default `rewind.snap`).
    pub rewind_out: HostPath,
}

/// The cap on `--snapshot-at` points.
pub const SNAPSHOT_AT_MAX: usize = 16;
/// The default `--rewind-out`.
pub const REWIND_OUT_DEFAULT: &str = "rewind.snap";
/// The default ring size.
pub const REWIND_SLOTS_DEFAULT: u32 = 8;
/// The largest ring.
pub const REWIND_SLOTS_MAX: u32 = 64;

impl Default for SnapshotOptions {
    fn default() -> Self {
        SnapshotOptions {
            at: Vec::new(),
            out: None,
            restore: None,
            rewind: None,
            rewind_out: HostPath(String::from(REWIND_OUT_DEFAULT)),
        }
    }
}

/// A `--snapshot-at` point: taken at the top of the first step at or after `at` whose event holds (a step point:
/// always).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SnapshotPoint {
    /// The event waited for; `None` for a plain step point.
    pub event: Option<SnapEvent>,
    /// The step it is taken at or after (an event point written without `@STEP`: 0).
    pub at: u64,
}

/// What a `--snapshot-at` event point waits for.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SnapEvent {
    /// `nor-erase`: a NOR erase in flight.
    NorErase,
    /// `nor-program`: a NOR program in flight.
    NorProgram,
    /// `dma`: a DMA transfer.
    Dma,
    /// `off`: the phone switched off.
    Off,
    /// `call`: a call up.
    Call,
}

impl SnapEvent {
    /// Every event.
    pub const ALL: [SnapEvent; 5] = [
        SnapEvent::NorErase,
        SnapEvent::NorProgram,
        SnapEvent::Dma,
        SnapEvent::Off,
        SnapEvent::Call,
    ];

    /// Its name on the command line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            SnapEvent::NorErase => "nor-erase",
            SnapEvent::NorProgram => "nor-program",
            SnapEvent::Dma => "dma",
            SnapEvent::Off => "off",
            SnapEvent::Call => "call",
        }
    }

    /// The event of a name.
    #[must_use]
    pub fn from_name(name: &[u8]) -> Option<SnapEvent> {
        SnapEvent::ALL.into_iter().find(|e| e.name().as_bytes() == name)
    }
}

/// The rewind ring's shape.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rewind {
    /// A capture every this many steps (> 0).
    pub every: u64,
    /// Captures kept, 1..[`REWIND_SLOTS_MAX`].
    pub slots: u32,
}

// ---------------------------------------------------------------------------------------------------------------
// machine

/// The modes that change the machine. Each but `power_hold` and `bootrom_discovery` is an input of the options identity
/// or saved in a model's section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineOptions {
    /// `--wdt-strict` (the default) / `--wdt-permissive`.
    pub watchdog: Watchdog,
    /// `--irq-deliver` (the default) / `--no-irq-deliver`: deliver CTSI IRQ/FIQ to the CPU.
    pub irq_deliver: bool,
    /// `--abort-at STEP[:fetch]` \[debug\]: the bus refuses the first CPU data access (or fetch) at or after STEP.
    pub abort_at: Option<AbortAt>,
    /// `--swi-nop` \[debug\]: an SWI completes with nothing entered.
    pub swi_nop: bool,
    /// `--nor-instant` \[debug\]: program and erase the NOR in zero time.
    pub nor_instant: bool,
    /// The OSMO trace window is mapped (`--no-osmo`: it is not).
    pub osmo: bool,
    /// `--bootrom-legacy`: only the documented boot-ROM stubs.
    pub bootrom_legacy: bool,
    /// The boot ROM's discovery record \[S\]: an undeclared boot-ROM entry returning instead of trapping. No flag sets
    /// it and nothing reads it: an undeclared entry traps, and neither the options identity nor the run's report names
    /// it. Kept only in the options' saved form.
    pub bootrom_discovery: Option<BootromDiscovery>,
    /// `--power-hold STEPS`: the power key is held from power-on for STEPS (0: not held); none: as long as the board's
    /// key set says, one second on most.
    pub power_hold: Option<u64>,
    /// `--dsp null|hle|replay:FILE|lle|shadow`: what sits behind the MDI. The value's default is `hle` (what a default
    /// option set saves); a session told nothing takes each DSP slot's own default (`ngfxe-emu-session`'s `dsp`: the
    /// DSP's own code), and the factory pins what a build was recorded on.
    pub dsp: DspChoice,
}

impl Default for MachineOptions {
    fn default() -> Self {
        MachineOptions {
            watchdog: Watchdog::Strict,
            irq_deliver: true,
            abort_at: None,
            swi_nop: false,
            nor_instant: false,
            osmo: true,
            bootrom_legacy: false,
            bootrom_discovery: None,
            power_hold: None,
            dsp: DspChoice::Hle,
        }
    }
}

/// What sits behind the MDI. This crate depends on no model: the assembly maps the choice to the node's DSP slot
/// (`ngfxe_emu_core::DspImpl`). A mode the build cannot run is refused when the session opens, naming `--dsp`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DspChoice {
    /// `hle`: the DCT-4 layer-1 model at the device phase's slot: the HLE machine (the default).
    #[default]
    Hle,
    /// `lle`: the Lead3 running the die's own DSP image as the UPP node's second agent.
    Lle,
    /// `shadow`: the LLE driving the machine, the HLE predicting from the tap, a comparator between them.
    Shadow,
    /// `null`: nothing behind the mailbox; the MCU's reaction is the measurement.
    Null,
    /// `replay:FILE`: a recorded transcript driven into the mailbox (a mailbox-only regression instrument).
    Replay(HostPath),
}

impl DspChoice {
    /// Every mode's name, in the order a refusal lists them.
    pub const NAMES: [&'static str; 5] = ["hle", "null", "replay", "lle", "shadow"];

    /// The DSP's own code runs on its emulated core, a bus master (`lle`, and `shadow`): LLE mode's machine (the node's
    /// `DspSetup::runs_own_code` once the slot is set up).
    #[must_use]
    pub const fn runs_own_code(&self) -> bool {
        matches!(self, DspChoice::Lle | DspChoice::Shadow)
    }

    /// Its name on the command line (`--dsp NAME`), the replay's without its file.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            DspChoice::Hle => "hle",
            DspChoice::Lle => "lle",
            DspChoice::Shadow => "shadow",
            DspChoice::Null => "null",
            DspChoice::Replay(_) => "replay",
        }
    }

    /// `--dsp`'s value: `hle`, `null`, `replay:FILE` (a file named), `lle` or `shadow`; `None` for anything else.
    #[must_use]
    pub fn parse(s: &str) -> Option<DspChoice> {
        match s {
            "hle" => Some(DspChoice::Hle),
            "null" => Some(DspChoice::Null),
            "lle" => Some(DspChoice::Lle),
            "shadow" => Some(DspChoice::Shadow),
            _ => match s.strip_prefix("replay:") {
                Some(f) if !f.is_empty() => Some(DspChoice::Replay(HostPath(String::from(f)))),
                _ => None,
            },
        }
    }
}

/// The UEM watchdog's mode (strict by default).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Watchdog {
    /// A starvation latches power off, as the UEM does.
    Strict,
    /// \[debug\] A starvation is counted and re-armed.
    Permissive,
}

/// `--abort-at`'s injection.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AbortAt {
    /// The step count (> 0) at or after which the first access is refused.
    pub step: u64,
    /// The refused access is the instruction fetch (`:fetch`) rather than a data access.
    pub fetch: bool,
}

/// The boot ROM's discovery record \[S\], which no node builds ([`MachineOptions::bootrom_discovery`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct BootromDiscovery {
    /// An undeclared `0x00840000` would copy (dst, src, len) → dst.
    pub memcpy: bool,
    /// The r0 an undeclared entry would return (default 0).
    pub r0: u32,
}

// ---------------------------------------------------------------------------------------------------------------
// outputs, run

/// The files and the chatter a run produces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputOptions {
    /// `--screenshot PNG`: the visible screen when the run ends.
    pub screenshot: Option<HostPath>,
    /// `--shot-every N`: also `<png>-<step>.png` every N steps when the screen changed (0: off).
    pub shot_every: u64,
    /// `--shot-scale N`: the screenshots' pixel scale (default 3).
    pub shot_scale: u32,
    /// `--audio-out FILE.wav`: the phone's sound, mono 16-bit at 16 kHz, in guest time.
    pub audio_out: Option<HostPath>,
    /// `--mute`: no host sound. `ngfxe run` plays none; the apps set it when their sound is off.
    pub mute: bool,
    /// `--quiet`: suppress the chatter and the reports (the lines tools parse still print).
    pub quiet: bool,
}

impl Default for OutputOptions {
    fn default() -> Self {
        OutputOptions {
            screenshot: None,
            shot_every: 0,
            shot_scale: 3,
            audio_out: None,
            mute: false,
            quiet: false,
        }
    }
}

/// How long, and in which mode, the run goes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct RunOptions {
    /// `--steps N`: instructions to execute (default 0, at most `i64::MAX`); with a host link and no `--steps` the run
    /// lasts until stopped.
    pub steps: u64,
    /// The image's identity and entry point alone. No flag sets it and nothing reads it (`ngfxe identify` answers
    /// without a session). Kept only in the options' saved form.
    pub entry_only: bool,
    /// An interactive session (the apps'): when the phone is off and nothing scripted can switch it on, the session
    /// waits for the power key instead of ending the run. No command-line flag.
    pub interactive: bool,
    /// A phone whose software stops itself at a failed assertion restarts by its own reset, as a real one does, a few
    /// times in a row at most (the apps); off, the run halts at the assertion. No command-line flag; a log holds it by
    /// name (`run.restarts`).
    #[serde(skip)]
    pub restarts: bool,
}
