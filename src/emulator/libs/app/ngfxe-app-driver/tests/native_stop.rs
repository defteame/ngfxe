// SPDX-License-Identifier: MPL-2.0

//! The desktop app's process ended in the middle of a phone's first Stop, with the 6230's die (its memory is two files, its
//! NOR and its NAND): the phone starts again whatever was written until then, from a memory that is whole, both files of it
//! or none.
//!
//! Each round runs the app's core in a process of its own (this program again, told where by [`CHILD`]), which starts the
//! phone for the first time and stops it; the test looks at the phone's folder meanwhile and ends that process the moment a
//! file is there: each file beside its place, the note that names them all, each file in its place.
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
    open: Value,
}

impl App {
    fn new(at: &Path, die: &Path) -> App {
        let roots = Roots::under(at);
        std::fs::create_dir_all(&roots.config).unwrap();
        std::fs::create_dir_all(&roots.caches[0]).unwrap();
        let (tx, rx) = channel();
        let mut options = Options::new(roots, false);
        options.image = Some(die.to_path_buf());
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let mut app = App {
            core,
            rx,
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
