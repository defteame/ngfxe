// SPDX-License-Identifier: MPL-2.0

//! A phone's own files through the desktop app's native core, read by its files helper in a process of its own (this
//! crate's binary, started as one): the running phone's listed from its flash, a file's bytes, one saved and all of them
//! exported where the host's dialog says, a picture installed over the cable while the listing is open and saved whole;
//! a snapshot's flash image exported; the stopped phone's, whole though it was stopped as it wrote one; a flash that is
//! none, and a helper that dies, while a phone runs; a phone that says when it has written what it was writing; a copy the
//! person keeps (an outlines drawing, a captured sound) where the save dialog says. With the `wd2` feature: files put on a
//! running 7610's and 6600's memory card and deleted from it, the phone switched off for it and on again. The trials skip
//! loudly without a die (RH-20 04.08's newest in `ngfxe factory`'s cache, or the two phones') and fail instead under
//! `NGFXE_REQUIRE_CORPUS`. A helper that never says a word needs none, nor do the saves of a shell whose dialogs answer with
//! places of its own: their phone's memory is made here.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files, its clock, its words"
)]

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::files_helper::{Program, Started, Starter};
use ngfxe_app_driver::native::{Ask, Brought, Dialogs, NativeCore, Options, Outlet, Pick, Roots, blob_parts};
use ngfxe_app_files::{Head, Reader};
use ngfxe_app_proto::protocol::PROTOCOL;
#[cfg(feature = "wd2")]
use ngfxe_app_proto::protocol::envelope::desktop::FRAME_HEADER;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::synth::mcu;
use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
use serde_json::{Value, json};

/// What the core says: each envelope, and the bytes beside it; the phone's screen, the last frame message.
struct Tap(Mutex<Sender<(Value, Vec<u8>)>>, Screen);

type Screen = Arc<Mutex<Vec<u8>>>;

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send((v, Vec::new()));
    }
    fn frame(&self, message: Vec<u8>) {
        if let Some((envelope, bytes)) = blob_parts(&message) {
            let v: Value = serde_json::from_str(envelope).expect("an envelope is JSON");
            let _ = self.0.lock().unwrap().send((v, bytes.to_vec()));
        } else {
            *self.1.lock().unwrap() = message;
        }
    }
}

/// The host's dialogs: every one answered with this folder, a file in it under the name proposed, or its files.
struct Answers(PathBuf, Mutex<Vec<Ask>>);

impl Dialogs for Answers {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        self.1.lock().unwrap().push(ask.clone());
        match &ask.pick {
            Pick::Save(name) => vec![self.0.join(name)],
            Pick::Files => {
                let mut files: Vec<PathBuf> = std::fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().path()).collect();
                files.sort();
                files
            }
            _ => vec![self.0.clone()],
        }
    }
    fn open_folder(&self, _: &Path) {}
}

struct App {
    core: Option<NativeCore>,
    rx: Receiver<(Value, Vec<u8>)>,
    #[cfg_attr(
        not(feature = "wd2"),
        expect(dead_code, reason = "the walks on a phone's keys are wd2's")
    )]
    screen: Screen,
    dialogs: Arc<Answers>,
    out: PathBuf,
    data: PathBuf,
    req: std::cell::Cell<u32>,
    /// The last list of the phone's files: a wait for something else passes its event over.
    received: std::cell::RefCell<Value>,
    _scratch: TempDir,
}

const LONG: Duration = Duration::from_secs(600);

impl App {
    fn start(name: &str, image: &Path) -> App {
        App::with_helper(name, image, "--files-helper")
    }

    /// The app whose helpers are started with the argument `helper`.
    fn with_helper(name: &str, image: &Path, helper: &str) -> App {
        let program = Program::new(PathBuf::from(env!("CARGO_BIN_EXE_ngfxe-web-core")), helper);
        App::with(name, Some(image), program, |_| {})
    }

    /// The app over `image`, its helpers started by `program`; `lay` puts what it finds into its phones' folder.
    fn with(name: &str, image: Option<&Path>, program: Program, lay: impl FnOnce(&Path)) -> App {
        App::over(name, image, Arc::new(program), lay, None)
    }

    /// [`App::with`], its dialogs the shell `own`'s, which answers with places of its own.
    fn over(
        name: &str,
        image: Option<&Path>,
        starter: Arc<dyn Starter>,
        lay: impl FnOnce(&Path),
        own: Option<Arc<dyn Dialogs>>,
    ) -> App {
        let scratch = TempDir::new(name).expect("a scratch directory");
        let roots = Roots::under(&scratch.path().join("app"));
        std::fs::create_dir_all(&roots.config).unwrap();
        std::fs::create_dir_all(&roots.caches[0]).unwrap();
        let data = roots.phones();
        lay(&data);
        let out = scratch.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let dialogs = Arc::new(Answers(out.clone(), Mutex::default()));
        let (tx, rx) = channel();
        let screen = Screen::default();
        let mut options = Options::new(roots, false);
        options.image = image.map(Path::to_owned);
        options.owns_picks = own.is_some();
        options.dialogs = own.unwrap_or_else(|| Arc::<Answers>::clone(&dialogs) as Arc<dyn Dialogs>);
        options.files = Some(starter);
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx), Arc::clone(&screen)))).unwrap();
        let app = App {
            core: Some(core),
            rx,
            screen,
            dialogs,
            out,
            data,
            req: std::cell::Cell::new(0),
            received: std::cell::RefCell::default(),
            _scratch: scratch,
        };
        app.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        app
    }

    fn send(&self, c: Value) {
        let core = self.core.as_ref().expect("the core");
        core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    }

    /// `c` sent as the request `req`.
    fn post(&self, c: &Value, req: u32) {
        let core = self.core.as_ref().expect("the core");
        core.post(json!({ "protocol": PROTOCOL, "command": c, "req": req }).to_string());
    }

    /// The first event `pick` takes, and its bytes.
    fn next(&self, what: &str, pick: impl Fn(&Value) -> bool) -> (Value, Vec<u8>) {
        let t = Instant::now();
        loop {
            match self.rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok((v, b)) => {
                    let e = &v["event"];
                    assert!(
                        !(e["type"] == "state" && e["state"].get("refused").is_some()),
                        "{what}: {e}"
                    );
                    if e["type"] == "received" {
                        *self.received.borrow_mut() = e.clone();
                    }
                    if pick(e) {
                        return (e.clone(), b);
                    }
                }
                Err(_) => panic!("{what}: nothing within {} s", LONG.as_secs()),
            }
        }
    }

    /// The answer to `c`, sent as a request, and its bytes.
    fn ask(&self, c: Value) -> (Value, Vec<u8>) {
        let req = self.req.get() + 1;
        self.req.set(req);
        self.post(&c, req);
        loop {
            let (v, b) = self.rx.recv_timeout(LONG).expect("an answer");
            // its answer, not the library that follows a change
            let kind = v["event"]["type"].as_str().unwrap_or_default();
            if v["req"] == req && ["made", "failed", "file_bytes", "files_saved", "saved"].contains(&kind) {
                return (v["event"].clone(), b);
            }
        }
    }

    fn files(&self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        self.next(what, |e| e["type"] == "files" && pick(e)).0
    }

    /// The phone `name` made of the image `key` and started, at full speed.
    fn started(&self, key: &str, name: &str) -> String {
        let (phone, options) = self.made(key, name, "hle");
        self.open(&phone, &options, "hle");
        phone
    }

    /// The phone `name` made of the image `key`, and its options.
    fn made(&self, key: &str, name: &str, dsp: &str) -> (String, Value) {
        let (lib, _) = self.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        let options = lib["defaults"].clone();
        let (made, _) =
            self.ask(json!({ "type": "make_phone", "image": key, "name": name, "options": options, "dsp": dsp }));
        let phone = made["key"].as_str().unwrap_or_else(|| panic!("{made}")).to_owned();
        (phone, options)
    }

    /// The phone `phone` started from its kept state, at full speed.
    fn open(&self, phone: &str, options: &Value, dsp: &str) {
        self.send(json!({ "type": "open", "key": phone, "options": options, "from": "kept", "dsp": dsp }));
        self.next("running", |e| e["type"] == "state" && e["state"] == "running");
        self.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    }

    fn steps(&self, n: u64) {
        self.next("the phone's steps", |e| {
            e["type"] == "status" && e["steps"].as_u64().is_some_and(|s| s >= n)
        });
    }

    fn stop(mut self) {
        if let Some(c) = self.core.take() {
            c.stop();
        }
    }
}

/// The ids of a listing's files that `pick` takes.
fn ids(v: &Value, pick: impl Fn(&Value) -> bool) -> Vec<Value> {
    let files = v["files"].as_array().expect("files");
    files.iter().filter(|f| pick(f)).map(|f| f["id"].clone()).collect()
}

fn marked(f: &Value, mark: &str) -> bool {
    f["marks"].as_array().is_some_and(|m| m.iter().any(|m| m == mark))
}

