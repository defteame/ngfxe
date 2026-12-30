// SPDX-License-Identifier: MPL-2.0

//! A phone whose program the system ends while it runs, with the RH-20 04.08 die: the desktop app's core in a process of
//! its own, killed for real, and started again to go on from the moment kept as it ran (`ngfxe_app_shell::resume`).
//!
//! - It goes on where it was: the machine's steps go on, not from power-on; the phone that ran is named at `hello`.
//! - **Nothing saved is undone.** A text that came after the moment was kept is on the SIM card at the next start,
//!   whichever way the phone starts, and whenever the program was killed.
//! - Whatever changed the phone's memory while no program ran (its flash, its SIM card, a memory card put in, a reset, an
//!   older copy put back) makes the phone start from power-on, with what changed.
//! - So does a moment of another ngfxe, another phone, other options, a damaged one, one whose start flash is gone, one
//!   the session refuses, and one that was tried just before.
//! - A phone that is stopped leaves none.
//! - A core that asks for none, as the desktop app's, keeps none and goes on from none.
//!
//! Skips loudly without the die, and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its clock, its processes"
)]

mod support;

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_app_shell::resume;
use ngfxe_testkit::scratch::TempDir;
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(300);
/// How often a moment is kept here.
const EVERY: Duration = Duration::from_millis(700);
/// By this step the phone has started and takes a text.
const BOOTED: u64 = 400_000_000;
const MOMENT: &str = "resume/resume.d4r";
const TRIED: &str = "resume/resume.try";
const DIE: &str = "media/upp.nor";
const SIM: &str = "media/upp.sim";
/// What the child is told by: its folder and the image.
const ROOT: &str = "NGFXE_RESUME_TRIAL_ROOT";
const IMAGE: &str = "NGFXE_RESUME_TRIAL_IMAGE";
/// Set: the child's core is started as the desktop app starts its own, which asks for no moments.
const NONE_ASKED: &str = "NGFXE_RESUME_TRIAL_NONE";

struct Lines;

impl Outlet for Lines {
    fn event(&self, envelope: String) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "@{envelope}");
        let _ = out.flush();
    }
    fn frame(&self, _message: Vec<u8>) {}
}

/// The core in the child: envelopes in by lines, events out by lines, until its input ends. No test of its own.
#[test]
#[ignore = "the child of this file's trials: nothing alone"]
fn a_core_in_a_process_of_its_own() {
    let (Some(root), Some(image)) = (std::env::var_os(ROOT), std::env::var_os(IMAGE)) else {
        return;
    };
    let mut options = Options::new(Roots::under(Path::new(&root)), false);
    options.image = Some(PathBuf::from(image));
    if std::env::var_os(NONE_ASKED).is_none() {
        options.resume = Some(EVERY);
    }
    let core = NativeCore::start(options, Arc::new(Lines)).expect("a core");
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        // what the host's shell says to its core beside the page's envelopes
        match line.as_str() {
            "leave" => {
                let kept = core.leave(LONG);
                Lines.event(json!({ "event": { "type": "left", "kept": kept } }).to_string());
            }
            "back" => core.back(),
            _ => core.post(line),
        }
    }
    core.stop();
}

/// The child's side of the wire.
struct Far {
    child: Child,
    to: Option<ChildStdin>,
    from: Receiver<Value>,
    /// The phone this start found left, and what was said of it since.
    left: Option<Value>,
    said: Vec<String>,
    /// The first step told since the phone started.
    first: Option<u64>,
    options: Value,
    key: String,
}

impl Drop for Far {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Far {
    /// A core over `root`, up to its library.
    fn start(root: &Path, image: &Path) -> Far {
        Far::of(
            Command::new(std::env::current_exe().unwrap()).env_remove(NONE_ASKED),
            root,
            image,
        )
    }

    /// The same as the desktop app has it.
    fn start_as_desktop(root: &Path, image: &Path) -> Far {
        Far::of(
            Command::new(std::env::current_exe().unwrap()).env(NONE_ASKED, "1"),
            root,
            image,
        )
    }

