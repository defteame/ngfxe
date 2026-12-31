// SPDX-License-Identifier: MPL-2.0

//! A running phone in the core, driven by the core's event loop a slice at a time
//! (`docs/architecture/apps.md#the-apps-crates`; the desktop runs this driver natively): the session, the key
//! translator beside it, the Pacer, the host links and the kept state.
//!
//! - Slices ([`Phone::step`]): 4 ms of guest time, however far behind real time the phone is (1 ms while a PC tool's
//!   client is connected; [`SLICE_MAX`] steps at full speed, [`SLICE_IO`] while a request works through storage), never
//!   more than 1 M steps (V8 tiers a function up only between calls).
//!   After each the worker yields through a `MessageChannel` ([`Next::Yield`]) or sleeps with `setTimeout`
//!   ([`Next::Sleep`]); commands are taken between slices. Behind real time a turn of the loop runs slices back to back
//!   for a while before it yields ([`Phone::may_run_on`], [`Phone::turn_us`]).
//! - Pacing by the `Pacer`: the window rule (2 ms ahead at most, re-anchored 250 ms behind, or the sound queue's length
//!   behind where there is one: a debt paid back with no sleep, while a sound plays only as far as its ring has room;
//!   speed over a second; full speed never sleeps) and a connected link's rule (1 ms slices, 4 ms ahead at most), on
//!   the worker's `performance.now()` ([`Host::wall_us`]). The key translator (`ngfxe_app_model::input`) ticks with
//!   machine time after every slice.
//! - Output: frames go to the display when the picture changed, at most at a display's rate ([`Host::frame`],
//!   [`FRAME_EVERY_US`]); sound to the audio worklet's port ([`Host::pcm`]), flushed on a pause and a restore; status
//!   four times a second or on a change; the lights' report while they change, at most every 20 ms (`lights`); the
//!   session's lines to the page and to `session.log`.
//! - Kept state: the die's changed 64 KiB blocks (found against a copy), the SIM card and the clock, given to the host as
//!   one ([`Host::persist`]) every 10 s of wall time, at a pause, at power-off and at close: what a power cut at that step
//!   would leave. A refusal, of it or of any other file, is said once (`keep`). While the phone's files are open, the same blocks go to their reader ([`Host::files`], `files`).
//!   Snapshots, screenshots and the logs go to the folder in order through the keeper ([`Host::job`]); a
//!   screenshot and a snapshot also download at once ([`Host::download`]).
//! - The timeline (`census`): a row every tenth of a second of wall time and the sound's gaps a listener hears, in the
//!   counters' report ([`CoreStats`]'s `rows` and `gaps`).
//! - Every window's phone keeps a rewind ring (`--rewind 100M:4`; fewer captures, further apart, where those of a
//!   phone of more than one node are large): a failure leaves its capture in the folder to start from.
//! - LLE mode (the default, [`crate::dsp`]) is announced when the session opens; its rewind captures and snapshots are
//!   marked (`rewind-lle-…`, `snap-lle-…`), and since it runs below real time while the DSP is busy, each sound is kept
//!   whole in machine time ([`takes`]) in the folder's `sounds/` and offered to the page.
//! - Live sources ([`Phone::live`]): an attached camera is asked for a frame whenever the phone's camera took the last
//!   one (the session's [`Event::Need`], the protocol's `need_frame`); a microphone's queued sound ([`Host::mic`]) goes
//!   to the session at the top of each slice. Live inputs are never kept beside an app's replay log (personal data):
//!   only a log-taking tool's test entry asks it ([`Launch::keep_live`]).
//! - On-demand camera and microphone ([`Phone::watch_uses`]): the phone's use of each, read after every slice and held
//!   in guest time (`uses`), is reported in the status (`camera_in_use`, `mic_in_use`) so the page asks the host for
//!   its device; meanwhile the camera sees the test card with the page's text (`card`, [`Live::Card`]), pushed as a
//!   live frame and always kept beside the replay log (it is no one's data), so the log replays.
//! - The internet through this computer (`--net internet=host`): the operator gateway's requests
//!   (`Event::InternetRequest`) go to the host ([`Host::internet`]: natively `ngfxe-host-fetch`, in the browser the
//!   relay `ngfxe-gateway`), and its answers ([`Host::internet_answers`]) go to the session at the top of each slice as
//!   `Command::InternetAnswer`, logged. A host without an internet answers at once with the reason. The machine runs on
//!   meanwhile, so a late answer arrives on guest time's terms, as a real network's would.
//! - The virtual PC (`docs/architecture/apps.md#content-install`): each host link's far end is a tool's endpoint and
//!   the cable lent to the PC's module (`ngfxe_hostlink::PcCable`), one at a time (in the browser its own wasm module;
//!   natively the desktop's core). Once a slice, between its events and its poll, the driver hands its host the guest
//!   time and each cable's news and takes back the PC's bytes, the links it wants (opening one is a logged command, so
//!   a replay opens it at the same step) and its step lines ([`Host::pc`], [`PcIn`], [`PcOut`]). While the PC has a
//!   cable, slices are a link pump's 1 ms, never paced.
//!
//! Portable: each core supplies the [`Host`] (`crate::web`'s in the worker, `crate::native`'s on the desktop's core
//! thread); a test supplies one natively.
//! Portable: each core's own services supply the [`Host`] (`crate::web`'s in the worker, `crate::native`'s on the
//! desktop's core thread); a test supplies one natively.

mod again;
mod card;
mod census;
mod clock;
pub use census::{KeyStats, RingCarry};
mod events;
mod files;
mod frame;
mod host;
mod internet;
mod keep;
mod lights;
mod live;
mod mailbox;
mod moment;
mod ota;
mod pc;
mod ports;
mod snapshots;
mod sounds;
mod start;
mod status;
pub mod takes;
mod talk;
mod telephone;
mod threads;
mod uses;
mod vibra;

pub use self::files::{FilesFeed, Flash, Memory};
pub(crate) use self::files::{differing, same};
pub use self::host::{FrameHeader, Given, Host, Job, Makings, MomentFile, Persist};
// the hosts that make a picture's record themselves
#[cfg(any(target_arch = "wasm32", feature = "native"))]
pub(crate) use self::host::supply_record;
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) use self::keep::GONE;
pub use self::keep::StorePlace;
#[cfg(target_arch = "wasm32")]
pub use self::keep::last_changes_not_kept;
pub use self::live::{Live, OwnScene, OwnSceneChoice, picture_unread};
pub use self::moment::MomentPlace;
pub use self::ota::KeptSuite;
pub use self::pc::{Far, PcIn, PcOut};
pub use self::ports::Ports;
pub use self::uses::{CAMERA_IDLE_US, CAMERA_PICTURES, CAMERA_WINDOW_US, MIC_IDLE_US, MIC_SETTLE_US, Uses};
pub use ngfxe_app_proto::protocol::AudioGap;

use self::frame::{FrameOut, Show};
use self::internet::NetDue;
use self::keep::Kept;
use self::live::LiveState;
use self::snapshots::SnapshotBook;
use self::start::{FastStart, Moment, Said, Tail, Turn};
use self::status::{ended_state, phone_status};
use self::takes::Takes;
use self::telephone::SwitchOn;
use self::threads::Beside;
use ngfxe_app_model::command::{Notice, PhoneCmd, PhoneState};
use ngfxe_app_model::input::{Input, KeyEdge, KeyKind};
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::{BuzzerChoice, PhoneOptions};
use ngfxe_app_model::pen::{Pace, Pen, Touch};
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::library::PhoneLeft;
use ngfxe_app_proto::protocol::CoreStats;
/// What a phone posts its page ([`Host::post`]): the typed protocol's event, named here for a host outside the core.
pub use ngfxe_app_proto::protocol::Event as PageEvent;
use ngfxe_app_proto::status::{CallView, InternetView, PhoneStatus};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{DisplayId, KeyId, PlugAction, PlugAt};
use ngfxe_emu_proto::options::{DspChoice, Rewind, SessionOptions};
use ngfxe_emu_proto::payload::{Mailbox, OpenStage};
use ngfxe_emu_proto::position::Notice as PositionNotice;
use ngfxe_emu_session::surface::{BuzzerTone, PositionRequest};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs, TakenBy, snapshot};
use ngfxe_host::pace::{PaceRule, Pacer};
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::links::PUMP;
use ngfxe_hostlink::{Links, Opens, SliceAsk};

use crate::dsp;

/// A slice of guest time, microseconds: a command waits at most this long for its step. As long for a phone behind real
/// time: a picture, a key and a block made on a second worker are handed over between slices, so longer slices show a
/// late phone's pictures seldom and take its keys late.
pub const SLICE_US: u64 = 4_000;
/// A slice at full speed, steps (at most 1 M: V8 tiers a function up only between calls).
pub const SLICE_MAX: u64 = 1_000_000;
/// Full-speed slice, steps, while storage work waits on the loop ([`Host::storage_waits`]): a tenth of [`SLICE_MAX`],
/// so each storage answer waits a tenth as long (`[C]` Chrome 153: *Export phone instance* 3.9-6.3 s down to 0.6-1.0
/// s).
pub const SLICE_IO: u64 = 100_000;
/// Full-speed slice, steps, while the translator's blocks are made on a second worker ([`Host::makings`]): 4 ms of
/// guest time, a paced slice's ([`SLICE_US`]). The maker's answers arrive between slices, so a block waits for the end
/// of the slice it was asked in (measured: whole slices cost a held FR call's first 1.5 guest seconds in WebKit 14–19 %
/// of the instructions run translated).
pub const SLICE_MAKER: u64 = 104_000;
/// Full-speed slice, steps, while makings wait on the loop ([`Makings::Waiting`]): a millisecond of guest time (`[C]`:
/// 9 % fewer instructions translated at 100,000-step slices, 4 % at 26,000, against blocks made in the core's worker).
pub const SLICE_MAKING: u64 = 26_000;
/// A paced slice while makings wait on the loop, microseconds of guest time ([`SLICE_MAKING`]'s).
pub const SLICE_MAKING_US: u64 = 1_000;

/// The die's blocks found dirty against the copy, bytes.
pub(crate) const BLOCK: usize = 64 * 1024;
/// The rewind ring every window's phone runs with when its options name none (`--rewind 100M:4`). A phone of one
/// node has it in every state; one of more nodes has fewer captures, further apart, where they are large
/// ([`Session::fit_rewind`]).
const REWIND: Rewind = Rewind {
    every: 100_000_000,
    slots: 4,
};
/// PCM goes to the worklet in chunks of at least this many samples (8 ms at 16 kHz, as measured `[C]`).
const PCM_CHUNK: usize = 128;
/// The status goes to the page at least this often while running, microseconds.
const STATUS_EVERY_US: u64 = 250_000;
/// A turn of the host's loop runs slices back to back for this many times what a yield costs ([`Phone::turn_us`]).
pub const TURN_PER_YIELD: u64 = 10;
/// The shortest turn, wall microseconds: a yield as cheap as Chrome's still comes no more than every 8 ms.
pub const TURN_MIN_US: u64 = 8_000;
/// The longest turn, wall microseconds: a key waits no more than this beyond its slice, and the canvas shows at least
/// ~30 pictures a second while the phone keeps them coming.
pub const TURN_MAX_US: u64 = 32_000;
/// How often at most a frame goes to the host while the phone runs, wall microseconds: about a display's rate, since
/// drawing more often than a screen shows is wasted (`[C]`: the games at real time made 86–153 changed pictures a
/// second). A held frame goes at the first slice's end after it, before a sleep, at a pause and at the run's end: the
/// newest picture is always the one shown, at most this late.
pub const FRAME_EVERY_US: u64 = 15_000;
/// The counters go to the page this often, microseconds.
const STATS_EVERY_US: u64 = 1_000_000;

