// SPDX-License-Identifier: MPL-2.0

//! A 6230's flash image through the desktop app's native core (the `tiku` feature), on the 6230's die from `ngfxe
//! factory`'s cache with its NAND beside it: *Export flash image…* writes the image's file where the host's save dialog
//! says and its NAND beside it under the same name (`RH-12 V 05.50.nand`), each as kept; another core given both files
//! (dropped on its window) lists the 6230's image with its NAND, and a phone made of it starts and runs. A snapshot's
//! flash image goes out the same way, and comes back the same way.
//!
//! Skips loudly without the die or its NAND, and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its words and its clock"
)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{Ask, Dialogs, NativeCore, Options, Outlet, Pick, Roots};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::corpus::{self, CacheError};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{require_inputs, say};
use serde_json::{Value, json};

const BUILD: &str = "rh12-v0550";
const LONG: Duration = Duration::from_secs(300);
/// How far each phone runs: past its first steps, a short while.
const STEPS: u64 = 2_000_000;

/// The die and the NAND beside it, or a loud skip.
fn die_or_skip(test: &str) -> Option<(PathBuf, PathBuf)> {
    let why = match corpus::die_or_why(BUILD) {
        Ok(d) => {
            let nand = d.with_extension("nand");
            if nand.is_file() {
                return Some((d, nand));
            }
            format!("no NAND beside {}", d.display())
        }
        Err(CacheError::Usage(why)) => panic!("{test}: {why}"),
        Err(e) => e.to_string(),
    };
    assert!(
        !require_inputs(),
        "{test}: input absent ({why}) and NGFXE_REQUIRE_CORPUS is set"
    );
    say(&format!("SKIP {test}: {why}"));
    None
}

struct Tap(Mutex<Sender<Value>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v);
    }

    fn frame(&self, _message: Vec<u8>) {}
}

/// The host's dialogs: a save goes into `out` under the name proposed.
struct Answers {
    out: PathBuf,
}

impl Dialogs for Answers {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        match &ask.pick {
            Pick::Save(name) => vec![self.out.join(name)],
            _ => Vec::new(),
        }
    }
    fn open_folder(&self, _: &Path) {}
}

/// A core over the roots under `dir`, saving into `out`.
struct App {
    core: Option<NativeCore>,
    rx: Receiver<Value>,
    req: std::cell::Cell<u32>,
}

impl App {
    fn start(dir: &Path, out: &Path) -> App {
        let roots = Roots::under(dir);
        std::fs::create_dir_all(&roots.config).unwrap();
        std::fs::create_dir_all(&roots.caches[0]).unwrap();
        std::fs::create_dir_all(roots.phones()).unwrap();
        let (tx, rx) = channel();
        let mut options = Options::new(roots, false);
        options.dialogs = Arc::new(Answers { out: out.to_path_buf() });
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let app = App {
            core: Some(core),
            rx,
            req: std::cell::Cell::new(0),
        };
        app.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        app.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        app
    }

    fn send(&self, c: Value) {
        let core = self.core.as_ref().expect("the core");
        core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    }

    /// The first event `pick` takes; a refused start fails the trial with its words.
    fn next(&self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(v) => {
                    let e = &v["event"];
                    assert!(
                        !(e["type"] == "state" && e["state"].get("refused").is_some()),
                        "{what}: {e}"
                    );
                    if pick(e) {
                        return e.clone();
                    }
                }
                Err(_) => panic!("{what}: nothing within {} s", LONG.as_secs()),
            }
        }
    }

    /// The answer to `c`, sent as a request (`made`, `saved` or `failed`).
    fn ask(&self, c: Value) -> Value {
        let req = self.req.get() + 1;
        self.req.set(req);
        let core = self.core.as_ref().expect("the core");
        core.post(json!({ "protocol": PROTOCOL, "command": c, "req": req }).to_string());
        loop {
            let v = self.rx.recv_timeout(LONG).expect("an answer");
            let kind = v["event"]["type"].as_str().unwrap_or_default();
            if v["req"] == req && ["made", "failed", "saved"].contains(&kind) {
                return v["event"].clone();
            }
        }
    }

    /// `paths` dropped on the window: the import's report, then the library it leaves.
    fn dropped(&self, paths: &[&Path]) -> (Value, Value) {
        let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        self.send(json!({ "type": "drop", "paths": paths }));
        let report = self.next("the import's report", |e| e["type"] == "import_report");
        let lib = self.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        (report, lib)
    }

    /// A phone made of the image `key` and started at full speed, run past [`STEPS`]: its key.
    fn runs(&self, lib: &Value, key: &str, name: &str) -> String {
        let options = lib["defaults"].clone();
        let made =
            self.ask(json!({ "type": "make_phone", "image": key, "name": name, "options": options, "dsp": "hle" }));
        let phone = made["key"].as_str().unwrap_or_else(|| panic!("{made}")).to_owned();
        self.send(json!({ "type": "open", "key": phone, "options": options, "from": "kept", "dsp": "hle" }));
        self.next("running", |e| e["type"] == "state" && e["state"] == "running");
        self.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
        self.next("the phone's steps", |e| {
            e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= STEPS)
        });
        phone
    }

    fn stop(mut self) {
        if let Some(c) = self.core.take() {
            c.stop();
        }
    }
}

