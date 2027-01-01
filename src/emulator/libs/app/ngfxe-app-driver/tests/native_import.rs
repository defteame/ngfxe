// SPDX-License-Identifier: MPL-2.0

//! An exported instance's zip taken back in by the desktop app's native core: a zip of *Export phone instance* (the
//! phone's folder under its name) dropped onto the window (the protocol's `drop`, by path) becomes that phone's folder
//! under the data folder's `phones/`, never over an existing one; a zip of no instance, or of several, is refused. A
//! skin folder with a `skin.toml` and no `skin.json` is refused like any unread schema. Files that would be images are
//! judged before the recent list takes them (`ngfxe_app_shell::intake`): a real image listed, a file no phone runs left
//! out with its line, a die cache's die judged, a phone folder's files taken as they come; entries already listed that
//! no phone runs are taken off at the next scan, once, with a notice, the file untouched. A read-only file goes out,
//! comes in and is duplicated as any other. No firmware: the images are synthetic (an identity block over a spin), the
//! folders the test's own.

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
    // and a file that is no skin, or too large for one, by its own name alone: where it lies is the app's own copy on a
    // phone
    let none = d.join("mine.ngfxe-skin");
    for size in [7, ngfxe_skin::v5::MAX_PACKAGE_BYTES as u64 + 1] {
        std::fs::File::create(&none).unwrap().set_len(size).unwrap();
        send(json!({ "type": "drop", "paths": [none.display().to_string()] }));
        let report = next(&rx, "the file's report", long, |e| e["type"] == "import_report");
        let left = left_of(&report);
        assert!(
            left.len() == 1 && left[0].starts_with("mine.ngfxe-skin: ") && !left[0].contains("native-import"),
            "{size} bytes: {left:?}"
        );
    }
    core.stop();
}

/// Files dropped on the window that would be images are judged before the recent list takes them: a real image listed
/// by path, a NAND beside it left there unjudged; a file no phone runs, and a die cache's die no phone runs (with its
/// stamp), left out, a line each; a die cache's real die listed; a phone folder's files, none an image, taken as they
/// come.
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
    // a NAND picked beside its image (the 6230's): never judged on its own, left beside it
    let nand = d.join("mine.nand");
    std::fs::write(&nand, vec![0xFF_u8; 0x2000]).unwrap();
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

    let paths: Vec<String> = [&mine, &nand, &notes, &cache, &folder]
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    send(json!({ "type": "drop", "paths": paths }));
    let (_, r) = until(&rx, "the import's report", long, |e| e["type"] == "import_report");
    // the image and the cache's good die listed, the phone folder kept
    assert_eq!((&r["images"], &r["phones"]), (&json!(2), &json!(1)), "{r}");
    let left = left_of(&r);
    assert!(left.contains(&"notes.bin: not a flash image".to_owned()), "{left:?}");
    assert!(!left.iter().any(|l| l.starts_with("mine.nand")), "{left:?}");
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
        !keys.contains(&notes.display().to_string())
            && !keys.contains(&junk)
            && !keys.contains(&nand.display().to_string()),
        "{keys:?}"
    );
    // the files the person gave are where they were
    assert!(notes.is_file() && mine.is_file() && nand.is_file());
    core.stop();
}

