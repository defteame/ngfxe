// SPDX-License-Identifier: MPL-2.0

//! The pre-commit hook's Prettier: the staged files of Prettier's kinds, each checked as the gate's `npm run check`
//! checks it, from its own package's folder, so the package's `.prettierignore` and settings apply (the root's
//! `.prettierignore` leaves `src` out whole). A file in no package is checked from the root, and only where the root's
//! `format:check` names it.
//!
//! Each folder runs the Prettier Node resolves from it; a package whose Prettier is not installed fails the hook,
//! saying how to install it (never another Prettier, never a file passed unread). The files are read as they stand in
//! the working tree.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::util::{self, process::has_program, process::merged, report::Report, tree::Source};

/// The kinds of file Prettier formats here (by extension): what a staged file must be for the hook to run Node.
const KINDS: &[&str] = &[
    "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "json", "jsonc", "json5", "css", "scss", "less", "html",
    "vue", "md", "mdx", "yaml", "yml", "graphql",
];

/// Where a staged file is checked: a package's folder (repository path, `/`), or the root's (`""`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Home(pub(crate) String);

impl Home {
    /// Its name as a finding says it.
    pub(crate) fn said(&self) -> &str {
        if self.0.is_empty() {
            "the repository's root"
        } else {
            &self.0
        }
    }
}

/// The npm workspace's members' folders (the root's `package.json`, `workspaces`), and the root's own `format:check`'s
/// paths (what follows `--check`).
pub(crate) struct Workspace {
    pub(crate) packages: Vec<String>,
    pub(crate) root_checks: Vec<String>,
}

/// The workspace as the root's `package.json` has it.
pub(crate) fn workspace(root: &Path) -> Result<Workspace> {
    let text = std::fs::read_to_string(root.join("package.json")).context("cannot read package.json")?;
    let top: Value = serde_json::from_str(&text).context("package.json does not parse")?;
    let packages = top["workspaces"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|w| w.as_str().map(|s| s.trim_end_matches('/').to_owned()))
        .collect();
    let script = top["scripts"]["format:check"].as_str().unwrap_or("");
    let root_checks = script
        .split_whitespace()
        .skip_while(|w| *w != "--check")
        .skip(1)
        .filter(|w| !w.starts_with('-'))
        .map(|w| w.trim_end_matches('/').to_owned())
        .collect();
    Ok(Workspace { packages, root_checks })
}

/// The staged files of Prettier's kinds, each under the folder it is checked from, as that folder's
/// paths; a root's file the root's `format:check` does not name is no one's (left out).
pub(crate) fn plan(ws: &Workspace, staged: &[String]) -> BTreeMap<Home, Vec<String>> {
    let mut out: BTreeMap<Home, Vec<String>> = BTreeMap::new();
    for path in staged {
        let kind = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        if !kind.is_some_and(|k| KINDS.contains(&k.as_str())) {
            continue;
        }
        // the nearest package: the longest folder the path lies under
        let home = ws
            .packages
            .iter()
            .filter(|p| path.starts_with(&format!("{p}/")))
            .max_by_key(|p| p.len());
        match home {
            Some(p) => out
                .entry(Home(p.clone()))
                .or_default()
                .push(path[p.len() + 1..].to_owned()),
            None => {
                let named = ws
                    .root_checks
                    .iter()
                    .any(|c| path == c || path.starts_with(&format!("{c}/")));
                if named {
                    out.entry(Home(String::new())).or_default().push(path.clone());
                }
            }
        }
    }
    out
}

/// The Prettier Node resolves from `dir` (a folder of the repository at `root`): its `bin/prettier.cjs` in the nearest
/// `node_modules/prettier` from `dir` up to `root`, and its version; `None` where none is installed.
pub(crate) fn resolve(root: &Path, dir: &Path) -> Option<(PathBuf, String)> {
    let mut at = Some(dir);
    while let Some(d) = at {
        let p = d.join("node_modules").join("prettier");
        if let Ok(text) = std::fs::read_to_string(p.join("package.json")) {
            let version = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["version"].as_str().map(str::to_owned))
                .unwrap_or_default();
            return Some((p.join("bin").join("prettier.cjs"), version));
        }
        // the walk stops at the root: `dir` is the root's own folder, or one below it
        if d == root {
            break;
        }
        at = d.parent();
    }
    None
}

/// The Prettier version the lock installs for `home` (its own `node_modules/prettier`, else the root's): what a failure
/// for want of it names.
pub(crate) fn locked(root: &Path, home: &Home) -> Option<String> {
    let text = std::fs::read_to_string(root.join("package-lock.json")).ok()?;
    let lock: Value = serde_json::from_str(&text).ok()?;
    let own = format!("{}/node_modules/prettier", home.0);
    [own.as_str(), "node_modules/prettier"]
        .into_iter()
        .find_map(|k| lock["packages"][k]["version"].as_str().map(str::to_owned))
}

