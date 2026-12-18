// SPDX-License-Identifier: MPL-2.0

//! A binary built at a commit, in a temporary worktree of its own (the A/B's base side: `ngfxe` built from the
//! base commit): `git worktree add --detach` into a scratch directory outside every git tree, its submodules checked
//! out (`git submodule update --init`: a commit's builds read the catalog and the assets), `cargo build --locked`
//! there in the named profile, the binary copied out, the worktree removed — also when the build fails ([`Worktree`]'s
//! drop) — and `git worktree prune` after.
//!
//! The build's target directory is `<target>/ab/<name>` (kept between runs: the third-party crates build once; the
//! workspace's own crates rebuild, their paths being new).

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};

use crate::util::workspace::target_dir;
use crate::util::{process::cargo, process::run_capture};

/// A commit's full hash (`git rev-parse --verify <rev>^{commit}`).
pub(crate) fn commit(root: &Path, rev: &str) -> Result<String> {
    let c = run_capture(root, "git", &["rev-parse", "--verify", &format!("{rev}^{{commit}}")])
        .with_context(|| format!("`{rev}` names no commit"))?;
    Ok(c.trim().to_owned())
}

/// The first 7 hex digits.
pub(crate) fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// Whether the working tree has changes `git status` sees (tracked or untracked, ignored files aside).
pub(crate) fn dirty(root: &Path) -> bool {
    run_capture(root, "git", &["status", "--porcelain", "--untracked-files=normal"]).is_ok_and(|s| !s.trim().is_empty())
}

/// What the base worktree's `git submodule update` is told before the subcommand: each submodule of the commit's
/// `.gitmodules` that this checkout holds a store of (`git rev-parse --git-path modules/<name>` at `root`) is taken
/// from that store (`-c submodule.<name>.url=<store>`) with git's file transport allowed (`-c
/// protocol.file.allow=always`, which git 2.54 requires), so no network is needed. A submodule with no store here comes
/// from its configured URL. Nothing is written to any configuration.
fn submodule_args(root: &Path, worktree: &Path) -> Vec<String> {
    let mut args = Vec::new();
    let paths = run_capture(
        worktree,
        "git",
        &[
            "config",
            "--file",
            ".gitmodules",
            "--get-regexp",
            r"^submodule\..*\.path$",
        ],
    )
    .unwrap_or_default();
    for line in paths.lines() {
        let Some(name) = line
            .split_whitespace()
            .next()
            .and_then(|k| k.strip_prefix("submodule."))
            .and_then(|k| k.strip_suffix(".path"))
        else {
            continue;
        };
        let Ok(store) = run_capture(root, "git", &["rev-parse", "--git-path", &format!("modules/{name}")]) else {
            continue;
        };
        let store = root.join(store.trim());
        if store.join("HEAD").is_file() {
            args.push(String::from("-c"));
            args.push(format!(
                "submodule.{name}.url={}",
                store.display().to_string().replace('\\', "/")
            ));
        }
    }
    let own = run_capture(root, "git", &["config", "--local", "--get", "protocol.file.allow"]).unwrap_or_default();
    if !args.is_empty() || own.trim() == "always" {
        args.extend([String::from("-c"), String::from("protocol.file.allow=always")]);
    }
    args
}

/// A worktree, removed when dropped.
pub(crate) struct Worktree {
    root: PathBuf,
    path: PathBuf,
}

impl Worktree {
    /// `git worktree add --detach <path> <commit>` from the repository at `root`, then the submodules the commit's
    /// `.gitmodules` lists checked out at its gitlinks (`git submodule update --init`, from wherever the repository's
    /// configuration says each comes from): a commit's builds read the catalog and the assets, and the A/B's base
    /// side takes its built-in sounds from its own tree. A commit with no `.gitmodules` has nothing to check out.
    ///
    /// Each submodule comes from this checkout's own store of it where there is one, git's file transport allowed
    /// for it on the command line alone ([`submodule_args`]): git's clone of a submodule reads the user's and the
    /// system's configuration, not the repository's, and git 2.54 refuses a folder unless told.
    pub(crate) fn add(root: &Path, path: &Path, commit: &str) -> Result<Worktree> {
        let p = path.display().to_string();
        run_capture(root, "git", &["worktree", "add", "--detach", "--quiet", &p, commit])
            .with_context(|| format!("cannot add a worktree at {p} for {commit}"))?;
        let wt = Worktree {
            root: root.to_path_buf(),
            path: path.to_path_buf(),
        };
        if path.join(".gitmodules").is_file() {
            let mut args = submodule_args(root, path);
            args.extend(["submodule", "update", "--init", "--quiet"].map(String::from));
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            run_capture(path, "git", &args)
                .with_context(|| format!("cannot check out the submodules of the worktree at {p} ({commit})"))?;
        }
        Ok(wt)
    }

