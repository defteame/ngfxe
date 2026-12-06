// SPDX-License-Identifier: MPL-2.0

//! A kept phone's folder as the desktop app's native core keeps it, by the web core's rules: at start the folder's
//! whole sounds are pruned to the newest the phone keeps (its options' `sounds_kept`), and all of them let go where it
//! keeps none (*Keep captured sounds* off, as the desktop has it where the phone does not say); edited without a name,
//! a phone with none takes its folder's. No firmware: the phone's die is a synthetic one the library identifies (an RH-20's
//! identity block over a spin), its folder the test's own.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files and its clock"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::driver::takes;
use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_model::folder::{PhoneRecord, RECORD_FILE};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::synth::mcu;
use serde_json::{Value, json};

struct Tap(Mutex<Sender<Value>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v["event"].clone());
    }

    fn frame(&self, _message: Vec<u8>) {}
}

/// What the core says with the request each envelope answers (its `req`, where it answers one).
struct Answers(Mutex<Sender<(Value, Option<u64>)>>);

impl Outlet for Answers {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send((v["event"].clone(), v["req"].as_u64()));
    }

    fn frame(&self, _message: Vec<u8>) {}
}

const LONG: Duration = Duration::from_secs(120);

/// The next event `pick` takes, within [`LONG`].
fn next(rx: &Receiver<Value>, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        match rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
            Ok(e) if pick(&e) => return e,
            Ok(_) => {}
            Err(_) => panic!("{what}: nothing within {} s", LONG.as_secs()),
        }
    }
}

/// A scratch folder's roots holding the kept phone `desk` (its die a synthetic RH-20's): the roots and the phone's
/// folder.
fn desk_roots(d: &Path) -> (Roots, PathBuf) {
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let folder = roots.phones().join("desk");
    std::fs::create_dir_all(folder.join("media")).unwrap();
    let mut die = mcu::spin(0x4000);
    mcu::stamp(&mut die, &["V t0.09\n25-09-26\nRH-20\n(test)"]);
    std::fs::write(folder.join("media").join("upp.nor"), &die).unwrap();
    (roots, folder)
}

/// The hello the tests say to a core.
fn hello() -> String {
    json!({ "protocol": PROTOCOL, "command": { "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" } }).to_string()
}

/// A core over a scratch folder's roots holding the kept phone `desk` (its die a synthetic RH-20's), after hello: the
/// core, its events, the library it listed and the phone's folder.
fn desk_phone(d: &Path) -> (NativeCore, Receiver<Value>, Value, PathBuf) {
    let (roots, folder) = desk_roots(d);
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    core.post(hello());
    let lib = next(&rx, "the library", |e| e["type"] == "library" && e["busy"] == false);
    (core, rx, lib, folder)
}

/// The names of the files in `dir`, sorted.
fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Opens the desk phone in LLE mode over ten takes and a file that is no take, `options` laid over its defaults: the
/// names its `sounds/` holds after.
fn sounds_left_at_power_on(scratch: &str, options: &Value) -> Vec<String> {
    let scratch = TempDir::new(scratch).expect("a scratch directory");
    let (core, rx, lib, folder) = desk_phone(scratch.path());
    let sounds = folder.join(takes::DIR);
    std::fs::create_dir_all(&sounds).unwrap();
    for i in 0..10 {
        std::fs::write(sounds.join(take(i)), b"RIFF").unwrap();
    }
    std::fs::write(sounds.join("notes.txt"), b"mine").unwrap();
    let mut opened = lib["defaults"].clone();
    for (k, v) in options.as_object().unwrap() {
        opened[k] = v.clone();
    }
    core.post(
        json!({ "protocol": PROTOCOL, "command": {
            "type": "open", "key": "phone:desk", "options": opened, "from": "kept", "dsp": "lle"
        } })
        .to_string(),
    );
    // the spin opens: the folder was taken care of before the session
    let said = next(&rx, "the phone opened or refused", |e| {
        e["type"] == "opened" || (e["type"] == "state" && e["state"].get("refused").is_some())
    });
    assert_eq!(said["type"], "opened", "{said}");
    let left = names_in(&sounds);
    core.stop();
    left
}

