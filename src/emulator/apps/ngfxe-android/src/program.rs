// SPDX-License-Identifier: MPL-2.0

//! The process's core: one at a time, for the page that asked for it.

use std::io::{PipeReader, PipeWriter};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use ngfxe_app_driver::native::devices::Devices;
use ngfxe_app_driver::native::files_helper::Starter;
use ngfxe_app_driver::native::{
    BLOB_TAG, BuildProgress, Dialogs, HostKind, ImageDefaults, Makings, NativeCore, Options, Outlet, Roots, Trust,
    clear_unpacked,
};
use ngfxe_update::net::Api;
use ngfxe_update::{ByBrowser, Status, Timing, Updater, release_version};

use crate::helper::Helpers;
use crate::{Cameras, Pickers, Pictures, Sensors, Yuv};

/// The app's file in a release.
const FILE: &str = "ngfxe-android.apk";

/// How often a running phone's moment is kept: Android ends a program in sight without a word when its web view is
/// updated, and this much of a phone's time is lost then at most.
const MOMENT_EVERY: Duration = Duration::from_secs(30);

/// How long the core of a page that is gone has for its phone's state and moment before the next one starts.
const LEAVE: Duration = Duration::from_millis(1500);

/// How lately the phone made a sound that counts as one just now.
const JUST_NOW: Duration = Duration::from_millis(500);

/// The longest event that goes to the page as text, bytes: a longer one goes as bytes, which this way carries faster.
const TEXT_MAX: usize = 32 << 10;

/// The app's shell, as the core's threads speak to it. Every word names its page: the shell drops an earlier one's.
pub trait Shell: Send + Sync + 'static {
    /// An event's envelope, as text.
    fn event(&self, page: i32, envelope: &str);
    /// A message of bytes: an event with its file beside, or a long event's envelope.
    fn bytes(&self, page: i32, message: &[u8]);
    /// A picture waits to be taken ([`Program::picture`]).
    fn picture(&self, page: i32);
    /// Asks the person with Android's own picker, and answers with [`Program::answered`], whatever becomes of it. `what`:
    /// a `file`, `files`, a `folder`'s files, a place to `save` a file of this `name`, or a folder to put files `into`.
    fn ask(&self, id: i32, what: &str, name: &str);
    /// Takes what the core wrote at `path` to where the person said in the picker that gave it: where that is, in their
    /// words. It takes as long as the copy does.
    ///
    /// # Errors
    /// Why it did not get there, in the person's words.
    fn written(&self, path: &Path) -> Result<String, String>;
    /// A file of the page's, by its path beside the page (`/skins/<id>/<file>`): its bytes, or `None`.
    fn page_file(&self, path: &str) -> Option<Vec<u8>>;
    /// Whether a newer version is out, to the page shown: `ngfxe_update::Status` as JSON.
    fn update(&self, status: &str);
    /// Opens a page or a file on the web in the person's browser.
    ///
    /// # Errors
    /// Why not, in the person's words.
    fn browse(&self, url: &str) -> Result<(), String>;
    /// Starts the files helper `number`, in a process that does nothing else: it reads what it is asked from `asks` and
    /// answers into `answers`. It never waits for it.
    ///
    /// # Errors
    /// Why there is none, in the person's words.
    fn help(&self, number: i32, asks: PipeReader, answers: PipeWriter) -> Result<(), String>;
    /// The helper `number` is needed no more: its process is ended, whatever it does.
    fn help_over(&self, number: i32);
    /// Nothing comes to where the person said, for the path the picker gave: what was made there for it is taken away. It
    /// never waits.
    fn dropped(&self, path: &Path);
    /// A flash image is being made, which goes on when the page is gone: its name for people, and how it stands (what is
    /// being done, `done` parts of `of`).
    fn making(&self, image: &str, stage: &str, done: i32, of: i32);
    /// It is over: it is there, or why not, in the person's words; `None`: it was stopped.
    fn made(&self, image: &str, how: Option<Result<(), &str>>);
    /// Shows a phone's folder in the device's own Files app.
    fn open(&self, folder: &Path);
    /// Puts a screenshot among the device's pictures: where it is, in the person's words.
    ///
    /// # Errors
    /// Why it is not there, in the person's words.
    fn shot(&self, name: &str, png: &[u8]) -> Result<String, String>;
}

