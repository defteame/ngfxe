// SPDX-License-Identifier: MPL-2.0

//! A branch's Rust-against-Rust A/B: the default and long tiers' rows, the parity tier's run, and the moves files a
//! branch adds.

use std::path::Path;

use anyhow::{Result, bail};

use super::runner::{Outcome, s, xtask_step};

/// Where a golden move's moves file goes (the A/B step's docs).
const MOVES_DIR: &str = "tests/golden/moves";

/// Whether `name` is a moves file's name: `<yyyy-mm-dd>-<slug>.moves`, the slug lower-case letters, digits and
/// hyphens.
fn moves_name_ok(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".moves") else {
        return false;
    };
    let b = stem.as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let slug = stem.get(11..).unwrap_or("");
    b.len() > 11
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'-'
        && !slug.starts_with('-')
        && slug
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// The moves files the range adds (`tests/golden/moves/*.moves`: added since the base, in the working tree when the
/// head is the working tree — committed, staged or untracked), repository-relative with `/`, in order. A file there
/// that is not named `<yyyy-mm-dd>-<slug>.moves`, or not directly in the folder, is an error.
fn added_moves(root: &Path, range: &crate::parity::inputs::Range) -> Result<Vec<String>> {
    let paths = crate::parity::inputs::diff_names(root, range, Some("A"), Some(MOVES_DIR))?;
    let prefix = format!("{MOVES_DIR}/");
    for p in &paths {
        let name = p.strip_prefix(&prefix).unwrap_or(p);
        if name.contains('/') || !moves_name_ok(name) {
            bail!("{p}: a golden move's moves file is {MOVES_DIR}/<yyyy-mm-dd>-<slug>.moves");
        }
    }
    Ok(paths)
}