/// The files of `plan` (each folder's paths) checked by the Prettier of their folder, into `r`.
pub(crate) fn check_plan(root: &Path, plan: &BTreeMap<Home, Vec<String>>, r: &mut Report) {
    if plan.is_empty() {
        return;
    }
    if !has_program("node", &["--version"]) {
        r.fail("Node is not installed: the staged web files cannot be checked (Node 22.18 or later, then npm ci)");
        return;
    }
    for (home, files) in plan {
        let dir = root.join(&home.0);
        let Some((bin, version)) = resolve(root, &dir) else {
            let wanted = locked(root, home).map_or_else(String::new, |v| format!(" {v}"));
            r.fail(format!(
                "{}: its prettier{wanted} is not installed (run npm ci at the repository's root)",
                home.said()
            ));
            continue;
        };
        let out = Command::new("node")
            .arg(&bin)
            .args([
                "--check",
                "--ignore-unknown",
                "--no-error-on-unmatched-pattern",
                "--no-color",
            ])
            .args(files)
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output();
        match out {
            Err(e) => r.fail(format!("{}: prettier {version} did not run: {e}", home.said())),
            Ok(o) if o.status.success() => {
                r.note(format!("{}: {} file(s), prettier {version}", home.said(), files.len()))
            }
            Ok(o) => {
                // its words without colour, whatever the terminal it thought it had
                let text = plain(&merged(&o));
                // `[warn] <file>` for each file not formatted, then a summary line
                let bad: Vec<&str> = text
                    .lines()
                    .filter_map(|l| l.strip_prefix("[warn] "))
                    .filter(|f| files.iter().any(|x| x.as_str() == *f))
                    .collect();
                if bad.is_empty() {
                    r.fail(format!(
                        "{}: prettier {version} failed: {}",
                        home.said(),
                        util::process::tail(&text, 10)
                    ));
                }
                for f in bad {
                    let shown = if home.0.is_empty() {
                        f.to_owned()
                    } else {
                        format!("{}/{f}", home.0)
                    };
                    r.fail(format!(
                        "{}: {shown} is not formatted (run `npm run format` in {})",
                        home.said(),
                        home.said()
                    ));
                }
            }
        }
    }
}

