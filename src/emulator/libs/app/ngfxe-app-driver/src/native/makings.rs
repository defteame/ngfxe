// SPDX-License-Identifier: MPL-2.0

//! The flash images being made from a person's firmware files. An image takes minutes, and the page that asked for it
//! may be gone before it is done: a browser window loaded again, a page Android ended while the app was put away. The
//! builds are therefore the program's, not a core's ([`super::Options::makings`]): a host that starts a core for each
//! page gives all of them the same [`Makings`], and the page shown hears how its builds stand, those begun for an
//! earlier one too (`core_thread::build`). A host may hear them as well ([`Makings::heard_by`]: a system's own notice
//! of work that goes on out of sight) and stop them ([`Makings::cancel`]).
//!
//! The files of a build may be copies a picker made for the app alone ([`super::Options::owns_picks`]). They are as
//! large as the package and go as soon as nobody needs them: no page that shows them for a build, no build that reads
//! them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ngfxe_app_proto::support::BuildProgress;
use ngfxe_app_shell::native::folders;
use ngfxe_emu_factory::Progress;
use ngfxe_emu_factory::personal::Built;

use super::core_thread::In;
use super::core_thread::kept_images::KeptImages;

/// What came of a build: the die and where it is, or why there is none.
pub(super) type Made = Result<(Built, PathBuf), String>;

/// How a host hears of an image being made: its name for people, and how it stands. Called on the build's thread.
type Hears = Box<dyn Fn(&str, &BuildProgress) + Send + Sync>;

/// The flash images being made, one list for every core of the program (module docs).
#[derive(Clone, Default)]
pub struct Makings(Arc<Inner>);

#[derive(Default)]
struct Inner {
    hears: Option<Hears>,
    /// The file that names the images being made ([`Makings::heard_by`]).
    note: Option<PathBuf>,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// The builds under way, by what they build.
    builds: BTreeMap<String, Build>,
    /// How many times files given for a build are being read ([`Makings::reading`]).
    readings: u32,
    /// The core of the page shown, and its keeper of the images a build takes the place of.
    core: Option<(Sender<In>, Arc<KeptImages>)>,
    /// The ends that came while no core ran, for the next one.
    unheard: Vec<(String, bool, Made)>,
    /// The copies made for the app, each with whether a page still shows it.
    copies: BTreeMap<PathBuf, bool>,
    /// What an earlier run of the program did not finish, until a page is told: images by name, and [`READING`].
    cut_short: Vec<String>,
}

/// The line of the host's file that stands for files being read, beside the names of the images being made.
pub(super) const READING: &str = "the firmware files";

/// Files given for a build are being read for as long as this is kept.
pub(super) struct Reading(Makings);

impl Drop for Reading {
    fn drop(&mut self) {
        let mut now = self.0.now();
        now.readings -= 1;
        self.0.note(&now);
    }
}

/// A build under way.
struct Build {
    /// What it makes, for people.
    name: String,
    /// A person asked it to stop.
    cancel: Arc<AtomicBool>,
    /// How it stood last.
    at: BuildProgress,
    /// The files it reads.
    files: Vec<PathBuf>,
}