/// A picture of 24-bit noise as a BMP of `side` by `side`.
fn bmp(side: u32) -> Vec<u8> {
    let row = (side * 3).div_ceil(4) * 4;
    let mut b = b"BM".to_vec();
    b.extend((54 + row * side).to_le_bytes());
    b.extend([0; 4]);
    b.extend(54_u32.to_le_bytes());
    b.extend(40_u32.to_le_bytes());
    b.extend(side.to_le_bytes());
    b.extend(side.to_le_bytes());
    b.extend(1_u16.to_le_bytes());
    b.extend(24_u16.to_le_bytes());
    b.extend([0; 24]);
    let mut x = 1_u32;
    while b.len() < (54 + row * side) as usize {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        b.push((x >> 16) as u8);
    }
    b
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_running_phones_files_are_listed_previewed_saved_and_exported() {
    let Some(die) = support::die_or_skip("a_running_phones_files_are_listed_previewed_saved_and_exported") else {
        return;
    };
    let app = App::start("native-files", &die);
    let key = die.display().to_string();
    let phone = app.started(&key, "Files");
    app.steps(300_000_000);

    // the running phone's, from its flash as kept
    let t = Instant::now();
    app.send(json!({ "type": "open_files", "key": "" }));
    let first = app.files("being read", |_| true);
    assert_eq!((&first["key"], &first["state"]), (&json!(""), &json!("reading")));
    let v = app.files("the listing", |e| e["state"] == "ready");
    eprintln!("native_files: the listing in {} ms", t.elapsed().as_millis());
    assert_eq!(v["source"], "kept");
    assert_eq!(v["prebuilt"], true, "{}", v["error"]);
    let n = v["files"].as_array().expect("files").len();
    assert!(n > 50, "{n} files");
    assert!(
        ids(&v, |f| !marked(f, "prebuilt")).is_empty(),
        "a new phone's files all came with it"
    );

    // a file's bytes, as it is saved
    let pictures = ids(&v, |f| f["group"] == "photos");
    let (b, bytes) = app.ask(json!({ "type": "file_bytes", "key": "", "id": pictures[0] }));
    assert_eq!(
        (&b["type"], &b["mime"]),
        (&json!("file_bytes"), &json!("image/jpeg")),
        "{b}"
    );
    assert!(bytes.starts_with(&[0xFF, 0xD8]));
    // a GIF's picture, decoded for the page, its size and at least one frame before its pixels; a photo is the page's own
    let gifs = ids(&v, |f| f["kind"] == "gif");
    let (b, picture) = app.ask(json!({ "type": "file_bytes", "key": "", "id": gifs[0], "picture": true }));
    let word = |i: usize| u32::from_le_bytes([picture[i], picture[i + 1], picture[i + 2], picture[i + 3]]) as usize;
    assert_eq!(b["error"], json!(null), "{b}");
    assert_eq!(picture.len(), 20 + word(16) * (4 + word(0) * word(4) * 4));
    let (b, _) = app.ask(json!({ "type": "file_bytes", "key": "", "id": pictures[0], "picture": true }));
    assert_eq!(b["error"], "kind", "{b}");
    // the Java apps the phone came with, all but its e-mail with an icon, which comes as a picture does
    let apps = v["apps"].as_array().expect("apps");
    let icons: Vec<&Value> = apps.iter().filter_map(|a| a.get("icon")).collect();
    assert_eq!((apps.len(), icons.len()), (6, 5), "{apps:?}");
    assert!(
        apps.iter()
            .all(|a| marked(a, "prebuilt") && a["files"].as_array().is_some_and(|f| f.len() == 2))
    );
    let (b, png) = app.ask(json!({ "type": "file_bytes", "key": "", "id": icons[0]["id"] }));
    assert_eq!((&b["mime"], b.get("error")), (&json!("image/png"), None), "{b}");
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']) && json!(png.len()) == icons[0]["size"]);
    let (s, _) = app.ask(json!({ "type": "save_files", "key": "", "ids": [pictures[0]] }));
    assert_eq!((&s["type"], &s["files"]), (&json!("files_saved"), &json!(1)), "{s}");
    let path = PathBuf::from(s["path"].as_str().expect("where"));
    assert_eq!(std::fs::read(&path).expect("the file"), bytes);
    // again: another file, never over the first
    let (again, _) = app.ask(json!({ "type": "save_files", "key": "", "ids": [pictures[0]] }));
    assert_ne!(again["path"], s["path"]);
    assert_eq!(std::fs::read(&path).expect("the file"), bytes);

    // a picture dropped onto the window while the page shows a folder goes there over the cable, not where the phone keeps
    // pictures; it shows by itself, and is saved whole
    let photo = bmp(96);
    let from = app.out.join("Sunset.bmp");
    std::fs::write(&from, &photo).unwrap();
    let images = json!(["Gallery", "Images"]);
    let folders = v["folders"].as_array().expect("folders");
    let shown = folders
        .iter()
        .find(|f| f["folder"] == images)
        .expect("the images' folder");
    app.send(json!({ "type": "drop_into", "folder": shown["held"] }));
    app.send(json!({ "type": "drop", "paths": [from.display().to_string()] }));
    app.next("the install's end", |e| {
        e["type"] == "content" && e["items"][0]["stage"]["stage"] == "installed"
    });
    let v = app.files("the new picture", |e| {
        !ids(e, |f| f["name"].as_str().is_some_and(|n| n.starts_with("Sunset"))).is_empty()
    });
    let new = ids(&v, |f| {
        f["name"].as_str().is_some_and(|n| n.starts_with("Sunset")) && f["folder"] == images
    });
    assert_eq!(new.len(), 1, "in the folder shown");
    let t = Instant::now();
    let (s, _) = app.ask(json!({ "type": "save_files", "key": "", "ids": new }));
    eprintln!(
        "native_files: the installed picture saved {} ms after it showed",
        t.elapsed().as_millis()
    );
    assert_eq!((&s["files"], s.get("left_out")), (&json!(1), None), "{s}");
    let saved = std::fs::read(s["path"].as_str().expect("where")).expect("the file");
    assert_eq!(
        saved, photo,
        "whole, though the phone answers the cable before its flash holds it"
    );

    // everything, into a new folder of its own
    let all = json!([
        "photos", "pictures", "sounds", "music", "apps", "themes", "messages", "other"
    ]);
    let (x, _) = app.ask(json!({ "type": "export_files", "key": "", "groups": all, "prebuilt": true }));
    assert_eq!((&x["files"], x.get("left_out")), (&json!(n + 1), None), "{x}");
    let folder = PathBuf::from(x["path"].as_str().expect("where"));
    assert!(folder.join("Gallery").is_dir() && folder.join("README.txt").is_file());
    let readme = std::fs::read_to_string(folder.join("README.txt")).expect("the README");
    assert!(readme.contains("Nokia 6220"), "{readme}");
    assert!(
        !readme.contains(&*app.data.display().to_string()),
        "no path of this computer: {readme}"
    );
    // without what came with the phone: the installed picture alone
    let (x, _) = app.ask(json!({ "type": "export_files", "key": "", "groups": all, "prebuilt": false, "zip": true }));
    assert_eq!(x["files"], json!(1), "{x}");
    assert!(x["path"].as_str().is_some_and(|p| p.ends_with(".zip")), "{x}");
    // the dialogs start where the last save went
    let asked = app.dialogs.1.lock().unwrap().clone();
    assert_eq!(asked.last().and_then(|a| a.dir.clone()), Some(app.out.clone()));

    // a snapshot's flash image: the phone's memory as it was then, the installed picture in it
    app.send(json!({ "type": "phone", "cmd": "save_snapshot" }));
    let (snaps, _) = app.next("the snapshot", |e| e["type"] == "snapshots");
    let snap = &snaps["list"][0]["file"];
    let image = |key: &str, file: &Value| {
        app.ask(json!({ "type": "export_image", "key": key, "name": "Files.nor", "snapshot": file }))
            .0
    };
    let s = image("", snap);
    let flash = std::fs::read(s["path"].as_str().unwrap_or_else(|| panic!("{s}"))).expect("the image");
    assert_eq!(flash.len(), std::fs::read(&die).expect("the die").len());
    let mut r = Reader::new("");
    r.flash(
        Head {
            whole: true,
            followed: true,
            ..Head::default()
        },
        flash,
    );
    assert_eq!((r.error(), r.rows().len()), (None, n + 1));
    assert!(r.rows().iter().any(|f| f.shown().starts_with("Sunset")));
    let s = image(&phone, &json!(app.data.join("elsewhere.snap").display().to_string()));
    assert_eq!(s["type"], "failed", "{s}");

    // closed, then the stopped phone's: the same files
    app.send(json!({ "type": "close_files", "key": "" }));
    app.send(json!({ "type": "phone", "cmd": "close" }));
    app.next("closed", |e| e["type"] == "state" && e["state"] == "closed");
    app.send(json!({ "type": "open_files", "key": phone }));
    let v = app.files("the stopped phone's", |e| e["state"] == "ready");
    assert_eq!((&v["source"], &v["key"]), (&json!("kept"), &json!(phone)));
    assert_eq!(v["files"].as_array().expect("files").len(), n + 1);
    assert_eq!(ids(&v, |f| !marked(f, "prebuilt")).len(), 1);
    assert!(v["at"].as_u64().is_some_and(|t| t > 1_700_000_000_000), "{}", v["at"]);
    let slug = phone.strip_prefix("phone:").expect("a phone's key");
    let tsv = std::fs::read_to_string(app.data.join(slug).join("prebuilt.tsv")).expect("kept in its folder");
    assert!(tsv.lines().count() > 50);
    app.stop();
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_snapshot_loaded_drops_the_listing_and_it_is_read_again() {
    let Some(die) = support::die_or_skip("a_snapshot_loaded_drops_the_listing_and_it_is_read_again") else {
        return;
    };
    let app = App::start("native-files-snap", &die);
    app.started(&die.display().to_string(), "Files");
    app.steps(100_000_000);
    app.send(json!({ "type": "open_files", "key": "" }));
    app.files("the listing", |e| e["state"] == "ready");
    app.send(json!({ "type": "phone", "cmd": "save_snapshot" }));
    app.next("the snapshot", |e| e["type"] == "snapshots");
    app.send(json!({ "type": "phone", "cmd": "load_snapshot", "path": null }));
    let dropped = app.files("dropped", |e| e["state"] != "ready");
    assert_eq!(dropped["state"], "after_snapshot");
    assert_eq!(dropped["files"], json!([]));
    let v = app.files("read again", |e| e["state"] == "ready");
    assert!(v["files"].as_array().is_some_and(|f| f.len() > 50));
    app.stop();
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_flash_that_is_none_is_said_so_while_another_phone_runs() {
    let Some(die) = support::die_or_skip("a_flash_that_is_none_is_said_so_while_another_phone_runs") else {
        return;
    };
    let app = App::start("native-files-bad", &die);
    let image = die.display().to_string();
    let running = app.started(&image, "Runs");
    // another phone whose memory is no phone's
    let options = json!({});
    let (made, _) =
        app.ask(json!({ "type": "make_phone", "image": image, "name": "Bad", "options": options, "dsp": "hle" }));
    let bad = made["key"].as_str().unwrap_or_else(|| panic!("{made}")).to_owned();
    let slug = bad.strip_prefix("phone:").expect("a phone's key");
    let media = app.data.join(slug).join("media");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("upp.nor"), vec![0xA5; 16 << 20]).unwrap();
    app.send(json!({ "type": "open_files", "key": bad }));
    // its list of pre-built files may still be in the making, from its image
    app.send(json!({ "type": "refresh_files", "key": bad }));
    let v = app.files("refused", |e| e["state"] == "failed");
    assert!(v["error"].as_str().is_some_and(|w| !w.is_empty()), "{v}");
    let (x, _) = app.ask(json!({ "type": "export_files", "key": bad, "groups": ["photos"], "prebuilt": true }));
    assert_eq!((&x["type"], x["message"].is_string()), (&json!("failed"), true), "{x}");
    // the phone runs on, and its own files are read
    app.send(json!({ "type": "open_files", "key": running }));
    app.files("the running phone's", |e| {
        e["key"] == json!(running) && e["state"] == "ready"
    });
    app.stop();
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_helper_that_dies_is_said_so_and_the_phone_runs_on() {
    let Some(die) = support::die_or_skip("a_helper_that_dies_is_said_so_and_the_phone_runs_on") else {
        return;
    };
    // a program that ends at once: what a helper that died looks like
    let app = App::with_helper("native-files-dead", &die, "--no-such-mode");
    app.started(&die.display().to_string(), "Files");
    app.send(json!({ "type": "open_files", "key": "" }));
    let v = app.files("could not be read", |e| e["state"] == "failed");
    assert_eq!(v["error"], "This phone's files could not be read");
    let (x, _) = app.ask(json!({ "type": "export_files", "key": "", "groups": ["photos"], "prebuilt": true }));
    assert_eq!(x["type"], "failed", "{x}");
    let (b, _) = app.ask(json!({ "type": "file_bytes", "key": "", "id": "1" }));
    assert!(b["error"].is_string(), "{b}");
    app.steps(50_000_000);
    app.stop();
}

/// A copy the person keeps (*Export outlines as SVG…*'s drawing, a captured sound's *Save*): asked of the save dialog in
/// their Downloads folder under the name proposed, written whole where it said, and where that was answered. A sound of
/// no running phone, or a name that is a path, is refused before any dialog.
#[test]
fn a_copy_the_person_keeps_goes_where_the_save_dialog_says() {
    let program = Program::new(PathBuf::from(env!("CARGO_BIN_EXE_ngfxe-web-core")), "--files-helper");
    let app = App::with("native-save-copy", None, program, |_| {});
    let name = "demo-phone-grey-front.svg";
    let (saved, _) = app.ask(json!({ "type": "save_text", "name": name, "text": "<svg/>\n" }));
    let to = app.out.join(name);
    assert_eq!(
        saved,
        json!({ "type": "saved", "name": name, "path": to.display().to_string() })
    );
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "<svg/>\n");
    let asked = app.dialogs.1.lock().unwrap().clone();
    assert_eq!(
        asked.iter().map(|a| (&a.pick, &a.dir)).collect::<Vec<_>>(),
        [(
            &Pick::Save(name.to_owned()),
            &ngfxe_app_shell::native::folders::downloads()
        )],
        "the name proposed, the Downloads folder first"
    );
    for refused in ["sound-lle-20261209-092732.wav", "sound-lle-/../x.wav"] {
        let (failed, _) = app.ask(json!({ "type": "save_sound", "name": refused }));
        assert_eq!(failed["type"], "failed", "{refused}: {failed}");
    }
    let (failed, _) = app.ask(json!({ "type": "save_text", "name": "../x.svg", "text": "" }));
    assert_eq!(failed["type"], "failed", "{failed}");
    assert_eq!(app.dialogs.1.lock().unwrap().len(), 1, "no dialog for what is refused");
    app.stop();
}

/// A captured sound of the running phone's folder (`sounds/`) copied where the save dialog says, the same bytes.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_captured_sound_is_copied_where_the_save_dialog_says() {
    let Some(die) = support::die_or_skip("a_captured_sound_is_copied_where_the_save_dialog_says") else {
        return;
    };
    let app = App::start("native-save-sound", &die);
    let phone = app.started(&die.display().to_string(), "Sounds");
    let slug = phone.strip_prefix("phone:").expect("a phone's key");
    let sounds = app.data.join(slug).join("sounds");
    std::fs::create_dir_all(&sounds).unwrap();
    let name = "sound-lle-20261209-092732.wav";
    let take: Vec<u8> = (0..44 + 3_200).map(|i: u32| (i % 251) as u8).collect();
    std::fs::write(sounds.join(name), &take).unwrap();
    let (saved, _) = app.ask(json!({ "type": "save_sound", "name": name }));
    let to = app.out.join(name);
    assert_eq!(
        saved,
        json!({ "type": "saved", "name": name, "path": to.display().to_string() })
    );
    assert_eq!(std::fs::read(&to).unwrap(), take, "the same bytes");
    assert_eq!(
        std::fs::read(sounds.join(name)).unwrap(),
        take,
        "the phone's own left as it was"
    );
    app.stop();
}

/// A helper that starts and never says a word: ended after its time, and the listing says so. Until then a refresh starts
/// another, and an export that waits for the listing can be stopped, after which another is taken.
#[test]
fn a_helper_that_says_nothing_is_not_waited_for_without_end() {
    let path = PathBuf::from(env!("CARGO_BIN_EXE_ngfxe-web-core"));
    let mute = |begins| Program {
        begins,
        ..Program::new(path.clone(), "--mute-helper")
    };
    let desk = |phones: &Path| {
        let media = phones.join("desk").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let mut die = mcu::spin(0x4000);
        mcu::stamp(&mut die, &["V t0.09\n25-09-26\nRH-20\n(test)"]);
        std::fs::write(media.join("upp.nor"), &die).unwrap();
    };
    let key = "phone:desk";
    let export = json!({ "type": "export_files", "key": key, "groups": ["photos"], "prebuilt": true });
    let library = |app: &App| app.next("the library", |e| e["type"] == "library" && e["busy"] == false);

    let app = App::with("native-files-mute", None, mute(LONG), desk);
    library(&app);
    app.send(json!({ "type": "open_files", "key": key }));
    app.files("being read", |e| e["state"] == "reading");
    app.send(json!({ "type": "refresh_files", "key": key }));
    app.files("read by another", |e| e["state"] == "reading");
    for _ in 0..2 {
        // sent before its answer can be waited for: the stop ends it, or nothing does
        app.post(&export, 7);
        app.send(json!({ "type": "cancel_files", "key": key }));
        let (x, _) = app.next("the export's end", |e| e["type"] == "files_saved");
        assert_eq!(
            (&x["key"], &x["cancelled"], &x["files"]),
            (&json!(key), &json!(true), &json!(0))
        );
    }
    app.stop();

    let app = App::with("native-files-mute-late", None, mute(Duration::from_millis(300)), desk);
    library(&app);
    app.send(json!({ "type": "open_files", "key": key }));
    let v = app.files("could not be read", |e| e["state"] == "failed");
    assert_eq!(v["error"], "This phone's files could not be read");
    let (x, _) = app.ask(export);
    assert_eq!(x["type"], "failed", "{x}");
    app.stop();
}

/// A shell whose dialogs answer with places of its own, as where a system gives an app no paths: what the core writes at
/// `own` is brought to `theirs`, the person's.
struct Carried {
    own: PathBuf,
    theirs: PathBuf,
    /// The places answered so far.
    asked: Mutex<u32>,
    /// What is given up, by its place.
    dropped: Mutex<Vec<PathBuf>>,
    /// Files there is room for before it fails.
    room: Mutex<u32>,
    /// Waits after its first file until it is stopped.
    waits: AtomicBool,
    /// Answers with a place that is not there.
    lost: AtomicBool,
    /// Holds its next answer back until it is told.
    held: Mutex<Option<Receiver<()>>>,
}

/// A program's helpers, the last one's process where the test can end it.
struct Ended(Program, Mutex<Option<Box<dyn Send>>>);

impl Starter for Ended {
    fn start(&self) -> Result<Started, String> {
        let s = self.0.start()?;
        *self.1.lock().unwrap() = Some(s.process);
        Ok(Started {
            process: Box::new(()),
            ..s
        })
    }
}

impl Carried {
    fn carry(&self, from: &Path, to: &Path, n: &mut (u32, u64), brought: &Brought) -> Result<(), String> {
        if from.is_dir() {
            std::fs::create_dir_all(to).unwrap();
            let mut all: Vec<PathBuf> = std::fs::read_dir(from).unwrap().map(|f| f.unwrap().path()).collect();
            all.sort();
            return all
                .iter()
                .try_for_each(|f| self.carry(f, &to.join(f.file_name().unwrap()), n, brought));
        }
        let waits = self.waits.load(Relaxed);
        while waits && n.0 == 1 && brought(n.0, n.1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        if waits && n.0 == 1 {
            return Err("stopped".to_owned());
        }
        if n.0 == *self.room.lock().unwrap() {
            return Err(format!(
                "{} was not saved: no room.",
                from.file_name().unwrap().display()
            ));
        }
        let bytes = std::fs::copy(from, to).unwrap();
        std::fs::remove_file(from).unwrap();
        *n = (n.0 + 1, n.1 + bytes);
        brought(n.0, n.1);
        Ok(())
    }
}

impl Dialogs for Carried {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        let mut n = self.asked.lock().unwrap();
        *n += 1;
        let at = self.own.join(n.to_string());
        if !self.lost.load(Relaxed) {
            std::fs::create_dir_all(&at).unwrap();
        }
        let held = self.held.lock().unwrap().take();
        if let Some(told) = held {
            told.recv().unwrap();
        }
        vec![match &ask.pick {
            Pick::Save(name) => at.join(name),
            _ => at,
        }]
    }

    fn written(&self, path: &Path) -> Result<String, String> {
        self.bring(path, Arc::new(|_, _| true))
    }

    fn bring(&self, path: &Path, brought: Brought) -> Result<String, String> {
        let (to, said) = if path.is_dir() {
            (self.theirs.clone(), "theirs".to_owned())
        } else {
            let name = path.file_name().unwrap();
            (self.theirs.join(name), format!("theirs/{}", name.display()))
        };
        match self.carry(path, &to, &mut (0, 0), &brought) {
            // of a folder's what is there is said all the same
            Err(why) if why == "stopped" && path.is_dir() => Ok(said),
            r => r.map(|()| said),
        }
    }

    fn dropped(&self, path: &Path) {
        self.dropped.lock().unwrap().push(path.to_owned());
    }

    fn open_folder(&self, _: &Path) {}
}

/// Every file below `at`, by its path from there, and its length.
fn lengths(at: &Path) -> Vec<(String, u64)> {
    fn into(at: &Path, path: &str, all: &mut Vec<(String, u64)>) {
        for e in std::fs::read_dir(at).unwrap().map(Result::unwrap) {
            let name = format!("{path}{}", e.file_name().display());
            if e.file_type().unwrap().is_dir() {
                into(&e.path(), &format!("{name}/"), all);
            } else {
                all.push((name, e.metadata().unwrap().len()));
            }
        }
    }
    let mut all = Vec::new();
    into(at, "", &mut all);
    all.sort();
    all
}

/// A host whose dialogs answer with places of its own: one file, several, all content as a folder and as a zip are each
/// saved only once they are where the person said, and the page is told that place and how many are there. Stopped on the
/// way, or with no more room there, what came whole stays and is counted; a save that fails or is stopped before it is
/// written leaves no place behind, and a helper gone while the dialog was open is started again for it.
#[test]
fn a_save_is_done_once_it_is_where_the_person_said() {
    const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";
    let scratch = TempDir::new("native-files-carried-places").expect("a scratch directory");
    let (own, theirs) = (scratch.path().join("own"), scratch.path().join("theirs"));
    std::fs::create_dir_all(&own).unwrap();
    let clean = || {
        let _ = std::fs::remove_dir_all(&theirs);
        std::fs::create_dir_all(&theirs).unwrap();
    };
    clean();
    let shell = Arc::new(Carried {
        own: own.clone(),
        theirs: theirs.clone(),
        asked: Mutex::new(0),
        dropped: Mutex::default(),
        room: Mutex::new(u32::MAX),
        waits: AtomicBool::new(false),
        lost: AtomicBool::new(false),
        held: Mutex::new(None),
    });
    let desk = |phones: &Path| {
        let media = phones.join("desk").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let files = ["a", "b", "c"].map(|n| FileSpec::new(&format!("Gallery/Graphics/{n}.gif"), 0x2_0005, GIF));
        let spec = PhoneSpec {
            files: files.to_vec(),
            ..PhoneSpec::default()
        };
        std::fs::write(media.join("upp.nor"), phone(&spec).die).unwrap();
    };
    let program = Program::new(PathBuf::from(env!("CARGO_BIN_EXE_ngfxe-web-core")), "--files-helper");
    let program = Arc::new(Ended(program, Mutex::new(None)));
    let app = App::over(
        "native-files-carried",
        None,
        Arc::<Ended>::clone(&program) as Arc<dyn Starter>,
        desk,
        Some(Arc::<Carried>::clone(&shell) as Arc<dyn Dialogs>),
    );
    app.next("the library", |e| e["type"] == "library" && e["busy"] == false);
    let key = "phone:desk";
    app.send(json!({ "type": "open_files", "key": key }));
    let v = app.files("the listing", |e| e["state"] == "ready");
    let all = ids(&v, |f| f["kind"] == "gif");
    assert_eq!(all.len(), 3, "{v}");
    let len = GIF.len() as u64;
    let three = json!({ "type": "save_files", "key": key, "ids": all });
    let export =
        |zip: bool| json!({ "type": "export_files", "key": key, "groups": ["pictures"], "prebuilt": true, "zip": zip });

    // one file, where the person said, and there alone
    let (s, _) = app.ask(json!({ "type": "save_files", "key": key, "ids": [all[0]] }));
    assert_eq!(
        (&s["type"], &s["files"], &s["path"], &s["name"]),
        (
            &json!("files_saved"),
            &json!(1),
            &json!("theirs/a.gif"),
            &json!("a.gif")
        ),
        "{s}"
    );
    assert_eq!(lengths(&theirs), [("a.gif".to_owned(), len)]);
    assert!(lengths(&own).is_empty());

    // several: they are counted as they get there
    clean();
    app.post(&three, 900);
    let done = std::cell::RefCell::new(Vec::new());
    let (s, _) = app.next("saved", |e| {
        if e["type"] == "files_saving" {
            done.borrow_mut().push(e["done"].as_u64().unwrap());
        }
        e["type"] == "files_saved"
    });
    let mut done = done.into_inner();
    done.dedup();
    assert_eq!(done, [0, 1, 2, 3]);
    assert_eq!((&s["files"], &s["path"]), (&json!(3), &json!("theirs")), "{s}");
    assert_eq!(lengths(&theirs).len(), 3);
    assert!(lengths(&own).is_empty());

    // all content, as a folder of its own and as a zip
    for zip in [false, true] {
        clean();
        let (s, _) = app.ask(export(zip));
        assert_eq!((&s["type"], &s["files"]), (&json!("files_saved"), &json!(3)), "{s}");
        let there = lengths(&theirs);
        if zip {
            assert_eq!(there.len(), 1, "{there:?}");
            assert_eq!(s["path"], json!(format!("theirs/{}", there[0].0)));
        } else {
            assert_eq!(there.len(), 4, "its README too: {there:?}");
        }
        assert!(lengths(&own).is_empty());
    }

    // of a phone that has nothing of it the zip is there all the same, its README in it
    clean();
    let (s, _) =
        app.ask(json!({ "type": "export_files", "key": key, "groups": ["sounds"], "prebuilt": true, "zip": true }));
    let there = lengths(&theirs);
    assert_eq!((&s["type"], &s["files"]), (&json!("files_saved"), &json!(0)), "{s}");
    assert_eq!(there.len(), 1, "{there:?}");
    assert_eq!(s["path"], json!(format!("theirs/{}", there[0].0)));
    assert!(there[0].1 > 0 && lengths(&own).is_empty());

    // stopped on the way: what is there is whole, and counted
    clean();
    shell.waits.store(true, Relaxed);
    app.post(&three, 901);
    app.next("the first is there", |e| e["type"] == "files_saving" && e["done"] == 1);
    app.send(json!({ "type": "cancel_files", "key": key }));
    let (s, _) = app.next("stopped", |e| e["type"] == "files_saved");
    assert_eq!(
        (&s["cancelled"], &s["files"], &s["bytes"]),
        (&json!(true), &json!(1), &json!(len)),
        "{s}"
    );
    assert_eq!(lengths(&theirs), [("a.gif".to_owned(), len)]);
    shell.waits.store(false, Relaxed);

    // no more room there
    clean();
    *shell.room.lock().unwrap() = 2;
    let (s, _) = app.ask(three.clone());
    assert_eq!(
        (&s["type"], &s["message"]),
        (
            &json!("failed"),
            &json!("2 files were saved. c.gif was not saved: no room.")
        ),
        "{s}"
    );
    *shell.room.lock().unwrap() = u32::MAX;
    assert!(shell.dropped.lock().unwrap().is_empty(), "each place was used");

    // its helper gone while the dialog was open
    clean();
    let (tell, told) = channel();
    *shell.held.lock().unwrap() = Some(told);
    app.post(&three, 902);
    while shell.held.lock().unwrap().is_some() {
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(program.1.lock().unwrap().take());
    app.files("its helper is gone", |e| e["state"] == "failed");
    tell.send(()).unwrap();
    let (s, _) = app.next("saved all the same", |e| {
        e["type"] == "files_saved" || e["type"] == "failed"
    });
    assert_eq!((&s["type"], &s["files"]), (&json!("files_saved"), &json!(3)), "{s}");
    assert_eq!(lengths(&theirs).len(), 3);

    // nothing could be written: the place made for it is given up
    clean();
    shell.lost.store(true, Relaxed);
    let (s, _) = app.ask(json!({ "type": "save_files", "key": key, "ids": [all[0]] }));
    assert_eq!(
        (&s["files"], &s["left_out"][0]["name"]),
        (&json!(0), &json!("a.gif")),
        "{s}"
    );
    let (s, _) = app.ask(export(true));
    assert_eq!(s["type"], "failed", "{s}");
    let dropped = shell.dropped.lock().unwrap().clone();
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert!(lengths(&theirs).is_empty());
    app.stop();
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_stopped_while_it_writes_a_file_leaves_it_whole() {
    let Some(die) = support::die_or_skip("a_phone_stopped_while_it_writes_a_file_leaves_it_whole") else {
        return;
    };
    let app = App::start("native-files-stop", &die);
    let phone = app.started(&die.display().to_string(), "Files");
    app.steps(300_000_000);
    let photo = bmp(128);
    let from = app.out.join("Last.bmp");
    std::fs::write(&from, &photo).unwrap();
    app.send(json!({ "type": "drop", "paths": [from.display().to_string()] }));
    app.next("the install's end", |e| {
        e["type"] == "content" && e["items"][0]["stage"]["stage"] == "installed"
    });
    // the phone has answered, its flash does not hold the file yet
    let t = Instant::now();
    app.send(json!({ "type": "phone", "cmd": "close" }));
    app.next("closed", |e| e["type"] == "state" && e["state"] == "closed");
    eprintln!("native_files: closed in {} ms", t.elapsed().as_millis());
    app.send(json!({ "type": "open_files", "key": phone }));
    let v = app.files("the stopped phone's", |e| e["state"] == "ready");
    let file = |f: &Value| f["name"].as_str().is_some_and(|n| n.starts_with("Last"));
    assert!(ids(&v, |f| file(f) && marked(f, "cut-short")).is_empty(), "cut short");
    let id = ids(&v, file).pop().expect("the file");
    let (b, bytes) = app.ask(json!({ "type": "file_bytes", "key": phone, "id": id }));
    assert_eq!(bytes, photo, "{b}");
    app.stop();
}

#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_says_when_it_has_written_what_it_was_writing() {
    let Some(die) = support::die_or_skip("a_phone_says_when_it_has_written_what_it_was_writing") else {
        return;
    };
    let app = App::start("native-files-finish", &die);
    app.started(&die.display().to_string(), "Files");
    app.steps(300_000_000);
    let from = app.out.join("Last.bmp");
    std::fs::write(&from, bmp(128)).unwrap();
    app.send(json!({ "type": "drop", "paths": [from.display().to_string()] }));
    app.next("the install's end", |e| {
        e["type"] == "content" && e["items"][0]["stage"]["stage"] == "installed"
    });
    // it still writes the file: the answer waits until its memory has been still for seven seconds of its own, counted from
    // the last change seen, which a write of the kept state may have seen a moment before
    let guest = |what: &str| {
        let (st, _) = app.next(what, |e| e["type"] == "status");
        st["guest_ms"].as_u64().unwrap_or_else(|| panic!("{st}"))
    };
    let asked = guest("the time it is asked at");
    app.send(json!({ "type": "phone", "cmd": "finish_writing" }));
    let (done, _) = app.next("written", |e| e["type"] == "finished_writing");
    assert_eq!(done["still"], true, "{done}");
    let still = guest("the time it is still at");
    assert!(still - asked >= 4_000, "{asked} to {still} ms");
    // nothing written since: answered at once, and so for a paused phone, which stays paused
    app.send(json!({ "type": "phone", "cmd": "pause" }));
    let t = Instant::now();
    app.send(json!({ "type": "phone", "cmd": "finish_writing" }));
    let (done, _) = app.next("nothing to write", |e| e["type"] == "finished_writing");
    assert_eq!(done["still"], true, "{done}");
    eprintln!("native_files: answered in {} ms", t.elapsed().as_millis());
    app.stop();
}

/// *Add files…* and *Delete…* on a 7610 and a 6600 as the page does them: the running phone, once it has written what it was
/// writing, is switched off, its card changed, and the phone started again from its kept state. The files are where their
/// kinds go, listed and read from the running phone's card, and the two deleted are gone from it.
#[cfg(feature = "wd2")]
#[test]
#[ignore = "a firmware trial: the long tier's features-wd2-app-card step (cargo xtask validate --tier long)"]
fn a_running_phones_card_takes_files_and_gives_them_up_with_the_phone_switched_off_for_it() {
    /// How long a phone runs after a start, milliseconds of its own time: past its card's start.
    const RUNS_MS: u64 = 40_000;
    const FILES: [(&str, &[u8]); 4] = [
        ("Bell.mid", b"MThd\0\0\0\x06\0\0\0\x01\0\x60"),
        ("Game.jar", b"PK\x03\x04 an app"),
        ("Lake.jpg", b"\xFF\xD8\xFF\xE0 a picture"),
        ("Notes.txt", b"a text"),
    ];
    let named = |v: &Value, name: &str| -> Option<Value> {
        let files = v["files"].as_array().expect("files");
        files.iter().find(|f| f["name"] == name).cloned()
    };
    for build in ["rh51-v4.0421.4", "nhl10-v5.53.0"] {
        let Some(die) = support::die_of(build, "a_running_phones_card_takes_files_and_gives_them_up") else {
            continue;
        };
        let app = App::start("native-files-card", &die);
        for (name, bytes) in FILES {
            std::fs::write(app.out.join(name), bytes).unwrap();
        }
        let card = |c: Value, key: &str| {
            app.send(c);
            let (e, _) = app.next("the memory card's answer", |e| {
                assert!(e["type"] != "failed", "{build}: {e}");
                e["type"] == "memory_card" && e["key"] == key
            });
            assert_eq!(e["done"], true, "{build}: {e}");
            e
        };
        // on, and the phone's files read again once it has run a while
        let on = |phone: &str, options: &Value| {
            app.open(phone, options, "lle");
            let at = |ms: u64| {
                let (st, _) = app.next("the phone's time", |e| {
                    e["type"] == "status" && e["guest_ms"].as_u64().is_some_and(|t| t >= ms)
                });
                st
            };
            let from = at(0)["guest_ms"].as_u64().expect("its time");
            let st = at(from + RUNS_MS);
            assert_eq!(st["powered"], true, "{build}: {st}");
            app.send(json!({ "type": "open_files", "key": "" }));
            app.files("the running phone's files", |e| e["state"] == "ready" && e["key"] == "")
        };
        let off = || {
            app.send(json!({ "type": "phone", "cmd": "finish_writing" }));
            let (done, _) = app.next("written", |e| e["type"] == "finished_writing");
            assert_eq!(done["still"], true, "{build}: {done}");
            app.send(json!({ "type": "close_files", "key": "" }));
            app.send(json!({ "type": "phone", "cmd": "close" }));
            app.next("closed", |e| e["type"] == "state" && e["state"] == "closed");
        };

        // a new phone, with its empty card
        let (phone, options) = app.made(&die.display().to_string(), "Card", "lle");
        card(json!({ "type": "make_card", "from": "empty", "mb": 32 }), "");
        card(json!({ "type": "insert_card", "key": phone, "from": "empty" }), &phone);
        let v = on(&phone, &options);
        assert!(FILES.iter().all(|(n, _)| named(&v, n).is_none()), "{build}");

        // the files picked while it runs, then put on its card
        card(json!({ "type": "pick_card_files" }), "");
        off();
        let e = card(json!({ "type": "card_add", "key": phone }), &phone);
        assert_eq!(
            e["put"],
            json!(["Sounds/Bell.mid", "Game.jar", "Images/Lake.jpg", "Notes.txt"]),
            "{build}"
        );
        let v = on(&phone, &options);
        for (name, bytes) in FILES {
            let f = named(&v, name).unwrap_or_else(|| panic!("{build}: {name} is not listed"));
            assert_eq!(f["held"]["card"], true, "{build}: {f}");
            let (b, got) = app.ask(json!({ "type": "file_bytes", "key": "", "id": f["id"] }));
            assert_eq!((b.get("error"), got.as_slice()), (None, bytes), "{build}: {name}: {b}");
        }

        // the two at the card's top deleted in one go
        let gone: Vec<Value> = ["Game.jar", "Notes.txt"]
            .iter()
            .map(|n| named(&v, n).expect("listed")["held"].clone())
            .collect();
        off();
        card(json!({ "type": "card_delete", "key": phone, "files": gone }), &phone);
        let v = on(&phone, &options);
        let left: Vec<&str> = FILES
            .iter()
            .map(|(n, _)| *n)
            .filter(|n| named(&v, n).is_some())
            .collect();
        assert_eq!(left, ["Bell.mid", "Lake.jpg"], "{build}");
        eprintln!("native_files: {build}: files on its card and off it, the phone on again after each");
        app.stop();
    }
}

/// Keys pressed on the app's phone one after the other, each when the screen has taken the one before. Every step's screen
/// is a picture beside the app's folder: a trial that fails keeps them, and says where.
#[cfg(feature = "wd2")]
struct Walk<'a> {
    app: &'a App,
    names: &'a [Value],
    step: usize,
}

#[cfg(feature = "wd2")]
impl<'a> Walk<'a> {
    /// A walk on the phone of `face`, its screen drawn from now on: the core draws none before the page has a place for it.
    fn on(app: &'a App, face: &'a Value) -> Walk<'a> {
        app.send(json!({ "type": "display", "scale": 1, "dim": false }));
        let names = face["names"].as_array().expect("its keys");
        Walk { app, names, step: 0 }
    }

    /// The phone's own time, by the next status from `ms` on.
    fn at(&self, ms: u64) -> u64 {
        let (st, _) = self.app.next("the phone's time", |e| {
            e["type"] == "status" && e["guest_ms"].as_u64().is_some_and(|t| t >= ms)
        });
        st["guest_ms"].as_u64().expect("its time")
    }

    /// `ms` of the phone's time, then its screen kept.
    fn wait(&mut self, ms: u64) {
        self.at(self.at(0) + ms);
        self.keep("wait");
    }

    /// Each of `names` pressed for 100 ms, and on once the screen has stood still for 600 ms, after 5 s at the latest: a
    /// cursor blinks for ever.
    fn keys(&mut self, names: &str) {
        for name in names.split_whitespace() {
            let key = self.names.iter().position(|n| n == name);
            let key = key.unwrap_or_else(|| panic!("no {name}"));
            self.app
                .send(json!({ "type": "phone", "cmd": "hold", "key": key, "ms": 100 }));
            let from = self.at(0);
            let (mut seen, mut since, mut now) = (self.screen(), from, from);
            while now < since + 600 && now < from + 5_000 {
                now = self.at(now + 1);
                let screen = self.screen();
                if screen != seen {
                    (seen, since) = (screen, now);
                }
            }
            self.keep(name);
        }
    }

    fn screen(&self) -> Vec<u8> {
        self.app.screen.lock().unwrap().clone()
    }

    /// The screen between its status pane and its soft keys.
    fn pane(&self) -> Vec<u8> {
        let m = self.screen();
        let row = 4 * usize::from(u16::from_le_bytes([m[2], m[3]]));
        m[FRAME_HEADER..][60 * row..188 * row].to_vec()
    }

    fn keep(&mut self, what: &str) {
        self.step += 1;
        let m = self.screen();
        let side = |at: usize| u16::from_le_bytes([m[at], m[at + 1]]);
        let mut picture = format!("P6 {} {} 255\n", side(2), side(4)).into_bytes();
        picture.extend(m[FRAME_HEADER..].chunks_exact(4).flat_map(|p| &p[..3]));
        let name = format!("step-{:02}-{what}.ppm", self.step);
        std::fs::write(self.app.out.with_file_name(name), picture).unwrap();
    }
}

