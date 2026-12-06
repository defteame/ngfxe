// SPDX-License-Identifier: MPL-2.0

//! The staged files swapped into the program's folder, and the folder tidied at the next start.
//!
//! Windows cannot overwrite a running program, but it can rename it (the file stays the running image under its new
//! name). So each file the staging replaces is first renamed beside itself (`ngfxe-desktop.exe` →
//! `ngfxe-desktop.exe.old`), then the staged file is moved into its place (a rename too: the staging is on the same
//! volume, beside the program). A step that fails undoes every step before it, in reverse: the old files back under
//! their names, the folder as it was, the old version still the one that runs ([`apply`]).
//!
//! - Never touched: every file the staging does not hold (the person's `data/`, anything put there by hand), and the
//!   files `keep` names where the folder already has them (the portable copy's `portable.txt`, which holds the
//!   person's choice of where its data is kept).
//! - The renamed files are listed (`old.json` in the staging) and deleted at the next start ([`sweep`]): the old
//!   program's file can go only once the old program has ended, so the new one, started by it, waits a moment for
//!   that. A file the list does not name is never deleted.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ngfxe_host::files;

use crate::stage::{self, Staged};

/// The list of renamed files, in the staging.
pub const OLD: &str = "old.json";
/// The suffix a replaced file is renamed with.
pub const SUFFIX: &str = ".old";
/// The environment a relaunched program is started with: its old self is ending (the sweep may wait for it).
pub const RELAUNCHED: &str = "NGFXE_UPDATE_RELAUNCHED";

/// A step done, to undo.
enum Step {
    /// A file renamed aside: from, to.
    Aside(PathBuf, PathBuf),
    /// A staged file moved in: from the staging, to the folder.
    In(PathBuf, PathBuf),
}

/// The steps undone, last first; what could not be undone is reported.
fn undo(steps: Vec<Step>) -> Vec<String> {
    let mut left = Vec::new();
    for s in steps.into_iter().rev() {
        let (from, to) = match s {
            Step::Aside(a, b) | Step::In(a, b) => (b, a),
        };
        if let Err(e) = std::fs::rename(&from, &to) {
            left.push(format!("{} back to {}: {e}", from.display(), to.display()));
        }
    }
    left
}

/// The staging at `staging` swapped into the program's folder `dir`; the files `keep` names left as they are where
/// `dir` has them. On success the renamed files are listed for [`sweep`] and the staging's own files go.
///
/// # Errors
/// Why it failed, the folder as it was before (or what could not be put back).
pub fn apply(dir: &Path, staging: &Path, keep: &[impl AsRef<str>]) -> Result<Staged, String> {
    let staged = Staged::read(staging).ok_or_else(|| "no update is staged".to_owned())?;
    let mut steps = Vec::new();
    let mut olds = Vec::new();
    let failed = |steps: Vec<Step>, why: String| -> String {
        let left = undo(steps);
        if left.is_empty() {
            why
        } else {
            format!("{why}; and could not put back: {}", left.join("; "))
        }
    };
    for rel in &staged.files {
        if !stage::path_ok(rel) {
            return Err(failed(
                steps,
                format!("the staged update holds an unsafe path: {rel:?}"),
            ));
        }
        let from = stage::staged_path(staging, rel);
        let to = files::under(dir, rel);
        if keep.iter().any(|k| k.as_ref().eq_ignore_ascii_case(rel)) && to.exists() {
            continue;
        }
        if let Some(parent) = to.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return Err(failed(steps, format!("{}: {e}", parent.display())));
        }
        if to.is_dir() {
            return Err(failed(steps, format!("{} is a folder, not a file", to.display())));
        }
        if to.exists() {
            let old = files::sibling(&to, SUFFIX);
            if old.exists()
                && let Err(e) = std::fs::remove_file(&old)
            {
                return Err(failed(steps, format!("{}: {e}", old.display())));
            }
            if let Err(e) = std::fs::rename(&to, &old) {
                return Err(failed(steps, format!("{} could not be renamed: {e}", to.display())));
            }
            steps.push(Step::Aside(to.clone(), old.clone()));
            olds.push(old);
        }
        if let Err(e) = std::fs::rename(&from, &to) {
            return Err(failed(steps, format!("{} could not be moved in: {e}", to.display())));
        }
        steps.push(Step::In(from, to));
    }
    // done: the renamed files listed for the next start, the staging's own files gone (never a file of the folder)
    let list: Vec<String> = olds.iter().map(|p| p.display().to_string()).collect();
    let json = serde_json::to_vec_pretty(&list).unwrap_or_default();
    let at = staging.join(OLD);
    if let Err(e) = std::fs::write(&at, json) {
        return Err(failed(steps, format!("{}: {e}", at.display())));
    }
    let _ = std::fs::remove_file(staging.join(stage::RECORD));
    let _ = std::fs::remove_dir_all(staging.join(stage::FILES));
    Ok(staged)
}

