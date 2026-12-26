// SPDX-License-Identifier: MPL-2.0

//! The desktop app's process ended in the middle of a phone's first Stop, with the 6230's die (its memory is two files, its
//! NOR and its NAND): the phone starts again whatever was written until then, from a memory that is whole, both files of it
//! or none.
//!
//! Each round runs the app's core in a process of its own (this program again, told where by [`CHILD`]), which starts the
//! phone for the first time and stops it; the test looks at the phone's folder meanwhile and ends that process the moment a
//! file is there: each file beside its place, the note that names them all, each file in its place.
//!
//! And a phone made from the NOR alone, which its page says starts without its Gallery: it starts with an erased NAND, that
//! it formats and keeps, and goes on from what it kept, from a snapshot of its first session and on another computer; a
//! phone whose memory, or whose image, had a NAND and lost it is refused in plain words, and nothing of it changes.
//!
//! The tests run one at a time (`--test-threads=1` in the gate's row): a process is ended the moment a file is seen,
//! which another phone at full speed beside it would make late.
//!
//! Skips loudly without the die, and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its processes, its files, its words and its clock"
)]

#[allow(dead_code, reason = "each test file uses its own part")]
mod support;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::scratch::TempDir;
use serde_json::{Value, json};

/// The folder a process that is to be ended works in.
const CHILD: &str = "NGFXE_FIRST_STOP";
const LONG: Duration = Duration::from_secs(300);
/// How many apps may be through before a file is seen.
const TRIES: usize = 20;

/// What is in the phone's folder when the process is ended, in the order the files come.
const CUTS: [&str; 5] = [
    "media/upp.nor.next.tmp",
    "media/upp.nand.next.tmp",
    "kept.commit",
    "media/upp.nor",
    "media/upp.nand",
];

struct Tap(Mutex<Sender<Value>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v["event"].clone());
    }
    fn frame(&self, _message: Vec<u8>) {}
}

/// The app's core over the folder `at`, the image `die` known to it.
struct App {
    core: NativeCore,
    rx: Receiver<Value>,
    /// The phones' folder.
    at: PathBuf,
    open: Value,
}

impl App {
    fn new(at: &Path, die: &Path) -> App {
        let roots = Roots::under(at);
        std::fs::create_dir_all(&roots.config).unwrap();
        std::fs::create_dir_all(&roots.caches[0]).unwrap();
        let phones = roots.phones();
        let (tx, rx) = channel();
        let mut options = Options::new(roots, false);
        options.image = Some(die.to_path_buf());
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let mut app = App {
            core,
            rx,
            at: phones,
            open: Value::Null,
        };
        app.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        let lib = app.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        let key = die.display().to_string();
        let all = lib["options"].as_array().expect("the options");
        let mut options = all.iter().find(|o| o[0] == json!(key)).expect("the image's options")[1].clone();
        options["keep_state"] = json!(true);
        options["sound"] = json!(false);
        app.open = json!({ "type": "open", "key": key, "options": options, "from": "kept", "dsp": "lle" });
        app
    }

    fn send(&self, c: Value) {
        self.core
            .post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    }

    fn next(&self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(e) if pick(&e) => return e,
                Ok(e) => assert!(e["type"] != "failed" && e["type"] != "panic", "{what}: {e}"),
                Err(_) => panic!("{what}: nothing within {} s", LONG.as_secs()),
            }
        }
    }

    /// The phone started, or why it was not; its folder.
    fn start(&self) -> Result<PathBuf, String> {
        self.send(self.open.clone());
        let mut dir = PathBuf::new();
        loop {
            let e = self.next("the start", |e| e["type"] == "opened" || e["type"] == "state");
            if e["type"] == "opened" {
                dir = PathBuf::from(e["folder"].as_str().expect("its folder"));
            } else if e["state"] == "running" {
                return Ok(dir);
            } else if e["state"] != "opening" && e["state"] != "closed" {
                return Err(e.to_string());
            }
        }
    }

    /// The phone `name` made from the image: it is the one started from here on. Its folder.
    fn makes(&mut self, name: &str) -> PathBuf {
        let (image, options) = (&self.open["key"], &self.open["options"]);
        self.send(json!({ "type": "make_phone", "image": image, "name": name, "options": options, "dsp": "lle" }));
        let made = self.next("the phone made", |e| e["type"] == "made");
        self.is_for(made["key"].as_str().expect("its key"))
    }

    /// The phone at `key` is the one started from here on. Its folder.
    fn is_for(&mut self, key: &str) -> PathBuf {
        self.open["key"] = json!(key);
        let slug = key.strip_prefix("phone:").expect("a phone's key");
        self.at.join(slug)
    }

    /// The phone started and run at full speed for `steps`.
    fn runs(&self, steps: u64) -> Result<(), String> {
        self.start()?;
        self.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
        let from = self.next("a status", |e| e["type"] == "status" && e["steps"].is_u64());
        let to = from["steps"].as_u64().unwrap_or_default() + steps;
        self.next("its steps", |e| {
            e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= to)
        });
        Ok(())
    }

    /// The phone stopped, its files written.
    fn stop(self) {
        self.send(json!({ "type": "phone", "cmd": "close" }));
        self.next("closed", |e| e["type"] == "library" && e["busy"] == false);
        self.core.stop();
    }
}

