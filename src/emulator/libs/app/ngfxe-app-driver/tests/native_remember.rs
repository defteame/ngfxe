// SPDX-License-Identifier: MPL-2.0
//! A phone's options the desktop app's native core could not keep (`remember`: its `options.toml` not written) are
//! reported in a notice naming the phone (`options_not_kept`, its key), so the page ends only that phone's Save as not
//! kept; a phone whose options it keeps reports nothing. No die needed: the phones' folders are the test's own.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its clock, its failures"
)]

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

/// The events up to the first `pick` takes, within `limit`: those before it, and it.
fn until(rx: &Receiver<Value>, what: &str, limit: Duration, pick: impl Fn(&Value) -> bool) -> (Vec<Value>, Value) {
    let t = Instant::now();
    let mut before = Vec::new();
    loop {
        match rx.recv_timeout(limit.saturating_sub(t.elapsed())) {
            Ok(e) if pick(&e) => return (before, e),
            Ok(e) => before.push(e),
            Err(_) => panic!("{what}: nothing within {} s", limit.as_secs()),
        }
    }
}

#[test]
fn options_the_core_cannot_keep_are_said_with_their_phone_and_kept_ones_say_nothing() {
    let scratch = TempDir::new("native-remember").expect("a scratch directory");
    let roots = Roots::under(&scratch.path().join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    // two phones' folders: one whose options.toml cannot be written (a folder stands where the file goes)
    let kept = roots.phones().join("kept-phone");
    let refused = roots.phones().join("refused-phone");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::create_dir_all(refused.join("options.toml")).unwrap();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let (_, lib) = until(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let options = lib["defaults"].clone();
    let notices = |events: &[Value]| {
        events
            .iter()
            .filter(|e| e["type"] == "notice")
            .cloned()
            .collect::<Vec<_>>()
    };

    // kept: written, nothing said up to the end of the scan the refresh after it starts
    send(json!({ "type": "remember", "key": "phone:kept-phone", "options": options }));
    send(json!({ "type": "refresh" }));
    let (said, _) = until(&rx, "the scan after a kept phone's options", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    assert_eq!(notices(&said), Vec::<Value>::new());
    assert!(kept.join("options.toml").is_file());

    // not kept: an error that names the phone
    send(json!({ "type": "remember", "key": "phone:refused-phone", "options": options }));
    let (_, said) = until(&rx, "the refused phone's notice", long, |e| e["type"] == "notice");
    assert_eq!(said["error"], true, "{said}");
    assert_eq!(said["options_not_kept"], "phone:refused-phone", "{said}");
    // why, in plain words: the page names the phone
    let text = said["text"].as_str().unwrap();
    assert!(
        !text.is_empty() && !text.contains("options.toml") && !text.contains("os error"),
        "{said}"
    );
    drop(core);
}
