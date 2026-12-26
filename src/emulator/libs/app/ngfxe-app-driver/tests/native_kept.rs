// SPDX-License-Identifier: MPL-2.0

//! A phone's kept state through the desktop app's core on a disk that refuses it, with the RH-20 04.08 die: the phone
//! runs, one file of its kept state cannot be written (a folder stands where its temporary goes, as a full or a read-only
//! disk refuses one), and then can again.
//!
//! - It is said once, in plain words: no file's path, no error of the system's.
//! - The folder holds the state kept before, its flash, its SIM card and its clock all of that moment, and a text that came
//!   meanwhile is in none of them.
//! - Once the disk takes it again the state is kept, all three files anew, and that is said once too.
//! - Refused again as the phone is stopped, it is said once more, and the phone starts from what the folder holds.
//!
//! And its SIM card's file that cannot be read: the start is refused in plain words and the file stays as it was; once it
//! reads, the phone starts with the text on its card. One of a later ngfxe is moved aside, said, and the phone has a new
//! card.
//!
//! And its core gone under it, by a panic on its thread: said, and another core started in its place opens the phone
//! from what it had kept, twice in a row.
//!
//! Skips loudly without the die, and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its clock, its words"
)]

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::scratch::TempDir;
use serde_json::{Value, json};

const FILES: [&str; 3] = ["media/upp.nor", "media/upp.sim", "rtc.txt"];
const LONG: Duration = Duration::from_secs(600);

/// The shell's end of the core: its events to the test. Told to fail, it panics at the next one, on the core's thread,
/// as a fault of the machine's does.
struct Tap {
    events: Mutex<Sender<Value>>,
    fail: Arc<AtomicBool>,
}

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        assert!(!self.fail.swap(false, Ordering::Relaxed), "a fault of the machine's");
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.events.lock().unwrap().send(v["event"].clone());
    }
    fn frame(&self, _message: Vec<u8>) {}
}

/// The core's events, with every error notice kept.
struct Said {
    rx: Receiver<Value>,
    notices: Vec<String>,
}

impl Said {
    fn next(&mut self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(e) => {
                    if e["type"] == "notice" {
                        self.notices.push(e["text"].as_str().unwrap_or_default().to_owned());
                    }
                    if pick(&e) {
                        return e;
                    }
                }
                Err(_) => panic!("{what}: nothing within {} s: {:?}", LONG.as_secs(), self.notices),
            }
        }
    }

    /// The next notice that holds `words`, and the notices of the kept state since the last call.
    fn told(&mut self, words: &str) -> Vec<String> {
        self.next(words, |e| {
            e["type"] == "notice" && e["text"].as_str().is_some_and(|t| t.contains(words))
        });
        self.kept()
    }

    fn kept(&mut self) -> Vec<String> {
        let mut all = std::mem::take(&mut self.notices);
        for n in &all {
            assert!(
                !n.contains("NOT written") && !n.contains("os error") && !n.contains(".txt") && !n.contains("upp."),
                "a raw error: {n}"
            );
        }
        all.retain(|n| n.contains("kept"));
        all
    }

    fn steps(&mut self, n: u64) {
        self.next("steps", |e| {
            e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= n)
        });
    }
}

fn state(dir: &Path) -> [Option<Vec<u8>>; 3] {
    FILES.map(|f| std::fs::read(dir.join(f)).ok())
}

