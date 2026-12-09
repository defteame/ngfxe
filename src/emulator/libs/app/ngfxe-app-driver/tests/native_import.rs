// SPDX-License-Identifier: MPL-2.0

//! An exported instance's zip taken back in by the desktop app's native core: a zip of *Export phone instance* (the
//! phone's folder under its name) dropped onto the window (the protocol's `drop`, by path) becomes that phone's folder
//! under the data folder's `phones/`, never over an existing one; a zip of no instance, or of several, is refused. A
//! skin folder with a `skin.toml` and no `skin.json` is refused like any unread schema. Files that would be images are
//! judged before the recent list takes them (`ngfxe_app_shell::intake`): a real image listed, a file no phone runs left
//! out with its line, a die cache's die judged, a phone folder's files taken as they come; entries already listed that
//! no phone runs are taken off at the next scan, once, with a notice, the file untouched. No firmware: the images are
//! synthetic (an identity block over a spin), the folders the test's own.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files and its clock"
)]

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_model::folder::PhoneRecord;
use ngfxe_app_model::options::{CameraChoice, MicSource, PhoneOptions};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_app_shell::native::folders::PhoneDir;
use ngfxe_app_shell::zip::Zip;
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

/// The next event `pick` takes, within `limit`.
fn next(rx: &Receiver<Value>, what: &str, limit: Duration, pick: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        match rx.recv_timeout(limit.saturating_sub(t.elapsed())) {
            Ok(e) if pick(&e) => return e,
            Ok(_) => {}
            Err(_) => panic!("{what}: nothing within {} s", limit.as_secs()),
        }
    }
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

/// A synthetic image a phone ngfxe runs takes: an RH-20's identity block over the spin image.
fn runnable() -> Vec<u8> {
    let mut img = mcu::spin(0x4000);
    mcu::stamp(&mut img, &["V 04.08\n23-09-26\nRH-20\n(test)"]);
    img
}

/// The files an import report left out, each `<name>: <why>`.
fn left_of(r: &Value) -> Vec<String> {
    r["left_out"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| format!("{}: {}", l["name"].as_str().unwrap(), l["why"].as_str().unwrap()))
        .collect()
}

/// The keys of the firmware images a library lists.
fn image_keys(lib: &Value) -> Vec<String> {
    lib["images"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["key"].as_str().unwrap().to_owned())
        .collect()
}

/// A zip of `files` (each its path in the archive and its bytes), as *Export phone instance* writes one.
fn zip_of(at: &Path, files: &[(&str, &[u8])]) {
    let mut z = Zip::new();
    for (name, bytes) in files {
        z.add(name, bytes, 1_790_000_000).unwrap();
    }
    std::fs::write(at, z.finish().unwrap()).unwrap();
}