fn take(i: usize) -> String {
    format!("{}-20260101-{i:06}.wav", takes::PREFIX)
}

#[test]
fn a_power_on_keeps_the_newest_sounds_kept_whole() {
    let left = sounds_left_at_power_on("native-phones-takes", &json!({ "keep_sounds": true, "sounds_kept": 6 }));
    let mut newest: Vec<String> = (4..10).map(take).collect();
    newest.push("notes.txt".to_owned());
    newest.sort();
    assert_eq!(left, newest, "the newest six and the file that is no take");
}

#[test]
fn a_desktop_phone_that_does_not_say_keeps_no_captured_sounds() {
    // a phone kept before the choice: the desktop keeps none, and lets its folder's go at power on
    let left = sounds_left_at_power_on("native-phones-no-takes", &json!({ "sounds_kept": 6 }));
    assert_eq!(left, ["notes.txt"], "no take left, the file that is no take untouched");
    // turned off: the same
    let left = sounds_left_at_power_on(
        "native-phones-takes-off",
        &json!({ "keep_sounds": false, "sounds_kept": 6 }),
    );
    assert_eq!(left, ["notes.txt"]);
}

#[test]
fn an_edit_without_a_name_names_a_nameless_phone_after_its_folder() {
    let scratch = TempDir::new("native-phones-edit").expect("a scratch directory");
    let (core, rx, _, folder) = desk_phone(scratch.path());
    // a phone kept before there were records: an edit of its DSP alone writes it one, named
    core.post(
        json!({ "protocol": PROTOCOL, "command": { "type": "edit_phone", "key": "phone:desk", "name": null, "dsp": "lle" } })
            .to_string(),
    );
    let lib = next(&rx, "the phone with its record", |e| {
        e["type"] == "library"
            && e["busy"] == false
            && e["phones"]
                .as_array()
                .is_some_and(|p| p.iter().any(|c| c["key"] == "phone:desk" && c["lle"] == true))
    });
    let record = PhoneRecord::from_toml(&std::fs::read_to_string(folder.join(RECORD_FILE)).unwrap()).unwrap();
    assert_eq!((record.name.as_str(), record.dsp.as_str()), ("desk", "lle"), "{lib}");
    // named, it stays as it is
    core.post(
        json!({ "protocol": PROTOCOL, "command": { "type": "edit_phone", "key": "phone:desk", "name": "Mine", "dsp": null } })
            .to_string(),
    );
    next(&rx, "the phone renamed", |e| {
        e["type"] == "library"
            && e["phones"]
                .as_array()
                .is_some_and(|p| p.iter().any(|c| c["key"] == "phone:desk" && c["name"] == "Mine"))
    });
    core.post(
        json!({ "protocol": PROTOCOL, "command": { "type": "edit_phone", "key": "phone:desk", "name": null, "dsp": "hle" } })
            .to_string(),
    );
    next(&rx, "the phone's DSP changed", |e| {
        e["type"] == "library"
            && e["phones"]
                .as_array()
                .is_some_and(|p| p.iter().any(|c| c["key"] == "phone:desk" && c["lle"] == false))
    });
    let record = PhoneRecord::from_toml(&std::fs::read_to_string(folder.join(RECORD_FILE)).unwrap()).unwrap();
    assert_eq!(record.name, "Mine");
    core.stop();
}

