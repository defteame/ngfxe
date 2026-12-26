// SPDX-License-Identifier: MPL-2.0

//! A phone's files changed as the apps change them, on a build of each shipped model: the listing is read from the phone's
//! flash (`ngfxe_app_files`), and what it names a file or a folder by goes to the phone over its cable.
//!
//! - A picture put into a folder a person chose (the camera's, which is no picture's own) is in the flash there, byte for
//!   byte.
//! - It is deleted by what the flash says of it, and so are a file that came with the phone and, where it has a camera,
//!   a photo taken with its keys just before: each is gone from the flash, and every other file is as it was.
//! - A file that is gone, and one at whose place another is now, are left alone and said.
//! - A file that was made and never written, as an interrupted write leaves one, is listed as cut short, and deleted the
//!   same way; one that has something in it by then is left alone.
//! - A folder is made in that one, and a second of its name is not. It is deleted with the file and the folder put into it,
//!   and with nothing but what was listed; a folder that came with the phone is not, and nothing in it either.
//! - What an install made before it stopped is deleted again, its folder too.
//! - A Java app is deleted with its folder: one that was installed and played, with what it saved, and every game and
//!   application that came with the phone. The phone has as much free memory as before the install, and takes the same app
//!   again. One that was used since it was listed is left alone, and one half deleted is finished. The 5140 and the 3220
//!   keep a list of their apps beside the files, where a deleted one's entry would stay: there no app is offered.
//!
//! Firmware trials (`--ignored`, the default tier's `gate` profile); an absent die is a loud skip.

#![allow(clippy::print_stderr)]

use std::collections::BTreeMap;
use std::time::Duration;

use ngfxe_app_files::reader::{Head, Reader};
use ngfxe_app_model::content::flow::PcPort;
use ngfxe_app_model::content::tasks::Tasks;
use ngfxe_app_model::files::{FileHeld, FilesDeleted, FolderHeld, FolderMade, predefined, words};
use ngfxe_app_proto::protocol::{AppKind, FileMark, FilesView, PhoneApp, PhoneFile};
use ngfxe_content::{Install, Item, JobOptions, Next, Options, PutInto, fixture, plan_all};
use ngfxe_desc::content::Transport as Link;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_hostlink::virtual_pc::{Job, Outcome};
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_pc::{JobId, Transport, Update};
use ngfxe_phonet::fs::{self, Answer};
use ngfxe_phonet::isi;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::Linked;

/// A phone at rest on every build.
const AT_REST: u64 = 600_000_000;

struct Phone {
    d: Linked,
    test: String,
}

/// A port that keeps the job it was given.
#[derive(Default)]
struct Port(Vec<Job>);

impl PcPort for Port {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        self.0.push(job);
        Ok(JobId(self.0.len() as u32))
    }

    // nothing here is cancelled
    fn stop(&mut self, _: Transport, _: JobId) {}
}

impl Phone {
    fn open(test: &str, build: &str, die: &std::path::Path) -> Phone {
        let mut d = Linked::open(test, die, |o, _| {
            if ngfxe_tests::builds()
                .get(build)
                .is_some_and(|b| b.recorded_on_own_code())
            {
                o.machine.dsp = DspChoice::Lle;
            }
        });
        d.run_to(AT_REST);
        Phone {
            d,
            test: test.to_owned(),
        }
    }

    /// Runs `seconds` of the phone's own time.
    fn rest(&mut self, seconds: u64) {
        let to = self.d.s.steps() + self.d.link_step * 1000 * seconds;
        self.d.run_to(to);
    }

    fn press(&mut self, keys: &str) {
        for k in keys.split_whitespace() {
            self.d.press(k);
        }
    }

    /// The phone's files in its flash, once it has written what it was told.
    fn files(&mut self) -> (Reader, FilesView) {
        self.rest(12);
        let mut r = Reader::new("");
        let head = Head {
            whole: true,
            followed: true,
            ..Head::default()
        };
        r.flash(head, self.d.flash());
        assert_eq!(r.error(), None, "{}", self.test);
        let v = r.view();
        (r, v)
    }

    fn job(&mut self, job: Job) -> Outcome {
        let what = job.what();
        let (_, r) = self.d.job(job, Duration::from_secs(600));
        r.unwrap_or_else(|e| panic!("{}: {what}: {e}", self.test))
    }

