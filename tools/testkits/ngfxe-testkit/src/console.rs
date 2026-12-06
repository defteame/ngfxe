// SPDX-License-Identifier: MPL-2.0

//! What a program run in process prints, held for the test to read: [`Buf`], one of a console's streams
//! (`ngfxe_host::console::Console::with`), shared by its clones, so the test reads it while the program runs on
//! another thread or once it has returned.

use std::io::Write;
use std::sync::{Arc, Mutex};

/// A writer the test reads back: every clone writes to and reads the same bytes.
#[derive(Clone, Debug, Default)]
pub struct Buf(Arc<Mutex<Vec<u8>>>);

impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| std::io::Error::other("a poisoned buffer"))?
            .extend_from_slice(b);
        Ok(b.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Buf {
    /// What was written so far, byte for byte (empty where a writer panicked holding it).
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        self.0.lock().map(|v| v.clone()).unwrap_or_default()
    }

    /// What was written so far, as text (UTF-8, lossy).
    #[must_use]
    pub fn text(&self) -> String {
        self.0
            .lock()
            .map(|v| String::from_utf8_lossy(&v).into_owned())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::Buf;

    #[test]
    fn every_clone_writes_and_reads_the_same_bytes() {
        let b = Buf::default();
        let mut w = b.clone();
        write!(w, "one ").unwrap();
        w.write_all(&[0xFF, b'\n']).unwrap();
        assert_eq!(b.bytes(), b"one \xFF\n");
        assert_eq!(b.text(), "one \u{FFFD}\n");
    }
}