    /// Its directory.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Worktree {
    fn drop(&mut self) {
        let p = self.path.display().to_string();
        if run_capture(&self.root, "git", &["worktree", "remove", "--force", &p]).is_err() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
        let _ = run_capture(&self.root, "git", &["worktree", "prune"]);
    }
}

/// What [`build_at`] built.
pub(crate) struct Built {
    /// The binary, copied out of the build.
    pub(crate) exe: PathBuf,
    /// The commit.
    pub(crate) commit: String,
    /// The build's wall seconds.
    pub(crate) seconds: f64,
}

/// `cargo build --locked --profile <profile> -p <package> --bin <bin>` in `dir` with `target` as its target
/// directory; the binary's path in it.
pub(crate) fn cargo_build(dir: &Path, target: &Path, profile: &str, package: &str, bin: &str) -> Result<PathBuf> {
    let status = cargo()
        .args(["build", "--locked", "--profile", profile, "-p", package, "--bin", bin])
        .env("CARGO_TARGET_DIR", target)
        .current_dir(dir)
        .status()
        .context("cannot run cargo")?;
    if !status.success() {
        bail!(
            "cargo build of {package} ({bin}, profile {profile}) failed in {}",
            dir.display()
        );
    }
    let exe = target
        .join(profile_dir(profile))
        .join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
    if !exe.is_file() {
        bail!("the build left no {}", exe.display());
    }
    Ok(exe)
}

/// The directory of the target where cargo leaves a profile's artefacts: `debug` for the built-in `dev` and `test`,
/// `release` for the built-in `release` and `bench`, a custom profile's own name (`gate`, `wasm-machine`) otherwise.
fn profile_dir(profile: &str) -> &str {
    match profile {
        "dev" | "test" => "debug",
        "release" | "bench" => "release",
        custom => custom,
    }
}

/// `bin` of `package` built at `rev` in a temporary worktree under `scratch`, copied to
/// `scratch/<name>/<bin>`.
pub(crate) fn build_at(
    root: &Path,
    rev: &str,
    name: &str,
    scratch: &Path,
    (package, bin, profile): (&str, &str, &str),
) -> Result<Built> {
    let commit = commit(root, rev)?;
    let t0 = Instant::now();
    let wt = Worktree::add(root, &scratch.join(format!("wt-{name}-{}", short(&commit))), &commit)?;
    let target = target_dir(root)?.join("ab").join(name);
    println!(
        "xtask: {name}: {package} ({bin}) at {} in {} (target {})",
        short(&commit),
        wt.path().display(),
        target.display()
    );
    let built = cargo_build(wt.path(), &target, profile, package, bin)?;
    // the worktree goes now, and with it the repository the binary would find its built-in sounds in
    let exe = settle(wt.path(), &built, &scratch.join(name))?;
    drop(wt);
    Ok(Built {
        exe,
        commit,
        seconds: t0.elapsed().as_secs_f64(),
    })
}

/// `bin` of `package` built from the working tree at `root` (its own target directory), copied to
/// `scratch/<name>/<bin>` — a later build cannot change it under the comparison.
pub(crate) fn build_here(
    root: &Path,
    name: &str,
    scratch: &Path,
    (package, bin, profile): (&str, &str, &str),
) -> Result<Built> {
    let t0 = Instant::now();
    let head = commit(root, "HEAD")?;
    let target = target_dir(root)?;
    println!(
        "xtask: {name}: {package} ({bin}) from the working tree at {}{} (target {})",
        short(&head),
        if dirty(root) { " with its changes" } else { "" },
        target.display()
    );
    let built = cargo_build(root, &target, profile, package, bin)?;
    let exe = settle(root, &built, &scratch.join(name))?;
    Ok(Built {
        exe,
        commit: head,
        seconds: t0.elapsed().as_secs_f64(),
    })
}

