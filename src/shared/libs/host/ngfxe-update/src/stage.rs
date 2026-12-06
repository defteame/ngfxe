// SPDX-License-Identifier: MPL-2.0

//! The release's zip unpacked into the staging folder beside the program, never over it: its files as the program's
//! folder will hold them, and a record of them written last ([`Staged`], `staged.json`), so a staging cut short is no
//! staging.
//!
//! - One top folder that every member lies in (`ngfxe/…`) is the program's folder itself: left out of the paths.
//! - Refused: a member whose path climbs out (`..`), is absolute or names a drive, holds a backslash, a colon (an
//!   alternate data stream) or a control character; a link; an encrypted member; more than [`MAX_FILES`] files or
//!   [`MAX_BYTES`] bytes in all; a zip without the program's own executable at its top.
//! - Never staged: anything under the person's folders (`data/`, every file the portable copy keeps, and `.update/`,
//!   the staging's own); the program's folder holds them and an update never touches them.

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use ngfxe_host::files::under;
use ngfxe_host::portable;
use serde::{Deserialize, Serialize};

/// The record of a staging, written last.
pub const RECORD: &str = "staged.json";
/// The staged files' folder, under the staging.
pub const FILES: &str = "files";
/// The most files a release's zip may hold.
pub const MAX_FILES: usize = 10_000;
/// The most bytes its files may hold in all, unpacked.
pub const MAX_BYTES: u64 = 2 << 30;
/// The folder beside the program that holds its updates' stagings (`Install::staging`).
pub const STAGING: &str = ".update";
/// The folders of the program's that a release never carries: the person's (`data/`, the portable copy's) and the
/// staging's (`.update/`).
pub const NEVER: [&str; 2] = [portable::DATA, STAGING];

/// A staging: the version it brings and its files, `/`-separated below the program's folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    /// The release's version.
    pub version: String,
    /// The zip's SHA-256, as checked.
    pub sha256: String,
    /// Its files, below the program's folder.
    pub files: Vec<String>,
}

impl Staged {
    /// The staging at `dir`, if one was completed there.
    #[must_use]
    pub fn read(dir: &Path) -> Option<Staged> {
        let text = std::fs::read(dir.join(RECORD)).ok()?;
        serde_json::from_slice(&text).ok()
    }
}