/// Files and programs given to a running 7610 go over its USB cable. The PC puts the cable in by itself, in the place of a
/// headset, which is said. A picture goes to its folder, and a name the phone has already is asked about. A Java app and a
/// Symbian one, added together, bring up the phone's installer one after the other, and are installed once its questions are
/// answered. An app the phone's person says No to is not, and leaves no file once it is taken off the list. The cable comes
/// out again by itself, with nothing in its place before too, and one that the person put in stays.
#[cfg(feature = "wd2")]
#[test]
#[ignore = "a firmware trial: the long tier's features-wd2-app-card step (cargo xtask validate --tier long)"]
fn a_running_phone_takes_files_and_programs_over_its_usb_cable() {
    use ngfxe_content::fixture;

    let Some(die) = support::die_of("rh51-v4.0421.4", "a_running_phone_takes_files_and_programs") else {
        return;
    };
    let app = App::start("native-files-usb", &die);
    let files = [
        ("Lake.gif", fixture::gif()),
        ("Boat.gif", fixture::gif()),
        ("Kite.gif", fixture::gif()),
        ("NgUsb.jar", fixture::packed_jar("NgUsb", 0x0000_FFFF, "")),
        (
            "NgSis.sis",
            fixture::sis_with(
                "NgSis",
                "C:\\Nokia\\Others\\ngfxe.txt",
                b"Installed over a USB cable.\r\n",
            ),
        ),
        ("NgNo.jar", fixture::packed_jar("NgNo", 0x00FF_0000, "")),
    ];
    for (name, bytes) in &files {
        std::fs::write(app.out.join(name), bytes).unwrap();
    }
    let give_all = |names: &[&str]| {
        let paths: Vec<_> = names.iter().map(|n| app.out.join(n)).collect();
        app.send(json!({ "type": "drop", "paths": paths }));
    };
    let give = |name: &str| give_all(&[name]);
    let (phone, options) = app.made(&die.display().to_string(), "Cable", "lle");
    app.send(json!({ "type": "open", "key": phone, "options": options, "from": "kept", "dsp": "lle" }));
    let face = app.next("opened", |e| e["type"] == "opened").0["face"].clone();
    app.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    let mut screens = Walk::on(&app, &face);

    // the phone's own time by its status, and the queue and the notices on the way there
    let queue = std::cell::RefCell::new(json!({ "items": [] }));
    let notices = std::cell::RefCell::new(Vec::new());
    let status = |ms: u64| {
        let (st, _) = app.next("the phone's time", |e| {
            match e["type"].as_str() {
                Some("content") => queue.replace(e.clone()),
                Some("notice") => {
                    notices.borrow_mut().push(e["text"].clone());
                    Value::Null
                }
                // an installer that still closes takes no file: how often it was asked, and when
                Some("log") => {
                    let lines = e["lines"].as_array().into_iter().flatten().filter_map(Value::as_str);
                    for l in lines.filter(|l| l.ends_with(": asked again")) {
                        eprintln!("native_files: {l}");
                    }
                    Value::Null
                }
                _ => Value::Null,
            };
            e["type"] == "status" && e["guest_ms"].as_u64().is_some_and(|t| t >= ms)
        });
        st
    };
    let now = || status(0)["guest_ms"].as_u64().expect("its time");
    let wait = |ms: u64| status(now() + ms);
    let key = |name: &str| {
        let names = face["names"].as_array().expect("its keys");
        let k = names.iter().position(|n| n == name);
        let k = k.unwrap_or_else(|| panic!("no {name}"));
        app.send(json!({ "type": "phone", "cmd": "hold", "key": k, "ms": 100 }));
        wait(600);
    };
    // the stage of the queue's `k`-th item, else of its last, once it is one of `ends`
    let until_of = |k: Option<usize>, ends: &[&str]| {
        let by = now() + 180_000;
        loop {
            let st = wait(500);
            let stage = queue.borrow()["items"]
                .as_array()
                .and_then(|i| k.map_or_else(|| i.last(), |k| i.get(k)))
                .map(|i| i["stage"].clone());
            if let Some(s) = stage.filter(|s| ends.iter().any(|e| s["stage"] == *e || s["ask"]["what"] == *e)) {
                return s;
            }
            assert!(
                st["guest_ms"].as_u64().is_some_and(|t| t < by),
                "{ends:?}: {}",
                queue.borrow()
            );
        }
    };

    let until = |ends: &[&str]| until_of(None, ends);

    // whether the cable has the headset's place
    let pop_port = |when: &str, cable: bool| {
        let st = wait(1_000);
        assert_eq!(
            (&st["usb_cable"], &st["headset"]),
            (&json!(cable), &json!(!cable)),
            "{when}"
        );
    };

    status(61_000);
    // the operator's settings came as a message, whose note would take the installer's keys: Exit
    let note = screens.pane();
    screens.keep("note");
    key("rsk");
    wait(2_000);
    let idle = screens.pane();
    screens.keep("idle");
    assert!(idle != note, "a note stood");
    key("headset");
    assert_eq!(wait(2_000)["headset"], true);

    give("Lake.gif");
    let s = until(&["installed", "refused"]);
    assert_eq!(s["stage"], "installed", "{s}");
    let room = "The headset is out of the Pop-Port for the USB cable. It goes back in by itself.";
    assert_eq!(notices.borrow().iter().filter(|n| *n == room).count(), 1);
    pop_port("the picture is there", false);
    give("Lake.gif");
    assert_eq!(until(&["name_taken", "installed", "refused"])["name"], "Lake.gif");
    let item = queue.borrow()["items"][1]["id"].clone();
    app.send(json!({ "type": "content", "cmd": { "op": "name", "item": item, "replace": false } }));
    assert_eq!(until(&["installed", "refused"])["stage"], "installed");

    // the second one comes while the installer closes after the first
    let apps = ["NgUsb.jar", "NgSis.sis"];
    give_all(&apps);
    let mut last = now();
    for (k, name) in (2..).zip(apps) {
        let mut answers = 0;
        let s = until_of(Some(k), &["install", "refused"]);
        assert_eq!(s["ask"]["what"], "install", "{name}: {s}");
        eprintln!("native_files: {name} at the installer after {} ms", now() - last);
        pop_port(name, true);
        let by = now() + 120_000;
        loop {
            // a question stands, a bar moves; with the installer gone, the key would be the idle screen's
            let seen = screens.pane();
            let st = wait(1_000);
            let s = until_of(Some(k), &["install", "installed", "refused"]);
            if s["stage"] == "installed" {
                let (title, _) = name.split_once('.').unwrap();
                assert_eq!(s["words"], format!("{title}: in Menu"), "nothing is left to answer");
                break;
            }
            assert_eq!(s["ask"]["what"], "install", "{name}: {s}");
            assert!(
                st["guest_ms"].as_u64().is_some_and(|t| t < by),
                "{name}, {answers} answers: {}",
                queue.borrow()
            );
            let stands = screens.pane();
            if stands == seen && stands != idle {
                screens.keep(name);
                key("lsk");
                answers += 1;
            }
        }
        assert!(answers >= 2, "{name}: {answers} answers");
        eprintln!("native_files: {name} installed over the USB cable after {answers} answers");
        last = now();
    }
    // the cable goes now: what the phone shows of it
    for _ in 0..4 {
        screens.keep("cable-out");
        wait(500);
    }
    pop_port("both are installed", false);
    wait(4_000);

    // a No, which tells the PC nothing: the page reads the phone's list, and says that the app is not there
    give("NgNo.jar");
    until(&["install", "refused"]);
    wait(3_000);
    key("rsk");
    wait(3_000);
    assert_eq!(until(&["install", "installed", "refused"])["stage"], "waiting_phone");
    let item = queue.borrow()["items"][4]["id"].clone();
    app.send(json!({ "type": "content", "cmd": { "op": "listed", "item": item, "there": false } }));
    assert_eq!(until(&["sent"])["late"], true);
    pop_port("its file is still on the phone", true);
    app.send(json!({ "type": "content", "cmd": { "op": "clear" } }));
    wait(6_000);
    pop_port("nothing of it is left", false);
    key("headset");
    assert_eq!(wait(2_000)["headset"], false);
    give("Boat.gif");
    assert_eq!(until(&["installed", "refused"])["stage"], "installed");
    screens.keep("nothing-was-in");
    let st = wait(2_000);
    screens.keep("nothing-was-in");
    assert_eq!(
        (&st["usb_cable"], &st["headset"]),
        (&json!(false), &json!(false)),
        "nothing was in"
    );
    // a cable the person put in is theirs
    app.send(json!({ "type": "phone", "cmd": "plug", "connector": "pop-port", "accessory": "usb-cable" }));
    assert_eq!(wait(2_000)["usb_cable"], true);
    give("Kite.gif");
    assert_eq!(until(&["installed", "refused"])["stage"], "installed");
    assert_eq!(wait(6_000)["usb_cable"], true, "a person's cable stays after a file");
    give("NgNo.jar");
    until(&["install", "refused"]);
    app.send(json!({ "type": "content", "cmd": { "op": "cancel_all" } }));
    let s = until(&["cancelled"]);
    eprintln!("native_files: a program said No to, given again and cancelled: {s}");
    assert_eq!(wait(6_000)["usb_cable"], true, "a person's cable stays after a cancel");
    app.stop();
}

