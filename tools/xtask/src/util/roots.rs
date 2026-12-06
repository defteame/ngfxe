// SPDX-License-Identifier: MPL-2.0

//! The environment table's roots: a data root by the host's rule, the folder the repository lives in, the cache,
//! the job quota and the corpus.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::Result;
use ngfxe_host::roots::{self, Root};

use super::process::run_capture;

/// One data root of the environment table, by the host's rule (`ngfxe_host::roots`): a root that is set but missing is
/// an error.
pub(crate) fn env_root(root: Root) -> Result<Option<PathBuf>> {
    Ok(roots::resolve_var(root, &roots::process_env)?)
}

/// The folder the repository lives in: the main checkout's parent, also from a linked worktree.
pub(crate) fn repository_parent(root: &Path) -> PathBuf {
    let common = run_capture(
        root,
        "git",
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok()
    .map(|s| {
        PathBuf::from(if cfg!(windows) {
            s.trim().replace('/', "\\")
        } else {
            s.trim().to_owned()
        })
    });
    let main = common
        .as_deref()
        .and_then(Path::parent)
        .map_or_else(|| root.to_path_buf(), Path::to_path_buf);
    main.parent().map_or(main.clone(), Path::to_path_buf)
}

/// `NGFXE_CACHE`, which must name a directory, or the user's cache directory (`%LOCALAPPDATA%\ngfxe`, XDG and macOS
/// equivalents): [`cache_in`] over the process's environment.
pub(crate) fn cache_root() -> Result<PathBuf> {
    Ok(cache_in(&roots::process_env)?)
}

/// The cache by the host's rule (`ngfxe_host::roots::existing_cache`'s), the variables read through `env` (a test's
/// own, or the process's): `NGFXE_CACHE`, which must name a directory, else the user's cache directory, whether it
/// exists or not -- xtask's one reading of it ([`cache_root`], and the preflight's, `crate::util::preflight::cache`).
///
/// # Errors
/// `NGFXE_CACHE` set to no directory, or unset with nothing to find the user's cache directory by.
pub(crate) fn cache_in(env: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, roots::CacheError> {
    match roots::resolve_var(Root::Cache, env) {
        Ok(Some(p)) => Ok(p),
        Ok(None) => roots::user_cache().map_err(roots::CacheError::Unset),
        Err(e) => Err(roots::CacheError::Root(e)),
    }
}

/// The emulator job quota as `NGFXE_JOBS` sets it (`ngfxe_host::roots::jobs`), `None` when it is unset.
///
/// # Errors
/// A value that is not a positive number.
pub(crate) fn jobs_set() -> Result<Option<usize>> {
    roots::jobs().map_err(anyhow::Error::msg)
}

/// The emulator job quota: `NGFXE_JOBS`, else the host's parallelism (xtask's own default; each program has its own).
pub(crate) fn jobs() -> Result<usize> {
    Ok(jobs_set()?.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from)))
}

/// The corpus root: `NGFXE_CORPUS` (a root set but missing is an error), else the repository's sibling
/// `ngfxe-corpus`; `None` when there is none.
pub(crate) fn corpus_root(root: &Path) -> Result<Option<PathBuf>> {
    if let Some(p) = env_root(Root::Corpus)? {
        return Ok(Some(p));
    }
    Ok(roots::default_in(Root::Corpus, &repository_parent(root)))
}
