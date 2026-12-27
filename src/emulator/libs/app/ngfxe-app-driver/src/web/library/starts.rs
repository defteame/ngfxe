// SPDX-License-Identifier: MPL-2.0

//! The copies a session keeps of what it started from (its replay folder's `start.nor` and the media beside it, both
//! hosts' rule: [`ngfxe_app_shell::startdie`]). Packing a die takes a start several times as long as writing it, so a
//! copy is written as it is where this browser's storage has room, and packed once the phone has stopped: with its
//! memory saved and the phones listed again, or when the page is next open and no phone runs (a tab closed first).
//!
//! The packing stands in nobody's way. It reads and packs a part at a time, keeping nothing of the copy in memory, and
//! gives up at the next part for any request, a phone's start among them: what it made of the copy goes, the request is
//! served, and the copy waits for the next quiet moment. The packed copy takes its place whole before the plain one
//! goes, whole too, so a page closed at any moment leaves a copy that reads.

use std::rc::Rc;

use js_sys::Uint8Array;
use ngfxe_app_model::folder::GZ;
use ngfxe_app_model::store::layout::{PHONES, PhoneDir};
use ngfxe_app_shell::startdie;
use ngfxe_app_shell::web::store::{Store, Whole};
use ngfxe_host::gzip::{self, Packer};
use wasm_bindgen_futures::JsFuture;

use super::power::replay_numbers;
use super::{sleep_ms, store_of};
use crate::web::{Shared, owner, serve_requests};

/// How long a phone has been stopped before its copies are packed, ms.
pub(super) const STOPPED_MS: i32 = 1_000;

/// How long a page has been open before copies left from before are packed, ms: after what it loads at its start.
pub(super) const OPENED_MS: i32 = 5_000;

/// The copies of one start.
pub(super) struct Copies {
    /// What the storage has room for, bytes: none where a file does not take its place whole.
    room: u64,
    /// Those written as they are.
    plain: Vec<String>,
}

impl Copies {
    /// Of a start about to be made.
    pub(super) async fn new(store: &Store) -> Copies {
        let room = if store.moves_files() { store.room().await } else { None };
        Copies {
            room: room.unwrap_or(0),
            plain: Vec::new(),
        }
    }

    /// Keeps `bytes` as a replay folder's copy by the name its session's log gives (`copy`): as they are where there is
    /// room ([`startdie::kept_as_is`]), else, or where the storage refuses that, packed beside that name ([`GZ`]).
    ///
    /// # Errors
    /// The storage's.
    pub(super) async fn keep(&mut self, store: &Store, copy: &str, bytes: &[u8]) -> Result<(), String> {
        let len = bytes.len() as u64;
        if startdie::kept_as_is(len, self.room) {
            if store.write(copy, bytes).await.is_ok() {
                self.room -= len;
                self.plain.push(copy.to_owned());
                return Ok(());
            }
            // full before the browser's estimate says so
            self.room = 0;
        }
        store.write(&format!("{copy}{GZ}"), &gzip::pack(bytes)).await
    }

    /// Packs those written as they are at once, for a phone whose memory the storage has no room for beside them.
    /// Whether that made any. Where a packed one doesn't fit beside the plain one either, the plain one goes first, and
    /// only there a page closed in between leaves the session's log without its copy.
    pub(super) async fn make_room(&mut self, store: &Store) -> bool {
        self.room = 0;
        let mut made = false;
        for copy in core::mem::take(&mut self.plain) {
            let Ok(Some(bytes)) = store.read(&copy).await else {
                continue;
            };
            let (at, packed) = (format!("{copy}{GZ}"), gzip::pack(&bytes));
            if store.write(&at, &packed).await.is_ok() {
                made |= store.remove_whole(&copy).await.is_ok();
            } else if store.remove_whole(&copy).await.is_ok() {
                if store.write(&at, &packed).await.is_ok() {
                    made = true;
                } else {
                    // refused for another reason than its size: as it was
                    let _ = store.write(&copy, &bytes).await;
                }
            }
        }
        made
    }
}

/// Has the plain copies in the phones' folders packed `ms` from now, or as soon after as nothing else is to be done
/// here; not while a phone runs, whose stop asks again.
pub(in crate::web) fn pack_soon(w: &Shared, ms: i32) {
    if core::mem::replace(&mut w.borrow_mut().packing, true) {
        return;
    }
    let w = Rc::clone(w);
    wasm_bindgen_futures::spawn_local(async move {
        let mut wait = ms;
        loop {
            sleep_ms(wait).await;
            if powered(&w) || (quiet(&w) && Box::pin(pack_all(&w)).await) {
                break;
            }
            wait = STOPPED_MS;
        }
        w.borrow_mut().packing = false;
    });
}