    /// One request to the resource `typ`, and its answer.
    fn ask(&mut self, typ: u8, payload: Vec<u8>) -> Vec<u8> {
        let step = Step {
            what: String::from("a request"),
            typ,
            payload,
            reply: None,
            msgids: None,
            timeout: Duration::from_secs(30),
            carries: 0,
        };
        let script = Script {
            steps: vec![step],
            total: 0,
        };
        match self.job(Job::Script(script)) {
            Outcome::Script(s) => s.answers[0].payload.clone(),
            o => panic!("{}: {o:?}", self.test),
        }
    }

    /// One request to the file system.
    fn fs(&mut self, payload: Vec<u8>) -> Answer {
        fs::answer(&self.ask(fs::PN_FILE, payload)).expect("the file system's answer")
    }

    /// A file made in `folder`, and nothing written into it.
    fn make_empty(&mut self, folder: &FolderHeld, name: &str) {
        if let Some(id) = folder.id {
            let made = self.fs(fs::create(id, name, 0x0002_0005, None));
            assert!(
                matches!(made, Answer::Made { result: 1, .. }),
                "{}: {made:?}",
                self.test
            );
            return;
        }
        let folders: Vec<&str> = folder.path.iter().map(String::as_str).collect();
        let made = self.fs(fs::open_new(&fs::path(&folders, name)));
        let Answer::Opened { result: 0, handle } = made else {
            panic!("{}: {made:?}", self.test)
        };
        self.fs(fs::close(handle));
    }

    /// Runs what the apps' queue was asked for, to its end.
    fn run(&mut self, tasks: &mut Tasks) {
        let mut port = Port::default();
        while let Some(id) = tasks.pump(&mut port, Duration::ZERO, None, true) {
            let job = port.0.last().cloned().expect("a job");
            let (_, result) = self.d.job(job, Duration::from_secs(600));
            tasks.update(Transport::Fbus, &Update::Finished { id, result }, Duration::ZERO);
        }
    }

    /// Deletes `files` as the apps' queue does.
    fn delete(&mut self, files: Vec<FileHeld>) -> FilesDeleted {
        self.delete_all(files, Vec::new())
    }

    /// Deletes `files` and `folders` as the apps' queue does.
    fn delete_all(&mut self, files: Vec<FileHeld>, folders: Vec<FolderHeld>) -> FilesDeleted {
        let mut tasks = Tasks::default();
        tasks.delete(files, folders);
        self.run(&mut tasks);
        tasks.take_deleted().remove(0)
    }

    /// Makes the folder `name` in `into` as the apps' queue does.
    fn make(&mut self, into: &FolderHeld, name: &str) -> FolderMade {
        let mut tasks = Tasks::default();
        tasks.make(into.clone(), name.to_owned());
        self.run(&mut tasks);
        tasks.take_made().remove(0)
    }

    /// Installs `item` as the apps' queue does, into `folder` where one is given; before a job runs, `tamper` may change
    /// it.
    fn install(&mut self, item: &Item, folder: Option<&FolderHeld>, tamper: impl Fn(usize, Job) -> Job) -> Next {
        let caps = self
            .d
            .s
            .image_identity()
            .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version))
            .expect("the build's content facts");
        let into = folder.map(|f| PutInto {
            id: f.id,
            path: f.path.clone(),
            words: f.words.clone(),
            card: f.card,
        });
        let o = Options {
            transports: &[Link::Fbus],
            into: into.as_ref(),
            ..Options::default()
        };
        let plan = plan_all(std::slice::from_ref(item), caps, &o)
            .remove(0)
            .unwrap_or_else(|r| panic!("{}: {r}", self.test));
        let mut install = Install::new(plan, JobOptions::default());
        let mut next = install.start();
        for k in 0.. {
            let Next::Run(job) = next else { break };
            let (_, r) = self.d.job(tamper(k, job), Duration::from_secs(600));
            next = install.next(&r);
        }
        next
    }
}