impl Makings {
    /// For a host that hears of each image being made (`hears`: the image's name and how it stands, its end last), and
    /// whose system may end the program before it is done: the images under way are named in the file `note`, files
    /// being read for one as well, and a later run that still finds them there tells its page that they were not
    /// finished.
    #[must_use]
    pub fn heard_by(hears: impl Fn(&str, &BuildProgress) + Send + Sync + 'static, note: PathBuf) -> Makings {
        let cut_short = std::fs::read_to_string(&note)
            .map(|t| t.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        let _ = std::fs::remove_file(&note);
        Makings(Arc::new(Inner {
            hears: Some(Box::new(hears)),
            note: Some(note),
            now: Mutex::new(Now {
                cut_short,
                ..Now::default()
            }),
        }))
    }

    /// Stops every build under way, as a person's *Cancel* on each does.
    pub fn cancel(&self) {
        let all: Vec<String> = self.now().builds.keys().cloned().collect();
        for build in all {
            self.stop(&build);
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hear(&self, name: &str, at: &BuildProgress) {
        if let Some(hears) = &self.0.hears {
            hears(name, at);
        }
    }

    /// Files given for a build are read from now on, until what this returns is dropped. They are large, and reading
    /// them takes as much memory as the build does.
    pub(super) fn reading(&self) -> Reading {
        let mut now = self.now();
        now.readings += 1;
        self.note(&now);
        drop(now);
        Reading(self.clone())
    }

    /// Names the images under way in the host's file, and whether files are being read.
    fn note(&self, now: &Now) {
        let Some(note) = &self.0.note else { return };
        let images = now.builds.values().map(|b| b.name.as_str());
        let lines: Vec<&str> = images.chain((now.readings > 0).then_some(READING)).collect();
        if lines.is_empty() {
            let _ = std::fs::remove_file(note);
        } else {
            let _ = folders::write_atomic(note, lines.join("\n").as_bytes());
        }
    }

    /// The core whose page is shown from now on, and its keeper of images. The files the pages before it showed are
    /// nobody's any more.
    pub(super) fn joined(&self, core: Sender<In>, kept: Arc<KeptImages>) {
        let gone = {
            let mut now = self.now();
            now.core = Some((core, kept));
            now.copies.values_mut().for_each(|shown| *shown = false);
            now.unused()
        };
        remove(gone);
    }

    /// For a page that has just begun: how each build under way stands, and what it tells of earlier ones, the ends no
    /// core heard given to this one.
    pub(super) fn so_far(&self) -> (Vec<(String, BuildProgress)>, Vec<String>) {
        let mut now = self.now();
        for (build, cancelled, made) in std::mem::take(&mut now.unheard) {
            now.tell(In::Built(build, cancelled, made));
        }
        let standing = now.builds.iter().map(|(b, x)| (b.clone(), x.at.clone())).collect();
        (standing, std::mem::take(&mut now.cut_short))
    }

    /// Whether `build` is under way.
    pub(super) fn runs(&self, build: &str) -> bool {
        self.now().builds.contains_key(build)
    }

    /// Begins `build` of the image people know as `name`, from `files`: what its thread asks whether to go on.
    pub(super) fn began(&self, build: &str, name: &str, at: BuildProgress, files: Vec<PathBuf>) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut now = self.now();
            now.builds.insert(
                build.to_owned(),
                Build {
                    name: name.to_owned(),
                    cancel: Arc::clone(&cancel),
                    at: at.clone(),
                    files,
                },
            );
            self.note(&now);
        }
        self.hear(name, &at);
        cancel
    }

    /// `build` stands at `at`, which the page is told unless the build is being cancelled.
    pub(super) fn stands(&self, build: &str, at: BuildProgress) {
        let name = {
            let mut now = self.now();
            let Some(b) = now.builds.get_mut(build) else { return };
            if b.cancel.load(Ordering::Relaxed) {
                return;
            }
            b.at = at.clone();
            let name = b.name.clone();
            now.tell(In::Build(build.to_owned(), at.clone()));
            name
        };
        self.hear(&name, &at);
    }

    /// Asks `build` to stop, where it is under way. The page is told so now, and of its end once it has.
    pub(super) fn stop(&self, build: &str) {
        let at = BuildProgress::Running {
            stage: "cancelling: the stage under way ends first".to_owned(),
            done: 0,
            of: Progress::STAGES,
        };
        let name = {
            let mut now = self.now();
            let Some(b) = now.builds.get_mut(build) else { return };
            b.cancel.store(true, Ordering::Relaxed);
            b.at = at.clone();
            let name = b.name.clone();
            now.tell(In::Build(build.to_owned(), at.clone()));
            name
        };
        self.hear(&name, &at);
    }

    /// `build` has ended with `made`. The core shown is told, or the next one where none runs.
    pub(super) fn ended(&self, build: &str, made: Made) {
        let (heard, gone) = {
            let mut now = self.now();
            let b = now.builds.remove(build);
            self.note(&now);
            let cancelled = b.as_ref().is_some_and(|b| b.cancel.load(Ordering::Relaxed));
            let heard = b.map(|b| (b.name, end(cancelled, &made)));
            if let Some(In::Built(build, cancelled, made)) = now.tell(In::Built(build.to_owned(), cancelled, made)) {
                now.unheard.push((build, cancelled, made));
            }
            (heard, now.unused())
        };
        remove(gone);
        if let Some((name, at)) = heard {
            self.hear(&name, &at);
        }
    }

    /// The keeper of the images a build takes the place of: the core's shown, or the last one's.
    pub(super) fn kept(&self) -> Option<Arc<KeptImages>> {
        self.now().core.as_ref().map(|(_, kept)| Arc::clone(kept))
    }

    /// A page shows `files`, copies made for the app.
    pub(super) fn copied(&self, files: impl Iterator<Item = PathBuf>) {
        self.now().copies.extend(files.map(|f| (f, true)));
    }

    /// The page shows `files` no more. Those of them that are copies made for the app go, or with the last build that
    /// reads them; a person's own file stays.
    pub(super) fn let_go(&self, files: Vec<String>) {
        let gone = {
            let mut now = self.now();
            for f in files {
                if let Some(shown) = now.copies.get_mut(Path::new(&f)) {
                    *shown = false;
                }
            }
            now.unused()
        };
        remove(gone);
    }
}

impl Now {
    /// Gives `what` to the core shown; `what` again where none runs.
    fn tell(&self, what: In) -> Option<In> {
        match &self.core {
            Some((core, _)) => core.send(what).err().map(|e| e.0),
            None => Some(what),
        }
    }

