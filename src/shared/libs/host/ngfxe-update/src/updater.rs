// SPDX-License-Identifier: MPL-2.0

//! The update as a program runs it: the check at its start and once a day after, the notice's state, the download on
//! the person's word, the swap at a restart. One [`Updater`] per program; its state goes to whoever listens
//! ([`Notify`]: the shell, which tells the page).
//!
//! A program the system installs ([`Updater::by_browser`]: the Android app) is told of alone: its newest file is found
//! in the list of releases, the person's browser downloads it, and Android asks before it is installed over the old one,
//! which it does only for a file signed with the same key.
//!
//! - The check asks GitHub only when the person has not turned it off, and only in a program built for a release (one
//!   that knows its version, [`crate::release_version`]): a developer's build never asks and is never replaced. A
//!   check that fails (no network, GitHub's refusal, a release GitHub does not show: `404`) is not shown to the
//!   person: it is logged ([`Settings::note`]) and the next check tries again.
//! - One click where the program can update itself: a portable copy (the folder holds its marker) whose folder it may
//!   write. Otherwise the notice offers the release's page instead ([`Manual`]).
//! - The download is cancellable and reports its progress; its SHA-256 is set beside the release's; then it is
//!   unpacked into the staging. The restart swaps the staged files in while the program still runs (a swap that fails
//!   puts the folder back and says why, and the program runs on), and gives the shell the program to start once it has
//!   ended ([`Updater::restart`]). Put off (*Later*), the swap happens at the next start ([`swap_staged`]).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use ngfxe_host::clock::unix_now;
use ngfxe_host::portable;
use ngfxe_http::Trust;
use serde::{Deserialize, Serialize};

use crate::net::{Api, Client, NetError};
use crate::release::{self, Asset, Verdict};
use crate::settings::{self, Settings};
use crate::stage::{self, Staged};
use crate::swap::{self, Relaunch};
use crate::version::Version;

/// A program that updates itself: its release file's name and its executable's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// The release's file for it (`ngfxe-windows-x64-portable.zip`).
    pub asset: String,
    /// Its executable's file name (`ngfxe-desktop.exe`), at the top of that file.
    pub exe: String,
}

/// Where the program is: its folder, its configuration folder, whether it is a portable copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    /// The program's folder (its executable's).
    pub dir: PathBuf,
    /// Its configuration folder, where `update.json` is kept.
    pub config: PathBuf,
    /// A portable copy (its marker beside it): it may update itself.
    pub portable: bool,
    /// The files of the folder an update never replaces once there (the portable copy's marker).
    pub keep: Vec<String>,
}

impl Install {
    /// The staging of `program`'s updates: `.update/<its executable's name, without .exe>/` in its folder.
    #[must_use]
    pub fn staging(&self, program: &Program) -> PathBuf {
        let stem = program.exe.strip_suffix(".exe").unwrap_or(&program.exe);
        self.dir.join(stage::STAGING).join(stem)
    }

    fn settings(&self) -> PathBuf {
        self.config.join(settings::FILE)
    }
}

/// Opens an address in the person's browser, or says why not.
pub type Open = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// A program whose file the person's browser downloads and the system installs.
pub struct ByBrowser {
    /// The release's file for it (`ngfxe-android.apk`).
    pub asset: String,
    /// Its configuration folder, where `update.json` is kept.
    pub config: PathBuf,
    /// Whose certificates GitHub is trusted by.
    pub trust: Trust,
    /// Its way to the browser.
    pub open: Open,
}

/// Why an update cannot be done in one click: its page instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "UpdateManual"))]
#[serde(rename_all = "snake_case")]
pub enum Manual {
    /// An installed (not portable) copy: updating it is its installer's job, not this updater's.
    Installed,
    /// The program's folder cannot be written.
    ReadOnly,
    /// The file has no SHA-256 to check it by. Only a release not held to its manifest is judged so; the updater
    /// always holds one.
    Unchecked,
    /// The system installs it: the person's browser downloads the file ([`Updater::by_browser`]).
    Browser,
}

/// What a check the person asked for came to, where it found nothing newer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "UpdateAnswer"))]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The program is the newest.
    Newest,
    /// GitHub did not answer, or with nothing a program may take.
    None,
}