/// What a core starts with.
#[derive(Clone, Debug)]
pub struct Start {
    /// The app's own folder: the phones, the settings and the die caches.
    pub files: PathBuf,
    /// The built-in sounds of this version, unpacked.
    pub sounds: PathBuf,
    /// An image listed at the start.
    pub image: Option<PathBuf>,
    /// Sound through the device (false: silent).
    pub sound: bool,
}

/// The way from one page's core to the shell.
struct ToPage {
    page: i32,
    shell: Arc<dyn Shell>,
    pictures: Arc<Mutex<Pictures>>,
}

impl Outlet for ToPage {
    fn event(&self, envelope: String) {
        if envelope.len() > TEXT_MAX {
            self.shell.bytes(self.page, envelope.as_bytes());
        } else {
            self.shell.event(self.page, &envelope);
        }
    }

    fn frame(&self, message: Vec<u8>) {
        if message.first() == Some(&BLOB_TAG) {
            self.shell.bytes(self.page, &message);
        } else if held(&self.pictures).put(message) {
            self.shell.picture(self.page);
        }
    }
}

/// The core of one page.
struct Running {
    page: i32,
    core: NativeCore,
    pictures: Arc<Mutex<Pictures>>,
    /// The page has said its first word.
    heard: bool,
}

impl Running {
    /// Ends it, its phone's state and moment kept for the next.
    fn end(self) {
        let _ = self.core.leave(LEAVE);
        self.core.stop();
    }
}

#[derive(Default)]
struct Now {
    running: Option<Running>,
    /// The app is out of sight.
    away: bool,
    /// The phone is not heard ([`Program::hush`]).
    hushed: bool,
    /// Files another app gave, until a page is there to be told of them ([`Program::shared`]).
    shared: Vec<PathBuf>,
}

impl Now {
    /// Those files go to the core of the page that has spoken.
    fn hand_over(&mut self) {
        if let Some(r) = self.running.as_ref().filter(|r| r.heard)
            && !self.shared.is_empty()
        {
            r.core.dropped(&std::mem::take(&mut self.shared));
        }
    }
}

/// The program: its core, and whether the app is in sight.
pub struct Program {
    shell: Arc<dyn Shell>,
    /// Held while a core ends and the next one starts, so that never two have the phones' folder.
    starting: Mutex<()>,
    now: Mutex<Now>,
    /// What HTTPS is trusted by; the system's store until the shell says (it finds none on Android).
    trust: Mutex<Trust>,
    pickers: Arc<Pickers>,
    cameras: Arc<Cameras>,
    /// What reads the phones' files.
    helpers: Arc<Helpers>,
    /// The look for newer versions, from the first core on: it needs the app's folder and what HTTPS is trusted by.
    updates: OnceLock<Updater>,
    /// The flash images being made, over every page's core; from the first one on, as it needs the app's folder.
    makings: OnceLock<Makings>,
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The parts of `packed`, each after its length; none where the last is cut short.
fn unpacked(mut packed: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut parts = Vec::new();
    while !packed.is_empty() {
        let (len, rest) = packed.split_first_chunk::<4>()?;
        let (part, rest) = rest.split_at_checked(usize::try_from(u32::from_be_bytes(*len)).ok()?)?;
        parts.push(part.to_vec());
        packed = rest;
    }
    Some(parts)
}

/// Where firmware packages are unpacked while they are read: in the app's cache, which Android keeps beside its `files`.
/// In memory they take more than a small device spares.
fn unpack_in(files: &Path) -> PathBuf {
    files.with_file_name("cache").join("unpacking")
}

impl Program {
    /// No core yet.
    #[must_use]
    pub fn new(shell: Arc<dyn Shell>, sensors: Arc<dyn Sensors>) -> Program {
        Program {
            pickers: Arc::new(Pickers::new(Arc::clone(&shell))),
            cameras: Arc::new(Cameras::new(sensors)),
            helpers: Arc::new(Helpers::new(Arc::clone(&shell))),
            shell,
            starting: Mutex::new(()),
            now: Mutex::new(Now::default()),
            trust: Mutex::new(Trust::System),
            updates: OnceLock::new(),
            makings: OnceLock::new(),
        }
    }

    /// The certificates the cores started from now on trust servers by: each one's length in four bytes, the highest
    /// first, then the certificate (DER). Or why there are none.
    pub fn trust(&self, packed: Result<&[u8], &str>) {
        let list = packed
            .map_err(str::to_owned)
            .and_then(|p| unpacked(p).map(Arc::new).ok_or_else(|| "a list cut short".to_owned()));
        *held(&self.trust) = Trust::Given(list);
    }

