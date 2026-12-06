// SPDX-License-Identifier: MPL-2.0

//! The die factory's host in memory (`ngfxe_emu_factory::Host`), for trials that make a die from files they hold.

use std::collections::BTreeMap;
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
