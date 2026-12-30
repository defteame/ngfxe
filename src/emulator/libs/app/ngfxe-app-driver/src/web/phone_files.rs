// SPDX-License-Identifier: MPL-2.0

//! A phone's own files in the browser (*Phone content*): its flash handed to the page's files worker, which reads, saves
//! and exports them. No reader is in this module. Each phone whose files are open has a port the page gave with
//! `open_files`, whose other end is that worker's:
//!
//! - the running phone's flash is copied from memory at each write of its kept state ([`crate::driver::FilesFeed`]),
//!   whole first, then the blocks that changed: nothing is read from storage;
//! - a phone that does not run here is read once, as *Export phone instance* reads it (its die as last committed), or
//!   its flash image where it has no memory of its own yet;
//! - which files came with the phone is kept in its folder (`prebuilt.tsv`): its text goes to the worker, or, where the
//!   folder has none, the flash image the phone was made from, and the worker sends the text back to be kept.
//!
//! Each file read for it has its time ([`library::FILE_MS`]). Where the storage does not answer, the request ends in
//! words, and the page's next one is served. Finding the phone's flash image has no such limit: an image the library has
//! not identified yet is read for it, however long that takes.
//!
//! The worker's messages are plain objects (`@ngfxe/core`'s `src/phone-files/messages.ts` types them).

use std::rc::Rc;

use js_sys::{Array, Float64Array, Object, Reflect, Uint8Array, Uint32Array};
use ngfxe_app_model::folder::PREBUILT_FILE;
use ngfxe_app_model::store::layout::PhoneDir;
use ngfxe_app_shell::cards::phone_key;
use ngfxe_app_shell::web::phones::record_of;
use ngfxe_app_shell::web::store::Store;
use ngfxe_card::volumes::{UNIT, Volume, files_in};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{MessageEvent, MessagePort};

use super::library::{self, NO_STORE, store_of};
use super::{Shared, host::with_phone, owner};
use crate::driver::{FilesFeed, Flash};

/// The largest `prebuilt.tsv` taken from a worker, bytes.
const PREBUILT_MAX: usize = 1 << 20;

/// A message for a files worker: its `type`, and its other fields.
fn message(kind: &str, fields: &[(&str, JsValue)]) -> Object {
    let m = Object::new();
    let _ = Reflect::set(&m, &"type".into(), &JsValue::from_str(kind));
    for (name, v) in fields {
        let _ = Reflect::set(&m, &JsValue::from_str(name), v);
    }
    m
}

/// Posts `m` to a files worker, its bytes transferred.
fn give(port: &MessagePort, m: &Object, bytes: Option<&Uint8Array>) {
    let t = Array::new();
    if let Some(b) = bytes {
        let b = b.buffer();
        let _ = Reflect::set(m, &"bytes".into(), &b);
        t.push(&b);
    }
    let _ = port.post_message_with_transferable(m, &t);
}

/// What a files worker has read is dropped, and `state` is where its listing stands then.
fn dropped(port: &MessagePort, state: &str) {
    give(port, &message("dropped", &[("state", state.into())]), None);
}

/// The running phone's flash to its files worker (the driver's `Host::files`).
pub(super) fn feed(port: &MessagePort, f: &FilesFeed<'_>) {
    match f {
        FilesFeed::Restored => dropped(port, "after_snapshot"),
        FilesFeed::NoFiles => dropped(port, "ready"),
        FilesFeed::Images(v) => images(port, v),
        FilesFeed::Flash(f) => flash(port, f),
        FilesFeed::Card(file, guest_us) => card(port, file, *guest_us),
        FilesFeed::Sim(file) => sim(port, *file),
    }
}

/// The phone's SIM card as its file; no bytes where there is none in.
fn sim(port: &MessagePort, file: Option<&[u8]>) {
    give(
        port,
        &message("sim", &[]),
        Some(&Uint8Array::from(file.unwrap_or_default())),
    );
}

/// The images the phone starts from, on the volume `v`: put together outside this module's memory, a unit at a time.
fn images(port: &MessagePort, v: &Volume<'_>) {
    let bytes = Uint8Array::new_with_length(v.units().saturating_mul(UNIT as u32));
    for n in 0..v.units() {
        let unit = v.unit(u16::try_from(n).unwrap_or(u16::MAX));
        let at = n * UNIT as u32;
        bytes.subarray(at, at + unit.len() as u32).copy_from(&unit);
    }
    give(port, &message("images", &[]), Some(&bytes));
}

/// The phone's memory card as its file.
fn card(port: &MessagePort, file: &[u8], guest_us: u64) {
    let m = message("card", &[("guest_us", (guest_us as f64).into())]);
    give(port, &m, Some(&Uint8Array::from(file)));
}

