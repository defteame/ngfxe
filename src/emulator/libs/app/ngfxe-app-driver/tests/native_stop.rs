// SPDX-License-Identifier: MPL-2.0

//! The desktop app's process ended in the middle of a phone's first Stop, with the 6230's die (its memory is two files, its
//! NOR and its NAND): the phone starts again whatever was written until then, from a memory that is whole, both files of it
//! or none.
//!
//! Each round runs the app's core in a process of its own (this program again, told where by [`CHILD`]), which starts the
//! phone for the first time and stops it; the test looks at the phone's folder meanwhile and ends that process at one step
//! of the write: each memory file beside its place, the note that names them all, each memory file in its place. From the
//! note on, a folder that lies where a file goes keeps the app at its step, on a fast computer as on a slow one.
//!
//! And a phone made from the NOR alone, which its page says starts without its Gallery: it starts with an erased NAND, that
//! it formats and keeps, and goes on from what it kept, from a snapshot of its first session and on another computer; a
//! phone whose memory, or whose image, had a NAND and lost it is refused in plain words, and nothing of it changes.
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
/// The file such a process cannot put in its place ([`Cut::held`]).
const HELD: &str = "NGFXE_FIRST_STOP_HELD";
const LONG: Duration = Duration::from_secs(300);
/// How many apps may be past a step before one is ended at it.
const TRIES: usize = 20;

/// The note that names the files of a write: they are the phone's from the moment it is there.
const NOTE: &str = "kept.commit";

/// A step of the first Stop, where the process is ended.
struct Cut {
    /// The files that are there then.
    there: &'static [&'static str],
    /// The file whose place a folder takes, so that the app gets no further than this step.
    held: Option<&'static str>,
    /// Whether the phone has its memory then: from the note on. Before it the note is not there yet.
    kept: bool,
}

/// The steps, in the order they come: the NOR is the first file that takes its place, the NAND the last.
const CUTS: [Cut; 5] = [
    Cut {
        there: &["media/upp.nor.next.tmp"],
        held: None,
        kept: false,
    },
    Cut {
        there: &["media/upp.nand.next.tmp"],
        held: None,
        kept: false,
    },
    Cut {
        there: &[NOTE, "media/upp.nor.next.tmp", "media/upp.nand.next.tmp"],
        held: Some("media/upp.nor"),
        kept: true,
    },
    Cut {
        there: &[NOTE, "media/upp.nor", "media/upp.nand.next.tmp"],
        held: Some("media/upp.nand"),
        kept: true,
    },
    Cut {
        there: &["media/upp.nor", "media/upp.nand"],
        held: None,
        kept: true,
    },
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
    /// Where an export goes.
    zip: PathBuf,
    open: Value,
}

/// Every dialog answered with the one file `0` (a save dialog's).
struct SaveTo(PathBuf);

impl ngfxe_app_shell::native::dialogs::Dialogs for SaveTo {
    fn ask(&self, _: &ngfxe_app_shell::native::dialogs::Ask) -> Vec<PathBuf> {
        vec![self.0.clone()]
    }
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
        let zip = at.join("exported.zip");
        options.dialogs = Arc::new(SaveTo(zip.clone()));
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let mut app = App {
            core,
            rx,
            at: phones,
            zip,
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

/// This program again, as the app that is to be ended: it starts the phone for the first time and stops it, with a folder
/// in the place of the file `held`.
fn app_apart(test: &str, at: &Path, held: Option<&str>) -> Child {
    Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", test, "--ignored"])
        .env(CHILD, at)
        .envs(held.map(|f| (HELD, f)))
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

/// The folder of an app ended at the step `cut`. What it left says whether it was: before the note nothing holds the app,
/// which may have gone on after the look at its folder, and is followed by another then.
fn ended_at(test: &str, cut: &Cut) -> TempDir {
    let there = cut.there;
    for _ in 0..TRIES {
        let scratch = TempDir::new("native-stop").expect("a scratch directory");
        let at_it = || {
            phone_in(scratch.path())
                .filter(|d| there.iter().all(|f| d.join(f).is_file()) && (cut.kept || !d.join(NOTE).exists()))
        };
        let mut app = app_apart(test, scratch.path(), cut.held);
        let t = Instant::now();
        while at_it().is_none() {
            if let Some(code) = app.try_wait().expect("the process") {
                assert!(code.success(), "{there:?}: the app ended by itself with {code}");
                break;
            }
            assert!(t.elapsed() < LONG, "{there:?}: never there");
        }
        app.kill().expect("the process ended");
        app.wait().expect("the process gone");
        if let Some(dir) = at_it() {
            if let Some(held) = cut.held {
                std::fs::remove_dir(dir.join(held)).expect("the folder in its place");
            }
            return scratch;
        }
        eprintln!("{test}: {there:?}: the app was past it, once more");
    }
    panic!("{there:?}: no app of {TRIES} was ended there");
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
        let dir = app.start().expect("its first start");
        if let Some(held) = std::env::var_os(HELD) {
            std::fs::create_dir_all(dir.join("media")).expect("its media folder");
            std::fs::create_dir(dir.join(held)).expect("a folder in the file's place");
        }
        app.stop();
        return;
    }
    for cut in &CUTS {
        let at = cut.there;
        let scratch = ended_at(test, cut);
        let dir = phone_in(scratch.path()).expect("the phone's folder");
        let there = left(&dir);
        let app = App::new(scratch.path(), &die);
        let started = app.start();
        eprintln!("{test}: ended at {at:?}: left {there:?}: {started:?}");
        assert_eq!(started.as_ref(), Ok(&dir), "ended at {at:?}, which left {there:?}");
        // its memory is both files, where the note that names them was written, or none, until this session's first state
        let now = left(&dir);
        let media = ["media/upp.nor", "media/upp.nand"].map(|f| now.iter().any(|n| n == f));
        assert_eq!(media, [cut.kept; 2], "ended at {at:?}: {now:?}");
        app.stop();
        assert!(dir.join("media/upp.nor").exists() && dir.join("media/upp.nand").exists());
    }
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
    // its export ends without a file: taken in again, the rest would never start
    app.send(json!({ "type": "export", "key": "phone:alone" }));
    let why = app.next("the export's end", |e| e["type"] == "failed" || e["type"] == "saved");
    assert_eq!(
        why["message"],
        "Export: a part of the phone's memory is missing, its NAND"
    );
    assert!(!app.zip.exists(), "no zip of a part");
    app.send(json!({ "type": "copy_phone", "key": "phone:alone", "name": "Copy" }));
    let why = app.next("the duplicate's end", |e| e["type"] == "failed" || e["type"] == "made");
    assert_eq!(
        why["message"],
        "The phone was not duplicated: a part of the phone's memory is missing, its NAND"
    );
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

    // ... and its own NAND gone after that: refused as the other was
    std::fs::remove_file(whole.join("media/upp.nand")).unwrap();
    let left = memory(&whole);
    let mut app = App::new(&at, &nor);
    app.is_for("phone:whole");
    plainly(&app.runs(1), "reset it to its factory state");
    assert_eq!(memory(&whole), left, "nothing was changed");
}
