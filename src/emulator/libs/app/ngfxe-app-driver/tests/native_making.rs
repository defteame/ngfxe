// SPDX-License-Identifier: MPL-2.0

//! The note a host's core keeps of what its system may cut short (`Makings::heard_by`), as firmware files are read for
//! a build: it is there for no longer than they are read, whatever comes of it. Files that are no firmware, files that
//! are not there and files the page lets go of meanwhile leave no note, so the next start tells of none. No die and no
//! firmware needed: the files are the test's own.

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

use ngfxe_app_driver::native::{Makings, NativeCore, Options, Outlet, Roots};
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

const LONG: Duration = Duration::from_secs(60);

/// The first event of the type `kind`; no notice of an error comes before it.
fn next(events: &Receiver<Value>, kind: &str) -> Value {
    loop {
        let e = events.recv_timeout(LONG).expect(kind);
        assert!(!e.to_string().contains("not read to the end"), "{e}");
        if e["type"] == kind {
            return e;
        }
    }
}

/// The note goes as the thread that read the files ends, a moment after the page is told.
fn gone(note: &Path, after: &str) {
    let t = Instant::now();
    while note.exists() {
        assert!(t.elapsed() < LONG, "{after}: {:?}", std::fs::read_to_string(note));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn files_read_to_the_end_leave_no_note_whatever_came_of_them() {
    let dir = TempDir::new("native-making").unwrap();
    let note = dir.path().join("making.txt");
    let file = dir.path().join("package.exe");
    std::fs::write(&file, vec![7; 1 << 20]).unwrap();
    let (read, absent) = (
        file.display().to_string(),
        dir.path().join("none.exe").display().to_string(),
    );
    let start = || {
        let roots = Roots::under(&dir.path().join("app"));
        std::fs::create_dir_all(&roots.config).unwrap();
        let (tx, rx) = channel();
        let mut options = Options::new(roots, false);
        options.makings = Makings::heard_by(|_, _| {}, note.clone());
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let send = move |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
        send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        (send, rx)
    };
    let (send, events) = start();
    send(json!({ "type": "firmware_files", "paths": [&read, &absent] }));
    assert_eq!(
        next(&events, "firmware_files")["files"].as_array().map(Vec::len),
        Some(2)
    );
    gone(&note, "no firmware, and a file that is not there");
    send(json!({ "type": "firmware_variants", "build": "ab12-v0100", "paths": [&absent] }));
    assert!(next(&events, "firmware_variants")["why"].is_string());
    gone(&note, "a refusal in words of its own");
    send(json!({ "type": "firmware_files", "paths": [&read] }));
    send(json!({ "type": "let_go_firmware", "paths": [&read] }));
    next(&events, "firmware_files");
    gone(&note, "let go of while they were read");
    drop((send, events));
    // what a run that was ended meanwhile leaves is told at the next start, once
    std::fs::write(&note, "the firmware files\n").unwrap();
    let (_send, events) = start();
    let t = Instant::now();
    loop {
        let e = events
            .recv_timeout(LONG.saturating_sub(t.elapsed()))
            .expect("the notice");
        if e.to_string().contains("The firmware files were not read to the end") {
            break;
        }
    }
    assert!(!note.exists());
}