fn flash(port: &MessagePort, f: &Flash<'_>) {
    let len: usize = f.blocks.iter().map(|b| f.memory.block(*b).len()).sum();
    let bytes = Uint8Array::new_with_length(u32::try_from(len).unwrap_or(0));
    let mut at = 0_u32;
    for b in f.blocks.iter() {
        let block = f.memory.block(*b);
        let n = block.len() as u32;
        bytes.subarray(at, at + n).copy_from(block);
        at += n;
    }
    let blocks: Vec<u32> = f.blocks.iter().map(|b| *b as u32).collect();
    let changed: Vec<f64> = f.changed.iter().flat_map(|(b, us)| [*b as f64, *us as f64]).collect();
    let m = message(
        "flash",
        &[
            ("source", if f.kept { "kept" } else { "session" }.into()),
            ("at", js_sys::Date::now().into()),
            ("whole", f.whole.into()),
            ("running", f.running.into()),
            ("paused", f.paused.into()),
            ("followed", f.followed.into()),
            ("guest_us", (f.guest_us as f64).into()),
            ("blocks", Uint32Array::from(blocks.as_slice()).into()),
            ("changed", Float64Array::from(changed.as_slice()).into()),
        ],
    );
    give(port, &m, Some(&bytes));
}

/// A phone that does not run here, read whole: its flash, where it came from and when it was kept.
fn still(port: &MessagePort, source: &str, at: Option<f64>, die: &[u8]) {
    let m = message(
        "flash",
        &[
            ("source", source.into()),
            ("at", at.map_or(JsValue::NULL, JsValue::from_f64)),
            ("whole", true.into()),
            ("running", false.into()),
            ("paused", false.into()),
            ("followed", true.into()),
            ("guest_us", 0.into()),
            ("blocks", Uint32Array::new_with_length(0).into()),
            ("changed", Float64Array::new_with_length(0).into()),
        ],
    );
    give(port, &m, Some(&Uint8Array::from(die)));
}

/// The running phone's folder, where `key` names it (empty, or its own).
fn running(w: &Shared, key: &str) -> Option<PhoneDir> {
    let dir = PhoneDir {
        path: w.borrow().phone.as_ref()?.dir().to_owned(),
    };
    (key.is_empty() || key == phone_key(dir.slug())).then_some(dir)
}

/// `open_files`: the files worker's port kept for the phone, what is known of its pre-built files given, and its flash.
pub(super) async fn open(w: &Shared, key: &str, port: Option<MessagePort>) {
    let Some(port) = port else {
        super::failed(w, "A phone's files: the page gave no files worker");
        return;
    };
    close(w, key);
    w.borrow_mut().files.insert(key.to_owned(), port.clone());
    let Some(store) = store_of(w) else {
        failed(&port, NO_STORE);
        return;
    };
    let dir = match running(w, key) {
        Some(d) => {
            w.borrow_mut().services.files.push(port.clone());
            let _ = with_phone(w, |p, _| p.files_anew());
            d
        }
        None => match library::phone_dir(key) {
            Some(d) => d,
            None => {
                failed(&port, "No phone is running");
                return;
            }
        },
    };
    if Box::pin(prebuilt(w, &store, &dir, &port)).await.is_ok() {
        Box::pin(read(w, key)).await;
    }
}

/// The storage did not answer: the worker is told, and the request ends there.
struct Silent;

/// `read`'s answer, a file's.
async fn answered<T>(port: &MessagePort, read: impl Future<Output = T>) -> Result<T, Silent> {
    let answer = library::within(library::FILE_MS, read).await;
    answer.ok_or_else(|| {
        failed(port, &library::storage_silent());
        Silent
    })
}

/// `refresh_files`, and the first reading: the phone's flash handed over now.
pub(super) async fn read(w: &Shared, key: &str) {
    let port = w.borrow().files.get(key).cloned();
    let Some(port) = port else { return };
    let here = running(w, key);
    if here.is_some() && with_phone(w, |p, host| p.read_files(host)) == Some(true) {
        return;
    }
    let Some(store) = store_of(w) else {
        failed(&port, NO_STORE);
        return;
    };
    let Some(dir) = here.or_else(|| library::phone_dir(key)) else {
        failed(&port, "No phone is running");
        return;
    };
    let Ok(kept) = answered(&port, library::kept_card(&store, &dir)).await else {
        return;
    };
    if let Some(b) = kept {
        card(&port, &b, 0);
    }
    match Box::pin(library::kept_state(&store, &dir, |v| images(&port, v))).await {
        Ok(Some(library::KeptState { die, at, sim: card })) => {
            sim(&port, card.as_deref());
            let Ok(elsewhere) = answered(&port, owner::held(w, &dir)).await else {
                return;
            };
            still(&port, if elsewhere { "other_tab" } else { "kept" }, at, &die);
        }
        // never run, or reset: what its flash image holds
        Ok(None) => match Box::pin(image_of(w, &store, &dir, &port, |v| images(&port, v))).await {
            Ok(Some((b, _))) => still(&port, "image", None, &b),
            Ok(None) => failed(
                &port,
                "This phone has no memory of its own, and its flash image is not here",
            ),
            Err(Silent) => {}
        },
        Err(e) => failed(&port, &e),
    }
}

