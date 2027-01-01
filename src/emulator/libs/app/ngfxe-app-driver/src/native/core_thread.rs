// SPDX-License-Identifier: MPL-2.0

//! The core thread (`docs/architecture/apps.md#the-desktop-app`): the page's commands, the launcher over the desktop's
//! folders, the phone run and paced. The host's own services are in the child modules: files by path ([`files`]:
//! dialogs, drops, imports, skins, content, export), the host's cameras and microphones ([`capture`]), the pre-built
//! images ([`images`]).

mod build;
mod capture;
mod card;
mod files;
mod images;
pub(super) mod kept_images;
mod left;
mod open;
mod phone_files;
mod phones;
mod received;
mod storage;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

use ngfxe_app_files::Chosen;
use ngfxe_app_model::command::{Notice, PhoneCmd, PhoneState};
use ngfxe_app_model::files::FolderHeld;
use ngfxe_app_model::keymap::{self, Targets};
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_model::recent::{Recent, path_same};
use ngfxe_app_model::store::layout::{KEYMAP_BEFORE_FILE, KEYMAP_FILE};
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::library::Model;
use ngfxe_app_proto::protocol::envelope::{self, event_json};
use ngfxe_app_proto::protocol::{
    Capability, Command, DspMode, Event, ImportFor, ImportReport, LeftOut, LiveDevice, PROTOCOL, PhoneCommand,
    ProbeResult, SkinDraftOp,
};
use ngfxe_app_shell::native::folders::{PhoneDir, Roots, write_atomic};
use ngfxe_app_shell::native::library::{self, Found};
use ngfxe_app_shell::native::premade::{Lay, Ours, Premade, This};
use ngfxe_hostlink::TcpEndpoint;

pub(super) use self::capture::HostDevices;
use self::files::Asked;
use self::images::Images;
pub(super) use self::phone_files::asked_of as files_asked_of;
use super::copies::Copies;
use super::files_helper::What;
use super::host::{Display, Services};
use super::keeper::Keeper;
use super::resume::Moments;
use super::{Options, Outlet};
use crate::display::Drawing;
use crate::driver::{Next, Phone};
use ngfxe_app_shell::cards::{FolderFacts, ImageFacts, RowKey};
use ngfxe_app_shell::intake;
use ngfxe_app_shell::kept;
use ngfxe_app_shell::native::dialogs::Dialogs;

/// What reaches the core thread.
pub(super) enum In {
    /// An envelope from the page, its JSON.
    Envelope(String),
    /// A scan's findings.
    Scanned(Box<Scanned>),
    /// A dialog's answer: what it was for, the paths chosen (none: given up), which are copies made for the app where the
    /// host's dialogs make some, and the request it answers (its id).
    Answered(Asked, Vec<PathBuf>, Copies, Option<u32>),
    /// *Export phone instance*'s zip written, or why not (its name, the path), and the request it answers.
    Exported(String, Result<String, String>, Option<u32>),
    /// *Export flash image…*'s files written (where, and the files beside it), or why not, and the request it answers.
    ImageExported(String, Result<(String, Vec<PathBuf>), String>, Option<u32>),
    /// A memory card's file made for a phone, or why not.
    CardMade(Result<Vec<u8>, String>, Option<u32>),
    /// A start's memory card could not be kept for the snapshots of its run (`super::inputs::media_from`): the file of its
    /// copy, in the phone's folder.
    CardNotKept(PathBuf),
    /// *Save card image…*'s file written, or why not.
    CardSaved(String, Result<String, String>, Option<u32>),
    /// The host's cameras and microphones, listed on a thread (or why not).
    Devices(Vec<String>, Vec<String>, Option<String>),
    /// The person's answer to the system's question whether the app may use a device of the host's own.
    MayUse(LiveDevice, bool),
    /// The pre-built images' state changed (an offer loaded, a download's progress or end).
    Premade,
    /// Files dragged over the shell's window: their paths, or none once they left or were dropped.
    Drag(Option<Vec<PathBuf>>),
    /// The shell's window was asked to close while a phone ran: the page asked, if one still runs.
    CloseAsked,
    /// Files offered for a build, identified on their thread, the dropped archives that hold no package's files (the list
    /// takes them), and the copies among them.
    Offered(Vec<ngfxe_app_proto::support::FirmwareFile>, Vec<PathBuf>, Copies),
    /// An import's files judged on their thread (`files::Core::import`): the import, each file's verdict in order, and
    /// the request it answers.
    Judged(Box<files::Import>, Vec<Result<(), LeftOut>>, Option<u32>),
    /// The variants a build of the files given offers, read on their thread: the build, its variants, or why none.
    Variants(String, Vec<ngfxe_app_proto::support::VariantOffer>, Option<String>),
    /// A build's progress (its build, where it stands).
    Build(String, ngfxe_app_proto::support::BuildProgress),
    /// A build's end: whether it was cancelled, and the die and where it is, or why there is none.
    Built(String, bool, super::makings::Made),
    /// A files helper's answer: the key its phone's files were opened with, its number, the answer and its bytes (none:
    /// its process ended).
    PhoneFiles(String, u32, Option<Box<(super::files_helper::Answer, Vec<u8>)>>),
    /// A save of the files opened with this key, by its number, on its way to where the person said.
    FilesWay(String, u32, phone_files::Way),
    /// Files the running phone sent, saved where the person said, or why not, and the request it answers.
    ReceivedSaved(Result<Box<ngfxe_app_proto::protocol::FilesSaved>, String>, Option<u32>),
    /// The keeper has something to answer: a file was refused ([`Phone::look_kept`]).
    Refused,
    /// The program goes out of sight ([`super::NativeCore::leave`]): answered whether all of the phone is on the disk.
    Leave(Sender<bool>),
    /// It is in sight again ([`super::NativeCore::back`]).
    Back,
    /// The core ends.
    Stop,
}

/// What a scan found: the images and kept phones, and each kept phone's machine behaviour where it differs from this
/// core's (by slug).
pub(super) struct Scanned {
    found: Found,
    behaviours: BTreeMap<String, u32>,
    /// Every phone folder and every image, as the cards need them.
    folders: Vec<FolderFacts>,
    facts: Vec<ImageFacts>,
    /// The recent list's entries no phone ngfxe runs can take (`ngfxe_app_shell::intake::Models::unusable`, judged from
    /// the files), listed before an import judged a file first: taken off the list, the files untouched.
    gone: Vec<String>,
}

/// How long the thread waits for a command when nothing runs and a phone's files are being read (their helper's silence
/// looked after between).
const WAIT: Duration = Duration::from_millis(50);
/// How often the sound's device is looked after and its counters given the phone's.
const MAINTAIN: Duration = Duration::from_millis(250);
/// How long a load waits for the keeper to write a snapshot just taken, and a close for the phone's files.
const KEEPER_WAIT: Duration = Duration::from_secs(30);

/// What the loop does next.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Pace {
    /// Nothing until a command.
    Wait,
    /// A slice now.
    Run,
    /// A slice once guest time is no longer ahead.
    Until(Instant),
}

/// What a phone left out of sight had on ([`Core::leave`]).
struct Away {
    /// It ran: a phone the person paused stays paused.
    ran: bool,
    /// The sound's stream was open.
    sound: bool,
    /// What the page sent meanwhile, in order: taken when the program is in sight again.
    waiting: Vec<String>,
}

