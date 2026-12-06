// SPDX-License-Identifier: MPL-2.0

//! The skin library's copies as the desktop app's native core makes them on its thread over a scratch folder: a
//! built-in package duplicated (*Duplicate*, `skin_duplicate`) and an edited built-in package saved as a copy (*Save a
//! copy…*, `skin_save_copy`), each answered to its own request, each picture the built-in package's bytes with the
//! built-in manifest's credit and terms. The built-in package is read from the copy the desktop embeds with its page
//! (`Options::page_file`: here the assets' files, by the page's paths). A reserved id and the id a copy is made from
//! are each refused. A draft kept for the editor (`skin_draft`'s `keep`) and read back (`read`), each answered to its
//! own request with the document as kept, its new pictures and copies. A package of the person's saved with the files
//! the save brings (`skin_save`'s `files` and `copies`): a new picture, a copy, the file no longer named deleted; a
//! refused save leaves the package unchanged. A new skin of the person's own made from a manifest the page made and the
//! photo in its message (`skin_new`), and opened for the editor; one under a built-in package's id refused. A built-in
//! package exported (*Export*, `skin_export`) as it ships, where the save dialog says. No firmware: no phone runs.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files and its clock"
)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::{Ask, Dialogs, NativeCore, NoDialogs, Options, Outlet, Roots};
use ngfxe_app_model::store::layout::SKINS;
use ngfxe_app_proto::protocol::PROTOCOL;
use ngfxe_app_shell::native::skins;
use ngfxe_app_shell::skin::{BUILTIN, Builtin};
use ngfxe_skin::v5::{Folder, Package, Rights};
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::scratch::TempDir;
use serde_json::{Value, json};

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

/// The desktop's embedded page, as far as the built-in packages' files go: a file a built-in package ships, by its path
/// beside the page (`/skins/<id>/<file>`), read from the assets when asked for and leaked, as an embedded page's bytes
/// are `'static` (a test's few files).
fn page_file(path: &str) -> Option<&'static [u8]> {
    let (id, name) = path.strip_prefix(&format!("/{SKINS}/"))?.split_once('/')?;
    let b = BUILTIN.iter().find(|b| b.id == id)?;
    let p = Package::parse(b.manifest).ok()?;
    if !p.shipped().contains(&name) {
        return None;
    }
    let file = repo_root().join("modules/ngfxe-assets").join(SKINS).join(id).join(name);
    let bytes = ngfxe_testkit::files::read(&file).ok()?;
    Some(Box::leak(bytes.into_boxed_slice()))
}

/// The built-in package with pictures.
fn photo_builtin() -> &'static Builtin {
    BUILTIN
        .iter()
        .find(|b| !b.pictures.is_empty())
        .expect("a built-in package with pictures")
}

/// Each view's picture's rights (its credit, licence, terms and sources), in order.
fn rights(p: &Package) -> Vec<Rights> {
    p.pictures().map(|(_, _, pic)| pic.rights.clone()).collect()
}

fn hello() -> String {
    json!({ "protocol": PROTOCOL, "command": { "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" } }).to_string()
}

/// Asks `command` as the request `req` and returns its answer (its `skin_saved` or its `failed`): the one answer with
/// that request's id, and no answer with another's meanwhile.
fn ask(core: &NativeCore, rx: &Receiver<(Value, Option<u64>)>, req: u64, command: &Value) -> Value {
    ask_for(core, rx, req, command, "skin_saved")
}

/// Asks `command` as the request `req` and returns its answer (an event of type `answer`, or its `failed`), waiting as
/// [`ask`] does.
fn ask_for(core: &NativeCore, rx: &Receiver<(Value, Option<u64>)>, req: u64, command: &Value, answer: &str) -> Value {
    core.post(json!({ "protocol": PROTOCOL, "req": req, "command": command }).to_string());
    let t = Instant::now();
    loop {
        match rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
            Ok((e, r)) if e["type"] == answer || e["type"] == "failed" => {
                assert_eq!(
                    r,
                    Some(req),
                    "request {req}'s answer told with another request's id: {e}"
                );
                return e;
            }
            Ok(_) => {}
            Err(_) => panic!("request {req}: no answer within {} s", LONG.as_secs()),
        }
    }
}

/// Every dialog answered with the one file `0` (a save dialog's).
struct SaveTo(PathBuf);

impl Dialogs for SaveTo {
    fn ask(&self, _: &Ask) -> Vec<PathBuf> {
        vec![self.0.clone()]
    }
}

