// SPDX-License-Identifier: MPL-2.0
//! *Storage…* on the desktop app's native core: `storage` says each kind's size, its folders and its leftovers (a
//! download stopped part way, an empty die folder, a phone folder left with no phone, and while stores are not written
//! a translators' store an earlier build wrote); `remove_leftovers` removes those alone; `clear_cache` the start-up
//! cache alone (the translators' stores, the DSP programs' profiles); `clear_data` empties every folder. No die
//! needed: the folders are the test's own.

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
use ngfxe_host::portable::Home;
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

/// The first event `pick` takes, within `limit` (`pick` sees each event before it).
fn until(rx: &Receiver<Value>, what: &str, limit: Duration, mut pick: impl FnMut(&Value) -> bool) -> Value {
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
    // the window's web view profile, beside the roots under a named folder: never counted nor cleared
    let profile = roots.webview.clone().unwrap().join("EBWebView/Default/Preferences");
    put(&profile, 50);
    // the start-up cache: a store of the phone's (this version's: a leftover while stores are not written, the
    // phone's own where they are) and a DSP program's profile
    let written = ngfxe_app_shell::xlat_store::WRITTEN;
    let version = format!("ngfxe {}", env!("CARGO_PKG_VERSION"));
    let store = roots
        .xlat_stores()
        .join(ngfxe_app_shell::xlat_store::name_of("mine", &version, 1));
    put(&store, 4000);
    put(&roots.program_profile("ab"), 50);
    let (left, left_files) = if written { (900, 3) } else { (4900, 4) };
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
    // the start-up cache's row counts what lies there, the store an earlier build wrote too
    assert_eq!(bytes(&s, "dsp"), 4050, "{s}");
    assert!(bytes(&s, "settings") >= 20, "{s}");
    // the part, the empty die folder, the folder left with no phone (and the store, while stores are not written)
    assert_eq!(s["leftovers"], left, "{s}");
    assert_eq!(s["leftover_files"], left_files, "{s}");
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
    assert_eq!(
        store.exists(),
        written,
        "the store removed with the leftovers while stores are not written"
    );
    assert_eq!(bytes(&s, "dsp"), if written { 4050 } else { 50 }, "{s}");

    send(json!({ "type": "clear_cache" }));
    let s = until(&rx, "the storage after the cache cleared", long, |e| {
        e["type"] == "storage"
    });
    assert_eq!(bytes(&s, "dsp"), 0, "{s}");
    assert_eq!(bytes(&s, "phones"), 1010, "the phone stays: {s}");
    assert!(!roots.xlat_stores().exists());
    assert!(!roots.program_profile("ab").exists());
    assert!(roots.phones().join("mine/phone.toml").exists());

    send(json!({ "type": "clear_data" }));
    let s = until(&rx, "the storage after clearing", long, |e| e["type"] == "storage");
    assert_eq!(s["parts"], json!([]), "{s}");
    assert!(!roots.phones().join("mine").exists());
    assert!(!roots.config.join("keymap.ini").exists());
    assert!(profile.exists());
}

/// A portable copy keeps everything in its `data\` folder beside the program, the desktop app's web view profile too
/// (`data\webview\`, `Roots::webview`, where the window keeps it): WebView2's own files, held open while the window
/// is up. *Storage…* counts ngfxe's files alone and names the data folder once; *Clear all data* leaves the profile be.
#[test]
fn a_portable_copy_neither_counts_nor_clears_its_web_view_profile() {
    let scratch = TempDir::new("native-storage-portable").expect("a scratch directory");
    let d = scratch.path().join("data");
    let roots = Roots::of_home(&Home::Beside(d.clone())).unwrap();
    // where every portable copy has kept it: its page's own settings stay with it
    let profile = roots.webview.clone().unwrap();
    assert_eq!(profile, d.join("webview"));
    put(&roots.phones().join("mine/media/upp.nor"), 1000);
    put(&roots.phones().join("mine/phone.toml"), 10);
    put(&roots.config.join("keymap.ini"), 20);
    let prefs = profile.join("EBWebView/Default/Preferences");
    let log = profile.join("EBWebView/Default/Local Storage/leveldb/000003.log");
    put(&prefs, 4000);
    put(&log, 500);
    // the window holds its profile's files open, sharing no delete, as WebView2 does
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&log)
            .unwrap()
    };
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
    let counted = (bytes(&s, "phones"), bytes(&s, "other"), s["folders"].clone());

    send(json!({ "type": "clear_data" }));
    let mut said = Vec::new();
    let s = until(&rx, "the storage after clearing", long, |e| {
        if e["type"] == "notice" && e["error"] == true {
            said.push(e["text"].as_str().unwrap_or_default().to_owned());
        }
        e["type"] == "storage"
    });
    let cleared = (
        s["parts"].clone(),
        roots.phones().join("mine").exists(),
        said,
        prefs.exists() && log.exists(),
    );
    assert_eq!(
        (counted, cleared),
        (
            (1010, 0, json!([d.display().to_string()])),
            (json!([]), false, Vec::<String>::new(), true)
        ),
        "(phones, other, folders) counted; (parts, the phone left, errors said, the profile whole) after clearing"
    );
    #[cfg(windows)]
    drop(held);
}