/// The core's state, on its thread.
struct Core {
    /// The host it runs in ([`super::Options::host`]).
    host: super::HostKind,
    /// The host services the running phone uses (the page, the clock, the display, the sound, the keeper, the live
    /// sources, the virtual PC, the internet, the built-in sounds, the relay).
    services: Services,
    me: Sender<In>,
    roots: Roots,
    windows: bool,
    sound: bool,
    /// [`super::Options::stretches_sound`].
    stretches_sound: bool,
    /// Other programs' sound, for the output of every phone.
    beside: Arc<super::audio::Beside>,
    sound_to: super::SoundTo,
    /// What a key leaves queued of a held cushion, milliseconds (a run's own setting: `Command::AudioQueue`'s
    /// `floor_ms`; never kept).
    floor_ms: u32,
    /// The sound's gap records taken so far (the census).
    gaps_seen: u32,
    /// The running phone (boxed: the core thread's frame holds the core, under `clippy.toml`'s stack bound).
    phone: Option<Box<Phone<TcpEndpoint>>>,
    pace: Pace,
    last_maintain: Instant,
    /// The program is out of sight ([`Core::leave`]): what comes on again with it.
    away: Option<Away>,
    /// How often the running phone's moment is written, microseconds; none: moments are not kept
    /// ([`super::Options::resume`]).
    moments_every: Option<u64>,
    // the host's own services
    dialogs: Arc<dyn Dialogs>,
    /// The host's cameras and microphones ([`super::Options::devices`]).
    devices: Arc<dyn super::devices::Devices>,
    /// What they answer with is the app's own to keep and delete ([`super::Options::owns_picks`]).
    owns_picks: bool,
    /// The shell's window: closed when the page answers a close it asked.
    window: Arc<dyn super::Window>,
    /// A phone is open (the shell asks before its window closes one): `phone`'s shadow, for the shell's thread.
    running: Arc<std::sync::atomic::AtomicBool>,
    /// The page holds the window's close (`Command::HoldClose`), for the shell's thread too.
    held: Arc<std::sync::atomic::AtomicBool>,
    /// A dialog is open (one at a time).
    asking: bool,
    /// The installed skin packages (the configuration folder's `skins/`): those this core uses, and those it cannot.
    skins: ngfxe_app_shell::skin::Installed,
    /// The page's embedded files ([`super::Options::page_file`]): a built-in skin package's, for *Duplicate*.
    page_file: Option<super::PageFile>,
    /// The running phone's board, whose skins are fitted again when the library changes.
    running_board: Option<String>,
    /// The pre-built images.
    images: Images,
    /// The builds from a person's firmware package under way ([`super::Options::makings`]).
    makings: super::Makings,
    /// Where the packages are unpacked ([`super::Options::unpack_in`]).
    unpack_in: Option<PathBuf>,
    /// The phones whose own files are open.
    files: phone_files::PhoneFiles,
    /// The folder of the phone's that dropped content goes into, while the page shows one (`Command::DropInto`).
    drop_into: Option<FolderHeld>,
    /// What is dropped goes onto the running phone's memory card, by the same command.
    drop_on_card: bool,
    // the launcher
    recent: Recent,
    found: Found,
    behaviours: BTreeMap<String, u32>,
    /// Every phone folder and every image, as the cards need them.
    folders: Vec<FolderFacts>,
    facts: Vec<ImageFacts>,
    /// The phones just made, each reported to the page (`made`, with its own request's id) once a scan lists it, in
    /// order: one made during another's scan waits behind it.
    made: Vec<(String, Option<u32>)>,
    scanning: bool,
    rescan: bool,
    /// The first scan is in: the phones and images are known.
    scanned: bool,
    /// The `open`s that came before the first scan (a phone's own DSP starts a new core, the shell's `core_start`, and
    /// the page opens the phone at once), each with its request's id, served in order once the scan is in.
    open_after_scan: VecDeque<(Command, Option<u32>)>,
    /// The memory card made last, as its file, until it goes into a phone.
    made_card: Option<Vec<u8>>,
    /// The files the host's dialog gave last for a card, until they go onto one (`Command::CardAdd`), and the copies among
    /// them.
    card_files: (Vec<PathBuf>, Copies),
    /// The request being served (its id, the envelope's `req`): what the core sends while serving it carries the id. On
    /// this thread a command is served whole, and its later steps (a dialog's answer, a file written, a phone made once
    /// the scan lists it) take its id back while they run.
    serving: Option<u32>,
    // the key map: the text read, the map in use, the bindings the page is told (the shell's)
    keys: ngfxe_app_shell::keys::Keys,
    /// Its file: the configuration folder's `keymap.ini`, or the command line's.
    keymap_path: PathBuf,
    /// The command line's image, listed at `hello` (once).
    image: Option<PathBuf>,
    /// This build's identity for the translators' stores (`inputs::build_identity`), read as it is first needed.
    build: std::cell::OnceCell<Option<String>>,
    stop: bool,
}

/// Why the desktop's core answers no probe: the test drivers' measurements are the browser core's; the desktop is
/// measured through its page.
const PROBE: &str = "a probe is the browser's core's (its test drivers' measurements): the desktop app is measured \
                     through its page";

