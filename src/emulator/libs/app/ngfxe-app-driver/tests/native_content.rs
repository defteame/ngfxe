// SPDX-License-Identifier: MPL-2.0

//! Content install through the desktop app's native core: the virtual PC module (`ngfxe_app_model::content::module`)
//! run natively, lent the phone's cable by the driver once a slice. A JAR dropped onto the window (the protocol's
//! `drop`, by path) while the RH-20 04.08 die runs at its idle screen: the queue comes back as `content` events, and
//! the phone installs it (`NgU2: in Games or Applications`, as the browser's installs end too,
//! `tests/tests/content_install.rs`). Skips loudly without the die (RH-20 04.08's newest in `ngfxe factory`'s cache),
//! and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its clock, its words"
)]

mod support;

use ngfxe_content::fixture as synth;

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

fn next(rx: &Receiver<Value>, what: &str, limit: Duration, pick: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        let left = limit.saturating_sub(t.elapsed());
        match rx.recv_timeout(left) {
            Ok(e) => {
                if e["type"] == "state" && e["state"].get("refused").is_some() {
                    panic!("{what}: refused: {}", e["state"]);
                }
                if pick(&e) {
                    return e;
                }
            }
            Err(_) => panic!("{what}: nothing within {} s", limit.as_secs()),
        }
    }
}

#[test]
fn a_jar_dropped_on_the_window_installs_through_the_pc_module() {
    let Some(die) = support::die_or_skip("a_jar_dropped_on_the_window_installs_through_the_pc_module") else {
        return;
    };
    let scratch = TempDir::new("native-content").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(d);
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let (tx, rx) = channel();
    let mut options = Options::new(roots, false);
    options.image = Some(die.clone());
    let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(600);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let lib = next(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let key = die.display().to_string();
    let options = lib["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o[0] == json!(key))
        .map(|o| o[1].clone())
        .expect("the image's options");
    send(json!({ "type": "open", "key": key, "options": options, "from": "kept", "dsp": "hle" }));
    next(&rx, "running", long, |e| {
        e["type"] == "state" && e["state"] == "running"
    });
    // the idle screen, at full speed
    send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    next(&rx, "the idle screen", long, |e| {
        e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= 300_000_000)
    });
    // the driver's report while the phone runs: the frames the session made beside those sent, and the longest gap
    // between two slices since the previous report
    let report = next(&rx, "a report with frames made", long, |e| {
        e["type"] == "stats" && e["driver"]["frames_made"].as_u64().is_some_and(|n| n > 0)
    });
    let driver = &report["driver"];
    assert!(driver["frames_sent"].as_u64().is_some_and(|n| n > 0), "{report}");
    assert!(driver["gap_max_us"].as_u64().is_some_and(|g| g > 0), "{report}");
    let t0 = Instant::now();
    let jar = d.join("NgU2.jar");
    std::fs::write(&jar, synth::jar("NgU2", 0x0000_FF00, "Nokia-MIDlet-Category: Game\r\n")).unwrap();
    send(json!({ "type": "drop", "paths": [jar.display().to_string()] }));
    next(&rx, "the queue", long, |e| e["type"] == "content");
    let end = next(&rx, "the install's end", long, |e| {
        e["type"] == "content"
            && e["items"][0]["stage"]["stage"]
                .as_str()
                .is_some_and(|s| s == "installed" || s == "refused")
    });
    let stage = &end["items"][0]["stage"];
    assert_eq!(stage["stage"], "installed", "{end}");
    assert_eq!(stage["words"], "NgU2: in Games or Applications", "{end}");
    eprintln!(
        "native_content: NgU2.jar installed through the PC module natively in {:.1} s of wall time",
        t0.elapsed().as_secs_f64()
    );
    send(json!({ "type": "phone", "cmd": "close" }));
    next(&rx, "closed", long, |e| e["type"] == "state" && e["state"] == "closed");
    core.stop();
}