/// Files sent to a 7610 while it asks for the time and the date: it takes notice of no cable before it has its answers.
/// It asks at a start whose clock is lost, as one an old version kept without the chip's registers. The queue says so
/// as the cable goes out and in again for the second time, and from then on it stays in. The file waits for longer than
/// one job looks for the phone, and goes by itself after the answers. One that is cancelled while it waits never goes.
/// A file sent as the phone starts, its questions answered long ago, goes too.
#[cfg(feature = "wd2")]
#[test]
#[ignore = "a firmware trial: the long tier's features-wd2-app-card step (cargo xtask validate --tier long)"]
fn a_file_sent_while_the_phone_asks_for_the_time_waits_for_the_answers() {
    use std::cell::{Cell, RefCell};

    let Some(die) = support::die_of("rh51-v4.0421.4", "a_file_sent_while_the_phone_asks") else {
        return;
    };
    let app = App::start("native-files-first", &die);
    for name in ["Boat.gif", "Lake.gif", "Hill.gif", "Tree.gif", "Kite.gif"] {
        std::fs::write(app.out.join(name), ngfxe_content::fixture::gif()).unwrap();
    }
    let (phone, options) = app.made(&die.display().to_string(), "First", "lle");
    let now = ngfxe_host::clock::unix_now().expect("after 1970");
    let clock = format!("seconds=32400\nrtcmar=0x00\nrtchar=0x00\nrtccalr=0x00\nsaved_unix={now}\n");
    let slug = phone.strip_prefix("phone:").expect("a phone's key");
    std::fs::write(app.data.join(slug).join("rtc.txt"), clock).unwrap();
    app.send(json!({ "type": "open", "key": phone, "options": options, "from": "kept", "dsp": "lle" }));
    let face = app.next("opened", |e| e["type"] == "opened").0["face"].clone();
    app.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));

    // the phone's own time by its status; the queue, and how often the cable went out and in again, on the way there
    let (queue, turns) = (RefCell::new(Value::Null), Cell::new(0));
    let status = |ms: u64| {
        let (st, _) = app.next("the phone's time", |e| {
            match e["type"].as_str() {
                Some("content") => _ = queue.replace(e.clone()),
                Some("log") => {
                    let lines = e["lines"].as_array().into_iter().flatten().filter_map(Value::as_str);
                    let again = lines
                        .filter(|l| l.contains("the USB cable goes out and in again"))
                        .count();
                    turns.set(turns.get() + again);
                }
                _ => {}
            }
            e["type"] == "status" && e["guest_ms"].as_u64().is_some_and(|t| t >= ms)
        });
        st["guest_ms"].as_u64().expect("its time")
    };
    let wait = |ms: u64| status(status(0) + ms);
    let lsk = || {
        let names = face["names"].as_array().expect("its keys");
        let k = names.iter().position(|n| n == "lsk").expect("a left soft key");
        app.send(json!({ "type": "phone", "cmd": "hold", "key": k, "ms": 100 }));
    };
    let give = |name: &str| app.send(json!({ "type": "drop", "paths": [app.out.join(name)] }));
    let stage = |k: usize| {
        let s = queue.borrow()["items"][k]["stage"]["stage"].clone();
        s.as_str().unwrap_or_default().to_owned()
    };
    // how long the queue's `k`-th item took to its stage `to`
    let until = |k: usize, to: &str, secs: u64| {
        let from = status(0);
        loop {
            let t = wait(250);
            if stage(k) == to {
                return t - from;
            }
            assert!(t < from + secs * 1000, "{to}: {}", queue.borrow());
        }
    };

    // the first question stands; the person cancels after longer than a job looks for the phone
    status(30_000);
    give("Boat.gif");
    until(0, "unnoticed", 15);
    wait(80_000);
    assert_eq!(stage(0), "unnoticed", "{}", queue.borrow());
    let item = queue.borrow()["items"][0]["id"].clone();
    app.send(json!({ "type": "content", "cmd": { "op": "cancel", "item": item } }));
    until(0, "cancelled", 10);
    wait(3_000);

    let before = turns.get();
    give("Lake.gif");
    let said = until(1, "unnoticed", 15);
    for _ in 0..10 {
        wait(10_000);
        assert_eq!(stage(1), "unnoticed", "{}", queue.borrow());
    }
    assert_eq!(turns.get() - before, 2, "how often the cable went out and in again");
    // after a minute the phone's screen saver stands over the question, and a key alone ends it: both answers, and a key more
    let mut keys = 0;
    while stage(1) == "unnoticed" {
        assert!(keys < 5, "still waiting after {keys} keys: {}", queue.borrow());
        lsk();
        keys += 1;
        wait(5_000);
    }
    let took = until(1, "installed", 30);
    assert_eq!(turns.get() - before, 2, "the phone noticed the cable by itself");
    eprintln!(
        "native_files: said after {said} ms, waited 100 s, {keys} keys, saved {took} ms after the last one's 5 s"
    );

    // nothing came of the first: there is no file of its name yet
    wait(20_000);
    assert_eq!(stage(0), "cancelled");
    give("Boat.gif");
    until(2, "installed", 60);

    // once it has stored its clock it asks no more: a file sent as it starts goes without anybody doing anything. It stores
    // it as the network's time comes (cut off 17.5 to 21 s after a start it asked at the next one, 8 times of 8, at 21.5 s
    // no more) and once more at its first full minute after that, by 85 s at the latest: each close here comes after both
    wait(95_000);
    for (after, name) in [(0, "Hill.gif"), (2_000, "Tree.gif"), (4_000, "Kite.gif")] {
        status(95_000);
        app.send(json!({ "type": "phone", "cmd": "close" }));
        app.next("closed", |e| e["type"] == "state" && e["state"] == "closed");
        queue.replace(Value::Null);
        app.send(json!({ "type": "open", "key": phone, "options": options, "from": "kept", "dsp": "lle" }));
        app.next("opened", |e| e["type"] == "opened");
        app.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
        let before = turns.get();
        let from = status(after);
        give(name);
        let took = until(0, "installed", 120);
        let n = turns.get() - before;
        assert!(n <= 2, "the cable went out and in again {n} times");
        eprintln!(
            "native_files: sent {from} ms after the start, saved {took} ms later, the cable out and in {n} times"
        );
    }
    app.stop();
}

