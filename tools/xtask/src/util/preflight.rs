// SPDX-License-Identifier: MPL-2.0

//! `preflight`: what a command that waits in the heavy-gate slot's line ([`crate::util::slot`]) needs, checked
//! **before** it joins the line, so a run that waited hours does not stop at its first step for want of an input.
//! Every missing input is named in one refusal: the data roots the environment names (a variable set to a folder that
//! does not exist), the cache and the dies of the builds the run takes (with the command that makes a die), the
//! revisions it builds, the files it reads.
//!
//! The checks only read: no build, no worktree, nothing written. `parity ab` runs them before its slot
//! ([`crate::parity::ab::preflight`]), `slot -- …` before it waits when what it wraps is a `parity ab`, and `validate`'s
//! slot-taking tiers check the data roots.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ngfxe_host::roots::{self, Root};

/// The environment as the checks read it: the process's ([`roots::process_env`]) or a test's.
pub(crate) type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// What is missing, each in words, in the order found; empty: nothing is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Missing(pub(crate) Vec<String>);

impl Missing {
    fn add(&mut self, why: String) {
        self.0.push(why);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The refusal: not started and not queued, every missing input on a line of its own (the caller's error
    /// names the command once).
    pub(crate) fn refusal(&self) -> String {
        format!(
            "not started (the slot's line not joined): {} input(s) missing\n  {}",
            self.0.len(),
            self.0.join("\n  ")
        )
    }
}

/// Every data root the environment names resolves ([`roots::resolve_var`]): a variable set to a folder that does not
/// exist is missing.
pub(crate) fn roots(env: Env, m: &mut Missing) {
    for r in Root::ALL {
        if let Err(e) = roots::resolve_var(r, env) {
            m.add(e.to_string());
        }
    }
}

/// The cache the dies are under, as xtask reads it ([`crate::util::roots::cache_in`]): `NGFXE_CACHE`, else the user's
/// cache directory; `None` when there is none to look in — said in `m`, unless [`roots()`] says it already (a variable
/// set but missing).
pub(crate) fn cache(env: Env, m: &mut Missing) -> Option<PathBuf> {
    match crate::util::roots::cache_in(env) {
        Ok(p) if p.is_dir() => Some(p),
        Ok(p) => {
            m.add(format!(
                "the cache: NGFXE_CACHE is not set and the user's cache directory {} does not exist",
                p.display()
            ));
            None
        }
        Err(roots::CacheError::Unset(var)) => {
            m.add(format!("the cache: NGFXE_CACHE is not set, nor {var}; set NGFXE_CACHE"));
            None
        }
        Err(roots::CacheError::Root(_)) => None,
    }
}

/// Every build of `builds` has a die: a file the build names itself, else the newest factory revision's under
/// `<cache>/dies/<build>/` (the trials' one rule, `ngfxe_testkit::corpus::newest_die`); a build without one is
/// missing, with the command that makes it. Without a cache (`None`, said already) the dies are not looked for.
pub(crate) fn dies(cache: Option<&Path>, builds: &[String], m: &mut Missing) {
    let Some(cache) = cache else {
        return;
    };
    let under = cache.join("dies");
    for b in builds {
        if Path::new(b).is_file() {
            continue;
        }
        if ngfxe_testkit::corpus::newest_die(&under, b).is_none() {
            m.add(format!(
                "no die for {b} under {} (build it with `ngfxe factory build {b}`)",
                under.join(b).display()
            ));
        }
    }
}

/// The builds `tests/scenarios/builds.toml` of `repo` names (its tables): the builds a run takes when it names none.
pub(crate) fn scenario_builds(repo: &Path, m: &mut Missing) -> Vec<String> {
    let file = repo.join("tests").join("scenarios").join("builds.toml");
    let table = std::fs::read_to_string(&file)
        .map_err(|e| e.to_string())
        .and_then(|t| t.parse::<toml::Table>().map_err(|e| e.to_string()));
    match table {
        Ok(t) => t.keys().cloned().collect(),
        Err(e) => {
            m.add(format!("the builds: {} cannot be read ({e})", file.display()));
            Vec::new()
        }
    }
}

/// `rev` (given as `flag`) names a commit of `root`'s repository (`git rev-parse --verify REV^{commit}`).
pub(crate) fn revision(root: &Path, flag: &str, rev: &str, m: &mut Missing) {
    let found = std::process::Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")])
        .current_dir(root)
        .output()
        .is_ok_and(|o| o.status.success());
    if !found {
        m.add(format!(
            "{flag} {rev}: no such commit in {} (git rev-parse --verify)",
            root.display()
        ));
    }
}

/// A file the command reads (given as `flag`) is a file it can open.
pub(crate) fn file(flag: &str, path: &Path, m: &mut Missing) {
    // a folder first: opening one fails on Windows with "access denied", which would hide what it is
    if path.is_dir() {
        m.add(format!("{flag} {}: a folder, not a file", path.display()));
    } else if let Err(e) = std::fs::File::open(path) {
        m.add(format!("{flag} {}: cannot be read ({e})", path.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A die of `build` at factory revision `r` under `cache`.
    fn die(cache: &Path, build: &str, r: u32) {
        let d = cache.join("dies").join(build).join(format!("r{r}"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("final.nor"), b"a die").unwrap();
    }

    /// The roots' refusals: a root set to a folder that does not exist, named with its variable; a set one that
    /// exists passes.
    #[test]
    fn a_root_set_but_missing_is_refused_by_name() {
        let scratch = TempDir::new("preflight-roots").unwrap();
        let d = scratch.path();
        let gone = d.join("gone");
        let env = |name: &str| match name {
            "NGFXE_CACHE" => Some(OsString::from(&gone)),
            "NGFXE_CORPUS" => Some(OsString::from(d)),
            _ => None,
        };
        let mut m = Missing::default();
        roots(&env, &mut m);
        assert_eq!(m.0.len(), 1, "{m:?}");
        assert_eq!(
            m.0[0],
            format!("`NGFXE_CACHE` is set to {} but that is not a directory", gone.display()),
            "the host's one wording"
        );
        // the cache is then not looked in again (said once)
        assert_eq!(cache(&env, &mut m), None);
        assert_eq!(m.0.len(), 1, "{m:?}");
    }

    /// Every build without a die is named at once, with the command that makes it; a build with one (any revision),
    /// or a build that names a file itself, passes.
    #[test]
    fn every_build_without_a_die_is_named_at_once() {
        let scratch = TempDir::new("preflight-dies").unwrap();
        let d = scratch.path();
        die(d, "aa10-0100", 3);
        let file = d.join("own.nor");
        std::fs::write(&file, b"a die of its own").unwrap();
        let builds: Vec<String> = ["aa10-0100", "bb20-0200", "cc30-0300"]
            .into_iter()
            .map(String::from)
            .chain([file.display().to_string()])
            .collect();
        let mut m = Missing::default();
        dies(Some(d), &builds, &mut m);
        assert_eq!(m.0.len(), 2, "{m:?}");
        assert!(m.0[0].starts_with("no die for bb20-0200 under "), "{m:?}");
        assert!(
            m.0[0].ends_with("(build it with `ngfxe factory build bb20-0200`)"),
            "{m:?}"
        );
        assert!(m.0[1].starts_with("no die for cc30-0300 under "), "{m:?}");
        // no cache: the dies are not looked for (the cache's own refusal says why)
        let mut none = Missing::default();
        dies(None, &builds, &mut none);
        assert!(none.is_empty());
    }

    /// A revision that names no commit, and a file that is not there or is a folder, are refused; a commit and a
    /// file pass.
    #[test]
    fn revisions_and_files_are_checked() {
        let scratch = TempDir::new("preflight-files").unwrap();
        let d = scratch.path();
        let root = crate::util::tree::repo_root();
        let mut m = Missing::default();
        revision(&root, "--base", "HEAD", &mut m);
        revision(&root, "--base", "no-such-revision-ngfxe", &mut m);
        let moves = d.join("moves.txt");
        std::fs::write(&moves, "# none\n").unwrap();
        file("--moves", &moves, &mut m);
        file("--moves", &d.join("absent.txt"), &mut m);
        file("--moves", d, &mut m);
        assert_eq!(m.0.len(), 3, "{m:?}");
        assert!(
            m.0[0].starts_with("--base no-such-revision-ngfxe: no such commit"),
            "{m:?}"
        );
        assert!(
            m.0[1].starts_with("--moves ") && m.0[1].contains("cannot be read"),
            "{m:?}"
        );
        assert!(m.0[2].ends_with(": a folder, not a file"), "{m:?}");
    }

    /// The builds a run takes when it names none: the scenario builds' tables, every one.
    #[test]
    fn the_default_builds_are_the_scenario_builds() {
        let mut m = Missing::default();
        let b = scenario_builds(&crate::util::tree::repo_root(), &mut m);
        assert!(m.is_empty(), "{m:?}");
        assert!(b.len() >= 5, "{b:?}");
        let mut none = Missing::default();
        assert!(scenario_builds(Path::new("no-such-repository"), &mut none).is_empty());
        assert_eq!(none.0.len(), 1, "{none:?}");
    }

    /// The refusal names every missing input, one a line.
    #[test]
    fn the_refusal_names_every_missing_input() {
        let m = Missing(vec![String::from("one"), String::from("two")]);
        assert_eq!(
            m.refusal(),
            "not started (the slot's line not joined): 2 input(s) missing\n  one\n  two"
        );
    }
}
