// SPDX-License-Identifier: MPL-2.0

//! A generator kept by its own crate's tests.
//!
//! A generated file whose text only a crate's code can make — the protocol's TypeScript from its Rust types, the
//! landmark sets from their recipes, the census's tables from its records — is written and held by a **pair of tests
//! of that crate**, never by a program that would have to link it: `<name>_is_current` renders every file and fails
//! on one that differs from the tree's (it writes nothing, and runs with the crate's other tests), and
//! `write_<name>`, registered ignored, writes them. `cargo xtask gen <what> [--check]` is the command a person
//! types: it runs the pairs of `<what>` (`tools/xtask/src/gen/pairs.rs` lists them) and prints their one report. So xtask
//! links no crate for a generator, and a crate's generated files are current wherever its tests pass.
//!
//! A pair's two tests are one function over a [`Generator`], which holds each file to its fresh text ([`Generator::
//! hold`]: equal, nothing is done; checking, a difference is the answer; else the file is written) and carries the
//! [`Report`] the tests print — a generator words its own lines from the [`Outcome`], or takes the usual ones
//! ([`Generator::keep`]). One that writes a folder of files, as many as there are things to write of, holds the folder
//! to them too ([`Generator::only`]):
//!
//! ```no_run
//! use ngfxe_testkit::generated::Generator;
//!
//! fn run(mut g: Generator) {
//!     let text = String::from("…");
//!     g.keep("generated/made.md", &text, "the table makes");
//!     g.finish();
//! }
//!
//! #[test]
//! fn the_made_page_is_current() {
//!     run(Generator::check("made"));
//! }
//!
//! #[test]
//! #[ignore = "writes generated/made.md"]
//! fn write_the_made_page() {
//!     run(Generator::write("made"));
//! }
//! ```
//!
//! This is the only module of the kit that writes inside the checkout, and only a `write_<name>` test asks it to.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::corpus::repo_root;
use crate::report::Report;
use crate::trial::require_inputs;

/// What [`Generator::hold`] found, or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The file is the fresh text, byte for byte.
    Current,
    /// Checking: the file differs from the fresh text. Nothing was written.
    Stale,
    /// Checking: there is no such file. Nothing was written.
    Missing,
    /// Writing: the file differed or was missing, and was written (its folder made).
    Written,
}

/// One run of a generator: whether it checks or writes, and its report.
#[derive(Debug)]
pub struct Generator {
    /// What `gen` is asked for (`ts`): the command a finding names.
    what: String,
    report: Report,
    check: bool,
}

impl Generator {
    /// `gen <what> --check`: a `<name>_is_current` test's run. Nothing is written.
    #[must_use]
    pub fn check(what: &str) -> Self {
        Generator {
            what: what.to_owned(),
            report: Report::new(&format!("gen {what} --check")),
            check: true,
        }
    }

    /// `gen <what>`: a `write_<name>` test's run.
    #[must_use]
    pub fn write(what: &str) -> Self {
        Generator {
            what: what.to_owned(),
            report: Report::new(&format!("gen {what}")),
            check: false,
        }
    }

    /// Whether this run checks (and writes nothing).
    #[must_use]
    pub fn checks(&self) -> bool {
        self.check
    }

    /// The file `rel` (`/`-separated, from the repository's root) as a path of this checkout.
    #[must_use]
    pub fn path(rel: &str) -> PathBuf {
        rel.split('/')
            .filter(|c| !c.is_empty())
            .fold(repo_root(), |p, c| p.join(c))
    }