/// Whether a phone runs here, or opens.
fn powered(w: &Shared) -> bool {
    let wb = w.borrow();
    wb.phone.is_some() || wb.opening.is_some()
}

/// Whether nothing else is to be done here: no phone, none being let go, no request, nothing left to write.
fn quiet(w: &Shared) -> bool {
    let wb = w.borrow();
    !(wb.phone.is_some()
        || wb.opening.is_some()
        || wb.probe.is_some()
        || wb.letting_go > 0
        || wb.keeping
        || wb.services.busy
        || !wb.requests.is_empty())
}

/// Packs every plain copy in the folders of the phones that run in no tab. `false`: something else is to be done first.
async fn pack_all(w: &Shared) -> bool {
    let Some(store) = store_of(w) else { return true };
    if !store.moves_files() {
        return true;
    }
    for (slug, is_dir) in store.list(PHONES).await.unwrap_or_default() {
        let dir = PhoneDir::of(&slug);
        if !is_dir || owner::elsewhere(w, &dir).await {
            continue;
        }
        let replays = dir.replays();
        for n in replay_numbers(&store, &replays).await {
            let folder = format!("{replays}/{n}");
            for (name, is_dir) in store.list(&folder).await.unwrap_or_default() {
                if is_dir || !startdie::packed_later(&name) {
                    continue;
                }
                if !pack(w, &store, &dir, &format!("{folder}/{name}")).await {
                    return false;
                }
            }
        }
    }
    true
}

/// Packs the plain copy `path` of the phone in `dir` in a request's place, so none is served while its files are on
/// their way; one asked meanwhile is served as soon as they are gone. A copy that cannot be packed now (a full storage,
/// another tab's phone) stays as it is. `false`: something else is to be done first.
async fn pack(w: &Shared, store: &Store, dir: &PhoneDir, path: &str) -> bool {
    if !quiet(w) {
        return false;
    }
    w.borrow_mut().services.busy = true;
    let done = pack_one(w, store, dir, path).await;
    w.borrow_mut().services.busy = false;
    serve_requests(w);
    done
}

/// [`pack`], the requests held.
async fn pack_one(w: &Shared, store: &Store, dir: &PhoneDir, path: &str) -> bool {
    let Some(file) = store.as_file(path).await else {
        return true;
    };
    let Ok(packed) = store.begin(&format!("{path}{GZ}")).await else {
        return true;
    };
    match write_packed(w, &file, &packed).await {
        Ok(true) => {
            put(w, store, dir, path, &file, packed).await;
            true
        }
        r => {
            packed.abandon().await;
            r.is_err()
        }
    }
}

/// Packs `file` into `packed`, a part at a time. `Ok(false)`: a request waits.
///
/// # Errors
/// The storage's.
async fn write_packed(w: &Shared, file: &web_sys::File, packed: &Whole) -> Result<bool, String> {
    let said = |e| ngfxe_app_shell::web::store::js_err(&e);
    let len = file.size() as u64;
    let (mut packer, mut read, mut written) = (Packer::new(gzip::PIECE), 0, 0);
    let mut write = |b: &[u8]| {
        packed.file().write_at(written, b)?;
        written += b.len() as u64;
        Ok::<(), String>(())
    };
    while read < len {
        if !w.borrow().requests.is_empty() {
            return Ok(false);
        }
        let end = (read + gzip::PIECE as u64).min(len);
        let part = file.slice_with_f64_and_f64(read as f64, end as f64).map_err(said)?;
        let part = JsFuture::from(part.array_buffer()).await.map_err(said)?;
        packer.feed(&Uint8Array::new(&part).to_vec());
        write(&packer.take())?;
        read = end;
    }
    write(&packer.finish())?;
    Ok(true)
}

/// The packed copy `packed` in the place of the plain one at `path`, which was read as `file`: not where another tab
/// runs the phone or changes its folder, nor where another copy lies there by now.
async fn put(w: &Shared, store: &Store, dir: &PhoneDir, path: &str, file: &web_sys::File, packed: Whole) {
    let own = owner::claim_unasked(w, dir).await;
    let as_read = |f: web_sys::File| f.size() == file.size() && f.last_modified() == file.last_modified();
    if own.is_none() || !store.as_file(path).await.is_some_and(as_read) {
        packed.abandon().await;
    } else if packed.commit().await.is_ok() {
        // refused: both stay, the plain one read first, and it is packed again another time
        let _ = store.remove_whole(path).await;
    }
    if let Some(own) = own {
        own.let_go().await;
    }
}