/// Whether `rel` (a member's path, `/`-separated) is one a staging may hold.
#[must_use]
pub fn path_ok(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains(['\\', ':'])
        && !rel.chars().any(char::is_control)
        && rel.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// The top folder every member of `names` lies in, if there is one.
fn top_folder(names: &[String]) -> Option<String> {
    let first = names.first()?.split_once('/')?.0.to_owned();
    names
        .iter()
        .all(|n| {
            n.split_once('/')
                .is_some_and(|(top, rest)| top == first && !rest.is_empty())
        })
        .then_some(first)
}

/// The release's zip at `zip` unpacked into `dir` (`dir/files/…`, then `dir/staged.json`): `version` and its checked
/// `sha256` recorded; `exe`, the program's executable's name, must be at the zip's top. What was there before is
/// removed first.
///
/// # Errors
/// Why the zip cannot be staged.
pub fn unpack(zip: &Path, dir: &Path, exe: &str, version: &str, sha256: &str) -> Result<Staged, String> {
    let files = dir.join(FILES);
    let _ = std::fs::remove_file(dir.join(RECORD));
    if files.exists() {
        std::fs::remove_dir_all(&files).map_err(|e| format!("{}: {e}", files.display()))?;
    }
    let f = File::open(zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    let mut archive = zip::ZipArchive::new(f).map_err(|e| format!("cannot read the release's zip: {e}"))?;
    if archive.len() > MAX_FILES {
        return Err(format!(
            "the release's zip holds {} files, more than {MAX_FILES}",
            archive.len()
        ));
    }
    // the members' names first: the top folder, the checks
    let mut names = Vec::new();
    for i in 0..archive.len() {
        let m = archive
            .by_index_raw(i)
            .map_err(|e| format!("the release's zip: member {i}: {e}"))?;
        let name = m
            .name()
            .map_err(|e| format!("the release's zip: member {i}: {e}"))?
            .into_owned();
        if m.is_symlink() {
            return Err(format!("the release's zip holds a link ({name})"));
        }
        if m.encrypted() {
            return Err(format!("the release's zip holds an encrypted member ({name})"));
        }
        names.push((name, m.is_dir()));
    }
    let file_names: Vec<String> = names.iter().filter(|(_, d)| !d).map(|(n, _)| n.clone()).collect();
    let top = top_folder(&file_names);
    let rel_of = |name: &str| -> String {
        match &top {
            Some(t) => name
                .strip_prefix(t.as_str())
                .and_then(|r| r.strip_prefix('/'))
                .unwrap_or(name)
                .to_owned(),
            None => name.to_owned(),
        }
    };
    let mut staged = Vec::new();
    let mut total = 0u64;
    for (i, (name, dir_entry)) in names.iter().enumerate() {
        if *dir_entry {
            continue;
        }
        let rel = rel_of(name);
        if !path_ok(&rel) {
            return Err(format!("the release's zip holds an unsafe path: {name:?}"));
        }
        let first = rel.split('/').next().unwrap_or_default();
        if NEVER.iter().any(|n| n.eq_ignore_ascii_case(first)) {
            continue;
        }
        let mut m = archive
            .by_index(i)
            .map_err(|e| format!("the release's zip: {name}: {e}"))?;
        total = total.saturating_add(m.size());
        if total > MAX_BYTES {
            return Err(format!("the release's zip unpacks to more than {MAX_BYTES} bytes"));
        }
        let to = under(&files, &rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut out = File::create(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut left = m.size();
        loop {
            let n = m
                .read(&mut buf)
                .map_err(|e| format!("the release's zip: {name}: {e}"))?;
            if n == 0 {
                break;
            }
            left = left
                .checked_sub(n as u64)
                .ok_or_else(|| format!("the release's zip: {name} is longer than it says"))?;
            out.write_all(buf.get(..n).unwrap_or_default())
                .map_err(|e| format!("{}: {e}", to.display()))?;
        }
        out.sync_all().map_err(|e| format!("{}: {e}", to.display()))?;
        staged.push(rel);
    }
    if !staged.iter().any(|r| r.eq_ignore_ascii_case(exe)) {
        return Err(format!("the release's zip does not hold {exe} at its top"));
    }
    staged.sort();
    let record = Staged {
        version: version.to_owned(),
        sha256: sha256.to_owned(),
        files: staged,
    };
    let json = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
    let at = dir.join(RECORD);
    std::fs::write(&at, json).map_err(|e| format!("{}: {e}", at.display()))?;
    Ok(record)
}

/// The staged file `rel`'s path under the staging `dir`.
#[must_use]
pub fn staged_path(dir: &Path, rel: &str) -> PathBuf {
    under(&dir.join(FILES), rel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_zip;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn paths_that_climb_out_or_name_a_drive_are_refused() {
        for ok in ["ngfxe-desktop.exe", "sounds/radio/a.opus", "README.txt", "a b/c.txt"] {
            assert!(path_ok(ok), "{ok}");
        }
        for bad in [
            "",
            "/etc/x",
            "../x",
            "a/../../x",
            "a/./b",
            "C:/x",
            "a\\b",
            "a//b",
            "x:stream",
            "a\u{0}b",
            "a/",
        ] {
            assert!(!path_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_zip_unpacks_below_its_top_folder_and_leaves_the_persons_folders_out() {
        let scratch = TempDir::new("update-stage-top").unwrap();
        let d = scratch.path();
        let zip = d.join("r.zip");
        test_zip::write(
            &zip,
            &[
                ("ngfxe/ngfxe-desktop.exe", b"new exe".as_slice()),
                ("ngfxe/README.txt", b"read me"),
                ("ngfxe/sounds/a.opus", b"sound"),
                ("ngfxe/portable.txt", b"data = beside\n"),
                ("ngfxe/data/phones/should-not.txt", b"never"),
                ("ngfxe/.update/x", b"never"),
            ],
        );
        let s = unpack(&zip, &d.join("stage"), "ngfxe-desktop.exe", "0.1.3", "ab").unwrap();
        assert_eq!(
            s.files,
            ["README.txt", "ngfxe-desktop.exe", "portable.txt", "sounds/a.opus"]
        );
        assert_eq!(
            std::fs::read(staged_path(&d.join("stage"), "sounds/a.opus")).unwrap(),
            b"sound"
        );
        assert!(!d.join("stage").join(FILES).join("data").exists());
        assert_eq!(Staged::read(&d.join("stage")), Some(s));
    }

    #[test]
    fn a_zip_without_a_top_folder_unpacks_as_it_is() {
        let scratch = TempDir::new("update-stage-flat").unwrap();
        let d = scratch.path();
        let zip = d.join("r.zip");
        test_zip::write(
            &zip,
            &[("ngfxe-fw-studio.exe", b"studio".as_slice()), ("LICENSE.txt", b"mpl")],
        );
        let s = unpack(&zip, &d.join("stage"), "ngfxe-fw-studio.exe", "0.1.3", "ab").unwrap();
        assert_eq!(s.files, ["LICENSE.txt", "ngfxe-fw-studio.exe"]);
    }

    #[test]
    fn a_zip_that_climbs_out_or_lacks_the_program_is_refused_and_leaves_no_record() {
        let scratch = TempDir::new("update-stage-bad").unwrap();
        let d = scratch.path();
        let zip = d.join("climb.zip");
        test_zip::write(&zip, &[("ngfxe-desktop.exe", b"x".as_slice()), ("../evil.txt", b"x")]);
        let e = unpack(&zip, &d.join("stage"), "ngfxe-desktop.exe", "0.1.3", "ab").unwrap_err();
        assert!(e.contains("unsafe path"), "{e}");
        assert!(!d.join("evil.txt").exists());
        assert_eq!(Staged::read(&d.join("stage")), None);
        let other = d.join("other.zip");
        test_zip::write(&other, &[("ngfxe/ngfxe-fw-studio.exe", b"x".as_slice())]);
        let e = unpack(&other, &d.join("stage"), "ngfxe-desktop.exe", "0.1.3", "ab").unwrap_err();
        assert!(e.contains("does not hold ngfxe-desktop.exe"), "{e}");
        assert_eq!(Staged::read(&d.join("stage")), None);
        let junk = d.join("junk.zip");
        std::fs::write(&junk, b"not a zip").unwrap();
        assert!(unpack(&junk, &d.join("stage"), "ngfxe-desktop.exe", "0.1.3", "ab").is_err());
    }
}
