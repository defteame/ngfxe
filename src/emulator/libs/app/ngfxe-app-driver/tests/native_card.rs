// SPDX-License-Identifier: MPL-2.0

//! A 6230's memory card through the desktop app's native core (the `tiku` feature), on the 6230's die from `ngfxe factory`'s
//! cache laid in a phone folder of the test's own, the phone not running:
//!
//! - *Add files…* into a folder of the card (`pick_card_files`, then `card_add`): the files the host's dialog gave go on the
//!   card's file as a card reader puts them, beside a file of the same name one with a number; with no folder named each goes
//!   into its kind's own; `card_folder` makes a folder and `card_delete` takes files and folders off again; each answered
//!   with `memory_card`; what is not on the card is refused, and the phone's own memory stays as it is;
//! - *Export phone instance* of the phone with that card in its slot, one taken out and a snapshot: the zip holds them as
//!   the folder keeps them, the one taken out and the snapshot only with the history;
//! - the zip taken in by another core (dropped on its window), and by the import rule a browser's page takes a zip in by
//!   (`ngfxe_app_shell::zip::instance` and `ngfxe_app_model::travel`): the card there whole, its files read as Phone
//!   content lists them; a 128 MB card goes and comes the same way.
//!
//! Skips loudly without the die, and fails instead under `NGFXE_REQUIRE_CORPUS`.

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
use ngfxe_app_files::card::{Given, SIZES, new_card};
use ngfxe_app_files::{PhoneTime, Reader};
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_testkit::corpus::{self, CacheError};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{require_inputs, say};
use serde_json::{Value, json};

const BUILD: &str = "rh12-v0550";
const LONG: Duration = Duration::from_secs(300);

fn die_or_skip(test: &str) -> Option<PathBuf> {
    match corpus::die_or_why(BUILD) {
        Ok(d) => Some(d),
        Err(CacheError::Usage(why)) => panic!("{test}: {why}"),
        Err(e) => {
            assert!(
                !require_inputs(),
                "{test}: input absent ({e}) and NGFXE_REQUIRE_CORPUS is set"
            );
            say(&format!("SKIP {test}: {e}"));
            None
        }
    }
}

struct Tap(Mutex<Sender<Value>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v["event"].clone());
    }

    fn frame(&self, _message: Vec<u8>) {}
}

/// The host's dialogs: a save goes into the out folder under the name proposed, files are those given.
struct Answers {
    out: PathBuf,
    files: Mutex<Vec<PathBuf>>,
}

impl Dialogs for Answers {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        match &ask.pick {
            Pick::Save(name) => vec![self.out.join(name)],
            _ => self.files.lock().unwrap().clone(),
        }
    }
    fn open_folder(&self, _: &Path) {}
}

/// A core over the roots under `dir`, its dialogs `answers`.
struct App {
    core: Option<NativeCore>,
    rx: Receiver<Value>,
    phones: PathBuf,
}

impl App {
    fn start(dir: &Path, answers: Arc<Answers>, lay: impl FnOnce(&Path)) -> App {
        let roots = Roots::under(dir);
        std::fs::create_dir_all(&roots.config).unwrap();
        std::fs::create_dir_all(&roots.caches[0]).unwrap();
        let phones = roots.phones();
        std::fs::create_dir_all(&phones).unwrap();
        lay(&phones);
        let (tx, rx) = channel();
        let mut options = Options::new(roots, false);
        options.dialogs = answers;
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let app = App {
            core: Some(core),
            rx,
            phones,
        };
        app.send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        app.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        app
    }

    fn send(&self, c: Value) {
        let core = self.core.as_ref().expect("the core");
        core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
    }

    /// The first event `pick` takes; a failure on the way fails the trial with its words.
    fn next(&self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(e) if pick(&e) => return e,
                Ok(e) => assert!(e["type"] != "failed", "{what}: {e}"),
                Err(_) => panic!("{what}: nothing within {} s", LONG.as_secs()),
            }
        }
    }

    /// The answer `memory_card` to `c`, of the phone `key` (empty: files were picked).
    fn card(&self, c: Value, key: &str) -> Value {
        self.send(c);
        self.next("the memory card's answer", |e| {
            e["type"] == "memory_card" && e["key"] == key
        })
    }

    fn stop(mut self) {
        if let Some(c) = self.core.take() {
            c.stop();
        }
    }
}