/// What followed a step ([`Phone::step`]'s report of the time between two).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Between {
    /// A yield to the worker's loop.
    Yield,
    /// A sleep.
    Sleep,
    /// The next slice at once, in the same turn ([`Phone::run_on`]).
    On,
}

/// What the worker does after a step.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Run again as soon as the page's messages were taken (a `MessageChannel` round trip).
    Yield,
    /// Run again after this many microseconds (`setTimeout`).
    Sleep(u64),
    /// Nothing until a command (paused, ended, closed).
    Wait,
}

/// What a phone starts with (the glue reads the files; the driver only runs).
pub struct Launch {
    /// The session's options.
    pub options: SessionOptions,
    /// Its inputs (the image's bytes and the rest, read from storage).
    pub inputs: SessionInputs,
    /// The phone as the window draws it.
    pub face: Face,
    /// The key map.
    pub map: KeyMap,
    /// The folder (its snapshots, screenshots, log, replays).
    pub dir: String,
    /// The kept die's and backup domain's paths, when the state is kept.
    pub keep: Option<(String, String)>,
    /// The folder's die is the one the phone starts from, or the host writes it whole as the phone opens. Else the first
    /// write of the kept state is of the whole die.
    pub as_kept: bool,
    /// A replay log's path for this session, when one is kept.
    pub replay: Option<String>,
    /// The snapshots the folder holds, oldest first (Load the last snapshot).
    pub snapshots: Vec<String>,
    /// Sound through the PC's speakers.
    pub sound: bool,
    /// The live camera frames and microphone sound the machine takes in are kept beside the replay log: personal data,
    /// never an app session's; only a log-taking tool's test entry asks it (the web core's `hello`'s
    /// `keep_live_inputs`, a trial's).
    pub keep_live: bool,
    /// Where LLE mode's DSP translator profile is kept, with the entries each place holds now (`ngfxe_app_shell::dsp`'s
    /// warm start): the phone folder's [`XLAT_PROFILE`](ngfxe_app_shell::dsp::XLAT_PROFILE) and its DSP program's under
    /// the host's root. Written again where the translator's entries differ: soon after a start, then once a minute, and
    /// at a pause and the end.
    /// The session's warm start (these and its factory's, back to back) is its inputs' `dsp_xlat_profile`. Empty: kept
    /// nowhere.
    pub xlat_profiles: Vec<(String, u32)>,
    /// Where the translators' store is kept for this phone (`ngfxe_app_shell::xlat_store`): written as the session goes
    /// quiet, at the kept state's writes and at the end, where it grew. The store the session takes, if any, is its
    /// inputs' `xlat_store`, and its inputs' `xlat_record` keeps records from its start. `None`: kept nowhere (stores
    /// not written for now, `xlat_store::WRITTEN`; no build identity; or the host keeps none).
    pub xlat_store: Option<Box<StorePlace>>,
    /// Where the moment the phone would be left in is kept as it runs (`ngfxe_app_shell::resume`), on a host whose system
    /// ends programs without asking; only with [`Launch::keep`], and only for a phone whose one medium is its flash.
    /// `None`: kept nowhere.
    pub moment: Option<Box<MomentPlace>>,
    /// The plugs the phone was left with (`ngfxe_app_shell::launch::Plan::plugs`): given to the session at its first
    /// step as logged plug commands, unless it restores a snapshot, which holds its own.
    pub plugs: Vec<(PlugAt, PlugAction)>,
    /// The settings of its world it was left with (`ngfxe_app_shell::launch::Plan::sensors`), by id: given like the
    /// plugs.
    pub sensors: Vec<(u16, i32)>,
    /// How the phone was, where it is started again with nobody touching it: its lid stays as it was, and its telephone
    /// stays off where it was off. `None`: a start from switched off, in the first position of the board's list, its
    /// telephone switched on (`telephone`). Given like the plugs.
    pub left: Option<PhoneLeft>,
    /// LLE mode's whole sounds in the folder, by path, oldest first: the host deleted the oldest beyond
    /// [`Launch::sounds_kept`] as the phone opened (`takes::let_go`).
    pub takes: Vec<String>,
    /// How many of them the phone keeps (its options' `sounds_kept`, within its range; 0: none, none taken: *Keep
    /// captured sounds* off).
    pub sounds_kept: usize,
    /// How the phone's buzzer sounds (its options' `buzzer`): given to the session before its first slice, whatever it
    /// starts from, since no snapshot holds it.
    pub buzzer: BuzzerChoice,
    /// The Java apps offered over the air the folder keeps (`ngfxe_app_model::folder::OTA_DIR`), in name order: offered
    /// again to the operator's server before the first slice, whether or not the phone restores a snapshot, since the
    /// server's suites are in none.
    pub ota: Vec<KeptSuite>,
    /// The phone's mailbox as the folder keeps it (`ngfxe_app_model::folder::MAILBOX_DIR`): put back at the operator's
    /// mail service before the first slice, unless the phone restores a snapshot, which has its own.
    pub mailbox: Option<Mailbox>,
    /// The start runs as fast as the computer can while the phone is silent (`start`): a person's setting for every
    /// phone; with it, the seconds its clock is still ahead by from the fast start before (`ngfxe_host::rtc::ahead`). A
    /// phone that restores a snapshot does not start.
    pub fast_start: Option<u64>,
    /// The PC tools' links it starts with.
    pub ports: Ports,
}

/// The `--keys` default hold is 3 M steps; a plug is one press, toggling the accessory its key carries at its connector
/// (the face's connectors).
fn edge_command(face: &Face, e: KeyEdge) -> Option<Command> {
    if e.key >= face.names.len() {
        return None;
    }
    if face.kinds.get(e.key) == Some(&KeyKind::Plug) {
        return face.plug_of(e.key).map(|what| Command::Plug {
            what,
            action: PlugAction::Toggle,
        });
    }
    Some(Command::Key {
        key: Face::key_id(e.key),
        down: e.down,
    })
}

/// The session's tone of a buzzer for the person's choice.
const fn tone_of(choice: BuzzerChoice) -> BuzzerTone {
    match choice {
        BuzzerChoice::Softer => BuzzerTone::Soft,
        BuzzerChoice::Brighter => BuzzerTone::Bright,
    }
}

/// A running phone, its host links' far ends a tool's endpoint `E` and the PC's side.
pub struct Phone<E: Opens> {
    s: Box<Session>,
    face: Face,
    dir: String,
    input: Input,
    /// The finger on a touch screen.
    pen: Pen,
    pacer: Pacer,
    links: Links<Far<E>>,
    /// The PC tools' links: what the person asked for, and the ones still opening.
    ports: ports::ToolPorts<E>,
    /// The firmware has reset the phone by itself: it starts again from its kept memory.
    reset: bool,
    /// The guest tick at which a PC last told the phone something, over the cable or infrared.
    told_at: Option<u64>,
    /// When a key of the phone, or its pen, last went down since it started, in its own time (microseconds). A reset in
    /// its first moments may be what the person asked for (a service code that restarts it), not a start that failed;
    /// and a photo the press was for may still be to write ([`Phone::settle_begin`]): one while it is doesn't count.
    pressed: Option<u64>,
    /// The pictures its camera takes.
    pictures: uses::Pictures,
    /// The PC module has work, or was just given some: the next slice exchanges with it ([`Host::pc`]).
    pc_awake: bool,
    /// The links the PC module is there for the phone on, as it last said: one not open yet is opened once the phone can
    /// be met on it ([`Session::link_live`]).
    pc_there: [bool; ngfxe_app_model::content::cable::LINKS],
    /// At how many slices' ends in a row the phone could be met on each.
    pc_live: [u8; ngfxe_app_model::content::cable::LINKS],
    /// The links the PC was last told are on ([`Seen::live`](ngfxe_app_model::content::cable::Seen::live)).
    pc_seen: [bool; ngfxe_app_model::content::cable::LINKS],
    /// When each link last went off in the phone, guest nanoseconds.
    pc_off_at: [u64; ngfxe_app_model::content::cable::LINKS],
    /// What the PC could not take yet, because it is still being made ([`PcOut::late`]): the phone stands still, and it
    /// is given the same again.
    pc_late: Option<Box<PcIn>>,
    /// What the PC module said last of the phone's Sync service: whether the next exchange brings it a copy, and whether it
    /// has one.
    pc_sync: ngfxe_app_model::content::cable::SyncTurn,
    /// What came out of its connector for the USB cable.
    made_room: Option<pc::MadeRoom>,
    /// The USB cable is out for a moment, so that the phone notices it: when it goes in again, guest nanoseconds.
    cable_back: Option<u64>,
    /// The PC module asked for the phone's contacts from its memory: the next exchange hands them over.
    pc_memory: bool,
    /// The pictures the phone uploads, for the PC module's next exchange.
    uploads: Vec<ngfxe_app_model::content::cable::Upload>,
    /// The PC module was last told that one is coming.
    uploading: bool,
    fast: bool,
    /// The fast start, while it goes on.
    start: FastStart,
    /// What the output holds of the start's sounds while it runs fast.
    tail: Tail,
    paused: bool,
    /// Guest time stops when it reaches this, µs (`PhoneCmd::RunFor`: a test driver's key held for the machine's time).
    pause_at: Option<u64>,
    ended: bool,
    closed: bool,
    sound: bool,
    shot_scale: u32,
    rewind_written: ngfxe_host::outputs::RewindFiles,
    events: Vec<Event>,
    pcm: Vec<i16>,
    /// The slice's half difference of a phone in stereo ([`Session::drain_sound`]); empty of a mono one.
    side: Vec<i16>,
    /// Sound not sent yet, its half difference, and the index of its first sample in the session's stream.
    pcm_out: Vec<i16>,
    side_out: Vec<i16>,
    pcm_first: u64,
    /// What the sink was last told of the motor (`vibra`'s module docs).
    vibra_said: vibra::VibraSaid,
    /// The sink last told of a call ([`talk`]).
    talk_said: talk::TalkSaid,
    /// The kept state: where it is kept, the die as last written and when, the translator's profile's places.
    kept: Kept,
    /// The frames handed on: the last made, whether it is held, the picture last shown.
    frames: Vec<FrameOut>,
    /// The status as last made (boxed like the counters).
    last_status: Box<PhoneStatus>,
    last_status_at: u64,
    /// Log lines the page has not been given yet ([`Phone::say_lines`]).
    lines_due: Vec<String>,
    /// Whether the phone has drawn a picture since it was switched on.
    drawn: status::Drawn,
    /// The position its start brings it into, until the first step has.
    begins: Option<u32>,
    /// The start of its telephone, or what a person asked for of it, while that goes on (boxed: it is seldom there).
    switch_on: Option<Box<SwitchOn>>,
    /// The calls the network gave up, as last looked at (`status::call_lost`).
    calls_lost: u32,
    /// The last position request, as last looked at (`status::position_said`).
    position: PositionRequest,
    /// The lights' envelope over the window since the last report (`lights`).
    lights: lights::Envelope,
    last_stats_at: u64,
    /// The wall time the last slice ended at (its frame and sound handed on), since the last [`Phone::anchor`]: where
    /// the interval [`DriverStats::gap_max_us`](ngfxe_app_proto::protocol::DriverStats::gap_max_us) measures starts.
    last_slice_end: Option<u64>,
    /// The wall time the last step ended at and what followed it, since the last [`Phone::anchor`]: where the time
    /// between two steps the report's parts measure starts ([`SliceParts`](ngfxe_app_proto::protocol::SliceParts)).
    step_end: Option<(u64, Between)>,
    /// When the phone ran last, by the computer's clock, and whether it is owed the time ([`Phone::look_clock`]).
    awake: clock::Awake,
    /// What a yield has cost lately, wall microseconds ([`Phone::turn_us`]).
    yield_cost_us: u64,
    /// The folder's snapshots and the names used in it.
    book: SnapshotBook,
    /// The counters (boxed: the desktop core thread's body holds the phone in its own frame, within `clippy.toml`'s
    /// stack bound only with them out of line).
    pub stats: Box<CoreStats>,
    state: PhoneState,
    /// The live camera and microphone, where their inputs are kept, the camera's card and its own scene, the
    /// previews.
    live: LiveState,
    /// The phone's use of its camera and microphone, watched ([`Phone::watch_uses`]), and what the status said last.
    uses: Option<Uses>,
    /// The loudest sample the phone read from its microphone since the last status that went out.
    mic_peak: u16,
    /// The DSP the session runs (the page's choice).
    dsp: DspChoice,
    /// LLE mode's sounds kept whole: `None` for the stand-in, which keeps up with real time; those in the folder.
    takes: Option<Takes>,
    folder_takes: takes::Folder,
    /// The internet and the relay through the host: what the host has fetched, the answers due at the next slice's top,
    /// and whether a missing built-in sound was reported.
    net: NetDue,
    /// The timeline a tenth of a second at a time, and the sound's gaps (boxed like the counters).
    tl: Box<census::Timeline>,
    /// Whether the firmware trace transport's message-port lines ([`TRACE_PORTS`]) are logged and handed on: on unless
    /// the host says ([`Phone::trace_ports_logged`]).
    trace_ports: bool,
    /// The suites offered over the air and not answered yet (`ota`).
    offers: ota::Offers,
    /// What the folder keeps of the phone's mailbox; `None`: the phone keeps no state (`mailbox`).
    mailbox: Option<ngfxe_app_model::mailbox::Folder>,
    /// The die's other media as last kept (the 6230's NAND).
    beside: crate::kept::Beside,
    /// The phone's parts that can have a thread of their own ([`threads`]).
    threads: Beside,
    /// The moment the phone would be left in, where it is kept (`moment`).
    moment: Option<Box<moment::Moment>>,
    /// The reader of the phone's files, while they are open (`files`).
    files: Option<files::Watch>,
    /// The page waits until the phone has written what it is writing ([`Phone::finish_writing`]).
    finishing: Option<keep::Finishing>,
    /// Why the host has no sound output now, empty while it has one ([`Phone::sound_unheard`]).
    no_sound: String,
    /// Why this system refused the code translator, when it did: the log's line as the phone opens, the status's row.
    xlat_refused: Option<String>,
}