    /// Holds the generated file `rel` (from the repository's root) to `fresh`: equal, nothing is done; checking, a
    /// difference is the answer and nothing is written; otherwise the file is written, its folder made first. A line
    /// ending is a difference: the tree's text files are LF.
    ///
    /// # Panics
    /// The folder cannot be made or the file cannot be written.
    pub fn hold(&mut self, rel: &str, fresh: &str) -> Outcome {
        let path = Generator::path(rel);
        hold_file(&path, fresh, self.check).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()))
    }

    /// [`Generator::hold`], reported in the words most generators share: a note, `<rel>: current` or `<rel>: written`,
    /// or the finding `<rel> is not what <maker> (it differs)` — or `(it is missing)` — with the command that writes
    /// it. `maker`: who makes the text, as a clause (`the Rust types make`).
    pub fn keep(&mut self, rel: &str, fresh: &str, maker: &str) {
        let stale = |how: &str, what: &str| format!("{rel} is not what {maker} ({how}): run `cargo xtask gen {what}`");
        match self.hold(rel, fresh) {
            Outcome::Current => self.note(format!("{rel}: current")),
            Outcome::Written => self.note(format!("{rel}: written")),
            Outcome::Stale => {
                let finding = stale("it differs", &self.what);
                self.fail(finding);
            }
            Outcome::Missing => {
                let finding = stale("it is missing", &self.what);
                self.fail(finding);
            }
        }
    }

    /// Holds the generator's own folder `rel` (from the repository's root) to the files `kept` names: another one is an
    /// earlier run's, of a thing that is gone. Checking, it is a finding; otherwise it is removed, and noted. A folder
    /// that is not there holds none.
    ///
    /// # Panics
    /// The folder cannot be read or a file cannot be removed.
    pub fn only(&mut self, rel: &str, kept: &BTreeSet<String>) {
        let dir = Generator::path(rel);
        let others =
            hold_folder(&dir, kept, self.check).unwrap_or_else(|e| panic!("cannot tidy {}: {e}", dir.display()));
        for name in others {
            if self.check {
                let what = &self.what;
                self.fail(format!(
                    "{rel}/{name} is nothing the generator makes: run `cargo xtask gen {what}`"
                ));
            } else {
                self.note(format!("{rel}/{name}: removed"));
            }
        }
    }

    /// Adds a note to the report.
    pub fn note(&mut self, msg: impl Into<String>) {
        self.report.note(msg);
    }

    /// Adds a finding to the report: the run fails.
    pub fn fail(&mut self, msg: impl Into<String>) {
        self.report.fail(msg);
    }

    /// The run, or a part of it, did not happen for want of an input (`why`): a loud skip, never a pass — and a
    /// finding where a skip is a failure (`NGFXE_REQUIRE_CORPUS`, the firmware tier). A second skip is reported beside
    /// the first.
    pub fn skip(&mut self, why: impl Into<String>) {
        let why = why.into();
        if require_inputs() {
            self.report.fail(format!("{why}, and NGFXE_REQUIRE_CORPUS is set"));
            return;
        }
        self.report.skipped = Some(match self.report.skipped.take() {
            Some(before) => format!("{before}; {why}"),
            None => why,
        });
    }

    /// The report so far.
    #[must_use]
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// Ends the run: the report's lines go to stdout past the test harness's capture — `cargo xtask gen` reads them
    /// there — and a finding fails the test.
    ///
    /// # Panics
    /// When the report has a finding.
    #[allow(
        clippy::disallowed_methods,
        reason = "a generator's report on stdout, past the harness's capture: xtask reads it there"
    )]
    pub fn finish(self) {
        let _ = write!(std::io::stdout().lock(), "{}", self.report);
        assert!(
            self.report.ok(),
            "{}:\n{}",
            self.report.name,
            self.report.failures.join("\n")
        );
    }
}

/// [`Generator::hold`]'s rule over a path, for a generator that writes outside a pair of tests too (xtask's own,
/// `crate::util::generated` there): equal, nothing is done; with `check`, a difference is the answer and nothing is
/// written; otherwise the file is written, its folder made first.
///
/// # Errors
/// The folder cannot be made or the file cannot be written.
pub fn hold_file(path: &Path, fresh: &str, check: bool) -> std::io::Result<Outcome> {
    let on_disk = std::fs::read(path).ok();
    if on_disk.as_deref() == Some(fresh.as_bytes()) {
        return Ok(Outcome::Current);
    }
    if check {
        return Ok(if on_disk.is_some() {
            Outcome::Stale
        } else {
            Outcome::Missing
        });
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, fresh)?;
    Ok(Outcome::Written)
}

/// [`Generator::only`]'s rule over a path: the files of `dir` that `kept` does not name, sorted, removed unless `check`.
/// A folder in it is passed over; a `dir` that is not there has none.
///
/// # Errors
/// The folder cannot be read or a file cannot be removed.
pub fn hold_folder(dir: &Path, kept: &BTreeSet<String>, check: bool) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut others = Vec::new();
    for e in entries {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if e.file_type()?.is_file() && !kept.contains(&name) {
            others.push(name);
        }
    }
    others.sort();
    if !check {
        for name in &others {
            std::fs::remove_file(dir.join(name))?;
        }
    }
    Ok(others)
}

/// A `u32` as the workspace writes an address in generated code: `0x0135_C00E`.
#[must_use]
pub fn addr(v: u32) -> String {
    format!("0x{:04X}_{:04X}", v >> 16, v & 0xFFFF)
}

#[cfg(test)]
mod tests {
    use super::{Generator, Outcome, addr, hold_file, hold_folder};
    use crate::scratch::TempDir;