/// `close_files`: nothing more handed over.
pub(super) fn close(w: &Shared, key: &str) {
    let gone = w.borrow_mut().files.remove(key);
    let Some(port) = gone else { return };
    port.set_onmessage(None);
    port.close();
    let none_left = {
        let files = &mut w.borrow_mut().services.files;
        let was = files.len();
        files.retain(|p| *p != port);
        files.is_empty() && was > 0
    };
    if none_left {
        let _ = with_phone(w, |p, _| p.close_files());
    }
}

/// A phone opened while the files of the one before it are still open (it restarted): they are dropped and read again.
pub(super) fn reopened(w: &Shared) {
    let ports = w.borrow().services.files.clone();
    for port in &ports {
        dropped(port, "after_restart");
    }
    if !ports.is_empty() {
        let _ = with_phone(w, |p, host| p.read_files(host));
    }
}

/// The files could not be read, and why, for the worker to say.
fn failed(port: &MessagePort, why: &str) {
    give(port, &message("failed", &[("why", why.into())]), None);
}

/// The flash image the phone of `dir` was made from, where this browser has it, and whether it is a die the factory
/// made. What a phone with a DiskOnChip starts from there is given to `starts_from`.
async fn image_of(
    w: &Shared,
    store: &Store,
    dir: &PhoneDir,
    port: &MessagePort,
    starts_from: impl FnOnce(&Volume<'_>),
) -> Result<Option<(Vec<u8>, bool)>, Silent> {
    let Some((key, factory)) = Box::pin(library::image_key(w, store, dir)).await else {
        return Ok(None);
    };
    let Some(image) = answered(port, store.read(&key)).await?.ok().flatten() else {
        return Ok(None);
    };
    // with the NAND beside it, or of a DiskOnChip there the drive on it
    let nand = answered(port, store.read(&library::nand_of(&key))).await?;
    let read = files_in(image, nand.ok().flatten().unwrap_or_default(), starts_from);
    Ok(read.ok().map(|files| (files, factory)))
}

/// What tells the phone's pre-built files: its folder's `prebuilt.tsv`, else the flash image it was made from, whose
/// list the worker makes and sends back to be kept.
async fn prebuilt(w: &Shared, store: &Store, dir: &PhoneDir, port: &MessagePort) -> Result<(), Silent> {
    let path = format!("{}/{PREBUILT_FILE}", dir.path);
    if let Ok(Some(b)) = answered(port, store.read(&path)).await?
        && let Ok(text) = String::from_utf8(b)
    {
        give(port, &message("prebuilt", &[("tsv", text.into())]), None);
        return Ok(());
    }
    // a folder without a record holds a phone brought in by its memory alone: no image it was made from
    if answered(port, record_of(store, dir)).await?.is_none() {
        return Ok(());
    }
    let Some((image, factory)) = Box::pin(image_of(w, store, dir, port, |_| ())).await? else {
        return Ok(());
    };
    let w2 = Rc::clone(w);
    let store2 = store.clone();
    let dir2 = dir.clone();
    let kept = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
        let Some(text) = Reflect::get(&ev.data(), &"prebuilt".into())
            .ok()
            .and_then(|v| v.as_string())
            .filter(|t| t.len() <= PREBUILT_MAX)
        else {
            return;
        };
        let w = Rc::clone(&w2);
        let store = store2.clone();
        let path = path.clone();
        let dir = dir2.clone();
        wasm_bindgen_futures::spawn_local(async move {
            // the folder of a phone another tab runs is that tab's: the list is made again when next asked for
            let here = || w.borrow().phone.as_ref().is_some_and(|p| p.dir() == dir.path);
            let (own, held) = if here() {
                (None, owner::hold(&w, &dir, owner::WAIT_MS).await)
            } else {
                let Some(own) = owner::claim_unasked(&w, &dir).await else {
                    return;
                };
                (Some(own), None)
            };
            // a folder deleted meanwhile is not made again, and one whose phone another tab took over meanwhile is left
            // (IndexedDB answers only once a state on its way is kept)
            let there = store
                .exists(&format!("{}/{}", dir.path, ngfxe_app_model::folder::RECORD_FILE))
                .await;
            if there && (own.is_some() || (held.is_some() && here())) {
                let _ = store.write(&path, text.as_bytes()).await;
            }
            drop(held);
            if let Some(own) = own {
                own.let_go().await;
            }
        });
    });
    port.set_onmessage(Some(kept.as_ref().unchecked_ref()));
    // the port's own from here; it goes with the port
    kept.forget();
    give(
        port,
        &message("image", &[("factory", factory.into())]),
        Some(&Uint8Array::from(image.as_slice())),
    );
    Ok(())
}