    fn of(program: &mut Command, root: &Path, image: &Path) -> Far {
        let mut child = program
            .args(["a_core_in_a_process_of_its_own", "--exact", "--ignored", "--nocapture"])
            .env(ROOT, root)
            .env(IMAGE, image)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, from) = channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                // the harness's own words may stand before it
                if let Some(at) = line.find("@{") {
                    let v: Value = serde_json::from_str(&line[at + 1..]).expect("an envelope is JSON");
                    let _ = tx.send(v["event"].clone());
                }
            }
        });
        let mut far = Far {
            to: child.stdin.take(),
            child,
            from,
            left: None,
            said: Vec::new(),
            first: None,
            options: Value::Null,
            key: image.display().to_string(),
        };
        far.post(&json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        let ready = far.next("ready", |e| e["type"] == "ready");
        far.left = ready.get("resume").filter(|r| !r.is_null()).cloned();
        let lib = far.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        let mut options = lib["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o[0] == json!(far.key))
            .map(|o| o[1].clone())
            .expect("the image's options");
        options["keep_state"] = json!(true);
        options["network"] = json!(true);
        far.options = options;
        far
    }

    fn line(&mut self, line: &str) {
        let to = self.to.as_mut().unwrap();
        writeln!(to, "{line}").unwrap();
        to.flush().unwrap();
    }

    fn post(&mut self, c: &Value) {
        self.line(&json!({ "protocol": PROTOCOL, "command": c }).to_string());
    }

    /// The program out of sight: the last step told, and whether all of the phone is on the disk.
    fn leave(&mut self) -> (u64, bool) {
        self.line("leave");
        let at = std::cell::Cell::new(0);
        let left = self.next("left", |e| {
            if e["type"] == "status" {
                at.set(e["steps"].as_u64().unwrap());
            }
            e["type"] == "left"
        });
        (at.get(), left["kept"] == true)
    }

    fn phone(&mut self, cmd: &str) {
        self.post(&json!({ "type": "phone", "cmd": cmd }));
    }

    fn next(&mut self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.from.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(e) => {
                    match e["type"].as_str() {
                        Some("notice") => self.said.push(e["text"].as_str().unwrap_or_default().to_owned()),
                        Some("log") => {
                            let lines = e["lines"].as_array().into_iter().flatten();
                            let own = lines.filter_map(Value::as_str).filter(|l| l.starts_with("RESUME"));
                            self.said.extend(own.map(str::to_owned));
                        }
                        Some("status") if self.first.is_none() => self.first = e["steps"].as_u64(),
                        _ => {}
                    }
                    assert_ne!(e["type"], "panic", "{e}");
                    if pick(&e) {
                        return e;
                    }
                }
                Err(e) => panic!("{what}: {e}; said {:?}", self.said),
            }
        }
    }

    /// The phone opened `from`, running at full speed; its folder.
    fn open(&mut self, from: &str) -> PathBuf {
        let open = json!({ "type": "open", "key": self.key, "options": self.options, "from": from, "dsp": "hle" });
        self.said.clear();
        self.first = None;
        self.post(&open);
        let opened = self.next("opened", |e| e["type"] == "opened");
        self.next("running", |e| {
            assert!(e["state"].get("refused").is_none(), "{e}");
            e["type"] == "state" && e["state"] == "running"
        });
        self.post(&json!({ "type": "phone", "cmd": "full_speed", "on": true }));
        self.next("a status", |e| e["type"] == "status");
        PathBuf::from(opened["folder"].as_str().expect("its folder"))
    }

    fn steps(&mut self, n: u64) {
        self.next("steps", |e| {
            e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= n)
        });
    }

    /// Whether the phone went on from a moment, by its steps and by what its log says.
    fn went_on(&self) -> bool {
        // a start from power-on says so before its first step
        let on = self.first.expect("a status") > 0;
        let said = self.said.iter().any(|l| l.contains("goes on from the moment"));
        assert_eq!(on, said, "from step {:?}: {:?}", self.first, self.said);
        on
    }

    /// The program ended as the system ends one: no word to it.
    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }

    /// The phone stopped by the person, and the program ended in good order.
    fn stop(mut self) {
        self.phone("close");
        self.next("closed", |e| e["type"] == "state" && e["state"] == "closed");
        self.to = None;
        assert!(self.child.wait().unwrap().success());
    }

    /// A text comes to the phone.
    fn text(&mut self, text: &str) {
        self.post(&json!({ "type": "phone", "cmd": "sms", "from": "+15550123", "text": text }));
    }
}