    /// Starts a core for `page`, after the earlier page's has ended with its phone's state and moment kept. It takes as
    /// long as that does: not for the app's main thread.
    ///
    /// # Errors
    /// The core did not start, and why ([`NativeCore::start`]).
    pub fn start(&self, page: i32, start: &Start) -> Result<(), String> {
        let _one = held(&self.starting);
        let earlier = held(&self.now).running.take();
        if let Some(r) = earlier {
            r.end();
        }
        self.updates.get_or_init(|| self.look(&start.files));
        let pictures = Arc::new(Mutex::new(Pictures::default()));
        let to_page = ToPage {
            page,
            shell: Arc::clone(&self.shell),
            pictures: Arc::clone(&pictures),
        };
        let shell = Arc::clone(&self.shell);
        let options = Options {
            host: HostKind::ANDROID,
            page_file: Some(Arc::new(move |path| shell.page_file(path))),
            images: ImageDefaults::ngfxe(),
            image: start.image.clone(),
            sounds: Some(start.sounds.clone()),
            resume: Some(MOMENT_EVERY),
            trust: held(&self.trust).clone(),
            dialogs: Arc::clone(&self.pickers) as Arc<dyn Dialogs>,
            owns_picks: true,
            devices: Arc::clone(&self.cameras) as Arc<dyn Devices>,
            files: Some(Arc::clone(&self.helpers) as Arc<dyn Starter>),
            makings: self.makings.get_or_init(|| self.makings(&start.files)).clone(),
            unpack_in: Some(unpack_in(&start.files)),
            stretches_sound: true,
            ..Options::new(Roots::under(&start.files), start.sound)
        };
        let core = NativeCore::start(options, Arc::new(to_page))?;
        let mut now = held(&self.now);
        core.hush(now.hushed);
        if now.away {
            // the app went out of sight meanwhile
            let _ = core.leave(LEAVE);
        }
        now.running = Some(Running {
            page,
            core,
            pictures,
            heard: false,
        });
        Ok(())
    }

    /// The flash images made from now on, each told to the shell, and noted in the app's folder while it is made: Android
    /// ends a program without a word.
    fn makings(&self, files: &Path) -> Makings {
        // once a process, before its first build: what an ended one may have left
        clear_unpacked(&unpack_in(files));
        let shell = Arc::clone(&self.shell);
        let hears = move |image: &str, at: &BuildProgress| match at {
            BuildProgress::Running { stage, done, of } => {
                let parts = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
                shell.making(image, stage, parts(*done), parts(*of));
            }
            BuildProgress::Done { .. } => shell.made(image, Some(Ok(()))),
            BuildProgress::Failed { why } => shell.made(image, Some(Err(why))),
            BuildProgress::Cancelled => shell.made(image, None),
        };
        Makings::heard_by(hears, files.join("making.txt"))
    }

    /// Stops every flash image being made, as a person's *Cancel* on the page does.
    pub fn cancel_making(&self) {
        if let Some(m) = self.makings.get() {
            m.cancel();
        }
    }

    /// Looks for newer versions from now on. A page that asked before this is told.
    fn look(&self, files: &Path) -> Updater {
        let way = ByBrowser {
            asset: FILE.to_owned(),
            config: Roots::under(files).config,
            trust: held(&self.trust).clone(),
            open: {
                let shell = Arc::clone(&self.shell);
                Box::new(move |url| shell.browse(url))
            },
        };
        let shell = Arc::clone(&self.shell);
        let tell = move |s: &Status| {
            if let Ok(json) = serde_json::to_string(s) {
                shell.update(&json);
            }
        };
        let u = Updater::by_browser(
            way,
            release_version(),
            Api::from_env(),
            Timing::default(),
            Box::new(tell.clone()),
        );
        tell(&u.status());
        u
    }

    /// What the page asks of the updates (`ngfxe_update::Ask` as JSON; empty: how they stand): how they stand after it,
    /// as [`Shell::update`] has it, `null` before the first core.
    ///
    /// # Errors
    /// Why it could not be, in the person's words.
    pub fn updates(&self, ask: &str) -> Result<String, String> {
        let Some(u) = self.updates.get() else {
            return Ok("null".to_owned());
        };
        if !ask.is_empty() {
            u.act(serde_json::from_str(ask).map_err(|e| e.to_string())?)?;
        }
        serde_json::to_string(&u.status()).map_err(|e| e.to_string())
    }

