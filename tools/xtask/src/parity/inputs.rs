// SPDX-License-Identifier: MPL-2.0

//! What a range of commits changes of a closure of the workspace's crates, under `parity-path` and `gui-path`: each
//! names its roots (the closure follows normal edges, [`crate::util::workspace::Resolved::closure`]) and `gui-path` the files
//! it takes whole; the A/B tool's version counts its own crates' files by the same rules.
//!
//! **Touching a closure** is any of:
//! - a file of a workspace crate in it, but for what never reaches its library or binary: its `tests/`, `benches/` and
//!   `examples/`, its Markdown and its generated `clippy.toml`;
//! - a file such a crate compiles in from wherever it is ([`includes`]): `include_str!`, `include_bytes!`, `include!`
//!   and `#[path = …]` with a literal path in the code of its `src/` and `build.rs` — the default key maps,
//!   `ngfxe-app-model`'s `keymaps/`; a products crate's machine-digest pins are files of its own `src/`. A build
//!   script's own reads are not seen (no crate of the parity path has one);
//! - a workspace build input: the root `Cargo.toml` (profiles, workspace dependencies), `rust-toolchain.toml`,
//!   `.cargo/config.toml`;
//! - `Cargo.lock`, when a third-party package of the closure changed version, source or checksum (a lock change for a
//!   package outside the closure does not count).
//!
//! The closure is the working tree's (the candidate's): a crate the range adds to it is in it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::util::lex::included_by;
use crate::util::workspace::{self, DepKind, Resolved};
use crate::util::{self, process::run_capture, tree::Source, tree::slash};

/// The workspace's build inputs outside any crate; `Cargo.lock` is judged apart.
pub(crate) const BUILD_INPUTS: [&str; 3] = ["Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml"];

/// Where a changed file lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// A crate of the closure, in what builds it.
    Path(String),
    /// A crate of the closure, in what never reaches its library or binary (tests, docs).
    PathNotBuilt(String),
    /// A workspace build input.
    BuildInput,
    /// `Cargo.lock` (judged by [`lock_changes`]).
    Lock,
    /// Anything else: another crate, the docs, the goldens.
    Outside,
}

/// Whether `rest` (a path inside a crate's directory) never reaches its library or binary.
pub(crate) fn not_built(rest: &str) -> bool {
    ["tests/", "benches/", "examples/"].iter().any(|d| rest.starts_with(d))
        || rest == "clippy.toml"
        || Path::new(rest)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Where `file` (relative to the workspace root, `/`-separated) lands: `members` are every member's
/// (name, directory), `path` the names of the closure's members, `included` the files they compile in from wherever
/// they are, each with its member ([`includes`]).
pub(crate) fn place(
    file: &str,
    members: &[(&str, &str)],
    path: &BTreeSet<&str>,
    included: &BTreeMap<String, String>,
) -> Place {
    let file = slash(file);
    if file == "Cargo.lock" {
        return Place::Lock;
    }
    if BUILD_INPUTS.contains(&file.as_str()) {
        return Place::BuildInput;
    }
    if let Some(member) = included.get(&file) {
        return Place::Path(member.clone());
    }
    // the member whose directory holds the file, the deepest one
    let owner = members
        .iter()
        .filter(|(_, d)| !d.is_empty() && file.strip_prefix(*d).is_some_and(|r| r.starts_with('/')))
        .max_by_key(|(_, d)| d.len());
    match owner {
        Some((name, d)) if path.contains(name) => {
            let rest = &file[d.len() + 1..];
            if not_built(rest) {
                Place::PathNotBuilt((*name).to_owned())
            } else {
                Place::Path((*name).to_owned())
            }
        }
        _ => Place::Outside,
    }
}

/// The files `members` (name, directory) compile in from wherever they are, each with the member that
/// does: every target of [`included_by`] over the code of a member's `src/**.rs` and `build.rs` in
/// the working tree. The first member by name keeps a file two of them include.
pub(crate) fn includes(root: &Path, members: &[(&str, &str)]) -> Result<BTreeMap<String, String>> {
    let files = util::tree::paths(root, Source::Worktree)?;
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut by_name: Vec<&(&str, &str)> = members.iter().filter(|(_, d)| !d.is_empty()).collect();
    by_name.sort();
    for (name, dir) in by_name {
        let src_dir = format!("{dir}/src/");
        let build = format!("{dir}/build.rs");
        for f in files
            .iter()
            .filter(|f| (f.starts_with(&src_dir) && f.ends_with(".rs")) || **f == build)
        {
            let Ok(text) = std::fs::read_to_string(root.join(f)) else {
                continue;
            };
            for target in included_by(f, dir, &text) {
                out.entry(target).or_insert_with(|| (*name).to_owned());
            }
        }
    }
    Ok(out)
}

/// The packages named in `names` whose entries in two `Cargo.lock` texts differ (a version, source or checksum
/// changed, added or gone).
pub(crate) fn lock_changes(base: &str, head: &str, names: &BTreeSet<&str>) -> Result<Vec<String>> {
    let (a, b) = (workspace::lock_entries(base)?, workspace::lock_entries(head)?);
    Ok(names
        .iter()
        .filter(|n| a.get(**n) != b.get(**n))
        .map(|n| (*n).to_owned())
        .collect())
}

/// What a range changes of a closure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Touch {
    /// The range, as said.
    pub(crate) range: String,
    /// Files changed in all.
    pub(crate) files: usize,
    /// The closure's crates it changes, with their files.
    pub(crate) crates: BTreeMap<String, Vec<String>>,
    /// Build inputs it changes.
    pub(crate) inputs: Vec<String>,
    /// Third-party packages of the closure whose `Cargo.lock` entries changed.
    pub(crate) lock: Vec<String>,
    /// Files outside the crates that are named whole (the GUI path's web workspace, its trials; [`touch_with`]).
    pub(crate) also: Vec<String>,
    /// Files of the closure's crates that never reach a build (tests, docs).
    pub(crate) not_built: usize,
}