    /// The copies no page shows and no build reads, which are off the list now.
    fn unused(&mut self) -> Vec<PathBuf> {
        let builds = &self.builds;
        let read = |f: &PathBuf| builds.values().any(|b| b.files.contains(f));
        let gone = self.copies.iter().filter(|(f, shown)| !**shown && !read(f));
        let gone: Vec<PathBuf> = gone.map(|(f, _)| f.clone()).collect();
        for f in &gone {
            self.copies.remove(f);
        }
        gone
    }
}

/// A build's end as its page and its host are told it, the image by its file.
fn end(cancelled: bool, made: &Made) -> BuildProgress {
    match made {
        Ok((built, die)) => BuildProgress::Done {
            key: die.display().to_string(),
            reference: built.reference,
            kept: built.cached,
        },
        Err(_) if cancelled => BuildProgress::Cancelled,
        Err(why) => BuildProgress::Failed { why: why.clone() },
    }
}

/// Deletes copies made for the app, files or whole folders, each with the folder it lay in where that is empty then.
fn remove(copies: Vec<PathBuf>) {
    if copies.is_empty() {
        return;
    }
    let all = move || {
        for at in &copies {
            let _ = if at.is_dir() {
                std::fs::remove_dir_all(at)
            } else {
                std::fs::remove_file(at)
            };
            let _ = at.parent().map(std::fs::remove_dir);
        }
    };
    // a folder of hundreds of files takes a while: not on a thread that draws a phone
    let _ = std::thread::Builder::new().name("ngfxe-copies".to_owned()).spawn(all);
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use ngfxe_testkit::scratch::TempDir;

    use super::super::Roots;
    use super::*;

    fn running(done: u32) -> BuildProgress {
        BuildProgress::Running {
            stage: "first boot".to_owned(),
            done,
            of: 1000,
        }
    }

    /// A page's core, as far as the builds reach it.
    fn page(makings: &Makings, dir: &Path) -> Receiver<In> {
        let (core, hears) = channel();
        makings.joined(core, Arc::new(KeptImages::new(Roots::under(dir))));
        hears
    }

    fn failed(why: &str) -> Made {
        Err(why.to_owned())
    }

    /// Whether `file` goes soon: the copies are deleted on a thread.
    fn goes(file: &Path) -> bool {
        let until = Instant::now() + Duration::from_secs(20);
        while file.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        !file.exists()
    }

    #[test]
    fn a_later_page_hears_of_a_build_begun_for_an_earlier_one_and_of_its_end_once() {
        let dir = TempDir::new("makings-pages").unwrap();
        let makings = Makings::default();
        let first = page(&makings, dir.path());
        let cancel = makings.began("ab12-0100", "AB-12 01.00", running(0), Vec::new());
        makings.stands("ab12-0100", running(3));
        assert!(matches!(first.try_recv(), Ok(In::Build(b, at)) if b == "ab12-0100" && at == running(3)));
        // the page goes, and the build goes on
        drop(first);
        makings.stands("ab12-0100", running(7));
        let second = page(&makings, dir.path());
        assert_eq!(
            makings.so_far(),
            (vec![("ab12-0100".to_owned(), running(7))], Vec::new())
        );
        assert!(makings.runs("ab12-0100") && !cancel.load(Ordering::Relaxed));
        // it ends while no page is there: the next one is told, and no other
        drop(second);
        makings.ended("ab12-0100", failed("no room"));
        assert!(!makings.runs("ab12-0100"));
        let third = page(&makings, dir.path());
        assert_eq!(makings.so_far(), (Vec::new(), Vec::new()));
        assert!(matches!(third.try_recv(), Ok(In::Built(_, false, Err(why))) if why == "no room"));
        assert!(third.try_recv().is_err());
    }

    #[test]
    fn a_cancelled_build_says_so_until_it_ends_and_its_last_steps_are_not_told() {
        let dir = TempDir::new("makings-cancel").unwrap();
        let makings = Makings::default();
        let core = page(&makings, dir.path());
        let cancel = makings.began("ab12-0100", "AB-12 01.00", running(0), Vec::new());
        makings.cancel();
        assert!(cancel.load(Ordering::Relaxed));
        makings.stands("ab12-0100", running(9));
        makings.ended("ab12-0100", failed("cancelled"));
        assert!(
            matches!(core.try_recv(), Ok(In::Build(_, BuildProgress::Running { stage, .. })) if stage.starts_with("cancelling"))
        );
        assert!(matches!(core.try_recv(), Ok(In::Built(_, true, Err(_)))));
        assert!(core.try_recv().is_err());
    }

    #[test]
    fn a_copy_goes_once_no_page_shows_it_and_no_build_reads_it_and_a_person_s_file_stays() {
        let dir = TempDir::new("makings-copies").unwrap();
        let file = |name: &str| {
            let at = dir.path().join(name).join("package.exe");
            folders::write_atomic(&at, b"package").unwrap();
            at
        };
        let (read, idle, own) = (file("read"), file("idle"), file("own"));
        let named = |p: &Path| vec![p.display().to_string()];
        let makings = Makings::default();
        let _core = page(&makings, dir.path());
        makings.copied([read.clone(), idle.clone()].into_iter());
        makings.began("ab12-0100", "AB-12 01.00", running(0), vec![read.clone()]);
        makings.let_go(named(&own));
        makings.let_go(named(&idle));
        assert!(goes(&idle) && goes(idle.parent().unwrap()), "with its folder");
        makings.let_go(named(&read));
        assert!(read.exists(), "a build reads it");
        makings.ended("ab12-0100", failed("no"));
        assert!(goes(&read));
        // and with the page that showed it
        let left = file("left");
        makings.copied(std::iter::once(left.clone()));
        let _next = page(&makings, dir.path());
        assert!(goes(&left));
        assert!(own.exists());
    }

    #[test]
    fn a_program_that_was_ended_says_at_its_next_start_what_it_did_not_finish() {
        let dir = TempDir::new("makings-note").unwrap();
        let note = dir.path().join("making.txt");
        let told = Arc::new(Mutex::new(Vec::new()));
        let hears = {
            let told = Arc::clone(&told);
            move |name: &str, at: &BuildProgress| told.lock().unwrap().push((name.to_owned(), at.clone()))
        };
        let makings = Makings::heard_by(hears, note.clone());
        makings.began("ab12-0100", "AB-12 01.00", running(0), Vec::new());
        makings.began("ab12-0200", "AB-12 02.00", running(0), Vec::new());
        makings.ended("ab12-0100", failed("no"));
        let heard = told.lock().unwrap().clone();
        assert_eq!(heard.len(), 3);
        assert_eq!(
            heard[2],
            ("AB-12 01.00".to_owned(), BuildProgress::Failed { why: "no".to_owned() })
        );
        // the program is gone: the next one finds what the note names, and tells one page of it
        let next = Makings::heard_by(|_, _| {}, note.clone());
        assert_eq!(next.so_far(), (Vec::new(), vec!["AB-12 02.00".to_owned()]));
        assert_eq!(next.so_far(), (Vec::new(), Vec::new()));
        // one that finishes what it began leaves no note
        next.began("ab12-0200", "AB-12 02.00", running(0), Vec::new());
        assert!(note.exists());
        next.ended("ab12-0200", failed("no"));
        assert!(!note.exists());
    }

    /// What [`Makings::heard_by`] of a later run finds in `note`.
    fn found(note: &Path) -> Vec<String> {
        let text = std::fs::read_to_string(note).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn files_being_read_are_noted_beside_the_images_being_made_and_neither_takes_the_other_s_place() {
        let dir = TempDir::new("makings-reading").unwrap();
        let note = dir.path().join("making.txt");
        let makings = Makings::heard_by(|_, _| {}, note.clone());
        let (first, second) = (makings.reading(), makings.reading());
        assert_eq!(found(&note), [READING]);
        drop(first);
        assert_eq!(found(&note), [READING], "the second is read still");
        makings.began("ab12-0100", "AB-12 01.00", running(0), Vec::new());
        assert_eq!(found(&note), ["AB-12 01.00", READING]);
        drop(second);
        assert_eq!(found(&note), ["AB-12 01.00"]);
        let third = makings.reading();
        makings.ended("ab12-0100", failed("no"));
        assert_eq!(found(&note), [READING]);
        drop(third);
        assert!(!note.exists());
        // ended with both under way: the next run tells one page of both
        let _reading = makings.reading();
        makings.began("ab12-0100", "AB-12 01.00", running(0), Vec::new());
        let next = Makings::heard_by(|_, _| {}, note.clone());
        let both = vec!["AB-12 01.00".to_owned(), READING.to_owned()];
        assert_eq!(next.so_far(), (Vec::new(), both));
        assert_eq!(next.so_far(), (Vec::new(), Vec::new()));
        assert!(!note.exists());
    }
}
