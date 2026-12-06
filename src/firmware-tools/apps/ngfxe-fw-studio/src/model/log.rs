// SPDX-License-Identifier: MPL-2.0

//! The studio's log: the newest lines in a bounded ring, with a count of the lines dropped.

use std::collections::VecDeque;

/// The newest `cap` lines.
#[derive(Clone, Debug)]
pub struct LogTail {
    lines: VecDeque<String>,
    cap: usize,
    dropped: u64,
}

impl Default for LogTail {
    /// A tail of 256 lines.
    fn default() -> Self {
        LogTail::new(256)
    }
}

impl LogTail {
    /// A tail of at most `cap` lines (at least 1).
    #[must_use]
    pub fn new(cap: usize) -> LogTail {
        LogTail {
            lines: VecDeque::new(),
            cap: cap.max(1),
            dropped: 0,
        }
    }

    /// Adds a line, dropping the oldest when full.
    pub fn push(&mut self, line: impl Into<String>) {
        if self.lines.len() == self.cap {
            self.lines.pop_front();
            self.dropped += 1;
        }
        self.lines.push_back(line.into());
    }

    /// The lines, oldest first.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    /// The last `n` lines, oldest first, as one text.
    #[must_use]
    pub fn text(&self, n: usize) -> String {
        let skip = self.lines.len().saturating_sub(n);
        let mut s = String::new();
        for l in self.lines.iter().skip(skip) {
            s.push_str(l);
            s.push('\n');
        }
        s
    }

    /// Lines dropped from the front so far.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Lines held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// None held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_and_counts_the_rest() {
        let mut t = LogTail::new(3);
        for i in 0..5 {
            t.push(format!("l{i}"));
        }
        assert_eq!(t.lines().collect::<Vec<_>>(), ["l2", "l3", "l4"]);
        assert_eq!(t.dropped(), 2);
        assert_eq!(t.text(2), "l3\nl4\n");
        assert_eq!(t.len(), 3);
    }
}