impl Touch {
    /// The range touches the closure.
    pub(crate) fn touches(&self) -> bool {
        !self.crates.is_empty() || !self.inputs.is_empty() || !self.lock.is_empty() || !self.also.is_empty()
    }
}

/// A range to judge: from `base` to `head` (a commit), or to the working tree (with its uncommitted changes).
pub(crate) struct Range {
    /// The base commit.
    pub(crate) base: String,
    /// The head commit; `None`: the working tree.
    pub(crate) head: Option<String>,
}

/// The files changed from `r.base` to its head, in order (renames as their two paths); the working tree's untracked
/// files counted as changes. `filter`: only those `git diff --diff-filter` keeps; `pathspec`: only those it names.
pub(crate) fn diff_names(root: &Path, r: &Range, filter: Option<&str>, pathspec: Option<&str>) -> Result<Vec<String>> {
    let filter = filter.map(|f| format!("--diff-filter={f}"));
    let mut diff = vec!["diff", "--name-only", "--no-renames"];
    diff.extend(filter.as_deref());
    diff.push(r.base.as_str());
    diff.extend(r.head.as_deref());
    let mut untracked = vec!["ls-files", "--others", "--exclude-standard"];
    if let Some(p) = pathspec {
        diff.extend(["--", p]);
        untracked.extend(["--", p]);
    }
    let mut files: BTreeSet<String> = run_capture(root, "git", &diff)?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| slash(l.trim()))
        .collect();
    if r.head.is_none() {
        for l in run_capture(root, "git", &untracked)?.lines() {
            if !l.trim().is_empty() {
                files.insert(slash(l.trim()));
            }
        }
    }
    Ok(files.into_iter().collect())
}

/// What `r` changes of the normal-dependency closure of `roots` in `g` (the workspace's at `root`) — its crates, the
/// files they compile in, the build inputs, the lock's third-party packages of the closure — and of the files `also`
/// names whole wherever they are (`gui-path`'s web workspace and trials; none for the parity path).
pub(crate) fn touch_with(
    root: &Path,
    g: &Resolved,
    roots: &[&str],
    also: &dyn Fn(&str) -> bool,
    r: &Range,
    said: &str,
) -> Result<Touch> {
    let files = diff_names(root, r, None, None)?;
    let locks = || -> Result<(String, String)> {
        let base = run_capture(root, "git", &["show", &format!("{}:Cargo.lock", r.base)])?;
        let head = match &r.head {
            Some(h) => run_capture(root, "git", &["show", &format!("{h}:Cargo.lock")])?,
            None => std::fs::read_to_string(root.join("Cargo.lock")).context("cannot read Cargo.lock")?,
        };
        Ok((base, head))
    };
    placed(root, g, roots, also, &files, &locks, said)
}

