// SPDX-License-Identifier: MPL-2.0

//! The boards' debug port: the characters software sends on UART3, gathered into the run's lines.

use alloc::string::String;

/// The longest line kept before it is printed unfinished.
const LONGEST: usize = 512;

/// A line under way. Not state: a loaded machine's line begins where it was loaded.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Console {
    line: String,
    /// Characters so far.
    pub n_chars: u64,
}

impl Console {
    /// Character `c` sent: the line it ends, if it ends one. A character outside printable ASCII is shown by its code.
    pub fn put(&mut self, c: u8) -> Option<String> {
        self.n_chars = self.n_chars.wrapping_add(1);
        match c {
            b'\r' => return None,
            b'\n' => return Some(core::mem::take(&mut self.line)),
            b' '..=b'~' | b'\t' => self.line.push(char::from(c)),
            _ => {
                use core::fmt::Write;
                let _ = write!(self.line, "\\x{c:02X}");
            }
        }
        (self.line.len() >= LONGEST).then(|| core::mem::take(&mut self.line))
    }

    /// The line under way.
    #[must_use]
    pub fn unfinished(&self) -> &str {
        &self.line
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn a_line_ends_at_its_line_feed() {
        let mut c = Console::default();
        let lines: Vec<String> = b"one\r\ntw\x01o\nthr".iter().filter_map(|&b| c.put(b)).collect();
        assert_eq!(lines, ["one", "tw\\x01o"]);
        assert_eq!((c.unfinished(), c.n_chars), ("thr", 13));
    }
}
