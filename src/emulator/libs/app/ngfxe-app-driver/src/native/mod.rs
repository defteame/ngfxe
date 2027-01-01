// SPDX-License-Identifier: MPL-2.0

//! The core natively (`docs/architecture/apps.md#the-desktop-app`): the same protocol and driver ([`crate::driver`]) as
//! the web core in its worker, on the desktop's own threads, storage and sound; the core of the desktop app
//! (`ngfxe-desktop`, the web app in the system's web view).
//!
//! - The wire: the protocol's envelopes as on the web (`{ protocol, command }` in, [`NativeCore::post`];
//!   `{ protocol, event }` out, [`Outlet::event`]), and the LCD's pictures as frame messages ([`frame_message`],
//!   [`Outlet::frame`]) that the page's transport draws. The sound never reaches the page: the host plays it (`cpal`,
//!   `audio`).
//! - The core thread ([`NativeCore::start`]) takes the page's commands and runs the phone a slice at a time
//!   ([`crate::driver::Phone::step`]), paced: it sleeps the Pacer's lead a millisecond at a time, checking the channel
//!   between, so a key waits no longer and a command wakes a waiting phone at once.
//! - The scan thread (one per refresh) identifies the images, the caches' dies and the kept phones
//!   ([`ngfxe_app_shell::native::library::scan`]); the phone never waits for it.
//! - The keeper (one per core, `keeper`) writes the phone folder's files off the core thread: the kept die, the SIM card
//!   and the clock together, all of them or none, and the driver's jobs.
//! - Storage is the shell's desktop folders ([`Roots`], `ngfxe_app_shell::native::folders`) and its launcher rows and
//!   panels (`ngfxe_app_shell::native::library`).
//!
//! The host's services, announced in `ready` ([`HostKind`], the desktop app's `Capability::DESKTOP`;
//! `docs/architecture/apps.md#one-ui-three-hosts`):
//!
//! - files by path: the window's own dialogs ([`Dialogs`], on their own thread) for every picker the page offers, and
//!   drops onto the window (`Command::Drop`): an image listed by path, a folder imported, a skin imported into the
//!   configuration folder's `skins/`, content installed on the running phone; *Export phone instance*'s zip written
//!   where the save dialog says;
//! - imported skins (`ngfxe_app_shell::native::skins`), their pictures sent as blob messages ([`blob_message`]);
//! - content install: the virtual PC's module (`ngfxe_app_model::content::module`) run natively, lent the phone's cable
//!   once a slice;
//! - a phone's own files, read and saved by a process of their own ([`files_helper`]), where the program names one
//!   ([`Options::files`]);
//! - the host's cameras and microphones (DirectShow, `cpal`; [`devices`]), chosen by name at start or while the phone
//!   runs;
//! - its window: a close asked while a phone runs, or while the page holds it (`hold_close`: a skin draft still to be
//!   kept), is the page's to answer ([`NativeCore::close_asked`], `Event::CloseAsked`); the page's `close_window`
//!   closes it ([`Window`]);
//! - the pre-built images (`ngfxe_app_shell::native::premade`: `registries.toml`, `NGFXE_IMAGE_SERVER`), the launcher's
//!   DSP choice (`ngfxe_app_shell::native::dspfile`: `dsp.toml`), a phone folder opened in the file manager.
//!
//! Services that need a machine are here (`audio`, `resample`, [`mic`], the keeper, a launch's inputs in `inputs`); the
//! rest are the shell's (`ngfxe_app_shell::native`). This native layer is the host boundary: it touches the files,
//! clocks and threads the portable modules must not.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the native layer is the desktop's host: its files, clocks and threads (module docs)"
)]

mod audio;
mod copies;
mod core_thread;
pub mod devices;
pub mod files_helper;
mod host;
mod inputs;
mod keeper;
mod makings;
pub mod mic;
mod output;
mod resample;
mod resume;
mod stretch;
mod threads;
mod unpacking;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

/// The desktop's binary messages, carried by the outlet beside the envelopes: the protocol's
/// (`ngfxe_app_proto::protocol::envelope::desktop`), for the shell that reads them.
pub use ngfxe_app_proto::protocol::envelope::desktop::{
    BLOB_TAG, blob_message, blob_parts, frame_display, frame_message,
};
use ngfxe_app_proto::protocol::envelope::{drop_json, event_json};
use ngfxe_app_proto::protocol::{Capability, Event};
pub use ngfxe_app_proto::support::BuildProgress;
pub use ngfxe_app_shell::native::folders::Roots;
/// The registries' defaults a host gives its core ([`Options::images`]): ngfxe's registry's address, its keys.
pub use ngfxe_app_shell::native::premade::Defaults as ImageDefaults;
/// Where the desktop program keeps what it writes (the host services' decision, used by the desktop app through this
/// layer, like its folders' `Roots`).
pub use ngfxe_host::portable;
/// The host's environment table and its readers, for the desktop program's own variables.
pub use ngfxe_host::roots;
/// Whose certificates HTTPS is trusted by ([`Options::trust`]).
pub use ngfxe_host_fetch::Trust;