/// Where the update stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "UpdatePhase"))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Phase {
    /// A build that knows no release's version: it never asks.
    Off,
    /// Nothing newer known (or not asked: the check is off).
    Idle,
    /// Asking GitHub.
    Checking,
    /// A newer version: its page, its file's size; `manual` when it is its page alone.
    Available {
        /// The release's version.
        version: String,
        /// Its page.
        page: String,
        /// Its file's size, bytes.
        size: u64,
        /// Why one click cannot update.
        manual: Option<Manual>,
    },
    /// Its file coming down.
    Downloading {
        /// The release's version.
        version: String,
        /// Its page.
        page: String,
        /// Bytes so far.
        done: u64,
        /// Bytes in all.
        total: u64,
    },
    /// Its file checked and unpacked.
    Verifying {
        /// The release's version.
        version: String,
        /// Its page.
        page: String,
    },
    /// Staged: a restart swaps it in.
    Ready {
        /// The release's version.
        version: String,
        /// Its page.
        page: String,
    },
    /// The download, the check of its file, its unpacking or the swap failed: why; the program runs on as it was.
    Failed {
        /// The release's version.
        version: String,
        /// Its page.
        page: String,
        /// Why.
        why: String,
    },
}

/// The update's state as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "UpdateStatus"))]
pub struct Status {
    /// The program's version; none for a build that knows none.
    pub current: Option<String>,
    /// Whether it asks GitHub.
    pub check: bool,
    /// The version whose notice was put off.
    pub dismissed: Option<String>,
    /// The version just updated to, until the page has said so ([`Updater::seen`]).
    pub updated: Option<String>,
    /// Why the swap of a staged update failed at this start, until the page has said so.
    pub failed: Option<String>,
    /// What the check the person last asked for came to ([`Ask::Now`]), until the next check.
    pub answer: Option<Answer>,
    /// Where it stands.
    pub phase: Phase,
}

/// Told every change of the [`Status`].
pub type Notify = Box<dyn Fn(&Status) + Send + Sync>;

/// What the page asks of the update (the shells' IPC passes it on: [`Updater::act`]).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "UpdateAsk"))]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Ask {
    /// The check turned on (it asks at once) or off.
    Check {
        /// On.
        on: bool,
    },
    /// GitHub asked now, the check on or off: a newer version's notice comes back though it was put off, and what else
    /// it came to is said ([`Status::answer`]).
    Now,
    /// The notice of `version` put off.
    Dismiss {
        /// Its version.
        version: String,
    },
    /// The update downloaded, checked and staged; or its file opened in the browser, which downloads it
    /// ([`Updater::by_browser`]).
    Download,
    /// The download stopped.
    Cancel,
    /// The page has said that the program was updated, or why a swap failed.
    Seen,
    /// The release's page opened in the system's browser.
    Page,
    /// The staged update swapped in; the program to end and start again.
    Restart,
}

/// What an [`Ask`] gives the shell.
#[derive(Debug)]
pub enum Done {
    /// The state after it.
    Status(Status),
    /// The update swapped in: the shell ends the program, then starts this.
    Relaunch(Relaunch),
}

/// When the checks run: the first after the start, then each after the last.
#[derive(Clone, Debug)]
pub struct Timing {
    /// The first check, after the start (the window first).
    pub first: Duration,
    /// Between two checks.
    pub every: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            first: Duration::from_secs(3),
            every: Duration::from_secs(24 * 60 * 60),
        }
    }
}

/// The newer release on offer.
#[derive(Clone, Debug)]
struct Offer {
    version: Version,
    page: String,
    asset: Option<Asset>,
}

struct St {
    settings: Settings,
    phase: Phase,
    offer: Option<Offer>,
    /// A download, its staging or a staged update: no check meanwhile.
    busy: bool,
    /// A check asked for now (the setting turned on).
    now: bool,
    /// The person asked for the next check ([`Ask::Now`]).
    asked: bool,
    answer: Option<Answer>,
    /// When the last check was made, seconds since 1970: the checks' own clock does not count a device's sleep.
    checked: Option<u64>,
}