/// The files that `keep` keeps, each with its bytes' checksum.
fn sums(v: &FilesView, keep: impl Fn(&PhoneFile) -> bool) -> BTreeMap<(Vec<String>, String), (u64, u16)> {
    v.files
        .iter()
        .filter(|f| keep(f))
        .filter_map(|f| Some(((f.folder.clone(), f.view.name.clone()?), (f.view.size, f.crc))))
        .collect()
}

/// The Gallery's files but `without`: the phone's own (its programs' settings) move by themselves.
fn others(v: &FilesView, without: &[&str]) -> BTreeMap<(Vec<String>, String), (u64, u16)> {
    sums(v, |f| {
        f.held.is_some() && f.view.name.as_deref().is_some_and(|n| !without.contains(&n))
    })
}

fn named<'v>(v: &'v FilesView, name: &str) -> Option<&'v PhoneFile> {
    v.files.iter().find(|f| f.view.name.as_deref() == Some(name))
}

/// The keys from the idle screen to a photo taken, by the build's menus. The 6020's 03.52 has been at rest long enough
/// for its theme's moving screen saver, which the first key only wakes \[C:run\]: End first.
fn photo(build: &str) -> &'static str {
    if build == "rm30-v0352" {
        return "end select down down down down down select select select";
    }
    match build.split('-').next().unwrap_or_default() {
        "rh20" => "lsk down down down down down lsk lsk lsk lsk",
        "npl5" | "rh12" => "select down down down down down select select select select",
        "rh37" | "rm30" => "select down down down down down select select select",
        _ => "lsk down down down down down down lsk lsk lsk",
    }
}

/// The keys from the idle screen to the phone's list of games, on the builds whose apps are deleted.
fn games(build: &str) -> String {
    let down = match build.split('-').next().unwrap_or_default() {
        "rh20" => 7,
        "rh19" => 8,
        _ => 9,
    };
    format!("lsk {}lsk lsk", "down ".repeat(down))
}

/// The kinds of app a build came with: the 3100's are games alone.
fn came_with(build: &str) -> &'static [AppKind] {
    if build.starts_with("rh19") {
        &[AppKind::Game]
    } else {
        &[AppKind::Game, AppKind::App]
    }
}

/// The app that saves something each time it is started.
const SAVES: &str = "NgSaves";

/// Whether the apps' files list has the app among those that can be deleted.
fn listed(a: &PhoneApp) -> bool {
    matches!(a.kind, Some(AppKind::Game | AppKind::App)) && a.held.is_some()
}

/// Whether an app may own the file: it lies in the Java folder, or it can be deleted.
fn own(f: &PhoneFile) -> bool {
    f.held.is_some() || f.folder.first().is_some_and(|d| d == "java")
}

/// The app that saves something, installed.
fn put_saves(p: &mut Phone) {
    let jar = fixture::saving_jar(SAVES, 0x00FF_00FF, "Nokia-MIDlet-Category: Game\r\n");
    let end = p.install(&Item::new("NgSaves.jar", &jar), None, |_, j| j);
    assert!(matches!(end, Next::Done(_)), "{}: {end:?}", p.test);
}