/// Every workspace member: (name, directory).
fn member_dirs(g: &Resolved) -> Vec<(&str, &str)> {
    g.packages
        .iter()
        .filter(|p| p.member)
        .map(|p| (p.name.as_str(), p.dir.as_str()))
        .collect()
}

/// [`touch_with`] over a list of changed files (repository-relative, `/`-separated); `locks` gives the base's and the
/// head's `Cargo.lock` texts when the list holds the lock.
pub(crate) fn placed(
    root: &Path,
    g: &Resolved,
    roots: &[&str],
    also: &dyn Fn(&str) -> bool,
    files: &[String],
    locks: &dyn Fn() -> Result<(String, String)>,
    said: &str,
) -> Result<Touch> {
    let closure = g.closure(roots, DepKind::normal)?;
    let path: BTreeSet<&str> = closure.iter().filter(|p| p.member).map(|p| p.name.as_str()).collect();
    let third: BTreeSet<&str> = closure.iter().filter(|p| !p.member).map(|p| p.name.as_str()).collect();
    let members = member_dirs(g);
    let path_members: Vec<(&str, &str)> = closure
        .iter()
        .filter(|p| p.member)
        .map(|p| (p.name.as_str(), p.dir.as_str()))
        .collect();
    let included = includes(root, &path_members)?;
    let mut t = Touch {
        range: said.to_owned(),
        files: files.len(),
        ..Touch::default()
    };
    for f in files {
        if also(f) {
            t.also.push(f.clone());
            continue;
        }
        match place(f, &members, &path, &included) {
            Place::Path(c) => t.crates.entry(c).or_default().push(f.clone()),
            Place::PathNotBuilt(_) => t.not_built += 1,
            Place::BuildInput => t.inputs.push(f.clone()),
            Place::Lock => {
                let (base, head) = locks()?;
                t.lock = lock_changes(&base, &head, &third)?;
            }
            Place::Outside => {}
        }
    }
    Ok(t)
}

/// The default range: from the merge base of `HEAD` and `main` (else `origin/main`) — `NGFXE_PARITY_BASE` when set —
/// to the working tree. `None` when there is no such base.
pub(crate) fn default_range(root: &Path) -> Option<(Range, String)> {
    if let Some(b) = std::env::var_os(util::env::PARITY_BASE).filter(|v| !v.is_empty()) {
        let b = b.to_string_lossy().into_owned();
        let c = crate::parity::worktree::commit(root, &b).ok()?;
        let said = format!("{b} ({})..the working tree", crate::parity::worktree::short(&c));
        return Some((Range { base: c, head: None }, said));
    }
    for main in ["main", "origin/main"] {
        if let Ok(mb) = run_capture(root, "git", &["merge-base", "HEAD", main]) {
            let c = mb.trim().to_owned();
            let said = format!(
                "{main}'s merge base ({})..the working tree",
                crate::parity::worktree::short(&c)
            );
            return Some((Range { base: c, head: None }, said));
        }
    }
    None
}

/// What `parity-path` or `gui-path` is asked: `[A..B | --base REV [--head REV]] [--list]`, and `--json` for a command
/// that takes it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    range: Option<String>,
    base: Option<String>,
    head: Option<String>,
    /// `--list`.
    pub(crate) list: bool,
    /// `--json`.
    pub(crate) json: bool,
}