/// A phone this young is still starting, microseconds of its own time.
const STARTING_US: u64 = 30_000_000;

/// The firmware trace transport's message ports whose traffic a host may leave out of the log: `0xED`/`0xEE`, some 200
/// lines a second of a running phone (96 % of a session log's lines).
pub const TRACE_PORTS: [u8; 2] = [0xED, 0xEE];

/// The translator of the PC's keys for this phone, made off the stack frame that builds the rest of it.
fn input_of(face: &Face, map: KeyMap) -> Input {
    Input::new(&face.name_refs(), &face.kinds, map)
        .typed_on(face.typing.as_deref().cloned())
        .that_does(face.strokes.clone())
        .one_at_a_time(face.one_at_a_time)
}

/// Give the phone the session on the heap, keeping the temporary session and its error
/// formatting off the stack frame that builds the rest of the phone.
fn open_session(options: SessionOptions, inputs: SessionInputs) -> Result<Box<Session>, NotOpened> {
    Session::open_app(options, inputs).map(Box::new).map_err(|e| {
        let mut lines: Vec<String> = e.printed.iter().map(|l| l.text.clone()).collect();
        lines.extend(e.lines.iter().map(|l| format!("ngfxe: {l}")));
        NotOpened {
            lines,
            camera: e.stage == OpenStage::Camera,
            taken_by: e.taken_by,
            ..NotOpened::default()
        }
    })
}

/// Gives the session the plugs and world settings its phone was left with, at its first step.
fn as_left(s: &mut Session, plugs: Vec<(PlugAt, PlugAction)>, sensors: Vec<(u16, i32)>) {
    for (what, action) in plugs {
        s.command(Command::Plug { what, action });
    }
    for (id, value) in sensors {
        s.command(Command::Sensor {
            id: ngfxe_emu_proto::common::SensorId(id),
            value,
        });
    }
}

/// Brings the phone into the position its start begins in, at its first step: the one it was in, else the first of the
/// board's list. The position where it has to be brought there; `None` where the machine is made in it, as a phone of
/// one shape always is.
fn begin_in(s: &mut Session, left: Option<PhoneLeft>) -> Option<u32> {
    let at = left.and_then(|l| l.pose).unwrap_or(0);
    let place = usize::try_from(at).ok()?;
    let pose = s.poses().get(place).filter(|_| s.pose().is_some_and(|p| p != place))?;
    s.command(Command::Pose(ngfxe_emu_proto::common::PoseId(pose.id.to_owned())));
    Some(at)
}

/// The press that switches the telephone on, where the board's phone starts with it off; none where it was off before.
fn switch_on(s: &Session, left: Option<PhoneLeft>) -> Option<Box<SwitchOn>> {
    if left.is_some_and(|l| l.telephone == Some(false)) {
        return None;
    }
    let (key, t) = s.telephone_start()?;
    Some(Box::new(SwitchOn::new(key.0, (t.after_ms, t.hold_ms), t.ready_ms)))
}

/// Why a phone did not open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotOpened {
    /// The lines the session printed, then its refusal's.
    pub lines: Vec<String>,
    /// It is the camera's picture that was refused.
    pub camera: bool,
    /// The snapshot it was to go on from is another version of ngfxe's or the other DSP's, and that is why: which.
    pub taken_by: Option<TakenBy>,
    /// The snapshot was to load into the running phone, and by its identities it isn't of this run of it: whose, or what
    /// was otherwise.
    pub apart: Option<ngfxe_emu_session::Apart>,
    /// The head of the snapshot that was to load into the running phone, for what a start from it would say
    /// (`Phone::start_refused_by`).
    pub head: Vec<u8>,
}

impl NotOpened {
    /// Whether what is said of it depends on whose the snapshot is.
    pub(crate) fn asks_whose(&self) -> bool {
        use ngfxe_emu_session::Apart;
        self.apart == Some(Apart::Phone) || self.taken_by.is_none() && self.apart.is_some()
    }
}

impl From<Vec<String>> for NotOpened {
    fn from(lines: Vec<String>) -> NotOpened {
        NotOpened {
            lines,
            ..NotOpened::default()
        }
    }
}

impl<E: Opens> Phone<E> {
    /// Opens the session and starts the phone, posting its first frame and status, then opens the PC tools' links it was
    /// launched with (`ports`), which never holds the phone up.
    ///
    /// # Errors
    /// The session's refusal: the lines it printed, then its refusal's (the window shows them).
    pub fn open<H: Host>(launch: Launch, h: &mut H) -> Result<Phone<E>, NotOpened> {
        // on the heap while the phone opens, whose own frame is a large one
        Self::open_boxed(Box::new(launch), h)
    }

