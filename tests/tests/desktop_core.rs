// SPDX-License-Identifier: MPL-2.0

//! The desktop app's core natively (`docs/architecture/apps.md#the-desktop-app`): `ngfxe-app-driver`'s `native` layer
//! driven by the protocol's JSON, without Tauri or a web view, over a scratch folder's roots, with the sound off.
//!
//! The host's services need no firmware and run in every fast tier. The tests on a die or the firmware roots run in the
//! default tier (`--ignored`); the factory builds from a person's package or folder, and of an unlisted version, run in
//! the long tier. Each skips loudly without its die (`NGFXE_CACHE`, `ngfxe_testkit::corpus::die_or_why`) or roots.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use std::collections::VecDeque;

use ngfxe_app_driver::native::{Ask, Dialogs, NativeCore, Options, Outlet, Pick, Roots, Window};
use ngfxe_app_proto::protocol::Capability;
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_app_proto::protocol::envelope::desktop::{FRAME_HEADER, FRAME_TAG, blob_parts};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::skip::skip;
use serde_json::{Value, json};

use ngfxe_tests::library;

/// What the core sent: an event (the envelope's `event`), a frame, or an event with its bytes.
enum Said {
    Event(Value),
    Frame(Vec<u8>),
    Blob(Value, Vec<u8>),
}

struct Tap(Mutex<Sender<Said>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        assert_eq!(v["protocol"], PROTOCOL, "{envelope}");
        let _ = self.0.lock().unwrap().send(Said::Event(v["event"].clone()));
    }
    fn frame(&self, message: Vec<u8>) {
        let said = if let Some((envelope, bytes)) = blob_parts(&message) {
            let v: Value = serde_json::from_str(envelope).expect("a blob's envelope");
            Said::Blob(v["event"].clone(), bytes.to_vec())
        } else {
            Said::Frame(message)
        };
        let _ = self.0.lock().unwrap().send(said);
    }
}

/// The shell's window: how many times the core closed it.
#[derive(Default)]
struct Closes(std::sync::atomic::AtomicUsize);