/// Java apps deleted over the cable (module head). How many came with the phone, or that none is offered.
fn java_apps(p: &mut Phone, build: &str) -> String {
    let test = p.test.clone();
    let lists = matches!(build.split('-').next(), Some("npl5" | "rh12" | "rh37" | "rm30"));
    if !lists {
        // 7 December 2026, 10:30: a 6220 whose clock is not set asks for the time on the way to its games
        let set = isi::request(1, &[0, 1, 1, 12, 1, 3, 7, 0xEA, 12, 7, 10, 30, 0, 0]);
        assert_eq!(p.ask(0x19, set)[3..5], [2, 1], "{test}: the clock");
        // the phone writes the descriptors of the apps it came with when it first lists them
        p.press("end end");
        p.press(&games(build));
        p.rest(8);
        p.press("end end");
    }
    let (_, before) = p.files();
    assert!(!before.apps.is_empty(), "{test}: no app came with the phone");
    if lists {
        assert!(
            before.apps.iter().all(|a| a.held.is_none()),
            "{test}: {:?}",
            before.apps
        );
        return String::from("no app offered");
    }
    let free = |p: &mut Phone| match p.fs(fs::free()) {
        Answer::Free { result: 1, bytes } => bytes,
        a => panic!("{}: {a:?}", p.test),
    };
    let room = free(p);
    let held = |v: &FilesView| {
        let a = v.apps.iter().find(|a| a.name == SAVES);
        let a = a.unwrap_or_else(|| panic!("{test}: {SAVES} is not listed"));
        (a.files.len(), a.held.clone().unwrap_or_else(|| panic!("{test}: {a:?}")))
    };
    put_saves(p);
    let (_, v) = p.files();
    let (files, unused) = held(&v);
    assert_eq!(files, 2, "{test}: its descriptor and its JAR");
    // played: it saved something, and the phone wrote its descriptor again
    p.press(&games(build));
    p.rest(8);
    p.press("lsk");
    p.rest(2);
    p.press("lsk");
    p.rest(8);
    p.press("end");
    p.rest(4);
    p.press("end");
    let (_, v) = p.files();
    let (files, played) = held(&v);
    assert!(files > 2, "{test}: it saved nothing");
    let done = p.delete(vec![unused]);
    assert_eq!((done.files, done.left_out.len()), (0, 1), "{test}: {done:?}");
    assert_eq!(
        (done.left_out[0].name.as_str(), done.left_out[0].why.as_str()),
        (SAVES, words::CHANGED),
        "{test}"
    );
    // a delete that got no further than its first file, and is finished
    let first = played.app.as_ref().and_then(|a| a.files[0].id).expect("its descriptor");
    let gone = p.fs(fs::remove(first));
    assert!(matches!(gone, Answer::Removed { result: 1 }), "{test}: {gone:?}");
    let whole = FilesDeleted {
        files: 1,
        ..FilesDeleted::default()
    };
    assert_eq!(p.delete(vec![played.clone()]), whole, "{test}");
    let done = p.delete(vec![played]);
    assert_eq!(done.left_out[0].why, words::GONE, "{test}: {done:?}");
    let (_, v) = p.files();
    assert_eq!(sums(&v, own), sums(&before, own), "{test}: every other file as it was");
    assert_eq!(free(p), room, "{test}: its memory is given back");
    format!("{} apps deleted, {SAVES} twice", every_app(p, build))
}

/// The app that saves something installed again, and deleted with every app of the two lists that came with the phone.
/// How many those are.
fn every_app(p: &mut Phone, build: &str) -> usize {
    let test = p.test.clone();
    put_saves(p);
    let (_, v) = p.files();
    let all: Vec<&PhoneApp> = v.apps.iter().filter(|a| listed(a)).collect();
    for &kind in came_with(build) {
        let came = |a: &&&PhoneApp| a.kind == Some(kind) && a.name != SAVES;
        assert!(all.iter().any(|a| came(&a)), "{test}: no {kind:?} came with the phone");
    }
    let done = p.delete(all.iter().filter_map(|a| a.held.clone()).collect());
    let want = FilesDeleted {
        files: all.len() as u32,
        ..FilesDeleted::default()
    };
    assert_eq!(done, want, "{test}");
    let (_, after) = p.files();
    let kept = |f: &PhoneFile| own(f) && !all.iter().any(|a| a.files.contains(&f.view.id));
    assert_eq!(sums(&after, own), sums(&v, kept), "{test}: those and no others");
    // and their folders with them, which the phone would list as apps it does not know
    for id in all.iter().filter_map(|a| a.held.as_ref()?.id) {
        let folder = p.fs(fs::details(id));
        assert!(
            matches!(
                folder,
                Answer::Details {
                    result: fs::NO_OBJECT,
                    ..
                }
            ),
            "{test}: {folder:?}"
        );
    }
    all.len() + 1
}

const CUT_SHORT: &str = "Cut short.gif";

