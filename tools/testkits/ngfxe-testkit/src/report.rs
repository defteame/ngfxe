// SPDX-License-Identifier: MPL-2.0

//! A development program's report, in the words `cargo xtask`'s own checks print theirs: a line a note, a line a
//! finding, and one closing line — `ok`, `FAILED (n findings)` or `skipped: why` — each behind the report's name.
//!
//! The programs xtask starts for a command or a step of the gate print one: the metrics (`ngfxe-metrics`), the
//! radare2 comparison (`ngfxe-c55x-radare`) and a generator kept by its crate's tests ([`crate::generated`]). xtask
//! reads the lines back by the name ([`Report::read`]: it links none of them), so a skip stays a skip of the tier,
//! never a pass, and a finding is the step's; its own checks are reports of this type too, which it prints. The
//! lines' writer (`Display`) and their reader are here, side by side: one protocol.
//!
//! ```
//! use ngfxe_testkit::report::Report;
//!
//! let mut r = Report::new("gen it --check");
//! r.note("a.rs: current");
//! r.fail("b.rs differs: run `cargo xtask gen it`");
//! assert_eq!(
//!     r.to_string(),
//!     "gen it --check: note: a.rs: current\n\
//!      gen it --check: b.rs differs: run `cargo xtask gen it`\n\
//!      gen it --check: FAILED (1 finding)\n"
//! );
//! assert_eq!(Report::skip("gen it --check", "no corpus").to_string(), "gen it --check: skipped: no corpus\n");
//! ```

use std::fmt;

/// The outcome of one check: its findings, its notes, or the reason it was skipped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The command it is the report of (`dsp r2-compare`, `gen ts --check`): every line begins with it.
    pub name: String,
    /// The findings, a line each.
    pub failures: Vec<String>,
    /// What it counted and found in order, a line each.
    pub notes: Vec<String>,
    /// Why it did not run, when it did not: an input is absent (a corpus, a die, a tool).
    pub skipped: Option<String>,
}

impl Report {
    /// An empty report of `name`.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Report {
            name: name.to_owned(),
            failures: Vec::new(),
            notes: Vec::new(),
            skipped: None,
        }
    }

    /// A report of `name` that did not run, and why.
    #[must_use]
    pub fn skip(name: &str, why: &str) -> Self {
        let mut r = Report::new(name);
        r.skipped = Some(why.to_owned());
        r
    }

    /// Adds a finding.
    pub fn fail(&mut self, msg: impl Into<String>) {
        self.failures.push(msg.into());
    }

    /// Adds a note.
    pub fn note(&mut self, msg: impl Into<String>) {
        self.notes.push(msg.into());
    }

    /// Whether it has no finding (a skip has none).
    #[must_use]
    pub fn ok(&self) -> bool {
        self.failures.is_empty()
    }

    /// The report a program printed under `name`, read back from its output: a line a note, a line a finding, a
    /// closing line, as `Display` writes them. Lines of another name -- cargo's, the test harness's, another report's
    /// -- are not this report's. `None`: the output has no closing line of `name`, so the program ended before it
    /// reported.
    #[must_use]
    pub fn read(name: &str, text: &str) -> Option<Report> {
        let mut r = Report::new(name);
        let mut closed = false;
        let prefix = format!("{name}: ");
        for line in text.lines() {
            let Some(rest) = line.strip_prefix(&prefix) else {
                continue;
            };
            if let Some(note) = rest.strip_prefix("note: ") {
                r.note(note);
            } else if let Some(why) = rest.strip_prefix("skipped: ") {
                r.skipped = Some(why.to_owned());
                closed = true;
            } else if rest == "ok" || (rest.starts_with("FAILED (") && rest.ends_with(')')) {
                closed = true;
            } else {
                r.fail(rest);
            }
        }
        closed.then_some(r)
    }

    /// The reports of several programs as one, under this one's name: their notes and findings in order, a skip
    /// reported beside an earlier one.
    pub fn absorb(&mut self, other: Report) {
        self.notes.extend(other.notes);
        self.failures.extend(other.failures);
        if let Some(why) = other.skipped {
            self.skipped = Some(match self.skipped.take() {
                Some(before) => format!("{before}; {why}"),
                None => why,
            });
        }
    }
}

/// The report's lines: the notes, the findings, the closing line; each ends in a line feed.
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = &self.name;
        for n in &self.notes {
            writeln!(f, "{name}: note: {n}")?;
        }
        for x in &self.failures {
            writeln!(f, "{name}: {x}")?;
        }
        match (&self.skipped, self.failures.len()) {
            (Some(why), _) => writeln!(f, "{name}: skipped: {why}"),
            (None, 0) => writeln!(f, "{name}: ok"),
            (None, n) => writeln!(f, "{name}: FAILED ({n} finding{})", if n == 1 { "" } else { "s" }),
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
        r.fail("one");
        r.fail("two");
        assert!(!r.ok());
        assert_eq!(r.to_string(), "x: one\nx: two\nx: FAILED (2 findings)\n");
        // a skip is reported whatever else was found: the lines before it stand
        r.skipped = Some("no die".to_owned());
        assert!(r.to_string().ends_with("x: two\nx: skipped: no die\n"));
    }

    /// What `Display` writes, `read` reads back whole, among another program's lines; a report with no closing line is
    /// none; two reports absorbed keep their lines in order and both skips.
    #[test]
    fn the_lines_read_back_as_written() {
        let mut r = Report::new("gen x --check");
        r.note("a: current");
        r.fail("b: stale");
        let text = format!("   Compiling x\nother: ok\n{r}test result: ok\n");
        assert_eq!(Report::read("gen x --check", &text), Some(r.clone()));
        assert_eq!(Report::read("gen x --check", "gen x --check: note: a\n"), None);
        let s = Report::skip("y", "no corpus");
        assert_eq!(Report::read("y", &s.to_string()), Some(s));
        let mut all = Report::new("gen");
        all.absorb(r);
        all.absorb(Report::skip("z", "no die"));
        all.absorb(Report::skip("w", "no tool"));
        assert_eq!((all.notes.len(), all.failures.len()), (1, 1));
        assert_eq!(all.skipped.as_deref(), Some("no die; no tool"));
    }
}