    /// [`Phone::open`] of a launch already on the heap.
    ///
    /// # Errors
    /// [`Phone::open`]'s.
    pub(crate) fn open_boxed<H: Host>(mut launch: Box<Launch>, h: &mut H) -> Result<Phone<E>, NotOpened> {
        // what the phone before asked of the internet is not answered to this one
        h.network_flush();
        // the session's own two stay where they are until it takes them: large, they would be on the stack twice
        let Launch {
            options: _,
            inputs: _,
            face,
            map,
            dir,
            keep,
            as_kept,
            replay,
            snapshots,
            sound,
            keep_live,
            xlat_profiles,
            xlat_store,
            moment,
            plugs,
            sensors,
            left,
            takes: folder_takes,
            sounds_kept,
            buzzer,
            ota: kept,
            mailbox: kept_box,
            fast_start,
            ports: wanted,
        } = *launch;
        // every window's phone keeps a rewind ring unless its options name one, so a failure leaves a capture to start
        // from; LLE mode's captures are marked with their mode
        let options = &mut launch.options;
        let dsp_choice = options.machine.dsp.clone();
        let own_ring = options.snapshots.rewind.is_some();
        if !own_ring {
            options.snapshots.rewind = Some(REWIND);
            options.snapshots.rewind_out =
                ngfxe_emu_proto::common::HostPath(format!("{dir}/snapshots/rewind{}.snap", dsp::mark(&dsp_choice)));
        }
        options.run.interactive = true;
        // a phone whose software stops itself starts again by its own reset, as a real one does
        options.run.restarts = true;
        // the built-in sounds: given by the host that can
        launch.inputs.sounds = h.sounds_given();
        let lying = crate::kept::Lying::of(&launch.inputs);
        let restoring = options.snapshots.restore.is_some();
        let long_start_s = face.abilities.long_start_s;
        let quiet = options.outputs.quiet;
        let core = launch.inputs.core.clone();
        let mut s = open_session(launch.options, launch.inputs)?;
        let threads = Beside::new(&mut s, core.as_ref(), h);
        if !own_ring {
            s.fit_rewind(Session::APP_REWIND_BYTES);
        }
        // the host's own setting, in no snapshot: a phone without a buzzer leaves it
        s.set_buzzer_tone(tone_of(buzzer));
        // the plugs and world settings the phone was left with, given at its first step; a restored snapshot holds its
        // own
        let (mut begins, mut switches) = (None, None);
        if !restoring {
            as_left(&mut s, plugs, sensors);
            begins = begin_in(&mut s, left);
            switches = switch_on(&s, left);
        }
        // the suites the folder keeps, offered again where the network has an internet for the phone
        let kept_names: Vec<String> = kept.iter().map(|k| k.name.clone()).collect();
        let mut offers = ota::Offers::default();
        let internet = s.options().net.cell.mms_on();
        let offered = offers.again(&mut s, kept, internet);
        // the mailbox it keeps, where a phone keeps its state
        let mailbox = keep.is_some().then(|| mailbox::back(&mut s, kept_box, restoring));
        let hz = s.machine_hz();
        let keeps = keep.is_some();
        // the records a store taken holds: the store is written again once the session holds more
        let records = s.xlat_records();
        // no link yet: each joins the session once it listens, a tool's or the PC's own
        let links = Links::with([None, None], wanted.log, quiet, hz);
        let pen = Pen::new(s.pen_pace().map(|p| Pace {
            place_ms: p.place_ms,
            step: p.step,
            stand_ms: p.stand_ms,
            lifted_ms: p.lifted_ms,
        }));
        let mut p = Phone {
            input: input_of(&face, map),
            pen,
            face,
            dir,
            pacer: Pacer::new(PaceRule::WINDOW, 1_000_000),
            links,
            ports: ports::ToolPorts::new(&wanted),
            reset: false,
            told_at: None,
            pressed: None,
            pictures: uses::Pictures::default(),
            pc_awake: false,
            pc_there: Default::default(),
            pc_live: Default::default(),
            pc_seen: Default::default(),
            pc_off_at: Default::default(),
            pc_late: None,
            pc_sync: Default::default(),
            made_room: None,
            cable_back: None,
            pc_memory: false,
            uploads: Vec::new(),
            uploading: false,
            fast: false,
            start: FastStart::new(
                fast_start.filter(|_| !restoring),
                long_start_s,
                Moment {
                    guest: s.status().guest_us,
                    wall: h.wall_us(),
                },
            ),
            tail: Tail::default(),
            paused: false,
            pause_at: None,
            ended: false,
            closed: false,
            sound,
            shot_scale: 1,
            rewind_written: ngfxe_host::outputs::RewindFiles::default(),
            events: Vec::new(),
            pcm: Vec::with_capacity(4_096),
            side: Vec::new(),
            pcm_out: Vec::with_capacity(4_096),
            side_out: Vec::new(),
            pcm_first: 0,
            vibra_said: vibra::VibraSaid::default(),
            talk_said: talk::TalkSaid::default(),
            kept: Kept::new(
                keep,
                (xlat_profiles, xlat_store, records),
                (h.wall_us(), h.unix()),
                as_kept,
            ),
            frames: Vec::new(),
            last_status: Box::default(),
            last_status_at: 0,
            lines_due: Vec::new(),
            drawn: status::Drawn::default(),
            begins,
            switch_on: switches,
            calls_lost: 0,
            position: PositionRequest::None,
            lights: lights::Envelope::new(&s.lights(), s.steps()),
            last_stats_at: 0,
            last_slice_end: None,
            step_end: None,
            awake: clock::Awake::new(restoring),
            yield_cost_us: 0,
            book: SnapshotBook::new(snapshots, own_ring),
            stats: Box::default(),
            state: PhoneState::Running,
            live: LiveState::new(replay.as_deref(), keep_live),
            uses: None,
            mic_peak: 0,
            // LLE mode runs below real time while the DSP is busy, so each sound is also kept whole in machine time;
            // the stand-in keeps up
            // LLE mode's whole sounds, where the phone keeps any
            takes: (dsp::lle(&dsp_choice) && sounds_kept > 0).then(Takes::new),
            folder_takes: takes::Folder::new(folder_takes, sounds_kept),
            dsp: dsp_choice,
            net: NetDue::new(
                (s.options().net.cell.internet == ngfxe_emu_proto::options::Internet::Host).then(|| InternetView {
                    through: h.internet_through().to_owned(),
                    as_served: s.options().net.cell.content == ngfxe_emu_proto::options::Content::Served,
                    ..InternetView::default()
                }),
            ),
            tl: Box::default(),
            trace_ports: true,
            offers,
            mailbox,
            beside: crate::kept::Beside::new(&s, as_kept, lying),
            threads,
            moment: moment::kept(moment, keeps, &s, h),
            files: None,
            finishing: None,
            no_sound: String::new(),
            xlat_refused: crate::xlat::xlat_refused(&s),
            s,
        };
        p.s.keep_live_inputs(p.live.media_kept());
        p.s.hand_over_pictures(true);
        if restoring {
            p.net.links_gone(&p.s);
            p.pen.forget(p.face.touch_screen());
        }
        if let Some(path) = replay {
            p.open_log(path, h);
        }
        p.kept.copy_die(&p.s);
        p.beside.opened(&p.s);
        p.start_input_clock();
        p.anchor(h);
        p.drain(h);
        p.say_dsp(h);
        p.say_refused(h);
        p.say_kept(h, &kept_names, &offered);
        p.moment_said(h);
        p.publish_frame(h, Show::Always);
        p.set_state(h, PhoneState::Running);
        p.publish_status(h, true);
        if wanted.listen.iter().any(|l| !l.is_empty()) {
            p.set_links(wanted.listen, wanted.log, h);
        }
        Ok(p)
    }

    /// Opens the session's replay log at `path`.
    fn open_log<H: Host>(&self, path: String, h: &mut H) {
        if let Ok(header) = ngfxe_emu_proto::encode_replay_header(&self.s.replay_header()) {
            h.job(Job::ReplayOpen { path, header });
        }
    }

    /// Logs the phone's DSP when the session opens, where it is not the stand-in, with where its sounds are kept; no
    /// notice (the bar's DSP meter shows the mode).
    fn say_dsp<H: Host>(&mut self, h: &mut H) {
        // the web runs the stand-in or LLE mode (`crate::dsp`): only LLE mode is said
        if !dsp::lle(&self.dsp) {
            return;
        }
        let Some(words) = dsp::running(&self.dsp) else { return };
        let mut line = format!("DSP       step {} --dsp {}: {words}", self.s.steps(), self.dsp.name());
        if self.takes.is_some() {
            line.push_str(&format!(
                "; each sound kept whole, in machine time, in {}/{}",
                self.dir,
                takes::DIR
            ));
        }
        self.log(h, vec![line]);
    }

    /// Logs how many threads the phone runs on, where that is new; its run `ends`.
    fn say_threads<H: Host>(&mut self, h: &mut H, ends: bool) {
        let line = self.threads.line(&self.s, h, ends);
        self.log(h, line.into_iter().collect());
    }

    /// Logs why this system refused the code translator, when it did.
    fn say_refused<H: Host>(&mut self, h: &mut H) {
        if let Some(why) = &self.xlat_refused {
            let line = format!("xlat      off, the phone's code is interpreted: {why}");
            self.log(h, vec![line]);
        }
    }

    /// The DSP the session runs.
    #[must_use]
    pub fn dsp(&self) -> &DspChoice {
        &self.dsp
    }

    /// A gap the host's sound output heard (the census), for the next reports.
    pub fn audio_gap(&mut self, g: AudioGap) {
        self.tl.gap(g);
    }

    /// Why the host's sound output is none (empty: it is there): the status's `no_sound`, and a line of the phone's log
    /// when it goes and when it is back.
    pub fn sound_unheard<H: Host>(&mut self, h: &mut H, why: &str) {
        if self.no_sound == why {
            return;
        }
        let line = if why.is_empty() {
            "SOUND     the computer's sound output is back".to_owned()
        } else {
            format!("SOUND     no sound output on this computer: {why}")
        };
        why.clone_into(&mut self.no_sound);
        self.log(h, vec![line]);
        self.publish_status(h, true);
    }

    /// The session (tests, the probe of a running phone).
    #[must_use]
    pub fn session(&self) -> &Session {
        &self.s
    }

    /// The face.
    #[must_use]
    pub fn face(&self) -> &Face {
        &self.face
    }

    /// The folder.
    #[must_use]
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// The sound's queue the page or the launcher chose, milliseconds: the model ring's, beside the host output's own,
    /// and the window pacer's debt ([`Pacer::set_debt`]): a lag up to the queue's length is paid back, as the queue
    /// holds what the person chose to wait (off: given up as ever, 250 ms behind); while a sound plays, only as far as
    /// the ring has room for it.
    pub fn audio_queue(&mut self, ms: u32) {
        self.tl.queue(ms);
        self.pacer.set_debt(self.tl.debt_us());
    }

    /// The keys this phone has seen and what the sound did after them (the driver's model of the ring: [`KeyStats`]).
    #[must_use]
    pub fn key_stats(&self) -> KeyStats {
        self.tl.key_stats()
    }

    /// A key the machine took from its options' script at the key's own step (a measuring tool's keys, which never come
    /// through [`Phone::command`]), told to the sound as a person's key is: the host's output and the model ring cut a
    /// held cushion back there, and the model counts it.
    pub fn scripted_key<H: Host>(&mut self, h: &mut H) {
        h.audio_key();
        self.tl.key(h.wall_us());
    }

    /// Adaptive or not (`sound_ring::ADAPTIVE_ARMED_MS`): the model ring's, beside the host output's own; the pacer's
    /// debt follows the ring, the queue's length while it is armed, none while calm.
    pub fn audio_adaptive(&mut self, on: bool) {
        self.tl.adaptive(on);
        self.pacer.set_debt(self.tl.debt_us());
    }

    /// What a key leaves queued of a held cushion, milliseconds (`sound_ring::KEY_FLOOR_MS` unless a run sets more):
    /// the model ring's, beside the host output's own.
    pub fn audio_floor(&mut self, ms: u32) {
        self.tl.floor(ms);
    }

    /// How far behind the picture the sound is heard now, while one plays (the driver's model of the host's ring: its
    /// fill, the queue's length after a queued sound's start until a key or a run dry); `None` in a silence.
    pub fn sound_lag_us<H: Host>(&self, h: &H) -> Option<u64> {
        self.tl.sound_lag_us(h.wall_us())
    }

    /// The host puts another output in place of the present one now: what the new one goes on from, the ring as it
    /// stands, its `queued` samples the last of those posted ([`Host::pcm`]). `None` where it starts afresh, the sound
    /// queued as after a silence: the machine hasn't kept up (the cushion is needed whole), or no sound is posted.
    /// `held`: the fill the present one said last ([`AudioStats::fill`](ngfxe_app_proto::protocol::AudioStats); 0 where it
    /// never did), so that no cushion is handed over that it didn't hold.
    pub fn sound_carry<H: Host>(&mut self, h: &H, held: u32) -> Option<RingCarry> {
        if !self.sound || self.unpaced() {
            return None;
        }
        self.tl.held(h.wall_us(), held);
        let mut c = self.tl.carry(h.wall_us())?;
        // a chunk's rest is posted later, after them
        c.queued = c.queued.saturating_sub(self.pcm_out.len());
        Some(c)
    }

    /// Whether the firmware trace transport's message-port traffic ([`TRACE_PORTS`]) goes into the log and to the page:
    /// the browser leaves it out unless its page asks (`?trace-ports=on`); the desktop keeps it. The transport's other
    /// lines stay; the machine is untouched.
    pub fn trace_ports_logged(&mut self, on: bool) {
        self.trace_ports = on;
    }

    /// Where the session stands.
    #[must_use]
    pub fn state(&self) -> &PhoneState {
        &self.state
    }

    /// The camera's sensor size, pixels across and down, when the phone has one (a host camera is opened to cover it):
    /// the phone's first camera's raster, which the live sources feed.
    #[must_use]
    pub fn camera_sensor(&self) -> Option<(u16, u16)> {
        self.s.cameras().first().map(|c| (c.width, c.height))
    }

    /// Posts the picture and the status as they are, changed or not (a display attached while the phone runs).
    pub fn refresh<H: Host>(&mut self, h: &mut H) {
        self.publish_frame(h, Show::Always);
        self.publish_status(h, true);
    }

    fn set_state<H: Host>(&mut self, h: &mut H, st: PhoneState) {
        self.moment_at(h, &st);
        self.state = st.clone();
        // a failure's view shows the lines that came before it
        self.say_lines(h);
        h.post(PageEvent::State { state: st });
    }

    fn notice<H: Host>(h: &mut H, n: Notice) {
        h.post(PageEvent::Notice(n));
    }