/// The A/B, whether the machine moved: when the branch (`NGFXE_PARITY_BASE`, else the merge base with `main`, to the
/// working tree) touches the parity path or adds a moves file, `cargo xtask parity ab --base <base>` (`--long` in the
/// long tier). Deterministic, so it runs with the tier's other steps. Not due when the branch does neither;
/// `NGFXE_PARITY_AB=0` turns it off; no die: a loud skip.
///
/// **A golden move names what it moves**: its commit adds `tests/golden/moves/<yyyy-mm-dd>-<slug>.moves` (`expect
/// PATTERN` or `allow PATTERN` a line, `ngfxe-ab`'s `--moves` format), and every moves file the branch adds goes to
/// `ngfxe-ab` as `--moves`, so a branch carrying a move proves exactly that move ([`added_moves`]).
/// `NGFXE_PARITY_MOVES=FILE` adds one more; when a move re-pins checkpoints, `NGFXE_PARITY_SCENARIO_MODE=record`.
/// `long`: the long tier's (the snapshot plans too); `always`: whether or not the branch touches the parity path (the
/// parity tier's). The table's rows `parity-ab`, `parity-ab-long` and `parity-tier-ab` run it.
pub(super) fn ab_gate(root: &Path, long: bool, always: bool) -> (Outcome, String) {
    if !always && std::env::var(crate::util::env::PARITY_AB).is_ok_and(|v| v.trim() == "0") {
        return (
            Outcome::Off(format!("{}=0", crate::util::env::PARITY_AB)),
            String::new(),
        );
    }
    let Some((range, said)) = crate::parity::inputs::default_range(root) else {
        return (
            Outcome::Skip(String::from(
                "no base to judge the branch against (NGFXE_PARITY_BASE, or a `main`)",
            )),
            String::new(),
        );
    };
    let moves = match added_moves(root, &range) {
        Ok(m) => m,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    let touch =
        crate::util::workspace::resolved(root).and_then(|g| crate::parity::path::touch(root, &g, &range, &said));
    let t = match touch {
        Ok(t) => t,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    if !always && !t.touches() && moves.is_empty() {
        return (
            Outcome::Noted(format!("not due: {}", crate::parity::path::line(&t))),
            String::new(),
        );
    }
    let mut args = s(&["parity", "ab", "--base"]);
    args.push(range.base.clone());
    if long {
        args.push(String::from("--long"));
    }
    // a golden move's branch: the moves it names, and its scenario runs without the golden's expectations
    for m in &moves {
        args.push(String::from("--moves"));
        args.push(root.join(m).display().to_string());
    }
    if let Some(f) = std::env::var_os(crate::util::env::PARITY_MOVES).filter(|v| !v.is_empty()) {
        args.push(String::from("--moves"));
        args.push(f.to_string_lossy().into_owned());
    }
    if let Some(m) = std::env::var(crate::util::env::PARITY_SCENARIO_MODE)
        .ok()
        .filter(|v| !v.is_empty())
    {
        args.push(String::from("--scenario-mode"));
        args.push(m);
    }
    let log = match (always, long) {
        (true, _) => "parity-tier-ab",
        (false, true) => "parity-ab-long",
        (false, false) => "parity-ab",
    };
    let (o, text) = xtask_step(root, log, &args);
    let last = text
        .lines()
        .rev()
        .find(|l| l.starts_with("parity ab: "))
        .map(|l| l.trim_start_matches("parity ab: ").to_owned());
    let named = if moves.is_empty() {
        String::new()
    } else {
        format!(" (the moves of {})", moves.join(", "))
    };
    match (o, last) {
        (Outcome::Pass, Some(l)) => (Outcome::Noted(format!("{l}{named}")), text),
        (Outcome::Fail(see), Some(l)) => (Outcome::Fail(format!("{l}{named}; {see}")), text),
        (Outcome::Fail(see), None) if text.contains("unavailable") => {
            (Outcome::Skip(format!("the A/B could not run: {see}")), text)
        }
        (o, _) => (o, text),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use ngfxe_testkit::scratch::TempDir;

    use super::{MOVES_DIR, added_moves, moves_name_ok};
    use crate::parity::inputs::Range;

    /// `git ARGS` in `dir`, a repository of the test's own (whatever repository the test runs inside).
    fn git(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.hooksPath="])
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git runs");
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    #[test]
    fn the_moves_files_a_branch_adds_are_its_moves() {
        let scratch = TempDir::new("xtask-moves").unwrap();
        let dir = scratch.path();
        let moves = dir.join(MOVES_DIR);
        std::fs::create_dir_all(&moves).unwrap();
        git(dir, &["init", "-q"]);
        // on the base: an older move (history, never passed again)
        std::fs::write(moves.join("2026-01-01-old.moves"), "allow boot/*/s.snap\n").unwrap();
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "base"]);
        let base = git(dir, &["rev-parse", "HEAD"]);
        // the branch: one committed, one staged, one untracked; the old one edited (not added)
        std::fs::write(moves.join("2026-09-25-ctsi.moves"), "expect boot/*/s-*.snap#upp.ctsi\n").unwrap();
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "a move"]);
        std::fs::write(moves.join("2026-09-26-lcd.moves"), "allow scenarios/**\n").unwrap();
        git(dir, &["add", "-A"]);
        std::fs::write(moves.join("2026-09-27-uif.moves"), "expect checkpoint:menu:idle\n").unwrap();
        std::fs::write(moves.join("2026-01-01-old.moves"), "allow boot/*\n").unwrap();
        let range = Range {
            base: base.clone(),
            head: None,
        };
        let got = added_moves(dir, &range).unwrap();
        let want: Vec<String> = ["2026-09-25-ctsi", "2026-09-26-lcd", "2026-09-27-uif"]
            .iter()
            .map(|n| format!("{MOVES_DIR}/{n}.moves"))
            .collect();
        assert_eq!(got, want);
        // a head commit: only what it added
        let head = git(dir, &["rev-parse", "HEAD"]);
        let r = Range { base, head: Some(head) };
        assert_eq!(added_moves(dir, &r).unwrap(), want[..1].to_vec());
        // a file the rule does not name is refused, in a folder below too
        std::fs::write(moves.join("ctsi.moves"), "").unwrap();
        assert!(added_moves(dir, &range).is_err());
        std::fs::remove_file(moves.join("ctsi.moves")).unwrap();
        std::fs::create_dir_all(moves.join("deeper")).unwrap();
        std::fs::write(moves.join("deeper").join("2026-09-28-x.moves"), "").unwrap();
        assert!(added_moves(dir, &range).is_err());
    }

    #[test]
    fn a_moves_file_is_named_by_its_date_and_slug() {
        for ok in [
            "2026-09-25-ctsi-late-due.moves",
            "2026-10-01-a.moves",
            "2027-01-31-dsp-lle-2.moves",
        ] {
            assert!(moves_name_ok(ok), "{ok}");
        }
        for bad in [
            "ctsi.moves",
            "2026-09-25.moves",
            "2026-09-25-.moves",
            "2026-09-25--x.moves",
            "2026-9-25-x.moves",
            "2026-09-25-Upper.moves",
            "2026-09-25-x.txt",
            "2026-09-25-x y.moves",
            "2026_09_25-x.moves",
        ] {
            assert!(!moves_name_ok(bad), "{bad}");
        }
    }
}