/// An image picked alone with a NAND lying beside it on disk: the NAND is told as kept (a session reads it from there),
/// and nothing is said of it. The same file picked again is one image still, said plainly and not counted again. The
/// image's card names the NAND by its size while it lies there, and none once it is gone.
#[test]
fn a_nand_beside_its_image_is_kept_and_the_same_file_again_is_said_so() {
    let scratch = TempDir::new("native-import-beside").expect("a scratch directory");
    let d = scratch.path();
    let roots = Roots::under(&d.join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    let (tx, rx) = channel();
    let core = NativeCore::start(Options::new(roots, false), Arc::new(Tap(Mutex::new(tx)))).unwrap();
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let long = Duration::from_secs(120);
    send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
    next(&rx, "the library", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    let mine = d.join("mine.nor");
    std::fs::write(&mine, runnable()).unwrap();
    std::fs::write(d.join("mine.nand"), vec![0xFF_u8; 0x2000]).unwrap();
    let pick = || send(json!({ "type": "drop", "paths": [mine.display().to_string()] }));
    pick();
    let (_, r) = until(&rx, "the import's report", long, |e| e["type"] == "import_report");
    assert_eq!(
        (&r["images"], &r["media"], &r["notes"]),
        (&json!(1), &json!(1), &json!([])),
        "{r}"
    );
    assert!(left_of(&r).is_empty(), "{r}");
    // the same file again: one image, said so
    pick();
    let (_, r) = until(&rx, "the second import's report", long, |e| {
        e["type"] == "import_report"
    });
    assert_eq!(
        (&r["images"], &r["notes"]),
        (&json!(0), &json!(["mine.nor was already imported"])),
        "{r}"
    );
    let lib = next(&rx, "the library after the imports", long, |e| {
        e["type"] == "library" && e["busy"] == false
    });
    assert_eq!(image_keys(&lib), [mine.display().to_string()], "{lib}");
    // its card says what lies beside it, by its size: the row says both flash memories, and their size together
    assert_eq!(lib["images"][0]["media"], json!(0x2000), "{lib}");
    // the NAND gone: the image alone, its card naming none
    std::fs::remove_file(d.join("mine.nand")).unwrap();
    send(json!({ "type": "refresh" }));
    let lib = next(&rx, "the library without the NAND", long, |e| {
        e["type"] == "library" && e["busy"] == false && e["images"][0].get("media").is_none()
    });
    assert_eq!(image_keys(&lib), [mine.display().to_string()], "{lib}");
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

/// A synthetic TIKU image (`ngfxe_testkit::synth::tiku`: the header's marks over seeded noise, no firmware) whose
/// identity block names the 6230 (RH-12) as its builds spell the field (`RH12_-`): the image of a model a build without
/// its family leaves out, for the test of that build alone.
#[cfg(not(feature = "tiku"))]
fn tiku_6230() -> Vec<u8> {
    use ngfxe_testkit::synth::tiku::{TikuSpec, image};
    let mut img = image(&TikuSpec::typical(7));
    let block = b"V 05.50\n17-10-05\nRH12_-\n(test)\0";
    img[0x8000..0x8000 + block.len()].copy_from_slice(block);
    img
}

/// A NAND picked with its NOR, the NOR left out (the 6230's, its family not in this build), is left out with it for the
/// same reason: the report names both files, nothing taken in.
#[cfg(not(feature = "tiku"))]
#[test]
fn a_nand_picked_with_an_image_left_out_is_left_out_with_it() {
    let scratch = TempDir::new("native-import-held-back").expect("a scratch directory");
    let d = scratch.path();
    let (core, rx, _) = core_over(&d.join("data"), Arc::new(ngfxe_app_shell::native::dialogs::NoDialogs));
    let (nor, nand) = (d.join("final.nor"), d.join("final.nand"));
    std::fs::write(&nor, tiku_6230()).unwrap();
    std::fs::write(&nand, vec![0xFF_u8; 0x2000]).unwrap();
    core.post(
        json!({ "protocol": PROTOCOL, "command": { "type": "drop", "paths": [nor.display().to_string(), nand.display().to_string()] } })
            .to_string(),
    );
    let (_, r) = until(&rx, "the import's report", Duration::from_secs(120), |e| {
        e["type"] == "import_report"
    });
    let why = "This is the Nokia 6230's flash image (RH-12). The 6230 isn't available in this version of ngfxe yet.";
    assert_eq!(
        (&r["images"], left_of(&r)),
        (
            &json!(0),
            vec![format!("final.nor: {why}"), format!("final.nand: {why}")]
        ),
        "{r}"
    );
    core.stop();
}

/// Every dialog answered with the one file `0` (a save dialog's).
struct SaveTo(std::path::PathBuf);

impl ngfxe_app_shell::native::dialogs::Dialogs for SaveTo {
    fn ask(&self, _: &ngfxe_app_shell::native::dialogs::Ask) -> Vec<std::path::PathBuf> {
        vec![self.0.clone()]
    }
}

/// A native core over `root` (its dialogs `dialogs`), its library listed: the core, its events and the library.
fn core_over(
    root: &Path,
    dialogs: Arc<dyn ngfxe_app_shell::native::dialogs::Dialogs>,
) -> (NativeCore, Receiver<Value>, Value) {
    let roots = Roots::under(root);
    std::fs::create_dir_all(&roots.config).unwrap();
    let (tx, rx) = channel();
    let options = Options {
        dialogs,
        ..Options::new(roots, false)
    };
    let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
    core.post(json!({ "protocol": PROTOCOL, "command": { "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" } }).to_string());
    let lib = next(&rx, "the library", Duration::from_secs(120), |e| {
        e["type"] == "library" && e["busy"] == false
    });
    (core, rx, lib)
}

/// A read-only file at `path` that holds `bytes`, and its permissions before that.
fn read_only(path: &Path, bytes: &[u8]) -> std::fs::Permissions {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    let was = std::fs::metadata(path).unwrap().permissions();
    let mut now = was.clone();
    now.set_readonly(true);
    std::fs::set_permissions(path, now).unwrap();
    was
}

/// `new` is a copy of the read-only file `old` that can be written, and `old` is as it was; `was`: its permissions before,
/// which it gets back.
fn copied(new: &Path, old: &Path, was: std::fs::Permissions) {
    let read_only = |at: &Path| std::fs::metadata(at).unwrap().permissions().readonly();
    assert_eq!(std::fs::read(new).unwrap(), std::fs::read(old).unwrap());
    assert_eq!((read_only(new), read_only(old)), (false, true), "{}", new.display());
    std::fs::set_permissions(old, was).unwrap();
}

/// The answer to `command`: the next event of the kind `kind`, a failure told.
fn answer(core: &NativeCore, rx: &Receiver<Value>, command: &Value, kind: &str) -> Value {
    core.post(json!({ "protocol": PROTOCOL, "command": command }).to_string());
    let e = next(rx, kind, Duration::from_secs(120), |e| {
        e["type"] == kind || e["type"] == "failed"
    });
    assert_eq!(e["type"], kind, "{command}: {e}");
    e
}

#[test]
fn a_read_only_image_is_exported_with_the_medium_beside_it() {
    let scratch = TempDir::new("native-export-read-only").expect("a scratch directory");
    let d = scratch.path();
    let out = d.join("out").join("mine.nor");
    let (core, rx, _) = core_over(&d.join("desk"), Arc::new(SaveTo(out.clone())));
    let (image, nand) = (d.join("mine.bin"), d.join("mine.nand"));
    let were = (read_only(&image, &runnable()), read_only(&nand, &[0x5A; 0x2000]));
    let key = image.display().to_string();
    let r = answer(&core, &rx, &json!({ "type": "drop", "paths": [key] }), "import_report");
    assert_eq!((&r["images"], &r["media"]), (&json!(1), &json!(1)), "{r}");
    next(&rx, "the library with the image", Duration::from_secs(120), |e| {
        e["type"] == "library" && e["busy"] == false && image_keys(e).contains(&key)
    });
    let export = json!({ "type": "export_image", "key": key, "name": "mine.nor" });
    answer(&core, &rx, &export, "saved");
    core.stop();
    copied(&out, &image, were.0);
    copied(&out.with_extension("nand"), &nand, were.1);
}

#[test]
fn a_phone_s_folder_with_a_read_only_file_is_taken_in() {
    let scratch = TempDir::new("native-import-read-only").expect("a scratch directory");
    let d = scratch.path();
    let (core, rx, _) = core_over(&d.join("desk"), Arc::new(ngfxe_app_shell::native::dialogs::NoDialogs));
    let from = d.join("theirs").join("desk-phone");
    let memory = Path::new("media").join("upp.nor");
    let was = read_only(&from.join(&memory), &[0xA5; 4096]);
    let r = answer(
        &core,
        &rx,
        &json!({ "type": "drop", "paths": [from.display().to_string()] }),
        "import_report",
    );
    assert_eq!((&r["phones"], left_of(&r)), (&json!(1), Vec::<String>::new()), "{r}");
    core.stop();
    let mine = Roots::under(&d.join("desk")).phones().join("desk-phone");
    copied(&mine.join(&memory), &from.join(&memory), was);
}

#[test]
fn a_phone_with_a_read_only_file_is_duplicated() {
    let scratch = TempDir::new("native-copy-read-only").expect("a scratch directory");
    let root = scratch.path().join("desk");
    let phones = Roots::under(&root).phones();
    let memory = Path::new("media").join("upp.nor");
    let mine = phones.join("desk-phone").join(&memory);
    let was = read_only(&mine, &[0xA5; 4096]);
    let (core, rx, _) = core_over(&root, Arc::new(ngfxe_app_shell::native::dialogs::NoDialogs));
    let copy = json!({ "type": "copy_phone", "key": "phone:desk-phone", "name": "Second" });
    let made = answer(&core, &rx, &copy, "made");
    core.stop();
    let second = made["key"]
        .as_str()
        .and_then(|k| k.strip_prefix("phone:"))
        .expect("its key");
    copied(&phones.join(second).join(&memory), &mine, was);
}

/// A phone that never ran, exported, comes back on a computer without its flash image, and starts and runs: its zip
/// carries the memory it would start with (its image laid as its first die on the board's NOR, and the medium lying
/// beside its image, a 6230's NAND, beside that die), so the import takes it as any other instance.
#[test]
fn a_phone_that_never_ran_exported_comes_back_without_its_image_and_runs() {
    let scratch = TempDir::new("native-import-never-ran").expect("a scratch directory");
    let d = scratch.path();
    let long = Duration::from_secs(120);
    let zip = d.join("out").join("mine.zip");
    // the first computer: its image, a phone made of it and never started, exported
    let (core, rx, _) = core_over(&d.join("one"), Arc::new(SaveTo(zip.clone())));
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    let mine = d.join("mine.bin");
    std::fs::write(&mine, runnable()).unwrap();
    // a medium beside it, as a 6230's NAND lies beside its NOR
    let nand: Vec<u8> = (0..=250_u8).cycle().take(0x2000).collect();
    std::fs::write(d.join("mine.nand"), &nand).unwrap();
    send(json!({ "type": "drop", "paths": [mine.display().to_string()] }));
    let (_, r) = until(&rx, "the image's import", long, |e| e["type"] == "import_report");
    assert_eq!(
        (&r["images"], &r["media"], left_of(&r)),
        (&json!(1), &json!(1), Vec::<String>::new()),
        "{r}"
    );
    // made once the scan that follows the import lists it
    let image = mine.display().to_string();
    let lib = next(&rx, "the library with the image", long, |e| {
        e["type"] == "library" && e["busy"] == false && image_keys(e).contains(&image)
    });
    let defaults = lib["defaults"].clone();
    send(json!({ "type": "make_phone", "image": image, "name": "Mine", "options": defaults, "dsp": "hle" }));
    let (_, made) = until(&rx, "the phone made", long, |e| {
        e["type"] == "made" || e["type"] == "failed"
    });
    let key = made["key"].as_str().unwrap_or_else(|| panic!("{made}")).to_owned();
    send(json!({ "type": "export", "key": key }));
    let (_, saved) = until(&rx, "the zip written", long, |e| {
        e["type"] == "saved" || e["type"] == "failed"
    });
    assert_eq!(saved["type"], "saved", "{saved}");
    core.stop();
    // its memory in the zip: the image at the start of the board's NOR
    let files = ngfxe_app_shell::zip::read(&std::fs::read(&zip).unwrap()).unwrap();
    let nor = files
        .iter()
        .find(|(n, _)| n.ends_with("/media/upp.nor"))
        .unwrap_or_else(|| panic!("no memory in {:?}", files.iter().map(|(n, _)| n).collect::<Vec<_>>()));
    assert_eq!(nor.1.len(), 16 << 20);
    assert_eq!(nor.1.get(..runnable().len()), Some(&runnable()[..]));
    // and the medium beside its image, beside its memory, as it is
    let beside = files
        .iter()
        .find(|(n, _)| n.ends_with("/media/upp.nand"))
        .map(|(_, b)| b);
    assert_eq!(beside, Some(&nand), "the NAND beside its image");
    // another computer, with no image of it: the zip dropped is taken in, and the phone starts and runs
    let (core, rx, _) = core_over(&d.join("two"), Arc::new(ngfxe_app_shell::native::dialogs::NoDialogs));
    let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    send(json!({ "type": "drop", "paths": [zip.display().to_string()] }));
    let (_, r) = until(&rx, "the zip's import", long, |e| e["type"] == "import_report");
    assert_eq!((&r["phones"], left_of(&r)), (&json!(1), Vec::<String>::new()), "{r}");
    let lib = next(&rx, "the library with the phone", long, |e| {
        e["type"] == "library" && e["busy"] == false && e["phones"].as_array().is_some_and(|p| !p.is_empty())
    });
    let phone = lib["phones"][0]["key"].as_str().expect("its key").to_owned();
    send(json!({ "type": "open", "key": phone, "options": lib["defaults"], "from": "kept", "dsp": "hle" }));
    next(&rx, "the phone running", long, |e| {
        e["type"] == "state" && e["state"] == "running"
    });
    next(&rx, "the phone's steps", long, |e| {
        e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= 1_000)
    });
    core.stop();
}
