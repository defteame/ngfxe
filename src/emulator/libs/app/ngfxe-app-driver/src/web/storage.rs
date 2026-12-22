// SPDX-License-Identifier: MPL-2.0

//! *Storage…* in the browser: what the core's storage holds by kind, its leftovers and their removal (both hosts'
//! rules: [`ngfxe_app_shell::storage_use`]), the start-up cache cleared (the row's *Clear*), and everything removed
//! (*Clear all data*). Every file goes through the
//! store's removal, which empties it first (`ngfxe_app_shell::web::store`): a file another tab holds stays, as does one
//! this core has open (a download under way, the running phone's). *Clear all data* is refused whole while another tab
//! has a phone open ([`claim_phones`]).

use std::collections::BTreeSet;

use ngfxe_app_model::command::Notice;
use ngfxe_app_model::recent::Recent;
use ngfxe_app_model::store::layout::{DIES, PHONES, PhoneDir};
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::storage_use::{self, Dies, Listing};
use ngfxe_app_shell::web::phones::record_of;
use ngfxe_app_shell::web::store::Store;
use ngfxe_emu_proto::factory::PARTIAL;

use super::library::{image_folders, keeper_caught_up, refresh, store_of};
use super::owner::{self, Owned};
use super::{Shared, answer, failed, notice};

/// What stops *Clear all data* now: a phone running or opening.
fn busy(w: &Shared) -> Option<String> {
    let wb = w.borrow();
    (wb.phone.is_some() || wb.opening.is_some()).then(|| "Stop the phone first.".to_owned())
}

/// The storage listed, and its leftovers.
async fn listed(w: &Shared, store: &Store) -> (Listing, Vec<String>) {
    let l = storage_use::listing(store, "").await.unwrap_or_default();
    let images = image_folders(w, store).await;
    let build = crate::web::exports::build_identity();
    let left = storage_use::leftovers(&l, &images, Dies::Installed, build.as_deref());
    (l, left)
}

/// The storage's use, answered ([`Event::Storage`]).
async fn tell(w: &Shared, store: &Store) {
    let (l, left) = listed(w, store).await;
    let mut u = storage_use::use_of(&l, &left);
    u.busy = busy(w);
    answer(w, Event::Storage(Box::new(u)));
}

/// What nothing reads any more, removed as the core starts: a die cache's folder with no die (a flash image removed
/// leaves its build's folder; a revision whose die is gone keeps its stamp). The die caches alone are listed, so the
/// start is not held up; a download's part stays for the download to resume.
pub(super) async fn tidy(store: &Store) {
    let Ok(l) = storage_use::listing(store, DIES).await else {
        return;
    };
    let partial = format!("{DIES}/{PARTIAL}");
    for p in storage_use::leftovers(&l, &BTreeSet::new(), Dies::Installed, None) {
        if !(p == partial || p.starts_with(&format!("{partial}/"))) {
            let _ = store.remove(&p).await;
        }
    }
}

/// `storage`.
pub(super) async fn storage(w: &Shared) {
    match store_of(w) {
        Some(store) => tell(w, &store).await,
        None => answer(w, Event::Storage(Box::default())),
    }
}

/// `remove_leftovers`: the whole-file writes a core cut off finished first (a file emptied with its whole temporary
/// beside it gets it back: `Store::recover`), then each leftover removed but the temporaries (those left are this
/// moment's, another tab's) and the ones in use; the library listed again, then the use told.
pub(super) async fn remove_leftovers(w: &Shared) {
    let Some(store) = store_of(w) else {
        return storage(w).await;
    };
    store.recover().await;
    let (_, left) = listed(w, &store).await;
    let writing = format!("{}/", storage_use::WRITING);
    for p in left.iter().filter(|p| !p.starts_with(&writing)) {
        // in use (a download, another tab's phone): left for later
        if store.remove(p).await.is_ok() {
            w.borrow_mut()
                .images
                .retain(|k, _| !(k == p || k.starts_with(&format!("{p}/"))));
        }
    }
    Box::pin(refresh(w)).await;
    tell(w, &store).await;
}

/// `clear_cache`: the start-up cache removed (the translators' stores, `xlat/`, and the DSP programs' profiles,
/// `dsp-xlat/`) once the keeper has written what it was given, a running phone told (it writes its own again), then the
/// use told. A file another tab holds stays.
pub(super) async fn clear_cache(w: &Shared) {
    let Some(store) = store_of(w) else {
        return storage(w).await;
    };
    keeper_caught_up(w).await;
    for dir in [ngfxe_app_shell::xlat_store::DIR, ngfxe_app_shell::dsp::PROGRAMS] {
        let _ = store.remove(dir).await;
    }
    let _ = super::host::with_phone(w, |p, _| p.cache_cleared());
    tell(w, &store).await;
}

/// Every phone's folder held for *Clear all data* ([`owner::claim`], [`owner::CLAIM_MS`] for all of them together), so
/// that no other tab starts one meanwhile.
///
/// # Errors
/// Why nothing may go: the phones another tab has open, by name, or the storage's words. No folder is held then.
async fn claim_phones(w: &Shared, store: &Store) -> Result<Vec<Owned>, String> {
    let start = js_sys::Date::now();
    let folders = store
        .list(PHONES)
        .await
        .map_err(|e| format!("Nothing was deleted: {e}"))?;
    let (mut own, mut open) = (Vec::new(), Vec::new());
    for (slug, _) in folders.into_iter().filter(|(_, is_dir)| *is_dir) {
        let dir = PhoneDir::of(&slug);
        let left = (owner::CLAIM_MS - (js_sys::Date::now() - start)).max(0.0);
        match owner::claim(w, &dir, left).await {
            Some(o) => own.push(o),
            None => open.push(record_of(store, &dir).await.map_or(slug, |r| r.name)),
        }
    }
    if open.is_empty() {
        return Ok(own);
    }
    for o in own {
        o.let_go().await;
    }
    Err(storage_use::open_elsewhere(&open))
}

/// `clear_data`: every file and folder of the core's storage removed (not while a phone runs), what the core remembers
/// of them forgotten, the library listed again (empty), then the use told; what could not be removed is said. While
/// another tab has a phone open nothing goes: the request fails, naming each such phone.
pub(super) async fn clear(w: &Shared) {
    let Some(store) = store_of(w) else {
        return storage(w).await;
    };
    if busy(w).is_none() {
        let own = match Box::pin(claim_phones(w, &store)).await {
            Ok(own) => own,
            Err(why) => return failed(w, why),
        };
        let mut kept = Vec::new();
        for (name, _) in store.list("").await.unwrap_or_default() {
            if let Err(e) = store.remove(&name).await {
                kept.push(e);
            }
        }
        for o in own {
            o.let_go().await;
        }
        {
            let mut wb = w.borrow_mut();
            wb.images.clear();
            wb.recent = Recent::default();
        }
        if !kept.is_empty() {
            notice(
                w,
                Notice::error(format!("Some files are in use and stay: {}", kept.join("; "))),
            );
        }
        Box::pin(refresh(w)).await;
    }
    tell(w, &store).await;
}