/// The renamed files a swap listed in the staging at `staging`, deleted; for at most `wait` while one cannot be yet
/// (the old program still ending). The staging's folder goes once nothing is left in it. The files still there.
#[must_use]
pub fn sweep(staging: &Path, wait: Duration) -> Vec<PathBuf> {
    let at = staging.join(OLD);
    let Ok(text) = std::fs::read(&at) else {
        return Vec::new();
    };
    let mut left: Vec<PathBuf> = serde_json::from_slice::<Vec<String>>(&text)
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        // only what a swap renamed: the suffix, never another file
        .filter(|p| p.as_os_str().to_string_lossy().ends_with(SUFFIX))
        .collect();
    let until = Instant::now() + wait;
    loop {
        left.retain(|p| p.exists() && std::fs::remove_file(p).is_err());
        if left.is_empty() || Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if left.is_empty() {
        let _ = std::fs::remove_file(&at);
        // the staging's folder, and `.update/` above it, once empty (a folder with anything in it stays)
        let _ = std::fs::remove_dir(staging);
        if let Some(parent) = staging.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    } else {
        let list: Vec<String> = left.iter().map(|p| p.display().to_string()).collect();
        let _ = std::fs::write(&at, serde_json::to_vec_pretty(&list).unwrap_or_default());
    }
    left
}

/// The program started again after a swap: its file, the command line it was started with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relaunch {
    /// The program's file (the new one, under the old name).
    pub exe: PathBuf,
    /// Its command line, after the program's name.
    pub args: Vec<OsString>,
}

impl Relaunch {
    /// The program at `exe` with this process's own command line.
    #[must_use]
    pub fn of_this(exe: PathBuf) -> Relaunch {
        Relaunch {
            exe,
            args: std::env::args_os().skip(1).collect(),
        }
    }