/// Folders on a running 7610's drives, over its USB cable: one made in the phone's memory and one on its card, a picture
/// dropped into each while the page shows it, and each deleted again with what is in it, the phone never started anew. The
/// cable is in from the phone's start, which the phone does not notice by itself. The system's folders take none, and the
/// ones the phone keeps for each kind stay.
#[cfg(feature = "wd2")]
#[test]
#[ignore = "a firmware trial: the long tier's features-wd2-app-card step (cargo xtask validate --tier long)"]
fn a_running_phone_s_folders_change_over_its_usb_cable() {
    let Some(die) = support::die_of("rh51-v4.0421.4", "a_running_phone_s_folders_change") else {
        return;
    };
    let app = App::start("native-files-folders", &die);
    std::fs::write(app.out.join("Lake.gif"), ngfxe_content::fixture::gif()).unwrap();
    let (phone, options) = app.made(&die.display().to_string(), "Folders", "lle");
    for (c, at) in [
        (json!({ "type": "make_card", "from": "empty", "mb": 32 }), ""),
        (json!({ "type": "insert_card", "key": phone, "from": "empty" }), &*phone),
    ] {
        app.send(c);
        let (e, _) = app.next("the memory card's answer", |e| {
            assert!(e["type"] != "failed", "{e}");
            e["type"] == "memory_card" && e["key"] == at
        });
        assert_eq!(e["done"], true, "{e}");
    }
    app.send(json!({ "type": "open", "key": phone, "options": options, "from": "kept", "dsp": "lle" }));
    let face = app.next("opened", |e| e["type"] == "opened").0["face"].clone();
    assert_eq!(face["abilities"]["drives"], true, "{}", face["abilities"]);
    app.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));
    let at = |ms: u64| {
        let (st, _) = app.next("the phone's time", |e| {
            e["type"] == "status" && e["guest_ms"].as_u64().is_some_and(|t| t >= ms)
        });
        st["guest_ms"].as_u64().expect("its time")
    };
    // in from the start on: the phone does not notice such a cable, so it goes out and in again for the first folder
    app.send(json!({ "type": "phone", "cmd": "plug", "connector": "pop-port", "accessory": "usb-cable" }));
    at(65_000);

    app.send(json!({ "type": "open_files", "key": "" }));
    let folder = |v: &Value, card: bool, path: &[&str]| {
        let all = v["folders"].as_array()?;
        let is = |f: &&Value| f["held"]["path"] == json!(path) && f["held"]["card"].as_bool().unwrap_or(false) == card;
        all.iter().find(is).cloned()
    };
    let make = |into: &Value, name: &str| {
        app.send(json!({ "type": "make_folder", "folder": into, "name": name }));
        app.next("the folder's answer", |e| e["type"] == "folder_made").0
    };
    let delete = |files: &[Value], folders: &[Value]| {
        app.send(json!({ "type": "delete_files", "files": files, "folders": folders }));
        app.next("the delete's answer", |e| e["type"] == "files_deleted").0
    };
    let v = app.files("the folder for pictures", |e| {
        e["state"] == "ready" && folder(e, false, &["Nokia", "Images"]).is_some()
    });
    let images = folder(&v, false, &["Nokia", "Images"]).expect("listed");
    assert_eq!(images["stays"], true);
    let card = folder(&v, true, &[]).expect("the card's top");

    for (into, path) in [(&images, &["Nokia", "Images", "Trip"][..]), (&card, &["Trip"][..])] {
        let on_card = into["held"]["card"] == true;
        let made = make(&into["held"], "Trip");
        assert_eq!(made["path"], path.join("/"), "{made}");
        // one of that name is there already, whatever its letters' case
        let again = make(&into["held"], "TRIP");
        assert_eq!(
            again["error"], "There is a file or folder named TRIP already.",
            "{again}"
        );
        let v = app.files("the new folder", |e| folder(e, on_card, path).is_some());
        let trip = folder(&v, on_card, path).expect("listed");
        assert!(trip.get("stays").is_none(), "{trip}");

        app.send(json!({ "type": "drop_into", "folder": trip["held"] }));
        app.send(json!({ "type": "drop", "paths": [app.out.join("Lake.gif")] }));
        app.next("the picture is there", |e| {
            let last = e["items"].as_array().and_then(|i| i.last());
            let stage = last.map_or(&Value::Null, |i| &i["stage"]["stage"]);
            assert!(stage != "refused" && e["type"] != "card_files", "{e}");
            e["type"] == "content" && stage == "installed"
        });
        app.send(json!({ "type": "content", "cmd": { "op": "clear" } }));
        let lake = |e: &Value| {
            let there = |f: &&Value| f["held"]["folder"] == json!(path) && f["held"]["name"] == "Lake.gif";
            e["files"].as_array()?.iter().find(there).cloned()
        };
        let v = app.files("the picture in it", |e| lake(e).is_some());
        let lake = lake(&v).expect("listed");
        // named without what is in it, the folder stays whole
        let left = delete(&[], &[trip["held"].clone()]);
        assert_eq!((&left["files"], left["error"].is_string()), (&json!(0), true), "{left}");
        let gone = delete(&[lake["held"].clone()], &[trip["held"].clone()]);
        assert_eq!((&gone["files"], &gone["folders"]), (&json!(1), &json!(1)), "{gone}");
        assert!(gone.get("error").is_none() && gone.get("left_out").is_none(), "{gone}");
        app.files("neither of them", |e| {
            e["state"] == "ready" && folder(e, on_card, path).is_none()
        });
        eprintln!("native_files: a folder made, filled and deleted at {path:?}, on the card: {on_card}");
    }

    // what is the phone's own
    let system = json!({ "path": ["System"], "words": "System" });
    assert_eq!(make(&system, "Mine")["error"], "No folder can be made there.");
    for (files, folders) in [
        (vec![], vec![images["held"].clone()]),
        (vec![], vec![system]),
        (
            vec![json!({ "folder": ["System", "Data"], "name": "Applications.dat" })],
            vec![],
        ),
    ] {
        let kept = delete(&files, &folders);
        assert_eq!(
            (&kept["files"], &kept["error"]),
            (
                &json!(0),
                &json!("These are the phone's own files, so they stay as they are.")
            )
        );
    }
    app.stop();
}