/// `text` without its terminal colours (`ESC [ … m`): Prettier colours its `[warn]` even where it is asked not to on
/// some hosts, and its words are read here.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            // the sequence's parameters, up to its final letter
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The hook's Prettier over the commit's staged files.
pub(crate) fn check_staged(root: &Path) -> Result<Report> {
    let mut r = Report::new("prettier");
    let ws = workspace(root)?;
    let staged = util::tree::paths(root, Source::Staged)?;
    check_plan(root, &plan(&ws, &staged), &mut r);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use super::{Home, Workspace, check_plan, plain, plan, resolve};
    use crate::util::{self, report::Report};

    /// Prettier's words read without its colours, as it printed them on this host (`[warn]` coloured); words without
    /// colour as they are.
    #[test]
    fn prettiers_words_are_read_without_their_colours() {
        assert_eq!(
            plain("Checking formatting...\n[\u{1b}[33mwarn\u{1b}[39m] bad.mjs\n"),
            "Checking formatting...\n[warn] bad.mjs\n"
        );
        assert_eq!(plain("[warn] a.mjs"), "[warn] a.mjs");
        assert_eq!(plain("\u{1b}[1;31merror\u{1b}[0m x"), "error x");
    }

    fn ws() -> Workspace {
        Workspace {
            packages: vec![
                "src/apps/app".into(),
                "src/libs/kit".into(),
                "src/libs/kit/inner".into(),
            ],
            root_checks: vec!["package.json".into(), "eslint.config.js".into(), "tools/browser".into()],
        }
    }

    /// Each staged file of Prettier's kinds goes to the nearest package's folder as its path there; a root's file the
    /// root's own format:check names goes to the root; any other file, and a file of another kind, to none.
    #[test]
    fn each_staged_file_is_checked_from_its_own_package() {
        let staged: Vec<String> = [
            "src/apps/app/test/drive.test.mjs",
            "src/apps/app/src/a.tsx",
            "src/libs/kit/inner/x.ts",
            "src/libs/kit/y.css",
            "tools/browser/cdp.mjs",
            "package.json",
            "tools/diag/loki.mjs",
            "src/apps/app/build.rs",
            "Cargo.toml",
            "src/apps/application/z.ts",
        ]
        .map(String::from)
        .to_vec();
        let p = plan(&ws(), &staged);
        let want: BTreeMap<Home, Vec<String>> = [
            (Home(String::new()), vec!["tools/browser/cdp.mjs", "package.json"]),
            (Home("src/apps/app".into()), vec!["test/drive.test.mjs", "src/a.tsx"]),
            (Home("src/libs/kit".into()), vec!["y.css"]),
            (Home("src/libs/kit/inner".into()), vec!["x.ts"]),
        ]
        .into_iter()
        .map(|(h, v)| (h, v.into_iter().map(String::from).collect()))
        .collect();
        assert_eq!(p, want);
        assert_eq!(Home(String::new()).said(), "the repository's root");
    }

    /// A folder whose Prettier is installed nowhere from it up to the root has none; one the root installs, the
    /// root's, with its version.
    #[test]
    fn prettier_is_resolved_up_to_the_root_and_no_further() {
        let tmp = ngfxe_testkit::scratch::TempDir::new("xtask-prettier-resolve").unwrap();
        let root = tmp.path();
        let pkg = root.join("src").join("pkg");
        std::fs::create_dir_all(&pkg).unwrap();
        assert!(resolve(root, &pkg).is_none());
        let p = root.join("node_modules").join("prettier");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("package.json"), r#"{ "name": "prettier", "version": "9.8.7" }"#).unwrap();
        let (bin, version) = resolve(root, &pkg).unwrap();
        assert_eq!(version, "9.8.7");
        assert!(bin.ends_with(Path::new("prettier").join("bin").join("prettier.cjs")));
    }

    /// A package whose Prettier is not installed fails the hook in words, the lock's version named; never checked by
    /// another Prettier, never passed.
    #[test]
    fn a_package_without_its_prettier_fails_in_words() {
        let tmp = ngfxe_testkit::scratch::TempDir::new("xtask-prettier-missing").unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        std::fs::write(
            root.join("package-lock.json"),
            r#"{ "packages": { "node_modules/prettier": { "version": "3.9.9" } } }"#,
        )
        .unwrap();
        std::fs::write(root.join("pkg").join("a.mjs"), "const a = [1,2,3]\n").unwrap();
        let plan: BTreeMap<Home, Vec<String>> = [(Home("pkg".into()), vec!["a.mjs".to_owned()])].into();
        let mut r = Report::new("prettier");
        check_plan(root, &plan, &mut r);
        if r.failures.iter().any(|f| f.starts_with("Node is not installed")) {
            return;
        }
        assert_eq!(
            r.failures,
            ["pkg: its prettier 3.9.9 is not installed (run npm ci at the repository's root)"]
        );
    }

    /// The case the hook is for, on a tree of the test's own with the repository's own Prettier linked in: a file the
    /// root's ignore file passes unread (it leaves the package out, as the repository's leaves `src` out) fails from its
    /// package, naming the package and the file; a file of no package the root's format:check names, checked from the
    /// root, fails the same way; formatted files pass. Said and passed over where the repository has no Prettier
    /// installed, or no Node.
    #[test]
    fn a_file_the_roots_prettier_passes_unread_fails_from_its_package() {
        let repo = util::tree::repo_root();
        let Some(_) = resolve(&repo, &repo) else {
            println!("prettier: not installed in the repository (npm ci): the end-to-end case not run");
            return;
        };
        if !util::process::has_program("node", &["--version"]) {
            println!("prettier: no Node: the end-to-end case not run");
            return;
        }
        let tmp = ngfxe_testkit::scratch::TempDir::new("xtask-prettier-e2e").unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        std::fs::create_dir_all(root.join("tools")).unwrap();
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        // the repository's own Prettier, linked (a junction on Windows: no privilege needed)
        let link = root.join("node_modules").join("prettier");
        let target = repo.join("node_modules").join("prettier");
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(&target)
                .output()
                .unwrap();
            assert!(made.status.success(), "{}", util::process::merged(&made));
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        std::fs::write(root.join(".prettierignore"), "pkg\nnode_modules\n").unwrap();
        std::fs::write(root.join(".prettierrc.json"), "{ \"printWidth\": 120 }\n").unwrap();
        let bad = "const a = [1,2,3]\n";
        let good = "const a = [1, 2, 3];\n";
        std::fs::write(root.join("pkg").join("bad.mjs"), bad).unwrap();
        std::fs::write(root.join("pkg").join("good.mjs"), good).unwrap();
        std::fs::write(root.join("tools").join("bad.mjs"), bad).unwrap();
        // the root's own check passes the package's file unread
        let mut from_root = Report::new("prettier");
        let unread: BTreeMap<Home, Vec<String>> = [(Home(String::new()), vec!["pkg/bad.mjs".to_owned()])].into();
        check_plan(root, &unread, &mut from_root);
        assert!(from_root.ok(), "{:?}", from_root.failures);
        // from its package it is read, and refused
        let ws = Workspace {
            packages: vec!["pkg".into()],
            root_checks: vec!["tools".into()],
        };
        let staged = ["pkg/bad.mjs", "pkg/good.mjs", "tools/bad.mjs"]
            .map(String::from)
            .to_vec();
        let mut r = Report::new("prettier");
        check_plan(root, &plan(&ws, &staged), &mut r);
        assert_eq!(
            r.failures,
            [
                "the repository's root: tools/bad.mjs is not formatted (run `npm run format` in the repository's root)",
                "pkg: pkg/bad.mjs is not formatted (run `npm run format` in pkg)",
            ],
        );
        // the link taken off before the scratch folder goes: never the repository's Prettier with it
        #[cfg(windows)]
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir"])
            .arg(&link)
            .output();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&link);
    }
}