/// A write that was interrupted: the file made in `folder`, and nothing written. It is deleted while it is empty, and left
/// alone once `bytes` are in it.
fn cut_short(p: &mut Phone, folder: &FolderHeld, bytes: &[u8]) {
    let (test, name) = (p.test.clone(), CUT_SHORT);
    let held = |f: &PhoneFile| f.held.clone().expect("a Gallery's file");
    p.make_empty(folder, name);
    let (_, v) = p.files();
    let orphan = named(&v, name).unwrap_or_else(|| panic!("{test}: the file cut short is not listed"));
    assert_eq!(
        (orphan.view.size, orphan.view.marks.as_slice()),
        (0, &[FileMark::CutShort][..]),
        "{test}"
    );
    let empty = held(orphan);
    // something in it by the time it is to be deleted
    if let Some(id) = empty.id {
        // the phone's own word for it, which a delete goes by
        let none = p.fs(fs::read(id, 0, 1));
        assert!(
            matches!(
                none,
                Answer::Read {
                    result: fs::PAST_END,
                    ..
                }
            ),
            "{test}: {none:?}"
        );
        let wrote = p.fs(fs::write(id, 0, bytes));
        assert!(matches!(wrote, Answer::Written { result: 1 }), "{test}: {wrote:?}");
        let some = p.fs(fs::read(id, 0, 1));
        assert!(
            matches!(&some, Answer::Read { result: 1, data } if data[..] == bytes[..1]),
            "{test}: {some:?}"
        );
    } else {
        let folders: Vec<&str> = folder.path.iter().map(String::as_str).collect();
        let path = fs::path(&folders, name);
        p.fs(fs::path_remove(&path));
        let made = p.fs(fs::open_new(&path));
        let Answer::Opened { result: 0, handle } = made else {
            panic!("{test}: {made:?}")
        };
        p.fs(fs::path_write(handle, bytes));
        p.fs(fs::close(handle));
    }
    let done = p.delete(vec![empty]);
    assert_eq!((done.files, done.left_out.len()), (0, 1), "{test}: {done:?}");
    assert_eq!(done.left_out[0].why, words::CHANGED, "{test}: {done:?}");
    let (_, v) = p.files();
    let filled = named(&v, name).unwrap_or_else(|| panic!("{test}: deleted with something in it"));
    assert_eq!(p.delete(vec![held(filled)]).files, 1, "{test}");
    // and one that is still empty
    p.make_empty(folder, name);
    let (_, v) = p.files();
    let orphan = named(&v, name).unwrap_or_else(|| panic!("{test}: the file cut short is not listed"));
    assert_eq!(p.delete(vec![held(orphan)]).files, 1, "{test}");
}

/// Folders made in `into` and deleted (module head). In a frame of its own, as [`on_the_heap`].
#[inline(never)]
fn folders(p: &mut Phone, into: &FolderHeld, item: &Item) {
    let test = p.test.clone();
    let paths = |v: &FilesView| -> Vec<Vec<String>> { v.folders.iter().map(|f| f.held.path.clone()).collect() };
    let at = |v: &FilesView, name: &str| {
        let made = v.folders.iter().find(|f| f.held.path.last().is_some_and(|n| n == name));
        let made = made.unwrap_or_else(|| panic!("{test}: no {name} in {:?}", v.folders));
        assert!(!made.stays, "{test}: {made:?}");
        made.held.clone()
    };
    let (_, first) = p.files();
    let made = p.make(into, "Trip");
    assert_eq!(made.error, None, "{test}");
    assert_eq!(p.make(into, "Trip"), FolderMade::taken("Trip"), "{test}");
    let (_, v) = p.files();
    let trip = at(&v, "Trip");
    assert_eq!(trip.path[..trip.path.len() - 1], into.path, "{test}");
    assert_eq!(p.make(&trip, "Day 2").error, None, "{test}");
    let end = p.install(item, Some(&trip), |_, j| j);
    assert!(matches!(end, Next::Done(_)), "{test}: {end:?}");

    // not with what was not listed in it
    let done = p.delete_all(Vec::new(), vec![trip.clone()]);
    assert_eq!(
        (done.files, done.folders, done.left_out[0].why.as_str()),
        (0, 0, words::FOLDER_CHANGED),
        "{test}"
    );
    let (_, v) = p.files();
    let inside: Vec<FileHeld> = v
        .files
        .iter()
        .filter_map(|f| f.held.clone())
        .filter(|h| h.folder == trip.path)
        .collect();
    assert_eq!(inside.len(), 1, "{test}: {inside:?}");
    let done = p.delete_all(inside, vec![trip, at(&v, "Day 2")]);
    let all = FilesDeleted {
        files: 1,
        folders: 2,
        ..FilesDeleted::default()
    };
    assert_eq!(done, all, "{test}");

    // the phone's own: each stays, with all that is in it
    for own in first.folders.iter().filter(|f| f.stays && !f.held.card) {
        let below = |path: &[String]| path.starts_with(&own.held.path);
        let files = first.files.iter().filter_map(|f| f.held.clone());
        let files = files.filter(|h| !h.card && below(&h.folder)).collect();
        let inner = first.folders.iter().map(|f| f.held.clone());
        let inner: Vec<FolderHeld> = inner.filter(|h| !h.card && below(&h.path)).collect();
        // told by its name, or by one's in it, where the phone itself does not mark every one
        let named = inner.iter().any(|h| predefined::unnamed(&h.path));
        let done = p.delete_all(files, inner);
        assert_eq!(
            (done.files, done.folders),
            (0, 0),
            "{test}: {:?}: {done:?}",
            own.held.path
        );
        let why = if named {
            assert_eq!(done.left_out.len(), 0, "{test}: {done:?}");
            (done.error.as_deref(), words::OWN)
        } else {
            (done.left_out.first().map(|l| l.why.as_str()), words::REFUSED)
        };
        assert_eq!(why.0, Some(why.1), "{test}: {:?}", own.held.path);
    }
    let (_, last) = p.files();
    assert_eq!(paths(&last), paths(&first), "{test}: the folders of before");
    assert_eq!(others(&last, &[]), others(&first, &[]), "{test}: and the files");
}