/// Whether the card's contents hold `text`, as the network sent it: seven bits a character.
fn holds(card: &[u8], text: &str) -> bool {
    let mut packed = vec![0_u8; text.len() + 1];
    for (i, c) in text.bytes().enumerate() {
        let v = u16::from(c) << (i * 7 % 8);
        packed[i * 7 / 8] |= v as u8;
        packed[i * 7 / 8 + 1] |= (v >> 8) as u8;
    }
    let n = text.len() * 7 / 8;
    card.windows(n).any(|w| w == &packed[..n])
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let t = Instant::now();
    while !done() {
        assert!(t.elapsed() < LONG, "{what}: never");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `what` done until the text is in the folder's card.
fn kept(far: &mut Far, dir: &Path, text: &str) {
    wait_for("the text on the card", || {
        far.phone("persist");
        std::thread::sleep(Duration::from_millis(100));
        std::fs::read(dir.join(SIM)).is_ok_and(|c| holds(&c, text))
    });
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let at = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy(&e.path(), &at);
        } else {
            std::fs::copy(e.path(), at).unwrap();
        }
    }
}

/// A phone killed while it ran with nothing to save, its moment in its folder: what the other trials start from, each
/// in a copy of its own. Its folder as it was before the moment was kept is beside it.
struct Base {
    _scratch: TempDir,
    root: PathBuf,
    /// The phone's folder, below the root.
    rel: PathBuf,
    /// The flash and the card of an earlier moment.
    earlier: [Vec<u8>; 2],
    image: PathBuf,
}

fn base(test: &str) -> Option<&'static Base> {
    static BASE: OnceLock<Option<Base>> = OnceLock::new();
    BASE.get_or_init(|| {
        let image = support::die_or_skip(test)?;
        let scratch = TempDir::new("native-resume").expect("a scratch directory");
        let root = scratch.path().join("base");
        let roots = Roots::under(&root);
        std::fs::create_dir_all(&roots.config).unwrap();
        std::fs::create_dir_all(&roots.caches[0]).unwrap();
        let mut far = Far::start(&root, &image);
        assert_eq!(far.left, None, "no phone was left yet");
        let dir = far.open("kept");
        assert!(!far.went_on());
        far.steps(BOOTED);
        far.phone("persist");
        wait_for("the first state", || dir.join(SIM).exists() && dir.join(DIE).exists());
        let state = || [DIE, SIM].map(|f| std::fs::read(dir.join(f)).unwrap());
        let earlier = state();
        // the phone runs on, and saves something
        far.text("The first text");
        kept(&mut far, &dir, "The first text");
        // a moment over that state, taken after it
        wait_for("a moment", || {
            std::fs::read(dir.join(MOMENT)).is_ok_and(|f| {
                let [die, sim] = state();
                resume::whose(&f).is_some_and(|r| r.held == resume::Held::of(&die, Some(&sim)).digest())
            })
        });
        far.kill();
        let rel = dir.strip_prefix(&root).unwrap().to_path_buf();
        eprintln!(
            "native_resume: a moment of {} bytes",
            std::fs::metadata(dir.join(MOMENT)).unwrap().len()
        );
        Some(Base {
            _scratch: scratch,
            root,
            rel,
            earlier,
            image,
        })
    })
    .as_ref()
}

/// A copy of the base for one start.
struct Case {
    scratch: TempDir,
    dir: PathBuf,
    image: PathBuf,
}

impl Case {
    fn of(b: &Base) -> Case {
        Case::from(&b.root, &b.rel, &b.image)
    }

