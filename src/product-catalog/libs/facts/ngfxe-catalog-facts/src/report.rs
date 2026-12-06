// SPDX-License-Identifier: MPL-2.0

//! A check's outcome: its notes, its findings and one closing line (`ok` or `FAILED (n findings)`), each line behind
//! the check's name.

use std::fmt;

/// The outcome of one check: its findings and its notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The check it reports: every line begins with it.
    pub name: String,
    /// The findings, a line each.
    pub failures: Vec<String>,
    /// What it counted, a line each.
    pub notes: Vec<String>,
}

impl Report {
    /// An empty report of `name`.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Report {
            name: name.to_owned(),
            failures: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Adds a finding.
    pub fn fail(&mut self, msg: impl Into<String>) {
        self.failures.push(msg.into());
    }

    /// Adds a note.
    pub fn note(&mut self, msg: impl Into<String>) {
        self.notes.push(msg.into());
    }

    /// Whether it has no finding.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.failures.is_empty()
    }
}

/// The notes, the findings, the closing line; each ends in a line feed.
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = &self.name;
        for n in &self.notes {
            writeln!(f, "{name}: note: {n}")?;
        }
        for x in &self.failures {
            writeln!(f, "{name}: {x}")?;
        }
        match self.failures.len() {
            0 => writeln!(f, "{name}: ok"),
            n => writeln!(f, "{name}: FAILED ({n} finding{})", if n == 1 { "" } else { "s" }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Report;

    #[test]
    fn the_closing_line_says_how_it_ended() {
        let mut r = Report::new("x");
        assert!(r.ok());
        assert_eq!(r.to_string(), "x: ok\n");
        r.note("n");
        r.fail("one");
        r.fail("two");
        assert!(!r.ok());
        assert_eq!(r.to_string(), "x: note: n\nx: one\nx: two\nx: FAILED (2 findings)\n");
    }
}