/// [`Phone::open`]'s phone on the heap, made in a frame of its own: the trial's stays under clippy's stack threshold.
#[inline(never)]
fn on_the_heap(test: &str, build: &str, die: &std::path::Path) -> Box<Phone> {
    Box::new(Phone::open(test, build, die))
}

/// An install that stops half way, the app's second file kept otherwise than it was sent: the next try finds nothing in
/// its way, and the app is there once. In a frame of its own, as [`on_the_heap`].
#[inline(never)]
fn half_made(p: &mut Phone, test: &str) {
    let jar = fixture::jar("NgHalf", 1, "Nokia-MIDlet-Category: Game\r\n");
    let item = Item::new("NgHalf.jar", &jar);
    let spoil = |k: usize, job: Job| match job {
        // the checks, the folder, the JAD made and written, the JAR made, then its writes
        Job::Script(mut s) if k == 5 => {
            if let Some(b) = s.steps[0].payload.last_mut() {
                *b ^= 0xFF;
            }
            Job::Script(s)
        }
        job => job,
    };
    let end = p.install(&item, None, spoil);
    assert!(
        matches!(&end, Next::Stopped(why) if why.contains("differs from what was sent")),
        "{test}: {end:?}"
    );
    let again = p.install(&item, None, |_, j| j);
    assert!(
        matches!(again, Next::Done(_)),
        "{test}: nothing in the next try's way: {again:?}"
    );
    let (_, v) = p.files();
    assert!(named(&v, CUT_SHORT).is_none(), "{test}");
    let games = v.files.iter().filter(|f| f.view.name.as_deref() == Some("NgHalf.jar"));
    assert_eq!(games.count(), 1, "{test}");
}