    fn from(root: &Path, rel: &Path, image: &Path) -> Case {
        let scratch = TempDir::new("native-resume").unwrap();
        copy(root, scratch.path());
        Case {
            dir: scratch.path().join(rel),
            scratch,
            image: image.to_path_buf(),
        }
    }

    fn start(&self) -> Far {
        Far::start(self.scratch.path(), &self.image)
    }

    fn read(&self, rel: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(rel)).unwrap()
    }

    /// The folder's phone started to go on, which it must not: from power-on, `why` in its log, its folder without the
    /// moment. The running phone, for what it holds.
    fn powers_on(&self, why: &str) -> Far {
        let mut far = self.start();
        assert_eq!(far.open("resume"), self.dir, "the same phone");
        assert!(!far.went_on(), "{why}: {:?}", far.said);
        assert!(far.said.iter().any(|l| l.contains(why)), "{why}: {:?}", far.said);
        far
    }
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_the_system_ended_goes_on_where_it_was_and_one_stopped_leaves_nothing() {
    let Some(b) = base("a_phone_the_system_ended_goes_on_where_it_was_and_one_stopped_leaves_nothing") else {
        return;
    };
    let case = Case::of(b);
    let mut far = case.start();
    let left = far.left.clone().expect("the phone that ran is named");
    let slug = case.dir.file_name().unwrap().to_string_lossy();
    assert_eq!(left["key"], json!(format!("phone:{slug}")));
    // by its own key, as the page starts it
    far.key = left["key"].as_str().unwrap().to_owned();
    assert_eq!(far.open("resume"), case.dir);
    assert!(far.went_on());
    assert!(!far.said.iter().any(|l| l.contains("started again")), "{:?}", far.said);
    assert!(case.dir.join(TRIED).exists(), "marked until it has run for a while");
    // it goes on: it takes a text, keeps it, and its next moment follows
    let was = case.read(MOMENT);
    let first = far.first.unwrap();
    far.steps(first + 200_000_000);
    far.text("After the return");
    kept(&mut far, &case.dir, "After the return");
    assert!(holds(&case.read(SIM), "The first text"));
    wait_for("the next moment", || {
        std::fs::read(case.dir.join(MOMENT)).is_ok_and(|m| m != was)
    });
    // the mark goes once the phone has run
    wait_for("the mark gone", || !case.dir.join(TRIED).exists());
    far.kill();

    // and again, from a moment kept by a phone that had gone on itself
    let mut far = case.start();
    assert!(far.left.is_some());
    far.open("resume");
    assert!(far.went_on());
    far.stop();
    let left: Vec<_> = std::fs::read_dir(case.dir.join("resume")).unwrap().flatten().collect();
    assert!(left.is_empty(), "a phone that is stopped leaves no moment: {left:?}");
    let mut far = case.start();
    assert_eq!(far.left, None);
    far.open("kept");
    assert!(!far.went_on());
    assert!(holds(&case.read(SIM), "After the return"));
    far.stop();
}

/// The desktop app asks for no moments: its phones keep none as they run and are named by none at the next start, and one
/// that lies in a phone's folder is neither used nor touched.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_core_that_asks_for_no_moments_keeps_none_and_goes_on_from_none() {
    let Some(b) = base("a_core_that_asks_for_no_moments_keeps_none_and_goes_on_from_none") else {
        return;
    };
    assert_eq!(Options::new(Roots::under(&b.root), false).resume, None);
    let runs_and_saves = |case: &Case, from: &str, text: &str| {
        let mut far = Far::start_as_desktop(case.scratch.path(), &case.image);
        assert_eq!(far.left, None, "no phone is named");
        assert_eq!(far.open(from), case.dir);
        assert!(!far.went_on());
        far.steps(BOOTED);
        far.text(text);
        kept(&mut far, &case.dir, text);
        // the time in which a core that was asked to writes several
        std::thread::sleep(EVERY * 4);
        far.kill();
    };
    let case = Case::of(b);
    let there = case.read(MOMENT);
    runs_and_saves(&case, "kept", "One is there");
    assert!(case.read(MOMENT) == there, "another's is left as it is");
    assert!(!case.dir.join(TRIED).exists());
    std::fs::remove_dir_all(case.dir.join("resume")).unwrap();
    // asked for by a page all the same
    runs_and_saves(&case, "resume", "None is there");
    assert!(!case.dir.join("resume").exists());
    let far = Far::start_as_desktop(case.scratch.path(), &case.image);
    assert_eq!(far.left, None);
}