impl Window for Closes {
    fn close(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Closes {
    fn count(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The shell's dialogs, scripted: each answer in turn (what was asked kept).
#[derive(Default)]
struct Script {
    answers: Mutex<VecDeque<Vec<PathBuf>>>,
    asked: Mutex<Vec<Ask>>,
}

impl Script {
    fn answer(&self, paths: Vec<PathBuf>) {
        self.answers.lock().unwrap().push_back(paths);
    }
}

impl Dialogs for Script {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        self.asked.lock().unwrap().push(ask.clone());
        self.answers.lock().unwrap().pop_front().unwrap_or_default()
    }
}

/// The page's side: the core, what it sent, the frames counted.
struct Page {
    core: NativeCore,
    rx: Receiver<Said>,
    frames: usize,
    last_frame: Vec<u8>,
    notices: Vec<String>,
    /// The display's size last told.
    display: Option<Value>,
    /// The bytes beside the last blob message.
    blob: Vec<u8>,
    /// The shell's window: its closes.
    window: Arc<Closes>,
}

impl Page {
    fn send(&self, command: Value) {
        self.core
            .post(json!({ "protocol": PROTOCOL, "command": command }).to_string());
    }

    /// The next event `pick` takes, within `limit` (frames and other events counted on the way).
    fn until(&mut self, what: &str, limit: Duration, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            let left = limit.saturating_sub(t.elapsed());
            match self.rx.recv_timeout(left) {
                Ok(Said::Frame(m)) => {
                    assert_eq!(m[0], FRAME_TAG);
                    self.frames += 1;
                    self.last_frame = m;
                }
                Ok(Said::Blob(e, bytes)) => {
                    if pick(&e) {
                        self.blob = bytes;
                        return e;
                    }
                }
                Ok(Said::Event(e)) => {
                    if e["type"] == "display" {
                        self.display = Some(e.clone());
                    }
                    if e["type"] == "notice" {
                        self.notices.push(e["text"].as_str().unwrap_or("").to_owned());
                    }
                    if e["type"] == "state" && e["state"].get("refused").is_some() {
                        panic!("{what}: the phone was refused: {}", e["state"]);
                    }
                    if pick(&e) {
                        return e;
                    }
                }
                Err(_) => panic!(
                    "{what}: nothing within {} s (notices: {:?})",
                    limit.as_secs(),
                    self.notices
                ),
            }
        }
    }

    fn typed(&mut self, ty: &str, limit: Duration) -> Value {
        self.until(ty, limit, |e| e["type"] == ty)
    }
}

/// A synthetic image a phone can run: an RH-20's identity block over the spin image.
fn runnable() -> Vec<u8> {
    let mut img = ngfxe_testkit::synth::mcu::spin(0x4000);
    ngfxe_testkit::synth::mcu::stamp(&mut img, &["V 04.08\n23-09-26\nRH-20\n(test)"]);
    img
}

/// A core over `d`'s roots, `die` its recent image (the caches empty), the shell's dialogs scripted.
fn start_with(d: &Path, die: Option<&Path>, dialogs: Option<Arc<Script>>) -> Page {
    let roots = Roots::under(d);
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    if let Some(die) = die {
        let mut recent = ngfxe_app_model::recent::Recent::default();
        recent.add(&die.display().to_string(), cfg!(windows));
        std::fs::write(roots.gui_toml(), recent.to_toml()).unwrap();
    }
    let (tx, rx) = channel();
    let mut options = Options::new(roots, false);
    if let Some(s) = dialogs {
        options.dialogs = s;
    }
    let window = Arc::new(Closes::default());
    options.window = Arc::clone(&window) as Arc<dyn Window>;
    let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
    Page {
        core,
        rx,
        frames: 0,
        last_frame: Vec::new(),
        notices: Vec::new(),
        display: None,
        blob: Vec::new(),
        window,
    }
}

const T: Duration = Duration::from_secs(120);

/// How far an LLE session runs at full speed before it closes: past the DSP's boot to the code the translator makes
/// blocks of. [C] on the 04.08 die from its kept state: no block by 150 M steps, a profile by 220 M; 300 M leaves room.
const LLE_STEPS: u64 = 300_000_000;

/// Powers the row on (`from`, `dsp`) and waits until it runs: its face.
fn power_on(p: &mut Page, key: &str, options: &Value, from: Value, dsp: &str) -> Value {
    p.send(json!({ "type": "open", "key": key, "options": options, "from": from, "dsp": dsp }));
    let opened = p.typed("opened", T);
    p.until("running", T, |e| e["type"] == "state" && e["state"] == "running");
    opened["face"].clone()
}

/// Runs the phone at full speed until its machine passed `steps`.
fn run_to(p: &mut Page, steps: u64) {
    p.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    p.until("steps", Duration::from_secs(600), |e| {
        e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= steps)
    });
    p.send(json!({ "type": "phone", "cmd": "full_speed", "on": false }));
}

fn close(p: &mut Page) {
    p.send(json!({ "type": "phone", "cmd": "close" }));
    p.until("closed", T, |e| e["type"] == "state" && e["state"] == "closed");
    // the library after a close: the phone's files are on disk
    p.typed("library", T);
}

/// A phone instance with its memory card, the card taken out before and a snapshot, both ways between the apps
/// (`node-card-trip.ts`): the desktop's export taken in by the browser's core under Node, whose phone folder then holds
/// the three files as they came, and the browser's export of it, with its history, dropped on another desktop core, whose
/// phone folder then holds them as they were.
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn a_phone_with_its_cards_and_a_snapshot_goes_both_ways_between_the_apps() {
    let test = "desktop_core::a_phone_with_its_cards_and_a_snapshot_goes_both_ways_between_the_apps";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = ngfxe_tests::web::dist_or_skip(test, &["ngfxe_web_core_bg.wasm"], "web build") else {
        return;
    };
    let Some(node) = ngfxe_tests::web::node_or_skip(test) else {
        return;
    };
    let scratch = TempDir::new("desktop-core-trip").expect("a scratch directory");
    let d = scratch.path();
    let now = ngfxe_app_files::PhoneTime::new(2005, [1, 1, 12, 0, 0]).expect("a time");
    let card_of = |size: usize, path: &str, bytes: &[u8]| {
        let given = [ngfxe_app_files::card::Given {
            path: path.to_owned(),
            data: Some(bytes.to_vec()),
            time: None,
        }];
        let sectors = ngfxe_app_files::card::SIZES[size].1;
        ngfxe_app_files::card::new_card(sectors, now, &given)
            .expect("a card")
            .to_file()
    };
    // a 128 MB card with a megabyte of music in the slot, a 32 MB one taken out before, a snapshot
    let music: Vec<u8> = (0..1_000_000_u32).map(|n| (n * 7 % 251) as u8).collect();
    let card = card_of(2, "Music files/Long.mp3", &music);
    let taken_out = card_of(0, "Images/Old.jpg", b"\xff\xd8\xff an old picture");
    let snapshot = b"a snapshot's bytes".to_vec();
    let desk = d.join("desk");
    let folder = Roots::under(&desk).phones().join("trip");
    std::fs::create_dir_all(folder.join("media")).unwrap();
    std::fs::create_dir_all(folder.join("snapshots")).unwrap();
    std::fs::copy(&die, folder.join("media").join("upp.nor")).unwrap();
    std::fs::write(folder.join("media").join("upp.mmc"), &card).unwrap();
    std::fs::write(folder.join("media").join("upp.mmc.out"), &taken_out).unwrap();
    std::fs::write(folder.join("snapshots").join("snap-1.snap"), &snapshot).unwrap();
    let hello = json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" });
    // the desktop's export, where its save dialog says
    let script = Arc::new(Script::default());
    let mut p = start_with(&desk, None, Some(Arc::clone(&script)));
    p.send(hello.clone());
    p.typed("ready", T);
    p.until("the library", T, |e| e["type"] == "library" && e["busy"] == false);
    let zip = d.join("out").join("trip.zip");
    std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
    script.answer(vec![zip.clone()]);
    p.send(json!({ "type": "export", "key": "phone:trip" }));
    let saved = p.typed("saved", T);
    assert_eq!(saved["path"], json!(zip.display().to_string()), "{test}: {saved}");
    p.core.stop();
    // taken in by the browser's core and exported again
    let back = d.join("out").join("trip-back.zip");
    let out = Command::new(&node)
        .arg(ngfxe_testkit::corpus::repo_root().join("src/emulator/libs/app/ngfxe-core/test/node-card-trip.ts"))
        .arg("--wasm")
        .arg(&dist)
        .arg("--zip")
        .arg(&zip)
        .arg("--out")
        .arg(&back)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no answer from node-card-trip.ts: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let r: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: {r}");
    let sum = |b: &[u8]| json!(ngfxe_digest::sha256_hex(b).to_string());
    let into = &r["taken_in"];
    assert_eq!(
        (&into["phones"], &into["left_out"]),
        (&json!(1), &json!(0)),
        "{test}: {r}"
    );
    assert_eq!(into["card"], sum(&card), "{test}: the card in the browser");
    assert_eq!(
        into["out"],
        sum(&taken_out),
        "{test}: the card taken out, in the browser"
    );
    assert_eq!(into["snapshot"], sum(&snapshot), "{test}: the snapshot in the browser");
    // dropped on another desktop: its phone folder holds the three as they were
    let other = d.join("other");
    let mut q = start_with(&other, None, Some(Arc::new(Script::default())));
    q.send(hello);
    q.typed("ready", T);
    q.until("the library", T, |e| e["type"] == "library" && e["busy"] == false);
    q.send(json!({ "type": "drop", "paths": [back.display().to_string()] }));
    let report = q.typed("import_report", T);
    assert_eq!(report["phones"], 1, "{test}: {report}");
    let phones: Vec<PathBuf> = std::fs::read_dir(Roots::under(&other).phones())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(phones.len(), 1, "{test}: {phones:?}");
    let f = &phones[0];
    assert_eq!(
        std::fs::read(f.join("media").join("upp.mmc")).unwrap(),
        card,
        "{test}: the card back"
    );
    assert_eq!(
        std::fs::read(f.join("media").join("upp.mmc.out")).unwrap(),
        taken_out,
        "{test}: the card taken out, back"
    );
    assert_eq!(
        std::fs::read(f.join("snapshots").join("snap-1.snap")).unwrap(),
        snapshot,
        "{test}: the snapshot back"
    );
    q.core.stop();
}

/// A phone run from the protocol on RH-20 04.08: `ready` with the desktop's capabilities, the key map and the library;
/// HLE power-on, frames at 1 × with the display's size at its scale, full speed, the live sources, a key, a snapshot
/// and an export; closed with its folder written; again from the snapshot, then in LLE mode, which only the log's
/// `DSP` line reports. Closing the window while it runs asks the page; the page's `close_window` closes it once.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn the_native_core_runs_a_phone_from_the_protocol_over_the_desktops_folders() {
    let name = "the_native_core_runs_a_phone_from_the_protocol_over_the_desktops_folders";
    let Some(die) = ngfxe_tests::die_or_skip(name, "rh20-0408") else {
        return;
    };
    let scratch = TempDir::new("desktop-core-run").expect("a scratch directory");
    let d = scratch.path();
    let script = Arc::new(Script::default());
    let mut p = start_with(d, Some(&die), Some(Arc::clone(&script)));
    // no phone runs: the window closes at once
    assert!(!p.core.close_asked(), "no phone: nothing to ask");
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let ready = p.typed("ready", T);
    // a core started without the program that reads a phone's files offers none of them (`native_files` has one)
    let caps: Vec<Value> = Capability::DESKTOP
        .iter()
        .filter(|c| **c != Capability::PhoneFiles)
        .map(|c| serde_json::to_value(c).unwrap())
        .collect();
    assert_eq!(ready["capabilities"], Value::Array(caps));
    assert!(ready["host"].as_str().unwrap().contains("desktop"), "{ready}");
    p.typed("keys", T);
    let lib = p.until("the library, identified", T, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let key = first_key(&lib);
    let image = row(&lib, &key).expect("the image's card");
    assert!(image["why"].is_null(), "it can run: {image}");
    assert_eq!(image["source"], "file", "an image listed by its path");
    let mut options = lib["options"][0][1].clone();
    options["keep_state"] = json!(true);
    // the display, attached: its size told at the scale
    p.send(json!({ "type": "display", "scale": 2, "dim": true }));
    p.typed("display", T);
    let face = power_on(&mut p, &key, &options, json!("kept"), "hle");
    let (w, h) = (face["lcd_w"].as_u64().unwrap(), face["lcd_h"].as_u64().unwrap());
    let shown = p.display.clone().expect("the display's size was told");
    assert_eq!(
        (shown["width"].as_u64(), shown["scale"].as_u64()),
        (Some(w * 2), Some(2))
    );
    run_to(&mut p, 150_000_000);
    assert!(p.frames > 1, "frames: {}", p.frames);
    live_sources(&mut p);
    let m = &p.last_frame;
    let (fw, fh) = (
        u64::from(u16::from_le_bytes([m[2], m[3]])),
        u64::from(u16::from_le_bytes([m[4], m[5]])),
    );
    assert_eq!((fw, fh), (w, h), "a frame is the LCD at 1 x");
    assert_eq!(m.len() as u64, FRAME_HEADER as u64 + w * h * 4);
    assert!(
        m[FRAME_HEADER..].chunks(4).any(|px| px[..3] != [0, 0, 0]),
        "the screen shows something"
    );
    // a key: its press and release reach the machine (the status names it held)
    p.send(json!({ "type": "phone", "cmd": "press", "key": 0, "down": true }));
    p.until("a key held", T, |e| {
        e["type"] == "status" && e["keys_down"].as_array().is_some_and(|k| !k.is_empty())
    });
    p.send(json!({ "type": "phone", "cmd": "press", "key": null, "down": false }));
    p.send(json!({ "type": "phone", "cmd": "save_snapshot" }));
    p.until("the snapshot", T, |e| {
        e["type"] == "notice" && e["text"].as_str().is_some_and(|t| t.starts_with("Snapshot saved"))
    });
    // Export: the phone's folder as a zip where the scripted save dialog says
    let zip = d.join("out").join("the phone.zip");
    script.answer(vec![zip.clone()]);
    p.send(json!({ "type": "export", "key": "" }));
    let saved = p.typed("saved", T);
    assert_eq!(saved["path"], json!(zip.display().to_string()), "{saved}");
    let bytes = std::fs::read(&zip).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    for part in ["/media/upp.nor", "/rtc.txt", "/snapshots/snap-"] {
        assert!(text.contains(part), "{part} in the zip");
    }
    assert!(matches!(script.asked.lock().unwrap().last().map(|a| &a.pick), Some(Pick::Save(n)) if n.ends_with(".zip")));
    close(&mut p);
    let phones: Vec<PathBuf> = std::fs::read_dir(d.join("data").join("phones"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(phones.len(), 1, "{phones:?}");
    let f = &phones[0];
    for file in [
        "media/upp.nor",
        "rtc.txt",
        "machine.txt",
        "options.toml",
        "session.log",
        "replays/1/session.ngrl",
    ] {
        assert!(f.join(file).is_file(), "{file} in {}", f.display());
    }
    assert!(std::fs::read_to_string(f.join("session.log")).unwrap().lines().count() > 1);
    // closed after six seconds of its time, before the operator's settings reached it: its next start is to send them
    let record = std::fs::read_to_string(f.join("machine.txt")).unwrap();
    assert!(ngfxe_app_shell::kept::settings_due(Some(&record)), "{record}");
    let snaps: Vec<_> = std::fs::read_dir(f.join("snapshots"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("snap-"))
        .collect();
    assert_eq!(snaps.len(), 1);
    // again from that snapshot, then in LLE mode from the kept state
    power_on(&mut p, &key, &options, json!("newest_snapshot"), "hle");
    close(&mut p);
    assert!(
        !f.join("dsp-xlat.xlp").exists(),
        "the stand-in keeps no translator profile"
    );
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    // the log, not a notice, reports the mode (the driver's `say_dsp`)
    assert!(
        !p.notices.iter().any(|n| n.starts_with("DSP")),
        "no notice says the DSP: {:?}",
        p.notices
    );
    // the close button while the phone runs is held until the page answers
    assert!(p.core.close_asked(), "a phone runs: the close is held");
    p.typed("close_asked", T);
    assert_eq!(p.window.count(), 0, "the window stays until the page answers");
    close(&mut p);
    assert!(!p.core.close_asked(), "stopped: nothing more to ask");
    let log = std::fs::read_to_string(f.join("session.log")).unwrap();
    assert!(
        log.lines()
            .any(|l| l.starts_with("DSP") && l.contains("--dsp lle: the phone's own DSP code")),
        "the phone's own DSP code is said by the LLE session's log, its DSP line: {log}"
    );
    p.send(json!({ "type": "close_window" }));
    let t = Instant::now();
    while p.window.count() == 0 && t.elapsed() < T {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(p.window.count(), 1, "the page's answer closes the window");
    p.core.stop();
}

/// The 5140's face lists its settings (heading, field, turn, temperature) with their sensor ids and ranges. A `sensor`
/// command by name reaches the session as `Command::Sensor`; one out of range, or naming a missing setting, is refused
/// with a notice and sends nothing.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn the_phones_world_is_set_from_the_protocol() {
    let name = "the_phones_world_is_set_from_the_protocol";
    let Some(die) = ngfxe_tests::die_or_skip(name, "npl5-v0317") else {
        return;
    };
    let scratch = TempDir::new("desktop-core-world").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, Some(&die), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    p.typed("keys", T);
    let lib = p.until("the library, identified", T, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let key = first_key(&lib);
    let mut options = lib["options"][0][1].clone();
    options["keep_state"] = json!(true);
    let face = power_on(&mut p, &key, &options, json!("kept"), "lle");
    let sensors: Vec<(String, u64, i64, i64)> = face["sensors"]
        .as_array()
        .expect("the 5140's face lists its settings")
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap().to_owned(),
                s["id"].as_u64().unwrap(),
                s["min"].as_i64().unwrap(),
                s["max"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        sensors,
        [
            ("heading".to_owned(), 0x100, 0, 3599),
            ("field".to_owned(), 0x101, 0, 1000),
            ("turn".to_owned(), 0x102, -3600, 3600),
            ("temperature".to_owned(), 0x103, -400, 1250),
        ]
    );
    run_to(&mut p, 20_000_000);
    p.send(json!({ "type": "phone", "cmd": "sensor", "name": "temperature", "value": 370 }));
    p.send(json!({ "type": "phone", "cmd": "sensor", "name": "heading", "value": 900 }));
    p.send(json!({ "type": "phone", "cmd": "sensor", "name": "temperature", "value": 2000 }));
    p.until("the range refused", T, |e| {
        e["type"] == "notice" && e["text"].as_str().is_some_and(|t| t.contains("goes from -400 to 1250"))
    });
    p.send(json!({ "type": "phone", "cmd": "sensor", "name": "humidity", "value": 1 }));
    p.until("the name refused", T, |e| {
        e["type"] == "notice" && e["text"].as_str().is_some_and(|t| t.contains("has no humidity to set"))
    });
    run_to(&mut p, 40_000_000);
    close(&mut p);
    let phones: Vec<PathBuf> = std::fs::read_dir(d.join("data").join("phones"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    let log = std::fs::read(phones[0].join("replays").join("1").join("session.ngrl")).expect("the replay log");
    let (_, records) = ngfxe_emu_proto::decode_replay(&log).expect("a log");
    let sensed: Vec<(u16, i32)> = records
        .iter()
        .filter_map(|r| match &r.entry {
            ngfxe_emu_proto::api::ReplayEntry::Command(ngfxe_emu_proto::api::Command::Sensor { id, value }) => {
                Some((id.0, *value))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        sensed,
        [(0x103, 370), (0x100, 900)],
        "the two in range, in order, and nothing else"
    );
    p.core.stop();
}

/// An LLE session keeps the DSP translator's profile in its phone's folder and exported zip, and per DSP program; the
/// next LLE session, and a new phone's first session from the same image, start warm from it (the log names the entry
/// count). A test of its own: the translator makes blocks only once the phone idles (`LLE_STEPS`).
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn an_lle_session_keeps_the_translators_profile_and_the_next_starts_warm_from_it() {
    let name = "an_lle_session_keeps_the_translators_profile_and_the_next_starts_warm_from_it";
    let Some(die) = ngfxe_tests::die_or_skip(name, "rh20-0408") else {
        return;
    };
    let scratch = TempDir::new("desktop-core-xlat").expect("a scratch directory");
    let d = scratch.path();
    let script = Arc::new(Script::default());
    let mut p = start_with(d, Some(&die), Some(Arc::clone(&script)));
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = p.until("the library, identified", T, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let key = first_key(&lib);
    let mut options = lib["options"][0][1].clone();
    options["keep_state"] = json!(true);
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    run_to(&mut p, LLE_STEPS);
    close(&mut p);
    let phones: Vec<PathBuf> = std::fs::read_dir(d.join("data").join("phones"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(phones.len(), 1, "{phones:?}");
    let f = &phones[0];
    let profile = std::fs::read(f.join("dsp-xlat.xlp")).expect("the translator's profile in the phone's folder");
    let entries = ngfxe_app_shell::dsp::profile_entries(&profile).expect("an XLP profile");
    assert!(entries > 0, "the profile holds the blocks made: {entries}");
    let zip = d.join("out").join("the lle phone.zip");
    script.answer(vec![zip.clone()]);
    p.send(json!({ "type": "export", "key": key }));
    p.typed("saved", T);
    assert!(
        String::from_utf8_lossy(&std::fs::read(&zip).unwrap()).contains("/dsp-xlat.xlp"),
        "the profile in Export phone's zip"
    );
    // the next session starts warm
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    run_to(&mut p, 20_000_000);
    close(&mut p);
    let log = std::fs::read_to_string(f.join("session.log")).unwrap();
    let warm = format!("the warm start: a profile of {entries} entries hot from the start");
    assert!(
        log.contains(&warm),
        "the second LLE session's warm start ({warm}) in its log"
    );
    let programs: Vec<PathBuf> = std::fs::read_dir(d.join("data").join("dsp-xlat"))
        .expect("the profiles kept by DSP program")
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(programs.len(), 1, "one program's: {programs:?}");
    let kept = std::fs::read(f.join("dsp-xlat.xlp")).unwrap();
    assert_eq!(
        std::fs::read(&programs[0]).unwrap(),
        kept,
        "the program's profile is the phone's"
    );
    let n = ngfxe_app_shell::dsp::profile_entries(&kept).unwrap();
    // a new phone from the same image starts warm from the program's profile
    p.send(json!({ "type": "make_phone", "image": key, "name": "Second phone", "options": options, "dsp": "lle" }));
    let (second, _) = made(&mut p);
    power_on(&mut p, &second, &options, json!("kept"), "lle");
    run_to(&mut p, 20_000_000);
    close(&mut p);
    let folder = std::fs::read_dir(d.join("data").join("phones"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|q| q != f)
        .expect("the new phone's folder");
    let log = std::fs::read_to_string(folder.join("session.log")).unwrap();
    let warm = format!("the warm start: a profile of {n} entries hot from the start");
    assert!(
        log.contains(&warm),
        "the new phone's first session warm from its program's profile ({warm}) in its log"
    );
    // the start-up cache cleared while a phone runs (Storage's Clear): the stores and the programs' profiles go at once,
    // the phone runs on, and writes its store again as it stops; while stores are not written
    // (`xlat_store::WRITTEN`) there is none before or after
    let written = ngfxe_app_shell::xlat_store::WRITTEN;
    let stores = d.join("data").join(ngfxe_app_shell::xlat_store::DIR);
    let held = |dir: &Path| std::fs::read_dir(dir).map_or(0, |r| r.flatten().count());
    assert_eq!(
        held(&stores) > 0,
        written,
        "the phones' stores kept where stores are written"
    );
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    run_to(&mut p, 10_000_000);
    p.send(json!({ "type": "clear_cache" }));
    let s = p.typed("storage", T);
    let cache = s["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["kind"] == "dsp")
        .map_or(0, |x| x["bytes"].as_u64().unwrap());
    assert_eq!(
        (cache, held(&stores), held(&d.join("data").join("dsp-xlat"))),
        (0, 0, 0),
        "the cache cleared: {s}"
    );
    run_to(&mut p, 12_000_000);
    close(&mut p);
    assert_eq!(
        held(&stores),
        usize::from(written),
        "the running phone's store written again as it stops, where stores are written"
    );
    p.core.stop();
}

#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn a_fast_start_is_the_pages_to_ask_for_and_its_clock_is_kept_as_far_as_it_ran() {
    let name = "a_fast_start_is_the_pages_to_ask_for_and_its_clock_is_kept_as_far_as_it_ran";
    let Some(die) = ngfxe_tests::die_or_skip(name, "rh20-0408") else {
        return;
    };
    let scratch = TempDir::new("desktop-core-fast").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, Some(&die), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = p.until("the library, identified", T, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let key = first_key(&lib);
    let mut options = lib["options"][0][1].clone();
    options["keep_state"] = json!(true);
    // not asked for: a start as ever, its log without a word of it
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    p.until("steps", T, |e| {
        e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= 20_000_000)
    });
    close(&mut p);
    let folder = std::fs::read_dir(d.join("data").join("phones"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .next()
        .expect("the phone's folder");
    let log = std::fs::read_to_string(folder.join("session.log")).unwrap();
    assert!(!log.contains("fast start"), "{log}");
    // asked for: over by itself once the phone rests, and the clock kept as far ahead of the host's as it ran
    p.send(json!({ "type": "open", "key": key, "options": options, "from": "kept", "dsp": "lle", "fast": true }));
    p.typed("opened", T);
    let over = p.until("the fast start's end", Duration::from_secs(300), |e| {
        e["type"] == "log" && e["lines"].to_string().contains("fast start  over at ")
    });
    let line = over["lines"].to_string();
    let after = |what: &str| -> u64 {
        let digits = line.split(what).nth(1).unwrap_or_else(|| panic!("{what}: {line}"));
        digits.split(' ').next().unwrap().parse().unwrap()
    };
    let (at, ahead) = (after("over at "), after("its clock "));
    assert!((5..60).contains(&at) && ahead <= at, "{line}");
    close(&mut p);
    let kept = ngfxe_host::rtc::parse(&std::fs::read(folder.join(ngfxe_app_model::folder::RTC_FILE)).unwrap()).unwrap();
    let now = i64::try_from(ngfxe_app_shell::native::folders::unix_now()).unwrap();
    let left = ngfxe_host::rtc::ahead(&kept, now);
    assert!(left.abs_diff(ahead) <= 2, "{line}; {left} s ahead as kept");
    p.core.stop();
}

/// The only live camera the test opens: OBS Studio's virtual camera, a software picture.
const LIVE_CAMERA: &str = "OBS Virtual Camera";

/// The only live microphone the test opens: VB-Audio's virtual cable. "Virtual" in a driver's name is not enough: a
/// headset's or a remote player's microphone relayed to the host comes through a virtual driver too.
const LIVE_MIC: &str = "CABLE Output (VB-Audio Virtual Cable)";

/// Whether the listed device `listed` is `name`: that name alone or followed only by the audio system's suffix (cpal's
/// ` [Microphone]`, ` via …`), never a device whose name merely starts with it.
fn is_named(listed: &str, name: &str) -> bool {
    listed
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(" [") || rest.starts_with(" via "))
}

/// [`LIVE_CAMERA`] and [`LIVE_MIC`] as the host's `devices` answer lists them, each `None` where no device has that
/// name.
fn named_sources(dev: &Value) -> (Option<String>, Option<String>) {
    let find = |list: &str, name: &str| {
        dev[list]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|d| is_named(d, name))
            .map(str::to_owned)
    };
    (find("cameras", LIVE_CAMERA), find("mics", LIVE_MIC))
}

/// Opens [`LIVE_CAMERA`] and [`LIVE_MIC`] by name while the phone runs (`host_capture`), never a real device: each
/// shows in the status, then is let go. A host without one skips it; one that will not open (busy, refused) is
/// reported and passes.
fn live_sources(p: &mut Page) {
    p.send(json!({ "type": "devices" }));
    let dev = p.typed("devices", T);
    let refused = |e: &Value| e["type"] == "notice" && e["text"].as_str().is_some_and(|t| t.contains("cannot be used"));
    let (cam, mic) = named_sources(&dev);
    match cam {
        None => say(&format!(
            "desktop_core: the live camera skipped: this host lists no {LIVE_CAMERA} (no other camera is opened)"
        )),
        Some(cam) => {
            p.send(json!({ "type": "live_camera", "name": cam }));
            let e = p.until("the live camera", T, |e| {
                (e["type"] == "status" && e["live_camera"] == json!(cam)) || refused(e)
            });
            if e["type"] == "status" {
                p.until("a live frame taken", T, |e| {
                    e["type"] == "stats" && e["live_frames"].as_u64().is_some_and(|n| n > 0)
                });
                p.send(json!({ "type": "live_camera", "name": null }));
                p.until("the camera let go", T, |e| {
                    e["type"] == "status" && e["live_camera"].is_null()
                });
                say(&format!(
                    "desktop_core: the live camera {cam} seen live, its frames taken"
                ));
            } else {
                say(&format!(
                    "desktop_core: the live camera {cam} did not open: {}",
                    e["text"]
                ));
            }
        }
    }
    match mic {
        None => say(&format!(
            "desktop_core: the live microphone skipped: this host lists no {LIVE_MIC} (no other microphone is opened)"
        )),
        Some(mic) => {
            p.send(json!({ "type": "live_mic", "name": mic }));
            let e = p.until("the live microphone", T, |e| {
                (e["type"] == "status" && e["live_mic"] == json!(mic)) || refused(e)
            });
            p.send(json!({ "type": "live_mic", "name": null }));
            say(&format!(
                "desktop_core: the live microphone {mic}: {}",
                if e["type"] == "status" {
                    "heard live"
                } else {
                    "did not open"
                }
            ));
        }
    }
}

/// Only the named virtual devices are live sources, whatever real cameras and microphones the host lists; a device
/// whose name merely starts with theirs does not count.
#[test]
fn the_live_sources_are_the_named_virtual_devices_alone() {
    let host = json!({
        "cameras": ["Meta Quest 3", "MX Brio", "OBS Virtual Camera", "Logi C270 HD WebCam"],
        "mics": [
            "Microphone (Virtual Desktop Audio) [Microphone]",
            "Microphone (USB Audio) [Microphone]",
            "CABLE Output (VB-Audio Virtual Cable) [Microphone]",
        ],
    });
    assert_eq!(
        named_sources(&host),
        (
            Some("OBS Virtual Camera".to_owned()),
            Some("CABLE Output (VB-Audio Virtual Cable) [Microphone]".to_owned())
        )
    );
    let real_only = json!({
        "cameras": ["Meta Quest 3", "MX Brio"],
        "mics": ["Microphone (Virtual Desktop Audio) [Microphone]", "Headset Microphone (Oculus Virtual Audio Device)"],
    });
    assert_eq!(named_sources(&real_only), (None, None));
    assert_eq!(named_sources(&json!({ "cameras": [], "mics": [] })), (None, None));
    let near_names = json!({
        "cameras": ["OBS Virtual Camera 2"],
        "mics": ["CABLE Output (VB-Audio Virtual Cable) 16ch [Microphone]"],
    });
    assert_eq!(named_sources(&near_names), (None, None));
    assert!(is_named("CABLE Output (VB-Audio Virtual Cable) via Virtual", LIVE_MIC));
    assert!(is_named(LIVE_CAMERA, LIVE_CAMERA));
}

/// The library once its images are identified (not busy).
fn identified(p: &mut Page) -> Value {
    p.until("the library, identified", T, |e| {
        e["type"] == "library" && e["busy"] == false
    })
}

/// The card of the firmware image listed under `key`.
fn row<'a>(lib: &'a Value, key: &str) -> Option<&'a Value> {
    lib["images"].as_array()?.iter().find(|e| e["key"] == key)
}

/// The key of the first panel listed.
fn first_key(lib: &Value) -> String {
    lib["panels"][0][0].as_str().expect("a listed key").to_owned()
}

/// Copies the tests' drawn skin (`ngfxe-skin`'s `tests/fixtures/drawn-phone/`) as an importable skin with id `id`: its
/// manifest, picture (a lossless WebP cutout) and readme; its original stays outside, as a built-in skin's does.
fn skin_copy(to: &Path, id: &str) -> PathBuf {
    let from = ngfxe_testkit::corpus::repo_root().join("src/emulator/libs/app/ngfxe-skin/tests/fixtures/drawn-phone");
    let dir = to.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let json = std::fs::read_to_string(from.join("skin.json"))
        .unwrap()
        .replace("\"id\": \"drawn-phone\"", &format!("\"id\": \"{id}\""));
    std::fs::write(dir.join("skin.json"), json).unwrap();
    for f in ["main-front.webp", "README.md"] {
        std::fs::copy(from.join(f), dir.join(f)).unwrap();
    }
    dir
}

/// The host's services behind the shell's dialogs and drops, with no firmware (a scripted `Dialogs` answers): images
/// and folders imported by path; a skin folder dropped, its picture served as a blob and other files refused, then
/// deleted; the DSP choice kept in `dsp.toml` for the next core; devices listed, none opened; Export without a folder
/// and content with no phone refused.
#[test]
fn the_hosts_own_services_take_files_by_their_paths() {
    let scratch = TempDir::new("desktop-core-host").expect("a scratch directory");
    let d = scratch.path();
    let script = Arc::new(Script::default());
    let mut p = start_with(d, None, Some(Arc::clone(&script)));
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let ready = p.typed("ready", T);
    for cap in [
        "host_dialogs",
        "host_capture",
        "host_dsp",
        "image_server",
        "tcp_links",
        "export",
        "content",
    ] {
        assert!(
            ready["capabilities"].as_array().unwrap().contains(&json!(cap)),
            "{cap}: {ready}"
        );
    }
    // the DSP choice from dsp.toml (none yet: the phone's own DSP code)
    assert_eq!(ready["dsp"], "lle");
    identified(&mut p);

    // an image picked in the host's dialog, listed by its path
    let img = d.join("pick").join("an image.nor");
    std::fs::create_dir_all(img.parent().unwrap()).unwrap();
    std::fs::write(&img, runnable()).unwrap();
    script.answer(vec![img.clone()]);
    p.send(json!({ "type": "pick", "what": "images" }));
    let report = p.typed("import_report", T);
    assert_eq!(report["images"], 1, "{report}");
    let lib = identified(&mut p);
    let key = img.display().to_string();
    assert_eq!(
        row(&lib, &key).map(|r| r["source"].clone()),
        Some(json!("file")),
        "listed by its path: {lib}"
    );
    assert_eq!(script.asked.lock().unwrap()[0].pick, Pick::Files);

    // a folder picked: a die cache's folder (its die listed by its path) and a phone folder (copied in)
    let src = d.join("elsewhere");
    let cache_die = src.join("zz-u2").join("r3").join("final.nor");
    std::fs::create_dir_all(cache_die.parent().unwrap()).unwrap();
    std::fs::write(&cache_die, runnable()).unwrap();
    std::fs::create_dir_all(src.join("zz-u2").join("work")).unwrap();
    std::fs::write(src.join("zz-u2").join("work").join("log.txt"), b"factory").unwrap();
    let phone = src.join("phones").join("my-phone");
    std::fs::create_dir_all(phone.join("media")).unwrap();
    std::fs::write(phone.join("media").join("upp.nor"), vec![0u8; 4096]).unwrap();
    std::fs::write(phone.join("rtc.txt"), b"rtc").unwrap();
    script.answer(vec![src.clone()]);
    p.send(json!({ "type": "pick", "what": "folder" }));
    let report = p.typed("import_report", T);
    assert_eq!(
        (&report["images"], &report["phones"]),
        (&json!(1), &json!(1)),
        "{report}"
    );
    let kept = d.join("data").join("phones").join("my-phone");
    assert!(kept.join("media").join("upp.nor").is_file() && kept.join("rtc.txt").is_file());
    let lib = identified(&mut p);
    assert!(
        row(&lib, &cache_die.display().to_string()).is_some(),
        "the cache's die: {lib}"
    );

    // a skin folder dropped: imported into the configuration folder's skins/
    let skin = skin_copy(&d.join("skins-src"), "test-u2-front");
    p.send(json!({ "type": "drop", "paths": [skin.display().to_string()] }));
    let report = p.typed("import_report", T);
    assert!(
        report["notes"][0].as_str().unwrap().contains("Imported \u{201c}"),
        "{report}"
    );
    assert!(
        d.join("config")
            .join("skins")
            .join("test-u2-front")
            .join("skin.json")
            .is_file()
    );
    // its picture, checked against its manifest, as a blob message
    p.send(json!({ "type": "skin_file", "id": "test-u2-front", "file": "main-front.webp" }));
    let e = p.until("the picture", T, |e| e["type"] == "skin_file");
    assert_eq!(e["error"], Value::Null, "{e}");
    assert_eq!(p.blob, std::fs::read(skin.join("main-front.webp")).unwrap());
    // the manifest and the original (held outside the package) are not the picture
    for file in ["skin.json", "main-front-original.png"] {
        p.send(json!({ "type": "skin_file", "id": "test-u2-front", "file": file }));
        let e = p.until("a refusal", T, |e| e["type"] == "skin_file");
        assert!(e["error"].as_str().unwrap().contains("is not the skin"), "{file}: {e}");
    }
    p.send(json!({ "type": "remove", "key": "skin:test-u2-front" }));
    let report = p.typed("import_report", T);
    assert!(report["notes"][0].as_str().unwrap().contains("removed"), "{report}");

    // a DSP choice against the default (the stand-in), kept in dsp.toml for the next core
    p.send(json!({ "type": "dsp", "dsp": "hle" }));
    // the host's cameras and microphones listed, none opened, and which of them `live_sources` would open
    p.send(json!({ "type": "devices" }));
    let e = p.typed("devices", T);
    assert!(e["cameras"].is_array() && e["mics"].is_array(), "{e}");
    let (cam, mic) = named_sources(&e);
    say(&format!(
        "desktop_core: this host lists {} camera(s) and {} microphone(s); the live sources would open {} and {}",
        e["cameras"].as_array().map_or(0, Vec::len),
        e["mics"].as_array().map_or(0, Vec::len),
        cam.map_or_else(
            || format!("no camera (no {LIVE_CAMERA})"),
            |c| format!("the camera {c}")
        ),
        mic.map_or_else(
            || format!("no microphone (no {LIVE_MIC})"),
            |m| format!("the microphone {m}")
        ),
    ));
    assert!(
        std::fs::read_to_string(d.join("config").join("dsp.toml"))
            .unwrap()
            .contains("dsp = \"hle\""),
        "kept in dsp.toml"
    );
    // Export of a row without a folder fails with no dialog
    p.send(json!({ "type": "export", "key": key }));
    p.until("Export's refusal", T, |e| {
        e["type"] == "failed" && e["message"].as_str().is_some_and(|t| t.starts_with("Export:"))
    });
    // content with no phone running is refused
    let tone = d.join("tone.mid");
    std::fs::write(&tone, b"MThd\0\0\0\x06\0\0\0\x01\0\x60").unwrap();
    p.send(json!({ "type": "drop", "paths": [tone.display().to_string()] }));
    p.until("content with no phone", T, |e| {
        e["type"] == "notice"
            && e["text"]
                .as_str()
                .is_some_and(|t| t == "tone.mid not installed: start a phone first")
    });
    p.core.stop();

    let mut q = start_with(d, None, None);
    q.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    // the kept choice wins over the default
    assert_eq!(q.typed("ready", T)["dsp"], "hle");
    q.core.stop();
}

/// With no phone running, the page holds the window's close (`hold_close`, a skin draft unsaved): a close asks the
/// page and waits for its `close_window`; released, a close asks nothing.
#[test]
fn the_page_holds_the_windows_close_while_it_has_a_draft_to_keep() {
    let scratch = TempDir::new("desktop-core-hold").expect("a scratch directory");
    let mut p = start_with(scratch.path(), None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    assert!(!p.core.close_asked(), "no phone, nothing held: nothing to ask");
    p.send(json!({ "type": "hold_close", "hold": true }));
    // held once the core's thread takes the command
    let t = Instant::now();
    while !p.core.close_asked() {
        assert!(t.elapsed() < T, "the hold was never taken");
        std::thread::sleep(Duration::from_millis(20));
    }
    p.typed("close_asked", T);
    assert_eq!(p.window.count(), 0, "the window stays until the page answers");
    // the page's answer once its draft is saved: the hold released, the window closed once
    p.send(json!({ "type": "hold_close", "hold": false }));
    p.send(json!({ "type": "close_window" }));
    let t = Instant::now();
    while p.window.count() == 0 && t.elapsed() < T {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(p.window.count(), 1, "the page's answer closes the window");
    assert!(!p.core.close_asked(), "let go: nothing more to ask");
    p.core.stop();
}

/// Publishes a synthetic die (no firmware, `t0.07`, as in desktop_premade) into `dir` and returns its id.
fn published_die(dir: &Path, build: &str) -> String {
    use ngfxe_tests::premade::{self, PublishedAs};
    let die = premade::mcu_image(0x4000, &["V t0.07\n25-09-26\nRH-20\n(test)"]);
    let release = PublishedAs {
        firmware: "t0.07",
        made: "2026-09-30T12:00:00Z",
        ..PublishedAs::default()
    };
    premade::publish_as(dir, build, &release, &die)
}

/// Pre-built images through the native core (`image_server`): ngfxe's registry off at first (nothing asked, the
/// banner offered); a folder added as a registry and kept in `registries.toml`; ngfxe's turned on; a download ends
/// with the row its die became, the die in the die cache and listed. Skips when `NGFXE_IMAGE_SERVER` fixes the server.
#[test]
fn the_pre_made_images_come_from_the_hosts_own_server() {
    let scratch = TempDir::new("desktop-core-premade").expect("a scratch directory");
    let d = scratch.path();
    let id = published_die(&d.join("pub"), "zz-u2-premade");
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    identified(&mut p);
    // no server named yet (unless the environment names one), the registry off
    p.send(json!({ "type": "catalog", "server": "" }));
    let c = p.typed("catalog", T);
    if c["fixed"] == true {
        p.core.stop();
        return skip(
            "the_pre_made_images_come_from_the_hosts_own_server",
            "NGFXE_IMAGE_SERVER is set: the server cannot be named here",
        );
    }
    assert_eq!(
        (c["off"].clone(), c["banner"].clone(), c["error"].clone()),
        (json!(true), json!(true), Value::Null),
        "{c}"
    );
    let server = d.join("pub").display().to_string();
    p.send(json!({ "type": "catalog", "server": server }));
    let c = p.until("the catalogue", T, |e| {
        e["type"] == "catalog" && e["error"].is_null() && e["off"].is_null()
    });
    assert_eq!(
        (c["server"].clone(), c["banner"].clone()),
        (json!(server), json!(true)),
        "{c}"
    );
    p.send(json!({ "type": "catalog", "server": "", "enabled": true }));
    let c = p.until("the catalogue", T, |e| e["type"] == "catalog" && e["error"].is_null());
    assert_eq!(
        (c["server"].clone(), c["banner"].clone()),
        (json!(server), Value::Null),
        "{c}"
    );
    let first = &c["groups"][0]["rows"][0];
    assert_eq!(
        (first["id"].clone(), first["action"].clone()),
        (json!(id), json!("download")),
        "{c}"
    );
    assert!(
        std::fs::read_to_string(d.join("config").join("registries.toml"))
            .unwrap()
            .contains("pub")
    );
    p.send(json!({ "type": "fetch_image", "id": id, "replace": false }));
    let done = p.until("the download's end", T, |e| {
        e["type"] == "image" && e["transfer"]["kind"] != "running"
    });
    assert_eq!(done["transfer"]["kind"], "done", "{done}");
    let key = done["transfer"]["key"].as_str().unwrap().to_owned();
    let die = d.join("dies").join("zz-u2-premade").join("r3").join("final.nor");
    assert!(die.is_file(), "where the factory puts it");
    // the index asked for at once, as the page does after a download: the row offers Power on for the row the die
    // became, not Download again, even before the install's scan lists it
    p.send(json!({ "type": "catalog", "server": "" }));
    let c = p.typed("catalog", T);
    let again = &c["groups"][0]["rows"][0];
    assert_eq!(
        (again["action"].clone(), again["key"].clone()),
        (json!("power_on"), json!(key)),
        "{c}"
    );
    // the install's scan may have sent the library while the index was awaited: ask again
    p.send(json!({ "type": "refresh" }));
    let lib = identified(&mut p);
    assert!(row(&lib, &key).is_some(), "the row it became: {key} in {lib}");
    p.core.stop();
}

// ---------------------------------------------------------------------------------------------------------------
// phones, firmware images, snapshots and configuration at the protocol (the desktop half of the web app's
// fresh-profile journey)

/// The phone card keyed `key` in a model.
fn card<'a>(lib: &'a Value, key: &str) -> Option<&'a Value> {
    lib["phones"].as_array()?.iter().find(|e| e["key"] == key)
}

/// The library, asked for again, once its phones are as `pick` wants them.
fn phones_when(p: &mut Page, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
    p.send(json!({ "type": "refresh" }));
    p.until(what, T, |e| e["type"] == "library" && e["busy"] == false && pick(e))
}

/// The phone a `made` event names, and the library asked for again until it lists that phone.
fn made(p: &mut Page) -> (String, Value) {
    let key = p.typed("made", T)["key"].as_str().unwrap().to_owned();
    let lib = phones_when(p, "the new phone listed", |e| card(e, &key).is_some());
    (key, lib)
}

/// With no server in the environment and none on in `registries.toml`, the desktop's image source is the local images
/// folder (the data folder's `images/`, a published folder).
#[test]
fn the_local_images_folder_is_the_desktops_image_source_by_default() {
    let scratch = TempDir::new("desktop-core-local-images").expect("a scratch directory");
    let d = scratch.path();
    let id = published_die(&d.join("data").join("images"), "zz-w2-local");
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    identified(&mut p);
    p.send(json!({ "type": "catalog", "server": "" }));
    let c = p.typed("catalog", T);
    if c["fixed"] == true {
        p.core.stop();
        return skip(
            "the_local_images_folder_is_the_desktops_image_source_by_default",
            "NGFXE_IMAGE_SERVER is set: it wins over the local images folder",
        );
    }
    assert!(c["error"].is_null(), "{c}");
    assert_eq!(c["server"], json!(d.join("data").join("images").display().to_string()));
    assert_eq!(c["groups"][0]["rows"][0]["id"], json!(id), "{c}");
    p.core.stop();
}

/// `die` listed as the build's ready-made image by a registry in `dir`: its id.
fn listed_as(dir: &Path, die: &[u8]) -> String {
    use ngfxe_tests::premade::{self, PublishedAs};
    let release = PublishedAs {
        firmware: "04.08",
        ..PublishedAs::default()
    };
    premade::publish_as(dir, "zz-update", &release, die)
}

/// The registry in `served` asked for its images, once it lists what the one in `now` does; `false` where the
/// environment names another.
fn asks(p: &mut Page, served: &Path, now: &Path) -> bool {
    p.send(json!({ "type": "catalog", "server": "" }));
    if p.typed("catalog", T)["fixed"] == true {
        return false;
    }
    let _ = std::fs::remove_dir_all(served);
    for (rel, file) in ngfxe_app_shell::native::folders::walk(now, "", usize::MAX) {
        let to = served.join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(file, to).unwrap();
    }
    let server = served.display().to_string();
    // named the first time, then read again
    for ask in [
        json!({ "type": "catalog", "server": server, "enabled": true }),
        json!({ "type": "catalog", "server": "" }),
    ] {
        p.send(ask);
        p.until("the registry's images", T, |e| {
            e["type"] == "catalog" && e["error"].is_null() && e["off"].is_null()
        });
    }
    true
}

/// The image `id` downloaded, or updated in its place (`replace`): how the transfer ended.
fn fetched(p: &mut Page, id: &str, replace: bool) -> Value {
    p.send(json!({ "type": "fetch_image", "id": id, "replace": replace }));
    p.until("the download's end", T, |e| {
        e["type"] == "image" && e["transfer"]["kind"] != "running"
    })["transfer"]
        .clone()
}

/// The running phone's snapshot saved as `name`, once the phone has run a moment: its file.
fn saved_snapshot(p: &mut Page, name: &str) -> String {
    p.until("the phone's steps", T, |e| {
        e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s > 0)
    });
    p.send(json!({ "type": "phone", "cmd": "save_snapshot", "name": name }));
    let named = |s: &Value| s["name"] == name;
    let l = p.until("the snapshot listed by its name", T, |e| {
        e["type"] == "snapshots" && e["list"].as_array().is_some_and(|l| l.iter().any(named))
    });
    let one = l["list"].as_array().unwrap().iter().find(|s| named(s)).unwrap();
    one["file"].as_str().unwrap().to_owned()
}

/// What a start of the phone `key` from the snapshot `snap` is refused with; `None`: it runs, and is closed again.
fn refusal(p: &mut Page, key: &str, options: &Value, snap: &str) -> Option<Value> {
    p.send(json!({ "type": "open", "key": key, "options": options, "from": { "snapshot": snap }, "dsp": "hle" }));
    let t = Instant::now();
    loop {
        match p.rx.recv_timeout(T.saturating_sub(t.elapsed())) {
            Ok(Said::Event(e)) if e["type"] == "state" && e["state"] == "running" => break,
            Ok(Said::Event(e)) if e["type"] == "state" && !e["state"]["refused"].is_null() => {
                return Some(e["state"]["refused"].clone());
            }
            Ok(_) => {}
            Err(_) => panic!("neither run nor refused"),
        }
    }
    close(p);
    None
}

/// The images kept in the phone folder `folder`, by their files' names.
fn kept_images(folder: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(folder.join("replays").join("images"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Every file under `dir`, by its path there, with its bytes' SHA-256.
fn files_of(dir: &Path) -> Vec<(String, String)> {
    let files = ngfxe_app_shell::native::folders::walk(dir, "", usize::MAX);
    let sum = |p: &Path| ngfxe_digest::sha256_hex(&std::fs::read(p).unwrap()).to_string();
    files.into_iter().map(|(rel, p)| (rel, sum(&p))).collect()
}

/// What *Storage…* counts for the phones, bytes.
fn phones_bytes(p: &mut Page) -> u64 {
    p.send(json!({ "type": "storage" }));
    let e = p.typed("storage", T);
    let parts = e["parts"].as_array().cloned().unwrap_or_default();
    let phones = parts.iter().find(|x| x["kind"] == "phones");
    phones.and_then(|x| x["bytes"].as_u64()).unwrap_or(0)
}

/// A phone whose flash image the library updates, rebuilds or deletes keeps its snapshots: one taken in its first
/// session, which starts from the image itself and leaves no copy of it, starts and exports after, though it was never
/// opened before. The image is kept in the folder of each phone that needs it before the other takes its place, for a
/// phone that runs from it too; counted among the phones' files; duplicated and exported with the snapshots; and gone
/// with the last snapshot that names it. An update that ends between the two leaves the image that was there; one that
/// cannot keep it says so, and leaves it too. No firmware: the phone is the synthetic one.
#[test]
fn a_first_sessions_snapshot_outlives_its_flash_image() {
    use ngfxe_tests::premade;
    let test = "a_first_sessions_snapshot_outlives_its_flash_image";
    let scratch = TempDir::new("desktop-core-update").expect("a scratch directory");
    let d = scratch.path();
    let (old, new) = (premade::running_die(1), premade::running_die(2));
    let hash = |die: &[u8]| format!("{:016x}", ngfxe_app_shell::startdie::die_hash(die));
    let kept_as = |die: &[u8]| vec![format!("{}.nor.gz", hash(die))];
    let (served, first, second) = (d.join("served"), d.join("first"), d.join("second"));
    let (id, newer) = (listed_as(&first, &old), listed_as(&second, &new));
    let script = Arc::new(Script::default());
    let mut p = start_with(d, None, Some(Arc::clone(&script)));
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    if !asks(&mut p, &served, &first) {
        p.core.stop();
        return skip(test, "NGFXE_IMAGE_SERVER is set: the server cannot be named here");
    }
    let image = fetched(&mut p, &id, false)["key"].as_str().unwrap().to_owned();
    let die = PathBuf::from(&image);
    assert_eq!(std::fs::read(&die).unwrap(), old);
    p.send(json!({ "type": "refresh" }));
    p.until("the image listed", T, |e| {
        e["type"] == "library" && row(e, &image).is_some()
    });
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    let phone = |p: &mut Page, name: &str| {
        p.send(json!({ "type": "make_phone", "image": image, "name": name, "options": options, "dsp": "hle" }));
        let (key, _) = made(p);
        let folder = d.join("data").join("phones").join(key.trim_start_matches("phone:"));
        (key, folder)
    };
    // each one's first session, from the image: one with a snapshot never opened, one with none
    let (alone, alone_dir) = phone(&mut p, "Alone");
    power_on(&mut p, &alone, &options, json!("kept"), "hle");
    let alone_snap = saved_snapshot(&mut p, "Before");
    close(&mut p);
    let (plain, plain_dir) = phone(&mut p, "Plain");
    power_on(&mut p, &plain, &options, json!("kept"), "hle");
    close(&mut p);
    // and one with a snapshot of its second session too, from the memory it kept (another die: a byte of its own)
    let (twice, twice_dir) = phone(&mut p, "Twice");
    power_on(&mut p, &twice, &options, json!("kept"), "hle");
    let twice_first = saved_snapshot(&mut p, "First");
    close(&mut p);
    let memory = twice_dir.join("media").join("upp.nor");
    let mut own = std::fs::read(&memory).unwrap();
    let at = own.len() / 2 + 1;
    own[at] = 0;
    std::fs::write(&memory, &own).unwrap();
    power_on(&mut p, &twice, &options, json!("kept"), "hle");
    let twice_second = saved_snapshot(&mut p, "Second");
    close(&mut p);

    // the zip of a phone whose snapshot only the library's image serves has that image
    let zip = d.join("alone.zip");
    script.answer(vec![zip.clone()]);
    p.send(json!({ "type": "export", "key": alone }));
    p.typed("saved", T);
    let zipped = std::fs::read(&zip).unwrap();
    let inside = format!("/replays/images/{}", kept_as(&old)[0]);
    assert!(
        String::from_utf8_lossy(&zipped).contains(&inside),
        "{inside} in the zip"
    );
    assert_eq!(kept_images(&alone_dir), Vec::<String>::new(), "nothing kept yet");

    // an image that cannot be kept stays, and why is said (a file is in the folder's way)
    let blocked = alone_dir.join("replays").join("images");
    std::fs::write(&blocked, b"in the way").unwrap();
    assert!(asks(&mut p, &served, &second));
    let end = fetched(&mut p, &newer, true);
    let why = end["why"].as_str().unwrap_or_default();
    assert!(
        end["kind"] == "failed" && why.contains("Alone needs the flash image that is here now"),
        "{end}"
    );
    assert_eq!(std::fs::read(&die).unwrap(), old, "the image stays");
    std::fs::remove_file(&blocked).unwrap();

    // an update that fails once the image was kept (a folder where the other's temporary goes): nothing changed, and
    // the room is free again
    let counted = phones_bytes(&mut p);
    let mut temporary = die.clone().into_os_string();
    temporary.push(format!(".tmp-{}", std::process::id()));
    std::fs::create_dir_all(&temporary).unwrap();
    assert_eq!(fetched(&mut p, &newer, true)["kind"], "failed");
    assert_eq!(std::fs::read(&die).unwrap(), old, "the image stays");
    assert_eq!(kept_images(&alone_dir), Vec::<String>::new());
    // the line a replay's start gets as it is first looked at apart
    let line = 64;
    assert!((counted..counted + line).contains(&phones_bytes(&mut p)));
    std::fs::remove_dir(&temporary).unwrap();

    // one cut between the two, the app gone: the image is kept, the library's is as it was, and part of the other lies
    // beside it. The app started again, the snapshot starts, and the update goes on whole
    let (cut, cut_dir) = phone(&mut p, "Cut");
    power_on(&mut p, &cut, &options, json!("kept"), "hle");
    let cut_snap = saved_snapshot(&mut p, "Before");
    close(&mut p);
    let packed = ngfxe_app_shell::native::launch::pack_image(&die, &old).unwrap();
    ngfxe_app_shell::native::launch::keep_image(&cut_dir.join("replays"), &packed).unwrap();
    std::fs::write(&temporary, &new[..new.len() / 2]).unwrap();
    p.core.stop();
    let mut p = start_with(d, None, Some(Arc::clone(&script)));
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    identified(&mut p);
    assert_eq!(refusal(&mut p, &cut, &options, &cut_snap), None);
    assert_eq!(kept_images(&cut_dir), kept_as(&old));

    // the update whole: the other image is the library's, and each phone that needs the one that went has it, once,
    // among its own files; the phone with no snapshot does not
    assert!(asks(&mut p, &served, &second));
    let counted = phones_bytes(&mut p);
    let end = fetched(&mut p, &newer, true);
    assert_eq!((&end["kind"], &end["key"]), (&json!("done"), &json!(image)), "{end}");
    assert_eq!(std::fs::read(&die).unwrap(), new);
    let of = |dir: &Path| std::fs::metadata(dir.join("replays/images").join(&kept_as(&old)[0])).map_or(0, |m| m.len());
    assert!(of(&alone_dir) > 0 && of(&alone_dir) == of(&twice_dir));
    assert_eq!(kept_images(&plain_dir), Vec::<String>::new());
    assert_eq!(kept_images(&cut_dir), kept_as(&old));
    let two = counted + 2 * of(&alone_dir);
    assert!((two..two + line).contains(&phones_bytes(&mut p)));

    // a phone of the other image, and that one updated in its turn, twice: each phone keeps the one it needs, and no
    // second copy of it
    let (later, later_dir) = phone(&mut p, "Later");
    power_on(&mut p, &later, &options, json!("kept"), "hle");
    let later_snap = saved_snapshot(&mut p, "Before");
    close(&mut p);
    let mut counted = Vec::new();
    for (registry, id) in [(&first, &id), (&second, &newer)] {
        assert!(asks(&mut p, &served, registry));
        assert_eq!(fetched(&mut p, id, true)["kind"], "done");
        assert_eq!(kept_images(&later_dir), kept_as(&new));
        for dir in [&alone_dir, &twice_dir, &cut_dir] {
            assert_eq!(kept_images(dir), kept_as(&old));
        }
        counted.push(phones_bytes(&mut p));
    }
    assert_eq!(counted[0], counted[1]);
    assert_eq!(refusal(&mut p, &later, &options, &later_snap), None);

    // the snapshot never opened starts and exports from the one kept
    let out = d.join("out.nor");
    let exported = |p: &mut Page, key: &str, snap: &str| {
        script.answer(vec![out.clone()]);
        p.send(json!({ "type": "export_image", "key": key, "name": "out.nor", "snapshot": snap }));
        p.until("the image written", T, |e| {
            e["type"] == "saved" || e["type"] == "failed"
        })
    };
    assert_eq!(exported(&mut p, &alone, &alone_snap)["type"], "saved");
    assert_eq!(std::fs::read(&out).unwrap(), old, "the image the snapshot was taken on");
    // a duplicate has it too, before either was opened
    p.send(json!({ "type": "copy_phone", "key": alone, "name": "Copy" }));
    let (copy, _) = made(&mut p);
    let copy_dir = d.join("data").join("phones").join(copy.trim_start_matches("phone:"));
    let copy_snap = copy_dir
        .join("snapshots")
        .join(Path::new(&alone_snap).file_name().unwrap());
    let copy_snap = copy_snap.display().to_string().replace('\\', "/");
    assert_eq!(refusal(&mut p, &copy, &options, &copy_snap), None);
    assert_eq!(refusal(&mut p, &alone, &options, &alone_snap), None);
    // from then on too, and with the phone's own memory
    assert_eq!(refusal(&mut p, &alone, &options, &alone_snap), None);
    power_on(&mut p, &alone, &options, json!("kept"), "hle");
    close(&mut p);

    // the image goes with the last snapshot that names it
    assert_eq!(kept_images(&alone_dir), kept_as(&old));
    p.send(json!({ "type": "remove_snapshot", "key": alone, "file": alone_snap }));
    p.typed("snapshots", T);
    phones_when(&mut p, "the phone without its snapshot", |e| {
        card(e, &alone).is_some_and(|c| c["snapshots"] == 0)
    });
    assert!(
        !alone_dir.join("replays").join("images").exists(),
        "nothing of it stays"
    );

    // an image gone already (an update of an earlier version kept none): said in plain words, nothing of the phone
    // changed, and its memory and its other snapshot start
    std::fs::remove_dir_all(twice_dir.join("replays").join("images")).unwrap();
    let before = files_of(&twice_dir);
    let said = refusal(&mut p, &twice, &options, &twice_first).expect("refused");
    assert_eq!(said, json!([ngfxe_app_shell::startdie::SNAPSHOT_WITHOUT_IMAGE]));
    assert_eq!(files_of(&twice_dir), before);
    let end = exported(&mut p, &twice, &twice_first);
    let why = end["message"].as_str().unwrap_or_default();
    assert!(why.contains(ngfxe_app_shell::startdie::NO_START_DIE), "{end}");
    assert_eq!(refusal(&mut p, &twice, &options, &twice_second), None);
    power_on(&mut p, &twice, &options, json!("kept"), "hle");
    close(&mut p);

    // an image that goes while a phone runs from it: a snapshot saved after starts as one saved before
    let (runs, runs_dir) = phone(&mut p, "Runs");
    power_on(&mut p, &runs, &options, json!("kept"), "hle");
    assert!(asks(&mut p, &served, &first));
    assert_eq!(fetched(&mut p, &id, true)["kind"], "done");
    assert_eq!(std::fs::read(&die).unwrap(), old);
    assert_eq!(kept_images(&runs_dir), kept_as(&new));
    let runs_snap = saved_snapshot(&mut p, "After");
    close(&mut p);
    assert_eq!(refusal(&mut p, &runs, &options, &runs_snap), None);
    // one that saved none keeps nothing once it stops
    let (none, none_dir) = phone(&mut p, "None");
    power_on(&mut p, &none, &options, json!("kept"), "hle");
    // and an image deleted is kept as one updated is
    let (gone, gone_dir) = {
        p.send(json!({ "type": "remove", "key": image }));
        phones_when(&mut p, "the image gone", |e| row(e, &image).is_none());
        (die.exists(), kept_images(&none_dir))
    };
    assert_eq!((gone, gone_dir), (false, kept_as(&old)));
    close(&mut p);
    assert_eq!(kept_images(&none_dir), Vec::<String>::new());
    // it starts again once the library has the image again
    assert_eq!(fetched(&mut p, &id, true)["kind"], "done");
    phones_when(&mut p, "the image listed again", |e| row(e, &image).is_some());
    power_on(&mut p, &none, &options, json!("kept"), "hle");
    close(&mut p);
    p.core.stop();
}

/// The phone's own memory in the folder `folder` changed by one byte, the `n`th in its middle, as a session that writes
/// to its flash leaves it: the next session starts from another die.
fn written_to(folder: &Path, n: usize) {
    let memory = folder.join("media").join("upp.nor");
    let mut own = std::fs::read(&memory).unwrap();
    let at = own.len() / 2 + n;
    own[at] = 0;
    std::fs::write(&memory, &own).unwrap();
}

/// The running phone run until it fails, past the first capture of its ring: the capture's file, once the phone's
/// snapshots are listed with it, and that list.
fn failed(p: &mut Page) -> (String, Vec<Value>) {
    p.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    let said = p.typed("rewind", T);
    let file = said["path"].as_str().unwrap().to_owned();
    let l = p.typed("snapshots", T);
    let list = l["list"].as_array().unwrap().clone();
    assert!(list.iter().any(|s| s["file"] == file), "{file} in {l}");
    (file, list)
}

/// A phone that fails again and again keeps the newest two captures from before its failures, each named for when it
/// failed. The older one goes once the new one is there, and the flash image kept for it alone goes with it; one that a
/// snapshot the person saved in the same session was taken on too stays, and that snapshot starts. A capture an earlier
/// version left, named for its step, stays whatever comes. No firmware: the phone is the synthetic one that fails.
#[test]
fn a_phone_that_fails_again_keeps_its_newest_two_captures() {
    use ngfxe_tests::premade;
    let test = "a_phone_that_fails_again_keeps_its_newest_two_captures";
    let scratch = TempDir::new("desktop-core-captures").expect("a scratch directory");
    let d = scratch.path();
    let (old, new) = (premade::failing_die(1), premade::failing_die(2));
    let kept_as = vec![format!("{:016x}.nor.gz", ngfxe_app_shell::startdie::die_hash(&old))];
    let (served, first, second) = (d.join("served"), d.join("first"), d.join("second"));
    let (id, newer) = (listed_as(&first, &old), listed_as(&second, &new));
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    if !asks(&mut p, &served, &first) {
        p.core.stop();
        return skip(test, "NGFXE_IMAGE_SERVER is set: the server cannot be named here");
    }
    let image = fetched(&mut p, &id, false)["key"].as_str().unwrap().to_owned();
    p.send(json!({ "type": "refresh" }));
    p.until("the image listed", T, |e| {
        e["type"] == "library" && row(e, &image).is_some()
    });
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);

    // the first session of each, from the library's image itself: it fails, and in one a snapshot is saved too
    let mut phones = Vec::new();
    for (name, saves) in [("Saves", true), ("Saves none", false)] {
        p.send(json!({ "type": "make_phone", "image": image, "name": name, "options": options, "dsp": "hle" }));
        let (key, _) = made(&mut p);
        let folder = d.join("data").join("phones").join(key.trim_start_matches("phone:"));
        power_on(&mut p, &key, &options, json!("kept"), "hle");
        let (capture, list) = failed(&mut p);
        let row = list.iter().find(|s| s["file"] == capture.as_str()).unwrap();
        assert!(row["rewind"] == true && row["taken"].as_i64().unwrap() > 0, "{row}");
        let saved = saves.then(|| saved_snapshot(&mut p, "Mine"));
        close(&mut p);
        phones.push((key, folder, capture, saved));
    }
    // the library's image updated: each phone keeps the one its first session started from
    assert!(asks(&mut p, &served, &second));
    assert_eq!(fetched(&mut p, &newer, true)["kind"], "done");

    let there = |f: &str| Path::new(f).is_file();
    for (key, folder, capture, saved) in &phones {
        assert_eq!(kept_images(folder), kept_as);
        // a second session, from a memory of its own, and a second failure: both captures are there, and what an
        // earlier version left
        written_to(folder, 1);
        power_on(&mut p, key, &options, json!("kept"), "hle");
        let (again, list) = failed(&mut p);
        close(&mut p);
        assert!(there(capture) && there(&again) && again != *capture, "{list:?}");
        assert_eq!(kept_images(folder), kept_as);
        let earlier = folder.join("snapshots").join("rewind-100000000.snap");
        std::fs::copy(&again, &earlier).unwrap();

        // a third: the first one goes, and the image with it where nothing else was taken on it
        power_on(&mut p, key, &options, json!("kept"), "hle");
        let (third, list) = failed(&mut p);
        close(&mut p);
        assert!(!there(capture) && there(&again) && there(&third) && earlier.is_file());
        assert_eq!(list.len(), 3 + usize::from(saved.is_some()), "{list:?}");
        assert!(!list.iter().any(|s| s["file"] == capture.as_str()), "{list:?}");
        if let Some(saved) = saved {
            assert_eq!(kept_images(folder), kept_as);
            assert_eq!(refusal(&mut p, key, &options, saved), None);
        } else {
            assert_eq!(kept_images(folder), Vec::<String>::new());
        }
        // those kept start
        for f in [&again, &third] {
            assert_eq!(refusal(&mut p, key, &options, f), None);
        }
        assert_eq!(kept_images(folder).is_empty(), saved.is_none());
    }
    p.core.stop();
}

/// A duplicate's snapshots start and export as the original's do, whichever session each was taken in: the first, which
/// started from the library's image, or a later one, whose start only the phone's replays keep. It takes the starts its
/// snapshots need and no other, and no log; so it holds them once the original is deleted, and is duplicated in its
/// turn. No firmware: the phone is the synthetic one.
#[test]
fn a_duplicates_snapshots_start_whichever_session_they_were_taken_in() {
    let scratch = TempDir::new("desktop-core-duplicate").expect("a scratch directory");
    let d = scratch.path();
    let image = d.join("mine.nor");
    std::fs::write(&image, ngfxe_tests::premade::running_die(1)).unwrap();
    let script = Arc::new(Script::default());
    let mut p = start_with(d, Some(&image), Some(Arc::clone(&script)));
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    p.send(json!({ "type": "make_phone", "image": lib["images"][0]["key"], "name": "Original", "options": options, "dsp": "hle" }));
    let (original, _) = made(&mut p);
    let phones = d.join("data").join("phones");
    let folder = |key: &str| phones.join(key.trim_start_matches("phone:"));
    // the first session, a later one, and one with no snapshot, each from a die of its own
    let mut taken = Vec::new();
    for (n, name) in [Some("First"), Some("Second"), None].into_iter().enumerate() {
        if n > 0 {
            written_to(&folder(&original), n);
        }
        power_on(&mut p, &original, &options, json!("kept"), "hle");
        if let Some(name) = name {
            taken.push(saved_snapshot(&mut p, name));
        }
        close(&mut p);
    }
    let out = d.join("out.nor");
    let exported = |p: &mut Page, key: &str, snap: &str| {
        script.answer(vec![out.clone()]);
        p.send(json!({ "type": "export_image", "key": key, "name": "out.nor", "snapshot": snap }));
        let e = p.until("the image written", T, |e| {
            e["type"] == "saved" || e["type"] == "failed"
        });
        assert_eq!(e["type"], "saved", "{e}");
        std::fs::read(&out).unwrap()
    };
    let wanted: Vec<Vec<u8>> = taken.iter().map(|s| exported(&mut p, &original, s)).collect();
    assert!(wanted[0] != wanted[1], "each session from a die of its own");

    // a duplicate, and one of it once the original is gone
    let mut from = original;
    for name in ["Copy", "Copy of it"] {
        p.send(json!({ "type": "copy_phone", "key": from, "name": name }));
        let (copy, _) = made(&mut p);
        let dir = folder(&copy);
        let replays: Vec<String> = files_of(&dir)
            .into_iter()
            .map(|(f, _)| f)
            .filter(|f| f.starts_with("replays/"))
            .collect();
        assert_eq!(
            replays,
            [
                "replays/2/start.hash",
                "replays/2/start.nor.gz",
                "replays/2/start.sim.gz"
            ],
            "the start of the second session alone"
        );
        p.send(json!({ "type": "remove", "key": from }));
        phones_when(&mut p, "the one it was made from gone", |e| card(e, &from).is_none());
        for (snap, die) in taken.iter().zip(&wanted) {
            let own = dir.join("snapshots").join(Path::new(snap).file_name().unwrap());
            let own = own.display().to_string().replace('\\', "/");
            assert!(exported(&mut p, &copy, &own) == *die, "{name}: {own}: another die");
        }
        from = copy;
    }
    // started, too, each onto its own die, and the memory after them
    let dir = folder(&from);
    for snap in &taken {
        let own = dir.join("snapshots").join(Path::new(snap).file_name().unwrap());
        let own = own.display().to_string().replace('\\', "/");
        assert_eq!(refusal(&mut p, &from, &options, &own), None, "{own}");
    }
    power_on(&mut p, &from, &options, json!("kept"), "hle");
    close(&mut p);
    p.core.stop();
}

/// A snapshot another version of ngfxe took, whose machine is not the one here: the start says so, by the state the apps
/// offer a phone from, and changes nothing of the phone. The phone made from it has the memory in the snapshot, not the
/// first one's of today, keeps it and starts; it has no snapshots of its own. Loaded into the running phone, the snapshot
/// is refused in plain words, with the same offer where it is one of that phone's, and the phone runs on. No firmware:
/// the phone is the synthetic one.
#[test]
fn another_versions_snapshot_gives_a_new_phone_its_memory() {
    let scratch = TempDir::new("desktop-core-old-snapshot").expect("a scratch directory");
    let d = scratch.path();
    let image = d.join("mine.nor");
    std::fs::write(&image, ngfxe_tests::premade::running_die(1)).unwrap();
    let mut p = start_with(d, Some(&image), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    p.send(json!({ "type": "make_phone", "image": lib["images"][0]["key"], "name": "Original", "options": options, "dsp": "hle" }));
    let (key, _) = made(&mut p);
    let folder = |key: &str| d.join("data").join("phones").join(key.trim_start_matches("phone:"));
    let nor = |key: &str| std::fs::read(folder(key).join("media").join("upp.nor")).unwrap();
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    let snap = saved_snapshot(&mut p, "That day");
    close(&mut p);
    let that_day = nor(&key);
    // the phone's memory goes on from there, last under another machine behaviour
    written_to(&folder(&key), 1);
    std::fs::write(folder(&key).join("machine.txt"), "machine_behaviour = 1\n").unwrap();
    let today = files_of(&folder(&key).join("media"));
    assert!(nor(&key) != that_day, "another memory by now");
    // the snapshot as another version's: its board described otherwise (the header's first identity)
    let file = folder(&key)
        .join("snapshots")
        .join(Path::new(&snap).file_name().unwrap());
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[8] ^= 1;
    std::fs::write(&file, bytes).unwrap();

    p.send(json!({ "type": "open", "key": key, "options": options, "from": { "snapshot": snap }, "dsp": "hle" }));
    let e = p.until("the state of a start that is not one", T, |e| {
        e["type"] == "state" && e["state"].is_object()
    });
    let old = &e["state"]["old_snapshot"];
    assert_eq!(
        (&old["key"], &old["file"], &old["later"]),
        (&json!(key), &json!(snap), &json!(false)),
        "{e}"
    );
    assert_eq!(
        (&old["without_card"], &old["with_sim"]),
        (&json!(false), &json!(true)),
        "{e}"
    );
    let lines = old["lines"].as_array().unwrap();
    assert!(
        lines.last().unwrap().as_str().unwrap().contains("a different machine"),
        "{e}"
    );
    assert_eq!(files_of(&folder(&key).join("media")), today, "the phone as it was");

    p.send(json!({ "type": "copy_phone", "key": key, "name": "", "snapshot": "phones/none.snap" }));
    let e = p.until("no such snapshot", T, |e| e["type"] == "failed" || e["type"] == "made");
    assert_eq!(e["type"], "failed", "{e}");

    p.send(json!({ "type": "copy_phone", "key": key, "name": "", "snapshot": old["file"] }));
    let (copy, lib) = made(&mut p);
    let c = card(&lib, &copy).unwrap();
    assert_eq!(
        (&c["name"], &c["snapshots"]),
        (&json!("Copy of Original"), &json!(0)),
        "{c}"
    );
    assert!(nor(&copy) == that_day, "the memory in the snapshot");
    let sim = |key: &str| std::fs::read(folder(key).join("media").join("upp.sim")).unwrap();
    assert!(sim(&copy) == sim(&key), "the first one's SIM card as it is now");
    let asked: Vec<&Value> = lib["kept_behaviours"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| &k[0])
        .collect();
    assert_eq!(asked, [&json!(key)], "asked about at its start: the first phone alone");
    power_on(&mut p, &copy, &options, json!("kept"), "hle");
    close(&mut p);
    assert_eq!(
        files_of(&folder(&key).join("media")),
        today,
        "the first phone still as it was"
    );
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    // the newest of the phone's, that one by its file, and a copy of it from elsewhere
    let elsewhere = d.join("elsewhere.snap");
    std::fs::copy(&file, &elsewhere).unwrap();
    for (path, offered) in [(json!(null), true), (json!(snap), true), (json!(elsewhere), false)] {
        p.send(json!({ "type": "phone", "cmd": "load_snapshot", "path": path }));
        let e = p.until("the load refused", T, |e| e["type"] == "notice" && e["error"] == true);
        assert_eq!(
            e["text"],
            "This snapshot can't be loaded: it was made with an older version of ngfxe"
        );
        let old = &e["old_snapshot"];
        assert_eq!(old.is_object(), offered, "{e}");
        if offered {
            assert_eq!((&old["key"], &old["file"]), (&json!(key), &json!(snap)), "{e}");
        }
    }
    // a phone made from it while this one runs, which runs on
    p.send(json!({ "type": "copy_phone", "key": key, "name": "Beside", "snapshot": snap }));
    let (beside, _) = made(&mut p);
    assert!(
        nor(&beside) == that_day,
        "the memory in the snapshot, the phone running"
    );
    let _ = saved_snapshot(&mut p, "Still running");
    close(&mut p);
    power_on(&mut p, &beside, &options, json!("kept"), "hle");
    close(&mut p);
    p.core.stop();
}

/// A phone's snapshot taken with HLE, and the phone set to LLE since: the start from it names the DSP that took it and
/// offers a phone made from its memory, and so does the load into the running phone. Set back to HLE, the phone goes on
/// from it. No firmware: the phone is the synthetic one.
#[test]
fn a_snapshot_of_the_other_dsp_names_it_and_gives_a_new_phone_its_memory() {
    let scratch = TempDir::new("desktop-core-other-dsp").expect("a scratch directory");
    let d = scratch.path();
    let image = d.join("mine.nor");
    std::fs::write(&image, ngfxe_tests::premade::running_die(1)).unwrap();
    let mut p = start_with(d, Some(&image), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    p.send(json!({ "type": "make_phone", "image": lib["images"][0]["key"], "name": "Original", "options": options, "dsp": "hle" }));
    let (key, _) = made(&mut p);
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    let snap = saved_snapshot(&mut p, "With HLE");
    close(&mut p);

    let nor = |key: &str| {
        let folder = d.join("data").join("phones").join(key.trim_start_matches("phone:"));
        std::fs::read(folder.join("media").join("upp.nor")).unwrap()
    };
    let that_day = nor(&key);
    // a phone kept by a version that had no file for the SIM card
    let sim = |key: &str| {
        let folder = d.join("data").join("phones").join(key.trim_start_matches("phone:"));
        folder.join("media").join("upp.sim")
    };
    std::fs::remove_file(sim(&key)).unwrap();
    p.send(json!({ "type": "open", "key": key, "options": options, "from": { "snapshot": snap }, "dsp": "lle" }));
    let e = p.until("the state of a start that is not one", T, |e| {
        e["type"] == "state" && e["state"].is_object()
    });
    let old = &e["state"]["old_snapshot"];
    assert_eq!((&old["file"], &old["lle"]), (&json!(snap), &json!(false)), "{e}");
    assert_eq!(old["with_sim"], false, "no SIM card comes along: {e}");
    let why = old["lines"].as_array().unwrap().last().unwrap().as_str().unwrap();
    assert!(
        why.contains("was taken with --dsp hle; this session runs --dsp lle"),
        "{e}"
    );
    p.send(json!({ "type": "copy_phone", "key": key, "name": "", "snapshot": old["file"] }));
    let (copy, _) = made(&mut p);
    assert!(nor(&copy) == that_day, "the memory in the snapshot");
    assert!(!sim(&copy).exists(), "a new SIM card at its first start");

    power_on(&mut p, &key, &options, json!("kept"), "lle");
    p.send(json!({ "type": "phone", "cmd": "load_snapshot", "path": snap }));
    let n = p.until("the snapshot not loaded", T, |e| {
        e["type"] == "notice" && e["error"] == true
    });
    assert_eq!(
        (&n["text"], &n["old_snapshot"]["lle"]),
        (
            &json!("This snapshot can't be loaded: it was made with the HLE DSP, and this phone has the LLE DSP now"),
            &json!(false)
        ),
        "{n}"
    );
    close(&mut p);
    power_on(&mut p, &key, &options, json!({ "snapshot": snap }), "hle");
    close(&mut p);
    p.core.stop();
}

/// A snapshot of another phone, or of an earlier run of this one, loaded into the running phone: refused in words that
/// name the phones, with no command line's options, and the phone runs on. A phone whose firmware's identity changes with
/// its memory (the header names no end of the software) is told its own from another's by the flash its runs started on.
/// No firmware: the image is the synthetic phone's.
#[test]
fn a_snapshot_of_another_phone_or_run_says_whose_it_is() {
    let scratch = TempDir::new("desktop-core-whose-snapshot").expect("a scratch directory");
    let d = scratch.path();
    let image = d.join("mine.nor");
    std::fs::write(&image, ngfxe_tests::premade::running_die(1)).unwrap();
    let mut p = start_with(d, Some(&image), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    let phone = |p: &mut Page, name: &str| {
        p.send(json!({ "type": "make_phone", "image": lib["images"][0]["key"], "name": name, "options": options, "dsp": "hle" }));
        made(p).0
    };
    let (one, two) = (phone(&mut p, "One"), phone(&mut p, "Two"));
    let says = |p: &mut Page, snap: &Path| {
        p.send(json!({ "type": "phone", "cmd": "load_snapshot", "path": snap }));
        let e = p.until("the load refused", T, |e| e["type"] == "notice" && e["error"] == true);
        assert!(e["old_snapshot"].is_null(), "{e}");
        e["text"].as_str().unwrap().to_owned()
    };
    power_on(&mut p, &one, &options, json!("kept"), "hle");
    let first = saved_snapshot(&mut p, "First run");
    close(&mut p);
    let folder = d.join("data").join("phones").join(one.trim_start_matches("phone:"));
    written_to(&folder, 1);
    power_on(&mut p, &one, &options, json!("kept"), "hle");
    let second = saved_snapshot(&mut p, "Second run");
    assert_eq!(
        says(&mut p, Path::new(&first)),
        "Snapshot not loaded: it is from an earlier run of One. Restore it from Snapshots"
    );
    // a copy of it from elsewhere is not among the phone's snapshots
    let elsewhere = d.join("elsewhere.snap");
    std::fs::copy(&first, &elsewhere).unwrap();
    assert_eq!(
        says(&mut p, &elsewhere),
        "Snapshot not loaded: it is from an earlier run of One"
    );
    // the first run's firmware as another identity (the header's second), as the memory was another then
    let mut bytes = std::fs::read(&first).unwrap();
    bytes[16] ^= 1;
    std::fs::write(&first, &bytes).unwrap();
    assert_eq!(
        says(&mut p, Path::new(&first)),
        "Snapshot not loaded: it is from an earlier run of One. Restore it from Snapshots"
    );
    // and another version's (its board described otherwise: the first): said so, with a phone of its memory on offer
    bytes[8] ^= 1;
    std::fs::write(&first, &bytes).unwrap();
    p.send(json!({ "type": "phone", "cmd": "load_snapshot", "path": first }));
    let e = p.until("the load refused", T, |e| e["type"] == "notice" && e["error"] == true);
    assert_eq!(
        e["text"],
        "This snapshot can't be loaded: it was made with an older version of ngfxe"
    );
    assert_eq!(e["old_snapshot"]["file"], json!(first), "{e}");
    close(&mut p);
    power_on(&mut p, &two, &options, json!("kept"), "hle");
    assert_eq!(
        says(&mut p, Path::new(&second)),
        "Snapshot not loaded: it belongs to One, not to Two"
    );
    // and only that, where another version took it and its firmware reads as another
    let mut bytes = std::fs::read(&second).unwrap();
    bytes[8] ^= 1;
    bytes[16] ^= 1;
    std::fs::write(&elsewhere, bytes).unwrap();
    assert_eq!(
        says(&mut p, &elsewhere),
        "Snapshot not loaded: it belongs to One, not to Two"
    );
    // of a phone that isn't here: its firmware and its flash are others (the header's second and fourth identities)
    let mut bytes = std::fs::read(&second).unwrap();
    bytes[16] ^= 1;
    bytes[32] ^= 1;
    std::fs::write(&elsewhere, bytes).unwrap();
    assert_eq!(
        says(&mut p, &elsewhere),
        "Snapshot not loaded: it belongs to another phone, not to Two"
    );
    let _ = saved_snapshot(&mut p, "Still running");
    close(&mut p);
    p.core.stop();
}

/// A snapshot of an earlier run loaded into the running phone: the refusal names it for a start of the phone from there,
/// where the phone with its settings as they are now goes on from it. Where that start would be refused, for the other DSP
/// or other settings, one changed while the phone runs among them, the refusal says so instead, with a phone of the
/// snapshot's memory on offer. The phone runs on each time. No firmware: the image is the synthetic phone's.
#[test]
fn a_snapshot_of_an_earlier_run_is_offered_as_a_start_unless_that_would_be_refused() {
    let scratch = TempDir::new("desktop-core-earlier-run").expect("a scratch directory");
    let d = scratch.path();
    let image = d.join("mine.nor");
    std::fs::write(&image, ngfxe_tests::premade::running_die(1)).unwrap();
    let mut p = start_with(d, Some(&image), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    p.send(json!({ "type": "make_phone", "image": lib["images"][0]["key"], "name": "One", "options": options, "dsp": "hle" }));
    let (key, _) = made(&mut p);
    let folder = d.join("data").join("phones").join(key.trim_start_matches("phone:"));
    let refused = |p: &mut Page, snap: &str| {
        p.send(json!({ "type": "phone", "cmd": "load_snapshot", "path": snap }));
        p.until("the load refused", T, |e| e["type"] == "notice" && e["error"] == true)
    };
    // three runs, each from a flash of its own, the second without the network
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    let first = saved_snapshot(&mut p, "First run");
    close(&mut p);
    written_to(&folder, 1);
    let mut alone = options.clone();
    alone["network"] = json!(!options["network"].as_bool().unwrap());
    power_on(&mut p, &key, &alone, json!("kept"), "hle");
    let second = saved_snapshot(&mut p, "Second run");
    close(&mut p);
    written_to(&folder, 2);
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    let offered = |p: &mut Page| {
        let n = refused(p, &first);
        let run = &n["earlier_run"];
        assert_eq!(
            (&run["key"], &run["file"], &run["name"], &run["rewind"]),
            (&json!(key), &json!(first), &json!("First run"), &json!(false)),
            "{n}"
        );
        assert!(run["taken"].as_i64().is_some_and(|t| t > 1_700_000_000), "{n}");
        assert!(n["old_snapshot"].is_null(), "{n}");
    };
    let settings = |n: &Value, names: &[&str]| {
        assert_eq!(
            n["text"],
            "Snapshot not loaded: One had other settings when it was taken"
        );
        assert_eq!(n["old_snapshot"]["settings"], json!(names), "{n}");
        assert!(n["earlier_run"].is_null(), "{n}");
    };
    offered(&mut p);
    settings(&refused(&mut p, &second), &["network"]);
    // a picture put before the running phone's camera: the next start has it, the first run had not
    let mut picture = options.clone();
    picture["camera"] = json!("file");
    picture["camera_file"] = json!(d.join("cat.png"));
    p.send(json!({ "type": "remember", "key": key, "options": picture }));
    settings(&refused(&mut p, &first), &["camera"]);
    p.send(json!({ "type": "remember", "key": key, "options": options }));
    offered(&mut p);
    let _ = saved_snapshot(&mut p, "Still running");
    close(&mut p);
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    let n = refused(&mut p, &first);
    assert_eq!(n["old_snapshot"]["lle"], false, "{n}");
    assert!(n["earlier_run"].is_null(), "{n}");
    close(&mut p);
    // what was offered goes on
    power_on(&mut p, &key, &options, json!({ "snapshot": first }), "hle");
    close(&mut p);
    p.core.stop();
}

/// A phone made from a person's own firmware file, which a session lays on its board's memory: a snapshot of its first
/// session starts and exports after later ones too. It names the die as it was laid, which the file's own bytes are
/// not. No firmware: the file is the synthetic phone's.
#[test]
fn a_first_sessions_snapshot_of_a_firmware_file_starts_after_later_sessions() {
    let scratch = TempDir::new("desktop-core-own-file").expect("a scratch directory");
    let d = scratch.path();
    let whole = ngfxe_tests::premade::running_die(1);
    let image = d.join("mine.bin");
    std::fs::write(&image, &whole[..0x4_0000]).unwrap();
    let script = Arc::new(Script::default());
    let mut p = start_with(d, Some(&image), Some(Arc::clone(&script)));
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    p.send(json!({ "type": "make_phone", "image": lib["images"][0]["key"], "name": "Mine", "options": options, "dsp": "hle" }));
    let (mine, _) = made(&mut p);
    let folder = d.join("data").join("phones").join(mine.trim_start_matches("phone:"));
    power_on(&mut p, &mine, &options, json!("kept"), "hle");
    let first = saved_snapshot(&mut p, "First");
    close(&mut p);
    let out = d.join("out.nor");
    let exported = |p: &mut Page, snap: &str| {
        script.answer(vec![out.clone()]);
        p.send(json!({ "type": "export_image", "key": mine, "name": "out.nor", "snapshot": snap }));
        let e = p.until("the image written", T, |e| {
            e["type"] == "saved" || e["type"] == "failed"
        });
        assert_eq!(e["type"], "saved", "{e}");
        std::fs::read(&out).unwrap()
    };
    // the die as it was laid: the file, and the rest of its memory erased
    let laid = {
        let mut die = whole[..0x4_0000].to_vec();
        die.resize(whole.len(), 0xFF);
        die
    };
    assert_eq!(refusal(&mut p, &mine, &options, &first), None, "before a later session");
    written_to(&folder, 1);
    power_on(&mut p, &mine, &options, json!("kept"), "hle");
    let second = saved_snapshot(&mut p, "Second");
    close(&mut p);
    assert_eq!(refusal(&mut p, &mine, &options, &first), None, "after a later session");
    assert_eq!(refusal(&mut p, &mine, &options, &second), None);
    assert!(exported(&mut p, &first) == laid, "the die it was taken on");
    p.core.stop();
}

/// A phone made from a firmware image, named, started and snapshotted by name; a Live change (screen size) kept at
/// once and an On-restart one (battery) at the next start; snapshots listed newest first, one restored; renamed,
/// duplicated with its snapshots, the copy deleted.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn the_phones_their_snapshots_and_configuration_over_the_protocol() {
    let name = "the_phones_their_snapshots_and_configuration_over_the_protocol";
    let Some(die) = ngfxe_tests::die_or_skip(name, "rh20-0408") else {
        return;
    };
    let scratch = TempDir::new("desktop-core-w2").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, Some(&die), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let ready = p.typed("ready", T);
    assert!(
        ready["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("build_images")),
        "{ready}"
    );
    let lib = identified(&mut p);
    let image = lib["images"][0].clone();
    assert_eq!(
        (image["product"].clone(), image["why"].clone()),
        (json!("RH-20"), Value::Null),
        "{image}"
    );
    let image_key = image["key"].as_str().unwrap().to_owned();
    // the firmware table is the factory's
    p.send(json!({ "type": "firmware" }));
    let table = p.typed("firmware", T);
    let model = table["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["product"] == "RH-20")
        .expect("RH-20 in the table")
        .clone();
    assert!(
        model["builds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["build"] == "rh20-0408"),
        "{model}"
    );
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    p.send(json!({ "type": "make_phone", "image": image_key, "name": "Desk phone", "options": options, "dsp": "hle" }));
    let (key, lib) = made(&mut p);
    let c = card(&lib, &key).unwrap();
    assert_eq!(
        (
            c["name"].clone(),
            c["memory"].clone(),
            c["image"].clone(),
            c["lle"].clone()
        ),
        (json!("Desk phone"), json!(false), json!(image_key), json!(false)),
        "{c}"
    );
    let folder = d.join("data").join("phones").join(key.trim_start_matches("phone:"));
    assert!(
        std::fs::read_to_string(folder.join("phone.toml"))
            .unwrap()
            .contains("Desk phone"),
        "its record"
    );
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    run_to(&mut p, 60_000_000);
    p.send(json!({ "type": "phone", "cmd": "save_snapshot", "name": "At sixty million" }));
    let listed = p.until("the snapshot listed by its name", T, |e| {
        e["type"] == "snapshots"
            && e["list"]
                .as_array()
                .is_some_and(|l| l.iter().any(|s| s["name"] == "At sixty million"))
    });
    let snap = listed["list"][0]["file"].as_str().unwrap().to_owned();
    let mut live = options.clone();
    live["scale"] = json!(2);
    p.send(json!({ "type": "remember", "key": key, "options": live }));
    close(&mut p);
    assert!(
        std::fs::read_to_string(folder.join("options.toml"))
            .unwrap()
            .contains("scale = 2"),
        "the Live change kept"
    );
    let mut restart = live.clone();
    restart["battery"] = json!("cell");
    restart["battery_percent"] = json!(35);
    p.send(json!({ "type": "remember", "key": key, "options": restart }));
    power_on(&mut p, &key, &restart, json!("kept"), "hle");
    let st = p.until("the battery a cell", T, |e| {
        e["type"] == "status" && e["battery_cell"] == true
    });
    assert_eq!(st["battery_permille"], json!(350), "{st}");
    close(&mut p);
    // a snapshot restores onto the die its session started from (`startdie`) under the options it was taken with
    p.send(json!({ "type": "snapshots", "key": key }));
    let s = p.typed("snapshots", T);
    assert_eq!(s["list"][0]["name"], json!("At sixty million"), "{s}");
    p.send(json!({ "type": "remember", "key": key, "options": live }));
    power_on(&mut p, &key, &live, json!({ "snapshot": snap }), "hle");
    run_to(&mut p, 61_000_000);
    close(&mut p);
    let lib = phones_when(&mut p, "the phone with its memory", |e| {
        card(e, &key).is_some_and(|c| c["memory"] == true)
    });
    assert_eq!(card(&lib, &key).unwrap()["snapshots"], json!(1));
    p.send(json!({ "type": "edit_phone", "key": key, "name": "Desk phone 2", "dsp": null }));
    phones_when(&mut p, "the phone renamed", |e| {
        card(e, &key).is_some_and(|c| c["name"] == "Desk phone 2")
    });
    p.send(json!({ "type": "copy_phone", "key": key, "name": "Copy of the desk phone" }));
    let (copy, lib) = made(&mut p);
    let c = card(&lib, &copy).unwrap();
    assert_eq!(
        (c["name"].clone(), c["snapshots"].clone()),
        (json!("Copy of the desk phone"), json!(1)),
        "{c}"
    );
    // a translators' store of the copy's (of any build) goes with it; the phone's own stays
    let store_of = |k: &str| {
        d.join("data")
            .join(ngfxe_app_shell::xlat_store::DIR)
            .join(format!("{}+0123456789abcdef+1.store", k.trim_start_matches("phone:")))
    };
    for k in [&copy, &key] {
        ngfxe_app_shell::native::folders::write_atomic(&store_of(k), &[0u8; 16]).expect("a store");
    }
    p.send(json!({ "type": "remove", "key": copy }));
    phones_when(&mut p, "the copy gone", |e| {
        card(e, &copy).is_none() && card(e, &key).is_some()
    });
    assert!(!store_of(&copy).exists(), "the copy's store goes with it");
    assert!(store_of(&key).exists(), "the phone's own store stays");
    p.core.stop();
}

/// The Nokia 1100 in the desktop's core: made from its image, started, a call rung and hung up, its captured sound sent
/// to the page and saved as a copy where the save dialog says, all three the same bytes; then stopped, and started again
/// from the memory it kept, on the network again. A record that names the stand-in, which its program does not admit,
/// changes neither what it offers nor that it runs.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn a_call_s_sound_on_the_1100_is_captured_and_saved_and_the_phone_is_kept() {
    let name = "a_call_s_sound_on_the_1100_is_captured_and_saved_and_the_phone_is_kept";
    let Some(die) = ngfxe_tests::die_or_skip(name, "rh18-v0811") else {
        return;
    };
    let scratch = TempDir::new("desktop-core-1100").expect("a scratch directory");
    let d = scratch.path();
    let script = Arc::new(Script::default());
    let mut p = start_with(d, Some(&die), Some(Arc::clone(&script)));
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let image = first_key(&lib);
    let listed = row(&lib, &image).expect("the image's card");
    assert_eq!(
        (&listed["product"], &listed["why"]),
        (&json!("RH-18"), &Value::Null),
        "{listed}"
    );
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    options["keep_sounds"] = json!(true);
    p.send(json!({ "type": "make_phone", "image": image, "name": "The 1100", "options": options, "dsp": "lle" }));
    let (key, _) = made(&mut p);
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    p.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    let long = Duration::from_secs(1_200);
    // the machine's time from a status on, as a person waits
    let after = |p: &mut Page, from: &Value, ms: u64| {
        let end = from["guest_ms"].as_u64().unwrap() + ms;
        p.until("the machine's time", long, |e| {
            e["type"] == "status" && e["guest_ms"].as_u64().is_some_and(|t| t >= end)
        })
    };
    let on = p.until("on the network", long, |e| {
        e["type"] == "status" && e["net"] == "registered"
    });
    after(&mut p, &on, 6_000);
    p.send(json!({ "type": "phone", "cmd": "call", "from": "+15551234" }));
    let rings = p.until("the phone ringing", long, |e| {
        e["type"] == "status" && e["call"] == "ringing"
    });
    assert_eq!(rings["call_peer"], json!("+15551234"), "{rings}");
    after(&mut p, &rings, 4_000);
    p.send(json!({ "type": "phone", "cmd": "hangup" }));
    let sound = p.until("the call's sound, whole", long, |e| {
        e["type"] == "download" && e["name"].as_str().is_some_and(|n| n.starts_with("sound-lle-"))
    });
    let sound = sound["name"].as_str().unwrap().to_owned();
    let wav = std::mem::take(&mut p.blob);
    let pcm: Vec<i16> = wav[44..]
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    let loud = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    let seconds = pcm.len() as f64 / f64::from(ngfxe_app_driver::driver::takes::RATE);
    say(&format!("{name}: {sound}: {seconds:.2} s, its loudest sample {loud}"));
    // a second of ringing at least (seen: 2.04 to 2.10 s, 4011), well above the floor that opens a sound
    assert!(seconds > 1.0 && loud > 1_000, "{sound}: {seconds:.2} s, {loud}");
    let folder = d.join("data").join("phones").join(key.trim_start_matches("phone:"));
    let kept = folder.join("sounds").join(&sound);
    let to = d.join("out").join(&sound);
    // the page hears of the sound while another thread still writes its file: a copy asked for before that is refused
    let t = Instant::now();
    while !kept.is_file() && t.elapsed() < T {
        std::thread::sleep(Duration::from_millis(20));
    }
    script.answer(vec![to.clone()]);
    p.send(json!({ "type": "save_sound", "name": sound }));
    let saved = p.until("the copy's answer", T, |e| {
        e["type"] == "saved" || e["type"] == "failed"
    });
    assert_eq!(
        saved,
        json!({ "type": "saved", "name": sound, "path": to.display().to_string() })
    );
    assert!(
        matches!(script.asked.lock().unwrap().last().map(|a| &a.pick), Some(Pick::Save(n)) if *n == sound),
        "the save dialog proposes the sound's own name"
    );
    assert!(
        wav == std::fs::read(&kept).unwrap() && wav == std::fs::read(&to).unwrap(),
        "the page's, the phone's and the copy: the same bytes"
    );
    p.until("no call", T, |e| e["type"] == "status" && e["call"] == "none");
    close(&mut p);
    let lib = phones_when(&mut p, "the phone with its memory", |e| {
        card(e, &key).is_some_and(|c| c["memory"] == true)
    });
    assert_eq!(card(&lib, &key).unwrap()["name"], json!("The 1100"));
    assert!(
        std::fs::read(folder.join("media").join("upp.nor")).unwrap() != std::fs::read(&die).unwrap(),
        "what it wrote is in its own memory"
    );
    // switched on again with that memory: on the network again
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    p.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    p.until("on the network again", long, |e| {
        e["type"] == "status" && e["net"] == "registered"
    });
    close(&mut p);
    // kept with the stand-in, which its program does not admit: it still offers the DSP's own code alone, and runs it
    p.send(json!({ "type": "edit_phone", "key": key, "name": null, "dsp": "hle" }));
    let lib = phones_when(&mut p, "the phone kept with the stand-in", |e| {
        card(e, &key).is_some_and(|c| c["lle"] == false)
    });
    let c = card(&lib, &key).unwrap();
    assert_eq!((&c["dsp"], &c["why"]), (&json!(["lle"]), &Value::Null), "{c}");
    power_on(&mut p, &key, &options, json!("kept"), "lle");
    p.typed("status", T);
    close(&mut p);
    p.core.stop();
}

/// A phone's replay folders by number, in order.
fn replay_folders(replays: &Path) -> Vec<u64> {
    let mut n: Vec<u64> = std::fs::read_dir(replays)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_string_lossy().parse().ok())
        .collect();
    n.sort_unstable();
    n
}

/// `ngfxe run --replay` of the replay folder `folder`'s log on the folder's start die (`start.nor`, its packed copy
/// where the folder keeps it so), the log naming its other files, to `steps`: its machine there is `want`, byte for byte
/// (`how` says what the folder held).
fn replays_to(folder: &Path, steps: u64, want: &[u8], how: &str) {
    let out = folder.with_file_name(format!("replayed-{}.snap", how.replace(' ', "-")));
    let (code, so, se) = ngfxe_tests::session::in_process(&[
        "run".to_owned(),
        "--replay".to_owned(),
        folder.join("session.ngrl").display().to_string(),
        "--steps".to_owned(),
        steps.to_string(),
        "--snapshot-out".to_owned(),
        out.display().to_string(),
        "--quiet".to_owned(),
        folder.join("start.nor").display().to_string(),
    ]);
    assert_eq!(
        code, 0,
        "{how}: ngfxe run --replay exited {code}:
{so}
{se}"
    );
    let got = std::fs::read(&out).expect("the replay's snapshot");
    assert!(
        got == want,
        "{how}: the replay's machine at step {steps} is not the session's:
  {}",
        ngfxe_tests::session::sections_differing(want, &got)
    );
    let _ = std::fs::remove_file(out);
}

/// A phone keeps the replays of its last three sessions, counting the one starting, and an older one while a snapshot
/// taken in it is kept, each session's start die packed beside the name its log gives (`start.nor.gz`, its hash in
/// `start.hash`). The snapshot taken in the second of six sessions still restores; that session's log replays byte for
/// byte to it from the packed copy and from the folder as 0.4 kept it (`start.nor` and `start.sim` themselves, no
/// hash); the snapshot deleted, its replay goes at the next start.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn a_phone_keeps_its_last_replays_and_those_its_snapshots_need() {
    let name = "a_phone_keeps_its_last_replays_and_those_its_snapshots_need";
    let Some(die) = ngfxe_tests::die_or_skip(name, "rh20-0408") else {
        return;
    };
    let scratch = TempDir::new("desktop-core-replays").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, Some(&die), None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let lib = identified(&mut p);
    let image_key = lib["images"][0]["key"].as_str().unwrap().to_owned();
    let mut options = lib["defaults"].clone();
    options["keep_state"] = json!(true);
    p.send(
        json!({ "type": "make_phone", "image": image_key, "name": "Replays kept", "options": options, "dsp": "hle" }),
    );
    let (key, _) = made(&mut p);
    let replays = d
        .join("data")
        .join("phones")
        .join(key.trim_start_matches("phone:"))
        .join("replays");
    // the first session from the image, the second from the kept die, with a snapshot
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    run_to(&mut p, 20_000_000);
    close(&mut p);
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    run_to(&mut p, 30_000_000);
    p.send(json!({ "type": "phone", "cmd": "save_snapshot", "name": "In the second" }));
    let listed = p.until("the snapshot listed", T, |e| {
        e["type"] == "snapshots"
            && e["list"]
                .as_array()
                .is_some_and(|l| l.iter().any(|s| s["name"] == "In the second"))
    });
    let snap = listed["list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "In the second")
        .unwrap()["file"]
        .as_str()
        .unwrap()
        .to_owned();
    close(&mut p);
    // four more: the newest three stay, and the second's for its snapshot
    for _ in 3..=6 {
        power_on(&mut p, &key, &options, json!("kept"), "hle");
        run_to(&mut p, 10_000_000);
        close(&mut p);
    }
    assert_eq!(replay_folders(&replays), [2, 4, 5, 6]);
    for n in [2u64, 4, 5, 6] {
        let f = replays.join(n.to_string());
        assert!(
            f.join("start.nor.gz").is_file() && f.join("start.hash").is_file() && !f.join("start.nor").exists(),
            "replay {n}: its start die packed, with its hash"
        );
    }
    // the second session's log replays to its snapshot, byte for byte, from the packed copy
    let shot = std::fs::read(&snap).expect("the snapshot");
    let at = ngfxe_emu_state::d4sn::field(&shot, 48, 56);
    assert!(at >= 30_000_000, "taken at step {at}");
    let two = replays.join("2");
    replays_to(&two, at, &shot, "packed");
    // and from the folder as 0.4 kept it: every copy as it is, no hash
    for e in std::fs::read_dir(&two).unwrap().flatten() {
        let file = e.path();
        let Some(plain) = file.to_str().and_then(|f| f.strip_suffix(".gz")) else {
            continue;
        };
        let bytes = ngfxe_host::gzip::unpack(&std::fs::read(&file).unwrap(), 1 << 26).expect("a packed copy");
        std::fs::write(plain, bytes).unwrap();
        std::fs::remove_file(&file).unwrap();
    }
    std::fs::remove_file(two.join("start.hash")).unwrap();
    replays_to(&two, at, &shot, "as 0.4 kept it");
    // the snapshot restores, four sessions on, onto the die it was taken on: the session runs on from it
    let said = p.notices.len();
    power_on(&mut p, &key, &options, json!({ "snapshot": snap }), "hle");
    run_to(&mut p, at + 2_000_000);
    close(&mut p);
    let missing = ngfxe_app_shell::startdie::NO_START_DIE;
    assert!(
        !p.notices[said..].iter().any(|n| n.contains(missing)),
        "{:?}",
        &p.notices[said..]
    );
    // the restored session keeps that die too, so the second's replay goes at the next start; the snapshot deleted,
    // nothing keeps an older one
    p.send(json!({ "type": "remove_snapshot", "key": key, "file": snap }));
    p.typed("snapshots", T);
    power_on(&mut p, &key, &options, json!("kept"), "hle");
    close(&mut p);
    assert_eq!(replay_folders(&replays), [6, 7, 8]);
    p.core.stop();
}

/// The first recipe's installer and product file from the data roots, and its build, or why not.
fn package() -> Result<(PathBuf, PathBuf, String), String> {
    use ngfxe_testkit::{Corpus, Root};
    library::held()?;
    let r = &library::recipes()[0];
    let open = |root: Root| match Corpus::open(root) {
        Ok(Some(c)) => Ok(c),
        Ok(None) => Err(format!("{root} is not set")),
        Err(e) => Err(e.to_string()),
    };
    let (f, c) = (open(Root::Firmwares)?, open(Root::Corpus)?);
    let pm = r.pm.as_deref().ok_or("the first recipe names no product file")?;
    if !f.has(&r.installer) || !c.has(pm) {
        return Err(format!("the roots lack {} or {pm}", r.installer));
    }
    Ok((f.path(&r.installer), c.path(pm), r.build.clone()))
}

/// A person's package identified by content: the installer (opened, never run) and the product file, and a third file
/// as neither.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn a_persons_package_is_identified() {
    let name = "a_persons_package_is_identified";
    let (installer, pm, build) = match package() {
        Ok(x) => x,
        Err(e) => return skip(name, &e),
    };
    let scratch = TempDir::new("desktop-core-identify").expect("a scratch directory");
    let d = scratch.path();
    let other = d.join("notes.txt");
    std::fs::write(&other, "not firmware").unwrap();
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let paths: Vec<String> = [&installer, &pm, &other]
        .iter()
        .map(|x| x.display().to_string())
        .collect();
    p.send(json!({ "type": "firmware_files", "paths": paths }));
    let e = p.typed("firmware_files", T);
    let f = &e["files"];
    assert_eq!(
        (f[0]["role"].clone(), f[1]["role"].clone(), f[2]["role"].clone()),
        (json!("installer"), json!("product_file"), Value::Null),
        "{e}"
    );
    assert!(f[0]["builds"].as_array().unwrap().contains(&json!(build)), "{e}");
    assert!(f[1]["builds"].as_array().unwrap().contains(&json!(build)), "{e}");
    assert!(f[0]["size"].as_u64().unwrap() > 1_000_000, "{e}");
    p.core.stop();
}

/// Lays the first recipe's package from its installer as loose flash files and as a folder: the scratch, the loose
/// files, the folder and the build, or why not.
fn loose_package(name: &str) -> Result<(TempDir, Vec<PathBuf>, PathBuf, String), String> {
    use ngfxe_testkit::{Corpus, Root};
    library::held()?;
    let r = &library::recipes()[0];
    let f = match Corpus::open(Root::Firmwares) {
        Ok(Some(c)) => c,
        Ok(None) => return Err(format!("{} is not set", Root::Firmwares)),
        Err(e) => return Err(e.to_string()),
    };
    if !f.has(&r.installer) {
        return Err(format!("the roots lack {}", r.installer));
    }
    let installer = std::fs::read(f.path(&r.installer)).map_err(|e| e.to_string())?;
    let d = TempDir::new(&format!("desktop-core-{name}"))?;
    let (loose, folder) = ngfxe_tests::loose::lay(r, &installer, &d.path().join("given"))?;
    Ok((d, loose, folder, r.build.clone()))
}

/// Loose flash files and an unpacked folder are identified by content (each file one of the package's, the folder one
/// set); dropped on the window, they go to the build, never to the list.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn a_persons_loose_files_and_folder_are_identified() {
    let name = "a_persons_loose_files_and_folder_are_identified";
    let (scratch, loose, folder, build) = match loose_package("loose") {
        Ok(x) => x,
        Err(e) => return skip(name, &e),
    };
    let d = scratch.path();
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    let paths: Vec<String> = loose.iter().chain([&folder]).map(|x| x.display().to_string()).collect();
    p.send(json!({ "type": "firmware_files", "paths": paths }));
    let e = p.typed("firmware_files", T);
    let f = e["files"].as_array().unwrap();
    assert_eq!(f.len(), 4, "{e}");
    for (x, kind) in f.iter().zip(["main_image", "content_pack", "language_pack"]) {
        assert_eq!(x["role"], "flash_file", "{e}");
        assert_eq!(x["members"][0]["kind"], kind, "{e}");
        assert!(x["builds"].as_array().unwrap().contains(&json!(build)), "{e}");
    }
    // the folder: one set, its three flash files and its manifests among its members
    let set = &f[3];
    assert_eq!(set["role"], "flash_file", "{e}");
    assert!(set["builds"].as_array().unwrap().contains(&json!(build)), "{e}");
    assert!(set["members"].as_array().unwrap().len() >= 3, "{e}");
    let drop: Vec<String> = [&loose[0], &folder].iter().map(|x| x.display().to_string()).collect();
    p.send(json!({ "type": "drop", "paths": drop }));
    let dropped = p.typed("firmware_files", T);
    assert_eq!(
        dropped["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["role"].clone())
            .collect::<Vec<_>>(),
        [json!("flash_file"), json!("flash_file")],
        "{dropped}"
    );
    say(&format!(
        "{name}: {build}'s loose files and its folder identified, a drop sent to the build"
    ));
    p.core.stop();
}

/// A firmware image built from a person's unpacked folder, passed whole by its path: the die laid without a product
/// file is the one the build pins (`reference`).
#[test]
#[ignore = "a factory build: the long tier's (cargo xtask validate --tier long)"]
fn a_firmware_image_is_built_from_a_persons_folder() {
    let name = "a_firmware_image_is_built_from_a_persons_folder";
    let (scratch, _, folder, build) = match loose_package("folder") {
        Ok(x) => x,
        Err(e) => return skip(name, &e),
    };
    let d = scratch.path();
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    identified(&mut p);
    p.send(json!({ "type": "build_image", "build": build, "paths": [folder.display().to_string()] }));
    let end = p.until("the build's end", Duration::from_secs(3600), |e| {
        e["type"] == "build" && e["progress"]["kind"] != "running"
    });
    assert_eq!(end["progress"]["kind"], "done", "{end}");
    assert_eq!(end["progress"]["reference"], true, "{end}");
    let one = ngfxe_catalogue::CATALOGUE
        .build(&build)
        .is_some_and(|(_, b)| b.laid_without_product_file());
    let id = if one {
        build.clone()
    } else {
        ngfxe_catalogue::ids::die_id(&build, ngfxe_desc::PmSource::Bare)
    };
    // the key is the die's path on this host, its folder named by the die id
    assert!(
        end["progress"]["key"]
            .as_str()
            .is_some_and(|k| k.replace('\\', "/").contains(&format!("/{id}/"))),
        "{end}"
    );
    say(&format!("{name}: {id} built from the folder, the die the build pins"));
    p.core.stop();
}

/// The build and variant the variant tests use: 06.34's Euro E, by its lowest product code.
const VARIANT: (&str, &str) = ("rh20-0634", "0510960");

/// The installer of the build `b`, from the firmware root.
fn installer_of(b: &str) -> Result<PathBuf, String> {
    use ngfxe_testkit::{Corpus, Root};
    library::held()?;
    let r = library::recipes()
        .into_iter()
        .find(|r| r.build == b)
        .ok_or_else(|| format!("{b}: no recipe"))?;
    let f = match Corpus::open(Root::Firmwares) {
        Ok(Some(c)) => c,
        Ok(None) => return Err(format!("{} is not set", Root::Firmwares)),
        Err(e) => return Err(e.to_string()),
    };
    if !f.has(&r.installer) {
        return Err(format!("the roots lack {}", r.installer));
    }
    Ok(f.path(&r.installer))
}

/// `firmware_variants` of an installer answers with its variant table: one reference variant, whose die is the build's;
/// Euro E by its lowest product code, its die `<build>-<code>`, its languages spelled out; each entry's kind one of the
/// three groups.
#[test]
#[ignore = "a firmware test: the default tier's (cargo xtask validate --tier default)"]
fn a_packages_variants_are_listed() {
    let name = "a_packages_variants_are_listed";
    let (b, code) = VARIANT;
    let installer = match installer_of(b) {
        Ok(x) => x,
        Err(e) => return skip(name, &e),
    };
    let scratch = TempDir::new("desktop-core-variants").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    p.send(json!({ "type": "firmware_variants", "build": b, "paths": [installer.display().to_string()] }));
    let e = p.typed("firmware_variants", T);
    assert_eq!(e["build"], b, "{e}");
    assert!(e.get("why").is_none(), "{e}");
    let entries = e["entries"].as_array().expect("entries");
    let reference: Vec<&Value> = entries.iter().filter(|x| x["reference"] == true).collect();
    assert_eq!(reference.len(), 1, "{e}");
    assert_eq!(reference[0]["die"], b, "{e}");
    let chosen = entries
        .iter()
        .find(|x| x["code"] == code)
        .unwrap_or_else(|| panic!("no entry {code}: {e}"));
    assert_eq!(
        (
            &chosen["slug"],
            &chosen["die"],
            &chosen["letter"],
            &chosen["group"],
            &chosen["reference"]
        ),
        (
            &json!(code),
            &json!(format!("{b}-{code}")),
            &json!("E"),
            &json!("Euro E"),
            &json!(false)
        ),
        "{chosen}"
    );
    let languages = chosen["languages"].as_array().expect("languages");
    assert!(
        !languages.is_empty() && languages.iter().any(|l| l["english"].is_string()),
        "{chosen}"
    );
    let kinds: Vec<&str> = entries
        .iter()
        .map(|x| x.get("kind").and_then(Value::as_str).unwrap_or("standard"))
        .collect();
    assert!(
        kinds.iter().all(|k| ["standard", "country", "operator"].contains(k)),
        "{kinds:?}"
    );
    let count = |k: &str| kinds.iter().filter(|x| **x == k).count();
    say(&format!(
        "{name}: {b}'s {} variants listed ({} standard, {} country, {} operator), {code} as {}",
        entries.len(),
        count("standard"),
        count("country"),
        count("operator"),
        chosen["die"]
    ));
    p.core.stop();
}

/// `build_image` of 06.34's installer with Euro E's code as `variant` builds the die `rh20-0634-0510960-bare`, not the
/// tested image (`reference: false`), listed with the variant's name as an untested variant.
#[test]
#[ignore = "a factory build: the default tier's (cargo xtask validate --tier default)"]
fn a_variant_is_built_on_the_desktop() {
    let name = "a_variant_is_built_on_the_desktop";
    let (b, code) = VARIANT;
    let installer = match installer_of(b) {
        Ok(x) => x,
        Err(e) => return skip(name, &e),
    };
    let scratch = TempDir::new("desktop-core-variant").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    identified(&mut p);
    let paths = [installer.display().to_string()];
    p.send(json!({ "type": "build_image", "build": b, "paths": paths, "variant": code }));
    let end = p.until("the build's end", Duration::from_secs(3600), |e| {
        e["type"] == "build" && e["progress"]["kind"] != "running"
    });
    assert_eq!(end["progress"]["kind"], "done", "{end}");
    assert_eq!(end["progress"]["reference"], false, "{end}");
    let id = format!("{b}-{code}-bare");
    let key = end["progress"]["key"].as_str().expect("a key").to_owned();
    assert!(key.replace('\\', "/").contains(&format!("/{id}/")), "{end}");
    let lib = p.until("the variant's image listed", T, |e| {
        e["type"] == "library" && e["busy"] == false && row(e, &key).is_some()
    });
    let img = row(&lib, &key).expect("its card");
    assert_eq!(img["build"], json!(id), "{img}");
    assert_eq!(
        img["variant"],
        json!({ "name": "Euro E", "trial": "not_trialled" }),
        "{img}"
    );
    say(&format!("{name}: {id} built, listed as Euro E, an untested variant"));
    p.core.stop();
}

/// RH-20's MCU 05.15 installer (DP 10.0), a version no build registers, and the registered RH-20 builds' product file
/// (as in the factory's `unregistered` test), from the data roots, or why not.
fn unlisted_package() -> Result<(PathBuf, PathBuf), String> {
    use ngfxe_testkit::{Corpus, Root};
    let open = |root: Root| match Corpus::open(root) {
        Ok(Some(c)) => Ok(c),
        Ok(None) => Err(format!("{root} is not set")),
        Err(e) => Err(e.to_string()),
    };
    let (f, c) = (open(Root::Firmwares)?, open(Root::Corpus)?);
    let (installer, pm) = ("6220 RH-20/RH-20_DP_ver_10_0_mcusw_05_15.exe", "4-pm-files/6220.pm");
    if !f.has(installer) || !c.has(pm) {
        return Err(format!("the roots lack {installer} or {pm}"));
    }
    Ok((f.path(installer), c.path(pm)))
}

/// A version no build registers (RH-20 05.15) is identified as unlisted and untested, its product file optional, and
/// its Euro E built even with `6220.pm`, whose code is Euro G's (a product file fills only the store): the die
/// `rh20-v0515-0510960`, not the tested image, listed as Euro E, untested.
#[test]
#[ignore = "a factory build: the long tier's (cargo xtask validate --tier long)"]
fn a_version_no_build_registers_is_built_on_the_desktop() {
    let name = "a_version_no_build_registers_is_built_on_the_desktop";
    let (installer, pm) = match unlisted_package() {
        Ok(x) => x,
        Err(e) => return skip(name, &e),
    };
    let (b, code) = ("rh20-v0515", "0510960");
    let scratch = TempDir::new("desktop-core-unlisted").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    identified(&mut p);
    let paths: Vec<String> = [&installer, &pm].iter().map(|x| x.display().to_string()).collect();
    p.send(json!({ "type": "firmware_files", "paths": paths }));
    let e = p.typed("firmware_files", T);
    let f = &e["files"][0];
    assert_eq!((&f["role"], &f["builds"]), (&json!("installer"), &json!([b])), "{e}");
    let row = &f["unlisted"][0]["builds"][0];
    assert_eq!((&row["build"], &row["trial"]), (&json!(b), &json!("not_tested")), "{e}");
    assert_eq!(row["files"][1]["optional"], json!(true), "{e}");
    assert_eq!(f["unlisted"][0]["product"], json!("RH-20"), "{e}");
    p.send(json!({ "type": "firmware_variants", "build": b, "paths": [installer.display().to_string()] }));
    let v = p.typed("firmware_variants", T);
    let entries = v["entries"].as_array().expect("entries");
    let reference: Vec<&Value> = entries.iter().filter(|x| x["reference"] == true).collect();
    assert_eq!(reference.len(), 1, "{v}");
    assert_eq!(reference[0]["die"], b, "{v}");
    assert!(entries.iter().any(|x| x["code"] == code), "{v}");
    p.send(json!({ "type": "build_image", "build": b, "paths": paths, "variant": code }));
    let end = p.until("the build's end", Duration::from_secs(3600), |e| {
        e["type"] == "build" && e["progress"]["kind"] != "running"
    });
    assert_eq!(end["progress"]["kind"], "done", "{end}");
    assert_eq!(end["progress"]["reference"], false, "{end}");
    let id = format!("{b}-{code}");
    let key = end["progress"]["key"].as_str().expect("a key").to_owned();
    assert!(key.replace('\\', "/").contains(&format!("/{id}/")), "{end}");
    let lib = p.until("its image listed", T, |e| {
        e["type"] == "library" && e["busy"] == false && row_of(e, &key).is_some()
    });
    let img = row_of(&lib, &key).expect("its card");
    assert_eq!(img["build"], json!(id), "{img}");
    assert_eq!(
        img["variant"],
        json!({ "name": "Euro E", "trial": "not_tested" }),
        "{img}"
    );
    say(&format!("{name}: {id} built, listed as Euro E, not tested"));
    p.core.stop();
}

/// [`row`], under another name where a test's own `row` shadows it.
fn row_of<'a>(lib: &'a Value, key: &str) -> Option<&'a Value> {
    row(lib, key)
}

/// A firmware image built from a person's package: its stages reported, the reference die in the die cache with its
/// origin (`built`), listed as a built image; a phone made of it runs.
#[test]
#[ignore = "a factory build: the long tier's (cargo xtask validate --tier long)"]
fn a_firmware_image_is_built_from_a_persons_package() {
    let name = "a_firmware_image_is_built_from_a_persons_package";
    let (installer, pm, build) = match package() {
        Ok(x) => x,
        Err(e) => return skip(name, &e),
    };
    let scratch = TempDir::new("desktop-core-build").expect("a scratch directory");
    let d = scratch.path();
    let mut p = start_with(d, None, None);
    p.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    p.typed("ready", T);
    identified(&mut p);
    let paths: Vec<String> = [&installer, &pm].iter().map(|x| x.display().to_string()).collect();
    p.send(json!({ "type": "build_image", "build": build, "paths": paths }));
    let first = p.until("the build's first stage", T, |e| {
        e["type"] == "build" && e["progress"]["kind"] == "running"
    });
    assert_eq!(first["build"], json!(build), "{first}");
    let end = p.until("the build's end", Duration::from_secs(3600), |e| {
        e["type"] == "build" && e["progress"]["kind"] != "running"
    });
    assert_eq!(end["progress"]["kind"], "done", "{end}");
    assert_eq!(end["progress"]["reference"], true, "{end}");
    let dir = d.join("dies").join(build).join("r3");
    assert!(dir.join("final.nor").is_file());
    assert_eq!(std::fs::read_to_string(dir.join("origin")).unwrap().trim(), "built");
    let lib = p.until("the built image listed", T, |e| {
        e["type"] == "library"
            && e["busy"] == false
            && e["images"]
                .as_array()
                .is_some_and(|l| l.iter().any(|i| i["source"] == "built"))
    });
    let img = lib["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"] == "built")
        .unwrap()
        .clone();
    let options = lib["defaults"].clone();
    p.send(
        json!({ "type": "make_phone", "image": img["key"], "name": "Built phone", "options": options, "dsp": "hle" }),
    );
    let phone = p.typed("made", T)["key"].as_str().unwrap().to_owned();
    power_on(&mut p, &phone, &options, json!("kept"), "hle");
    run_to(&mut p, 30_000_000);
    close(&mut p);
    say(&format!(
        "{name}: built {}, the reference die; a phone made of it ran",
        img["key"]
    ));
    p.core.stop();
}