    /// `page`'s core, while it is the one that runs.
    fn of<T>(&self, page: i32, f: impl FnOnce(&Running) -> T) -> Option<T> {
        held(&self.now).running.as_ref().filter(|r| r.page == page).map(f)
    }

    /// An envelope of `page`'s, to its core. One of an earlier page is dropped.
    pub fn post(&self, page: i32, envelope: String) {
        let mut now = held(&self.now);
        if let Some(r) = now.running.as_mut().filter(|r| r.page == page) {
            r.core.post(envelope);
            r.heard = true;
            now.hand_over();
        }
    }

    /// Files that another app opens with this one or shares to it, by their paths in the app's own folders, a line each:
    /// taken as what is dropped on the desktop app's window is, once the page is there.
    pub fn shared(&self, paths: &str) {
        let mut now = held(&self.now);
        now.shared.extend(paths.lines().map(PathBuf::from));
        now.hand_over();
    }

    /// The newest picture for `page`, where the one before is drawn.
    pub fn picture(&self, page: i32) -> Option<Vec<u8>> {
        self.of(page, |r| held(&r.pictures).take())?
    }

    /// `page` drew the picture it was given (or, `late`, has not said so for long): the next one, if it waits.
    pub fn drawn(&self, page: i32, late: bool) -> Option<Vec<u8>> {
        self.of(page, |r| {
            let mut p = held(&r.pictures);
            if late { p.unanswered() } else { p.drawn() }
        })?
    }

    /// The answer to the shell's question `id` ([`Shell::ask`]): the files' paths, a line each, copied into the app's own
    /// folders; for a place to write, the path to write at there. Empty: nothing was picked.
    pub fn answered(&self, id: i32, paths: &str) {
        self.pickers.answered(id, paths);
    }

    /// A picture of the device's camera `id` ([`Sensors::open`]).
    pub fn camera_picture(&self, id: i32, picture: &Yuv<'_>) {
        self.cameras.picture(id, picture);
    }

    /// The device's camera `id` does not open, or stopped: why, in the person's words.
    pub fn camera_failed(&self, id: i32, why: &str) {
        self.cameras.failed(id, why);
    }

    /// How far [`Shell::written`] is with `path`, while it is at it: the files that are where the person said, and their
    /// bytes. Whether it goes on.
    pub fn given(&self, path: &Path, files: u32, bytes: u64) -> bool {
        self.pickers.given(path, files, bytes)
    }

    /// Whether the phone made a sound just now, heard or hushed.
    pub fn sounding(&self) -> bool {
        held(&self.now)
            .running
            .as_ref()
            .is_some_and(|r| r.core.sounding(JUST_NOW))
    }

    /// The phone goes on unheard while `on`, over every page's core.
    pub fn hush(&self, on: bool) {
        let mut now = held(&self.now);
        now.hushed = on;
        if let Some(r) = &now.running {
            r.core.hush(on);
        }
    }

    /// The app goes out of sight: `true` once the phone's state and moment are kept, `false` where that takes longer
    /// than `limit` (it goes on).
    pub fn leave(&self, limit: Duration) -> bool {
        let mut now = held(&self.now);
        now.away = true;
        now.running.as_ref().is_none_or(|r| r.core.leave(limit))
    }

    /// The app is in sight again.
    pub fn back(&self) {
        let mut now = held(&self.now);
        now.away = false;
        if let Some(r) = &now.running {
            r.core.back();
        }
        if let Some(u) = self.updates.get() {
            u.awake();
        }
    }

    /// Ends the core, if one runs.
    pub fn stop(&self) {
        let _one = held(&self.starting);
        let earlier = held(&self.now).running.take();
        if let Some(r) = earlier {
            r.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::unpacked;

    #[test]
    fn a_packed_list_comes_apart_and_a_cut_one_is_none() {
        let two = [0, 0, 0, 3, 7, 8, 9, 0, 0, 0, 1, 5];
        assert_eq!(unpacked(&two), Some(vec![vec![7, 8, 9], vec![5]]));
        assert_eq!(unpacked(&[]), Some(Vec::new()));
        for cut in [1, 5, 8, 11] {
            assert_eq!(unpacked(&two[..cut]), None, "cut at {cut}");
        }
    }
}
