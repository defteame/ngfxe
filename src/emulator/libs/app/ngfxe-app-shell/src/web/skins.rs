// SPDX-License-Identifier: MPL-2.0

//! The browser's imported skins (`docs/architecture/apps.md#phone-skins`): a folder each in storage's `skins/<id>/`
//! (OPFS, else IndexedDB), holding the manifest and the files it names. Listed ([`load`]: each folder read whole and
//! checked, an unusable one listed with why), imported from a package already read ([`install`]: checked with
//! `ngfxe-skin` first, refused with an id no imported package may take, replacing one of the same id), read back whole
//! for an export ([`read`]), deleted with their drafts ([`remove`]); the drafts beside them in `skin-drafts/<id>/`
//! ([`keep_draft`], [`read_draft`], [`draft_picture`], [`drafts`], [`discard`]); and the bytes it all takes ([`used`]).
//! Imports and kept drafts are written whole into a fresh folder swapped in. What is listed, admitted and deleted is
//! both hosts' rule ([`crate::skin`]'s `installed`, `admit`, `removable`), and the storage reads and writes are
//! [`crate::skinedit::stored`]'s over the storage trait; here it is the browser's store, as `native::skins` handles the
//! desktop's folders. The web core's requests over them are the session driver's.

use ngfxe_app_proto::protocol::{SkinDraft, SkinDraftDoc};
use ngfxe_skin::v5::Folder;

use super::store::Store;
use crate::skin::Installed;
use crate::skinedit::stored;

/// The installed packages in `store`, in their ids' order ([`Installed`]).
pub async fn load(store: &Store) -> Installed {
    stored::load(store).await
}

/// Checks a package and writes it into `skins/<id>/`; returns what it became.
///
/// # Errors
/// Why it was refused: invalid (the check's words), a built-in package's id, or the storage's.
pub async fn install(store: &Store, f: &Folder) -> Result<String, String> {
    stored::install(store, f).await
}

/// The imported package `id` read back whole.
///
/// # Errors
/// No such package, or the storage's.
pub async fn read(store: &Store, id: &str) -> Result<Folder, String> {
    stored::read(store, id).await
}

/// Deletes the imported package `id` and its draft.
///
/// # Errors
/// An id no package may have, or the storage's.
pub async fn remove(store: &Store, id: &str) -> Result<(), String> {
    stored::remove(store, id).await
}

/// The drafts in `store`, in their ids' order.
pub async fn drafts(store: &Store) -> Vec<SkinDraft> {
    stored::drafts(store).await
}

/// Discards the draft `id`.
///
/// # Errors
/// An id no draft may have, or the storage's.
pub async fn discard(store: &Store, id: &str) -> Result<(), String> {
    stored::discard(store, id).await
}

/// The draft `id` kept: its record and its new pictures, written whole.
///
/// # Errors
/// Why it may not be kept (`crate::skinedit::keepable`), or the storage's.
pub async fn keep_draft(store: &Store, id: &str, record: &str, pictures: &[(String, Vec<u8>)]) -> Result<(), String> {
    stored::keep_draft(store, id, record, pictures).await
}

/// The draft `id` read back: its record and the names of its new pictures.
///
/// # Errors
/// An id no draft may have, no such draft, a record that does not read, or the storage's.
pub async fn read_draft(store: &Store, id: &str) -> Result<SkinDraftDoc, String> {
    stored::read_draft(store, id).await
}

/// A new picture of the draft `id`: its bytes.
///
/// # Errors
/// An id no draft may have, no such picture of it, or the storage's.
pub async fn draft_picture(store: &Store, id: &str, file: &str) -> Result<Vec<u8>, String> {
    stored::draft_picture(store, id, file).await
}

/// The bytes the packages and the drafts take, each file's size as the storage knows it (no file read).
pub async fn used(store: &Store) -> u64 {
    stored::used(store).await
}