fn trial(build: &str) {
    let test = format!("phone_changes::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let mut p = on_the_heap(&test, build, &die);
    let (_, first) = p.files();

    // put: into the camera's folder
    let camera = first
        .folders
        .iter()
        .find(|f| matches!(f.folder.last().map(String::as_str), Some("Images" | "Photos")))
        .unwrap_or_else(|| panic!("{test}: no folder of photos in {:?}", first.folders));
    let gif = Item::new("Put here.gif", &fixture::gif());
    let end = p.install(&gif, Some(&camera.held), |_, j| j);
    assert_eq!(
        end,
        Next::Done(format!("Put here.gif: in {}", camera.held.words)),
        "{test}"
    );

    // a photo of the phone's own, where it has a camera
    let camera_on = ngfxe_tests::builds().camera().ids().contains(&build);
    if camera_on {
        let (shoot, capture) = photo(build).rsplit_once(' ').expect("keys");
        p.press(shoot);
        p.rest(4);
        p.press(capture);
        p.rest(25);
        p.press("end end");
    }
    let (r, v) = p.files();
    let put = named(&v, "Put here.gif").unwrap_or_else(|| panic!("{test}: not in the flash"));
    assert_eq!(put.folder, camera.folder, "{test}");
    assert_eq!(
        r.row(&put.view.id).map(|r| r.data.clone()),
        Some(gif.bytes.clone()),
        "{test}"
    );
    let before = others(&first, &[]);
    let new: Vec<&PhoneFile> = v
        .files
        .iter()
        .filter(|f| f.held.is_some() && f.view.name.as_deref() != Some("Put here.gif"))
        .filter(|f| !before.contains_key(&(f.folder.clone(), f.view.name.clone().unwrap_or_default())))
        .collect();
    let shot: Option<&PhoneFile> = match (camera_on, new.as_slice()) {
        (true, [shot]) => Some(*shot),
        (false, []) => None,
        _ => panic!("{test}: the photo alone is new, not {new:?}"),
    };
    let came = first
        .files
        .iter()
        .find(|f| f.held.is_some())
        .unwrap_or_else(|| panic!("{test}: no file in the Gallery"));

    // deleted: the picture, the photo, and a file that came with the phone
    let held = |f: &PhoneFile| f.held.clone().expect("a Gallery's file");
    let gone: Vec<&PhoneFile> = [Some(put), shot, Some(came)].into_iter().flatten().collect();
    let chosen: Vec<FileHeld> = gone.iter().map(|f| held(f)).collect();
    let done = p.delete(chosen.clone());
    assert_eq!(
        done,
        FilesDeleted {
            files: chosen.len() as u32,
            ..FilesDeleted::default()
        },
        "{test}"
    );
    let (_, after) = p.files();
    let names: Vec<String> = gone.iter().filter_map(|f| f.view.name.clone()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    assert_eq!(others(&after, &[]), others(&v, &names), "{test}: those and no others");

    // again: they are gone; and a file in the first one's place is left alone
    let done = p.delete(chosen.clone());
    assert_eq!((done.files, done.left_out.len()), (0, chosen.len()), "{test}: {done:?}");
    assert!(done.left_out.iter().all(|l| l.why == words::GONE), "{test}: {done:?}");
    let mut other = gif.clone();
    // another colour
    other.bytes[13] ^= 0x40;
    let end = p.install(&other, Some(&camera.held), |_, j| j);
    assert!(matches!(end, Next::Done(_)), "{test}: {end:?}");
    let (_, v) = p.files();
    let now = named(&v, "Put here.gif").unwrap_or_else(|| panic!("{test}: not in the flash"));
    let stale = FileHeld {
        id: held(now).id,
        ..chosen[0].clone()
    };
    let done = p.delete(vec![stale]);
    assert_eq!(done.left_out[0].why, words::CHANGED, "{test}: {done:?}");

    cut_short(&mut p, &camera.held, &gif.bytes);
    folders(&mut p, &camera.held, &gif);
    let apps = java_apps(&mut p, build);

    half_made(&mut p, &test);
    say(&format!(
        "{test}: PASS (put into {}, deleted with {}a file of {}; folders made and deleted there; {apps}; a half-made app \
         taken back)",
        camera.held.words,
        if camera_on { "a photo and " } else { "" },
        came.folder.join("/"),
    ));
}

macro_rules! trials {
    ($($t:ident => $build:literal;)*) => {
        $(
            #[doc = concat!("Files changed on the ", $build, " die.")]
            #[test]
            #[ignore = "a firmware trial: the default tier's personal-data step (cargo xtask validate --tier default)"]
            fn $t() {
                trial($build);
            }
        )*
    };
}

trials! {
    phone_changes_on_nhl4jx_v0541 => "nhl4jx-v0541";
    phone_changes_on_npl5_v0317 => "npl5-v0317";
    phone_changes_on_rh19_v0631 => "rh19-v0631";
    phone_changes_on_rh20_0634 => "rh20-0634";
    phone_changes_on_rh37_v0622 => "rh37-v0622";
    phone_changes_on_rm30_v0522 => "rm30-v0522";
    phone_changes_on_rm30_v0352 => "rm30-v0352";
    phone_changes_on_rm37_0440 => "rm37-0440";
}

#[cfg(feature = "tiku")]
trials! {
    phone_changes_on_rh12_v0550 => "rh12-v0550";
}