use self::core_thread::In;
pub use self::makings::Makings;
pub use self::unpacking::clear as clear_unpacked;
pub use ngfxe_app_shell::native::dialogs::{Ask, Brought, Dialogs, NoDialogs, Pick};

/// The core thread's stack, bytes (the session's opening and the driver's slices are deep in an unoptimised build).
const CORE_STACK: usize = 8 << 20;

/// Where the core's words and pictures go (the shell's channel; a test's collector). Called from the core's threads.
pub trait Outlet: Send + Sync + 'static {
    /// An event, as its envelope's JSON (`{"protocol":3,"event":{…}}`: the protocol's `envelope::event_json`).
    fn event(&self, envelope: String);
    /// A binary message: a picture of the LCD ([`frame_message`]), or an event with its bytes beside
    /// ([`blob_message`]).
    fn frame(&self, message: Vec<u8>);
}

/// The shell's window, as the core closes it when the page answers a close the window asked
/// ([`NativeCore::close_asked`]) with the protocol's `close_window`, the person having stopped the phone.
pub trait Window: Send + Sync + 'static {
    /// Closes the host's window (the app then ends as a closed window ends it: the core stopped, the keeper's files
    /// written). Called on the core's thread; it must not wait for the window's.
    fn close(&self);
}

/// No window (a test, a host without one): a close closes nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoWindow;

impl Window for NoWindow {
    fn close(&self) {}
}

/// A file of the page the app carries, by its path beside the page (`/skins/<id>/<file>`): its bytes, or `None`.
pub type PageFile = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// The host a core runs in: what it offers its page, and how the core's words name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostKind {
    /// What `ready` announces.
    pub capabilities: &'static [Capability],
    /// The program, after "the".
    pub app: &'static str,
    /// The machine it runs on.
    pub device: &'static str,
    /// Its screenshots go among the device's pictures too ([`Dialogs::picture`]).
    pub pictures: bool,
}

impl HostKind {
    /// The desktop app.
    pub const DESKTOP: HostKind = HostKind {
        capabilities: Capability::DESKTOP,
        app: "desktop app",
        device: ngfxe_app_model::internet::THROUGH_HOST,
        pictures: false,
    };

    /// The Android app.
    pub const ANDROID: HostKind = HostKind {
        capabilities: Capability::ANDROID,
        app: "Android app",
        device: "this device",
        pictures: true,
    };
}

/// Which of the host's outputs a phone's sound goes to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SoundTo {
    /// The default one, followed as it changes.
    #[default]
    Default,
    /// The default one, opened and fed as ever and given zeros: an end-to-end test's, which nobody hears.
    Silence,
    /// The one of this name, as the audio system gives it, and no other.
    Named(String),
}