/// The state once it is another than `old`.
fn changed(dir: &Path, old: &[Option<Vec<u8>>; 3]) -> [Option<Vec<u8>>; 3] {
    let t = Instant::now();
    loop {
        let now = state(dir);
        if now != *old && now.iter().all(Option::is_some) && !dir.join("kept.commit").exists() {
            return now;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "never kept");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn holds(b: Option<&Vec<u8>>, text: &str) -> bool {
    // the card has the text as the network sent it, seven bits a character
    let mut packed = vec![0_u8; text.len()];
    for (i, c) in text.bytes().enumerate() {
        let (at, shift) = (i * 7 / 8, i * 7 % 8);
        let v = u16::from(c) << shift;
        packed[at] |= v as u8;
        if at + 1 < packed.len() {
            packed[at + 1] |= (v >> 8) as u8;
        }
    }
    let n = text.len() * 7 / 8;
    b.is_some_and(|b| b.windows(n).any(|w| w == &packed[..n]))
}

fn post(core: &NativeCore, c: Value) {
    core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
}

/// The desktop's core over a folder of its own, the image known to it, and the command that starts its phone, which keeps
/// its state.
struct Desk {
    core: NativeCore,
    said: Said,
    open: Value,
    /// Set: the core panics at its next event.
    fail: Arc<AtomicBool>,
    scratch: TempDir,
}

impl Desk {
    fn new(die: &Path) -> Desk {
        Desk::over(TempDir::new("native-kept").expect("a scratch directory"), die)
    }

    /// The same over a folder that an earlier core may have left.
    fn over(scratch: TempDir, die: &Path) -> Desk {
        let roots = Roots::under(scratch.path());
        std::fs::create_dir_all(&roots.config).unwrap();
        std::fs::create_dir_all(&roots.caches[0]).unwrap();
        let (tx, rx) = channel();
        let mut options = Options::new(roots, false);
        options.image = Some(die.to_path_buf());
        let fail = Arc::new(AtomicBool::new(false));
        let tap = Tap {
            events: Mutex::new(tx),
            fail: Arc::clone(&fail),
        };
        let core = NativeCore::start(options, Arc::new(tap)).unwrap();
        let mut said = Said {
            rx,
            notices: Vec::new(),
        };
        post(
            &core,
            json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }),
        );
        let lib = said.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        let key = die.display().to_string();
        let mut options = lib["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o[0] == json!(key))
            .map(|o| o[1].clone())
            .expect("the image's options");
        options["keep_state"] = json!(true);
        options["network"] = json!(true);
        Desk {
            core,
            said,
            open: json!({ "type": "open", "key": key, "options": options, "from": "kept", "dsp": "hle" }),
            fail,
            scratch,
        }
    }
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_refused_state_is_said_once_and_the_folder_keeps_one_moment() {
    let test = "a_refused_state_is_said_once_and_the_folder_keeps_one_moment";
    let Some(die) = support::die_or_skip(test) else {
        return;
    };
    let mut desk = Desk::new(&die);
    let open = desk.open.clone();
    let Desk { core, said, .. } = &mut desk;
    let send = |c: Value| post(core, c);
    send(open.clone());
    let opened = said.next("opened", |e| e["type"] == "opened");
    let dir = PathBuf::from(opened["folder"].as_str().expect("its folder"));
    send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    said.steps(400_000_000);
    send(json!({ "type": "phone", "cmd": "persist" }));
    let first = changed(&dir, &[None, None, None]);
    assert!(said.kept().is_empty(), "nothing to say of a state that is kept");

    // the disk refuses the clock: nothing of the new state is taken
    let refused = dir.join("rtc.txt.next.tmp");
    // after the write under way, if any
    std::thread::sleep(Duration::from_millis(500));
    let before = state(&dir);
    std::fs::create_dir(&refused).unwrap();
    const TEXT: &str = "Meet at six";
    send(json!({ "type": "phone", "cmd": "sms", "from": "+15550123", "text": TEXT }));
    let told = said.told("could not be kept");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].starts_with("The phone's state could not be kept (")
            && told[0].ends_with("Save a snapshot to keep this moment."),
        "{told:?}"
    );
    // quiet from here on, a pause's and an asked write's refusals too
    for _ in 0..3 {
        send(json!({ "type": "phone", "cmd": "persist" }));
    }
    send(json!({ "type": "phone", "cmd": "pause" }));
    send(json!({ "type": "phone", "cmd": "resume" }));
    std::thread::sleep(Duration::from_secs(3));
    let marked = said.next("a status", |e| e["type"] == "status" && e["not_kept"] != "");
    assert!(
        marked["not_kept"].is_string(),
        "the page's mark: {}",
        marked["not_kept"]
    );
    assert_eq!(said.kept(), Vec::<String>::new());
    assert!(state(&dir) == before, "the state before, whole");
    assert!(!holds(before[1].as_ref(), TEXT));
    let left: Vec<_> = std::fs::read_dir(dir.join("media"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left.len(), 2, "no temporary is left: {left:?}");

    // it takes it again
    std::fs::remove_dir(&refused).unwrap();
    send(json!({ "type": "phone", "cmd": "persist" }));
    assert_eq!(said.told("kept again"), ["The phone's state is kept again."]);
    said.next("no mark", |e| e["type"] == "status" && e["not_kept"] == "");
    let second = changed(&dir, &before);
    assert!(holds(second[1].as_ref(), TEXT), "the text is on the card");
    assert!(second[0] != first[0] || second[2] != first[2]);

    // refused as the phone is stopped: its last changes are lost, and said to be
    std::fs::create_dir(&refused).unwrap();
    send(json!({ "type": "phone", "cmd": "close" }));
    let told = said.told("last changes could not be kept");
    assert_eq!(told.len(), 1, "{told:?}");
    said.next("closed", |e| e["type"] == "library" && e["busy"] == false);
    let last = state(&dir);
    assert!(holds(last[1].as_ref(), TEXT));
    std::fs::remove_dir(&refused).unwrap();
    // and it starts from that state
    send(open);
    said.next("running", |e| e["type"] == "state" && e["state"] == "running");
    send(json!({ "type": "phone", "cmd": "close" }));
    said.next("closed", |e| e["type"] == "state" && e["state"] == "closed");
    eprintln!(
        "{test}: {} bytes of card, said once",
        last[1].as_ref().map_or(0, Vec::len)
    );
    desk.core.stop();
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_starts_in_another_core_after_its_core_was_gone() {
    const TEXT: &str = "Meet at six";
    let test = "a_phone_starts_in_another_core_after_its_core_was_gone";
    let Some(die) = support::die_or_skip(test) else {
        return;
    };
    let mut desk = Desk::new(&die);
    let mut dir = PathBuf::new();
    for round in 0..3 {
        let open = desk.open.clone();
        let Desk { core, said, .. } = &mut desk;
        let send = |c: Value| post(core, c);
        let before = state(&dir);
        send(open);
        let opened = said.next("opened", |e| e["type"] == "opened");
        dir = PathBuf::from(opened["folder"].as_str().expect("its folder"));
        if round > 0 {
            assert!(state(&dir) == before, "round {round}: it opened from another state");
        }
        said.next("running", |e| e["type"] == "state" && e["state"] == "running");
        send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
        said.steps(400_000_000);
        if round == 0 {
            send(json!({ "type": "phone", "cmd": "sms", "from": "+15550123", "text": TEXT }));
        }
        let t = Instant::now();
        while !holds(std::fs::read(dir.join(FILES[1])).ok().as_ref(), TEXT) {
            assert!(
                t.elapsed() < Duration::from_secs(120),
                "round {round}: the text was never kept"
            );
            send(json!({ "type": "phone", "cmd": "persist" }));
            std::thread::sleep(Duration::from_millis(500));
        }
        if round == 2 {
            send(json!({ "type": "phone", "cmd": "close" }));
            said.next("closed", |e| e["type"] == "state" && e["state"] == "closed");
            break;
        }
        desk.fail.store(true, Ordering::Relaxed);
        let gone = desk.said.next("the core's end", |e| e["type"] == "panic");
        assert_eq!(gone["message"], "a fault of the machine's");
        let Desk { core, scratch, .. } = desk;
        core.stop();
        desk = Desk::over(scratch, &die);
    }
    desk.core.stop();
}

/// The file held so that no other program reads it.
#[cfg(windows)]
fn locked(at: &Path) -> impl Drop + use<> {
    use std::os::windows::fs::OpenOptionsExt;
    struct Held(Option<std::fs::File>);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.take();
        }
    }
    let f = std::fs::OpenOptions::new().read(true).share_mode(0).open(at);
    Held(Some(f.unwrap()))
}