    /// The settings form the running build's firmware takes: its descriptor's measured fact
    /// (`ContentCaps::settings_ota` of the build the session resolved, via `Session::settings_ota`); an unlisted or
    /// unmeasured build is unmeasured (the network sends its own form).
    fn settings_form(&self) -> ngfxe_app_model::settings::SettingsForm {
        use ngfxe_app_model::settings::SettingsForm;
        use ngfxe_emu_session::SettingsOta;
        match self.s.settings_ota() {
            Some(SettingsOta::OtaSettings) => SettingsForm::Ota,
            Some(
                SettingsOta::ClientProvisioning
                | SettingsOta::ClientProvisioningByName
                | SettingsOta::ClientProvisioningThroughProxy
                | SettingsOta::ClientProvisioningAppAddr,
            ) => SettingsForm::ClientProvisioning,
            None => SettingsForm::Unmeasured,
        }
    }

    /// Whether the phone's network has the operator's MMSC: a GPRS cell with the operator's internet, where the
    /// operator's applications are offered too.
    fn has_mmsc(&self) -> bool {
        self.s.options().net.cell.mms_on()
    }

    /// Whether the phone's network has the operator's mail service.
    fn has_mail(&self) -> bool {
        self.s.options().net.cell.mail_on()
    }

    /// Whether the phone's network has the operator's Sync service.
    fn has_sync(&self) -> bool {
        self.s.options().net.cell.sync_on()
    }

    /// Whether what is sent for the phone's programs now waits on the network until they are up.
    fn programs_wait(&self) -> bool {
        self.s.network().is_some_and(|n| n.programs_wait)
    }

    /// The network and the phone as a text or a call to the phone finds them.
    fn asked(&self) -> ngfxe_app_model::sms::Asked {
        ngfxe_app_model::sms::Asked {
            cell: self.s.options().net.cell.on,
            push: self.s.options().net.cell.push,
            broadcast: self.s.options().net.cell.broadcast,
            registered: self.s.status().network.registered,
            programs_wait: self.programs_wait(),
            calls: u8::try_from(self.calls().len()).unwrap_or(u8::MAX),
            second: self.s.options().net.cell.services,
        }
    }

    /// The numbers of the calls the phone has, as the page shows them.
    fn calls(&self) -> Vec<&str> {
        let s = &self.last_status;
        [(s.call, &s.call_peer), (s.other_call, &s.other_call_peer)]
            .into_iter()
            .filter(|(c, _)| *c != CallView::None)
            .map(|(_, peer)| peer.as_str())
            .collect()
    }

    /// Lines for the log: to the folder's file at once, to the page with the next status ([`Phone::say_lines`]), at
    /// once where no status is to come, the phone not running.
    fn log<H: Host>(&mut self, h: &mut H, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        h.job(Job::Log {
            path: format!("{}/{}", self.dir, ngfxe_app_model::folder::SESSION_LOG),
            lines: lines.clone(),
        });
        self.lines_due.extend(lines);
        if self.paused || self.ended || self.closed {
            self.say_lines(h);
        }
    }

    /// Gives the page the lines it has not had. They go with the status, not each as it comes: a ringing phone prints
    /// many a second, and each event on its own is a message between threads and a change of the page's view, whether
    /// its log is open or not.
    fn say_lines<H: Host>(&mut self, h: &mut H) {
        if !self.lines_due.is_empty() {
            h.post(PageEvent::Log {
                lines: std::mem::take(&mut self.lines_due),
            });
        }
    }

    /// Whether the phone runs as fast as the computer can now: the speed the person chose, or a fast start's.
    const fn unpaced(&self) -> bool {
        self.fast || self.start.fast()
    }

    /// Whether the sound made now goes to the output: at real time, and in a fast start where the output fills its queue
    /// for a sound, or still plays the sound before and has room.
    fn hands_on(&self) -> bool {
        !self.fast && (!self.start.fast() || self.tail == Tail::Fills)
    }

    /// The phone's time and the host's now.
    fn moment<H: Host>(&self, h: &H) -> Moment {
        Moment {
            guest: self.s.status().guest_us,
            wall: h.wall_us(),
        }
    }

    /// A fast start is over (`start`): the phone goes on at real time from here.
    fn start_over<H: Host>(&mut self, h: &mut H) {
        if self.start.going() {
            let turn = self.start.over(self.moment(h));
            self.turn(turn, h);
        }
    }

    /// Whether the slice's sound, not handed on yet, is one a person hears.
    fn sounds(&self) -> bool {
        self.pcm.iter().any(|s| s.unsigned_abs() > takes::FLOOR)
    }

    /// After a slice of a fast start, its sound not handed on yet: how the phone runs from here.
    fn look_start<H: Host>(&mut self, h: &mut H) {
        if !self.start.going() {
            return;
        }
        let sounds = self.sounds();
        let heard = sounds || self.last_status.vibra;
        if heard && self.start.fast() {
            if sounds && self.tail == Tail::Over {
                self.tl.queue_next(h.wall_us());
                h.audio_queue_next();
            }
            self.tail = Tail::Fills;
        }
        let said = Said {
            heard,
            plays: self.tl.plays(h.wall_us()),
            rests: self.s.mcu_asleep_share().is_some_and(|m| m >= start::REST),
            done: self.links.plan(SliceAsk::default()).pump || self.pc_listens(),
        };
        let turn = self.start.after(self.moment(h), said);
        self.turn(turn, h);
    }

    /// A fast start's turn: to real time, from this slice's sound on, or away from it; once it is over, the log says so.
    fn turn<H: Host>(&mut self, turn: Option<Turn>, h: &mut H) {
        if turn.is_some() {
            // what the output still holds is played to its end, and the sound from here on follows it
            self.tail = Tail::Fills;
            self.last_slice_end = None;
            self.step_end = None;
            self.tl.paced_anew();
            self.pace(h);
        }
        if !self.start.going() {
            let (at, ahead) = (self.s.status().guest_us / 1_000_000, self.start.ahead_s());
            self.awake.ran_ahead(ahead);
            self.log(
                h,
                vec![format!("fast start  over at {at} s, its clock {ahead} s ahead")],
            );
        }
    }

    /// After a slice of a fast start's silence: what the output still plays. Its queue is kept full meanwhile, so that the
    /// next sound has it. Once the sound is played, the output is emptied of the silence, so that it doesn't run dry.
    fn look_tail<H: Host>(&mut self, h: &mut H) {
        if !self.start.fast() || self.tail == Tail::Over {
            return;
        }
        let now = h.wall_us();
        if self.tl.played_out(now) {
            self.tail = Tail::Over;
            self.vibra_none(h);
            self.pcm_first += self.pcm_out.len() as u64;
            self.pcm_out.clear();
            self.side_out.clear();
            self.tl.anchor();
            h.audio_flush();
        } else if !self.tl.full(now) {
            self.tail = Tail::Fills;
        } else if self.tail == Tail::Fills {
            self.tail = Tail::Full;
            self.post_pcm(h);
        }
    }

    /// Guest time follows the wall from here (a start, a resume, a restore, real time again), unless at full speed.
    fn anchor<H: Host>(&mut self, h: &H) {
        // the gap between two slices is measured within one stretch of running, never across a pause or a restore
        self.last_slice_end = None;
        self.step_end = None;
        self.tl.anchor();
        self.pace(h);
    }

    /// The pacer as the phone runs from here: by the wall, or not at all.
    fn pace<H: Host>(&mut self, h: &H) {
        if self.unpaced() {
            self.pacer.stop();
        } else {
            self.pacer.anchor(self.s.status().guest_us, h.wall_us());
        }
    }

    /// A key can arrive before the first slice after opening or restoring a phone. Start its
    /// minimum on the session's current clock, which can have moved in either direction.
    fn start_input_clock(&mut self) {
        self.tick_input(self.s.status().guest_us);
    }

    fn tick_input(&mut self, guest_us: u64) {
        self.input.tick(guest_us / 1_000);
        self.pen.tick(guest_us / 1_000);
    }

    /// The driver's own press of the power key, where the telephone is still to be switched on.
    fn press_on<H: Host>(&mut self, guest_us: u64, h: &mut H) {
        let now = guest_us / 1_000;
        let telephone = self.s.telephone();
        let Some(s) = self.switch_on.as_mut() else {
            return;
        };
        let (edge, done) = s.step(now, telephone);
        self.press(edge);
        let Some(done) = done else {
            return;
        };
        self.switch_on = None;
        if let Some(at) = done.back {
            self.move_to(at);
        }
        if !done.on {
            Self::notice(
                h,
                Notice::error("The telephone did not switch on. Try again in a minute."),
            );
        }
    }

    /// The power key's edge of the driver's own press.
    fn press(&mut self, edge: Option<telephone::Edge>) {
        if let Some(e) = edge {
            self.s.command(Command::Key {
                key: KeyId(e.key),
                down: e.down,
            });
        }
    }

    /// *Switch the telephone on*: by the power key, held as long as the board says, in the first position the phone's
    /// software answers it in; the phone goes back into its own once the telephone is on (`telephone`). Only one the
    /// modem says is off is switched: the same key would switch one that is on off. Where the key switches nothing
    /// apart, or the board has no time for it, it is *Switch on or off*.
    fn telephone_on<H: Host>(&mut self, key: usize, h: &mut H) {
        let Some((id, t)) = self.s.telephone_start() else {
            self.command(PhoneCmd::Power { key }, h);
            return;
        };
        if self.switch_on.is_some() || self.s.telephone() != Some(false) {
            return;
        }
        let answers = |at: usize| self.face.poses.get(at).is_none_or(|p| !p.unanswered.contains(&key));
        let here = self.s.pose();
        let to = match here {
            Some(at) if !answers(at) => (0..self.face.poses.len()).find(|&p| answers(p)),
            _ => None,
        };
        if let Some(at) = to {
            self.move_to(at);
        }
        let now = self.s.status().guest_us / 1_000;
        self.switch_on = Some(Box::new(SwitchOn::asked(id.0, now, t.hold_ms, to.and(here))));
    }

    /// The position the phone is in: before its first step has brought it there, the one its start begins in.
    fn pose(&self) -> Option<usize> {
        let begins = self.begins.filter(|_| self.s.steps() == 0);
        begins.map_or_else(|| self.s.pose(), |at| usize::try_from(at).ok())
    }

    /// Brings the phone into the position `at`: the switch moves at the next step, and the status tells the position
    /// from it. The face lists the board's positions, so there is one of that number.
    fn move_to(&mut self, at: usize) {
        self.awake.used();
        if let Some(pose) = self.s.poses().get(at) {
            self.s
                .command(Command::Pose(ngfxe_emu_proto::common::PoseId(pose.id.to_owned())));
        }
    }

    fn give_edges(&mut self) {
        for e in self.input.take_edges() {
            if let Some(c) = edge_command(&self.face, e) {
                self.stats.key_edges += 1;
                self.awake.used();
                if let Command::Key { key, down } = c {
                    if down {
                        self.pressed_now();
                    }
                    // the person has the power key in hand: theirs from here on
                    self.switch_on = self.switch_on.take().filter(|s| s.key() != key.0);
                }
                self.s.command(c);
            }
        }
        for Touch { display, x, y, down } in self.pen.take() {
            if down {
                self.pressed_now();
            }
            self.awake.used();
            let display = DisplayId(display);
            self.s.command(Command::Pointer { display, x, y, down });
        }
    }

