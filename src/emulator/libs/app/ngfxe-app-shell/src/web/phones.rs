// SPDX-License-Identifier: MPL-2.0

//! The phone folders in the browser's storage, read and written without a machine: a folder's record (`phone.toml`)
//! read ([`record_of`]) and written ([`write_record`]), the phones' names and the folders taken ([`names`]), a new
//! phone's name and a free folder for it ([`place`]). What each phone operation writes is both hosts'
//! ([`crate::phones`]); the web core's requests over them are the session driver's.

use ngfxe_app_model::folder::{self, PhoneRecord};
use ngfxe_app_model::store::layout::{PHONES, PhoneDir};

use super::store::Store;
use crate::phones as ops;

/// A phone folder's record, when it has one that reads.
pub async fn record_of(store: &Store, dir: &PhoneDir) -> Option<PhoneRecord> {
    match store.read(&format!("{}/{}", dir.path, folder::RECORD_FILE)).await {
        Ok(Some(b)) => PhoneRecord::from_toml(&String::from_utf8_lossy(&b)),
        _ => None,
    }
}

/// Writes a phone folder's record.
///
/// # Errors
/// The storage's.
pub async fn write_record(store: &Store, dir: &PhoneDir, r: &PhoneRecord) -> Result<(), String> {
    store
        .write(&format!("{}/{}", dir.path, folder::RECORD_FILE), r.to_toml().as_bytes())
        .await
}

/// The phones' names, and the folders' slugs taken.
pub async fn names(store: &Store) -> (Vec<String>, Vec<String>) {
    let slugs: Vec<String> = store
        .list(PHONES)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, d)| *d)
        .map(|(n, _)| n)
        .collect();
    let mut names = Vec::new();
    for s in &slugs {
        if let Some(r) = record_of(store, &PhoneDir::of(s)).await {
            names.push(r.name);
        }
    }
    (names, slugs)
}

/// A new phone's name made safe and unique, and a free folder for it ([`crate::phones::place`]).
pub async fn place(store: &Store, name: &str, fallback: &str) -> (String, PhoneDir) {
    let (names, slugs) = names(store).await;
    let (name, slug) = ops::place(name, fallback, &names, &slugs);
    (name, PhoneDir::of(&slug))
}