/// The image listed in `lib` at `key`, with a NAND of `nand` bytes kept beside it.
fn listed(lib: &Value, key: &Path, nand: usize) -> bool {
    let key = key.display().to_string();
    lib["images"].as_array().is_some_and(|images| {
        images
            .iter()
            .any(|i| i["key"] == key.as_str() && i["media"].as_u64() == Some(nand as u64))
    })
}

#[test]
fn a_6230_image_goes_out_with_its_nand_and_comes_back_whole() {
    let test = "native_image (the 6230's image exported and imported)";
    let Some((die, nand)) = die_or_skip(test) else { return };
    let scratch = TempDir::new("native-image").expect("a scratch directory");
    let d = scratch.path();
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let (nor_bytes, nand_bytes) = (std::fs::read(&die).unwrap(), std::fs::read(&nand).unwrap());

    // the die and its NAND, dropped together; the image exported where the save dialog says, its NAND beside it
    let app = App::start(&d.join("app"), &out);
    let (report, lib) = app.dropped(&[&die, &nand]);
    assert_eq!(
        (&report["images"], &report["media"]),
        (&json!(1), &json!(1)),
        "{test}: {report}"
    );
    assert!(listed(&lib, &die, nand_bytes.len()), "{test}: {}", lib["images"]);
    let key = die.display().to_string();
    let saved = app.ask(json!({ "type": "export_image", "key": key, "name": "RH-12 V 05.50.nor" }));
    let file = PathBuf::from(saved["path"].as_str().unwrap_or_else(|| panic!("{test}: {saved}")));
    assert_eq!(file, out.join("RH-12 V 05.50.nor"), "{test}");
    let beside = out.join("RH-12 V 05.50.nand");
    assert!(std::fs::read(&file).unwrap() == nor_bytes, "{test}: the image as kept");
    assert!(
        std::fs::read(&beside).unwrap() == nand_bytes,
        "{test}: its NAND as kept"
    );

    // a snapshot of a phone of it, its flash image exported the same way
    let phone = app.runs(&lib, &key, "Kept");
    app.send(json!({ "type": "phone", "cmd": "save_snapshot" }));
    let snaps = app.next("the snapshot", |e| e["type"] == "snapshots");
    let snap = snaps["list"][0]["file"].clone();
    let saved = app.ask(json!({ "type": "export_image", "key": phone, "name": "Kept Snapshot.nor", "snapshot": snap }));
    let snapped = PathBuf::from(saved["path"].as_str().unwrap_or_else(|| panic!("{test}: {saved}")));
    let snapped_nand = out.join("Kept Snapshot.nand");
    assert_eq!(
        std::fs::metadata(&snapped).unwrap().len(),
        nor_bytes.len() as u64,
        "{test}"
    );
    assert_eq!(
        std::fs::metadata(&snapped_nand).unwrap().len(),
        nand_bytes.len() as u64,
        "{test}: the snapshot's NAND whole"
    );
    app.stop();

    // each pair dropped on another core's window: the 6230's image with its NAND, and a phone of it runs
    for (n, (nor, nand)) in [(&file, &beside), (&snapped, &snapped_nand)].into_iter().enumerate() {
        let other = App::start(&d.join(format!("other-{n}")), &out);
        let (report, lib) = other.dropped(&[nor, nand]);
        assert_eq!(
            (&report["images"], &report["media"], &report["left_out"]),
            (&json!(1), &json!(1), &json!([])),
            "{test}: {report}"
        );
        let size = usize::try_from(std::fs::metadata(nand).unwrap().len()).unwrap();
        assert!(listed(&lib, nor, size), "{test}: {}", lib["images"]);
        other.runs(&lib, &nor.display().to_string(), "Back");
        eprintln!("{test}: {} and its NAND back, and running", nor.display());
        other.stop();
    }
}
