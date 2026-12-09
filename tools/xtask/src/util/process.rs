// SPDX-License-Identifier: MPL-2.0

//! Processes: every cargo xtask starts ([`cargo`]) and the variables handed to the programs it makes, a
//! program's output captured or passed through, a run held to a time limit, and the test harnesses' summary lines
//! read.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result, bail};
use ngfxe_host::roots::{self, Root};

use super::report::Report;
use super::roots::corpus_root;

/// Whether `var` is one of the variables `cargo run` sets to describe the program it runs (this one, under `cargo
/// xtask`), not a build: `CARGO_MANIFEST_DIR`, `CARGO_MANIFEST_PATH`, `CARGO_PKG_*`, its crate and binary names.
fn run_var(var: &str) -> bool {
    var.starts_with("CARGO_PKG_")
        || matches!(
            var,
            "CARGO_MANIFEST_DIR"
                | "CARGO_MANIFEST_PATH"
                | "CARGO_CRATE_NAME"
                | "CARGO_BIN_NAME"
                | "CARGO_PRIMARY_PACKAGE"
        )
}

/// The variables [`clean`] sets for every program it makes, a hand an entry (its own number, the variable, the value)
/// in the order they were handed, while each one's [`Handed`] lives.
static HANDED: Mutex<Vec<(u64, &'static str, String)>> = Mutex::new(Vec::new());

/// The number the next [`hand`] takes.
static NEXT_HAND: AtomicU64 = AtomicU64::new(0);

/// A variable handed to every program xtask starts ([`clean`]) for as long as this lives: [`hand`].
#[derive(Debug)]
pub(crate) struct Handed(u64);

impl Drop for Handed {
    fn drop(&mut self) {
        HANDED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(n, _, _)| *n != self.0);
    }
}

/// `var` set to `value` for every program [`clean`] makes until the hand is dropped (as the slot's holder hands its
/// process: `crate::util::slot`). Of two live hands of `var` the later one's value is set; dropping either leaves the
/// other's.
pub(crate) fn hand(var: &'static str, value: String) -> Handed {
    let n = NEXT_HAND.fetch_add(1, Ordering::Relaxed);
    HANDED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((n, var, value));
    Handed(n)
}

/// `program` without the variables of [`run_var`], with the variables handed meanwhile ([`hand`]) set. A cargo xtask
/// starts (or a program that starts one) must not inherit them: a build script that tracks one (`ring`'s tracks
/// `CARGO_MANIFEST_DIR`) would rebuild every crate above it, `xtask` too, which Windows cannot replace while it runs.
pub(crate) fn clean(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(run_var) {
            c.env_remove(k);
        }
    }
    with_hands(&mut c);
    c
}

/// `c` with the variables handed meanwhile ([`hand`]) set: what [`clean`] gives every program it makes, for a program
/// made otherwise (npm, Node).
pub(crate) fn with_hands(c: &mut Command) -> &mut Command {
    // in the order handed: a later hand of a variable sets it over an earlier one
    for (_, var, value) in HANDED.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        c.env(var, value);
    }
    c
}

/// The program [`cargo`] starts, for the words that name it.
pub(crate) const CARGO: &str = "cargo";

/// `cargo`, as xtask starts it ([`clean`]): **the one place a command of xtask's gets its cargo from** (a test holds
/// the sources to it).
pub(crate) fn cargo() -> Command {
    clean(CARGO)
}

/// A program of the workspace that xtask starts and never links: `cargo run --quiet --locked -p <package> --` in
/// `root` (the dev profile, which the gate's tests have built), the program's arguments to follow. `NGFXE_CORPUS` is
/// handed over where it is unset and the corpus is the repository's sibling ([`corpus_root`]), since a linked worktree
/// is not beside the corpus.
pub(crate) fn program(root: &Path, package: &str) -> Command {
    let mut c = cargo();
    c.args(["run", "--quiet", "--locked", "-p", package, "--"])
        .current_dir(root);
    hand_corpus(&mut c, root);
    c
}

/// Sets `NGFXE_CORPUS` for `c` where the environment names no corpus and the repository's sibling is one
/// ([`program`]).
pub(crate) fn hand_corpus(c: &mut Command, root: &Path) {
    let named = roots::process_env(Root::Corpus.canonical()).is_some();
    if !named && let Ok(Some(corpus)) = corpus_root(root) {
        c.env("NGFXE_CORPUS", corpus);
    }
}