/// A native core over a scratch folder, its library listed once: the scratch folder, the core's folders, the core and
/// its events.
fn started(name: &str) -> (TempDir, Roots, NativeCore, Receiver<(Value, Option<u64>)>) {
    started_with(name, |_| Arc::new(NoDialogs))
}

/// [`started`] with the dialogs `dialogs` makes of the scratch folder.
fn started_with(
    name: &str,
    dialogs: impl FnOnce(&Path) -> Arc<dyn Dialogs>,
) -> (TempDir, Roots, NativeCore, Receiver<(Value, Option<u64>)>) {
    let scratch = TempDir::new(name).expect("a scratch directory");
    let roots = Roots::under(&scratch.path().join("data"));
    std::fs::create_dir_all(&roots.config).unwrap();
    std::fs::create_dir_all(&roots.caches[0]).unwrap();
    let options = Options {
        page_file: Some(page_file),
        dialogs: dialogs(scratch.path()),
        ..Options::new(roots.clone(), false)
    };
    let (tx, rx) = channel();
    let core = NativeCore::start(options, Arc::new(Answers(Mutex::new(tx)))).unwrap();
    core.post(hello());
    let t = Instant::now();
    loop {
        match rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
            Ok((e, _)) if e["type"] == "library" && e["busy"] == false => break,
            Ok(_) => {}
            Err(_) => panic!("the library: nothing within {} s", LONG.as_secs()),
        }
    }
    (scratch, roots, core, rx)
}

#[test]
fn a_built_in_package_duplicated_and_saved_as_a_copy_keeps_its_pictures_bytes_and_terms() {
    let (_scratch, roots, core, rx) = started("native-skins-copies");
    let b = photo_builtin();
    let builtin = Package::parse(b.manifest).unwrap();
    // *Duplicate*: the built-in package as one of the person's own
    let dup = ask(
        &core,
        &rx,
        1,
        &json!({ "type": "skin_duplicate", "from": b.id, "id": "my-dup", "title": "My dup" }),
    );
    assert_eq!(
        (dup["type"].as_str(), dup["package"].as_str()),
        (Some("skin_saved"), Some("my-dup")),
        "{dup}"
    );
    assert!(dup["error"].is_null(), "{dup}");
    // *Save a copy…*: the built-in manifest as an editor kept it (its author changed), under an id of the person's own
    let mut edited: Value = serde_json::from_str(b.manifest).unwrap();
    edited["id"] = "my-copy".into();
    edited["title"] = "My copy".into();
    edited["author"] = "me".into();
    let copy = ask(
        &core,
        &rx,
        2,
        &json!({ "type": "skin_save_copy", "from": b.id, "manifest": edited.to_string() }),
    );
    assert_eq!(
        (copy["type"].as_str(), copy["package"].as_str()),
        (Some("skin_saved"), Some("my-copy")),
        "{copy}"
    );
    assert_eq!(copy["version"].as_u64(), Some(u64::from(builtin.version)), "{copy}");
    // each installed with the built-in package's pictures, byte for byte, and its views' credit and terms
    let dir = roots.skins();
    for id in ["my-dup", "my-copy"] {
        let p = skins::read(&dir, id).unwrap_or_else(|e| panic!("{id}: {e}"));
        for n in builtin.shipped() {
            let page = page_file(&format!("/{SKINS}/{}/{n}", b.id)).unwrap();
            assert_eq!(p.files.get(n).map(Vec::as_slice), Some(page), "{id}: {n}");
        }
        assert_eq!(rights(&p.package), rights(&builtin), "{id}");
    }
    assert_eq!(skins::read(&dir, "my-copy").unwrap().package.author, "me");
    // a reserved id: refused, by the duplicate and by the copy
    let reserved = ask(
        &core,
        &rx,
        3,
        &json!({ "type": "skin_duplicate", "from": b.id, "id": b.id, "title": "Again" }),
    );
    let words = reserved["error"].as_str().unwrap_or_default();
    assert!(words.contains("is a built-in skin's id"), "{reserved}");
    let mut taken = edited.clone();
    taken["id"] = b.id.into();
    let reserved = ask(
        &core,
        &rx,
        4,
        &json!({ "type": "skin_save_copy", "from": "my-dup", "manifest": taken.to_string() }),
    );
    assert_eq!(reserved["type"], "failed", "{reserved}");
    assert!(
        reserved["message"]
            .as_str()
            .unwrap_or_default()
            .contains("is a built-in skin's id"),
        "{reserved}"
    );
    // the id it is copied from: refused in words
    let own = ask(
        &core,
        &rx,
        5,
        &json!({ "type": "skin_save_copy", "from": "my-copy", "manifest": edited.to_string() }),
    );
    assert_eq!(own["type"], "failed", "{own}");
    assert!(
        own["message"]
            .as_str()
            .unwrap_or_default()
            .contains("`my-copy` is the skin it is copied from"),
        "{own}"
    );
    core.stop();
}

