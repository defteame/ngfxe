// SPDX-License-Identifier: MPL-2.0
//! A phone's options the desktop app's native core could not keep (`remember`: its `options.toml` not written) are
//! reported in a notice naming the phone (`options_not_kept`, its key), so the page ends only that phone's Save as not
//! kept; a phone whose options it keeps reports nothing. Options kept are in the next listing, though the core has not
//! looked at the folders again. No die needed: the phones' folders are the test's own.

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
use ngfxe_app_model::folder::{PhoneRecord, RECORD_FILE};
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

/// A phone made and not started yet, so without a memory of its own: what is kept with it (a plug, a setting) after the
/// core's last look at the folders is in the listing sent before the next look is done. A close sends that listing too,
/// and the page starts the phone again from it.
#[test]
fn a_listing_before_the_next_look_has_the_options_kept_since_the_last() {
    let scratch = TempDir::new("native-remember-listing").expect("a scratch directory");
    let roots = Roots::under(&scratch.path().join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let folder = roots.phones().join("new-phone");
    std::fs::create_dir_all(&folder).unwrap();
    let record = PhoneRecord {
        name: "New phone".to_owned(),
        ..PhoneRecord::default()
    };
    std::fs::write(folder.join(RECORD_FILE), record.to_toml()).unwrap();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    let own = |lib: &Value| {
        let rows = lib["options"].as_array().expect("the options by key");
        let row = rows.iter().find(|r| r[0] == "phone:new-phone");
        row.expect("the phone's options")[1].clone()
    };
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let (_, lib) = until(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let mut options = own(&lib);
    assert_eq!(options["pop_port"], "", "nothing on its Pop-Port yet");

    let bare = options.clone();
    options["pop_port"] = json!("car-kit");
    options["charger"] = json!(true);
    send(json!({ "type": "remember", "key": "phone:new-phone", "options": options }));
    // the options last used are another phone's: the listing has this phone's own, not those
    send(json!({ "type": "remember", "key": "phone:another", "options": bare }));
    let look = |what: &str| {
        send(json!({ "type": "refresh" }));
        let (_, before) = until(&rx, what, long, |e| e["type"] == "library");
        assert_eq!(before["busy"], true, "{what}: the look is still under way");
        let (_, after) = until(&rx, what, long, |e| e["type"] == "library" && e["busy"] == false);
        (own(&before), own(&after))
    };
    let (before, after) = look("the options kept");
    assert_eq!(
        (&before["pop_port"], &before["charger"]),
        (&json!("car-kit"), &json!(true))
    );
    assert_eq!(after, before);

    // its options cannot be read as the library is listed: those of the last look stand
    std::fs::remove_file(folder.join("options.toml")).unwrap();
    let (before, _) = look("the options not read");
    assert_eq!(before, after);
    drop(core);
}