/// The core thread's body.
pub(super) fn run(
    options: Options,
    sounds: ngfxe_host::sounds::Sounds,
    outlet: Arc<dyn Outlet>,
    rx: &Receiver<In>,
    me: Sender<In>,
    shared: &super::Shared,
) {
    let to = me.clone();
    let keeper = match Keeper::start(Arc::clone(&outlet), move || {
        let _ = to.send(In::Refused);
    }) {
        Ok(k) => k,
        Err(message) => {
            outlet.event(event_json(&Event::Panic { message }, None));
            return;
        }
    };
    let moments = match options.resume.map(|_| Moments::start()).transpose() {
        Ok(m) => m,
        Err(message) => {
            outlet.event(event_json(&Event::Panic { message }, None));
            return;
        }
    };
    let mut services = Services::new(Arc::clone(&outlet), keeper, sounds, options.host.device);
    services.moments = moments;
    services.pictures = options.host.pictures.then(|| Arc::clone(&options.dialogs));
    services.trust = options.trust.clone();
    let recent = std::fs::read_to_string(options.roots.gui_toml())
        .map(|t| Recent::from_toml(&t))
        .unwrap_or_default();
    let keymap_path = options.keymap.clone().unwrap_or_else(|| options.roots.keymap());
    let skins = ngfxe_app_shell::native::skins::load(&options.roots.skins());
    let premade = {
        let me = me.clone();
        let mut p = Premade::new(
            &options.roots,
            // what a pre-built image is judged by: the machines this core runs
            ours(),
            Some(Arc::new(move || {
                let _ = me.send(In::Premade);
            })),
        );
        p.set_defaults(options.images.clone());
        p.set_trust(options.trust.clone());
        p
    };
    let mut c = Core {
        beside: Arc::clone(&shared.beside),
        floor_ms: ngfxe_app_proto::protocol::sound_ring::KEY_FLOOR_MS,
        dialogs: Arc::clone(&options.dialogs),
        devices: Arc::clone(&options.devices),
        owns_picks: options.owns_picks,
        window: Arc::clone(&options.window),
        host: options.host,
        running: Arc::clone(&shared.running),
        held: Arc::clone(&shared.held),
        asking: false,
        skins,
        page_file: options.page_file,
        running_board: None,
        images: Images::new(premade, Arc::new(kept_images::KeptImages::new(options.roots.clone()))),
        makings: options.makings.clone(),
        unpack_in: options.unpack_in.clone(),
        files: phone_files::PhoneFiles::new(options.files.clone()),
        drop_into: None,
        drop_on_card: false,
        keymap_path,
        image: options.image.clone(),
        services,
        moments_every: options
            .resume
            .map(|every| u64::try_from(every.as_micros()).unwrap_or(u64::MAX)),
        me,
        roots: options.roots,
        windows: cfg!(windows),
        sound: options.sound,
        stretches_sound: options.stretches_sound,
        sound_to: options.sound_to.clone(),
        gaps_seen: 0,
        phone: None,
        pace: Pace::Wait,
        last_maintain: Instant::now(),
        away: None,
        recent,
        found: Found::default(),
        behaviours: BTreeMap::new(),
        folders: Vec::new(),
        facts: Vec::new(),
        made: Vec::new(),
        scanning: false,
        rescan: false,
        scanned: false,
        open_after_scan: VecDeque::new(),
        made_card: None,
        card_files: (Vec::new(), Copies::default()),
        serving: None,
        keys: ngfxe_app_shell::keys::Keys::new(),
        build: std::cell::OnceCell::new(),
        stop: false,
    };
    c.makings.joined(c.me.clone(), Arc::clone(&c.images.kept));
    loop {
        // every command waiting, between slices, where the session takes them
        loop {
            match rx.try_recv() {
                Ok(m) => c.take(m),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    c.stop = true;
                    break;
                }
            }
        }
        if c.stop {
            break;
        }
        c.maintain();
        c.files_tick();
        match c.pace {
            Pace::Wait => match wait(rx, c.looks_again()) {
                Ok(m) => c.take(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            },
            Pace::Until(t) => {
                let left = t.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    c.feed_camera();
                    c.step();
                } else {
                    match nap(rx, left) {
                        Ok(m) => c.take(m),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
            Pace::Run => {
                c.feed_camera();
                c.step();
            }
        }
    }
    c.shut();
}

/// Waits for a word, `limit` at most (none: until one comes).
fn wait<T>(rx: &Receiver<T>, limit: Option<Duration>) -> Result<T, RecvTimeoutError> {
    match limit {
        Some(limit) => rx.recv_timeout(limit),
        None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
    }
}

/// The pacer's sleep: `left` of it, a word ending it at once.
#[cfg(not(windows))]
fn nap<T>(rx: &Receiver<T>, left: Duration) -> Result<T, RecvTimeoutError> {
    rx.recv_timeout(left)
}

/// The pacer's sleep: `left` of it, a word ending it within a millisecond. Windows ends a wait for a word at its 16 ms
/// tick; `thread::sleep` there is a high-resolution timer.
#[cfg(windows)]
fn nap<T>(rx: &Receiver<T>, left: Duration) -> Result<T, RecvTimeoutError> {
    std::thread::sleep(left.min(Duration::from_millis(1)));
    rx.try_recv().map_err(|e| match e {
        TryRecvError::Empty => RecvTimeoutError::Timeout,
        TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
    })
}

/// What this core makes dies with: its factory revision and machine behaviour, and the pairs of the lays with their
/// own in this build (`ngfxe_emu_factory::own_pairs`), whose pre-built images it is offered.
fn ours() -> Ours {
    let lay = |(procedure, (factory, machine_behaviour)): (&str, (u32, u32))| Lay {
        procedure: procedure.to_owned(),
        by: This {
            factory,
            machine_behaviour,
        },
    };
    Ours {
        this: This {
            factory: crate::FACTORY_REV,
            machine_behaviour: ngfxe_emu_session::MACHINE_BEHAVIOUR,
        },
        lays: ngfxe_emu_factory::own_pairs().into_iter().map(lay).collect(),
    }
}

/// A path as the driver names files: `/`-separated (Windows takes them).
fn slash(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

/// The machine behaviour a kept phone's state was last written under, when it doesn't go on from it in this core
/// (`goes_on`: `crate::kept::goes_on`): its folder's `machine.txt`, or `kept::UNRECORDED` where there is none, as the web
/// core reads it. `None` for one it goes on from.
fn other_behaviour(dir: &PhoneDir, goes_on: impl Fn(u32) -> bool) -> Option<u32> {
    let found = std::fs::read_to_string(dir.path.join(kept::FILE)).ok();
    kept::other(found.as_deref(), goes_on)
}

/// Identifies everything (on the scan thread), leaving out the recent list's entries no phone ngfxe runs can take
/// ([`Scanned::gone`]).
fn scan(roots: &Roots, recent: &[String], defaults: &PhoneOptions) -> Scanned {
    let mut found = library::scan(roots, recent);
    // the recent images come first, in the list's order
    let models = intake::Models::read();
    let gone: Vec<String> = recent
        .iter()
        .zip(&found.images)
        .filter(|(_, img)| !img.from_cache && models.unusable(img))
        .map(|(p, _)| p.clone())
        .collect();
    found
        .images
        .retain(|img| img.from_cache || !gone.iter().any(|g| Path::new(g) == img.path));
    let behaviours = found
        .phones
        .iter()
        .filter_map(|(d, _, img)| other_behaviour(d, crate::kept::goes_on(Some(img))).map(|b| (d.slug(), b)))
        .collect();
    let (folders, facts) = phones::facts(roots, &found, defaults);
    Scanned {
        found,
        behaviours,
        folders,
        facts,
        gone,
    }
}

impl Core {
    /// This build's identity for the translators' stores ([`crate::native::inputs::build_identity`]), read once.
    fn build(&self) -> Option<&str> {
        self.build.get_or_init(crate::native::inputs::build_identity).as_deref()
    }

    fn post(&self, e: &Event) {
        self.services.outlet.event(event_json(e, self.serving));
    }

    /// The request being served failed: its only failure answer (the page shows it as an error notice and refuses the
    /// request).
    fn failed(&self, message: impl Into<String>) {
        self.post(&Event::Failed {
            message: message.into(),
        });
    }

    fn notice(&self, n: Notice) {
        self.post(&Event::Notice(n));
    }

    fn refuse(&self, lines: Vec<String>) {
        self.not_opened(PhoneState::Refused(lines));
    }

    /// The page is told the phone did not open, and why (`state`).
    fn not_opened(&self, state: PhoneState) {
        self.post(&Event::State { state });
    }

    /// Runs `f` with the running phone and the host's services it uses.
    fn with_phone<R>(&mut self, f: impl FnOnce(&mut Phone<TcpEndpoint>, &mut Services) -> R) -> Option<R> {
        let p = self.phone.as_mut()?;
        Some(f(p, &mut self.services))
    }

    /// One slice of the phone and what follows it.
    fn step(&mut self) {
        let next = self.with_phone(|p, host| p.step(host)).unwrap_or(Next::Wait);
        // a snapshot saved: the phone's snapshots to the page once the keeper has written it
        if self.with_phone(|p, _| p.take_snapshot_saved()) == Some(true) {
            self.snapshots("");
        }
        if self.with_phone(|p, _| p.take_captured()) == Some(true) {
            self.captured();
        }
        self.pace = match next {
            Next::Yield => Pace::Run,
            Next::Sleep(us) => Pace::Until(Instant::now() + Duration::from_micros(us)),
            Next::Wait => Pace::Wait,
        };
    }

    /// How soon a core with no phone running has something to look after: a phone's files being read, the sound's device.
    /// `None`: nothing until a word comes. Out of sight ([`Core::leave`]) nothing is looked after, since the system counts
    /// what wakes a program it put away.
    fn looks_again(&self) -> Option<Duration> {
        if self.away.is_some() {
            None
        } else if self.files.any() {
            Some(WAIT)
        } else {
            self.services.audio.as_ref().map(|_| MAINTAIN)
        }
    }

    /// The sound's output looked after (opened again after an error or a stall), its counters the phone's.
    fn maintain(&mut self) {
        if self.last_maintain.elapsed() < MAINTAIN {
            return;
        }
        self.last_maintain = Instant::now();
        let Some((sink, out)) = self.services.audio.as_mut() else {
            return;
        };
        out.maintain(Instant::now());
        let s = sink.shared();
        let unheard = s.unheard();
        use std::sync::atomic::Ordering::Relaxed;
        if let Some(p) = self.phone.as_mut() {
            let a = &mut p.stats.driver.audio;
            a.device_rate = s.device_rate.load(Relaxed);
            a.underrun_events = s.underrun_events.load(Relaxed);
            a.underrun_samples = s.underrun_samples.load(Relaxed);
            a.fill = s.fill.load(Relaxed);
            a.target = u32::try_from(crate::native::audio::TARGET).unwrap_or(u32::MAX);
            a.steer_ppm = s.steer_ppm.load(Relaxed);
            a.overflow = s.overflow.load(Relaxed);
            a.flushed = s.flushed.load(Relaxed);
            p.stats.audio_trims = (u64::from(s.trims.load(Relaxed)), s.trimmed.load(Relaxed));
            // the gaps heard, on the driver's clock (the census)
            let base = u64::try_from(s.origin.saturating_duration_since(self.services.t0).as_micros()).unwrap_or(0);
            for (at, len, kind) in s.gaps_since(&mut self.gaps_seen) {
                p.audio_gap(crate::driver::AudioGap {
                    t: base.saturating_add(at),
                    len: u32::try_from(len).unwrap_or(u32::MAX),
                    kind,
                });
            }
        }
        // no output: the bar says so while it lasts, the phone's log when it came and went
        self.with_phone(|p, host| p.sound_unheard(host, &unheard));
    }

    /// The sound's output, started with the first phone that has sound (a host without a device runs silent until it
    /// has one). The queue before sound plays, as the launcher keeps it in `audio.toml`, is given to the output now.
    fn audio_queue(&mut self, ms: u32, adaptive: bool) {
        use ngfxe_app_shell::native::audiofile;
        if !ngfxe_app_proto::protocol::sound_ring::QUEUES_MS.contains(&ms) {
            self.notice(Notice::error(format!(
                "No sound queue of {ms} ms: off, 400, 800, 1500 or 2000 ms"
            )));
            return;
        }
        if let Err(e) = audiofile::save(&self.roots.config, ms, adaptive) {
            self.notice(Notice::error(format!("The sound's queue was not kept: {e}")));
        }
        self.queue_to_output(ms);
        self.adaptive_to_output(adaptive);
        if let Some(p) = self.phone.as_mut() {
            p.audio_queue(ms);
            p.audio_adaptive(adaptive);
        }
    }

    /// What a key leaves queued of a held cushion (a run's own setting, never kept in `audio.toml`): the output's and
    /// the phone's model ring's.
    fn audio_floor(&mut self, ms: u32) {
        if let Some((sink, _)) = self.services.audio.as_ref() {
            let samples = ms * crate::native::audio::PCM_RATE / 1_000;
            sink.shared().floor.store(samples, std::sync::atomic::Ordering::Relaxed);
        }
        self.floor_ms = ms;
        if let Some(p) = self.phone.as_mut() {
            p.audio_floor(ms);
        }
    }

    /// The output's queue adaptive or not: switched on, it starts calm, in step with the picture.
    fn adaptive_to_output(&self, on: bool) {
        if let Some((sink, _)) = self.services.audio.as_ref() {
            let s = sink.shared();
            if s.adaptive.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
                s.calm.store(on, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    /// The output's queue, 16 kHz samples from `ms`.
    fn queue_to_output(&self, ms: u32) {
        if let Some((sink, _)) = self.services.audio.as_ref() {
            let samples = ms * crate::native::audio::PCM_RATE / 1_000;
            sink.shared().queue.store(samples, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn start_audio(&mut self) {
        if !self.sound || self.services.audio.is_some() {
            return;
        }
        let (mut sink, out) =
            crate::native::audio::start(Arc::clone(&self.beside), self.stretches_sound, self.sound_to.clone());
        sink.talk(self.services.talk);
        self.services.audio = Some((sink, out));
        // the queue as the launcher keeps it (`audio.toml`), and the run's key floor
        self.queue_to_output(ngfxe_app_shell::native::audiofile::read(&self.roots.config));
        self.adaptive_to_output(ngfxe_app_shell::native::audiofile::read_adaptive(&self.roots.config));
        self.audio_floor(self.floor_ms);
    }

    fn take(&mut self, m: In) {
        match m {
            In::Envelope(json) => match &mut self.away {
                Some(away) => away.waiting.push(json),
                None => self.envelope(&json),
            },
            In::Scanned(s) => {
                if !s.gone.is_empty() {
                    self.forget_unusable(&s.gone);
                }
                self.found = s.found;
                self.behaviours = s.behaviours;
                self.folders = s.folders;
                self.facts = s.facts;
                self.scanning = false;
                self.scanned = true;
                if self.rescan {
                    self.rescan = false;
                    self.start_scan();
                }
                self.library();
                if !self.scanning {
                    for (key, req) in std::mem::take(&mut self.made) {
                        self.serving = req;
                        self.post(&Event::Made { key: key.clone() });
                        self.serving = None;
                        self.files_prepare(&key);
                    }
                }
                while let Some((open, req)) = self.open_after_scan.pop_front() {
                    self.serving = req;
                    self.command(open);
                    self.serving = None;
                }
            }
            In::Answered(asked, paths, copies, req) => {
                self.asking = false;
                self.serving = req;
                self.answered(asked, paths, &copies);
                self.serving = None;
            }
            In::Exported(name, r, req) => {
                self.serving = req;
                self.exported(name, r);
                self.serving = None;
            }
            In::ImageExported(name, r, req) => {
                self.serving = req;
                self.image_exported(name, r);
                self.serving = None;
            }
            In::CardMade(made, req) => {
                self.serving = req;
                self.card_made(made);
                self.serving = None;
            }
            In::CardNotKept(at) => {
                let _ = self.with_phone(|p, host| {
                    if at.starts_with(p.dir()) {
                        p.card_not_kept(host);
                    }
                });
            }
            In::CardSaved(name, r, req) => {
                self.serving = req;
                self.card_saved(name, r);
                self.serving = None;
            }
            In::Devices(cameras, mics, error) => self.post(&Event::Devices { cameras, mics, error }),
            In::MayUse(device, may) => self.may_use(device, may),
            In::Premade => self.premade_changed(),
            In::Drag(paths) => self.dragging(paths.as_deref()),
            In::CloseAsked => self.close_asked(),
            In::Offered(files, others, copies) => {
                if self.owns_picks {
                    // the page shows these, and lets them go (`Command::LetGoFirmware`)
                    let shown: Vec<PathBuf> = files.iter().map(|f| PathBuf::from(&f.path)).collect();
                    copies.hand_over(&shown);
                    self.makings.copied(shown.into_iter());
                }
                if !files.is_empty() || others.is_empty() {
                    self.post(&Event::FirmwareFiles { files });
                }
                if !others.is_empty() {
                    self.import(&others, &copies);
                }
            }
            In::Judged(work, verdicts, req) => {
                self.serving = req;
                self.judged(*work, verdicts);
                self.serving = None;
            }
            In::Variants(build, entries, why) => self.post(&Event::FirmwareVariants { build, entries, why }),
            In::Build(build, progress) => self.post(&Event::Build { build, progress }),
            In::Built(build, cancelled, made) => self.built(build, cancelled, made),
            In::PhoneFiles(key, number, a) => self.files_answer(&key, number, a),
            In::FilesWay(key, id, way) => self.files_way(&key, id, way),
            In::ReceivedSaved(r, req) => {
                self.serving = req;
                self.received_saved(r);
                self.serving = None;
            }
            In::Refused => self.look_kept(),
            In::Leave(kept) => {
                let all = self.leave();
                let _ = kept.send(all);
            }
            In::Back => self.back(),
            In::Stop => self.stop = true,
        }
    }

    /// An envelope from the page (the web core's `on_message`): its version checked, then its command.
    fn envelope(&mut self, json: &str) {
        match envelope::read_command(json) {
            Ok((c, req)) => {
                // what the core says while it serves the command answers it
                self.serving = req;
                self.command(c);
                self.serving = None;
            }
            Err(message) => self.post(&Event::Error { message }),
        }
    }

    /// The camera's own source chosen while the phone runs: the test card, or a picture read from its path. Never
    /// inlined: [`Self::command`] is one deep frame already (`clippy::large_stack_frames`).
    #[inline(never)]
    fn camera_source(&mut self, scene: &str, path: &str) {
        let own = match crate::driver::OwnSceneChoice::parse(scene) {
            Ok(crate::driver::OwnSceneChoice::Pattern) => Some(crate::driver::OwnScene::Pattern),
            Ok(crate::driver::OwnSceneChoice::File) => match ngfxe_hostlink::frontend::inputs::camera(path) {
                Ok(s) => Some(crate::driver::OwnScene::picture(s)),
                // the camera keeps what it saw
                Err(_) => {
                    self.notice(crate::driver::picture_unread(path));
                    None
                }
            },
            Err(why) => {
                self.notice(why);
                None
            }
        };
        if let Some(own) = own {
            let _ = self.with_phone(|p, host| p.live(crate::driver::Live::Own(own), host));
        }
    }

    /// The page's files come by path here: its pickers are the host's dialogs (`pick`), its drops the window's (`drop`);
    /// bytes beside a command do not travel on the desktop's wire. Never inlined, as [`Self::camera_source`].
    #[inline(never)]
    fn import_by_path(&mut self, purpose: ImportFor) {
        let what = match purpose {
            ImportFor::Images => "flash images and phones",
            ImportFor::Camera => "a picture for the camera",
            ImportFor::Mic => "a sound for the microphone",
            ImportFor::Snapshot => "a snapshot",
            ImportFor::Probe => "a probe's files",
            ImportFor::Skins => "skins",
        };
        self.post(&Event::ImportReport(Box::new(ImportReport::notes(vec![format!(
            "The {} takes {what} by their paths: its own dialogs (`pick`) and drops onto its window, not files handed \
             over by the page",
            self.host.app
        )]))));
    }

    /// Takes a row out of Home: a skin, a phone with all of it, a die of this ngfxe's cache, or an image from the list.
    fn remove(&mut self, key: &str) {
        match RowKey::parse(key) {
            RowKey::Skin(id) => self.remove_skin(id),
            RowKey::Phone(_) => self.remove_phone(key),
            RowKey::Image(_) if self.remove_die(key) => {}
            RowKey::Image(_) if !self.remove_own_image(key) => {}
            RowKey::Image(_) => {
                let windows = self.windows;
                self.recent.remove(key, windows);
                self.found
                    .images
                    .retain(|i| !(path_same(&i.path.display().to_string(), key, windows) && !i.from_cache));
                self.save_recent();
                self.library();
            }
        }
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Hello { protocol, macos, .. } => self.hello(protocol, macos),
            Command::Refresh => {
                self.start_scan();
                self.library();
            }
            Command::Import { purpose, .. } => self.import_by_path(purpose),
            Command::Remove { key } => self.remove(&key),
            Command::Reset { key } => self.reset(&key),
            Command::Export { key, without_history } => self.export(&key, !without_history),
            Command::ExportImage { key, name, snapshot } => self.export_image(&key, &name, snapshot.as_deref()),
            Command::MakeCard { from, mb } => self.make_card(from, mb),
            Command::InsertCard { key, from, replace } => self.insert_card(&key, from, replace),
            Command::TakeOutCard { key, replace } => self.take_out_card(&key, replace),
            Command::SaveCard { key, name } => self.save_card(&key, &name),
            Command::PickCardFiles => self.pick_card_files(),
            Command::CardAdd { key, folder } => self.card_add(&key, folder.as_ref()),
            Command::CardFolder { key, folder, name } => self.card_folder(&key, &folder, &name),
            Command::CardDelete { key, files, folders } => self.card_delete(&key, &files, &folders),
            Command::ReadCard { .. } | Command::WriteCard { .. } => {
                self.failed("Memory card: the desktop's core changes a card itself");
            }
            // a phone opened before the core knows its phones (a new core: the first scan under way) waits for it
            open @ Command::Open { .. } if !self.scanned && self.scanning => {
                self.open_after_scan.push_back((open, self.serving));
            }
            Command::Open {
                key,
                options,
                from,
                dsp,
                fast,
                left,
            } => self.open(&key, options, from, dsp.unwrap_or_default(), (fast, left)),
            Command::Phone(pc) => self.phone_command(&pc),
            Command::Display {
                display,
                scale,
                dim,
                margin,
                plain,
                strength,
            } => {
                let how = Drawing::asked(scale, dim, margin, plain, strength);
                self.display(display.unwrap_or_default(), how);
            }
            // the host plays the sound (`host_audio`): a worklet's port has nothing to carry
            Command::Audio => {}
            Command::WriteConfig { name, text } => self.write_config(&name, text),
            Command::CheckKeymap { text } => self.check_keymap(&text),
            Command::SkinOpen { package } => self.skin_open(&package),
            Command::SkinSave {
                package,
                manifest,
                files,
                copies,
            } => self.skin_save(&package, &manifest, (&files, &copies)),
            Command::SkinSaveCopy {
                from,
                manifest,
                replace,
                files,
                copies,
                ..
            } => self.skin_save_copy(&from, &manifest, replace, (&files, &copies)),
            Command::SkinNew { manifest, files } => self.skin_new(&manifest, &files),
            Command::SkinCheck { manifest, board } => self.skin_check(&manifest, board.as_deref()),
            Command::SkinImportSvg {
                manifest,
                view,
                svg,
                size,
                board,
            } => self.skin_import_svg((&manifest, &view, &svg), size, board.as_deref()),
            Command::SkinExportSvg { manifest, view, size } => self.skin_export_svg(&manifest, &view, size),
            Command::Probe { .. } => self.post(&Event::Probe(Box::new(ProbeResult {
                error: Some(PROBE.to_owned()),
                ..ProbeResult::default()
            }))),
            Command::Hash { path } => self.hash(path),
            // an imported skin's picture from the configuration folder's `skins/` (a built-in one's is beside the
            // page), checked against its manifest
            Command::SkinFile { id, file, draft } => self.skin_file(id, file, draft),
            // the person's skin library (`ngfxe_app_shell::skinedit`, both hosts' rules); a built-in skin's files for a
            // duplicate or an export come from the copy embedded with the page, never from bytes the page sends
            Command::SkinList => self.skin_library(),
            Command::SkinExport { package, .. } => self.skin_export(&package),
            Command::SkinDuplicate {
                from,
                id,
                title,
                replace,
                ..
            } => self.skin_duplicate(&from, &id, &title, replace),
            Command::SkinRename { package, title } => self.skin_rename(&package, &title),
            Command::SkinDraft {
                op: SkinDraftOp::Discard,
                id,
                ..
            } => self.skin_discard(&id),
            Command::SkinDraft {
                op: SkinDraftOp::Keep,
                id,
                package,
                manifest,
                editor,
                files,
                copies,
            } => self.skin_keep(
                &id,
                package.as_deref(),
                manifest.as_deref(),
                editor.as_deref(),
                (&files, &copies),
            ),
            Command::SkinDraft {
                op: SkinDraftOp::Read,
                id,
                ..
            } => self.skin_read_draft(&id),
            Command::Remember { key, options } => self.remember(&key, options),
            // the host's own camera and microphone, by name (`host_capture`)
            Command::LiveCamera { name } => self.live_camera(name),
            Command::LiveMic { name } => self.live_mic(name),
            // the page's camera frames: the host's camera feeds the phone itself
            Command::CameraFrame { .. } => {}
            // the words on the camera's card while the page asks for this computer's camera
            Command::CameraCard { lines } => {
                let _ = self.with_phone(|p, host| p.live(crate::driver::Live::Card(lines), host));
            }
            // the camera's own source chosen while the phone runs: the test card, or a picture read from its path
            Command::CameraSource { scene, path } => self.camera_source(&scene, &path),
            Command::WatchUses { on } => {
                let _ = self.with_phone(|p, host| p.live(crate::driver::Live::WatchUses(on), host));
            }
            Command::PreviewCamera { on } => {
                let _ = self.with_phone(|p, host| p.live(crate::driver::Live::Preview(on), host));
            }
            Command::ImageOffer {
                server,
                enabled,
                banner,
                change,
            } => self.image_offer(&server, enabled, banner, change.as_ref()),
            Command::FetchImage { id, replace } => self.fetch_image(&id, replace),
            Command::CancelImage { id } => self.images.premade.cancel(&id),
            // content comes by its paths here (a dialog, a drop): no bytes travel beside a command
            Command::Install { names, .. } => self.notice(Notice::error(format!(
                "{}: use Phone › Install content… or drop the files on the window",
                names.join(", ")
            ))),
            Command::Content { cmd } => self.content_command(cmd),
            Command::ReadPersonal { lists } => self.read_personal(&lists),
            Command::StopPersonal => self.stop_personal(),
            Command::DeleteFiles { files, folders } => self.delete_files(files, folders),
            Command::MakeFolder { folder, name } => self.make_folder(folder, name),
            Command::StopDelete => self.stop_delete(),
            Command::Synchronise { restart, air, over } => self.synchronise(restart, air, over),
            Command::StopSynchronise => self.stop_synchronise(),
            Command::Pick { what, folder } => self.pick(what, folder),
            Command::Drop { paths } => self.drop_paths(paths.into_iter().map(PathBuf::from).collect()),
            Command::DropInto { folder, card } => (self.drop_into, self.drop_on_card) = (folder, card),
            Command::OpenFolder { key } => self.open_folder(&key),
            Command::SaveSound { name } => self.save_sound(name),
            Command::SaveText { name, text } => self.save_text(name, text),
            Command::Devices => self.devices(),
            Command::Storage => self.storage(),
            Command::RemoveLeftovers => self.remove_leftovers(),
            Command::ClearData => self.clear_data(),
            Command::ClearCache => self.clear_cache(),
            Command::Dsp { dsp } => {
                if let Err(e) = ngfxe_app_shell::native::dspfile::save(&self.roots.config, &dsp.choice()) {
                    self.notice(Notice::error(format!("The DSP choice was not kept: {e}")));
                }
            }
            // the sound's queue: kept, and the output's from now
            Command::AudioQueue { ms, floor_ms, adaptive } => {
                self.audio_queue(ms, adaptive.unwrap_or(false));
                self.audio_floor(floor_ms.unwrap_or(ngfxe_app_proto::protocol::sound_ring::KEY_FLOOR_MS));
            }
            // the page's network: the desktop's phones reach the internet through this computer, never a gateway
            Command::Online { .. } => {}
            // the phones and their snapshots (`phones`)
            Command::MakePhone {
                image,
                name,
                options,
                dsp,
            } => self.make_phone(&image, &name, &options, dsp),
            Command::EditPhone { key, name, dsp } => self.edit_phone(&key, name, dsp),
            Command::CopyPhone { key, name, snapshot } => self.copy_phone(&key, &name, snapshot.as_deref()),
            Command::Snapshots { key } => self.snapshots(&key),
            Command::NameSnapshot { key, file, name } => self.name_snapshot(&key, &file, &name),
            Command::RemoveSnapshot { key, file } => self.remove_snapshot(&key, &file),
            // the firmware this ngfxe runs and builds: the factory's own table
            Command::Firmware => self.post(&Event::Firmware(Box::new(phones::support()))),
            // a firmware image built from the person's own package (`build`)
            Command::FirmwareFiles { paths } => {
                self.firmware_files(paths.into_iter().map(PathBuf::from).collect(), Copies::default());
            }
            Command::BuildImage { build, paths, variant } => self.build_image(&build, &paths, variant.as_deref()),
            Command::FirmwareVariants { build, paths } => self.firmware_variants(&build, &paths),
            Command::CancelBuild { build } => self.makings.stop(&build),
            Command::LetGoFirmware { paths } => self.makings.let_go(paths),
            // a phone's own files (`phone_files`)
            Command::OpenFiles { key } => self.open_files(&key),
            Command::RefreshFiles { key } => self.refresh_files(&key),
            Command::CloseFiles { key } => self.close_files(&key),
            // what the running phone sent (`received`)
            Command::ClearReceived { ids } => self.clear_received(&ids),
            // the headset beside it, which the virtual PC's module holds
            Command::Headset { cmd } => self.headset(cmd),
            Command::FileBytes { id, max, picture, .. } if received::is(&id) => self.received_bytes(id, max, picture),
            Command::SaveFiles { ids, .. } if ids.iter().any(|id| received::is(id)) => self.save_received(ids),
            Command::FileBytes { key, id, max, picture } => self.file_bytes(&key, id, max, picture),
            Command::SaveFiles { key, ids, personal } => self.save_files(&key, What::Files(ids, personal)),
            Command::ExportFiles {
                key,
                groups,
                prebuilt,
                drives,
                zip,
                personal,
            } => {
                let chosen = Chosen {
                    groups,
                    prebuilt,
                    drives,
                    personal,
                };
                self.export_files(&key, What::Everything(chosen), zip);
            }
            Command::CancelFiles { key } => self.cancel_files(&key),
            // the host's window: the page's answer to `close_asked`, the phone stopped; and its close held while
            // the page finishes what a close would lose
            Command::CloseWindow => self.close_window(),
            Command::HoldClose { hold } => self.held.store(hold, std::sync::atomic::Ordering::Relaxed),
        }
    }

    fn hello(&mut self, protocol: u32, macos: bool) {
        if let Err(message) = envelope::check_hello(protocol) {
            self.post(&Event::Error { message });
            return;
        }
        self.keys.set_macos(macos);
        self.post(&Event::Ready {
            protocol: PROTOCOL,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            storage: self.roots.phones().display().to_string(),
            host: format!(
                "the {}: the core natively, on its own threads ({} build)",
                self.host.app,
                if cfg!(debug_assertions) {
                    "a debug"
                } else {
                    "an optimised"
                }
            ),
            // a phone's files where the program has a helper to read them
            capabilities: self
                .host
                .capabilities
                .iter()
                .copied()
                .filter(|c| *c != Capability::PhoneFiles || self.files.here())
                .collect(),
            // the launcher's DSP choice (`dsp.toml`: the two it offers)
            dsp: Some(match ngfxe_app_shell::native::dspfile::read(&self.roots.config) {
                ngfxe_emu_proto::options::DspChoice::Lle => DspMode::Lle,
                _ => DspMode::Hle,
            }),
            // the sound's queue (`audio.toml`: off unless chosen)
            audio_queue: Some(ngfxe_app_shell::native::audiofile::read(&self.roots.config)),
            audio_adaptive: Some(ngfxe_app_shell::native::audiofile::read_adaptive(&self.roots.config)),
            unavailable: Vec::new(),
            resume: self.left_phone(),
        });
        // an installed skin package a built-in one hides: kept, and said, with the way to show it
        for line in ngfxe_app_shell::skin::hidden(&self.skins) {
            self.notice(Notice::info(line));
        }
        // the command line's image: listed as Import flash image… lists one (by its path)
        if let Some(img) = self.image.take() {
            self.recent.add(&super::image_key(&img), self.windows);
            self.save_recent();
        }
        // the key map: the configuration folder's, as the web reads it; the web's built-in one where there is none, and
        // that with a person's own lines for one that an earlier version wrote
        let text = std::fs::read(&self.keymap_path).map_or_else(
            |_| keymap::web_default_text(),
            |b| keymap::kept(String::from_utf8_lossy(&b).into_owned()),
        );
        self.use_keymap(text, None);
        self.start_scan();
        self.library();
        self.skin_library();
        self.builds_so_far();
    }

    fn keymap_place(&self) -> String {
        match (self.keymap_path.file_name(), self.keymap_path.parent()) {
            (Some(n), Some(d)) => format!("{}, in {}", n.to_string_lossy(), d.display()),
            _ => self.keymap_path.display().to_string(),
        }
    }

    /// Key-map text read as the web reads it and used when it has no error (the shell's `Keys::read`, both hosts'
    /// rule): a running phone takes the new map; the page gets the text and the bindings either way.
    fn use_keymap(&mut self, text: String, targets: Option<&Targets>) {
        let place = self.keymap_place();
        let read = self.keys.read(text.clone(), targets, &place);
        if let Some(map) = read.map {
            let _ = self.with_phone(|p, host| p.command(PhoneCmd::SetMap(map), host));
        }
        self.post(&Event::Config {
            name: KEYMAP_FILE.to_owned(),
            text: Some(text),
        });
        self.post(&Event::Keys(Box::new(read.bindings)));
    }

    fn check_keymap(&self, text: &str) {
        let targets = self.phone.as_ref().map(|p| p.face().targets());
        let b = self.keys.check(text, targets.as_ref(), &self.keymap_place());
        self.post(&Event::KeymapChecked(Box::new(b)));
    }

    /// A skin opened for the page's editor (`Command::SkinOpen`, both hosts' rule): its manifest's canonical text and
    /// its files, from the imported skins this core read, or its failure.
    fn skin_open(&self, id: &str) {
        match ngfxe_app_shell::skinedit::opened(id, &self.skins.packages) {
            Ok(o) => self.post(&Event::SkinDoc {
                package: id.to_owned(),
                manifest: o.manifest,
                files: o.files,
                builtin: o.builtin,
            }),
            Err(message) => self.failed(message),
        }
    }

    /// A manifest checked for the page's editor (`Command::SkinCheck`, both hosts' rule): its findings and its views'
    /// rows against `board`'s face, else the running phone's board's, or its failure.
    fn skin_check(&self, manifest: &str, board: Option<&str>) {
        match ngfxe_app_shell::skincheck::checked(manifest, board, self.running_board.as_deref()) {
            Ok(c) => self.post(&Event::SkinChecked(Box::new(c))),
            Err(message) => self.failed(message),
        }
    }

    /// Outlines imported from an SVG drawing into a view of a manifest for the page's editor (`Command::SkinImportSvg`,
    /// both hosts' rule): the manifest as the import leaves it and its report, names held to `board`'s face, else the
    /// running phone's board's, or its failure.
    fn skin_import_svg(&self, (manifest, view, svg): (&str, &str, &str), size: [u16; 2], board: Option<&str>) {
        let running = self.running_board.as_deref();
        match ngfxe_app_shell::skinsvg::imported(manifest, view, svg, size, board, running) {
            Ok(i) => self.post(&Event::SkinSvgImported(Box::new(i))),
            Err(message) => self.failed(message),
        }
    }

    /// A view's outlines of a manifest exported as an SVG drawing for the page's editor (`Command::SkinExportSvg`).
    fn skin_export_svg(&self, manifest: &str, view: &str, size: [u16; 2]) {
        match ngfxe_app_shell::skinsvg::exported(manifest, view, size) {
            Ok(e) => self.post(&Event::SkinSvgExported(Box::new(e))),
            Err(message) => self.failed(message),
        }
    }

    fn write_config(&mut self, name: &str, text: String) {
        if name != KEYMAP_FILE {
            self.notice(Notice::error(format!(
                "{name}: not a configuration file of the {}",
                self.host.app
            )));
            return;
        }
        let path = self.keymap_path.clone();
        // the map of an earlier version stays beside the first one written over it
        let before = std::fs::read(&path).ok();
        let before = before.filter(|b| keymap::is_earlier(&String::from_utf8_lossy(b)));
        let aside = before.map_or(Ok(()), |b| write_atomic(&path.with_file_name(KEYMAP_BEFORE_FILE), &b));
        if let Err(e) = aside.and_then(|()| write_atomic(&path, text.as_bytes())) {
            self.notice(Notice::error(format!("{} NOT written: {e}", path.display())));
            return;
        }
        let targets = self.phone.as_ref().map(|p| p.face().targets());
        self.use_keymap(text, targets.as_ref());
    }

    fn save_recent(&self) {
        let _ = write_atomic(&self.roots.gui_toml(), self.recent.to_toml().as_bytes());
    }

    /// Takes the recent list's entries no phone ngfxe runs can take ([`Scanned::gone`]) off it, leaving the files;
    /// reported once in a notice naming them.
    fn forget_unusable(&mut self, gone: &[String]) {
        for p in gone {
            self.recent.remove(p, self.windows);
        }
        self.save_recent();
        let names: Vec<String> = gone.iter().map(|p| files::name_of(Path::new(p))).collect();
        self.notice(Notice::info(intake::removed_words(&names, intake::Kept::Listed)));
    }

    /// Identifies everything again, on a thread of its own (a scan running: once more after it).
    fn start_scan(&mut self) {
        if self.scanning {
            self.rescan = true;
            return;
        }
        self.scanning = true;
        let roots = self.roots.clone();
        let recent = self.recent.recent.clone();
        let defaults = self.recent.defaults.clone();
        let me = self.me.clone();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-identify".to_owned())
            .spawn(move || {
                let _ = me.send(In::Scanned(Box::new(scan(&roots, &recent, &defaults))));
            });
        if spawned.is_err() {
            self.scanning = false;
        }
    }

    /// The library's model (`ngfxe_app_shell::native::library`'s panels, the cards), whole.
    fn model(&self) -> Model {
        let (roots, windows) = (&self.roots, self.windows);
        let keys = self.found.keys();
        let mut m = Model {
            defaults: self.recent.defaults.clone(),
            busy: self.scanning,
            machine_behaviour: ngfxe_emu_session::MACHINE_BEHAVIOUR,
            sources: {
                let caches: Vec<String> = roots.caches.iter().map(|c| c.display().to_string()).collect();
                format!(
                    "Images: the recent list and the die caches ({}); phones kept in {}",
                    caches.join(", "),
                    roots.phones().display()
                )
            },
            ..Model::default()
        };
        for key in &keys {
            // its rows, and its face with the installed skin packages that fit the board, are both hosts'
            let panel = self.found.panel(roots, key, windows, &self.skins.packages);
            if let Some(img) = self.found.image(key, windows) {
                let dir = library::dir_of(roots, key, &img);
                let mut o = dir.options(&self.recent.defaults);
                if RowKey::parse(key).is_phone() {
                    o.keep_state = true;
                }
                if panel.kept
                    && let Some(b) = self.behaviours.get(&dir.slug())
                {
                    m.kept_behaviours.push((key.clone(), *b));
                }
                m.options.push((key.clone(), o));
            }
            m.panels.push((key.clone(), panel));
        }
        // every phone folder is a phone and every image a flash image; each phone's panel and options by key where the
        // keys above do not list it
        let (phones, images) = ngfxe_app_shell::cards::cards(&self.folders, &self.facts);
        for f in &self.folders {
            let key = f.key();
            if keys.contains(&key) {
                continue;
            }
            let image = f.image(&self.facts);
            if f.machine(&self.facts).is_some() {
                // the panel of the image it runs, over its own folder
                let mut panel = match image {
                    Some(i) => self.found.panel(roots, &i.key, windows, &self.skins.packages),
                    None => self.found.panel(roots, &key, windows, &self.skins.packages),
                };
                panel.kept = f.die.is_some();
                panel.has_folder = true;
                m.panels.push((key.clone(), panel));
            }
            if f.die.is_some()
                && let Some(b) = self.behaviours.get(&f.slug)
            {
                m.kept_behaviours.push((key.clone(), *b));
            }
            // read from its folder now, as the keys' above are (the last look's where the file does not read): the core
            // may have kept others since that look, and a close lists the library before its new one is done
            let mut o = PhoneDir::of(roots, &f.slug).options(&f.options);
            // a phone whose die is the only copy of its firmware keeps it, whatever its options say
            o.keep_state |= image.is_none();
            m.options.push((key, o));
        }
        m.used = phones::size_of(&roots.phones())
            + images
                .iter()
                .filter(|i| !matches!(i.source, ngfxe_app_proto::library::ImageSource::File))
                .map(|i| i.size)
                .sum::<u64>();
        m.phones = phones;
        m.images = images;
        m
    }

    fn library(&self) {
        self.post(&Event::Library(Box::new(self.model())));
    }

    fn reset(&mut self, key: &str) {
        if let Some(dir) = self.dir_for(key) {
            if let Err(e) = dir.reset() {
                self.notice(Notice::error(e));
            }
            // which machine behaviour wrote it goes with the state
            let _ = std::fs::remove_file(dir.path.join(kept::FILE));
            self.behaviours.remove(&dir.slug());
        }
        self.library();
    }

    fn remember(&mut self, key: &str, options: PhoneOptions) {
        if let Some(dir) = self.dir_for(key)
            && dir.path.is_dir()
            && let Err(e) = dir.save_options(&options)
        {
            // the phone named: the page ends that phone's Save as not kept, and no other
            self.notice(Notice::options_not_kept(key, e));
        }
        self.recent.defaults = options;
        self.save_recent();
    }

    fn hash(&self, path: String) {
        let e = match std::fs::read(&path) {
            Ok(b) => Event::Hash {
                path,
                size: Some(b.len() as u64),
                sha256: Some(ngfxe_digest::sha256_hex(&b).to_string()),
                error: None,
            },
            Err(e) => Event::Hash {
                path,
                size: None,
                sha256: None,
                error: Some(e.to_string()),
            },
        };
        self.post(&e);
    }

    /// Display `n`: each `display` is a canvas attached anew (drawn by the page's transport): the picture is sent again
    /// and its size reported.
    fn display(&mut self, n: u8, how: Drawing) {
        let mut d = Display::new(how);
        let (powered, light) = self.services.light;
        d.screen.light(powered, light);
        if let Some(p) = &self.phone {
            d.screen.opening(p.face(), n);
        }
        self.services.displays.insert(n, d);
        // the running phone's picture and light now, not at its next change
        let _ = self.with_phone(|p, host| p.refresh(host));
        self.services.redraw();
        let outlet = Arc::clone(&self.services.outlet);
        if let Some(d) = self.services.displays.get_mut(&n) {
            d.tell(n, outlet.as_ref());
        }
    }

    /// The displays show a phone of this face opening, each screen blank at its size, or none.
    fn display_blank(&mut self, face: Option<&Face>) {
        for (n, d) in &mut self.services.displays {
            match face {
                Some(face) => d.screen.opening(face, *n),
                None => d.screen.blank(0, 0),
            }
        }
        self.services.redraw();
    }

    fn phone_command(&mut self, pc: &PhoneCommand) {
        let Some(face) = self.phone.as_ref().map(|p| p.face().clone()) else {
            // keys with no phone go nowhere, as a window's keys do
            if !matches!(
                pc,
                PhoneCommand::Key { .. } | PhoneCommand::FocusLost | PhoneCommand::Press { .. }
            ) {
                self.notice(Notice::error("No phone is running"));
            }
            return;
        };
        // a snapshot's name, kept beside it once it is written
        if let PhoneCommand::SaveSnapshot { name } = pc {
            let _ = self.with_phone(|p, _| p.name_next_snapshot(name.clone()));
        }
        match pc.to_cmd(&face) {
            Ok(PhoneCmd::LoadSnapshot(path)) => self.load_snapshot(path),
            Ok(PhoneCmd::Close) => self.close(),
            Ok(c) => {
                let _ = self.with_phone(|p, host| p.command(c, host));
                // a phone that waited (paused) may run again now
                self.pace = Pace::Run;
            }
            Err(why) => self.notice(Notice::error(why)),
        }
    }

    fn load_snapshot(&mut self, path: Option<String>) {
        let Some(path) = path.or_else(|| self.phone.as_ref()?.newest_snapshot().map(str::to_owned)) else {
            self.notice(Notice::error("No snapshot yet"));
            return;
        };
        // the keeper may still be writing it: what it was given before now goes first
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        match std::fs::read(&path) {
            Ok(b) => {
                let refused = self.with_phone(|p, host| p.load(&path, b, host)).flatten();
                self.pace = Pace::Run;
                if let Some(e) = refused {
                    self.snapshot_not_loaded(e, &path);
                }
            }
            Err(e) => self.notice(Notice::error(format!("Snapshot not loaded: {path}: {e}"))),
        }
    }

    /// The shell's window was asked to close: while a phone runs the page asks as its Stop asks, and while it holds the
    /// close it answers once done; with neither (the phone stopped meanwhile, the hold released) the window closes.
    fn close_asked(&mut self) {
        if self.phone.is_some() || self.held.load(std::sync::atomic::Ordering::Relaxed) {
            self.post(&Event::CloseAsked);
        } else {
            self.window.close();
        }
    }

    /// The page's `close_window`: a phone that still runs closed as `close` closes it, then the shell's window.
    fn close_window(&mut self) {
        if self.phone.is_some() {
            self.close();
        }
        self.window.close();
    }

    /// The phone closed (the page's `close`): its session ended, its files written, then the launcher's model again,
    /// which tells the page they are on disk.
    fn close(&mut self) {
        self.end_phone();
        // whether its last state was kept is said before it goes
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        self.look_kept();
        self.phone = None;
        // no more snapshots of this session: the image it ran from stays kept for those it has, where it went meanwhile
        self.images.kept.closed();
        self.running_board = None;
        self.running.store(false, std::sync::atomic::Ordering::Relaxed);
        self.services.pc = None;
        self.services.live.close_devices();
        self.pace = Pace::Wait;
        self.display_blank(None);
        // its folder changed (its memory, its record's last start, its snapshots): the cards are read again
        self.start_scan();
        self.library();
    }

    /// What became of the files the keeper was given, said where one was refused.
    fn look_kept(&mut self) {
        let _ = self.with_phone(|p, host| p.look_kept(host));
    }

    /// The phone's session ended, once it has finished what it writes.
    fn end_phone(&mut self) {
        let _ = self.with_phone(|p, host| {
            p.settle(host);
            p.close(host);
        });
    }

    /// The program goes out of sight, and the system may end it at any time from now on without a word: the sound's stream,
    /// the camera and the microphone given back, the phone stopped, its state and its moment on the disk. The thread waits
    /// then without waking up. Whether all of the phone is on the disk.
    fn leave(&mut self) -> bool {
        if self.away.is_some() {
            return true;
        }
        self.services.live.close_devices();
        let ran = self.with_phone(|p, host| p.leave(host)) == Some(true);
        let sound = self.services.audio.take().is_some();
        self.away = Some(Away {
            ran,
            sound,
            waiting: Vec::new(),
        });
        self.pace = Pace::Wait;
        let mut kept = self.services.keeper.flush(KEEPER_WAIT);
        self.look_kept();
        kept &= self.with_phone(|p, _| p.all_kept()) != Some(false);
        let moment = self.with_phone(|p, host| p.leave_moment(host)) == Some(true);
        if moment && let Some(m) = &self.services.moments {
            kept &= m.wait(KEEPER_WAIT) && m.refused().is_none();
        }
        kept
    }

    /// The program is in sight again: the phone goes on where it stopped, with its sound and its devices, and what the page
    /// sent meanwhile is done.
    fn back(&mut self) {
        let Some(away) = self.away.take() else {
            return;
        };
        if away.sound {
            self.start_audio();
        }
        self.live_open();
        if away.ran {
            let _ = self.with_phone(|p, host| p.back(host));
            self.pace = Pace::Run;
        }
        self.files_back();
        for json in away.waiting {
            self.envelope(&json);
        }
    }

    /// The core ends (the window closes): the running phone closed as a close does. One left out of sight is on the disk as
    /// it is, with the moment the next core goes on from.
    fn shut(&mut self) {
        if self.away.is_some() {
            self.phone = None;
            self.running.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        if self.phone.is_some() {
            self.end_phone();
            self.phone = None;
            self.running_board = None;
            self.running.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        self.services.pc = None;
        self.services.live.close_devices();
        let _ = self.services.keeper.flush(KEEPER_WAIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sleep lasts as long as it is asked, a word ends it at once, and a wait without a limit ends with a word alone.
    #[test]
    fn a_word_ends_a_sleep_and_nothing_else_does() {
        let (tx, rx) = std::sync::mpsc::channel();
        let t = Instant::now();
        let left = Duration::from_millis(20);
        while t.elapsed() < left {
            assert_eq!(nap(&rx, left - t.elapsed()), Err(RecvTimeoutError::Timeout));
        }
        let long = Duration::from_secs(60);
        std::thread::scope(|s| {
            for say in [1, 2] {
                let tx = tx.clone();
                s.spawn(move || {
                    std::thread::sleep(Duration::from_millis(20));
                    tx.send(say).unwrap();
                });
                let t = Instant::now();
                let word = if say == 1 {
                    loop {
                        match nap(&rx, long) {
                            Err(RecvTimeoutError::Timeout) => {}
                            r => break r,
                        }
                    }
                } else {
                    wait(&rx, None)
                };
                assert_eq!(word, Ok(say));
                assert!(t.elapsed() < long / 2, "{:?}", t.elapsed());
            }
        });
        drop(tx);
        assert_eq!(wait(&rx, None), Err(RecvTimeoutError::Disconnected));
    }

    use ngfxe_emu_proto::api::ReplayHeader;
    use ngfxe_emu_proto::encode_replay_header;
    use ngfxe_emu_proto::options::SessionOptions;
    use ngfxe_testkit::scratch::TempDir;

    /// Only a phone folder's `machine.txt` says which machine behaviour its kept state was written under, as in the web
    /// core: a folder without one is unrecorded, whatever its replay logs' headers name.
    #[test]
    fn a_folder_without_its_machine_file_is_unrecorded_whatever_its_replay_logs_name() {
        let scratch = TempDir::new("core-thread-behaviour").unwrap();
        let dir = PhoneDir::new(scratch.path().join("phone"));
        let log = dir.replays().join("1");
        std::fs::create_dir_all(&log).unwrap();
        let header = ReplayHeader {
            headset_jack: false,
            options: SessionOptions::default(),
            start_media: Vec::new(),
            rtc: None,
            blobs: Vec::new(),
            machine_behaviour: Some(3),
        };
        write_atomic(&log.join("session.ngrl"), &encode_replay_header(&header).unwrap()).unwrap();
        assert_eq!(other_behaviour(&dir, |b| b == 4), Some(kept::UNRECORDED));
        write_atomic(&dir.path.join(kept::FILE), kept::text(3, false).as_bytes()).unwrap();
        assert_eq!(other_behaviour(&dir, |b| b == 4), Some(3), "an older ngfxe's");
        assert_eq!(other_behaviour(&dir, |b| b == 3), None, "this core's own");
    }
}
