// SPDX-License-Identifier: MPL-2.0

//! What becomes of the files a picker copied for the app, or another app shared with it (`Options::owns_picks`: a system
//! that gives an app documents and no paths): each copy goes once the core has read it, whatever came of it. One that is
//! still to be read stays: files picked for a memory card until they go onto it, firmware files until the page shows them
//! no more. An image, a picture or a sound taken in is kept in the data folder, an image with what lies beside it. Where
//! the files are the person's own, none of them is touched. No firmware: the images are synthetic.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files and its clock"
)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{Ask, Dialogs, NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_app_shell::zip::Zip;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::synth::mcu;
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(120);

struct Tap(Mutex<Sender<Value>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v["event"].clone());
    }
    fn frame(&self, _message: Vec<u8>) {}
}

/// Every dialog answered with what was laid out for it last.
#[derive(Default)]
struct Answer(Mutex<Vec<PathBuf>>);

impl Dialogs for Answer {
    fn ask(&self, _: &Ask) -> Vec<PathBuf> {
        self.0.lock().unwrap().clone()
    }
    fn open_folder(&self, _: &Path) {}
}

/// A core whose picks are copies of its own (`owns`) or the person's files, and the folder they are laid in.
struct App {
    core: NativeCore,
    events: Receiver<Value>,
    answer: Arc<Answer>,
    roots: Roots,
    picks: PathBuf,
}

impl App {
    fn start(dir: &Path, owns: bool) -> App {
        let roots = Roots::under(&dir.join("app"));
        std::fs::create_dir_all(&roots.config).unwrap();
        let (tx, events) = channel();
        let answer = Arc::new(Answer::default());
        let mut options = Options::new(roots.clone(), false);
        options.owns_picks = owns;
        options.dialogs = Arc::clone(&answer) as Arc<dyn Dialogs>;
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let app = App {
            core,
            events,
            answer,
            roots,
            picks: dir.join("picks"),
        };
        app.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        app.next("library", |e| e["busy"] == false);
        app
    }

    fn send(&self, c: Value) {
        self.core
            .post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    }

