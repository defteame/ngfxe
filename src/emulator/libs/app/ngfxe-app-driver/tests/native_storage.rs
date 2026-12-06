// SPDX-License-Identifier: MPL-2.0
//! *Storage…* on the desktop app's native core: `storage` says each kind's size, its folders and its leftovers (a
//! download stopped part way, an empty die folder, a phone folder left with no phone); `remove_leftovers` removes those
//! alone; `clear_data` empties every folder. No die needed: the folders are the test's own.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its clock, its failures"
)]

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::scratch::TempDir;
use serde_json::{Value, json};

struct Tap(Mutex<Sender<Value>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v["event"].clone());
    }

    fn frame(&self, _message: Vec<u8>) {}
}

/// The first event `pick` takes, within `limit`.
fn until(rx: &Receiver<Value>, what: &str, limit: Duration, pick: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        match rx.recv_timeout(limit.saturating_sub(t.elapsed())) {
            Ok(e) if pick(&e) => return e,
            Ok(_) => {}
            Err(_) => panic!("{what}: nothing within {} s", limit.as_secs()),
        }
    }
}

fn put(path: &Path, bytes: usize) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![7u8; bytes]).unwrap();
}

/// A kind's bytes in a `storage` answer (0: none).
fn bytes(e: &Value, kind: &str) -> u64 {
    e["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == kind)
        .map_or(0, |p| p["bytes"].as_u64().unwrap())
}

#[test]
fn storage_says_what_is_kept_removes_the_leftovers_and_clears_it_all() {
    let scratch = TempDir::new("native-storage").expect("a scratch directory");
    let roots = Roots::under(&scratch.path().join("data"));
    let dies = roots.caches[0].clone();
    // a phone with its memory, a folder a deleted phone left, a key map, a download stopped part way, an empty die folder
    put(&roots.phones().join("mine/media/upp.nor"), 1000);
    put(&roots.phones().join("mine/phone.toml"), 10);
    put(&roots.phones().join("gone/replays/1/session.ngrl"), 300);
    put(&roots.config.join("keymap.ini"), 20);
    put(&dies.join(".partial/x.nor.gz.part"), 600);
    std::fs::create_dir_all(dies.join("rh20-0634")).unwrap();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots.clone(), false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    until(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });

    send(json!({ "type": "storage" }));
    let s = until(&rx, "the storage", long, |e| e["type"] == "storage");
    assert_eq!(bytes(&s, "phones"), 1310, "{s}");
    assert_eq!(bytes(&s, "downloads"), 600, "{s}");
    assert!(bytes(&s, "settings") >= 20, "{s}");
    // the part, the empty die folder and the folder left with no phone
    assert_eq!(s["leftovers"], 900, "{s}");
    assert_eq!(s["leftover_files"], 3, "{s}");
    assert_eq!(s["folders"].as_array().unwrap().len(), 3, "{s}");
    assert!(s.get("busy").is_none(), "{s}");

    send(json!({ "type": "remove_leftovers" }));
    let s = until(&rx, "the storage after the leftovers", long, |e| e["type"] == "storage");
    assert_eq!(s["leftovers"], 0, "{s}");
    assert!(!roots.phones().join("gone").exists());
    assert!(!dies.join(".partial/x.nor.gz.part").exists());
    assert!(!dies.join("rh20-0634").exists());
    assert!(
        roots.phones().join("mine/media/upp.nor").exists(),
        "a phone's memory is no leftover"
    );

    send(json!({ "type": "clear_data" }));
    let s = until(&rx, "the storage after clearing", long, |e| e["type"] == "storage");
    assert_eq!(s["parts"], json!([]), "{s}");
    assert!(!roots.phones().join("mine").exists());
    assert!(!roots.config.join("keymap.ini").exists());
}