impl Asked {
    /// `command`'s arguments read; `takes_json`: whether it has `--json`.
    pub(crate) fn parse(command: &str, takes_json: bool, rest: &[String]) -> Result<Asked> {
        let mut asked = Asked::default();
        let mut it = rest.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--base" => asked.base = Some(it.next().context("--base needs a revision")?.clone()),
                "--head" => asked.head = Some(it.next().context("--head needs a revision")?.clone()),
                "--list" => asked.list = true,
                "--json" if takes_json => asked.json = true,
                s if !s.starts_with("--") && asked.range.is_none() => asked.range = Some(s.to_owned()),
                other => bail!(
                    "{command}: unknown argument `{other}`\nusage: cargo xtask {command} [A..B | --base REV [--head REV]] \
                     [--list]{}",
                    if takes_json { " [--json]" } else { "" }
                ),
            }
        }
        Ok(asked)
    }

    /// The range asked for, its revisions resolved, with how it is said (`shorts`: with its commits' short hashes);
    /// none asked for: [`default_range`], `None` when that has no base.
    pub(crate) fn range(&self, root: &Path, shorts: bool) -> Result<Option<(Range, String)>> {
        use crate::parity::worktree::{commit, short};
        let between = |a: &str, b: &str, ca: &str, cb: &str| {
            if shorts {
                format!("{a}..{b} ({}..{})", short(ca), short(cb))
            } else {
                format!("{a}..{b}")
            }
        };
        Ok(match (&self.range, &self.base) {
            (Some(rg), _) => {
                let (a, b) = rg.split_once("..").context("a range is A..B")?;
                let (ca, cb) = (commit(root, a)?, commit(root, b)?);
                let said = between(a, b, &ca, &cb);
                Some((
                    Range {
                        base: ca,
                        head: Some(cb),
                    },
                    said,
                ))
            }
            (None, Some(b)) => {
                let cb = commit(root, b)?;
                match &self.head {
                    Some(h) => {
                        let ch = commit(root, h)?;
                        let said = between(b, h, &cb, &ch);
                        Some((
                            Range {
                                base: cb,
                                head: Some(ch),
                            },
                            said,
                        ))
                    }
                    None => {
                        let said = if shorts {
                            format!("{b} ({})..the working tree", short(&cb))
                        } else {
                            format!("{b}..the working tree")
                        };
                        Some((Range { base: cb, head: None }, said))
                    }
                }
            }
            (None, None) => default_range(root),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commands_arguments_are_read_as_it_takes_them() {
        let args = |v: &[&str]| v.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
        let asked = Asked::parse("parity-path", true, &args(&["a..b", "--list", "--json"])).unwrap();
        assert_eq!(asked.range.as_deref(), Some("a..b"));
        assert!(asked.list && asked.json);
        let asked = Asked::parse("gui-path", false, &args(&["--base", "x", "--head", "y"])).unwrap();
        assert_eq!((asked.base.as_deref(), asked.head.as_deref()), (Some("x"), Some("y")));
        assert!(!asked.list && !asked.json);
        assert_eq!(
            Asked::parse("gui-path", false, &args(&["--json"]))
                .unwrap_err()
                .to_string(),
            "gui-path: unknown argument `--json`\nusage: cargo xtask gui-path [A..B | --base REV [--head REV]] [--list]"
        );
        assert_eq!(
            Asked::parse("parity-path", true, &args(&["a..b", "c..d"]))
                .unwrap_err()
                .to_string(),
            "parity-path: unknown argument `c..d`\nusage: cargo xtask parity-path [A..B | --base REV [--head REV]] \
             [--list] [--json]"
        );
        assert_eq!(
            Asked::parse("parity-path", true, &args(&["--base"]))
                .unwrap_err()
                .to_string(),
            "--base needs a revision"
        );
    }

    #[test]
    fn a_range_is_said_with_or_without_its_short_hashes() {
        // `HEAD` resolves wherever this repository is checked out
        let root = util::tree::repo_root();
        let head = crate::parity::worktree::commit(&root, "HEAD").unwrap();
        let short = crate::parity::worktree::short(&head);
        let asked = |v: &[&str]| {
            let args: Vec<String> = v.iter().map(|a| (*a).to_owned()).collect();
            Asked::parse("x", false, &args).unwrap()
        };
        let said = |a: &Asked, shorts: bool| a.range(&root, shorts).unwrap().unwrap().1;
        let two = asked(&["HEAD..HEAD"]);
        assert_eq!(said(&two, false), "HEAD..HEAD");
        assert_eq!(said(&two, true), format!("HEAD..HEAD ({short}..{short})"));
        let (r, _) = two.range(&root, false).unwrap().unwrap();
        assert_eq!(
            (r.base.as_str(), r.head.as_deref()),
            (head.as_str(), Some(head.as_str()))
        );
        let spelled = asked(&["--base", "HEAD", "--head", "HEAD"]);
        assert_eq!(said(&spelled, false), "HEAD..HEAD");
        assert_eq!(said(&spelled, true), format!("HEAD..HEAD ({short}..{short})"));
        let tree = asked(&["--base", "HEAD"]);
        assert_eq!(said(&tree, false), "HEAD..the working tree");
        assert_eq!(said(&tree, true), format!("HEAD ({short})..the working tree"));
        assert_eq!(tree.range(&root, false).unwrap().unwrap().0.head, None);
        assert!(asked(&["HEAD"]).range(&root, false).is_err(), "a range is A..B");
    }

    /// Every member: `core` and `core-derive`, inside `core`'s folder, are the closure's; `testkit` and `tools` are not.
    const MEMBERS: [(&str, &str); 4] = [
        ("core", "src/emu/core"),
        ("core-derive", "src/emu/core/derive"),
        ("testkit", "src/dev/testkit"),
        ("tools", "src/fw/tools"),
    ];

    #[test]
    fn a_changed_file_is_placed() {
        let path: BTreeSet<&str> = ["core", "core-derive"].into_iter().collect();
        let m = MEMBERS;
        let included: BTreeMap<String, String> = [
            ("data/keymaps/keymap.ini", "core"),
            ("src/emu/core/tests/golden/pins.tsv", "core"),
        ]
        .iter()
        .map(|(f, c)| ((*f).to_owned(), (*c).to_owned()))
        .collect();
        let at = |f: &str| place(f, &m, &path, &included);
        assert_eq!(at("src/emu/core/src/lib.rs"), Place::Path(String::from("core")));
        assert_eq!(at("src/emu/core/Cargo.toml"), Place::Path(String::from("core")));
        assert_eq!(
            at("src/emu/core/derive/src/lib.rs"),
            Place::Path(String::from("core-derive")),
            "the deepest member's directory"
        );
        assert_eq!(at("src/emu/core/tests/t.rs"), Place::PathNotBuilt(String::from("core")));
        assert_eq!(at("src/emu/core/README.md"), Place::PathNotBuilt(String::from("core")));
        assert_eq!(
            at("src/emu/core/clippy.toml"),
            Place::PathNotBuilt(String::from("core"))
        );
        assert_eq!(
            at("src/emu/corex/src/lib.rs"),
            Place::Outside,
            "a prefix is not a directory"
        );
        assert_eq!(at("src/fw/tools/src/lib.rs"), Place::Outside, "a crate off the path");
        assert_eq!(
            at("src/dev/testkit/src/lib.rs"),
            Place::Outside,
            "a dev-dependency is off the path"
        );
        assert_eq!(at("docs/x/x.md"), Place::Outside);
        assert_eq!(
            at("data/keymaps/keymap.ini"),
            Place::Path(String::from("core")),
            "a file a crate of the path compiles in from outside it"
        );
        assert_eq!(
            at("src/emu/core/tests/golden/pins.tsv"),
            Place::Path(String::from("core")),
            "… or from its tests' folder"
        );
        assert_eq!(at("data/keymaps/other.ini"), Place::Outside);
        assert_eq!(at("Cargo.toml"), Place::BuildInput);
        assert_eq!(at("rust-toolchain.toml"), Place::BuildInput);
        assert_eq!(at("Cargo.lock"), Place::Lock);
    }

    #[test]
    fn a_lock_change_counts_for_the_closures_packages_only() {
        let lock = |libc: &str, serde: &str| {
            format!(
                "version = 4\n\n[[package]]\nname = \"libc\"\nversion = \"{libc}\"\nsource = \"registry\"\nchecksum = \"a\"\n\n\
                 [[package]]\nname = \"serde\"\nversion = \"{serde}\"\nsource = \"registry\"\nchecksum = \"b\"\n"
            )
        };
        let names: BTreeSet<&str> = ["libc"].into_iter().collect();
        assert!(
            lock_changes(&lock("1.0", "1.0"), &lock("1.0", "2.0"), &names)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            lock_changes(&lock("1.0", "1.0"), &lock("1.1", "1.0"), &names).unwrap(),
            [String::from("libc")]
        );
    }
}
