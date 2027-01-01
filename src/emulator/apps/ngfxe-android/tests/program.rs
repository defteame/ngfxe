// SPDX-License-Identifier: MPL-2.0

//! The app's program over a real core with no phone: one core at a time and each for its own page, what the core says
//! in the form the page's transport takes, the app out of sight and back.

#![allow(clippy::disallowed_methods, reason = "a trial: its files")]

use std::io::{PipeReader, PipeWriter};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ngfxe_android::{Program, Sensors, Shell, Start};
use ngfxe_app_driver::native::Roots;
use ngfxe_app_driver::native::devices::LiveDevice;
use ngfxe_app_driver::native::files_helper::serve_over;
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
use serde_json::Value;

/// What the shell was told: the page, the message, whether as bytes.
type Told = (i32, Value, bool);

struct Hears(Mutex<Sender<Told>>, Mutex<Sender<Asked>>);

/// What else the shell was asked for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    /// A place for a file, by the question's number, with the name proposed.
    Place(i32, String),
    /// What the core wrote at this path brought to the person's place.
    Written(PathBuf),
    /// The process of the files helper of this number ended.
    HelpOver(i32),
}

impl Hears {
    fn tell(&self, page: i32, message: &[u8], bytes: bool) {
        let v: Value = serde_json::from_slice(message).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send((page, v["event"].clone(), bytes));
    }
}