/// The phone's folder under the app's folder `at`, once there is one.
fn phone_in(at: &Path) -> Option<PathBuf> {
    let all = std::fs::read_dir(Roots::under(at).phones()).ok()?;
    all.flatten().map(|e| e.path()).find(|p| p.is_dir())
}

/// This program again, as the app that is to be ended: it starts the phone for the first time and stops it.
fn app_apart(test: &str, at: &Path) -> Child {
    Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", test, "--ignored"])
        .env(CHILD, at)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the app's process")
}

/// The files of the kept state in the phone's folder `dir`, by their names there.
fn left(dir: &Path) -> Vec<String> {
    let names = |d: &Path, top: &str| -> Vec<String> {
        let all = std::fs::read_dir(d).into_iter().flatten().flatten();
        all.map(|e| format!("{top}{}", e.file_name().to_string_lossy()))
            .collect()
    };
    let mut all = names(&dir.join("media"), "media/");
    all.extend(
        names(dir, "")
            .into_iter()
            .filter(|n| n.starts_with("kept") || n.starts_with("rtc")),
    );
    all.sort();
    all
}

/// The folder of an app ended the moment the file `at` was in its phone's folder. The note that names the files is there
/// for a moment only: an app that was through before it was seen is followed by another.
fn ended_at(test: &str, at: &str) -> TempDir {
    for _ in 0..TRIES {
        let scratch = TempDir::new("native-stop").expect("a scratch directory");
        let mut app = app_apart(test, scratch.path());
        let t = Instant::now();
        loop {
            if phone_in(scratch.path()).is_some_and(|d| d.join(at).exists()) {
                app.kill().expect("the process ended");
                app.wait().expect("the process gone");
                return scratch;
            }
            if let Some(code) = app.try_wait().expect("the process") {
                assert!(code.success(), "{at}: the app ended by itself with {code}");
                eprintln!("{test}: {at}: not seen before the app was through, once more");
                break;
            }
            assert!(t.elapsed() < LONG, "{at}: never there");
        }
    }
    panic!("{at}: not seen in {TRIES} apps");
}

#[test]
#[ignore = "a firmware trial: the default tier's features-tiku-app-stop step (cargo xtask validate --tier default)"]
fn a_phone_starts_again_wherever_its_first_stop_was_cut() {
    let test = "a_phone_starts_again_wherever_its_first_stop_was_cut";
    let Some(die) = support::die_of("rh12-v0550", test) else {
        return;
    };
    if let Some(at) = std::env::var_os(CHILD) {
        let app = App::new(Path::new(&at), &die);
        app.start().expect("its first start");
        app.stop();
        return;
    }
    let mut cut = 0;
    for at in CUTS {
        let scratch = ended_at(test, at);
        let dir = phone_in(scratch.path()).expect("the phone's folder");
        let there = left(&dir);
        cut += usize::from(!there.contains(&"media/upp.nand".to_owned()) || there.contains(&"kept.commit".to_owned()));
        let app = App::new(scratch.path(), &die);
        let started = app.start();
        eprintln!("{test}: ended at {at}: left {there:?}: {started:?}");
        assert_eq!(started.as_ref(), Ok(&dir), "ended at {at}, which left {there:?}");
        // its memory is both files, where the note that names them was written or both were in place, or none, until this
        // session's first state
        let now = left(&dir);
        let media = |of: &[String]| ["media/upp.nor", "media/upp.nand"].map(|f| of.iter().any(|n| n == f));
        let kept = there.iter().any(|n| n == "kept.commit") || media(&there) == [true; 2];
        assert_eq!(media(&now), [kept; 2], "ended at {at}: {now:?}");
        app.stop();
        assert!(dir.join("media/upp.nor").exists() && dir.join("media/upp.nand").exists());
    }
    assert!(
        cut >= 3,
        "the process was ended before its state was whole {cut} times only"
    );
}