/// A binary built from `tree` copied to `out` — a later build cannot change it under the comparison — with its
/// built-in sounds beside it ([`sounds_beside`]): the copy's path.
fn settle(tree: &Path, built: &Path, out: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(out).with_context(|| format!("cannot create {}", out.display()))?;
    let exe = out.join(built.file_name().context("a binary with no name")?);
    std::fs::copy(built, &exe).with_context(|| format!("cannot copy {}", built.display()))?;
    sounds_beside(tree, out)?;
    Ok(exe)
}

/// The built-in sounds beside a binary built from `tree` and copied to `out` (the A/B's sides): the tree's
/// [`SOUNDS_IN_TREE`] — the assets' `sounds/` today, `data/sounds/` or `assets/sounds/` in a tree from before —
/// copied whole to `out/sounds/` —
/// the folder a program finds beside itself (`ngfxe_host::sounds`) before the repository it was built in, which for a
/// base is a worktree gone once it is built.
/// So each side hears its own tree's sounds wherever its binary runs. A folder is known by its manifest, today's
/// (`ngfxe_host::sounds::MANIFEST`, `sounds.yaml`) or a base's from before the YAML ([`MANIFEST_BEFORE`]). A tree with
/// none (from before the sounds) copies nothing; `false` then.
///
/// # Errors
/// A folder that cannot be copied.
pub(crate) fn sounds_beside(tree: &Path, out: &Path) -> Result<bool> {
    let to = out.join(ngfxe_host::sounds::BESIDE);
    let _ = std::fs::remove_dir_all(&to);
    let Some(from) = SOUNDS_IN_TREE.iter().map(|d| tree.join(d)).find(|d| {
        [ngfxe_host::sounds::MANIFEST, MANIFEST_BEFORE]
            .iter()
            .any(|m| d.join(m).is_file())
    }) else {
        return Ok(false);
    };
    crate::util::tree::copy_tree(&from, &to)?;
    Ok(true)
}

/// Where a tree holds its built-in sounds, today's first: the assets' `sounds/` (the submodule at
/// `modules/ngfxe-assets`), then where a base from before held them — `data/sounds/` (until the sounds joined the
/// assets), `assets/sounds/` (before `data/`).
pub(crate) const SOUNDS_IN_TREE: [&str; 3] = ["modules/ngfxe-assets/sounds", "data/sounds", "assets/sounds"];

/// The sounds' manifest in a tree from before it was YAML: a base's binary looks for it beside itself.
pub(crate) const MANIFEST_BEFORE: &str = "sounds.json";

#[cfg(test)]
mod tests {
    use ngfxe_testkit::scratch::TempDir;

    use super::{MANIFEST_BEFORE, SOUNDS_IN_TREE, profile_dir, settle, sounds_beside, submodule_args};
    use crate::util::process::run_capture;

    /// A binary built from a worktree that is then removed (the A/B's base) finds its built-in sounds beside itself:
    /// the tree's set copied there whole, a sound of it answered from the copy — with the worktree gone. A tree from
    /// before the sounds copies nothing, and a folder left beside the binary by another tree is taken away.
    #[test]
    fn a_binary_built_from_a_removed_worktree_finds_its_sounds_beside_it() {
        let scratch = TempDir::new("xtask-sounds").unwrap();
        let (wt, out) = (scratch.path().join("wt-base"), scratch.path().join("base"));
        // the worktree: this repository's sounds, as a base's tree from before `data/` holds them (`assets/sounds/`;
        // a tree after it in `data/sounds/`, today's in the assets' `sounds/`), and its build's binary
        let repo = crate::util::tree::repo_root();
        crate::util::tree::copy_tree(&repo.join(SOUNDS_IN_TREE[0]), &wt.join("assets").join("sounds")).expect("a tree");
        let built = wt.join("target").join("gate").join("ngfxe");
        std::fs::create_dir_all(built.parent().unwrap()).unwrap();
        std::fs::write(&built, b"a program").unwrap();
        // the A/B's base: its binary settled out of the worktree, which then goes
        let exe = settle(&wt, &built, &out).expect("settled");
        assert_eq!(std::fs::read(&exe).unwrap(), b"a program");
        std::fs::remove_dir_all(&wt).expect("the worktree removed");
        let beside = out.join(ngfxe_host::sounds::BESIDE);
        let mut found = ngfxe_host::sounds::Sounds::find(Some(&beside)).expect("the sounds beside the binary");
        // a far end's frames, answered as stored: the file read from the copy and held to its SHA-256
        let frames = ngfxe_sounds::ITEMS
            .iter()
            .find_map(|i| i.frames.first())
            .expect("a sound with its frames");
        assert!(found.answer(&frames.sha256).is_ok(), "a sound answered from the copy");
        // a tree from before the sounds: nothing beside, and what another tree left there taken away
        let old = scratch.path().join("wt-old");
        std::fs::create_dir_all(&old).expect("an old tree");
        assert!(!sounds_beside(&old, &out).expect("nothing to place"));
        assert!(!beside.exists(), "another tree's sounds are not this one's");
    }