impl Shell for Hears {
    fn event(&self, page: i32, envelope: &str) {
        self.tell(page, envelope.as_bytes(), false);
    }
    fn bytes(&self, page: i32, message: &[u8]) {
        self.tell(page, message, true);
    }
    fn picture(&self, _page: i32) {
        panic!("no phone, no picture");
    }
    fn ask(&self, id: i32, what: &str, name: &str) {
        assert_eq!(what, "save");
        let _ = self.1.lock().unwrap().send(Asked::Place(id, name.to_owned()));
    }
    fn written(&self, path: &Path) -> Result<String, String> {
        let _ = self.1.lock().unwrap().send(Asked::Written(path.to_owned()));
        Ok(format!("Download/{}", path.file_name().unwrap().display()))
    }
    /// A thread in the place of a process.
    fn help(&self, _number: i32, asks: PipeReader, answers: PipeWriter) -> Result<(), String> {
        std::thread::spawn(move || serve_over(asks, answers));
        Ok(())
    }
    fn help_over(&self, number: i32) {
        let _ = self.1.lock().unwrap().send(Asked::HelpOver(number));
    }
    fn dropped(&self, path: &Path) {
        panic!("{}: every place is used", path.display());
    }
    /// The page's own skins are the assets'.
    fn page_file(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(assets().join(path.strip_prefix('/')?)).ok()
    }
    fn update(&self, status: &str) {
        // a build for no release asks nobody
        assert!(status.contains(r#""phase":{"state":"off"}"#), "{status}");
    }
    fn browse(&self, url: &str) -> Result<(), String> {
        panic!("{url}: nothing is opened");
    }
    fn making(&self, image: &str, _stage: &str, _done: i32, _of: i32) {
        panic!("{image}: nothing is made");
    }
    fn made(&self, image: &str, _how: Option<Result<(), &str>>) {
        panic!("{image}: nothing was made");
    }
    fn open(&self, folder: &Path) {
        panic!("{}: no folder is looked at", folder.display());
    }
    fn shot(&self, name: &str, _png: &[u8]) -> Result<String, String> {
        panic!("{name}: no phone, no screenshot");
    }
}

/// A device with one camera, which is listed and never opened: no phone wants it here.
struct Unused;

impl Sensors for Unused {
    fn cameras(&self) -> Result<Vec<String>, String> {
        Ok(vec!["Back camera".to_owned()])
    }
    fn open(&self, _id: i32, name: &str, _want: (u32, u32)) {
        panic!("{name}: no phone, no camera");
    }
    fn want(&self, _id: i32) {
        panic!("no phone, no picture");
    }
    fn close(&self, _id: i32) {
        panic!("nothing is open");
    }
    fn allowed(&self, _device: LiveDevice) -> bool {
        panic!("nobody wants to know");
    }
    fn ask(&self, _device: LiveDevice) -> bool {
        panic!("nobody is asked");
    }
}

fn program() -> (Program, Receiver<Told>) {
    let (p, rx, _) = asking();
    (p, rx)
}

fn asking() -> (Program, Receiver<Told>, Receiver<Asked>) {
    let ((tx, rx), (ask, asked)) = (channel(), channel());
    (
        Program::new(Arc::new(Hears(Mutex::new(tx), Mutex::new(ask))), Arc::new(Unused)),
        rx,
        asked,
    )
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../modules/ngfxe-assets")
}

fn start(folder: &Path) -> Start {
    Start {
        files: folder.to_path_buf(),
        sounds: assets().join("sounds"),
        image: None,
        sound: false,
    }
}

fn hello() -> String {
    format!(
        r#"{{"protocol":{PROTOCOL},"command":{{"type":"hello","protocol":{PROTOCOL},"macos":false,"store":"auto","links":""}}}}"#
    )
}

fn heard(rx: &Receiver<Told>, what: &str) -> Told {
    loop {
        let t = rx.recv_timeout(Duration::from_secs(60)).expect(what);
        if t.1["type"] == what {
            return t;
        }
    }
}

#[test]
fn each_page_has_a_core_of_its_own_and_only_the_last_one_runs() {
    let scratch = TempDir::new("android-program").expect("a scratch directory");
    let (p, rx) = program();
    // no core yet: nothing to say, nothing to keep
    p.post(1, hello());
    assert!(p.picture(1).is_none() && p.leave(Duration::ZERO));
    p.back();

    p.start(1, &start(scratch.path())).expect("a core for the first page");
    p.post(1, hello());
    let (page, ready, _) = heard(&rx, "ready");
    assert_eq!(page, 1);
    assert!(
        ready["host"].as_str().is_some_and(|h| h.contains("Android app")),
        "{ready}"
    );

    p.start(2, &start(scratch.path())).expect("a core for the second page");
    // the first page is gone: what it still says reaches no core, and nothing comes for it any more
    p.post(1, hello());
    p.post(2, hello());
    let rest: Vec<Told> = std::iter::from_fn(|| Some(rx.recv_timeout(Duration::from_secs(60)).expect("ready")))
        .take_while(|t| t.1["type"] != "ready")
        .collect();
    let second = rest.iter().position(|t| t.0 == 2).unwrap_or(rest.len());
    assert!(
        rest[second..].iter().all(|t| t.0 == 2),
        "a word for a page that is gone: {rest:?}"
    );
    p.stop();
    p.stop();
}

#[test]
fn the_apps_registry_is_ngfxes_and_off_until_a_person_turns_it_on() {
    let scratch = TempDir::new("android-registry").expect("a scratch directory");
    let (p, rx) = program();
    p.start(1, &start(scratch.path())).expect("a core");
    p.post(1, hello());
    let ready = heard(&rx, "ready").1;
    let offers = ready["capabilities"].as_array().expect("what the host offers");
    assert!(
        ["premade", "image_server"]
            .iter()
            .all(|c| offers.contains(&(*c).into())),
        "the page asks the core for its own registries: {ready}"
    );
    p.post(
        1,
        format!(r#"{{"protocol":{PROTOCOL},"command":{{"type":"catalog","server":""}}}}"#),
    );
    let offer = heard(&rx, "catalog").1;
    let kept = offer["registries"].as_array().expect("the registries");
    assert_eq!(kept.len(), 1, "{offer}");
    assert_eq!(
        (
            &kept[0]["url"],
            &kept[0]["ngfxe"],
            &kept[0]["enabled"],
            &offer["banner"]
        ),
        (
            &"https://files.ngfxe.com/registry.json".into(),
            &true.into(),
            &false.into(),
            &true.into()
        ),
        "{offer}"
    );
    p.stop();
}

/// A firmware file is unpacked in the app's cache, beside its files, and nothing of it stays there; what an earlier run
/// of the app left goes at the start.
#[test]
fn a_firmware_file_is_unpacked_in_the_apps_cache_and_nothing_stays() {
    let scratch = TempDir::new("android-unpacking").expect("a scratch directory");
    let (files, unpacking) = (scratch.path().join("files"), scratch.path().join("cache/unpacking"));
    std::fs::create_dir_all(&files).unwrap();
    std::fs::create_dir_all(&unpacking).unwrap();
    std::fs::write(unpacking.join("77-0"), b"left by an app that was ended").unwrap();
    let (p, rx) = program();
    p.start(1, &start(&files)).expect("a core");
    assert!(!unpacking.exists(), "the start clears it");
    p.post(1, hello());
    heard(&rx, "ready");
    // no installer, though it begins as one; large enough to be worth a file
    let file = scratch.path().join("setup.exe");
    std::fs::write(&file, [b"MZ".to_vec(), vec![0; 2 << 20]].concat()).unwrap();
    let command = serde_json::json!({ "type": "firmware_files", "paths": [file] });
    p.post(
        1,
        serde_json::json!({ "protocol": PROTOCOL, "command": command }).to_string(),
    );
    let read = heard(&rx, "firmware_files").1;
    assert_eq!(read["files"][0]["name"], "setup.exe", "{read}");
    assert_eq!(std::fs::read_dir(&unpacking).expect("unpacked there").count(), 0);
    p.stop();
}

/// The copy is made of the page's files, which the shell gives: a phone's built-in skin is duplicated in the app too.
#[test]
fn a_built_in_skin_is_duplicated_from_the_pages_files() {
    let scratch = TempDir::new("android-skin").expect("a scratch directory");
    let (p, rx) = program();
    p.start(1, &start(scratch.path())).expect("a core");
    p.post(1, hello());
    heard(&rx, "ready");
    let copy = r#"{"type":"skin_duplicate","from":"rh-18","id":"my-copy","title":"My copy"}"#;
    p.post(1, format!(r#"{{"protocol":{PROTOCOL},"command":{copy}}}"#));
    let made = loop {
        let v = rx.recv_timeout(Duration::from_secs(60)).expect("an answer").1;
        if v["type"] == "skin_saved" || v["type"] == "failed" {
            break v;
        }
    };
    assert_eq!(
        (&made["type"], &made["package"]),
        (&"skin_saved".into(), &"my-copy".into()),
        "{made}"
    );
    p.stop();
}

#[test]
fn a_core_that_starts_out_of_sight_waits_until_the_app_is_back() {
    let scratch = TempDir::new("android-away").expect("a scratch directory");
    let (p, rx) = program();
    assert!(p.leave(Duration::from_millis(1500)));
    p.start(1, &start(scratch.path())).expect("a core");
    p.post(1, hello());
    // what it says of itself as it starts may come, an answer may not
    while let Ok(t) = rx.recv_timeout(Duration::from_millis(500)) {
        assert_ne!(t.1["type"], "ready", "nothing is done out of sight");
    }
    p.back();
    heard(&rx, "ready");
    // and once more, with the core there
    assert!(p.leave(Duration::from_millis(1500)), "no phone runs: kept at once");
    p.back();
    p.post(
        1,
        format!(r#"{{"protocol":{PROTOCOL},"command":{{"type":"refresh"}}}}"#),
    );
    heard(&rx, "library");
    p.stop();
}

/// A phone's files read by a helper that the shell gives a process to, one of them saved where the person said, and the
/// helper's process ended with its need.
#[test]
fn a_phones_files_are_read_in_a_process_the_shell_gives_and_saved_where_the_person_says() {
    const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";
    let scratch = TempDir::new("android-files").expect("a scratch directory");
    let media = Roots::under(scratch.path()).phones().join("desk/media");
    std::fs::create_dir_all(&media).unwrap();
    let spec = PhoneSpec {
        files: vec![FileSpec::new("Gallery/Graphics/a.gif", 0x2_0005, GIF)],
        ..PhoneSpec::default()
    };
    std::fs::write(media.join("upp.nor"), phone(&spec).die).unwrap();
    let (p, rx, asked) = asking();
    p.start(1, &start(scratch.path())).expect("a core");
    let post = |command: Value| {
        p.post(
            1,
            serde_json::json!({ "protocol": PROTOCOL, "command": command }).to_string(),
        )
    };
    p.post(1, hello());
    while heard(&rx, "library").1["busy"] != false {}

    post(serde_json::json!({ "type": "open_files", "key": "phone:desk" }));
    let listed = loop {
        let v = heard(&rx, "files").1;
        if v["state"] == "ready" {
            break v;
        }
        assert_eq!(v["state"], "reading", "{v}");
    };
    let id = &listed["files"][0]["id"];
    post(serde_json::json!({ "type": "save_files", "key": "phone:desk", "ids": [id] }));
    let next = || asked.recv_timeout(Duration::from_secs(60)).expect("a word");
    let Asked::Place(question, name) = next() else {
        panic!("the person is asked first")
    };
    assert_eq!(name, "a.gif");
    let at = scratch.path().join("out").join(&name);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    p.answered(question, &at.display().to_string());
    let saved = heard(&rx, "files_saved").1;
    assert_eq!(
        (&saved["files"], &saved["path"]),
        (&1.into(), &"Download/a.gif".into()),
        "{saved}"
    );
    assert_eq!(next(), Asked::Written(at.clone()));
    assert_eq!(std::fs::read(&at).unwrap(), GIF);

    post(serde_json::json!({ "type": "close_files", "key": "phone:desk" }));
    assert_eq!(next(), Asked::HelpOver(1));
    p.stop();
}

#[test]
fn the_page_hears_of_updates_from_the_first_core_on() {
    let scratch = TempDir::new("android-updates").expect("a scratch directory");
    let (p, _rx) = program();
    assert_eq!(p.updates("").as_deref(), Ok("null"), "no core yet, no folder");
    p.start(1, &start(scratch.path())).expect("a core");
    let stand: Value = serde_json::from_str(&p.updates("").expect("how they stand")).expect("JSON");
    assert_eq!((&stand["check"], &stand["current"]), (&true.into(), &Value::Null));
    let off = p.updates(r#"{"do":"check","on":false}"#).expect("turned off");
    assert!(off.contains(r#""check":false"#), "{off}");
    assert!(
        scratch.path().join("config/update.json").is_file(),
        "kept beside the app's other settings"
    );
    assert!(p.updates("{}").is_err());
    assert_eq!(
        p.updates(r#"{"do":"page"}"#),
        Err("no release's page to open".to_owned())
    );
    p.stop();
}

#[test]
fn a_core_that_does_not_start_says_why_and_the_next_one_may() {
    let scratch = TempDir::new("android-refused").expect("a scratch directory");
    let (p, rx) = program();
    let none = Start {
        sounds: scratch.path().join("none"),
        ..start(scratch.path())
    };
    let why = p.start(1, &none).expect_err("no sounds, no core");
    assert!(why.starts_with("The built-in sounds are missing: "), "{why}");
    p.start(2, &start(scratch.path())).expect("a core");
    p.post(2, hello());
    assert_eq!(heard(&rx, "ready").0, 2);
    p.stop();
}