    #[test]
    fn a_file_of_the_checkout_is_held_to_its_text_and_a_check_writes_nothing() {
        // the kit's own manifest, as it is: current whichever way the run goes, and never rewritten
        let rel = "tools/testkits/ngfxe-testkit/Cargo.toml";
        let text = std::fs::read_to_string(Generator::path(rel)).unwrap();
        assert_eq!(Generator::check("x").hold(rel, &text), Outcome::Current);
        assert_eq!(Generator::write("x").hold(rel, &text), Outcome::Current);
        let mut g = Generator::check("x");
        assert_eq!(g.hold(rel, "another text\n"), Outcome::Stale);
        // a line ending is a difference: the tree's text files are LF
        assert_eq!(g.hold(rel, &text.replace('\n', "\r\n")), Outcome::Stale);
        assert_eq!(
            g.hold("tools/testkits/ngfxe-testkit/no-such-file.txt", "x\n"),
            Outcome::Missing
        );
        assert_eq!(std::fs::read_to_string(Generator::path(rel)).unwrap(), text, "left");
        assert!(!Generator::path("tools/testkits/ngfxe-testkit/no-such-file.txt").exists());
    }

    #[test]
    fn a_missing_file_is_written_with_its_folder() {
        let dir = TempDir::new("generated").unwrap();
        let path = dir.path().join("made").join("file.txt");
        let held = |check: bool, fresh: &str| hold_file(&path, fresh, check).unwrap();
        assert_eq!(held(true, "a\n"), Outcome::Missing);
        assert!(!path.exists(), "a check writes nothing");
        assert_eq!(held(false, "a\n"), Outcome::Written);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n", "its folder was made");
        assert_eq!(held(false, "a\n"), Outcome::Current);
        assert_eq!(held(true, "b\n"), Outcome::Stale);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n", "a check left it");
        assert_eq!(held(false, "b\n"), Outcome::Written);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "b\n");
    }

    #[test]
    fn a_folder_is_held_to_its_files_and_a_check_removes_nothing() {
        let dir = TempDir::new("generated-folder").unwrap();
        for name in ["a.json", "b.json", "gone.json"] {
            std::fs::write(dir.path().join(name), "{}\n").unwrap();
        }
        std::fs::create_dir(dir.path().join("more")).unwrap();
        let kept = ["a.json", "b.json"].map(str::to_owned).into();
        let others = |check: bool| hold_folder(dir.path(), &kept, check).unwrap();
        assert_eq!(others(true), ["gone.json"]);
        assert!(dir.path().join("gone.json").exists(), "a check removes nothing");
        assert_eq!(others(false), ["gone.json"]);
        assert!(!dir.path().join("gone.json").exists());
        assert!(others(false).is_empty());
        assert!(
            dir.path().join("a.json").exists() && dir.path().join("more").is_dir(),
            "the rest left"
        );
        assert!(
            hold_folder(&dir.path().join("none"), &kept, true).unwrap().is_empty(),
            "no folder, no others"
        );
    }

    #[test]
    fn the_usual_words_name_the_file_and_the_command() {
        let rel = "tools/testkits/ngfxe-testkit/Cargo.toml";
        let missing = "tools/testkits/ngfxe-testkit/no-such-file.txt";
        let text = std::fs::read_to_string(Generator::path(rel)).unwrap();
        let mut g = Generator::check("it");
        g.keep(rel, &text, "the kit makes");
        g.keep(rel, "another text\n", "the kit makes");
        g.keep(missing, "x\n", "the kit makes");
        assert_eq!(g.report().notes, [format!("{rel}: current")]);
        assert_eq!(
            g.report().failures,
            [
                format!("{rel} is not what the kit makes (it differs): run `cargo xtask gen it`"),
                format!("{missing} is not what the kit makes (it is missing): run `cargo xtask gen it`"),
            ]
        );
    }

    #[test]
    fn the_reports_names_are_the_commands() {
        let mut g = Generator::check("ts");
        assert!(g.checks());
        g.note("a: current");
        assert_eq!(
            g.report().to_string(),
            "gen ts --check: note: a: current\ngen ts --check: ok\n"
        );
        let g = Generator::write("ts");
        assert!(!g.checks());
        assert_eq!(g.report().to_string(), "gen ts: ok\n");
    }

    #[test]
    fn addresses_are_spelled_in_two_halves() {
        assert_eq!(addr(0x0135_C00E), "0x0135_C00E");
        assert_eq!(addr(0), "0x0000_0000");
        assert_eq!(addr(u32::MAX), "0xFFFF_FFFF");
    }
}