    /// A base's tree from before the YAML, its sounds' manifest `sounds.json`, has its folder placed beside its binary
    /// whole: the base's program looks for that manifest.
    #[test]
    fn a_base_from_before_the_yaml_has_its_sounds_placed() {
        let scratch = TempDir::new("xtask-sounds-json").unwrap();
        let (tree, out) = (scratch.path().join("tree"), scratch.path().join("out"));
        let folder = tree.join(SOUNDS_IN_TREE[0]);
        std::fs::create_dir_all(folder.join("radio")).unwrap();
        std::fs::write(folder.join(MANIFEST_BEFORE), b"{}").unwrap();
        std::fs::write(folder.join("radio").join("a.opus"), b"OggS").unwrap();
        assert!(sounds_beside(&tree, &out).expect("placed"));
        let beside = out.join(ngfxe_host::sounds::BESIDE);
        assert!(beside.join(MANIFEST_BEFORE).is_file());
        assert_eq!(std::fs::read(beside.join("radio").join("a.opus")).unwrap(), b"OggS");
    }

    /// The A/B's base worktree takes each submodule from this checkout's own store of it, git's file transport
    /// allowed on the command line alone; a submodule with no store here comes from its URL; with no store and no say
    /// of the repository's own, nothing is added. (Under git 2.54 the base worktree's submodules were refused as a
    /// plain folder's: an A/B run needed git's environment set for them.)
    #[test]
    fn the_base_worktree_takes_its_submodules_from_this_checkout_s_stores() {
        let scratch = TempDir::new("xtask-submodules").unwrap();
        let (repo, wt) = (scratch.path().join("repo"), scratch.path().join("wt"));
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        run_capture(&repo, "git", &["init", "--quiet"]).expect("a repository");
        std::fs::write(
            wt.join(".gitmodules"),
            "[submodule \"cat\"]\n\tpath = modules/cat\n\turl = https://example.invalid/cat.git\n\
             [submodule \"assets\"]\n\tpath = modules/assets\n\turl = https://example.invalid/assets.git\n",
        )
        .unwrap();
        assert!(submodule_args(&repo, &wt).is_empty(), "no store, no say: nothing");
        // a store of `assets` (a git directory: its HEAD); `cat` has none
        let store = repo.join(".git").join("modules").join("assets");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let url = format!(
            "submodule.assets.url={}",
            store.display().to_string().replace('\\', "/")
        );
        assert_eq!(
            submodule_args(&repo, &wt),
            ["-c", url.as_str(), "-c", "protocol.file.allow=always"]
        );
    }

    #[test]
    fn a_profile_s_artefacts_are_where_cargo_leaves_them() {
        // the built-in profiles share two directories; `bench --base` builds in `bench`, which is `release`'s
        assert_eq!(profile_dir("dev"), "debug");
        assert_eq!(profile_dir("test"), "debug");
        assert_eq!(profile_dir("release"), "release");
        assert_eq!(profile_dir("bench"), "release");
        // a custom profile has its own: the A/B's `gate`
        assert_eq!(profile_dir("gate"), "gate");
        assert_eq!(profile_dir("wasm-machine"), "wasm-machine");
    }
}