/// The file with no one's right to read it.
#[cfg(unix)]
fn locked(at: &Path) -> impl Drop + use<> {
    use std::os::unix::fs::PermissionsExt;
    struct Held(PathBuf, std::fs::Permissions);
    impl Drop for Held {
        fn drop(&mut self) {
            std::fs::set_permissions(&self.0, self.1.clone()).unwrap();
        }
    }
    let was = std::fs::metadata(at).unwrap().permissions();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o000)).unwrap();
    Held(at.to_path_buf(), was)
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_card_that_cannot_be_read_is_never_replaced() {
    const TEXT: &str = "Meet at six";
    let test = "a_card_that_cannot_be_read_is_never_replaced";
    let Some(die) = support::die_or_skip(test) else {
        return;
    };
    let mut desk = Desk::new(&die);
    let open = desk.open.clone();
    let Desk { core, said, .. } = &mut desk;
    let send = |c: Value| post(core, c);
    send(open.clone());
    let opened = said.next("opened", |e| e["type"] == "opened");
    let dir = PathBuf::from(opened["folder"].as_str().expect("its folder"));
    let card = dir.join("media/upp.sim");
    send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    said.steps(400_000_000);
    send(json!({ "type": "phone", "cmd": "sms", "from": "+15550123", "text": TEXT }));
    let t = Instant::now();
    while !holds(std::fs::read(&card).ok().as_ref(), TEXT) {
        assert!(t.elapsed() < Duration::from_secs(120), "the text was never kept");
        send(json!({ "type": "phone", "cmd": "persist" }));
        std::thread::sleep(Duration::from_millis(500));
    }
    let stop = |said: &mut Said| {
        send(json!({ "type": "phone", "cmd": "close" }));
        said.next("closed", |e| e["type"] == "library" && e["busy"] == false);
    };
    stop(said);
    let before = state(&dir);
    assert!(holds(before[1].as_ref(), TEXT));
    assert_eq!(said.kept(), Vec::<String>::new());

    // another program has the card's file open: no start, and nothing of the phone's is written
    let held = locked(&card);
    send(open.clone());
    let e = said.next("refused", |e| e["type"] == "state" && e["state"] != "opening");
    let why = e.to_string();
    assert!(
        why.contains("SIM card can't be read now") && !why.contains("upp."),
        "{why}"
    );
    drop(held);
    assert!(state(&dir) == before, "as it was");

    // it starts with that card once the file reads
    send(open.clone());
    said.next("running", |e| e["type"] == "state" && e["state"] == "running");
    stop(said);
    assert!(holds(state(&dir)[1].as_ref(), TEXT));
    assert_eq!(said.kept(), Vec::<String>::new());

    // the card of a later ngfxe: the phone has a new one, and the old is beside it
    let mut later = std::fs::read(&card).unwrap();
    later[4] = 2;
    std::fs::write(&card, &later).unwrap();
    send(open);
    said.next("running", |e| e["type"] == "state" && e["state"] == "running");
    let told: Vec<_> = said.notices.iter().filter(|n| n.contains("SIM card")).collect();
    assert_eq!(told.len(), 1, "{:?}", said.notices);
    assert!(
        told[0].ends_with("the old one is kept with the phone as upp.sim.bad."),
        "{told:?}"
    );
    stop(said);
    assert_eq!(std::fs::read(dir.join("media/upp.sim.bad")).unwrap(), later);
    assert!(!holds(std::fs::read(&card).ok().as_ref(), TEXT), "a new card");
    eprintln!(
        "{test}: refused once, then started with its text; {} bytes moved aside",
        later.len()
    );
    desk.core.stop();
}