    /// A command from the window, applied now (the session takes it at its slot of the next step).
    pub fn command<H: Host>(&mut self, c: PhoneCmd, h: &mut H) {
        match c {
            PhoneCmd::Key {
                code,
                mods,
                typed,
                down,
                repeat,
            } => {
                // a keyboard's lines of the key map count while the phone's position gives a person its keys
                let pose = self.pose().and_then(|at| self.face.poses.get(at));
                self.input.set_reached(pose.map(|p| p.keys.as_slice()));
                let _ = self.input.pc_key(code, mods, typed, down, repeat);
                self.give_edges();
                self.say_key(h, down);
            }
            PhoneCmd::FocusLost => {
                self.input.focus_lost();
                self.pen.focus_lost();
                self.give_edges();
            }
            PhoneCmd::Touch(t) => {
                let was = self.pen.is_down();
                self.pen.touch(t);
                self.give_edges();
                // the start and the end of a stroke, as a key's; not each place of it
                if was != t.down {
                    self.say_key(h, t.down);
                }
            }
            PhoneCmd::Pointer { key, down } => {
                self.input.pointer(key, down);
                self.give_edges();
                self.say_key(h, down);
            }
            PhoneCmd::Hold { key, ms } => {
                self.input.hold(key, ms);
                self.give_edges();
                h.audio_key();
                self.tl.key(h.wall_us());
            }
            // *Switch on or off*: as long as the board starts where the phone is off, also one whose processors run on
            // then, and as long as it switches off where it is on, once the start's own hold has let go of the key
            // (`ngfxe_app_model::power`)
            PhoneCmd::Power { key } => {
                let st = self.s.status();
                let on = st.power == ngfxe_emu_proto::payload::PowerState::On && self.s.switched_off() != Some(true);
                let press = ngfxe_app_model::power::power_press(
                    on,
                    st.guest_us / 1_000,
                    ngfxe_app_model::power::PowerHolds {
                        start: self.s.start_hold_ms(),
                        off: self.s.off_hold_ms(),
                    },
                    self.s.start_held_until_ms(),
                );
                self.input.hold_at(key, press.at, press.ms);
                self.give_edges();
                h.audio_key();
                self.tl.key(h.wall_us());
            }
            PhoneCmd::TelephoneOn { key } => self.telephone_on(key, h),
            PhoneCmd::SetMap(m) => self.input.set_map(m),
            PhoneCmd::KeepSounds { count } => {
                // none kept: no sound taken from now on (an open take dropped); some again: taken again in LLE mode
                if count == 0 {
                    self.takes = None;
                } else if self.takes.is_none() && dsp::lle(&self.dsp) {
                    self.takes = Some(Takes::new());
                }
                for path in self.folder_takes.keep(count) {
                    h.job(Job::Remove { path });
                }
            }
            // heard from the next sample on, also in the middle of a tone; what the host queued of it with the sound
            // before goes, as at a key
            PhoneCmd::Buzzer(choice) => {
                if self.s.set_buzzer_tone(tone_of(choice)) {
                    h.audio_key();
                    self.tl.key(h.wall_us());
                }
            }
            // the network reaches the phone in either mode the web runs (LLE mode's radio is the DSP's own code)
            // what the network would not take is not sent, and the answer says why (`ngfxe_app_model::sms`)
            PhoneCmd::Sms { from, text, flash } => {
                let (send, notice) = ngfxe_app_model::sms::text_in(&self.asked(), &from, &text, flash);
                if send {
                    self.s.command(if flash {
                        Command::FlashIn { from, text }
                    } else {
                        Command::SmsIn { from, text }
                    });
                }
                Self::notice(h, notice);
            }
            PhoneCmd::Service { opens, url, text } => {
                let (send, notice) = ngfxe_app_model::sms::service_in(&self.asked(), &url, &text);
                if send {
                    self.s.command(Command::ServiceIn { opens, url, text });
                }
                Self::notice(h, notice);
            }
            PhoneCmd::Broadcast { topic, text } => {
                let (send, notice) = ngfxe_app_model::sms::broadcast_in(&self.asked(), topic, &text);
                if send {
                    let language = String::new();
                    self.s.command(Command::BroadcastIn { topic, language, text });
                }
                Self::notice(h, notice);
            }
            PhoneCmd::Position { from, allows } => {
                let (send, notice) = ngfxe_app_model::sms::position_in(&self.asked(), &from);
                if send {
                    let notice = if allows {
                        PositionNotice::AskElseYes
                    } else {
                        PositionNotice::AskElseNo
                    };
                    self.s.command(Command::PositionIn { notice, from });
                }
                Self::notice(h, notice);
            }
            PhoneCmd::Smart { from, kind, content } => {
                let (send, notice) = ngfxe_app_model::sms::smart_in(&self.asked(), &from, kind, &content);
                if send {
                    self.s.command(Command::SmartIn { from, kind, content });
                }
                Self::notice(h, notice);
            }
            PhoneCmd::Call { from } => {
                let (send, notice) = ngfxe_app_model::sms::call_in(&self.asked(), &from);
                if send {
                    self.s.command(Command::CallIn { from });
                }
                Self::notice(h, notice);
            }
            // a setting of the phone's world: to the machine at once, no notice -- a control sends it as it moves
            PhoneCmd::Sensor { id, value } => self.s.command(Command::Sensor {
                id: ngfxe_emu_proto::common::SensorId(id),
                value,
            }),
            // its lid, moved by the person: the phone is in their hands, and no longer brought back
            PhoneCmd::Pose(at) => {
                if let Some((true, up)) = self.switch_on.as_ref().map(|s| s.taken()) {
                    self.switch_on = None;
                    self.press(up);
                }
                self.move_to(at);
            }
            PhoneCmd::Hangup { from } => {
                let (send, notice) = ngfxe_app_model::sms::hangup(&self.calls(), &from);
                if send {
                    // by its number only of two calls: a phone of one call keeps the record every build reads
                    self.s.command(if from.is_empty() || self.calls().len() < 2 {
                        Command::Hangup
                    } else {
                        Command::HangupOf { peer: from }
                    });
                }
                Self::notice(h, notice);
            }
            // the operator's settings: sent where the running phone takes what the operator sends, in its form (the
            // network knows the phone); the answer is true of this phone and its network (`settings::settings`)
            PhoneCmd::Settings(what) => {
                use ngfxe_app_model::settings::{Asked, NoteWords, SettingsKind, settings};
                use ngfxe_emu_proto::options::SettingsFormat;
                let c = &self.s.options().net.cell;
                let (send, notice) = settings(&Asked {
                    cell: c.on,
                    internet: c.internet != ngfxe_emu_proto::options::Internet::Off,
                    registered: self.s.status().network.registered,
                    programs_wait: self.programs_wait(),
                    mms: self.has_mmsc(),
                    poc: c.poc,
                    ptt: self.s.handset().poc,
                    mail: self.has_mail(),
                    mail_taken: self.s.handset().mail,
                    mail_first: self.s.mail_first_opening().is_some(),
                    stream: self.s.options().net.cell.stream_on(),
                    stream_taken: self.s.handset().stream,
                    sync: self.has_sync(),
                    sync_taken: self.s.handset().sync,
                    sync_alone: self.s.handset().sync_alone,
                    sync_once_saved: self.s.sync_once_saved(),
                    phone: self.settings_form(),
                    note: self.s.settings_note().map(|n| NoteWords {
                        received: n.received,
                        save: n.save,
                    }),
                    what,
                });
                if send {
                    let format = match what {
                        SettingsKind::All => SettingsFormat::All,
                        SettingsKind::Internet => SettingsFormat::Internet,
                        SettingsKind::Mms => SettingsFormat::Mms,
                        SettingsKind::Ptt => SettingsFormat::Ptt,
                        SettingsKind::Mail => SettingsFormat::Mail,
                        SettingsKind::Sync => SettingsFormat::Sync,
                    };
                    self.s.command(Command::SettingsIn { format });
                }
                Self::notice(h, notice);
            }
            // a multimedia message for the phone: into the operator's MMSC, which notifies it
            PhoneCmd::Mms {
                from,
                subject,
                text,
                files,
            } => {
                let (send, notice) = ngfxe_app_model::mms::message_in(
                    &ngfxe_app_model::mms::Asked {
                        mmsc: self.has_mmsc(),
                        registered: self.s.status().network.registered,
                        programs_wait: self.programs_wait(),
                    },
                    &from,
                );
                if send {
                    let parts = ngfxe_app_model::mms::parts(&text, files);
                    self.s.command(Command::MmsIn { from, subject, parts });
                }
                Self::notice(h, notice);
            }
            // a mail for the phone: into its mailbox at the operator's mail service
            PhoneCmd::Mail {
                from,
                subject,
                text,
                files,
            } => {
                let (send, notice) =
                    ngfxe_app_model::mail::mail_in(self.has_mail(), self.s.mail_first_opening(), &from);
                if send {
                    let parts = ngfxe_app_model::mail::parts(&text, files);
                    self.s.command(Command::MailIn { from, subject, parts });
                }
                Self::notice(h, notice);
            }
            // entries for the phone's Sync program: with the operator's Sync service until the phone synchronises
            PhoneCmd::Sync { entries, again } => {
                let (send, notice) = ngfxe_app_model::sync::sync_in(self.has_sync(), self.pc_sync.out, &entries);
                if send {
                    self.s.command(Command::SyncIn { entries, again });
                }
                Self::notice(h, notice);
            }
            // an identified accessory on the Pop-Port's line: toggled as the machine has it when applied; the answer
            // says which way it goes
            PhoneCmd::Accessory { connector, accessory } => {
                use ngfxe_app_model::accessory as words;
                let title = self
                    .s
                    .accessory_title(&connector, &accessory)
                    .unwrap_or(accessory.as_str());
                let ready = self.s.options().board.fitted.iter().any(|f| f.connector.0 == connector);
                let known = self.s.accessory_identified(&connector, &accessory).is_ok();
                if !ready {
                    Self::notice(h, Notice::error(words::NOT_READY));
                } else if !known {
                    Self::notice(h, words::unknown(title));
                } else {
                    let on = self
                        .s
                        .attached()
                        .iter()
                        .any(|(c, a)| *c == connector && *a == Some(accessory.as_str()));
                    let notice = words::plugged(title, !on);
                    self.s.command(Command::Plug {
                        what: PlugAt::new(&connector, &accessory),
                        action: PlugAction::Toggle,
                    });
                    Self::notice(h, notice);
                }
            }
            // a Java app offered over the air onto the operator's server, on the same network as the MMSC; the
            // network's answer comes as the session's event (`Event::OtaOffered`), and a suite it takes is kept
            PhoneCmd::OtaOffer { jad, jar } => match ngfxe_app_model::ota::offer(self.has_mmsc()) {
                Ok(()) => self.offers.offer(&mut self.s, jad, jar),
                Err(notice) => Self::notice(h, notice),
            },
            PhoneCmd::Pause(p) => {
                // a person's pause or resume ends a run for a set time
                self.pause_at = None;
                self.set_paused(p, h);
            }
            PhoneCmd::RunFor(ms) => self.run_for(ms, h),
            PhoneCmd::Links { listen, log } => self.set_links(listen, log, h),
            PhoneCmd::FullSpeed(f) => {
                self.start_over(h);
                self.fast = f;
                self.anchor(h);
                if f {
                    // no sound at full speed: the motor's state no longer on its way (`vibra`)
                    self.vibra_none(h);
                } else {
                    h.audio_flush();
                }
                Self::notice(h, Notice::info(if f { "Speed: Unlimited" } else { "Speed: Realtime" }));
            }
            PhoneCmd::SaveSnapshot => self.s.command(Command::SaveSnapshot),
            // the glue reads the file (storage is asynchronous there) and calls `load`
            PhoneCmd::LoadSnapshot(_) => {}
            PhoneCmd::Screenshot { scale } => {
                // taken at the top of the step the machine stands at (the session's slot, applied now; paused too)
                self.shot_scale = scale;
                self.s.command(Command::Screenshot);
            }
            PhoneCmd::Persist => self.persist(h, "asked"),
            PhoneCmd::FinishWriting => self.finish_writing(h),
            PhoneCmd::Close => self.close(h),
        }
        // what a command made at once (a snapshot, a screenshot, a replay record, a refusal's line) goes out now, not
        // after the next slice: a paused phone runs none
        self.drain(h);
        self.publish_status(h, false);
    }