/// How far a first start runs: the phone has formatted its NAND.
const FORMATTED: u64 = 200_000_000;

/// The phone's two memory files in its folder `dir`.
fn memory(dir: &Path) -> [Option<Vec<u8>>; 2] {
    ["media/upp.nor", "media/upp.nand"].map(|f| std::fs::read(dir.join(f)).ok())
}

/// The refusal of a start from a phone or an image that lost its NAND: a person's words, that say what is missing and what
/// can be done, and name no file.
fn plainly(started: &Result<(), String>, way_on: &str) {
    let why = started.as_ref().expect_err("a phone that lost its NAND started");
    assert!(
        why.contains("its NAND, so it wasn't started and nothing was changed") && why.contains(way_on),
        "{why}"
    );
    assert!(!why.contains(".nand") && !why.contains(".nor"), "a file's name: {why}");
}

#[test]
#[ignore = "a firmware trial: the default tier's features-tiku-app-stop step (cargo xtask validate --tier default)"]
fn a_phone_made_from_its_nor_alone_starts_with_an_erased_nand() {
    let test = "a_phone_made_from_its_nor_alone_starts_with_an_erased_nand";
    let Some(die) = support::die_of("rh12-v0550", test) else {
        return;
    };
    let scratch = TempDir::new("native-nor-alone").expect("a scratch directory");
    let at = scratch.path().join("app");
    let nor = scratch.path().join("mine.nor");
    std::fs::copy(&die, &nor).expect("the NOR alone");
    let lay_nand = || std::fs::copy(die.with_extension("nand"), nor.with_extension("nand")).expect("its NAND");

    // its first start, from the image: the NAND it formats is kept with its NOR
    let mut app = App::new(&at, &nor);
    let dir = app.makes("Alone");
    app.runs(FORMATTED).expect("its first start");
    app.send(json!({ "type": "phone", "cmd": "save_snapshot" }));
    let snaps = app.next("the snapshot", |e| {
        e["type"] == "snapshots" && e["list"][0]["file"].is_string()
    });
    let snap = snaps["list"][0]["file"].clone();
    app.stop();
    let kept = memory(&dir);
    let nand = kept[1].as_ref().expect("its NAND kept");
    assert_eq!(
        nand.len() as u64,
        std::fs::metadata(die.with_extension("nand")).unwrap().len()
    );
    assert!(nand.iter().any(|&b| b != 0xFF), "the phone left its NAND erased");

    // from what it kept, and from the snapshot of its first session, whose start had no NAND
    for from in [json!("kept"), json!({ "snapshot": snap })] {
        let mut app = App::new(&at, &nor);
        app.is_for("phone:alone");
        app.open["from"] = from.clone();
        app.runs(1_000_000).unwrap_or_else(|why| panic!("from {from}: {why}"));
        app.stop();
        assert!(memory(&dir).iter().all(Option::is_some), "from {from}");
    }

    // the NAND lost: refused, its NOR as it was, whatever its image came without; the snapshot has it still
    let lost = dir.join("media/upp.nand");
    std::fs::remove_file(&lost).unwrap();
    let left = memory(&dir);
    let mut app = App::new(&at, &nor);
    app.is_for("phone:alone");
    plainly(&app.runs(1), "reset it to its factory state");
    assert_eq!(memory(&dir), left, "nothing was changed");
    // reset, it is as it was made
    app.send(json!({ "type": "reset", "key": "phone:alone" }));
    app.next("the reset", |e| e["type"] == "library" && e["busy"] == false);
    app.runs(1_000_000).expect("its start once it was reset");
    app.stop();

    // one made from both files, the image's NAND gone before its first start: refused
    lay_nand();
    let mut app = App::new(&at, &nor);
    let whole = app.makes("Whole");
    std::fs::remove_file(nor.with_extension("nand")).unwrap();
    plainly(&app.runs(1), "Add both files of the image together");
    assert_eq!(memory(&whole), [None, None], "nothing was written");
    lay_nand();
    app.runs(1_000_000).expect("its start with both files back");
    app.stop();
}