/// The report `name` of a program xtask started (`c`, as [`program`] makes it, with its arguments): its lines read
/// back ([`Report::read`]). A program that ended without its closing line, or failed with no finding, is a finding
/// with the end of what it printed.
pub(crate) fn program_report(c: &mut Command, name: &str) -> Result<Report> {
    let out = c.output().context("cannot run cargo")?;
    let text = merged(&out);
    let mut r = Report::read(name, &text).unwrap_or_else(|| {
        let mut r = Report::new(name);
        r.fail(format!(
            "the program printed no report ({}): {}",
            out.status,
            tail(&text, 12)
        ));
        r
    });
    if !out.status.success() && r.ok() {
        r.fail(format!("the program failed ({}): {}", out.status, tail(&text, 12)));
    }
    Ok(r)
}

/// What `cmd` wrote to stdout; a non-zero exit is an error carrying stderr (`program` and `args` name it there).
fn captured(cmd: &mut Command, program: &str, args: &[&str]) -> Result<String> {
    let out = cmd.output().with_context(|| format!("cannot run `{program}`"))?;
    if !out.status.success() {
        bail!(
            "`{program} {}` failed ({}): {}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Runs a program in `dir` and returns its stdout; a non-zero exit is an error carrying stderr. Not for cargo
/// ([`cargo_capture`]).
pub(crate) fn run_capture(dir: &Path, program: &str, args: &[&str]) -> Result<String> {
    captured(Command::new(program).args(args).current_dir(dir), program, args)
}

/// `git ARGS` in the repository checked out at `dir` (a submodule's too), whatever a hook's git exported (`GIT_DIR`,
/// `GIT_INDEX_FILE`, …), which would make a command answer for the hook's repository instead.
pub(crate) fn git_capture_in(dir: &Path, args: &[&str]) -> Result<String> {
    let mut c = git_in(dir);
    c.args(args);
    captured(&mut c, "git", args)
}

/// `git` in the repository checked out at `dir`, without the variables a hook's git exports ([`git_capture_in`]).
pub(crate) fn git_in(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.current_dir(dir);
    for v in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_COMMON_DIR",
    ] {
        c.env_remove(v);
    }
    c
}

/// [`run_capture`] for [`cargo`].
pub(crate) fn cargo_capture(dir: &Path, args: &[&str]) -> Result<String> {
    captured(cargo().args(args).current_dir(dir), CARGO, args)
}

/// A finished program's stdout, then its stderr, as one text (a log's, a report's).
pub(crate) fn merged(out: &Output) -> String {
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    text
}

/// The exit code a finished program's is passed on as: its own where it fits a byte, else 1 (one ended by a signal, or
/// out of range).
pub(crate) fn exit_code(status: std::process::ExitStatus) -> u8 {
    status.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1)
}

/// `cargo xtask <label> …` that is another program's command line: `package`'s program ([`program`]) started with
/// `rest` and its exit code passed through ([`exit_code`]); 2 where cargo cannot be run.
pub(crate) fn pass_through(root: &Path, package: &str, rest: &[String], label: &str) -> std::process::ExitCode {
    match program(root, package).args(rest).status() {
        Ok(st) => std::process::ExitCode::from(exit_code(st)),
        Err(e) => {
            eprintln!("xtask: {label}: cannot run cargo for {package}: {e}");
            std::process::ExitCode::from(2)
        }
    }
}

/// What a nextest summary line says after its time (`Summary [  48.971s] 1808 tests run: 1808 passed, 3489 skipped`:
/// `1808 tests run: 1808 passed, 3489 skipped`), if `line` is one. Each reader of a log chooses its own line.
pub(crate) fn nextest_summary(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("Summary [")?;
    rest.split_once("] ").map(|p| p.1.trim())
}

/// The counts a libtest summary line gives, each `None` where it does not say it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TestCounts {
    pub(crate) passed: Option<u32>,
    pub(crate) failed: Option<u32>,
    pub(crate) ignored: Option<u32>,
}

/// The counts of a libtest summary line (`test result: ok. 6 passed; 0 failed; 2 ignored; 0 measured; …`), if `line`
/// is one, ok or failed. Each reader of a log chooses its own lines.
pub(crate) fn libtest_counts(line: &str) -> Option<TestCounts> {
    let rest = line.strip_prefix("test result: ")?;
    let mut c = TestCounts::default();
    for part in rest.split(['.', ';']) {
        let mut it = part.split_whitespace();
        let (Some(n), Some(what)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next()) else {
            continue;
        };
        let count = match what {
            "passed" => &mut c.passed,
            "failed" => &mut c.failed,
            "ignored" => &mut c.ignored,
            _ => continue,
        };
        count.get_or_insert(n);
    }
    Some(c)
}