/// A picture the 6600's person takes with its camera and sends over infrared (Options, Send, Via infrared): this computer
/// is there for the phone from its start, the page is told the file with its name and length, nothing is written before
/// it is saved, and it is saved as it came.
#[cfg(feature = "wd2")]
#[test]
#[ignore = "a firmware trial: the long tier's features-wd2-app-card step (cargo xtask validate --tier long)"]
fn a_picture_sent_from_the_phone_comes_to_the_page_and_is_saved() {
    let Some(die) = support::die_of("nhl10-v5.53.0", "a_picture_sent_from_the_phone") else {
        return;
    };
    let app = App::start("native-files-sent", &die);
    let (phone, options) = app.made(&die.display().to_string(), "Sends", "lle");
    app.send(json!({ "type": "open", "key": phone, "options": options, "from": "kept", "dsp": "lle" }));
    let face = app.next("opened", |e| e["type"] == "opened").0["face"].clone();
    assert_eq!(face["sends"]["by"], serde_json::json!(["infrared", "bluetooth"]));
    let (none, _) = app.next("the PC is there", |e| e["type"] == "received");
    assert_eq!((&none["pc"], &none["files"]), (&json!("ngfxe PC"), &json!([])));
    app.send(json!({ "type": "phone", "cmd": "full_speed", "on": true }));

    let mut walk = Walk::on(&app, &face);
    walk.at(75_000);
    // the operator's settings came as a message, whose note takes the keys: Exit
    walk.keys("rsk");
    // Menu, Connect., Infrared
    walk.keys("menu down down down down right right select right select end");
    // the camera, which the left soft key opens: a picture, then Options, Send, Via infrared
    walk.keys("lsk");
    walk.wait(3_000);
    walk.keys("select");
    walk.wait(3_000);
    walk.keys("lsk down down select down down select");

    // it may have come while the last key's wait went on
    let here = |e: &Value| e["type"] == "received" && e["files"][0]["stage"]["stage"] == "here";
    let last = app.received.borrow().clone();
    let v = if here(&last) {
        last
    } else {
        app.next("the picture", here).0
    };
    let f = &v["files"][0];
    assert_eq!((&f["name"], &f["kind"]), (&json!("Image.jpg"), &json!("jpeg")), "{v}");
    let size = f["size"].as_u64().expect("its length");
    let (b, bytes) = app.ask(json!({ "type": "file_bytes", "key": "", "id": f["id"] }));
    assert_eq!(b.get("error"), None, "{b}");
    assert_eq!((bytes.len() as u64, &bytes[..2]), (size, &[0xFF, 0xD8][..]));
    let to = app.out.join("Image.jpg");
    assert!(!to.exists(), "nothing is written before it is saved");
    let (saved, _) = app.ask(json!({ "type": "save_files", "key": "", "ids": [f["id"]] }));
    assert_eq!(
        (&saved["type"], &saved["files"]),
        (&json!("files_saved"), &json!(1)),
        "{saved}"
    );
    assert!(std::fs::read(&to).unwrap() == bytes, "the picture as it came");
    app.send(json!({ "type": "clear_received", "ids": [f["id"]] }));
    let (none, _) = app.next("the list without it", |e| e["type"] == "received");
    assert_eq!(none["files"], json!([]));
    eprintln!("native_files: Image.jpg, {size} bytes, sent from the phone and saved");
    app.stop();
}

