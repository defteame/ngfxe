// SPDX-License-Identifier: MPL-2.0

//! A phone of two nodes, the 9500, in the desktop app's native core (the `upp-omap1` feature), by the page's own
//! messages: its image started from its file, a picture of each of its two displays sent under the display's number, a
//! key past the 64th down and up in its status, its lid moved both ways, and the phone closed. And how it starts: fast
//! where nobody chose, as its start takes a minute, and as the page says where somebody did.
//!
//! No firmware: the modem's image is the synthetic test program under the identity block the phone's has, and the file of
//! the DiskOnChip its application engine starts from has nothing on it.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files and its clock"
)]

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_app_shell::image::{PhoneImage, identify_file};
use ngfxe_card::disk::{BLOCKS_MAX, Disk};
use ngfxe_emu_testkit::synthetic;
use ngfxe_testkit::scratch::TempDir;
use serde_json::{Value, json};

/// The identity block of the modem's image: its version, its date, its designator.
const IDENTITY: &[u8] = b"V 4.55.01\n06-10-2005\nRA-2\n(c) Nokia.\0";

/// The bytes of its modem's NOR.
const NOR: usize = 4 << 20;

/// The longest any answer takes.
const LONG: Duration = Duration::from_secs(120);

/// The displays as the page numbers them, each with its size: the wide inner one, the cover's.
const DISPLAYS: [(u8, u32, u32); 2] = [(0, 640, 200), (1, 130, 130)];

/// What the core sends the page: its events in order, and each display's last picture, its size.
struct Page {
    events: Mutex<Sender<Value>>,
    pictures: Mutex<BTreeMap<u8, (u32, u32)>>,
}

impl Outlet for Page {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.events.lock().unwrap().send(v["event"].clone());
    }

    /// A frame message: its size at bytes 2 to 5, the display at byte 6, its pixels after 8 (`frame_message`).
    fn frame(&self, m: Vec<u8>) {
        let size = |at: usize| u32::from(u16::from_le_bytes([m[at], m[at + 1]]));
        let (w, h) = (size(2), size(4));
        assert_eq!(m.len(), 8 + w as usize * h as usize * 4, "display {}", m[6]);
        self.pictures.lock().unwrap().insert(m[6], (w, h));
    }
}

/// The app's core, and what it sent.
struct App {
    core: NativeCore,
    page: Arc<Page>,
    events: Receiver<Value>,
}

impl App {
    fn send(&self, c: Value) {
        self.core
            .post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    }

    /// The first event `pick` takes; a failure on the way fails the trial with its words.
    fn next(&self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.events.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(e) if pick(&e) => return e,
                Ok(e) => assert!(e["type"] != "failed" && e["type"] != "panic", "{what}: {e}"),
                Err(_) => panic!("{what}: nothing within {} s", LONG.as_secs()),
            }
        }
    }
}

/// The synthetic program with the phone's identity block after it, as long as the board's NOR: its modem's die.
fn synthetic_die() -> Vec<u8> {
    let mut die = synthetic::synthetic_image();
    die.resize(die.len().next_multiple_of(4), 0xFF);
    die.extend_from_slice(IDENTITY);
    die.resize(NOR, 0xFF);
    die
}