/// The danger: a moment from before a text was saved must not take the text away.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn what_was_saved_after_a_moment_is_there_at_the_next_start() {
    const TEXT: &str = "Saved after it";
    let Some(b) = base("what_was_saved_after_a_moment_is_there_at_the_next_start") else {
        return;
    };
    let case = Case::of(b);
    let before = case.read(MOMENT);
    let mut far = case.start();
    far.open("resume");
    assert!(far.went_on());
    far.text(TEXT);
    kept(&mut far, &case.dir, TEXT);
    far.kill();
    // killed as the text was in the folder and the next moment was not yet: the one from before it is there
    std::fs::write(case.dir.join(MOMENT), before).unwrap();
    let _ = std::fs::remove_file(case.dir.join(TRIED));
    let mut far = case.powers_on("the phone's memory was changed after it");
    assert!(
        far.said
            .iter()
            .any(|l| l == "The phone started again from its saved memory.")
    );
    // on the card, and still there once the phone has read it and kept its state anew
    assert!(holds(&case.read(SIM), TEXT));
    far.steps(BOOTED);
    far.phone("persist");
    std::thread::sleep(Duration::from_millis(500));
    let card = case.read(SIM);
    assert!(holds(&card, TEXT) && holds(&card, "The first text"));
}

/// Killed at any time after a text was kept, whatever was under way: the next start has it, and so has the one after.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn killed_at_any_time_what_the_folder_held_is_there() {
    let Some(b) = base("killed_at_any_time_what_the_folder_held_is_there") else {
        return;
    };
    let case = Case::of(b);
    let mut on = 0;
    let mut had: Vec<String> = Vec::new();
    for (i, wait) in [0, 40, 400, 1_100, 150, 800].into_iter().enumerate() {
        let mut far = case.start();
        far.open("resume");
        on += u32::from(far.went_on());
        // a phone that started again needs its time before it takes a text
        far.steps(BOOTED + 1);
        for t in &had {
            assert!(holds(&case.read(SIM), t), "{t}, start {i}");
        }
        let text = format!("Text number {i}");
        far.text(&text);
        kept(&mut far, &case.dir, &text);
        std::thread::sleep(Duration::from_millis(wait));
        far.kill();
        assert!(holds(&case.read(SIM), &text));
        had.push(text);
        // the mark is of the short time this run had
        let _ = std::fs::remove_file(case.dir.join(TRIED));
    }
    let mut far = case.start();
    far.open("resume");
    on += u32::from(far.went_on());
    far.steps(BOOTED + 100_000_000);
    far.phone("persist");
    far.stop();
    for t in &had {
        assert!(holds(&case.read(SIM), t), "{t}, at the end");
    }
    eprintln!("killed_at_any_time_what_the_folder_held_is_there: {on} of 7 starts went on");
    assert!(on >= 1, "none went on: the trial says nothing");
}

/// A place of the flash no part of the phone uses: 64 KiB of nothing, the last there is.
fn unused(die: &[u8]) -> usize {
    let blank = |c: &[u8]| c.iter().all(|&b| b == 0xFF);
    die.chunks(65_536).rposition(blank).expect("an erased block") * 65_536 + 0x100
}

/// The phone's memory changed from outside while no program ran, by each way there is; then the phone started to go on.
const CHANGED: &str = "the phone's memory was changed after it";