/// The last `n` lines of `text`.
pub(crate) fn tail_lines(text: &str, n: usize) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].to_vec()
}

/// [`tail_lines`] as one text.
pub(crate) fn tail(text: &str, n: usize) -> String {
    tail_lines(text, n).join("\n")
}

/// What [`run_timeout`] saw: the exit status and output, or that the deadline passed first (the child was killed; its
/// output is dropped, since a grandchild may still hold the pipes open).
pub(crate) enum Timed {
    Done(Output),
    TimedOut,
}

/// Runs `cmd` (stdin closed, stdout and stderr captured) for at most `limit`; past it the child is killed. An error is
/// a program that could not be started.
pub(crate) fn run_timeout(cmd: &mut Command, limit: std::time::Duration) -> std::io::Result<Timed> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let drain = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out = drain(child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let err = drain(child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let Some(status) = status else {
        // the reader threads are left to end with the pipes
        return Ok(Timed::TimedOut);
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    Ok(Timed::Done(Output { status, stdout, stderr }))
}

/// Whether `cmd` starts and succeeds, its output dropped: a probe.
pub(crate) fn runs(cmd: &mut Command) -> bool {
    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Whether a program can be started at all (for optional tools: typos, taplo, cargo-deny, cargo-nextest), with the
/// variables handed meanwhile ([`with_hands`]): a probe of npm writes Node's compile cache into its temporary folder.
pub(crate) fn has_program(program: &str, probe: &[&str]) -> bool {
    runs(with_hands(&mut Command::new(program)).args(probe))
}

/// The version a tool's `--version` prints: its first line's second word (`typos-cli 1.50.2`, `taplo 0.10.0`).
pub(crate) fn version_word(text: &str) -> Option<&str> {
    text.lines().next()?.split_whitespace().nth(1)
}

#[cfg(test)]
mod tests {
    use super::{CARGO, cargo, run_var, tail, tail_lines};
    use crate::util::tree::{repo_root, slash};

    /// The variables a cargo xtask starts drops: what `cargo run` set for xtask itself, never a build's own.
    #[test]
    fn a_nested_cargo_drops_what_cargo_run_set_for_xtask() {
        for v in [
            "CARGO_MANIFEST_DIR",
            "CARGO_MANIFEST_PATH",
            "CARGO_PKG_NAME",
            "CARGO_PKG_VERSION_MAJOR",
            "CARGO_CRATE_NAME",
            "CARGO_BIN_NAME",
            "CARGO_PRIMARY_PACKAGE",
        ] {
            assert!(run_var(v), "{v}");
        }
        for v in [
            "CARGO",
            "CARGO_HOME",
            "CARGO_TARGET_DIR",
            "CARGO_BUILD_JOBS",
            "CARGO_INCREMENTAL",
            "PATH",
        ] {
            assert!(!run_var(v), "{v}");
        }
    }

    /// The helper's cargo is started without them: every such variable this process has (cargo sets them for a test
    /// binary too) is taken out of the child's environment, and nothing else is.
    #[test]
    fn the_helpers_cargo_inherits_none_of_them() {
        let c = cargo();
        assert_eq!(c.get_program(), CARGO);
        let dropped: Vec<&std::ffi::OsStr> = c.get_envs().filter(|(_, v)| v.is_none()).map(|(k, _)| k).collect();
        let ours: Vec<std::ffi::OsString> = std::env::vars_os()
            .map(|(k, _)| k)
            .filter(|k| k.to_str().is_some_and(run_var))
            .collect();
        for k in &ours {
            assert!(
                dropped.contains(&k.as_os_str()),
                "{k:?} would reach a cargo xtask starts"
            );
        }
        assert_eq!(dropped.len(), ours.len(), "only those: {dropped:?}");
        assert_eq!(c.get_envs().filter(|(_, v)| v.is_some()).count(), 0, "and none is set");
        if std::env::var_os("CARGO").is_some() {
            assert!(
                dropped.contains(&std::ffi::OsStr::new("CARGO_MANIFEST_DIR")),
                "run by cargo, this test's own manifest directory is one of them: {dropped:?}"
            );
        }
        // a variable handed is set for every program made while its hand lives, the latest live hand's value, and for
        // none after (here, not in a test of its own: a hand held beside this test would be set for its cargo)
        let set = |c: &std::process::Command| -> Vec<(String, String)> {
            c.get_envs()
                .filter_map(|(k, v)| Some((k.to_str()?.to_owned(), v?.to_str()?.to_owned())))
                .collect()
        };
        let handed = |v: &str| [("XTASK_HANDED_TEST".to_owned(), v.to_owned())];
        let first = super::hand("XTASK_HANDED_TEST", "1".to_owned());
        assert_eq!(set(&cargo()), handed("1"));
        let again = super::hand("XTASK_HANDED_TEST", "2".to_owned());
        assert_eq!(set(&super::clean("git")), handed("2"));
        drop(again);
        assert_eq!(set(&cargo()), handed("1"), "the earlier hand's value again");
        let again = super::hand("XTASK_HANDED_TEST", "3".to_owned());
        drop(first);
        assert_eq!(
            set(&cargo()),
            handed("3"),
            "an earlier hand dropped leaves the later one's"
        );
        drop(again);
        assert!(set(&cargo()).is_empty(), "the hand withdrawn");
    }

    /// Every cargo xtask starts is [`super::cargo`]'s, which drops those variables: no other source of xtask names the
    /// program (the string literal `"cargo"`; comments apart).
    #[test]
    fn every_cargo_xtask_starts_is_the_helpers() {
        let src = repo_root().join("tools").join("xtask").join("src");
        let own = src.join("util").join("process.rs");
        let (mut todo, mut read, mut found) = (vec![src], 0, Vec::new());
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    todo.push(path);
                } else if path.extension().is_some_and(|x| x == "rs") && path != own {
                    read += 1;
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (i, line) in crate::util::lex::without_comments(&text).lines().enumerate() {
                        if line.contains("\"cargo\"") {
                            found.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                        }
                    }
                }
            }
        }
        assert!(read > 40, "xtask's sources were read: {read}");
        assert!(
            found.is_empty(),
            "a cargo started past util::process::cargo() (it would inherit what `cargo run` set for xtask):\n{}",
            found.join("\n")
        );
    }

    /// A tool's version is its `--version` line's second word.
    #[test]
    fn a_tools_version_is_its_lines_second_word() {
        use super::version_word;
        assert_eq!(version_word("typos-cli 1.50.2\n"), Some("1.50.2"));
        assert_eq!(version_word("taplo 0.10.0"), Some("0.10.0"));
        let nextest = "cargo-nextest 0.9.146 (8af696ddc 2026-09-21)\nrelease: 0.9.146\n";
        assert_eq!(version_word(nextest), Some("0.9.146"));
        assert_eq!(version_word("cargo-deny"), None);
        assert_eq!(version_word(""), None);
    }

    /// A nextest summary's words after its time, and a libtest summary's counts, read from the lines the two harnesses
    /// print; any other line is none.
    #[test]
    fn the_harnesses_summaries_are_read() {
        use super::{TestCounts, libtest_counts, nextest_summary};
        assert_eq!(
            nextest_summary("     Summary [  48.971s] 1808 tests run: 1808 passed, 3489 skipped"),
            Some("1808 tests run: 1808 passed, 3489 skipped")
        );
        assert_eq!(nextest_summary("        PASS [   0.013s] ngfxe-x::t a"), None);
        assert_eq!(nextest_summary("Summary of the run"), None);
        assert_eq!(
            libtest_counts(
                "test result: ok. 6 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 18.69s"
            ),
            Some(TestCounts {
                passed: Some(6),
                failed: Some(0),
                ignored: Some(2)
            })
        );
        assert_eq!(
            libtest_counts("test result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out")
                .map(|c| (c.passed, c.failed)),
            Some((Some(3), Some(1)))
        );
        assert_eq!(libtest_counts("test result: ok."), Some(TestCounts::default()));
        assert_eq!(libtest_counts("running 6 tests"), None);
    }

    #[test]
    fn tails_and_slashes() {
        assert_eq!(tail("a\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("a\nb", 5), "a\nb");
        assert_eq!(tail("", 3), "");
        assert_eq!(tail_lines("a\n\nb\n\n", 2), ["b", ""], "a blank line is a line");
        assert_eq!(slash("src\\emulator\\x/src"), "src/emulator/x/src");
    }
}