/// The core with the phone's image in its library, and the `open` that starts it as the page does, `fast` where somebody
/// chose; its files are in `scratch`.
fn listed(scratch: &TempDir, fast: Option<bool>) -> (App, Face, Value) {
    let die = scratch.path().join("final.nor");
    let bytes = synthetic_die();
    std::fs::write(&die, &bytes).unwrap();
    let disk = Disk::erased(BLOCKS_MAX).expect("a chip of two floors");
    std::fs::write(die.with_extension("nand"), disk.to_file()).unwrap();
    let mut image = PhoneImage::at(&die);
    identify_file(&mut image, &bytes);
    let face = image.machine.expect("its machine").face;
    let roots = Roots::under(&scratch.path().join("app"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let mut options = Options::new(roots, false);
    options.image = Some(die.clone());
    let (tx, events) = channel();
    let page = Arc::new(Page {
        events: Mutex::new(tx),
        pictures: Mutex::default(),
    });
    let core = NativeCore::start(options, Arc::<Page>::clone(&page)).unwrap();
    let app = App { core, page, events };

    app.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let library = app.next("the library", |e| e["type"] == "library" && e["busy"] == false);
    let key = die.display().to_string();
    let all = library["options"].as_array().expect("the options");
    let mut options = all.iter().find(|o| o[0] == json!(key)).expect("the image's options")[1].clone();
    options["keep_state"] = json!(false);
    options["sound"] = json!(false);
    let mut open = json!({ "type": "open", "key": key, "options": options, "from": "kept", "dsp": "lle" });
    if let Some(fast) = fast {
        open["fast"] = json!(fast);
    }
    (app, face, open)
}

/// Where nobody chose, the phone's own start says: it takes a minute, so it is fast. A choice counts, either way.
#[test]
fn it_starts_fast_unless_somebody_chose_otherwise() {
    for (chose, fast) in [(None, true), (Some(false), false), (Some(true), true)] {
        let scratch = TempDir::new("native-two-nodes-fast").expect("a scratch directory");
        let (app, face, open) = listed(&scratch, chose);
        assert_eq!(face.abilities.starts_fast(chose), fast, "{chose:?}");
        app.send(open);
        app.next("the start", |e| e["type"] == "state" && e["state"] == "running");
        // a pause ends a fast start, and the log says so before the status does
        app.send(json!({ "type": "phone", "cmd": "pause" }));
        let ended = |e: &Value| e["type"] == "log" && e["lines"].to_string().contains("fast start  over at ");
        let first = app.next("the pause", |e| {
            ended(e) || e["type"] == "status" && e["paused"] == true
        });
        assert_eq!(ended(&first), fast, "{chose:?}: {first}");
        app.core.stop();
    }
}

#[test]
fn the_desktop_s_core_runs_a_phone_of_two_nodes() {
    let scratch = TempDir::new("native-two-nodes").expect("a scratch directory");
    let (app, face, open) = listed(&scratch, None);
    let names = &face.names;
    for (n, ..) in DISPLAYS {
        app.send(json!({ "type": "display", "display": n, "scale": 1, "dim": true }));
    }
    app.send(open);
    app.next("the start", |e| e["type"] == "state" && e["state"] == "running");
    let status = app.next("a status", |e| {
        e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s > 0)
    });
    assert_eq!(status["pose"], json!(0), "closed: {}", face.poses[0].id);
    let pictures = app.page.pictures.lock().unwrap().clone();
    assert_eq!(pictures, BTreeMap::from(DISPLAYS.map(|(n, w, h)| (n, (w, h)))));

    // the lid, by the positions of the phone's face: it starts closed
    let lid = |id: &str| {
        let to = face.poses.iter().position(|p| p.id == id).expect(id);
        app.send(json!({ "type": "phone", "cmd": "pose", "pose": to }));
        app.next("the position in the status", |e| {
            e["type"] == "status" && e["pose"] == json!(to)
        });
    };
    lid("open");
    let last = names.iter().rposition(|k| k.starts_with("kb-")).expect("a keyboard");
    assert!(last > 64, "{last}");
    for (down, want) in [(true, json!([last])), (false, json!([]))] {
        app.send(json!({ "type": "phone", "cmd": "press", "key": last, "down": down }));
        app.next("the key in the status", |e| {
            e["type"] == "status" && e["keys_down"] == want
        });
    }

    lid("closed");

    app.send(json!({ "type": "phone", "cmd": "close" }));
    app.next("closed", |e| e["type"] == "library" && e["busy"] == false);
    app.core.stop();
}