/// The paths of a card file's files from the card's top, as Phone content lists them.
fn paths_of(card: &[u8]) -> Vec<String> {
    let mut reader = Reader::new("card");
    reader.card_alone(card);
    let mut out: Vec<String> = reader
        .view()
        .files
        .iter()
        .map(|f| {
            let folders = f.folder.get(1..).unwrap_or_default().join("/");
            format!("/{folders}/{}", f.view.name.as_deref().unwrap_or_default())
        })
        .collect();
    out.sort();
    out
}

/// A card's file with `files` on it (each its path and its bytes), of `mb` megabytes.
fn card_with(mb: u32, files: &[(&str, &[u8])]) -> Vec<u8> {
    let now = PhoneTime::new(2005, [1, 1, 12, 0, 0]).expect("a time");
    let sectors = SIZES.iter().find(|(m, _)| *m == mb).expect("a size").1;
    let given: Vec<Given> = files
        .iter()
        .map(|(p, b)| Given {
            path: (*p).to_owned(),
            data: Some(b.to_vec()),
            time: None,
        })
        .collect();
    new_card(sectors, now, &given).expect("a card").to_file()
}

/// The phone folder `name` under `phones` with the 6230's die and NAND, and `beside` in its media folder.
fn lay_phone(phones: &Path, name: &str, die: &Path, beside: &[(&str, Vec<u8>)]) {
    let media = phones.join(name).join("media");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::copy(die, media.join("upp.nor")).unwrap();
    if let Ok(nand) = std::fs::read(die.with_extension("nand")) {
        std::fs::write(media.join("upp.nand"), nand).unwrap();
    }
    for (file, bytes) in beside {
        std::fs::write(media.join(file), bytes).unwrap();
    }
}

/// The zip's member names and bytes.
fn members(zip: &Path) -> Vec<(String, Vec<u8>)> {
    ngfxe_app_shell::zip::read(&std::fs::read(zip).unwrap()).expect("a zip")
}