#[test]
fn an_exported_instance_s_zip_dropped_on_the_window_comes_back_as_its_phone() {
    let scratch = TempDir::new("native-import").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let phones = roots.phones();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    next(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let report = |zip: &Path| {
        send(json!({ "type": "drop", "paths": [zip.display().to_string()] }));
        next(&rx, "the import's report", long, |e| e["type"] == "import_report")
    };

    // an exported instance: its folder under its name
    let memory = vec![0xA5_u8; 4096];
    let one = d.join("desk-phone.zip");
    zip_of(
        &one,
        &[
            ("desk-phone/media/upp.nor", &memory),
            ("desk-phone/rtc.txt", b"seconds=5\n"),
        ],
    );
    let r = report(&one);
    assert_eq!(r["phones"], 1, "{r}");
    assert_eq!(
        std::fs::read(phones.join("desk-phone").join("media").join("upp.nor")).unwrap(),
        memory
    );
    assert_eq!(
        std::fs::read(phones.join("desk-phone").join("rtc.txt")).unwrap(),
        b"seconds=5\n"
    );
    // the same again: kept already, never replaced
    std::fs::write(phones.join("desk-phone").join("rtc.txt"), b"seconds=9\n").unwrap();
    let left = left_of(&report(&one));
    assert!(
        left.iter().any(|l| l.contains("its phone instance is kept already")),
        "{left:?}"
    );
    assert_eq!(
        std::fs::read(phones.join("desk-phone").join("rtc.txt")).unwrap(),
        b"seconds=9\n"
    );

    // a zip of two instances, and one of none: refused, nothing taken in
    let two = d.join("two.zip");
    zip_of(&two, &[("a/media/upp.nor", &[1]), ("b/media/upp.nor", &[2])]);
    let left = left_of(&report(&two));
    assert!(
        left.iter().any(|l| l
            .ends_with(": 2 phone instances in one zip (a, b): an import takes one phone instance's zip at a time")),
        "{left:?}"
    );
    let none = d.join("pictures.zip");
    zip_of(&none, &[("pictures/a.png", b"png")]);
    let left = left_of(&report(&none));
    assert!(left.iter().any(|l| l.contains(": no phone instance in it")), "{left:?}");
    assert!(!phones.join("a").exists() && !phones.join("pictures").exists());

    // by what it holds, whatever its name (a browser's name for a download it was not told the name of): a phone's zip
    // is the phone; a zip of no phone is judged like any other file, never refused for its first bytes
    let made_up = d.join("3f2a9c1e-5b7d-4e08-9a61-0c4d2e8f7b13");
    zip_of(&made_up, &[("named-by-a-browser/media/upp.nor", &memory)]);
    let r = report(&made_up);
    assert_eq!(r["phones"], 1, "{r}");
    assert_eq!(
        std::fs::read(phones.join("named-by-a-browser").join("media").join("upp.nor")).unwrap(),
        memory
    );
    let pictures = d.join("pictures-of-no-phone");
    zip_of(&pictures, &[("pictures/a.png", b"png")]);
    let left = left_of(&report(&pictures));
    assert!(
        left.contains(&"pictures-of-no-phone: not a flash image".to_owned()),
        "{left:?}"
    );
    assert!(!phones.join("pictures").exists());

    core.stop();
}

/// What a phone from elsewhere may not bring, however its zip or folder spells the files: read back as this computer reads
/// them, over defaults that are open to all (the phone started last was).
#[test]
fn an_imported_phone_brings_no_port_no_device_and_no_path() {
    let scratch = TempDir::new("native-import-closed").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let phones = roots.phones();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    next(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let report = |at: &Path| {
        send(json!({ "type": "drop", "paths": [at.display().to_string()] }));
        next(&rx, "the import's report", long, |e| e["type"] == "import_report")
    };
    let open = PhoneOptions {
        fbus_tcp: "*:6000".into(),
        ir_tcp: "*:6001".into(),
        link_log: true,
        camera: CameraChoice::Live,
        camera_access: "allow".into(),
        mic_file: MicSource::Wav("\\\\host\\share\\a.wav".into()),
        mic_access: "allow".into(),
        ..PhoneOptions::default()
    };
    let theirs = open.to_toml();
    let closed = |name: &str| {
        let folder = PhoneDir::new(phones.join(name));
        // as a start does first
        folder.finish().unwrap();
        let o = folder.options(&open);
        assert_eq!(
            (o.fbus_tcp.as_str(), o.ir_tcp.as_str(), o.link_log),
            ("", "", false),
            "{name}"
        );
        assert_eq!((o.camera_access.as_str(), o.mic_access.as_str()), ("", ""), "{name}");
        assert!(o.camera != CameraChoice::Live && !o.mic_wav(), "{name}: {o:?}");
        assert!(
            !folder.path.join("prebuilt.tsv").exists(),
            "{name}: its list is made again"
        );
        let record = std::fs::read_to_string(folder.path.join("phone.toml")).unwrap();
        assert!(
            PhoneRecord::from_toml(&record).is_some_and(|r| r.imported),
            "{name}: {record}"
        );
    };
    for (i, (options, list)) in [
        ("options.toml", "prebuilt.tsv"),
        ("OPTIONS.TOML", "PREBUILT.TSV"),
        ("options.toml.", "prebuilt.tsv."),
        ("options.toml ", "prebuilt.tsv "),
        ("options.toml/x", "prebuilt.tsv/x"),
        ("nothing.txt", "nothing.tsv"),
    ]
    .into_iter()
    .enumerate()
    {
        let (name, zip) = (format!("zip-{i}"), d.join(format!("{i}.zip")));
        zip_of(
            &zip,
            &[
                (&format!("{name}/media/upp.nor"), &[0xA5; 4096]),
                (&format!("{name}/{options}"), theirs.as_bytes()),
                (&format!("{name}/options.toml.next.tmp"), theirs.as_bytes()),
                (
                    &format!("{name}/kept.commit"),
                    b"options.toml
",
                ),
                (
                    &format!("{name}/{list}"),
                    b"path	size	crc16
",
                ),
            ],
        );
        let r = report(&zip);
        // a name this computer cannot write is refused with its phone, and leaves nothing
        if r["phones"] == 1 {
            closed(&name);
        } else {
            assert!(!phones.join(&name).exists(), "{r}");
        }
    }
    assert!(phones.join("zip-0").exists() && phones.join("zip-1").exists() && phones.join("zip-5").exists());
    // a folder is the same
    let from = d.join("theirs").join("by-folder");
    std::fs::create_dir_all(from.join("media")).unwrap();
    std::fs::create_dir_all(from.join("prebuilt.tsv")).unwrap();
    std::fs::write(from.join("prebuilt.tsv").join("x"), b"x").unwrap();
    std::fs::write(from.join("media").join("upp.nor"), [0xA5; 4096]).unwrap();
    std::fs::write(from.join("options.toml"), &theirs).unwrap();
    // and a write of its state that was cut short, which names the options with it: finished first, never after
    std::fs::write(from.join("kept.commit"), "media/upp.nor\noptions.toml\n").unwrap();
    std::fs::write(from.join("options.toml.next.tmp"), &theirs).unwrap();
    std::fs::write(from.join("media").join("upp.nor.next.tmp"), [0x5A; 4096]).unwrap();
    assert_eq!(report(&from)["phones"], 1);
    closed("by-folder");
    let die = phones.join("by-folder").join("media").join("upp.nor");
    assert_eq!(std::fs::read(die).unwrap(), [0x5A; 4096], "its state is the newer one");
    core.stop();
}

/// An import that fails half way leaves no half of a phone, so the same phone can be taken in once it can be.
#[test]
fn an_import_that_fails_half_way_can_be_tried_again() {
    let scratch = TempDir::new("native-import-half").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let phones = roots.phones();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    next(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let report = |at: &Path| {
        send(json!({ "type": "drop", "paths": [at.display().to_string()] }));
        next(&rx, "the import's report", long, |e| e["type"] == "import_report")
    };
    let zip = d.join("mine.zip");
    // a file where the last one's folder would be: what stands in for a disk that fills up
    zip_of(
        &zip,
        &[
            ("mine/media/upp.nor", &[1; 64]),
            ("mine/snapshots", b"a file"),
            ("mine/snapshots/a.snap", b"x"),
        ],
    );
    let r = report(&zip);
    assert_eq!((&r["phones"], left_of(&r).len()), (&json!(0), 1), "{r}");
    assert!(!phones.join("mine").exists(), "nothing of it is left");
    zip_of(
        &zip,
        &[("mine/media/upp.nor", &[1; 64]), ("mine/snapshots/a.snap", b"x")],
    );
    let r = report(&zip);
    assert_eq!(r["phones"], 1, "{r}");
    core.stop();
}

/// A skin folder with a `skin.toml` and no `skin.json`, dropped on the window, is taken for a skin by the drop's route
/// and refused as any unread schema is, its manifest named; nothing is imported.
#[test]
fn a_first_schema_skin_folder_dropped_on_the_window_is_refused_in_the_schemas_words() {
    let scratch = TempDir::new("native-import-old-skin").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let skins = roots.skins();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    next(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let old = d.join("old-skin");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("skin.toml"), "schema = \"ngfxe.skin/1\"\n").unwrap();
    send(json!({ "type": "drop", "paths": [old.display().to_string()] }));
    let report = next(&rx, "the install's report", long, |e| e["type"] == "import_report");
    let left = left_of(&report);
    assert!(
        left.iter()
            .any(|l| l.contains("made for an older ngfxe (`ngfxe.skin/1`). This version reads `ngfxe.skin/5` only.")),
        "{left:?}"
    );
    assert!(!skins.join("old-skin").exists(), "nothing installed");
    core.stop();
}

/// Files dropped on the window that would be images are judged before the recent list takes them: a real image listed
/// by path; a file no phone runs, and a die cache's die no phone runs (with its stamp), left out, a line each; a die
/// cache's real die listed; a phone folder's files, none an image, taken as they come.
#[test]
fn files_dropped_on_the_window_are_judged_before_the_list_takes_them() {
    let scratch = TempDir::new("native-import-judged").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let phones = roots.phones();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    next(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });

    // loose files: an image a phone runs, and a file of an image's name that is none
    let mine = d.join("mine.nor");
    std::fs::write(&mine, runnable()).unwrap();
    let notes = d.join("notes.bin");
    std::fs::write(&notes, "notes, not a phone's flash\n".repeat(100)).unwrap();
    // a die cache: one build's die a phone runs, another's none does, each with its stamp
    let cache = d.join("cache");
    for (build, die) in [("good-0100", runnable()), ("junk-0100", vec![0x5A; 0x4000])] {
        let rev = cache.join(build).join("r1");
        std::fs::create_dir_all(&rev).unwrap();
        std::fs::write(rev.join("final.nor"), die).unwrap();
        std::fs::write(rev.join("stamp.json"), format!("{{\"build\":\"{build}\"}}")).unwrap();
    }
    // a phone folder: its die and its clock, neither judged
    let folder = d.join("carried");
    std::fs::create_dir_all(folder.join("media")).unwrap();
    std::fs::write(folder.join("media").join("upp.nor"), vec![0xA5; 4096]).unwrap();
    std::fs::write(folder.join("rtc.txt"), b"seconds=5\n").unwrap();

    let paths: Vec<String> = [&mine, &notes, &cache, &folder]
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    send(json!({ "type": "drop", "paths": paths }));
    let (_, r) = until(&rx, "the import's report", long, |e| e["type"] == "import_report");
    // the image and the cache's good die listed, the phone folder kept
    assert_eq!((&r["images"], &r["phones"]), (&json!(2), &json!(1)), "{r}");
    let left = left_of(&r);
    assert!(left.contains(&"notes.bin: not a flash image".to_owned()), "{left:?}");
    // a folder's file named by its path in the folder dropped
    assert!(
        left.contains(&"cache/junk-0100/r1/final.nor: not a flash image".to_owned()),
        "{left:?}"
    );
    assert_eq!(
        std::fs::read(phones.join("carried").join("rtc.txt")).unwrap(),
        b"seconds=5\n"
    );
    // the list: the image and the real die, nothing of the others
    let lib = next(&rx, "the library after the import", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let keys = image_keys(&lib);
    let good = cache
        .join("good-0100")
        .join("r1")
        .join("final.nor")
        .display()
        .to_string();
    let junk = cache
        .join("junk-0100")
        .join("r1")
        .join("final.nor")
        .display()
        .to_string();
    assert!(
        keys.contains(&mine.display().to_string()) && keys.contains(&good),
        "{keys:?}"
    );
    assert!(
        !keys.contains(&notes.display().to_string()) && !keys.contains(&junk),
        "{keys:?}"
    );
    // the files the person gave are where they were
    assert!(notes.is_file() && mine.is_file());
    core.stop();
}

/// Entries the recent list held before imports were judged, that no phone runs, are taken off at the next scan, the
/// file untouched, with one notice naming them; a file the scan could not read stays listed; a second scan reports
/// nothing.
#[test]
fn the_list_s_files_no_phone_runs_go_at_the_next_scan_once() {
    let scratch = TempDir::new("native-import-clean").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let jar = d.join("Poly3D.jar");
    let mut bytes = b"PK\x03\x04".to_vec();
    bytes.extend(std::iter::repeat_n(0x5A, 27_000));
    std::fs::write(&jar, &bytes).unwrap();
    let mine = d.join("mine.nor");
    std::fs::write(&mine, runnable()).unwrap();
    let gone = d.join("gone.nor");
    let recent = [&jar, &mine, &gone].map(|p| p.display().to_string());
    let gui = roots.gui_toml();
    std::fs::write(&gui, format!("recent = {recent:?}\n")).unwrap();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    let (said, lib) = until(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let notices: Vec<&Value> = said.iter().filter(|e| e["type"] == "notice").collect();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0]["text"],
        "Took 1 file no phone can run off the list: Poly3D.jar. The file itself is untouched."
    );
    let keys = image_keys(&lib);
    assert!(!keys.contains(&recent[0]), "{keys:?}");
    assert!(
        keys.contains(&recent[1]) && keys.contains(&recent[2]),
        "the image, and the file not read: {keys:?}"
    );
    let kept = std::fs::read_to_string(&gui).unwrap();
    assert!(
        !kept.contains("Poly3D.jar") && kept.contains("mine.nor") && kept.contains("gone.nor"),
        "{kept}"
    );
    assert_eq!(std::fs::read(&jar).unwrap(), bytes, "the file itself untouched");
    // a second scan: nothing to say
    send(json!({ "type": "refresh" }));
    let (said, _) = until(&rx, "the library again", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    assert!(said.iter().all(|e| e["type"] != "notice"), "{said:?}");
    core.stop();
}