struct Inner {
    program: Program,
    install: Install,
    /// The way of a program the system installs, whose folder and executable then say nothing.
    browser: Option<(Trust, Open)>,
    every: Duration,
    current: Option<Version>,
    api: Api,
    client: OnceLock<Client>,
    st: Mutex<St>,
    wake: Condvar,
    cancel: AtomicBool,
    notify: Notify,
}

/// The update of one program.
#[derive(Clone)]
pub struct Updater {
    inner: Arc<Inner>,
}

/// Progress is told at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

fn lock(m: &Mutex<St>) -> MutexGuard<'_, St> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Updater {
    /// The update of `program` at `install`, running version `current` (none: it never asks), asking `api` on `timing`;
    /// `notify` told each change.
    #[must_use]
    pub fn start(
        program: Program,
        install: Install,
        current: Option<Version>,
        api: Api,
        timing: Timing,
        notify: Notify,
    ) -> Updater {
        Updater::new(program, install, None, current, api, timing, notify)
    }

    /// The same for a program the system installs: told of a newer version, whose file its browser downloads.
    #[must_use]
    pub fn by_browser(way: ByBrowser, current: Option<Version>, api: Api, timing: Timing, notify: Notify) -> Updater {
        let program = Program {
            asset: way.asset,
            exe: String::new(),
        };
        let install = Install {
            dir: way.config.clone(),
            config: way.config,
            portable: false,
            keep: Vec::new(),
        };
        let browser = Some((way.trust, way.open));
        Updater::new(program, install, browser, current, api, timing, notify)
    }

    fn new(
        program: Program,
        install: Install,
        browser: Option<(Trust, Open)>,
        current: Option<Version>,
        api: Api,
        timing: Timing,
        notify: Notify,
    ) -> Updater {
        let settings = Settings::load(&install.settings());
        let phase = if current.is_some() { Phase::Idle } else { Phase::Off };
        let inner = Arc::new(Inner {
            program,
            install,
            browser,
            every: timing.every,
            current,
            api,
            client: OnceLock::new(),
            st: Mutex::new(St {
                settings,
                phase,
                offer: None,
                busy: false,
                now: false,
                asked: false,
                answer: None,
                checked: None,
            }),
            wake: Condvar::new(),
            cancel: AtomicBool::new(false),
            notify,
        });
        if inner.current.is_some() {
            let i = Arc::clone(&inner);
            let _ = std::thread::Builder::new()
                .name("update-check".to_owned())
                .spawn(move || checks(&i, &timing));
        }
        Updater { inner }
    }

    /// The state now.
    #[must_use]
    pub fn status(&self) -> Status {
        self.inner.status(&lock(&self.inner.st))
    }

    /// What the page asked ([`Ask`]), done.
    ///
    /// # Errors
    /// Why it could not be: a swap that failed (the folder as it was), a page the system would not open.
    pub fn act(&self, ask: Ask) -> Result<Done, String> {
        match ask {
            Ask::Check { on } => self.set_check(on),
            Ask::Now => self.look(),
            Ask::Dismiss { version } => self.dismiss(&version),
            Ask::Download if self.inner.browser.is_some() => self.open(self.file())?,
            Ask::Download => self.download(),
            Ask::Cancel => self.cancel(),
            Ask::Seen => self.seen(),
            Ask::Page => self.open(self.page())?,
            Ask::Restart => return self.restart().map(Done::Relaunch),
        }
        Ok(Done::Status(self.status()))
    }

    /// `url` opened in the person's browser.
    fn open(&self, url: Option<String>) -> Result<(), String> {
        let url = url.ok_or("no release's page to open")?;
        if let Some((_, open)) = &self.inner.browser {
            return open(&url);
        }
        let parsed = url::Url::parse(&url).map_err(|e| format!("{url}: {e}"))?;
        crate::links::open(&parsed).map_err(|e| format!("{url}: {e}"))
    }

    /// Asks GitHub now, as the daily check does (on this thread): what the tests run.
    pub fn check_now(&self) {
        self.inner.check();
    }

    /// The person's *Check now*, on the checks' thread ([`Ask::Now`]).
    pub fn look(&self) {
        let mut st = lock(&self.inner.st);
        if st.busy || self.inner.current.is_none() {
            return;
        }
        st.now = true;
        st.asked = true;
        st.answer = None;
        st.phase = Phase::Checking;
        self.inner.wake.notify_all();
        self.inner.tell(&st);
    }

    /// The program is in sight again, on a device that may have slept: a check that is due by now is made.
    pub fn awake(&self) {
        let mut st = lock(&self.inner.st);
        let since = |at: u64| unix_now()?.checked_sub(at).map(Duration::from_secs);
        if st.checked.and_then(since).is_some_and(|d| d >= self.inner.every) {
            st.now = true;
            self.inner.wake.notify_all();
        }
    }

    /// The check turned on or off; on, it asks at once.
    pub fn set_check(&self, on: bool) {
        let mut st = lock(&self.inner.st);
        st.settings.check = on;
        if on {
            st.now = true;
            self.inner.wake.notify_all();
        } else if matches!(st.phase, Phase::Available { .. } | Phase::Checking) {
            st.phase = Phase::Idle;
            st.offer = None;
        }
        self.inner.save(&st);
        self.inner.tell(&st);
    }

    /// The notice of `version` put off: not shown again for it.
    pub fn dismiss(&self, version: &str) {
        let mut st = lock(&self.inner.st);
        st.settings.dismissed = Some(version.to_owned());
        self.inner.save(&st);
        self.inner.tell(&st);
    }

    /// The page has said that the program was updated, and why a swap failed: neither said again.
    pub fn seen(&self) {
        let mut st = lock(&self.inner.st);
        if st.settings.updated.is_none() && st.settings.failed.is_none() {
            return;
        }
        st.settings.updated = None;
        st.settings.failed = None;
        self.inner.save(&st);
        self.inner.tell(&st);
    }

    /// The newer release's file downloaded, checked and staged on its own thread: from a notice that offers one click,
    /// or one whose last try failed.
    pub fn download(&self) {
        let inner = &self.inner;
        let (offer, asset) = {
            let mut st = lock(&inner.st);
            if st.busy {
                return;
            }
            let Some(offer) = st.offer.clone() else { return };
            let Some(asset) = offer.asset.clone() else { return };
            if let Phase::Available { manual: Some(_), .. } = st.phase {
                return;
            }
            st.busy = true;
            st.phase = Phase::Downloading {
                version: offer.version.to_string(),
                page: offer.page.clone(),
                done: 0,
                total: asset.size,
            };
            inner.tell(&st);
            (offer, asset)
        };
        inner.cancel.store(false, Ordering::Relaxed);
        let i = Arc::clone(inner);
        let _ = std::thread::Builder::new()
            .name("update-download".to_owned())
            .spawn(move || i.fetch(&offer, &asset));
    }

    /// The download stopped: the notice offers it again.
    pub fn cancel(&self) {
        self.inner.cancel.store(true, Ordering::Relaxed);
    }

    /// The staged update swapped in, the program still running: the program to start once this one has ended. A swap
    /// that fails leaves the folder as it was, and the notice says why.
    ///
    /// # Errors
    /// Why.
    pub fn restart(&self) -> Result<Relaunch, String> {
        let inner = &self.inner;
        let mut st = lock(&inner.st);
        let Phase::Ready { version, page } = st.phase.clone() else {
            return Err("no update is ready".to_owned());
        };
        let staging = inner.install.staging(&inner.program);
        match swap::apply(&inner.install.dir, &staging, &inner.install.keep) {
            Ok(s) => {
                st.settings.updated = Some(s.version.clone());
                st.settings.note(&format!("{}: swapped in, restarting", s.version));
                inner.save(&st);
                Ok(Relaunch::of_this(inner.install.dir.join(&inner.program.exe)))
            }
            Err(why) => {
                st.busy = false;
                st.settings.note(&format!("{version}: the swap failed: {why}"));
                st.phase = Phase::Failed {
                    version,
                    page,
                    why: why.clone(),
                };
                inner.save(&st);
                inner.tell(&st);
                Err(why)
            }
        }
    }

    /// The release's page the notice names, if it is one an update opens ([`Api::page_ok`]).
    #[must_use]
    pub fn page(&self) -> Option<String> {
        let st = lock(&self.inner.st);
        let page = match &st.phase {
            Phase::Available { page, .. }
            | Phase::Downloading { page, .. }
            | Phase::Verifying { page, .. }
            | Phase::Ready { page, .. }
            | Phase::Failed { page, .. } => page.clone(),
            _ => return None,
        };
        self.inner.api.page_ok(&page).then_some(page)
    }

    /// Where the newer release's file downloads from, if it is a place an update asks ([`Api::file_ok`]).
    fn file(&self) -> Option<String> {
        let st = lock(&self.inner.st);
        let url = st.offer.as_ref()?.asset.as_ref()?.url.clone();
        self.inner.api.file_ok(&url).then_some(url)
    }
}

