// SPDX-License-Identifier: MPL-2.0

//! A skin saved from the page's editor: an imported one in place (`Command::SkinSave`), or any as a copy of the
//! person's (`Command::SkinSaveCopy`, a built-in one's pictures from the page's files beside the message), each with
//! the files it brings in its message (new and replaced pictures, copies); and a new one of the person's from a
//! manifest the page made (`Command::SkinNew`, *New skin…*, its photo in its message). Both hosts' rules apply
//! (`ngfxe_app_shell::skinedit`'s `saved_with` and `saved_copy_with`: the whole package checked before anything is
//! written), over this browser's storage (`stored::save`, `stored::save_copy`, which write it whole beside the previous
//! package and swap it in), in the library's turn. Once saved, the imported list, the answer (the package and its
//! version), the library and a running phone's looks follow; refused, its failure, with nothing written.

use ngfxe_app_proto::protocol::{Event, SkinFileBytes, SkinFileCopy};
use ngfxe_app_shell::skinedit::{Brought, stored};
use wasm_bindgen::JsValue;

use super::library::{NO_STORE, store_of};
use super::{Shared, answer, failed, files};

/// The package `id` saved with the manifest `manifest` and the files it brings, answered to the request being served.
pub(super) async fn save(w: &Shared, id: &str, manifest: &str, (files, copies): (&[SkinFileBytes], &[SkinFileCopy])) {
    let Some(store) = store_of(w) else {
        failed(w, NO_STORE);
        return;
    };
    let brought = match Brought::of(files, copies) {
        Ok(b) => b,
        Err(message) => {
            failed(w, message);
            return;
        }
    };
    match stored::save(&store, id, manifest, &brought).await {
        Ok(version) => {
            super::skins::reload(w, &store).await;
            answer(
                w,
                Event::SkinSaved {
                    package: id.to_owned(),
                    error: None,
                    mine: false,
                    version: Some(version),
                },
            );
            Box::pin(super::skins::library(w)).await;
        }
        Err(message) => failed(w, message),
    }
}

/// A new package of the person's own (`Command::SkinNew`): made from the manifest `manifest` and the pictures it
/// brings (`ngfxe_app_shell::skinedit::made_new`, both hosts' rule), written under its id, answered to the request
/// being served with its id and version; refused, its failure, with nothing written.
pub(super) async fn make_new(w: &Shared, manifest: &str, files: &[SkinFileBytes]) {
    let Some(store) = store_of(w) else {
        failed(w, NO_STORE);
        return;
    };
    let brought = match Brought::of(files, &[]) {
        Ok(b) => b,
        Err(message) => {
            failed(w, message);
            return;
        }
    };
    match stored::make_new(&store, manifest, &brought).await {
        Ok((id, version)) => {
            super::skins::reload(w, &store).await;
            answer(
                w,
                Event::SkinSaved {
                    package: id,
                    error: None,
                    mine: false,
                    version: Some(version),
                },
            );
            Box::pin(super::skins::library(w)).await;
        }
        Err(message) => failed(w, message),
    }
}

/// A save as a copy (`Command::SkinSaveCopy`): the package it copies, the copy's manifest, a built-in package's
/// pictures the page's files beside the message (`handles`, named by `paths`), whether one of the person's own is
/// replaced, and the files the save brings in its message.
pub(super) struct Copy<'a> {
    pub(super) from: &'a str,
    pub(super) manifest: &'a str,
    pub(super) paths: &'a [String],
    pub(super) handles: &'a [JsValue],
    pub(super) replace: bool,
    pub(super) files: &'a [SkinFileBytes],
    pub(super) copies: &'a [SkinFileCopy],
}

/// The package `c.from` saved as a copy ([`Copy`](struct@Copy)), answered to the request being served.
pub(super) async fn save_copy(w: &Shared, c: Copy<'_>) {
    let Some(store) = store_of(w) else {
        failed(w, NO_STORE);
        return;
    };
    let brought = match Brought::of(c.files, c.copies) {
        Ok(b) => b,
        Err(message) => {
            failed(w, message);
            return;
        }
    };
    let mut page_files = Vec::new();
    for (i, h) in c.handles.iter().enumerate() {
        let name = c.paths.get(i).cloned().unwrap_or_else(|| files::name_of(h, ""));
        match files::read(h).await {
            Ok(bytes) => page_files.push((name, bytes)),
            Err(e) => {
                failed(w, format!("{name}: not read: {e}"));
                return;
            }
        }
    }
    match stored::save_copy(&store, c.from, page_files, c.manifest, (c.replace, &brought)).await {
        Ok((id, version)) => {
            super::skins::reload(w, &store).await;
            answer(
                w,
                Event::SkinSaved {
                    package: id,
                    error: None,
                    mine: false,
                    version: Some(version),
                },
            );
            Box::pin(super::skins::library(w)).await;
        }
        Err(message) => failed(w, message),
    }
}