/// A byte of its flash: an edit of its files, another image's flash, an import over it.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_flash_changed_from_outside_is_not_put_back() {
    let Some(b) = base("a_flash_changed_from_outside_is_not_put_back") else {
        return;
    };
    let case = Case::of(b);
    let mut die = case.read(DIE);
    let at = unused(&die);
    die[at] = 0x5A;
    std::fs::write(case.dir.join(DIE), &die).unwrap();
    let mut far = case.powers_on(CHANGED);
    far.steps(BOOTED);
    far.phone("persist");
    std::thread::sleep(Duration::from_millis(500));
    drop(far);
    assert_eq!(case.read(DIE)[at], 0x5A, "the byte written from outside");
}

/// An older copy put back whole: its flash and its card, without the text that came later.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn an_older_copy_put_back_is_the_phone_s_memory() {
    let Some(b) = base("an_older_copy_put_back_is_the_phone_s_memory") else {
        return;
    };
    let case = Case::of(b);
    for (f, bytes) in [DIE, SIM].iter().zip(&b.earlier) {
        std::fs::write(case.dir.join(f), bytes).unwrap();
    }
    let mut far = case.powers_on(CHANGED);
    far.steps(BOOTED);
    drop(far);
    assert!(!holds(&case.read(SIM), "The first text"), "as the copy was");
}

/// Its SIM card alone, another one or none.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn another_sim_card_is_not_written_over() {
    let Some(b) = base("another_sim_card_is_not_written_over") else {
        return;
    };
    let case = Case::of(b);
    std::fs::write(case.dir.join(SIM), &b.earlier[1]).unwrap();
    let mut far = case.powers_on(CHANGED);
    far.steps(BOOTED);
    drop(far);
    assert!(!holds(&case.read(SIM), "The first text"), "the other card's contents");
    let case = Case::of(b);
    std::fs::remove_file(case.dir.join(SIM)).unwrap();
    drop(case.powers_on(CHANGED));
}

/// Reset by the program itself: the phone is a new one.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_that_was_reset_is_new() {
    let Some(b) = base("a_phone_that_was_reset_is_new") else {
        return;
    };
    let case = Case::of(b);
    let mut far = case.start();
    let reset = json!({ "type": "reset", "key": far.key });
    far.post(&reset);
    // the flash goes first, the SIM card's file after it
    wait_for("the reset", || [DIE, SIM].iter().all(|f| !case.dir.join(f).exists()));
    drop(far);
    let mut far = case.powers_on(CHANGED);
    far.steps(BOOTED);
    far.phone("persist");
    wait_for("its new state", || case.dir.join(SIM).exists());
    drop(far);
    assert!(!holds(&case.read(SIM), "The first text"), "a new phone has no text");
}

/// A reset that ended with the flash gone and the SIM card's file still there: the new phone has a new card, which it
/// writes over that file with its first state.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_reset_cut_short_leaves_the_new_phone_no_text() {
    let Some(b) = base("a_reset_cut_short_leaves_the_new_phone_no_text") else {
        return;
    };
    let case = Case::of(b);
    assert!(holds(&case.read(SIM), "The first text"));
    std::fs::remove_file(case.dir.join(DIE)).unwrap();
    let mut far = case.powers_on(CHANGED);
    far.steps(BOOTED);
    far.phone("persist");
    wait_for("its first state", || case.dir.join(DIE).exists());
    far.stop();
    assert!(!holds(&case.read(SIM), "The first text"), "a new phone has no text");
}

/// A memory card written beside its flash: a phone with one keeps no moment yet.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_with_a_memory_card_put_in_starts_from_power_on() {
    let Some(b) = base("a_phone_with_a_memory_card_put_in_starts_from_power_on") else {
        return;
    };
    let case = Case::of(b);
    let card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap().to_file();
    std::fs::write(case.dir.join("media/upp.mmc"), &card).unwrap();
    drop(case.powers_on("this phone keeps none"));
    assert_eq!(case.read("media/upp.mmc"), card);
}