#[test]
fn a_built_in_package_exports_as_it_ships_from_the_embedded_copy() {
    let (scratch, _roots, core, rx) = started_with("native-skins-export", |dir| {
        Arc::new(SaveTo(dir.join("out.ngfxe-skin")))
    });
    let b = photo_builtin();
    core.post(
        json!({ "protocol": PROTOCOL, "req": 1, "command": { "type": "skin_export", "package": b.id } }).to_string(),
    );
    let t = Instant::now();
    let saved = loop {
        match rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
            Ok((e, _)) if e["type"] == "saved" || e["type"] == "failed" => break e,
            Ok((e, _)) if e["type"] == "notice" && e["error"] == true => panic!("refused: {e}"),
            Ok(_) => {}
            Err(_) => panic!("the export: no answer within {} s", LONG.as_secs()),
        }
    };
    let to = scratch.path().join("out.ngfxe-skin");
    assert_eq!(
        saved["path"].as_str(),
        Some(to.display().to_string().as_str()),
        "{saved}"
    );
    // the package as it ships: its manifest, and every file the embedded copy has, byte for byte
    let (out, _) = Folder::from_zip(&std::fs::read(&to).unwrap()).unwrap();
    let builtin = Package::parse(b.manifest).unwrap();
    assert_eq!(out.package, builtin);
    for n in builtin.shipped() {
        let page = page_file(&format!("/{SKINS}/{}/{n}", b.id)).unwrap();
        assert_eq!(out.files.get(n).map(Vec::as_slice), Some(page), "{n}");
    }
    core.stop();
}

#[test]
fn a_built_in_package_saved_as_a_copy_takes_its_draft_with_it() {
    let (_scratch, roots, core, rx) = started("native-skins-copy-draft");
    let b = photo_builtin();
    // the built-in package edited: its draft kept under the id its copy is offered
    let mut edited: Value = serde_json::from_str(b.manifest).unwrap();
    edited["id"] = "my-copy".into();
    edited["title"] = "My copy".into();
    let keep = json!({
        "type": "skin_draft", "op": "keep", "id": "my-copy", "package": b.id, "manifest": edited.to_string(),
    });
    assert_eq!(
        ask_for(&core, &rx, 1, &keep, "skin_draft_kept")["type"],
        "skin_draft_kept"
    );
    assert_eq!(skins::drafts(&roots.skin_drafts()).len(), 1);
    // saved as that copy: the copy installed, its draft gone with the save, as a save in place takes its own
    let copy = ask(
        &core,
        &rx,
        2,
        &json!({ "type": "skin_save_copy", "from": b.id, "manifest": edited.to_string() }),
    );
    assert_eq!(
        (copy["type"].as_str(), copy["package"].as_str()),
        (Some("skin_saved"), Some("my-copy")),
        "{copy}"
    );
    assert!(skins::read(&roots.skins(), "my-copy").is_ok());
    assert!(
        skins::drafts(&roots.skin_drafts()).is_empty(),
        "the copy's draft went with the save"
    );
    core.stop();
}

