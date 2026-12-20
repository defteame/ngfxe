// SPDX-License-Identifier: MPL-2.0

//! The die factory's hosts for trials (`ngfxe_emu_factory::Host`): one in memory, for trials that make a die from files
//! they hold ([`MemHost`]); one whose die cache is a folder, for a die a trial makes once and keeps ([`CacheHost`]).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use ngfxe_emu_factory::{FileError, Host};

/// A host in memory, each map keyed by the path under its root.
#[derive(Default)]
pub struct MemHost {
    /// The firmwares root's files.
    pub firmwares: BTreeMap<String, Vec<u8>>,
    /// The corpus root's files.
    pub corpus: BTreeMap<String, Vec<u8>>,
    /// The die cache's files.
    pub cache: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl Host for MemHost {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        self.firmwares
            .get(rel)
            .cloned()
            .ok_or_else(|| FileError::Absent(rel.to_owned()))
    }
    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        self.corpus
            .get(rel)
            .cloned()
            .ok_or_else(|| FileError::Absent(rel.to_owned()))
    }
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        self.cache.lock().unwrap().get(rel).cloned()
    }
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        self.cache.lock().unwrap().insert(rel.to_owned(), bytes.to_vec());
        Ok(())
    }
    fn remove(&self, rel: &str) {
        self.cache.lock().unwrap().remove(rel);
    }
}

/// A host whose firmwares are in memory and whose die cache is a folder (`NGFXE_CACHE`'s `dies/`, as `ngfxe factory
/// build` keeps it): a die a trial makes once, its key checked at each use, its files written atomically.
pub struct CacheHost {
    /// The firmwares root's files.
    pub firmwares: BTreeMap<String, Vec<u8>>,
    /// The die cache's folder.
    pub dies: PathBuf,
}

impl Host for CacheHost {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        self.firmwares
            .get(rel)
            .cloned()
            .ok_or_else(|| FileError::Absent(rel.to_owned()))
    }
    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(rel.to_owned()))
    }
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(ngfxe_host::files::under(&self.dies, rel)).ok()
    }
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let p = ngfxe_host::files::under(&self.dies, rel);
        ngfxe_host::files::write_atomic(&p, &ngfxe_host::files::process_tmp(&p), bytes).map_err(|e| e.to_string())
    }
    fn remove(&self, rel: &str) {
        let _ = std::fs::remove_file(ngfxe_host::files::under(&self.dies, rel));
    }
}