/// How a core starts.
#[derive(Clone)]
pub struct Options {
    /// The host it runs in.
    pub host: HostKind,
    /// Where the phones, the configuration and the die caches are.
    pub roots: Roots,
    /// Sound through the host's output (false: silent — tests, a host without a device).
    pub sound: bool,
    /// Where the machine is too slow for a phone, its sound is made longer, its pitch as it was, in place of torn: for a
    /// host whose machines often are. While it keeps up nothing is changed.
    pub stretches_sound: bool,
    /// The output that sound goes to.
    pub sound_to: SoundTo,
    /// The shell's own file dialogs ([`NoDialogs`]: none).
    pub dialogs: Arc<dyn Dialogs>,
    /// The host's cameras, and its system's word on them and on the microphones ([`devices::Computer`]: this computer's).
    pub devices: Arc<dyn devices::Devices>,
    /// The shell's window, closed when the page answers a close it asked ([`NoWindow`]: none).
    pub window: Arc<dyn Window>,
    /// Another key map file than the configuration folder's `keymap.ini` (the command line's `--keymap FILE`).
    pub keymap: Option<PathBuf>,
    /// An image the command line names (`ngfxe-desktop IMAGE`): listed at start as *Import flash image…* lists one.
    pub image: Option<PathBuf>,
    /// The registries' defaults (ngfxe's registry's address and the keys its index is held to): the desktop app's
    /// build's; none by default (a test host names its own server).
    pub images: ngfxe_app_shell::native::premade::Defaults,
    /// A file of the page the app carries, by its path beside the page (`/skins/<id>/<file>`): its built-in skins'
    /// shipped files, from which *Duplicate* copies one (the core takes no bytes from its page). None: built-in skins
    /// are not duplicated.
    pub page_file: Option<PageFile>,
    /// How a files helper is started: the desktop app's own program in a mode of its own ([`files_helper::Program`]).
    /// None: no phone's files are read.
    pub files: Option<Arc<dyn files_helper::Starter>>,
    /// The built-in sounds' folder, for a host whose program does not lie beside it (a library loaded by a program of
    /// the system's). None: the folder beside the program, else the repository's.
    pub sounds: Option<PathBuf>,
    /// How often the moment a running phone would be left in is kept (`ngfxe_app_shell::resume`), for a host whose system
    /// ends programs without asking: the phone goes on from it at the next start. None: a phone starts from its kept
    /// memory, as after its *Stop*.
    pub resume: Option<std::time::Duration>,
    /// What [`Options::dialogs`] answers with, and what [`NativeCore::dropped`] is given, are copies made for the app, not
    /// the person's own files: the core deletes each once it has read it, and an image, a picture or a sound taken in is
    /// kept in the data folder ([`Roots::images`], [`Roots::media`]) and goes with its row. Else it is used where it lies,
    /// and never deleted.
    pub owns_picks: bool,
    /// The folder a person's firmware packages are unpacked in while they are read and built from, for a host whose system
    /// ends a program for the memory it takes. Nothing stays there; the host clears it at its start all the same
    /// ([`clear_unpacked`]). None: they are unpacked in memory.
    pub unpack_in: Option<PathBuf>,
    /// The flash images being made, which outlive a page: a host that starts a core for each page gives all of them this
    /// same list.
    pub makings: Makings,
    /// Whose certificates HTTPS is trusted by: the system's store, or the list a host hands over whose system gives
    /// them another way.
    pub trust: Trust,
}

impl Options {
    /// A desktop app's core over `roots`: sound as `sound` says, no dialogs, the configuration's key map, no image named.
    #[must_use]
    pub fn new(roots: Roots, sound: bool) -> Options {
        Options {
            host: HostKind::DESKTOP,
            roots,
            sound,
            stretches_sound: false,
            sound_to: SoundTo::Default,
            dialogs: Arc::new(NoDialogs),
            devices: Arc::new(devices::Computer),
            window: Arc::new(NoWindow),
            keymap: None,
            image: None,
            images: ngfxe_app_shell::native::premade::Defaults::default(),
            page_file: None,
            files: None,
            sounds: None,
            resume: None,
            owns_picks: false,
            unpack_in: None,
            makings: Makings::default(),
            trust: Trust::System,
        }
    }
}

impl core::fmt::Debug for Options {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Options")
            .field("host", &self.host.app)
            .field("roots", &self.roots)
            .field("sound", &self.sound)
            .field("sound_to", &self.sound_to)
            .field("keymap", &self.keymap)
            .field("image", &self.image)
            .field("sounds", &self.sounds)
            .field("resume", &self.resume)
            .finish_non_exhaustive()
    }
}

/// The key of the library row an image named by its path is listed under (the recent list's: its path as given): what
/// the command line's image is started by (`?power=KEY`).
#[must_use]
pub fn image_key(path: &std::path::Path) -> String {
    path.display().to_string()
}

/// A core running natively: its thread, and the way to it.
pub struct NativeCore {
    tx: Sender<In>,
    thread: Option<JoinHandle<()>>,
    shared: Shared,
}

/// What the shell's threads read of the core's and tell it without waiting for its thread.
#[derive(Clone, Default)]
struct Shared {
    /// A phone is open on the core's thread (from its `open` to its close; false once the thread ended): what a close
    /// of the shell's window checks ([`NativeCore::close_asked`]).
    running: Arc<AtomicBool>,
    /// The page holds the window's close (`Command::HoldClose`: a skin draft still to be kept): a close asks the page
    /// even with no phone running.
    held: Arc<AtomicBool>,
    /// The phone's sound beside other programs'.
    beside: Arc<audio::Beside>,
}