#[test]
fn skin_draft_keep_then_read_answers_with_the_document() {
    let (_scratch, roots, core, rx) = started("native-skins-drafts");
    let b = photo_builtin();
    // the built-in package edited: its copy's draft, under the copy's id, with the editor's block
    let doc = json!({ "id": "my-front", "title": "My front", "fits": { "products": ["AB-12"] } });
    let block = json!({ "format": 5, "mirror": { "on": true, "axes": {}, "locked": false } });
    let keep = json!({
        "type": "skin_draft", "op": "keep", "id": "my-front", "package": b.id,
        "manifest": doc.to_string(), "editor": block.to_string(),
    });
    let kept = ask_for(&core, &rx, 1, &keep, "skin_draft_kept");
    assert_eq!(kept["type"], "skin_draft_kept", "{kept}");
    assert_eq!(kept["id"], "my-front", "{kept}");
    let changed = kept["changed"].as_u64().unwrap_or(0);
    assert!(changed > 0, "{kept}");
    let read = ask_for(
        &core,
        &rx,
        2,
        &json!({ "type": "skin_draft", "op": "read", "id": "my-front" }),
        "skin_draft_read",
    );
    assert_eq!(read["type"], "skin_draft_read", "{read}");
    assert_eq!(
        (read["package"].as_str(), read["changed"].as_u64()),
        (Some(b.id), Some(changed)),
        "{read}"
    );
    let json = |v: &Value| serde_json::from_str::<Value>(v.as_str().unwrap_or("null")).unwrap();
    assert_eq!(json(&read["manifest"]), doc, "{read}");
    assert_eq!(json(&read["editor"]), block, "{read}");
    assert_eq!(read["files"], json!([]), "{read}");
    // listed beside the packages, the document's title its own
    let listed = skins::drafts(&roots.skin_drafts());
    assert_eq!(
        listed
            .iter()
            .map(|d| (d.id.as_str(), d.package.as_str(), d.title.as_str()))
            .collect::<Vec<_>>(),
        [("my-front", b.id, "My front")]
    );
    // each refused as its request's one failure: new pictures (this app takes none from its page), a built-in package's
    // id, no document, a draft that does not exist
    let mut pictures = keep.clone();
    pictures["files"] = json!([{ "name": "front.png", "bytes": "not base64!" }]);
    let e = ask_for(&core, &rx, 3, &pictures, "skin_draft_kept");
    let words = |e: &Value| e["message"].as_str().unwrap_or_default().to_owned();
    assert!(words(&e).contains("`front.png`: its bytes are not base64"), "{e}");
    let mut builtin = keep.clone();
    builtin["id"] = b.id.into();
    let e = ask_for(&core, &rx, 4, &builtin, "skin_draft_kept");
    assert!(words(&e).contains("it is edited as a copy"), "{e}");
    let e = ask_for(
        &core,
        &rx,
        5,
        &json!({ "type": "skin_draft", "op": "keep", "id": "my-front", "package": b.id }),
        "skin_draft_kept",
    );
    assert!(words(&e).contains("kept with its document"), "{e}");
    let e = ask_for(
        &core,
        &rx,
        6,
        &json!({ "type": "skin_draft", "op": "read", "id": "none" }),
        "skin_draft_read",
    );
    assert!(words(&e).contains("no skin draft none"), "{e}");
    // the draft as it was kept, whatever was refused since
    assert_eq!(
        skins::read_draft(&roots.skin_drafts(), "my-front").unwrap().changed,
        changed
    );
    // kept again with a new picture and a copy, both in the message: read back with them
    let mut more = keep.clone();
    more["files"] = json!([{ "name": "front.png", "bytes": base64(b"png bytes") }]);
    more["copies"] = json!([{ "name": "back.png", "from": "front.png" }]);
    assert_eq!(
        ask_for(&core, &rx, 7, &more, "skin_draft_kept")["type"],
        "skin_draft_kept"
    );
    let read = ask_for(
        &core,
        &rx,
        8,
        &json!({ "type": "skin_draft", "op": "read", "id": "my-front" }),
        "skin_draft_read",
    );
    assert_eq!(read["files"], json!(["front.png"]), "{read}");
    assert_eq!(
        read["copies"],
        json!([{ "name": "back.png", "from": "front.png" }]),
        "{read}"
    );
    assert_eq!(
        skins::draft_picture(&roots.skin_drafts(), "my-front", "front.png").unwrap(),
        b"png bytes"
    );
    core.stop();
}

/// Bytes as a save's message carries them.
fn base64(bytes: &[u8]) -> String {
    ngfxe_bytes::base64::base64(bytes)
}