/// The checks' thread: the first after `timing.first`, then every `timing.every` or when asked.
fn checks(inner: &Arc<Inner>, timing: &Timing) {
    let mut wait = timing.first;
    loop {
        {
            let st = lock(&inner.st);
            let until = Instant::now() + wait;
            let mut st = st;
            while !st.now {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                st = inner
                    .wake
                    .wait_timeout(st, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            st.now = false;
        }
        inner.check();
        wait = timing.every;
    }
}

impl Inner {
    fn status(&self, st: &St) -> Status {
        Status {
            current: self.current.as_ref().map(ToString::to_string),
            check: st.settings.check,
            dismissed: st.settings.dismissed.clone(),
            updated: st.settings.updated.clone(),
            failed: st.settings.failed.clone(),
            answer: st.answer,
            phase: st.phase.clone(),
        }
    }

    fn tell(&self, st: &St) {
        (self.notify)(&self.status(st));
    }

    fn save(&self, st: &St) {
        let _ = st.settings.save(&self.install.settings());
    }

    fn client(&self) -> &Client {
        self.client.get_or_init(|| {
            let v = self.current.as_ref().map_or_else(String::new, ToString::to_string);
            let trust = self.browser.as_ref().map_or(&Trust::System, |(trust, _)| trust);
            Client::trusting(self.api.clone(), &v, trust)
        })
    }

    /// Whether the program's folder can be written: its staging made and probed (`ngfxe_host::portable::probe`), then
    /// left as it was.
    fn writable(&self) -> bool {
        let staging = self.install.staging(&self.program);
        let made = !staging.exists();
        let ok = std::fs::create_dir_all(&staging).is_ok() && portable::probe(&staging).is_ok();
        if made {
            let _ = std::fs::remove_dir(&staging);
            if let Some(p) = staging.parent() {
                let _ = std::fs::remove_dir(p);
            }
        }
        ok
    }

    /// One check.
    fn check(&self) {
        let Some(current) = self.current.clone() else { return };
        let asked = {
            let mut st = lock(&self.st);
            let asked = std::mem::take(&mut st.asked);
            if !(st.settings.check || asked) || st.busy {
                return;
            }
            st.checked = unix_now();
            st.answer = None;
            st.phase = Phase::Checking;
            self.tell(&st);
            asked
        };
        let outcome = self.ask(&current);
        let mut st = lock(&self.st);
        if st.busy {
            return;
        }
        if asked {
            st.answer = match &outcome {
                Ok(Verdict::Current | Verdict::Same) => Some(Answer::Newest),
                Ok(Verdict::Newer { .. } | Verdict::Unchecked { .. }) => {
                    st.settings.dismissed = None;
                    None
                }
                Ok(Verdict::Refused { .. }) | Err(_) => Some(Answer::None),
            };
        }
        match outcome {
            Err(why) => {
                // not shown: logged, the next check tries again
                st.settings.note(&format!("the check failed: {why}"));
                st.phase = Phase::Idle;
                st.offer = None;
            }
            Ok(Verdict::Current | Verdict::Same) => {
                st.settings.note(&format!("{current} is the newest"));
                st.phase = Phase::Idle;
                st.offer = None;
            }
            Ok(Verdict::Newer { version, page, asset }) => {
                st.settings.note(&format!("{version} is out"));
                let manual = if self.browser.is_some() {
                    Some(Manual::Browser)
                } else if !self.install.portable {
                    Some(Manual::Installed)
                } else if !self.writable() {
                    Some(Manual::ReadOnly)
                } else {
                    None
                };
                st.phase = Phase::Available {
                    version: version.to_string(),
                    page: page.clone(),
                    size: asset.size,
                    manual,
                };
                st.offer = Some(Offer {
                    version,
                    page,
                    asset: Some(asset),
                });
            }
            Ok(Verdict::Refused { version, why }) => {
                // no update: noted in the log only, as a failed check is
                st.settings
                    .note(&format!("{version} is out, but not signed for this program: {why}"));
                st.phase = Phase::Idle;
                st.offer = None;
            }
            Ok(Verdict::Unchecked { version, page }) => {
                st.settings
                    .note(&format!("{version} is out, its file without a SHA-256"));
                st.phase = Phase::Available {
                    version: version.to_string(),
                    page: page.clone(),
                    size: 0,
                    manual: Some(Manual::Unchecked),
                };
                st.offer = Some(Offer {
                    version,
                    page,
                    asset: None,
                });
            }
        }
        if !(st.settings.check || asked) {
            st.phase = Phase::Idle;
            st.offer = None;
        }
        self.save(&st);
        self.tell(&st);
    }

    /// GitHub asked: the newest release, and where it is newer, the program's own (to tell a release that carries the
    /// previous release's programs from a new one: `release::judge`). For a program the system installs, the releases'
    /// list alone.
    fn ask(&self, current: &Version) -> Result<Verdict, String> {
        let client = self.client();
        if self.browser.is_some() {
            let releases = client
                .answer(&self.api.releases())
                .map_err(|e| format!("the releases: {e}"))?;
            let releases = release::list(&releases)?;
            let newest = release::newest(&releases, &self.program.asset);
            return Ok(newest.map_or(Verdict::Current, |r| {
                release::judge(current, r, None, &self.program.asset)
            }));
        }
        let latest = client
            .answer(&self.api.latest())
            .map_err(|e| format!("the newest release: {e}"))?;
        let mut latest = release::parse(&latest)?;
        if latest.version > *current
            && let Err(why) = self.signed(&mut latest)
        {
            return Ok(Verdict::Refused {
                version: latest.version.clone(),
                why,
            });
        }
        let own = if latest.version > *current {
            match client.answer(&self.api.tag(&current.tag())) {
                Ok(b) => release::parse(&b).ok(),
                Err(NetError::NotFound) => None,
                Err(e) => return Err(format!("the release {}: {e}", current.tag())),
            }
        } else {
            None
        };
        Ok(release::judge(current, &latest, own.as_ref(), &self.program.asset))
    }

    /// The newest release held to its update manifest, the manifest's signature checked against the API's keys
    /// (ngfxe's, built in): the program's file's SHA-256 then the manifest's.
    fn signed(&self, latest: &mut release::Release) -> Result<(), String> {
        let client = self.client();
        let url_of = |name: &str| {
            latest
                .asset(name)
                .map(|a| a.url.clone())
                .ok_or_else(|| format!("{} carries no {name}", latest.version))
        };
        let manifest = url_of(crate::manifest::NAME)?;
        let sig = url_of(&format!("{}{}", crate::manifest::NAME, ngfxe_signing::SUFFIX))?;
        let bytes = client
            .small(&manifest, crate::manifest::MAX)
            .map_err(|e| format!("its update manifest: {e}"))?;
        let sig = client
            .small(&sig, ngfxe_signing::SIG_MAX as u64)
            .map_err(|e| format!("its update manifest's signature: {e}"))?;
        let m = crate::manifest::Manifest::verified(&bytes, &sig, self.api.keys())?;
        release::held_to(latest, &m, &self.program.asset)
    }

    /// The download, its check and its staging (the download thread).
    fn fetch(&self, offer: &Offer, asset: &Asset) {
        let version = offer.version.to_string();
        let page = offer.page.clone();
        let staging = self.install.staging(&self.program);
        let part = staging.join(format!("{}.part", asset.name));
        let failed = |why: String| {
            let _ = std::fs::remove_file(&part);
            let mut st = lock(&self.st);
            st.busy = false;
            st.settings.note(&format!("{version}: {why}"));
            st.phase = Phase::Failed {
                version: version.clone(),
                page: page.clone(),
                why,
            };
            self.save(&st);
            self.tell(&st);
        };
        if let Err(e) = std::fs::create_dir_all(&staging) {
            failed(format!(
                "the program's folder cannot be written ({}: {e})",
                staging.display()
            ));
            return;
        }
        let mut told = Instant::now();
        let mut progress = |done: u64| {
            if told.elapsed() < PROGRESS_EVERY && done != asset.size {
                return;
            }
            told = Instant::now();
            let mut st = lock(&self.st);
            if let Phase::Downloading { done: d, .. } = &mut st.phase {
                *d = done;
            }
            self.tell(&st);
        };
        let got = self
            .client()
            .download(&asset.url, &part, asset.size, &mut progress, &self.cancel);
        let sha = match got {
            Ok(sha) => sha,
            Err(NetError::Cancelled) => {
                let _ = std::fs::remove_file(&part);
                let mut st = lock(&self.st);
                st.busy = false;
                st.phase = Phase::Available {
                    version: version.clone(),
                    page: page.clone(),
                    size: asset.size,
                    manual: None,
                };
                self.tell(&st);
                return;
            }
            Err(e) => {
                failed(format!("the download failed: {e}"));
                return;
            }
        };
        let want = asset.sha256.unwrap_or_default();
        if sha != want {
            // the two SHA-256s in the update log; the notice says it plainly
            lock(&self.st).settings.note(&format!(
                "{version}: the download's SHA-256 {} is not the release's {}",
                ngfxe_digest::Hex(&sha),
                ngfxe_digest::Hex(&want)
            ));
            failed(String::from("the download did not match its checksum and was deleted"));
            return;
        }
        {
            let mut st = lock(&self.st);
            st.phase = Phase::Verifying {
                version: version.clone(),
                page: page.clone(),
            };
            self.tell(&st);
        }
        let staged = stage::unpack(
            &part,
            &staging,
            &self.program.exe,
            &version,
            &ngfxe_digest::HexDigits::<64>::of(&sha),
        );
        let _ = std::fs::remove_file(&part);
        if let Err(why) = staged {
            let _ = std::fs::remove_dir_all(staging.join(stage::FILES));
            failed(why);
            return;
        }
        let mut st = lock(&self.st);
        st.settings.note(&format!("{version}: downloaded, checked and staged"));
        st.phase = Phase::Ready { version, page };
        self.save(&st);
        self.tell(&st);
    }
}

/// What a program does at its start, before its window.
#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    /// Run as it is.
    Run,
    /// A staged update was swapped in: start this and end at once.
    Relaunch(Relaunch),
}

/// A program's start: the files a swap renamed deleted (waiting a moment for its old self to end where it was
/// relaunched); a staged update, put off at the last run, swapped in, the new program then to start in this one's
/// place. A swap that fails is kept in the settings for the page to say why, and the program runs as it is. A build
/// that knows no version does nothing.
#[must_use]
pub fn swap_staged(program: &Program, install: &Install, current: Option<&Version>) -> Start {
    let Some(current) = current else { return Start::Run };
    let staging = install.staging(program);
    let wait = if std::env::var_os(swap::RELAUNCHED).is_some() {
        Duration::from_secs(10)
    } else {
        Duration::ZERO
    };
    let _ = swap::sweep(&staging, wait);
    let Some(staged) = Staged::read(&staging) else {
        return Start::Run;
    };
    if Version::parse(&staged.version).is_none_or(|v| v <= *current) {
        // staged for a version this program has already: dropped
        let _ = std::fs::remove_file(staging.join(stage::RECORD));
        let _ = std::fs::remove_dir_all(staging.join(stage::FILES));
        return Start::Run;
    }
    let path = install.settings();
    let mut settings = Settings::load(&path);
    let start = match swap::apply(&install.dir, &staging, &install.keep) {
        Ok(s) => {
            settings.updated = Some(s.version.clone());
            settings.failed = None;
            settings.note(&format!("{}: swapped in at the start, restarting", s.version));
            Start::Relaunch(Relaunch::of_this(install.dir.join(&program.exe)))
        }
        Err(why) => {
            settings.note(&format!("{}: the swap at the start failed: {why}", staged.version));
            settings.failed = Some(why);
            Start::Run
        }
    };
    let _ = settings.save(&path);
    start
}