    /// Started, detached (its old self ends meanwhile: [`RELAUNCHED`] says so).
    ///
    /// # Errors
    /// The system's refusal.
    pub fn spawn(&self) -> std::io::Result<()> {
        std::process::Command::new(&self.exe)
            .args(&self.args)
            .env(RELAUNCHED, "1")
            .spawn()
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_zip;
    use ngfxe_testkit::scratch::TempDir;

    /// A program's folder at 0.1.2 (its program, a readme, a sound, the marker, the person's data) and a staging of
    /// 0.1.3 beside it.
    fn folder(name: &str) -> (TempDir, PathBuf, PathBuf) {
        let root = TempDir::new(&format!("update-swap-{name}")).unwrap();
        let dir = root.path().join("ngfxe");
        std::fs::create_dir_all(dir.join("sounds")).unwrap();
        std::fs::create_dir_all(dir.join("data").join("phones")).unwrap();
        std::fs::write(dir.join("ngfxe-desktop.exe"), b"old exe").unwrap();
        std::fs::write(dir.join("README.txt"), b"old readme").unwrap();
        std::fs::write(dir.join("sounds").join("a.opus"), b"old sound").unwrap();
        std::fs::write(dir.join("sounds").join("gone.opus"), b"a sound the new release lacks").unwrap();
        std::fs::write(dir.join("portable.txt"), b"data = user\n").unwrap();
        std::fs::write(dir.join("data").join("phones").join("phone.toml"), b"the person's").unwrap();
        let zip = root.path().join("new.zip");
        test_zip::write(
            &zip,
            &[
                ("ngfxe/ngfxe-desktop.exe", b"new exe".as_slice()),
                ("ngfxe/README.txt", b"new readme"),
                ("ngfxe/sounds/a.opus", b"new sound"),
                ("ngfxe/sounds/b.opus", b"another"),
                ("ngfxe/portable.txt", b"data = beside\n"),
            ],
        );
        let staging = dir.join(".update").join("ngfxe-desktop");
        stage::unpack(&zip, &staging, "ngfxe-desktop.exe", "0.1.3", "ab").unwrap();
        (root, dir, staging)
    }

    #[test]
    fn a_swap_moves_the_new_files_in_and_the_old_aside() {
        let (_root, dir, staging) = folder("ok");
        let s = apply(&dir, &staging, &["portable.txt"]).unwrap();
        assert_eq!(s.version, "0.1.3");
        let read = |rel: &str| std::fs::read(files::under(&dir, rel)).unwrap();
        assert_eq!(read("ngfxe-desktop.exe"), b"new exe");
        assert_eq!(read("ngfxe-desktop.exe.old"), b"old exe");
        assert_eq!(read("README.txt"), b"new readme");
        assert_eq!(read("sounds/a.opus"), b"new sound");
        assert_eq!(read("sounds/b.opus"), b"another");
        // never touched: the person's data, the marker's choice, a file the release lacks
        assert_eq!(read("data/phones/phone.toml"), b"the person's");
        assert_eq!(read("portable.txt"), b"data = user\n");
        assert!(!dir.join("portable.txt.old").exists());
        assert_eq!(read("sounds/gone.opus"), b"a sound the new release lacks");
        // the staging's files gone, the renamed ones listed
        assert!(Staged::read(&staging).is_none());
        assert!(!staging.join(stage::FILES).exists());
        // the next start deletes them, and the staging with them
        assert!(sweep(&staging, Duration::ZERO).is_empty());
        assert!(!dir.join("ngfxe-desktop.exe.old").exists());
        assert!(!dir.join("README.txt.old").exists());
        assert!(!dir.join(".update").exists());
        assert_eq!(read("ngfxe-desktop.exe"), b"new exe");
    }

    #[test]
    fn a_marker_the_folder_lacks_comes_from_the_release() {
        let (_root, dir, staging) = folder("marker");
        std::fs::remove_file(dir.join("portable.txt")).unwrap();
        apply(&dir, &staging, &["portable.txt"]).unwrap();
        assert_eq!(std::fs::read(dir.join("portable.txt")).unwrap(), b"data = beside\n");
    }

    #[test]
    fn a_swap_that_fails_part_way_puts_everything_back() {
        let (_root, dir, staging) = folder("fail");
        // a folder where the release has a file: the swap fails on it after moving others
        std::fs::create_dir_all(dir.join("sounds").join("b.opus")).unwrap();
        let e = apply(&dir, &staging, &["portable.txt"]).unwrap_err();
        assert!(e.contains("is a folder"), "{e}");
        let read = |rel: &str| std::fs::read(files::under(&dir, rel)).unwrap();
        assert_eq!(read("ngfxe-desktop.exe"), b"old exe");
        assert_eq!(read("README.txt"), b"old readme");
        assert_eq!(read("sounds/a.opus"), b"old sound");
        assert!(!dir.join("ngfxe-desktop.exe.old").exists());
        assert!(!dir.join("README.txt.old").exists());
        // the staging intact: a later try finds it whole
        let again = Staged::read(&staging).unwrap();
        for rel in &again.files {
            assert!(stage::staged_path(&staging, rel).is_file(), "{rel}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_running_program_is_renamed_aside_and_its_old_file_swept_once_it_ends() {
        // the old program running: a copy of the system's `cmd.exe` waiting, run from the folder
        let (_root, dir, staging) = folder("running");
        let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        std::fs::copy(system.join("System32").join("cmd.exe"), dir.join("ngfxe-desktop.exe")).unwrap();
        let mut running = std::process::Command::new(dir.join("ngfxe-desktop.exe"))
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // it cannot be overwritten or deleted while it runs
        assert!(std::fs::write(dir.join("ngfxe-desktop.exe"), b"x").is_err());
        apply(&dir, &staging, &["portable.txt"]).unwrap();
        assert_eq!(std::fs::read(dir.join("ngfxe-desktop.exe")).unwrap(), b"new exe");
        // while it runs its old file stays, listed
        let left = sweep(&staging, Duration::from_millis(200));
        assert_eq!(left, [dir.join("ngfxe-desktop.exe.old")]);
        running.kill().unwrap();
        running.wait().unwrap();
        assert!(sweep(&staging, Duration::from_secs(10)).is_empty());
        assert!(!dir.join("ngfxe-desktop.exe.old").exists());
    }

    #[test]
    fn the_sweep_deletes_only_what_a_swap_renamed() {
        let scratch = TempDir::new("update-swap-sweep").unwrap();
        let root = scratch.path();
        let staging = root.join(".update").join("p");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(root.join("mine.txt"), b"the person's").unwrap();
        std::fs::write(root.join("x.exe.old"), b"old").unwrap();
        let list = [root.join("mine.txt"), root.join("x.exe.old")].map(|p| p.display().to_string());
        std::fs::write(staging.join(OLD), serde_json::to_vec(&list).unwrap()).unwrap();
        assert!(sweep(&staging, Duration::ZERO).is_empty());
        assert!(
            root.join("mine.txt").exists(),
            "a file without the suffix is never deleted"
        );
        assert!(!root.join("x.exe.old").exists());
    }

    #[test]
    fn a_relaunch_keeps_the_command_line() {
        let r = Relaunch::of_this(PathBuf::from("ngfxe-desktop.exe"));
        assert_eq!(r.args, std::env::args_os().skip(1).collect::<Vec<_>>());
    }
}