    /// Runs `ms` of the phone's own milliseconds from now, then stops (`PhoneCmd::RunFor`); `0` stops now. Quiet: no
    /// notice, nothing kept at its stop (a test's control, not a person's pause).
    fn run_for<H: Host>(&mut self, ms: u32, h: &mut H) {
        let now = self.s.status().guest_us;
        if ms == 0 {
            self.pause_at = None;
            self.pause_quietly(true, h);
            return;
        }
        self.pause_at = Some(now + u64::from(ms) * 1_000);
        self.pause_quietly(false, h);
    }

    /// Guest time stopped or let run, as `set_paused` does, but quiet: no notice, nothing kept.
    fn pause_quietly<H: Host>(&mut self, p: bool, h: &mut H) {
        if p == self.paused {
            return;
        }
        self.start_over(h);
        self.paused = p;
        self.s.command(if p { Command::Pause } else { Command::Resume });
        h.audio_flush();
        if p {
            self.vibra_none(h);
            self.publish_frame(h, Show::Held);
            self.close_take(h);
        } else {
            self.anchor(h);
            h.mic_flush();
        }
    }

    fn set_paused<H: Host>(&mut self, p: bool, h: &mut H) {
        if p == self.paused {
            return;
        }
        self.start_over(h);
        self.paused = p;
        self.s.command(if p { Command::Pause } else { Command::Resume });
        h.audio_flush();
        let steps = self.s.steps();
        self.log(
            h,
            vec![format!(
                "WINDOW    step {steps} {}",
                if p { "paused" } else { "running again" }
            )],
        );
        if p {
            // the motor's state no longer on its way: the sound stopped (`vibra`)
            self.vibra_none(h);
            // the picture the phone stopped at, not one a frame's time older
            self.publish_frame(h, Show::Held);
            // a sound kept whole ends at the pause
            self.close_take(h);
            self.persist(h, "pause");
            // what waits for the phone to finish would wait for the person
            self.finished(h, false);
        } else {
            self.anchor(h);
            // what the live microphone heard during the pause is not the phone's
            h.mic_flush();
        }
        Self::notice(h, Notice::info(if p { "Paused" } else { "Running" }));
    }

    /// Loads a snapshot's bytes (the folder's file `path`, or one the person picked) in two phases; if refused, the
    /// phone stays as it was. Loaded, or the machine broken by it, is said here; a refusal is given back for the host to
    /// say (`crate::snapshot_memory::not_loaded`), which can read the memory in another version's snapshot.
    #[must_use]
    pub fn load<H: Host>(&mut self, path: &str, bytes: Vec<u8>, h: &mut H) -> Option<NotOpened> {
        // a restore is the person's, not a stall: the gap between two slices is not measured across it
        self.start_over(h);
        self.last_slice_end = None;
        self.step_end = None;
        let epoch = self.s.status().epoch;
        let mut refused = None;
        let head = bytes.get(..snapshot::HEAD).unwrap_or(&bytes).to_vec();
        self.s.command(Command::LoadSnapshot(bytes));
        let mut events = Vec::new();
        self.s.drain_events(&mut events);
        let restored = self.s.status().epoch != epoch;
        let why: Vec<String> = events
            .iter()
            .flat_map(|e| e.lines().into_iter().map(|l| l.text.clone()))
            .collect();
        self.handle_events(h, events);
        if restored {
            // what the snapshot kept of a position request is no answer to one of before
            self.position = PositionRequest::None;
            self.start.elsewhere();
            self.awake.elsewhere();
            let steps = self.s.steps();
            self.log(h, vec![format!("restored  {path} at step {steps} (the window)")]);
            Self::notice(h, Notice::info("Snapshot loaded"));
            self.files_restored(h);
            self.moment_over(h, true);
        } else if let Some(b) = self.s.status().broken {
            self.set_state(h, PhoneState::Broken(b));
            self.ended = true;
        } else {
            refused = Some(NotOpened {
                lines: why,
                camera: false,
                taken_by: self.s.load_taken_by(),
                apart: self.s.load_apart(),
                head,
            });
        }
        self.publish_frame(h, Show::Always);
        self.publish_status(h, true);
        refused
    }

    /// Why this phone started again from the snapshot whose head is `head`, its own from an earlier run, would be refused
    /// ([`Session::start_refused_by`]): its other DSP, or other settings. `None` where it goes on from there. `kept`: the
    /// phone's options as they are kept now. The camera is the one of these settings that changes while the phone runs,
    /// so the next start may have another than this one.
    pub(crate) fn start_refused_by(&self, head: &[u8], kept: &PhoneOptions) -> Option<TakenBy> {
        let mut next = self.s.options().clone();
        if self.face.abilities.camera {
            next.camera.scene = kept.camera_scene();
        }
        self.s.start_refused_by(&next, head)
    }

    /// One slice and what follows it: what the worker does next.
    pub fn step<H: Host>(&mut self, h: &mut H) -> Next {
        if self.closed || self.ended || self.paused {
            self.step_end = None;
            return self.paused_next(h);
        }
        self.look_clock(h);
        self.open_links(h);
        if let Some(next) = self.held(h) {
            return next;
        }
        if self.pressed.is_some() && self.start.going() {
            self.start_over(h);
        }
        let start = h.wall_us();
        // the time since the step before ended: its yield's or its sleep's, and what the worker did meanwhile
        if let Some((end, then)) = self.step_end.take() {
            let between = start.saturating_sub(end);
            self.tl.between(between, then == Between::Sleep);
            let parts = &mut self.stats.parts;
            match then {
                Between::Sleep => parts.sleep_us += between,
                Between::Yield => {
                    parts.yield_us += between;
                    parts.yields += 1;
                    // what a yield costs here, an average over the last few (an eighth each)
                    self.yield_cost_us = self.yield_cost_us - self.yield_cost_us / 8 + between / 8;
                }
                Between::On => {
                    parts.yield_us += between;
                    parts.ran_on += 1;
                }
            }
        }
        // the links' slice first, at full speed too: a tool or ngfxe's own PC is answered at a link pump's pace; blocks
        // made on a second worker come back between slices
        let makings = h.makings();
        let budget = if self.links.plan(SliceAsk::default()).pump {
            PUMP
        } else if self.fast && !self.pc_listens() {
            GuestDuration::Steps(match makings {
                _ if h.storage_waits() => SLICE_IO,
                Makings::Here => SLICE_MAX,
                Makings::Away => SLICE_MAKER,
                Makings::Waiting => SLICE_MAKING,
            })
        } else if makings == Makings::Waiting {
            GuestDuration::Micros(SLICE_MAKING_US)
        } else {
            GuestDuration::Micros(SLICE_US)
        };
        // a run for a set time: no slice past its end, however fast the phone runs
        let budget = match self.pause_at {
            Some(at) => {
                let left = at.saturating_sub(self.s.status().guest_us);
                let most = match budget {
                    GuestDuration::Micros(us) => us,
                    GuestDuration::Steps(_) => SLICE_US,
                };
                GuestDuration::Micros(left.clamp(1, most.max(1)))
            }
            None => budget,
        };
        self.slice(budget, h);
        if let Some(at) = self.pause_at
            && self.s.status().guest_us >= at
        {
            self.pause_at = None;
            self.pause_quietly(true, h);
            self.publish_status(h, true);
            self.step_end = None;
            return Next::Wait;
        }
        let mut wall = h.wall_us();
        let mut persisted = 0;
        self.look_kept(h);
        if self.kept.due(wall) {
            self.persist(h, keep::PERIODIC);
            let now = h.wall_us();
            persisted = now.saturating_sub(wall);
            self.stats.parts.persist_us += persisted;
            wall = now;
        }
        self.files_due(h);
        self.finish_due(h);
        self.keep_moment(h, wall);
        if wall.saturating_sub(self.last_stats_at) >= STATS_EVERY_US {
            self.last_stats_at = wall;
            self.publish_stats(h);
        }
        if self.ended || self.closed {
            self.publish_frame(h, Show::Held);
            self.step_end = None;
            return Next::Wait;
        }
        let window = self.pacer.pace(self.s.status().guest_us, wall);
        let link = if self.links.pacing() {
            self.links.pace(self.s.tick(), wall)
        } else {
            None
        };
        let next = match window.max(link) {
            Some(us) => Next::Sleep(us),
            None => Next::Yield,
        };
        // ahead of real time the worker has time: the frame held back goes before the sleep
        if matches!(next, Next::Sleep(_)) {
            self.publish_frame(h, Show::Held);
        }
        let end = h.wall_us();
        self.stats.parts.step_us += end.saturating_sub(start);
        self.tl.step(end.saturating_sub(start), persisted);
        self.step_end = Some((
            end,
            if matches!(next, Next::Sleep(_)) {
                Between::Sleep
            } else {
                Between::Yield
            },
        ));
        next
    }

    /// Whether the host may run the next slice at once, in the same turn of its loop, after a step that asked for a
    /// yield: paced, and nothing the next slice needs comes through the loop (no link pumped, no request's storage
    /// work, no translator makings waiting). A key or command the page sent meanwhile is taken at the turn's end,
    /// between two slices as always; a turn lasts [`Phone::turn_us`] at most.
    #[must_use]
    pub fn may_run_on<H: Host>(&self, h: &H) -> bool {
        !(self.fast
            || self.paused
            || self.ended
            || self.closed
            || !self.links.plan(SliceAsk::default()).run_on
            || h.storage_waits())
            && h.makings() != Makings::Waiting
    }

    /// How long a turn of the host's loop may run slices back to back ([`Phone::may_run_on`]), wall microseconds: long
    /// enough that a yield costs about a tenth of the worker's time ([`TURN_PER_YIELD`] times a yield's recent cost),
    /// from [`TURN_MIN_US`] to [`TURN_MAX_US`] (`[C]`: a yield cost ~0.4 ms in Chrome and 2.4–3.0 ms in Firefox after
    /// every 4 ms slice, 4–5 % and 21–28 % of the worker in the 3220's games and calls).
    #[must_use]
    pub fn turn_us(&self) -> u64 {
        (self.yield_cost_us * TURN_PER_YIELD).clamp(TURN_MIN_US, TURN_MAX_US)
    }