/// The files below `at`, each by its path in small letters.
#[cfg(feature = "wd2")]
fn files_below(at: &Path, path: &str, to: &mut std::collections::BTreeMap<String, PathBuf>) {
    for e in std::fs::read_dir(at).unwrap().map(Result::unwrap) {
        let name = format!("{path}{}", e.file_name().to_string_lossy().to_lowercase());
        if e.file_type().unwrap().is_dir() {
            files_below(&e.path(), &format!("{name}/"), to);
        } else {
            to.insert(name, e.path());
        }
    }
}

/// *All files* of a 7610 and a 6600 that do not run, and with their feature of a 9500 and a 7710: C:, the card's and Z:
/// listed whole, a file of each opened, and every file of each saved in its folders, all held byte by byte to the flash image
/// as it is read here, and to the file put on the card.
#[cfg(feature = "wd2")]
#[test]
#[ignore = "a firmware trial: the long tier's features-wd2-app-card step (cargo xtask validate --tier long)"]
fn every_file_of_a_phones_drives_is_saved_as_the_image_has_it() {
    use ngfxe_fw_media::{DriveNode, Media, Rom};
    use ngfxe_media::names::{drive_file_name, own_file_name};

    const LAKE: &[u8] = b"\xFF\xD8\xFF\xE0 a picture";
    let mut builds = vec![("rh51-v4.0421.4", "E"), ("nhl10-v5.53.0", "E")];
    if cfg!(feature = "upp-omap1") {
        builds.extend([("ra2-v4.55.01", "D"), ("rm12-v02300", "D")]);
    }
    for (build, card) in builds {
        let Some(die) = support::die_of(build, "every_file_of_a_phones_drives_is_saved_as_the_image_has_it") else {
            continue;
        };
        let beside = std::fs::read(die.with_extension("nand")).unwrap_or_default();
        let mut images = None;
        let image = ngfxe_card::volumes::files_in(std::fs::read(&die).unwrap(), beside, |v| images = Some(v.bytes()));
        let image = image.unwrap_or_else(|e| panic!("{build}: {e}"));
        let rom = images.map_or_else(|| Rom::of(&image), Rom::of_images);
        let phone_memory = Media::open_with(&image, &rom)
            .unwrap_or_else(|e| panic!("{build}: {e}"))
            .nodes();

        let app = App::start("native-files-drives", &die);
        std::fs::write(app.out.join("Lake.jpg"), LAKE).unwrap();
        let (key, _) = app.made(&die.display().to_string(), "Drives", "lle");
        for (c, at) in [
            (json!({ "type": "make_card", "from": "empty", "mb": 32 }), ""),
            (json!({ "type": "insert_card", "key": key, "from": "empty" }), &*key),
            (json!({ "type": "pick_card_files" }), ""),
            (json!({ "type": "card_add", "key": key }), &*key),
        ] {
            app.send(c);
            let (e, _) = app.next("the memory card's answer", |e| {
                assert!(e["type"] != "failed", "{build}: {e}");
                e["type"] == "memory_card" && e["key"] == at
            });
            assert_eq!(e["done"], true, "{build}: {e}");
        }
        app.send(json!({ "type": "open_files", "key": key }));
        // read once when the phone was made, before it had a card, and again now
        let v = app.files("the files of the phone and its card", |e| {
            e["key"] == key && e["card"].is_object()
        });
        let drives = v["drives"].as_array().expect("its drives");
        let names: Vec<&str> = drives.iter().filter_map(|d| d["drive"].as_str()).collect();
        assert_eq!(names, ["phone", "card", "built_in"], "{build}");
        let letters: Vec<&str> = drives.iter().filter_map(|d| d["letter"].as_str()).collect();
        assert_eq!(letters, ["C", card, "Z"], "{build}");

        for d in drives {
            let drive = d["drive"].as_str().expect("a drive");
            // what is there, by its path as a save has it
            let of = |nodes: &[DriveNode], name: fn(&str) -> String| -> std::collections::BTreeMap<String, Vec<u8>> {
                let files = nodes.iter().filter(|n| !n.is_folder);
                files
                    .map(|n| {
                        let bytes = match drive {
                            "built_in" => rom.bytes(n, &image),
                            _ => n.bytes(&image),
                        };
                        let bytes = bytes.unwrap_or_else(|| panic!("{build}: {}", n.path()));
                        let path: Vec<String> = n.folder.iter().cloned().chain([name(&n.name)]).collect();
                        (path.join("/"), bytes.into_owned())
                    })
                    .collect()
            };
            let there = match drive {
                "phone" => of(&phone_memory, drive_file_name),
                "built_in" => of(rom.nodes(), own_file_name),
                _ => std::collections::BTreeMap::from([("Images/Lake.jpg".to_owned(), LAKE.to_vec())]),
            };
            let (b, list) = app.ask(json!({ "type": "file_bytes", "key": key, "id": d["list"] }));
            assert!(b.get("error").is_none(), "{build}: {b}");
            let list: Value = serde_json::from_slice(&list).expect("its list");
            let files: Vec<&Value> = list["folders"]
                .as_array()
                .expect("folders")
                .iter()
                .flat_map(|f| f["files"].as_array().expect("files"))
                .collect();
            assert_eq!(
                (files.len(), d["files"].as_u64()),
                (there.len(), Some(there.len() as u64)),
                "{build} {drive}"
            );

            // one opened by itself
            let one = files.iter().find(|f| f["size"].as_u64() > Some(0)).expect("a file");
            let (b, got) = app.ask(json!({ "type": "file_bytes", "key": key, "id": one["id"] }));
            assert!(b.get("error").is_none(), "{build}: {b}");
            assert!(there.values().any(|x| *x == got), "{build} {drive}: {}", one["name"]);

            // all of them saved, into an empty folder
            std::fs::remove_dir_all(&app.out).unwrap();
            std::fs::create_dir(&app.out).unwrap();
            let t = Instant::now();
            let ids: Vec<&Value> = files.iter().map(|f| &f["id"]).collect();
            let (s, _) = app.ask(json!({ "type": "save_files", "key": key, "ids": ids }));
            assert_eq!(
                (&s["files"], s.get("left_out")),
                (&json!(there.len()), None),
                "{build} {drive}: {s}"
            );
            let at = PathBuf::from(s["path"].as_str().expect("where"));
            if there.len() == 1 {
                assert_eq!(std::fs::read(&at).unwrap(), LAKE, "{build} {drive}");
            } else {
                let mut saved = std::collections::BTreeMap::new();
                files_below(&at, "", &mut saved);
                assert_eq!(saved.len(), there.len(), "{build} {drive}");
                // a folder that all of them lie in is not made: every file on a new 9500's C: is in `System`
                let folder = |path: &str| path.rfind('/').map_or(0, |n| n + 1);
                let first = there.keys().next().expect("a file");
                let within = there.keys().fold(&first[..folder(first)], |all, path| {
                    let same = all.split_inclusive('/').zip(path.split_inclusive('/'));
                    &all[..same.take_while(|(a, b)| a == b).map(|(a, _)| a.len()).sum()]
                });
                // to the phone a name is the same in capitals: a folder is saved by the name it was first met with, and the
                // second of two files, which the ROM's two images each have, with a number
                let second = |path: &str| match path.rsplit_once('.') {
                    Some((name, ext)) => format!("{name} (2).{ext}"),
                    None => format!("{path} (2)"),
                };
                let is = |path: &str, bytes: &[u8]| {
                    let at = saved.get(&path[within.len()..].to_lowercase());
                    at.is_some_and(|p| std::fs::read(p).is_ok_and(|b| b == bytes))
                };
                let wrong: Vec<&String> = there
                    .iter()
                    .filter(|(path, bytes)| !is(path, bytes) && !is(&second(path), bytes))
                    .map(|(path, _)| path)
                    .collect();
                assert!(
                    wrong.is_empty(),
                    "{build} {drive}: {} of {}: {wrong:?}",
                    wrong.len(),
                    there.len()
                );
            }
            eprintln!(
                "native_files: {build} {drive}: {} files, {} bytes, each as the image has it; saved in {} ms",
                there.len(),
                there.values().map(Vec::len).sum::<usize>(),
                t.elapsed().as_millis()
            );
        }
        app.stop();
    }
}
