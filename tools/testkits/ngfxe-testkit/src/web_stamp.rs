// SPDX-License-Identifier: MPL-2.0

//! **The web build's stamp** (a GUI suite pointed at a web build older than the tree tests a stale app).
//! `cargo xtask web` writes [`FILE`] beside its output: what it was built from — the UI packages, the core, the locks,
//! the data and the workspace crates the wasm modules link ([`write()`]'s `inputs`) — as one digest of those paths'
//! state in the working tree, **uncommitted edits and new files included** (`tree_of`: `git add -A` of the inputs into
//! a temporary index, the repository's own untouched, then the SHA-256 of their entries). Tests and documents among
//! them are no part of a build and are left out (`EXCLUDE`). The suites' helper (`ngfxe_tests::web`) computes the same
//! over the stamp's own inputs and refuses a build that does not match with a message giving the command that rebuilds
//! it ([`check`]).

use std::path::Path;
use std::process::Command;

/// The stamp's file, beside the build's folders.
pub const FILE: &str = "build-stamp.txt";

/// Its first line.
pub const SCHEMA: &str = "ngfxe.web-stamp/1";

/// What among the inputs makes no difference to a build (git's pathspec magic): tests and documents.
const EXCLUDE: [&str; 5] = [
    ":(exclude,glob)**/tests/**",
    ":(exclude,glob)**/test/**",
    ":(exclude,glob)**/*.test.ts",
    ":(exclude,glob)**/*.test.tsx",
    ":(exclude,glob)**/*.md",
];

fn git(root: &Path, index: Option<&Path>, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut c = Command::new("git");
    c.args(args).current_dir(root);
    if let Some(i) = index {
        c.env("GIT_INDEX_FILE", i);
    }
    let out = c.output().map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

/// The inputs' state in the working tree at `root`: a SHA-256, in lower-case hexadecimal.
///
/// # Errors
///
/// No git, no repository, or an input git refuses.
fn tree_of(root: &Path, inputs: &[String]) -> Result<String, String> {
    let real = String::from_utf8_lossy(&git(root, None, &["rev-parse", "--git-path", "index"])?)
        .trim()
        .to_owned();
    let real = root.join(real);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = std::env::temp_dir().join(format!("ngfxe-stamp-{}-{nanos}.index", std::process::id()));
    // the repository's index as the start: git's own record of what it has hashed, so only what changed is read
    std::fs::copy(&real, &tmp).map_err(|e| format!("cannot copy the index {}: {e}", real.display()))?;
    let mut spec: Vec<&str> = vec!["--"];
    spec.extend(inputs.iter().map(String::as_str));
    spec.extend(EXCLUDE);
    let mut add = vec!["add", "-A", "--ignore-errors"];
    add.extend(&spec);
    let mut list = vec!["ls-files", "-s", "-z"];
    list.extend(&spec);
    let listed = git(root, Some(&tmp), &add).and_then(|_| git(root, Some(&tmp), &list));
    let _ = std::fs::remove_file(&tmp);
    Ok(ngfxe_digest::sha256_hex(&listed?).to_string())
}

/// Writes `out`'s stamp: the inputs (repository-relative paths) and their digest now.
///
/// # Errors
///
/// `tree_of`'s, or the file not written.
pub fn write(out: &Path, root: &Path, inputs: &[String]) -> Result<String, String> {
    let tree = tree_of(root, inputs)?;
    let mut text = format!("{SCHEMA}\ntree {tree}\n");
    for i in inputs {
        text.push_str(&format!("input {i}\n"));
    }
    std::fs::write(out.join(FILE), text).map_err(|e| format!("cannot write {}: {e}", out.join(FILE).display()))?;
    Ok(tree)
}

/// Whether the build at `dist` was made from the working tree at `root` as it is now: `Err` says why not, and how to
/// make one that is.
///
/// # Errors
///
/// The stamp missing or not one this reads, or another tree's.
pub fn check(dist: &Path, root: &Path) -> Result<(), String> {
    let again = format!("rebuild it with `cargo xtask web --out {}`", dist.display());
    let text = std::fs::read_to_string(dist.join(FILE)).map_err(|_| {
        format!(
            "the web build at {} has no {FILE} (made before stamps, or not by `cargo xtask web`): {again}",
            dist.display()
        )
    })?;
    let mut lines = text.lines();
    if lines.next() != Some(SCHEMA) {
        return Err(format!("{}: not an {SCHEMA} stamp: {again}", dist.join(FILE).display()));
    }
    let mut tree = None;
    let mut inputs = Vec::new();
    for l in lines {
        if let Some(t) = l.strip_prefix("tree ") {
            tree = Some(t.to_owned());
        } else if let Some(i) = l.strip_prefix("input ") {
            inputs.push(i.to_owned());
        }
    }
    let built = tree.ok_or_else(|| format!("{}: no tree: {again}", dist.join(FILE).display()))?;
    let now = tree_of(root, &inputs)?;
    if built == now {
        Ok(())
    } else {
        Err(format!(
            "the web build at {} was made from another tree than this one (its sources {}…, the working tree's {}…: \
             an edit since, committed or not): {again}",
            dist.display(),
            &built[..12.min(built.len())],
            &now[..12.min(now.len())]
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::TempDir;

    /// The same tree the same stamp; another stamp refused with the rebuild command; none, reported.
    #[test]
    fn a_build_of_this_tree_passes_and_another_is_refused() {
        let root = crate::corpus::repo_root();
        let probe = "tools/testkits/ngfxe-testkit/src/web_stamp.rs";
        let inputs = vec![String::from(probe)];
        let before = tree_of(&root, &inputs).expect("git");
        assert_eq!(before.len(), 64);
        assert_eq!(
            tree_of(&root, &inputs).expect("git"),
            before,
            "the same tree, the same stamp"
        );
        let scratch = TempDir::new("stamp-test").expect("a scratch directory");
        let dist = scratch.path();
        write(dist, &root, &inputs).unwrap();
        assert!(check(dist, &root).is_ok());
        // another input set's digest differs: the inputs are what is stamped
        assert_ne!(tree_of(&root, &[String::from("Cargo.lock")]).unwrap(), before);
        std::fs::write(
            dist.join(FILE),
            format!("{SCHEMA}\ntree {}\ninput {probe}\n", "0".repeat(64)),
        )
        .unwrap();
        let why = check(dist, &root).unwrap_err();
        assert!(
            why.contains("another tree") && why.contains("cargo xtask web --out"),
            "{why}"
        );
        std::fs::remove_file(dist.join(FILE)).unwrap();
        assert!(check(dist, &root).unwrap_err().contains("has no build-stamp.txt"));
    }
}