#[test]
fn files_go_on_the_card_and_come_off_it_with_the_phone_off() {
    let test = "native_card (files on and off the card)";
    let Some(die) = die_or_skip(test) else { return };
    let scratch = TempDir::new("native-card").expect("a scratch directory");
    let d = scratch.path();
    let given = d.join("given");
    std::fs::create_dir_all(&given).unwrap();
    std::fs::write(given.join("Song.mp3"), b"ID3 a song").unwrap();
    std::fs::write(given.join("Clip.3gp"), b"\0\0\0\x1cftyp3gp4 a clip").unwrap();
    let answers = Arc::new(Answers {
        out: d.to_path_buf(),
        files: Mutex::new(vec![given.join("Song.mp3"), given.join("Clip.3gp")]),
    });
    let card = card_with(32, &[("Music files/Song.mp3", b"the old song")]);
    let app = App::start(&d.join("app"), answers, |phones| {
        lay_phone(phones, "desk", &die, &[("upp.mmc", card)]);
    });
    let key = "phone:desk";
    // the host's dialog first, then onto the card: beside the song of that name, the new one numbered
    assert_eq!(app.card(json!({ "type": "pick_card_files" }), "")["done"], true);
    let folder = json!({ "path": ["Music files"], "words": "Memory card › Music files", "card": true });
    assert_eq!(
        app.card(json!({ "type": "card_add", "key": key, "folder": folder }), key)["done"],
        true
    );
    let file = app.phones.join("desk").join("media").join("upp.mmc");
    assert_eq!(
        paths_of(&std::fs::read(&file).unwrap()),
        [
            "/Music files/Clip.3gp",
            "/Music files/Song (2).mp3",
            "/Music files/Song.mp3"
        ],
        "{test}"
    );
    // the old song deleted, named as Phone content names it
    let mut reader = Reader::new(key);
    reader.card_alone(&std::fs::read(&file).unwrap());
    let held = reader
        .view()
        .files
        .iter()
        .find(|f| f.view.name.as_deref() == Some("Song.mp3"))
        .and_then(|f| f.held.clone())
        .expect("named for a delete");
    let gone = app.card(json!({ "type": "card_delete", "key": key, "files": [held] }), key);
    assert_eq!(gone["done"], true);
    assert_eq!(
        paths_of(&std::fs::read(&file).unwrap()),
        ["/Music files/Clip.3gp", "/Music files/Song (2).mp3"],
        "{test}"
    );
    // with no folder named each goes where its kind does, and the answer says where
    assert_eq!(app.card(json!({ "type": "pick_card_files" }), "")["done"], true);
    let put = app.card(json!({ "type": "card_add", "key": key }), key);
    assert_eq!(
        put["put"],
        json!(["Sounds/Song.mp3", "Videos/Clip.3gp"]),
        "{test}: {put}"
    );
    assert_eq!(
        paths_of(&std::fs::read(&file).unwrap()),
        [
            "/Music files/Clip.3gp",
            "/Music files/Song (2).mp3",
            "/Sounds/Song.mp3",
            "/Videos/Clip.3gp"
        ],
        "{test}"
    );
    // a folder made in another, then that one deleted with all in it
    let made = json!({ "type": "card_folder", "key": key, "folder": folder, "name": "New ones" });
    assert_eq!(app.card(made, key)["put"], json!(["Music files/New ones"]), "{test}");
    let whole = json!({ "type": "card_delete", "key": key, "files": [], "folders": [folder] });
    assert_eq!(app.card(whole, key)["done"], true);
    assert_eq!(
        paths_of(&std::fs::read(&file).unwrap()),
        ["/Sounds/Song.mp3", "/Videos/Clip.3gp"],
        "{test}"
    );
    // a file that is no longer there: refused in words, the card as it was
    let before = std::fs::read(&file).unwrap();
    app.send(json!({ "type": "card_delete", "key": key, "files": [held] }));
    let failed = app.next("the refusal", |e| e["type"] == "failed");
    assert!(
        failed["message"]
            .as_str()
            .is_some_and(|m| m.contains("no longer on the memory card")),
        "{failed}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), before);
    app.stop();
}

/// *Save card image…* ends with words of its own: where the image is.
#[test]
fn a_saved_card_image_says_where_it_is() {
    let scratch = TempDir::new("native-card-saved").expect("a scratch directory");
    let d = scratch.path();
    let answers = Arc::new(Answers {
        out: d.to_path_buf(),
        files: Mutex::new(Vec::new()),
    });
    // the phone is only looked up, never read: any file stands for its memory
    let die = d.join("die.nor");
    std::fs::write(&die, b"a memory").unwrap();
    let card = card_with(32, &[("Music files/Song.mp3", b"a song")]);
    let app = App::start(&d.join("app"), answers, |phones| {
        lay_phone(phones, "desk", &die, &[("upp.mmc", card)]);
    });
    app.send(json!({ "type": "save_card", "key": "phone:desk", "name": "Desk memory card.img" }));
    let said = app.next("its words", |e| e["type"] == "notice");
    let to = d.join("Desk memory card.img");
    assert_eq!(
        said["text"],
        format!("Exported: {} (the memory card's image)", to.display()).as_str(),
        "{said}"
    );
    assert_eq!(said["error"], false, "{said}");
    let saved = app.next("the save's end", |e| e["type"] == "saved");
    assert_eq!(saved["path"], to.display().to_string().as_str(), "{saved}");
    assert_eq!(std::fs::metadata(&to).unwrap().len() % 512, 0);
    app.stop();
}

#[test]
fn a_stopped_phone_s_own_memory_is_never_changed() {
    let test = "native_card (the phone's own memory)";
    let Some(die) = die_or_skip(test) else { return };
    let scratch = TempDir::new("native-card-own").expect("a scratch directory");
    let d = scratch.path();
    let song = d.join("Song.mp3");
    std::fs::write(&song, b"ID3 a song").unwrap();
    let answers = Arc::new(Answers {
        out: d.to_path_buf(),
        files: Mutex::new(vec![song]),
    });
    let card = card_with(32, &[("Music files/Song.mp3", b"a song")]);
    let app = App::start(&d.join("app"), answers, |phones| {
        lay_phone(phones, "desk", &die, &[("upp.mmc", card)]);
    });
    let key = "phone:desk";
    let media = app.phones.join("desk").join("media");
    let kept = || {
        let mut all: Vec<(PathBuf, Vec<u8>)> = std::fs::read_dir(&media)
            .unwrap()
            .map(|e| e.unwrap().path())
            .map(|p| (p.clone(), std::fs::read(p).unwrap()))
            .collect();
        all.sort();
        all
    };
    let before = kept();
    // a folder and a file of its memory, as a phone that shows its drives over a link names them
    let folder = json!({ "path": ["Nokia", "Images"], "words": "Phone memory › Nokia › Images" });
    let file = json!({ "folder": ["Nokia", "Images"], "name": "Lake.jpg", "size": 5 });
    assert_eq!(app.card(json!({ "type": "pick_card_files" }), "")["done"], true);
    for (asked, why) in [
        (json!({ "type": "card_add", "key": key, "folder": folder }), "folder"),
        (
            json!({ "type": "card_folder", "key": key, "folder": folder, "name": "Mine" }),
            "folder",
        ),
        (json!({ "type": "card_delete", "key": key, "files": [file] }), "file"),
        (
            json!({ "type": "card_delete", "key": key, "files": [], "folders": [folder] }),
            "folder",
        ),
    ] {
        app.send(asked);
        let failed = app.next("the refusal", |e| e["type"] == "failed");
        assert_eq!(
            failed["message"],
            format!("Memory card: that {why} is not on it"),
            "{test}"
        );
    }
    // and over a link there is none without a running phone
    app.send(json!({ "type": "make_folder", "folder": folder, "name": "Mine" }));
    let made = app.next("no folder", |e| e["type"] == "folder_made");
    assert!(
        made["error"].is_string() && made.get("path").is_none(),
        "{test}: {made}"
    );
    app.send(json!({ "type": "delete_files", "files": [file], "folders": [folder] }));
    let gone = app.next("no delete", |e| e["type"] == "files_deleted");
    assert!(gone["error"].is_string() && gone["files"] == 0, "{test}: {gone}");
    assert_eq!(kept(), before, "{test}");
    app.stop();
}

#[test]
fn an_export_holds_the_card_and_brings_it_back_in_either_app() {
    let test = "native_card (exported with the card)";
    let Some(die) = die_or_skip(test) else { return };
    let scratch = TempDir::new("native-card-export").expect("a scratch directory");
    let d = scratch.path();
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let answers = Arc::new(Answers {
        out: out.clone(),
        files: Mutex::new(Vec::new()),
    });
    // a 128 MB card in the slot with a megabyte of music on it, the one taken out before, and a snapshot
    let music: Vec<u8> = (0..1_000_000u32).map(|n| (n * 7 % 251) as u8).collect();
    let card = card_with(128, &[("Music files/Long.mp3", &music)]);
    let taken_out = card_with(32, &[("Images/Old.jpg", b"\xff\xd8\xff an old picture")]);
    let app = App::start(&d.join("app"), answers, |phones| {
        lay_phone(
            phones,
            "desk",
            &die,
            &[("upp.mmc", card.clone()), ("upp.mmc.out", taken_out.clone())],
        );
        let snaps = phones.join("desk").join("snapshots");
        std::fs::create_dir_all(&snaps).unwrap();
        std::fs::write(snaps.join("snap-1.snap"), b"a snapshot's bytes").unwrap();
    });
    let key = "phone:desk";
    let mut zips = Vec::new();
    for history in [true, false] {
        app.send(json!({ "type": "export", "key": key, "without_history": !history }));
        let saved = app.next("the export", |e| e["type"] == "saved");
        let zip = PathBuf::from(saved["path"].as_str().unwrap_or_else(|| panic!("{saved}")));
        let names: Vec<String> = members(&zip).into_iter().map(|(n, _)| n).collect();
        let has = |n: &str| names.iter().any(|m| m.ends_with(n));
        assert!(has("/media/upp.mmc"), "{test}: {names:?}");
        assert_eq!(
            (has("/media/upp.mmc.out"), has("/snapshots/snap-1.snap")),
            (history, history),
            "{test}: {names:?}"
        );
        let kept = members(&zip)
            .into_iter()
            .find(|(n, _)| n.ends_with("/media/upp.mmc"))
            .map(|(_, b)| b)
            .expect("the card");
        assert_eq!(kept, card, "{test}: the card whole");
        // a second export writes a second file
        let moved = out.join(format!("{}.zip", if history { "with" } else { "without" }));
        std::fs::rename(&zip, &moved).unwrap();
        zips.push(moved);
    }
    app.stop();
    // taken back in by another core, dropped on its window: the card, the one taken out and the snapshot there
    let other = App::start(
        &d.join("other"),
        Arc::new(Answers {
            out: out.clone(),
            files: Mutex::new(Vec::new()),
        }),
        |_| {},
    );
    other.send(json!({ "type": "drop", "paths": [zips[0].display().to_string()] }));
    let report = other.next("the import's report", |e| e["type"] == "import_report");
    assert_eq!(report["phones"], 1, "{test}: {report}");
    let folder = other.phones.join("desk");
    assert_eq!(std::fs::read(folder.join("media").join("upp.mmc")).unwrap(), card);
    assert_eq!(
        std::fs::read(folder.join("media").join("upp.mmc.out")).unwrap(),
        taken_out
    );
    assert!(folder.join("snapshots").join("snap-1.snap").is_file());
    let mut reader = Reader::new("phone:desk");
    reader.card_alone(&std::fs::read(folder.join("media").join("upp.mmc")).unwrap());
    let v = reader.view();
    let listed: Vec<(Vec<String>, Option<String>)> = v
        .files
        .iter()
        .map(|f| (f.folder.clone(), f.view.name.clone()))
        .collect();
    assert_eq!(
        listed,
        [(
            vec!["Memory card".to_owned(), "Music files".to_owned()],
            Some("Long.mp3".to_owned())
        )],
        "{test}: Phone content lists the card's file"
    );
    let space = v.card.expect("how full the card is");
    assert!(space.size > 127_000_000 && space.used >= 1_000_000, "{test}: {space:?}");
    other.stop();
    // as a browser's page takes the zip in: its one phone, every member through the import rule, the card whole
    let zip = std::fs::read(&zips[0]).unwrap();
    let instance = ngfxe_app_shell::zip::instance(&zip).expect("one phone instance");
    let taken: Vec<(String, Vec<u8>)> = instance
        .files
        .iter()
        .filter_map(|(rel, b)| ngfxe_app_model::travel::taken_in(rel, b).map(|t| (rel.clone(), t.into_owned())))
        .collect();
    let card_in = taken.iter().find(|(r, _)| r == "media/upp.mmc").map(|(_, b)| b.clone());
    assert_eq!(
        card_in.as_ref(),
        Some(&card),
        "{test}: the browser's import keeps the card whole"
    );
    assert!(taken.iter().any(|(r, _)| r == "media/upp.mmc.out"), "{test}");
    // and a zip as a browser's export writes one (the same writer, piece by piece) comes into the desktop as one of its own
    let mut stream = ngfxe_app_shell::zip::Stream::new();
    let mut pieces = Vec::new();
    for (rel, b) in &instance.files {
        if let Some(out) = ngfxe_app_model::travel::given_out(rel, b, true) {
            // the header, then the bytes, as the page gives them out
            pieces.extend(stream.file(&format!("web-desk/{rel}"), &out, 1_790_000_000).unwrap());
            pieces.extend_from_slice(&out);
        }
    }
    pieces.extend(stream.finish().unwrap());
    let from_web = d.join("from-the-web.zip");
    std::fs::write(&from_web, &pieces).unwrap();
    let third = App::start(
        &d.join("third"),
        Arc::new(Answers {
            out,
            files: Mutex::new(Vec::new()),
        }),
        |_| {},
    );
    third.send(json!({ "type": "drop", "paths": [from_web.display().to_string()] }));
    let report = third.next("the import's report", |e| e["type"] == "import_report");
    assert_eq!(report["phones"], 1, "{test}: {report}");
    assert_eq!(
        std::fs::read(third.phones.join("web-desk").join("media").join("upp.mmc")).unwrap(),
        card,
        "{test}: a browser's export brings the card to the desktop"
    );
    third.stop();
}