impl NativeCore {
    /// Starts a core on its thread, speaking to `outlet`.
    ///
    /// # Errors
    /// The built-in sounds' folder is missing ([`Options::sounds`]): a phone without them runs otherwise than it does
    /// everywhere else, and says nothing of it. Or the host would not start a thread.
    pub fn start(options: Options, outlet: Arc<dyn Outlet>) -> Result<NativeCore, String> {
        let sounds = host::sounds_folder(options.sounds.as_deref())?;
        let (tx, rx) = mpsc::channel();
        let me = tx.clone();
        let shared = Shared::default();
        let its = shared.clone();
        let thread = std::thread::Builder::new()
            .name("ngfxe-core".to_owned())
            .stack_size(CORE_STACK)
            .spawn(move || {
                // a machine panic is reported to the page, as the web core reports one before its module traps: the
                // page shows it and may start a new core (a build that unwinds: `profile.desktop`)
                let out = Arc::clone(&outlet);
                let run = std::panic::AssertUnwindSafe(|| core_thread::run(options, sounds, outlet, &rx, me, &its));
                let ended = std::panic::catch_unwind(run);
                // whatever ended the thread, no phone runs on it any more
                its.running.store(false, Ordering::Relaxed);
                if let Err(p) = ended {
                    let message = p
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_owned())
                        .or_else(|| p.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "the core panicked".to_owned());
                    out.event(event_json(&Event::Panic { message }, None));
                }
            })
            .map_err(|e| format!("the core's thread did not start: {e}"))?;
        Ok(NativeCore {
            tx,
            thread: Some(thread),
            shared,
        })
    }

    /// A message from the page: an envelope's JSON (`{"protocol":3,"command":{…}}`). Answered on the outlet.
    pub fn post(&self, envelope: String) {
        let _ = self.tx.send(In::Envelope(envelope));
    }

    /// Files and folders dropped onto the shell's window: the protocol's `drop` with their paths, taken like the page's
    /// commands.
    pub fn dropped(&self, paths: &[PathBuf]) {
        let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        self.post(drop_json(&paths));
    }

    /// Files dragged over the shell's window (`None`: they left, or were dropped): the page is told what their drop
    /// would do (`Event::Drag`) for its drop overlay, since the shell's drop handling hides the page's drag events.
    pub fn dragging(&self, paths: Option<&[PathBuf]>) {
        let _ = self.tx.send(In::Drag(paths.map(<[PathBuf]>::to_vec)));
    }

    /// The shell's window was asked to close (its close button). `true` when a phone runs or the page holds the close
    /// (`hold_close`, until its skin draft is kept): the core asks the page (`Event::CloseAsked`), and the shell keeps
    /// its window open until the page's `close_window` closes it ([`Window::close`]). `false` otherwise, or once the
    /// core's thread has ended: the window closes at once (and the core ends, [`NativeCore::stop`]).
    #[must_use]
    pub fn close_asked(&self) -> bool {
        (self.shared.running.load(Ordering::Relaxed) || self.shared.held.load(Ordering::Relaxed))
            && self.tx.send(In::CloseAsked).is_ok()
    }

    /// The program goes out of sight, on a system that ends one there without a word: the running phone stopped, the sound,
    /// the camera and the microphone given back, and the phone's state and moment on the disk ([`Options::resume`]). `true`
    /// once all of it is, `false` where that takes longer than `limit` (it goes on) or the disk refuses it. The core does
    /// nothing then until [`NativeCore::back`], and what the page posts waits for it; stopped there, it leaves the phone as
    /// it is for the next one.
    #[must_use]
    pub fn leave(&self, limit: std::time::Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        self.tx.send(In::Leave(tx)).is_ok() && rx.recv_timeout(limit).unwrap_or(false)
    }

    /// The program is in sight again: the phone goes on where [`NativeCore::leave`] stopped it.
    pub fn back(&self) {
        let _ = self.tx.send(In::Back);
    }

    /// The phone is not heard while `on`, for a host whose system asks a program to give way to another's sound; it goes on
    /// all the same, and is heard from the next moment on when that is over. The next phone's too.
    pub fn hush(&self, on: bool) {
        self.shared.beside.hush(on);
    }

    /// Whether the phone made a sound within `last`, heard or not.
    #[must_use]
    pub fn sounding(&self, last: std::time::Duration) -> bool {
        self.shared.beside.sounded(std::time::Instant::now(), last)
    }

    /// Ends the core: its phone closed (its state kept), the keeper's files written, the thread joined.
    pub fn stop(mut self) {
        self.end();
    }

    fn end(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = self.tx.send(In::Stop);
            let _ = t.join();
        }
    }
}

impl Drop for NativeCore {
    fn drop(&mut self) {
        self.end();
    }
}