/// The program out of sight, as a system's put away: all of the phone is on the disk at once, and whichever way it goes on
/// from there it is where it was, to the step.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_left_out_of_sight_is_on_the_disk_and_goes_on_from_that_step() {
    const TEXT: &str = "Just before it";
    let Some(b) = base("a_phone_left_out_of_sight_is_on_the_disk_and_goes_on_from_that_step") else {
        return;
    };
    let case = Case::of(b);
    let mut far = case.start();
    far.open("resume");
    assert!(far.went_on());
    far.text(TEXT);
    // the phone has it once its card has: nothing asks it to be kept
    let far_steps = far.first.unwrap() + 400_000_000;
    far.steps(far_steps);
    let (at, all) = far.leave();
    assert!(all && at >= far_steps, "{at}");
    // whole, with no stop: the text, and a moment over exactly that state
    let (die, sim, file) = (case.read(DIE), case.read(SIM), case.read(MOMENT));
    assert!(holds(&sim, TEXT));
    let (r, _) = resume::read(&file).expect("a whole moment");
    assert_eq!(r.held, resume::Held::of(&die, Some(&sim)).digest());
    assert!(!case.dir.join(TRIED).exists(), "left in good order");
    // it stands still, and says nothing, whatever the page asks
    far.post(&json!({ "type": "refresh" }));
    std::thread::sleep(Duration::from_secs(1));
    while let Ok(e) = far.from.try_recv() {
        assert!(e["type"] != "status" || e["steps"].as_u64() == Some(at), "{e}");
        assert_ne!(e["type"], "library", "asked for out of sight");
    }
    assert!(case.read(MOMENT) == file && case.read(DIE) == die && case.read(SIM) == sim);

    // back in sight: it goes on from there, and answers what was asked meanwhile
    far.line("back");
    let e = far.next("a status", |e| e["type"] == "status");
    assert_eq!(e["steps"].as_u64(), Some(at));
    far.next("the library", |e| e["type"] == "library");
    far.steps(at + 100_000_000);

    // away again, and ended there
    let (at, all) = far.leave();
    assert!(all);
    far.kill();
    let mut far = case.start();
    far.open("resume");
    assert_eq!(far.first, Some(at), "from the very step, not from the ring's newest");
    assert!(far.went_on());

    // away, and its core ended in good order (a page that was lost): the next core goes on from there too
    let (at, all) = far.leave();
    assert!(all);
    far.to = None;
    assert!(far.child.wait().unwrap().success());
    let mut far = case.start();
    assert!(far.left.is_some());
    far.open("resume");
    assert_eq!(far.first, Some(at));

    // a phone the person paused is paused when the program comes back
    far.phone("pause");
    far.next("paused", |e| e["type"] == "status" && e["paused"] == true);
    let (_, all) = far.leave();
    assert!(all);
    far.line("back");
    far.phone("persist");
    std::thread::sleep(Duration::from_millis(500));
    while let Ok(e) = far.from.try_recv() {
        assert!(e["type"] != "status" || e["paused"] == true, "{e}");
    }
    far.stop();
    assert!(holds(&case.read(SIM), TEXT));
}

/// Out of sight on a disk that refuses the phone's state: said, and no moment names a state the folder does not hold.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_disk_that_refuses_the_state_as_the_phone_is_left_has_no_moment_of_it() {
    let Some(b) = base("a_disk_that_refuses_the_state_as_the_phone_is_left_has_no_moment_of_it") else {
        return;
    };
    let case = Case::of(b);
    let mut far = case.start();
    far.open("resume");
    assert!(far.went_on());
    far.steps(far.first.unwrap() + 100_000_000);
    // a folder stands where the clock's temporary goes, as a full disk refuses it
    let refused = case.dir.join("rtc.txt.next.tmp");
    std::fs::create_dir(&refused).unwrap();
    far.text("Never kept");
    far.steps(far.first.unwrap() + 500_000_000);
    let (_, all) = far.leave();
    assert!(!all, "said");
    let (die, sim, file) = (case.read(DIE), case.read(SIM), case.read(MOMENT));
    assert!(!holds(&sim, "Never kept"));
    let (r, _) = resume::read(&file).expect("the moment before, whole");
    assert_eq!(
        r.held,
        resume::Held::of(&die, Some(&sim)).digest(),
        "of the state the folder holds"
    );
    far.kill();
    std::fs::remove_dir(&refused).unwrap();
    let mut far = case.start();
    far.open("resume");
    assert!(holds(&case.read(SIM), "The first text"));
    far.stop();
}

