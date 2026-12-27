// SPDX-License-Identifier: MPL-2.0

//! *Export phone instance* of a running phone whose files the browser deleted (its disk was full, or a person cleared the
//! site's data): the zip is made from the phone as its session holds it now, all of one moment, since the phone runs on
//! with all of its memory though its folder is gone. It holds each memory, the memory card that is in, the SIM card, the
//! clock, the phone's name and its options, so an import has the phone whole. What only the folder had is gone with it: the
//! history, and a memory card taken out before.

use ngfxe_app_model::store::layout::PhoneDir;

use super::files::Archive;
use super::now_unix;
use crate::web::{Shared, with_phone};

/// What the running phone's folder has besides what is made from its session.
#[derive(Default)]
pub(in crate::web) struct OwnFiles {
    /// Its record and its options, each by its path, as this core last wrote it.
    files: Vec<(String, Vec<u8>)>,
    /// Whether a memory card taken out of the phone lies there.
    card_out: bool,
}

/// A phone starts, whose folder has `files` besides what is made from its session, and a card taken out (`card_out`).
pub(super) fn begins(w: &Shared, files: Vec<(String, Vec<u8>)>, card_out: bool) {
    w.borrow_mut().own_files = OwnFiles { files, card_out };
}

/// The folder has a file more, `bytes` at `path`.
pub(super) fn more(w: &Shared, path: String, bytes: Vec<u8>) {
    w.borrow_mut().own_files.files.push((path, bytes));
}

/// The file at `path` has `bytes` now: noted where it is one of the running phone's ([`begins`]).
pub(in crate::web) fn written(w: &Shared, path: &str, bytes: &[u8]) {
    let mut wb = w.borrow_mut();
    if let Some((_, b)) = wb.own_files.files.iter_mut().find(|(p, _)| p == path) {
        bytes.clone_into(b);
    }
}

/// The zip of the running phone, whose folder was `dir`, not yet given out, and whether a memory card that was taken out
/// went with the folder.
///
/// # Errors
/// Why nothing is exported, in Export's words: no phone runs any more, or a memory of it does not read.
pub(super) fn export(w: &Shared, dir: &PhoneDir) -> Result<(Archive, bool), String> {
    let mut zip = Archive::of(dir);
    let (own, card_out) = {
        let own = &w.borrow().own_files;
        (own.files.clone(), own.card_out)
    };
    with_phone(w, |p, _| p.whole(now_unix(), &mut |path, b| zip.file_at(path, b)))
        .unwrap_or_else(|| Err("no phone runs".to_owned()))
        .and_then(|()| own.iter().try_for_each(|(path, b)| zip.file_at(path, b)))
        .map_err(|e| format!("Export: {e}: nothing exported"))?;
    Ok((zip, card_out))
}