    fn next(&self, kind: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.events.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(e) if e["type"] == kind && pick(&e) => return e,
                Ok(_) => {}
                Err(_) => panic!("{kind}: nothing within {} s", LONG.as_secs()),
            }
        }
    }

    /// The pick `n` laid out as the picker's copies are: each file in the folder `n`.
    fn lay(&self, n: &str, files: &[(&str, &[u8])]) -> Vec<PathBuf> {
        let at = self.picks.join(n);
        let all: Vec<PathBuf> = files.iter().map(|(name, _)| at.join(name)).collect();
        for (to, (_, bytes)) in all.iter().zip(files) {
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, bytes).unwrap();
        }
        all
    }

    /// `paths` picked for `what`: what the core says of them, an event of the type `kind`.
    fn pick(&self, what: &str, paths: &[PathBuf], kind: &str) -> Value {
        *self.answer.0.lock().unwrap() = paths.to_vec();
        self.send(json!({ "type": "pick", "what": what }));
        self.next(kind, |_| true)
    }

    /// The copies of the pick `n` go soon, with their folder.
    fn gone(&self, n: &str) {
        let (at, t) = (self.picks.join(n), Instant::now());
        while at.exists() {
            assert!(t.elapsed() < LONG, "{n}: its copies are there still");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The pick `n` stays: a copy that is deleted goes within moments.
    fn stays(&self, paths: &[PathBuf]) {
        std::thread::sleep(Duration::from_millis(300));
        for p in paths {
            assert!(p.exists(), "{} is gone", p.display());
        }
    }
}

/// A synthetic image a phone ngfxe runs takes: an RH-20's identity block over the spin image, `n` making it its own.
fn runnable(n: u8) -> Vec<u8> {
    let mut img = mcu::spin(0x4000);
    mcu::stamp(&mut img, &["V 04.08\n23-09-26\nRH-20\n(test)"]);
    img[0x3FF0] = n;
    img
}

fn phone_zip(name: &str) -> Vec<u8> {
    let mut z = Zip::new();
    z.add(&format!("{name}/media/upp.nor"), &[0xA5; 4096], 1_790_000_000)
        .unwrap();
    z.finish().unwrap()
}

/// The files below `at`, by their paths in it.
fn below(at: &Path) -> Vec<String> {
    let mut all: Vec<String> = ngfxe_app_shell::native::folders::walk(at, "", 100)
        .into_iter()
        .map(|(rel, _)| rel.trim_start_matches('/').to_owned())
        .collect();
    all.sort();
    all
}

#[test]
fn a_picked_copy_goes_once_the_core_has_read_it() {
    let dir = TempDir::new("native-picks").unwrap();
    let app = App::start(dir.path(), true);
    // a phone's zip, taken in
    let zip = app.lay("1", &[("desk.zip", &phone_zip("desk"))]);
    assert_eq!(app.pick("instance", &zip, "import_report")["phones"], 1);
    app.gone("1");
    assert!(app.roots.phones().join("desk").join("media").join("upp.nor").exists());
    // the same again, refused
    let zip = app.lay("2", &[("desk.zip", &phone_zip("desk"))]);
    let r = app.pick("instance", &zip, "import_report");
    assert_eq!(r["left_out"].as_array().map(Vec::len), Some(1), "{r}");
    app.gone("2");
    // an image with its NAND, and a file that is none: the two kept in the data folder, nothing left where they came
    let images = app.lay(
        "3",
        &[
            ("a.nor", &runnable(1)),
            ("a.nand", &[0xFF; 64]),
            ("notes.bin", b"notes"),
        ],
    );
    let r = app.pick("images", &images, "import_report");
    assert_eq!((&r["images"], &r["media"]), (&json!(1), &json!(1)), "{r}");
    app.gone("3");
    assert_eq!(below(&app.roots.images()), ["1/a.nand", "1/a.nor"]);
    // a folder with the same: its NAND comes with it too, and the folder's other files go
    app.lay(
        "4",
        &[
            ("Mine/b.nor", &runnable(2)),
            ("Mine/b.nand", &[0xFE; 64]),
            ("Mine/more/readme.txt", b"words"),
        ],
    );
    let r = app.pick("folder", &[app.picks.join("4").join("Mine")], "import_report");
    assert_eq!((&r["images"], &r["media"]), (&json!(1), &json!(1)), "{r}");
    app.gone("4");
    assert_eq!(
        below(&app.roots.images()),
        ["1/a.nand", "1/a.nor", "2/b.nand", "2/b.nor"]
    );
    // a picture for the camera: kept, its copy moved
    let picture = app.lay("5", &[("view.png", b"no picture, which is said elsewhere")]);
    let at = app.pick("camera", &picture, "imported")["path"]
        .as_str()
        .unwrap()
        .to_owned();
    app.gone("5");
    assert!(
        Path::new(&at).starts_with(app.roots.media()) && Path::new(&at).exists(),
        "{at}"
    );
    // content with no phone to take it, and a skin that is none
    let game = app.lay("6", &[("game.jar", b"PK"), ("song.mid", b"MThd")]);
    app.pick("content", &game, "notice");
    app.gone("6");
    let skin = app.lay("7", &[("my.ngfxe-skin", b"no skin")]);
    app.pick("skin", &skin, "import_report");
    app.gone("7");
    // shared by another app
    let shared = app.lay("8", &[("car.zip", &phone_zip("car"))]);
    app.core.dropped(&shared);
    assert_eq!(app.next("import_report", |_| true)["phones"], 1);
    app.gone("8");
    app.core.stop();
}

#[test]
fn a_picked_copy_that_is_read_later_waits_for_it() {
    let dir = TempDir::new("native-picks-later").unwrap();
    let app = App::start(dir.path(), true);
    let card_files = |n: &str| {
        let songs = app.lay(n, &[("a.mid", b"MThd"), ("b.mid", b"MThd")]);
        *app.answer.0.lock().unwrap() = songs.clone();
        app.send(json!({ "type": "pick_card_files" }));
        assert_eq!(app.next("memory_card", |_| true)["done"], true);
        songs
    };
    // for a card: until they go onto it, or others are picked in their place
    let first = card_files("1");
    app.stays(&first);
    let second = card_files("2");
    app.gone("1");
    app.stays(&second);
    app.send(json!({ "type": "card_add", "key": "no-such-phone" }));
    app.gone("2");
    // a card made of files reads them off the core's thread
    let whole = app.lay("3", &[("c.mid", b"MThd")]);
    *app.answer.0.lock().unwrap() = whole;
    app.send(json!({ "type": "make_card", "from": "files", "mb": 32 }));
    assert_eq!(app.next("memory_card", |_| true)["done"], true);
    app.gone("3");
    // for a build: as long as the page shows them
    let package = app.lay("4", &[("package.exe", &[7; 4096]), ("other.exe", &[8; 4096])]);
    let shown = app.pick("firmware", &package, "firmware_files");
    assert_eq!(shown["files"].as_array().map(Vec::len), Some(2), "{shown}");
    app.stays(&package);
    app.send(json!({ "type": "let_go_firmware", "paths": [package[0].display().to_string()] }));
    app.stays(&package[1..]);
    assert!(!package[0].exists());
    app.send(json!({ "type": "let_go_firmware", "paths": [package[1].display().to_string()] }));
    app.gone("4");
    // and a core that ends leaves none that waited
    let last = card_files("5");
    app.stays(&last);
    let (picks, core) = (app.picks.clone(), app.core);
    core.stop();
    let t = Instant::now();
    while picks.join("5").exists() {
        assert!(t.elapsed() < LONG, "left by the core that ended");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A copy the system gives an error for when it is read, and one that is not there any more, as in a cache that was
/// cleared: what lay beside them goes all the same, and nothing is taken in.
#[cfg(target_os = "linux")]
#[test]
fn a_picked_copy_goes_too_when_its_reading_breaks_off() {
    let dir = TempDir::new("native-picks-broken").unwrap();
    let app = App::start(dir.path(), true);
    let started = below(&dir.path().join("app"));
    // the first page of a process is nobody's: reading it is an error of the device's
    let broken = |n: &str, name: &str| {
        let beside = app.lay(n, &[("beside.nor", &runnable(1)[..0x100])]);
        let at = beside[0].with_file_name(name);
        std::os::unix::fs::symlink("/proc/self/mem", &at).unwrap();
        assert!(std::fs::read(&at).is_err());
        vec![at, beside[0].clone()]
    };
    let vanished = |n: &str, name: &str| {
        let all = app.lay(n, &[(name, b"cleared"), ("beside.nor", b"there")]);
        std::fs::remove_file(&all[0]).unwrap();
        all
    };
    let mut n = 0;
    for (what, name) in [
        ("instance", "desk.zip"),
        ("images", "a.nor"),
        ("skin", "my.ngfxe-skin"),
        ("content", "game.jar"),
    ] {
        for lay in [&broken as &dyn Fn(&str, &str) -> Vec<PathBuf>, &vanished] {
            n += 1;
            let at = n.to_string();
            *app.answer.0.lock().unwrap() = lay(&at, name);
            app.send(json!({ "type": "pick", "what": what }));
            app.gone(&at);
        }
    }
    // a folder's file, and a shared one
    broken("folder", "a.nor");
    *app.answer.0.lock().unwrap() = vec![app.picks.join("folder")];
    app.send(json!({ "type": "pick", "what": "folder" }));
    app.gone("folder");
    app.core.dropped(&broken("shared", "desk.zip"));
    app.gone("shared");
    // a card's
    *app.answer.0.lock().unwrap() = broken("card", "a.mid");
    app.send(json!({ "type": "make_card", "from": "files", "mb": 32 }));
    app.gone("card");
    // a build's: shown for what it is, and gone with the page's list
    let package = broken("package", "package.exe");
    let shown = app.pick("firmware", &package, "firmware_files");
    assert_eq!(shown["files"].as_array().map(Vec::len), Some(2), "{shown}");
    let paths: Vec<String> = package.iter().map(|p| p.display().to_string()).collect();
    app.send(json!({ "type": "let_go_firmware", "paths": paths }));
    app.gone("package");
    app.core.stop();
    assert!(
        Path::new("/proc/self/mem").exists(),
        "what a copy points at is not touched"
    );
    let kept: Vec<String> = below(&dir.path().join("app"));
    let new: Vec<&String> = kept
        .iter()
        .filter(|f| !started.contains(f) && !f.starts_with("config/"))
        .collect();
    assert!(new.is_empty(), "taken in: {new:?}");
}

#[test]
fn a_person_s_own_files_stay_where_they_are() {
    let dir = TempDir::new("native-picks-own").unwrap();
    let app = App::start(dir.path(), false);
    let all = app.lay(
        "1",
        &[
            ("desk.zip", &phone_zip("desk")),
            ("a.nor", &runnable(1)),
            ("a.nand", &[0xFF; 64]),
            ("view.png", b"a picture"),
            ("song.mid", b"MThd"),
            ("package.exe", &[7; 4096]),
        ],
    );
    app.pick("images", &all[..3], "import_report");
    app.pick("camera", &all[3..4], "imported");
    app.pick("content", &all[4..5], "notice");
    app.pick("firmware", &all[5..], "firmware_files");
    app.send(json!({ "type": "let_go_firmware", "paths": [all[5].display().to_string()] }));
    app.core.dropped(&all[..1]);
    app.next("import_report", |_| true);
    app.stays(&all);
    assert!(!app.roots.images().exists() && !app.roots.media().exists());
    app.core.stop();
}
