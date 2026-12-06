// SPDX-License-Identifier: MPL-2.0

//! The host over the data roots (the in-memory host is `ngfxe_tests::factory_host`).

use super::*;

fn read_in(c: &Corpus, rel: &str) -> Result<Vec<u8>, FileError> {
    if !c.has(rel) {
        return Err(FileError::Absent(rel.to_owned()));
    }
    c.read(rel).map_err(|e| FileError::Unreadable(format!("{rel}: {e}")))
}

impl RootsHost {
    fn path(&self, rel: &str) -> PathBuf {
        ngfxe_host::files::under(&self.cache, rel)
    }
}

impl Host for RootsHost {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        read_in(&self.firmwares, rel)
    }
    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        read_in(&self.corpus, rel)
    }
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(rel)).ok()
    }
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&p, bytes).map_err(|e| e.to_string())
    }
    fn remove(&self, rel: &str) {
        let _ = std::fs::remove_file(self.path(rel));
    }
    fn progress(&self, reached: Progress) {
        self.told.lock().unwrap().push(reached);
    }
}