    /// The host runs the next slice at once after a step that asked for a yield ([`Phone::may_run_on`]); the report
    /// counts it apart from the yields.
    pub fn run_on(&mut self) {
        if let Some((_, then)) = self.step_end.as_mut()
            && *then == Between::Yield
        {
            *then = Between::On;
        }
    }

    fn slice<H: Host>(&mut self, budget: GuestDuration, h: &mut H) {
        self.feed_mic(h);
        self.net.feed_internet(h, &mut self.s);
        self.feed_sounds(h);
        self.net.feed_relay(h, &mut self.s);
        let t = h.wall_us();
        let stop = self.s.run(budget);
        let took = h.wall_us().saturating_sub(t);
        self.stats.driver.slices += 1;
        self.stats.run_us = self.stats.run_us.saturating_add(took);
        self.tl.ran(took);
        let parts = &mut self.stats.parts;
        parts.run_max_us = parts.run_max_us.max(u32::try_from(took).unwrap_or(u32::MAX));
        let guest_us = self.s.status().guest_us;
        self.beside.look(&self.s, guest_us);
        self.pictures.look(guest_us, self.s.camera_pictures());
        self.tick_input(guest_us);
        self.give_edges();
        self.press_on(guest_us, h);
        let t = h.wall_us();
        self.pcm.clear();
        self.side.clear();
        self.s.drain_sound(&mut self.pcm, &mut self.side);
        self.stats.driver.audio.produced += self.pcm.len() as u64;
        if self.sounds() {
            self.awake.used();
        }
        self.look_start(h);
        // the model ring hears every slice's sound as made, sound on or off, never at full speed
        let hands_on = self.hands_on();
        if hands_on {
            self.tl.pcm(t, &self.pcm);
            if self.last_status.vibra {
                self.tl.felt();
            }
            // the window pacer's debt as the ring stands: armed or calm (`audio_adaptive`)
            self.pacer.set_debt(self.tl.debt_us());
            // and while a sound plays, the time lost that its ring has no room for is not made up
            if let Some(most) = self.tl.room_us() {
                self.pacer.give_up(guest_us, t, most);
            }
        }
        // LLE mode: each sound kept whole, in machine time (none in a build without LLE mode)
        if dsp::AVAILABLE {
            let closed = self.takes.as_mut().map(|t| t.push(&self.pcm)).unwrap_or_default();
            for c in &closed {
                self.kept_take(h, c);
            }
        }
        if self.sound && hands_on {
            self.pcm_out.extend_from_slice(&self.pcm);
            self.side_out.extend_from_slice(&self.side);
            if self.pcm_out.len() >= PCM_CHUNK {
                self.post_pcm(h);
            }
        } else {
            self.pcm_first += (self.pcm_out.len() + self.pcm.len()) as u64;
            self.pcm_out.clear();
            self.side_out.clear();
        }
        self.look_tail(h);
        let audio = h.wall_us();
        self.stats.parts.audio_us += audio.saturating_sub(t);
        // the links' moments around the slice's events, as every frontend has them (`ngfxe_hostlink::Links`, as
        // `ngfxe run` calls them): a far end in process moved to guest time and a gone client reported before the
        // phone's bytes reach it
        let mut lines = Vec::new();
        self.links.before_events(&self.s, &mut lines);
        self.log(h, lines);
        self.drain(h);
        // the PC's own module: the phone's bytes of the slice in, its own out for the poll to take
        self.pc_exchange(h);
        if self.links.any() {
            let mut lines = Vec::new();
            self.links.after_events(&mut self.s, h.wall_us(), &mut lines);
            self.log(h, lines);
        }
        let events = h.wall_us();
        self.stats.parts.events_us += events.saturating_sub(audio);
        self.publish_frame(h, Show::Due);
        self.stats.parts.frame_us += h.wall_us().saturating_sub(events);
        match stop {
            // a reset the machine goes on from, which a PC's request brought: its warm start is not the phone's own
            RunStop::Budget if self.reset => self.restart_after_reset(h),
            RunStop::Budget | RunStop::Paused | RunStop::Off | RunStop::Need(_) => {}
            RunStop::Ended(_) if self.reset => self.restart_after_reset(h),
            RunStop::Ended(why) => {
                self.s.end();
                self.drain(h);
                self.close_take(h);
                self.ended = true;
                self.persist(h, "power-off");
                self.set_state(h, ended_state(why, self.s.sound_stopped()));
            }
            RunStop::Broken(why) => {
                self.set_state(h, PhoneState::Broken(why));
                self.ended = true;
            }
        }
        let t = h.wall_us();
        // a run's last status is of its end: no later one comes
        self.publish_status(h, self.ended);
        // the motor's state on the sound's way, after the slice's sound (`vibra`)
        self.say_vibra(h);
        // whether a call is connected, on the same way (`talk`)
        self.say_talk(h);
        self.publish_lights(h);
        // the longest the screen and sound could not move: from one slice's end (frame and sound handed on) to the
        // next's, covering its run, the sleep or yield before it and the worker's other work
        let end = h.wall_us();
        self.stats.parts.status_us += end.saturating_sub(t);
        if let Some(prev) = self.last_slice_end {
            let gap = u32::try_from(end.saturating_sub(prev)).unwrap_or(u32::MAX);
            self.stats.driver.gap_max_us = self.stats.driver.gap_max_us.max(gap);
        }
        self.last_slice_end = Some(end);
        let guest = self.s.status().guest_us;
        self.tl.slice_end(
            end,
            guest,
            self.pacer.lag_us(guest, end),
            self.pacer.reanchors(),
            self.stats.driver.audio.fill,
            h.makings_done(),
            h.compile_us(),
        );
    }

    /// Whether a PC told the phone something within the last second of its time.
    fn told_lately(&self) -> bool {
        self.told_at
            .is_some_and(|t| self.s.tick().saturating_sub(t) <= self.s.machine_hz())
    }

    /// The firmware has reset the phone by itself, as it does at a request it cannot take or at a service code that
    /// restarts it: its memory is kept as it is and the page starts the phone instance again, as the phone would have
    /// started. The machine's own warm start is not used: it is not stable on every phone. One that resets as it starts,
    /// with nobody asking (no PC, no key pressed), would do so again: it has failed.
    fn restart_after_reset<H: Host>(&mut self, h: &mut H) {
        let tool = self.told_lately();
        let young = self.s.status().guest_us < STARTING_US;
        self.s.end();
        self.drain(h);
        self.close_take(h);
        self.persist(h, "reset");
        self.set_state(
            h,
            if young && !tool && self.pressed.is_none() {
                PhoneState::Ended(String::from("the phone reset itself as it started"))
            } else {
                PhoneState::Reset { tool }
            },
        );
        self.ended = true;
    }

    /// Says how a position request ended, once.
    fn say_position<H: Host>(&mut self, h: &mut H) {
        let now = self.s.network().map_or(PositionRequest::None, |n| n.position);
        let before = std::mem::replace(&mut self.position, now);
        if let Some(n) = status::position_said(before, now) {
            Self::notice(h, n);
        }
    }

    fn publish_status<H: Host>(&mut self, h: &mut H, force: bool) {
        // stopped: what the page last heard stands, paused or not ([`Phone::settle_begin`])
        if self.settling() {
            return;
        }
        let lost = self.s.network().map_or(0, |n| n.calls_lost);
        if let Some(n) = status::call_lost(std::mem::replace(&mut self.calls_lost, lost), lost) {
            Self::notice(h, n);
        }
        self.say_position(h);
        let mut st = phone_status(&self.s);
        // the position its start begins in, before the first step has brought it there
        self.begins = self.begins.filter(|_| self.s.steps() == 0);
        st.pose = self.begins.or(st.pose);
        let seen = self.s.display_seen();
        let frames = self.s.frames();
        let frame = frames.iter().find(|f| f.display == seen);
        let frame = frame.map(|f| (f.display.0, f.generation, f.rgb));
        let epoch = self.s.status().epoch;
        st.drawn = self.drawn.look(epoch, st.powered, frame);
        self.switch_on = self.switch_on.take().filter(|s| s.say(&mut st));
        st.speed_pct = self.pacer.speed_pct().unwrap_or(0);
        st.paused = self.paused;
        st.fast = self.fast;
        st.keys_down = self.input.keys_down();
        st.links = self.links_view();
        // the live sources while the phone has them: the page's indicator
        self.live.say(&mut st);
        st.xlat_refused.clone_from(&self.xlat_refused);
        // the state not kept, while it is not: the bar's mark
        self.kept.why_not_kept().clone_into(&mut st.not_kept);
        st.files_gone = self.kept.files_gone();
        st.card_not_kept = self.kept.card_not_kept();
        self.no_sound.clone_into(&mut st.no_sound);
        // the phone's use of its camera and microphone, where the page asks for them on demand
        let live = self.s.live_status();
        if let Some(u) = self.uses.as_mut() {
            let now = u64::try_from(guest_of(&self.s).as_micros()).unwrap_or(u64::MAX);
            (st.camera_in_use, st.mic_in_use) = u.look(now, &live);
        }
        // the microphone's level: the loudest since the last status that went out (no change of its own)
        self.mic_peak = self.mic_peak.max(live.mic_level);
        st.mic_level = self.last_status.mic_level;
        // the internet through this computer: what the host fetched
        st.internet = self.net.internet().cloned().map(Box::new);
        // the window repaints when something it shows changed, or every 250 ms for the clock and the speed
        let mut shown = st.clone();
        shown.guest_ms = self.last_status.guest_ms;
        shown.steps = self.last_status.steps;
        shown.speed_pct = self.last_status.speed_pct;
        shown.second_core_ms = self.last_status.second_core_ms;
        shown.dsp_left_out = self.last_status.dsp_left_out;
        let changed = shown != *self.last_status;
        let now = h.wall_us();
        let due = now.saturating_sub(self.last_status_at) >= STATUS_EVERY_US;
        if force || changed || due {
            self.say_threads(h, false);
            self.say_lines(h);
            st.mic_level = std::mem::take(&mut self.mic_peak);
            h.post(PageEvent::Status(Box::new(st.clone())));
            self.stats.parts.status_posts += 1;
            self.last_status_at = now;
        }
        *self.last_status = st;
        self.publish_preview(h, now);
    }

    /// The lights' report, when one is due (`lights`: something changed, 20 ms of host time since the last).
    fn publish_lights<H: Host>(&mut self, h: &mut H) {
        if self.settling() {
            return;
        }
        if let Some(r) = self.lights.report(self.s.steps(), h.wall_us()) {
            h.post(PageEvent::Lights(Box::new(r)));
        }
    }

    fn publish_stats<H: Host>(&mut self, h: &mut H) {
        let st = self.s.status();
        self.stats.steps = st.steps;
        self.stats.driver.guest_us = st.guest_us;
        self.stats.driver.host_us = h.wall_us();
        let (sleeps, _) = self.pacer.sleeps();
        self.stats.driver.sleeps = u32::try_from(sleeps).unwrap_or(u32::MAX);
        // the MCU's code translated or not, as the machine has it
        self.stats.mcu_xlat = Some(crate::xlat::mcu_xlat_set(&self.s));
        self.stats.driver.reanchors = u32::try_from(self.pacer.reanchors()).unwrap_or(u32::MAX);
        (self.stats.rows, self.stats.gaps) = self.tl.latest();
        h.post(PageEvent::Stats(self.stats.clone()));
        // since the previous report
        self.stats.driver.gap_max_us = 0;
        self.stats.parts.run_max_us = 0;
    }
}