#[test]
fn a_save_takes_the_files_it_brings_and_a_refused_one_writes_nothing() {
    let (_scratch, roots, core, rx) = started("native-skins-save-files");
    let b = photo_builtin();
    let dup = ask(
        &core,
        &rx,
        1,
        &json!({ "type": "skin_duplicate", "from": b.id, "id": "my-dup", "title": "My dup" }),
    );
    assert!(dup["error"].is_null(), "{dup}");
    let dir = roots.skins();
    let mine = skins::read(&dir, "my-dup").unwrap();
    let front = mine.package.looks[0].views()[0].picture.file.clone();
    let bytes = mine.files[&front].clone();
    let edited = |file: &str, version: u32| {
        let mut v: Value = serde_json::from_str(&mine.package.to_json()).unwrap();
        v["looks"][0]["views"][0]["picture"]["file"] = file.into();
        v["version"] = version.into();
        v.to_string()
    };
    let v = mine.package.version;
    // a new picture under a new name, its bytes in the message: the one no longer named gone
    let saved = ask(
        &core,
        &rx,
        2,
        &json!({ "type": "skin_save", "package": "my-dup", "manifest": edited("front-2.webp", v),
                 "files": [{ "name": "front-2.webp", "bytes": base64(&bytes) }] }),
    );
    assert_eq!(saved["version"].as_u64(), Some(u64::from(v) + 1), "{saved}");
    let back = skins::read(&dir, "my-dup").unwrap();
    assert_eq!(back.files.get("front-2.webp"), Some(&bytes));
    assert!(!back.files.contains_key(&front) && !dir.join("my-dup").join(&front).exists());
    // a copy: a new name for a file the package has
    let copied = ask(
        &core,
        &rx,
        3,
        &json!({ "type": "skin_save", "package": "my-dup", "manifest": edited("front-3.webp", v + 1),
                 "copies": [{ "name": "front-3.webp", "from": "front-2.webp" }] }),
    );
    assert_eq!(copied["version"].as_u64(), Some(u64::from(v) + 2), "{copied}");
    let back = skins::read(&dir, "my-dup").unwrap();
    assert_eq!(back.files.get("front-3.webp"), Some(&bytes));
    // refused, nothing written: a file the manifest names that neither has, a name brought twice
    let missing = ask(
        &core,
        &rx,
        4,
        &json!({ "type": "skin_save", "package": "my-dup", "manifest": edited("front-4.webp", v + 2) }),
    );
    assert_eq!(missing["type"], "failed", "{missing}");
    assert!(
        missing["message"]
            .as_str()
            .unwrap_or_default()
            .contains("`front-4.webp` is not in the package `my-dup`"),
        "{missing}"
    );
    let twice = ask(
        &core,
        &rx,
        5,
        &json!({ "type": "skin_save", "package": "my-dup", "manifest": edited("front-4.webp", v + 2),
                 "files": [{ "name": "front-4.webp", "bytes": base64(&bytes) }],
                 "copies": [{ "name": "front-4.webp", "from": "front-3.webp" }] }),
    );
    assert!(
        twice["message"]
            .as_str()
            .unwrap_or_default()
            .contains("is brought twice"),
        "{twice}"
    );
    assert_eq!(skins::read(&dir, "my-dup").unwrap(), back, "the package as it was");
    core.stop();
}

/// A photo of the person's own (a built-in package's first picture with one pixel changed: its bytes no built-in
/// package's), its bytes and its size.
fn own_photo(b: &Builtin) -> (Vec<u8>, usize, usize) {
    let built = Package::parse(b.manifest).unwrap();
    let file = built.looks[0].views()[0].picture.file.clone();
    let path = repo_root()
        .join("modules/ngfxe-assets")
        .join(SKINS)
        .join(b.id)
        .join(&file);
    let mut p = ngfxe_skin::picture::decode_webp(&ngfxe_testkit::files::read(&path).unwrap()).unwrap();
    p.rgb[0] ^= 0xff;
    (ngfxe_skin::picture::encode_webp(&p).unwrap(), p.width, p.height)
}

#[test]
fn a_new_skin_is_made_from_its_manifest_and_photo_and_opens_for_the_editor() {
    let (_scratch, roots, core, rx) = started("native-skins-new");
    let b = photo_builtin();
    let fits = Package::parse(b.manifest).unwrap().fits[0].clone();
    let (photo, w, h) = own_photo(b);
    let manifest = |id: &str| {
        json!({ "schema": "ngfxe.skin/5", "id": id, "title": "My phone", "version": 1, "author": "Me", "fits": [fits],
                "looks": [{ "kind": "picture", "id": "photo", "title": "Photo",
                            "views": [{ "side": "front", "picture": { "file": "front.webp", "credit": "My photo" },
                                       "frame": [0, 0, w, h] }] }] })
        .to_string()
    };
    let files = json!([{ "name": "front.webp", "bytes": base64(&photo) }]);
    let made = ask(
        &core,
        &rx,
        1,
        &json!({ "type": "skin_new", "manifest": manifest("my-phone"), "files": files }),
    );
    assert_eq!(
        (made["package"].as_str(), made["version"].as_u64()),
        (Some("my-phone"), Some(1)),
        "{made}"
    );
    let dir = roots.skins();
    assert_eq!(
        skins::read(&dir, "my-phone").unwrap().files.get("front.webp"),
        Some(&photo)
    );
    // the editor opens it, as any of the person's own
    let doc = ask_for(
        &core,
        &rx,
        2,
        &json!({ "type": "skin_open", "package": "my-phone" }),
        "skin_doc",
    );
    assert_eq!(doc["type"], "skin_doc", "{doc}");
    // refused, nothing written: a built-in package's id
    let refused = ask(
        &core,
        &rx,
        3,
        &json!({ "type": "skin_new", "manifest": manifest(b.id), "files": files }),
    );
    assert_eq!(refused["type"], "failed", "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .unwrap_or_default()
            .contains("is a built-in skin's id"),
        "{refused}"
    );
    core.stop();
}