/// The moment's file with its record changed by `change`, whole otherwise.
fn altered(file: &[u8], change: impl FnOnce(&mut resume::Record, &mut Vec<u8>)) -> Vec<u8> {
    let (mut r, snapshot) = resume::read(file).expect("a moment");
    let mut snapshot = snapshot.to_vec();
    change(&mut r, &mut snapshot);
    let mut out = resume::head(&r, &snapshot);
    out.extend_from_slice(&snapshot);
    out
}

/// A moment that is not this phone's, not this ngfxe's, or no moment at all.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_moment_of_another_is_left_alone() {
    let Some(b) = base("a_moment_of_another_is_left_alone") else {
        return;
    };
    type Change = fn(&[u8]) -> Vec<u8>;
    let files: [(&str, Change); 7] = [
        ("another version of ngfxe made it", |f| {
            altered(f, |r, _| r.version = "0.0.1".into())
        }),
        ("another version of ngfxe made it", |f| {
            altered(f, |r, _| r.behaviour += 1)
        }),
        ("it is another phone's", |f| altered(f, |r, _| r.phone.push('x'))),
        ("the phone's memory was changed after it", |f| {
            altered(f, |r, _| r.held[0] ^= 1)
        }),
        ("its file is damaged", |f| f[..f.len() - 1].to_vec()),
        ("its file is damaged", |_| Vec::new()),
        // a snapshot of another machine under this phone's name: the session refuses it, and the phone starts all the same
        ("RESUME    from power-on: ", |f| {
            altered(f, |_, s| {
                let n = s.len();
                s.truncate(n / 2);
            })
        }),
    ];
    let mut went_on = Vec::new();
    for (i, (why, change)) in files.into_iter().enumerate() {
        let case = Case::of(b);
        std::fs::write(case.dir.join(MOMENT), change(&case.read(MOMENT))).unwrap();
        let mut far = case.start();
        far.open("resume");
        if far.went_on() {
            went_on.push((i, why));
            continue;
        }
        let said = |words: &str| far.said.iter().any(|l| l.contains(words));
        assert!(said(why) && said("The phone started again"), "{why}: {:?}", far.said);
        far.steps(100_000_000);
        assert!(holds(&case.read(SIM), "The first text"), "{why}");
    }
    assert!(went_on.is_empty(), "went on though: {went_on:?}");

    // other options than it ran with: another operator's name
    let case = Case::of(b);
    let mut far = case.start();
    assert!(far.options.get("network_name").is_some(), "{}", far.options);
    far.options["network_name"] = json!("Another one");
    far.open("resume");
    assert!(
        !far.went_on() && far.said.iter().any(|l| l.contains("options were changed")),
        "{:?}",
        far.said
    );
}

/// Two starts from one moment, the program ended soon after the first: the second starts from power-on, so a moment that
/// ends the program is tried once.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_moment_is_tried_once_until_the_phone_has_run() {
    let Some(b) = base("a_moment_is_tried_once_until_the_phone_has_run") else {
        return;
    };
    let case = Case::of(b);
    let mut far = case.start();
    far.open("resume");
    assert!(far.went_on());
    far.kill();
    let mut far = case.powers_on("ngfxe ended soon after it was last tried");
    assert!(!case.dir.join(TRIED).exists(), "the mark goes with the moment");
    far.steps(BOOTED);
    assert!(holds(&case.read(SIM), "The first text"));
    // and this start's own moments are good again
    far.phone("persist");
    wait_for("a moment", || case.dir.join(MOMENT).exists());
    far.kill();
    // but not where the flash its session started from, the kept one of then, went with the replays
    let bare = Case::from(case.scratch.path(), &b.rel, &b.image);
    std::fs::remove_dir_all(bare.dir.join("replays")).unwrap();
    drop(bare.powers_on("the flash image it was taken on is no longer here"));
    let mut far = case.start();
    far.open("resume");
    assert!(far.went_on());
    far.stop();
}