#[test]
fn two_phones_duplicated_while_one_scan_runs_are_each_answered_to_their_own_request() {
    let scratch = TempDir::new("native-phones-made").expect("a scratch directory");
    let (roots, _) = desk_roots(scratch.path());
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Answers(Mutex::new(tx)))).unwrap();
    core.post(hello());
    let t = Instant::now();
    loop {
        match rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
            Ok((e, _)) if e["type"] == "library" && e["busy"] == false => break,
            Ok(_) => {}
            Err(_) => panic!("the library: nothing within {} s", LONG.as_secs()),
        }
    }
    // two duplicates asked back to back: the second is served before the scan the first started has ended
    for (req, name) in [(1, "one"), (2, "two")] {
        core.post(
            json!({ "protocol": PROTOCOL, "req": req, "command": { "type": "copy_phone", "key": "phone:desk", "name": name } })
                .to_string(),
        );
    }
    // each answered once by its own `made` with its own request's id; the library the scan listed before them (the last
    // before the answers) holds both, named as asked
    let mut made: BTreeMap<u64, String> = BTreeMap::new();
    let mut listed = None;
    let t = Instant::now();
    while made.len() < 2 {
        match rx.recv_timeout(Duration::from_secs(30).saturating_sub(t.elapsed())) {
            Ok((e, req)) if e["type"] == "made" || e["type"] == "failed" => {
                assert_eq!(e["type"], "made", "{e}");
                let req = req.expect("a phone made is told with its request's id");
                let key = e["key"].as_str().expect("its key").to_owned();
                assert!(made.insert(req, key).is_none(), "request {req} answered twice: {e}");
            }
            Ok((e, _)) if e["type"] == "library" && e["busy"] == false => listed = Some(e),
            Ok(_) => {}
            Err(_) => panic!("within 30 s: the requests answered {made:?}, of requests 1 and 2"),
        }
    }
    assert_eq!(made.keys().copied().collect::<Vec<_>>(), [1, 2], "{made:?}");
    assert_ne!(made[&1], made[&2], "each request its own phone: {made:?}");
    let lib = listed.expect("a library listed before the answers");
    let name_of = |key: &str| {
        lib["phones"]
            .as_array()
            .and_then(|p| p.iter().find(|c| c["key"] == key))
            .map(|c| c["name"].clone())
    };
    assert_eq!(name_of(&made[&1]), Some(json!("one")), "{lib}");
    assert_eq!(name_of(&made[&2]), Some(json!("two")), "{lib}");
    core.stop();
}

#[test]
fn two_opens_before_the_first_scan_ends_are_each_answered_to_their_own_request() {
    let scratch = TempDir::new("native-phones-early-opens").expect("a scratch directory");
    let (roots, _) = desk_roots(scratch.path());
    // the phone's options as a first core lists them
    let defaults = {
        let (tx, rx) = channel();
        let core = NativeCore::start(Options::new(roots.clone(), false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
        core.post(hello());
        let lib = next(&rx, "the library", |e| e["type"] == "library" && e["busy"] == false);
        core.stop();
        lib["defaults"].clone()
    };
    // a new core over the same roots, after hello, asked to open the phone twice at once, both before its first scan
    // ends (an open then waits for it)
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Answers(Mutex::new(tx)))).unwrap();
    core.post(hello());
    for req in [1, 2] {
        core.post(
            json!({ "protocol": PROTOCOL, "req": req, "command": {
                "type": "open", "key": "phone:desk", "options": defaults, "from": "kept", "dsp": "lle"
            } })
            .to_string(),
        );
    }
    // each answered to its own request, in order: the first opens the phone; the second is refused while it runs, or
    // opens it again if it has not started yet (each request's first answer: an opened phone may be refused later by
    // its session, the synthetic die not being whole)
    let mut answers: BTreeMap<u64, Value> = BTreeMap::new();
    let t = Instant::now();
    while answers.len() < 2 {
        match rx.recv_timeout(Duration::from_secs(30).saturating_sub(t.elapsed())) {
            Ok((e, Some(req)))
                if e["type"] == "opened"
                    || e["type"] == "failed"
                    || (e["type"] == "state" && e["state"].get("refused").is_some()) =>
            {
                answers.entry(req).or_insert(e);
            }
            Ok(_) => {}
            Err(_) => panic!("within 30 s: the opens answered {answers:?}, of requests 1 and 2"),
        }
    }
    assert_eq!(answers.keys().copied().collect::<Vec<_>>(), [1, 2], "{answers:?}");
    assert_eq!(answers[&1]["type"], "opened", "{answers:?}");
    assert!(
        answers[&2]["type"] == "failed" || answers[&2]["type"] == "opened",
        "{answers:?}"
    );
    core.stop();
}
