// SPDX-License-Identifier: MPL-2.0

//! The tools' export write, shared by the command line and the studio: one file written for a person, refused inside
//! a git work tree unless allowed and over an existing file unless replacing, written whole through a temporary sibling
//! and a rename (`ngfxe_host::files::write_atomic`: on disk is the old file or all of the new one).

use std::path::Path;

use ngfxe_host::files::{inside_git_tree, process_tmp, write_atomic};

/// Whether `path` (a directory, or the directory a file would be created in) lies inside a git work tree.
#[must_use]
pub fn in_git_tree(path: &Path) -> bool {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    };
    inside_git_tree(dir)
}

/// Gives the file at `path` the modification time `time` (`2004-12-07T18:03:00`), read in the person's own time zone: the
/// clock of the phone that gave it knew none. A text that is no time, or a time the system does not take, changes
/// nothing: a date is a convenience.
pub fn set_time(path: &Path, time: &str) {
    let field = |r: std::ops::Range<usize>| time.get(r)?.parse::<u8>().ok();
    let at = || {
        let year = time.get(..4)?.parse().ok()?;
        ngfxe_host::local::instant((
            year,
            field(5..7)?,
            field(8..10)?,
            field(11..13)?,
            field(14..16)?,
            field(17..19)?,
        ))
    };
    if let Some(at) = at()
        && let Ok(f) = std::fs::OpenOptions::new().write(true).open(path)
    {
        let _ = f.set_modified(at);
    }
}

/// Writes `bytes` as the whole of `path`: refused inside a git work tree unless `allow_git_tree`, refused over an
/// existing file unless `replace`; written under the temporary sibling `path.tmp-<pid>`, then renamed (a failed write
/// leaves nothing under the final name, and its temporary is removed).
///
/// # Errors
/// A line naming the refusal, or where the host failed and how.
pub fn write_file(path: &Path, bytes: &[u8], replace: bool, allow_git_tree: bool) -> Result<(), String> {
    if !allow_git_tree && in_git_tree(path) {
        return Err(format!(
            "refusing to write {}: it is inside a git work tree (--allow-git-tree)",
            path.display()
        ));
    }
    if path.exists() && !replace {
        return Err(format!("{} exists (--replace to replace it)", path.display()));
    }
    write_atomic(path, &process_tmp(path), bytes).map_err(|e| e.to_string())
}
