// SPDX-License-Identifier: MPL-2.0

//! **The web build's stamp** (a GUI suite pointed at a web build older than the tree tests a stale app).
//! `cargo xtask web` writes [`FILE`] beside its output: what it was built from — the UI packages, the core, the locks,
//! the data and the workspace crates the wasm modules link ([`write()`]'s `inputs`) — as one digest of those paths'
//! state in the working tree, **uncommitted edits and new files included** (`tree_of`: `git add -A` of the inputs into
//! a temporary index, the repository's own untouched, then the SHA-256 of their entries). Tests and documents among
//! them are no part of a build and are left out (`EXCLUDE`). An input that is a repository of its own (a submodule:
//! the assets, whose skins the cores compile in and the pages copy with the sounds) is stamped by its own working tree
//! by the same rule, every file of it counted (its documents ship: the sounds' README and credits); a gitlink alone
//! would miss what is not committed there. The suites' helper (`ngfxe_tests::web`) computes the same over the stamp's
//! own inputs and refuses a build that does not match with a message giving the command that rebuilds it ([`check`]).

use std::path::Path;
use std::process::Command;

/// The stamp's file, beside the build's folders.
pub const FILE: &str = "build-stamp.txt";

/// Its first line. `/1` stamped no repository of its own among the inputs (a build of one tells nothing of the assets
/// it was made from), and is refused.
pub const SCHEMA: &str = "ngfxe.web-stamp/2";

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

/// The entries of `paths` (pathspecs, `exclude` left out) in the working tree of the repository at `dir` as its index
/// would hold them after `git add -A`: `git ls-files -s -z` of a temporary copy of its index, its own untouched.
///
/// # Errors
///
/// No git, no repository, or a path git refuses.
fn entries(dir: &Path, paths: &[&str], exclude: &[&str]) -> Result<Vec<u8>, String> {
    let real = String::from_utf8_lossy(&git(dir, None, &["rev-parse", "--git-path", "index"])?)
        .trim()
        .to_owned();
    let real = dir.join(real);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = std::env::temp_dir().join(format!("ngfxe-stamp-{}-{nanos}.index", std::process::id()));
    // the repository's index as the start: git's own record of what it has hashed, so only what changed is read
    std::fs::copy(&real, &tmp).map_err(|e| format!("cannot copy the index {}: {e}", real.display()))?;
    let mut spec: Vec<&str> = vec!["--"];
    spec.extend(paths);
    spec.extend(exclude);
    let mut add = vec!["add", "-A", "--ignore-errors"];
    add.extend(&spec);
    let mut list = vec!["ls-files", "-s", "-z"];
    list.extend(&spec);
    let listed = git(dir, Some(&tmp), &add).and_then(|_| git(dir, Some(&tmp), &list));
    let _ = std::fs::remove_file(&tmp);
    listed
}

/// The inputs' state in the working tree at `root`: a SHA-256, in lower-case hexadecimal. An input that is a
/// repository of its own (its folder holds a `.git`: a submodule) counts by its own working tree, every file of it,
/// after the others' entries and its path.
///
/// # Errors
///
/// No git, no repository, or an input git refuses.
fn tree_of(root: &Path, inputs: &[String]) -> Result<String, String> {
    let (repos, paths): (Vec<&str>, Vec<&str>) = inputs
        .iter()
        .map(String::as_str)
        .partition(|i| root.join(i).join(".git").exists());
    // no path at all would be every file of the tree to git: none, then
    let mut listed = if paths.is_empty() {
        Vec::new()
    } else {
        entries(root, &paths, &EXCLUDE)?
    };
    for r in repos {
        listed.extend_from_slice(format!("repository {r}\0").as_bytes());
        listed.extend(entries(&root.join(r), &["."], &[])?);
    }
    Ok(ngfxe_digest::sha256_hex(&listed).to_string())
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
        // a stamp of the schema before, which held no repository of its own, refused
        std::fs::write(
            dist.join(FILE),
            format!("ngfxe.web-stamp/1\ntree {before}\ninput {probe}\n"),
        )
        .unwrap();
        assert!(
            check(dist, &root)
                .unwrap_err()
                .contains("not an ngfxe.web-stamp/2 stamp")
        );
    }

    /// A repository of its own among the inputs (the assets' submodule) is stamped by its working tree: an edit there,
    /// never added, a new file and a document each make another stamp, and a build stamped before is refused after;
    /// its own index is left as it was.
    #[test]
    fn a_repository_among_the_inputs_is_stamped_by_its_own_working_tree() {
        let scratch = TempDir::new("stamp-repo").expect("a scratch directory");
        let top = scratch.path().join("tree");
        let assets = top.join("assets");
        std::fs::create_dir_all(assets.join("skins")).unwrap();
        let run = |dir: &Path, args: &[&str]| {
            git(dir, None, args).unwrap_or_else(|e| panic!("{e}"));
        };
        run(&top, &["init", "-q"]);
        std::fs::write(top.join("Cargo.lock"), "lock").unwrap();
        run(&top, &["add", "Cargo.lock"]);
        run(&assets, &["init", "-q"]);
        std::fs::write(assets.join("skins/skin.json"), "{}").unwrap();
        std::fs::write(assets.join("README.md"), "notes").unwrap();
        run(&assets, &["add", "-A"]);
        let inputs = vec![String::from("Cargo.lock"), String::from("assets")];
        let before = tree_of(&top, &inputs).unwrap();
        assert_eq!(tree_of(&top, &inputs).unwrap(), before, "the same tree, the same stamp");
        assert_ne!(
            tree_of(&top, &inputs[..1]).unwrap(),
            before,
            "the repository's files are stamped"
        );
        let index = std::fs::read(assets.join(".git/index")).unwrap();
        std::fs::write(assets.join("skins/skin.json"), "{\"version\": 2}").unwrap();
        let edited = tree_of(&top, &inputs).unwrap();
        assert_ne!(edited, before, "an edit not added");
        assert_eq!(
            std::fs::read(assets.join(".git/index")).unwrap(),
            index,
            "the repository's own index untouched"
        );
        std::fs::write(assets.join("skins/new.webp"), "picture").unwrap();
        let added = tree_of(&top, &inputs).unwrap();
        assert_ne!(added, edited, "a new file");
        std::fs::write(assets.join("README.md"), "other notes").unwrap();
        assert_ne!(tree_of(&top, &inputs).unwrap(), added, "a document");
        // all as it was: the first stamp again
        std::fs::remove_file(assets.join("skins/new.webp")).unwrap();
        std::fs::write(assets.join("skins/skin.json"), "{}").unwrap();
        std::fs::write(assets.join("README.md"), "notes").unwrap();
        assert_eq!(tree_of(&top, &inputs).unwrap(), before);
        // a build stamped now, refused once a skin changes
        let dist = scratch.path().join("web");
        std::fs::create_dir_all(&dist).unwrap();
        write(&dist, &top, &inputs).unwrap();
        assert!(check(&dist, &top).is_ok());
        std::fs::write(assets.join("skins/skin.json"), "{\"version\": 3}").unwrap();
        let why = check(&dist, &top).unwrap_err();
        assert!(why.contains("another tree"), "{why}");
    }
}
