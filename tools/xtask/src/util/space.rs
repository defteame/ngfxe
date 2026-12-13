// SPDX-License-Identifier: MPL-2.0

//! Where the gate's programs write: the gate's own temporary folder ([`gate_tmp`]), handed to every program it starts
//! as `TMP`, `TEMP`, `TMPDIR` and `NGFXE_TEST_TMP` ([`TEMP_VARS`]) — browser profiles, downloads, a failed test's kept
//! scratch folders — so they land beside the build, not on the system drive; and the warning when a folder a run
//! fills (the cache, that temporary folder) is on the system drive while it has little free ([`system_drive_low`]).

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};

/// The variables the gate's temporary folder is handed as: the system's three (Windows reads the first two, a POSIX
/// host the third) and the end-to-end scripts' own.
pub(crate) const TEMP_VARS: [&str; 4] = ["TMP", "TEMP", "TMPDIR", "NGFXE_TEST_TMP"];

/// Below this many bytes free, a system drive is short: a run's A/B keeps its bases there (up to `NGFXE_AB_CACHE_GB`,
/// 12 GB unset) and writes about 2 GB of passes, a browser suite its profiles and downloads, and the system needs room
/// of its own (its page file grows there).
pub(crate) const LOW: u64 = 64 << 30;

/// The gate's temporary folder: `NGFXE_GATE_TMP` (through `env`), else beside the target directory `target`
/// (`<target>-tmp`, the separators the host's). `Err` with that folder where it is in a git tree — beside the
/// checkout's own `target`, or the variable naming a folder in a tree —, where no scratch folder may be made
/// (`ngfxe_host::files::inside_git_tree`): the programs then keep the system's temporary folder.
pub(crate) fn gate_tmp(env: &dyn Fn(&str) -> Option<OsString>, target: &Path) -> Result<PathBuf, PathBuf> {
    let dir = match env(crate::util::env::GATE_TMP).filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => {
            let target = std::path::absolute(target).unwrap_or_else(|_| target.to_path_buf());
            let mut name = target.file_name().map(OsString::from).unwrap_or_default();
            name.push("-tmp");
            target.with_file_name(name)
        }
    };
    if ngfxe_host::files::inside_git_tree(&dir) {
        Err(dir)
    } else {
        Ok(dir)
    }
}

/// The drive letter of `path` (upper case), where it names one.
fn drive(path: &Path) -> Option<char> {
    match path.components().next()? {
        Component::Prefix(p) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => Some(char::from(d).to_ascii_uppercase()),
            _ => None,
        },
        _ => None,
    }
}

/// `n` bytes in gigabytes, one decimal.
fn gigabytes(n: u64) -> String {
    format!("{:.1} GB", n as f64 / 1e9)
}

/// The warning for `what` (a folder a run fills, named with the variable that moves it, `set`) at `dir`: where it is
/// on the system drive (`SystemDrive` through `env`, Windows's) while that has fewer than [`LOW`] bytes free (`free`,
/// read at the folder or the nearest of its parents that exists); `None` otherwise, or where either is not known.
pub(crate) fn system_drive_low(
    env: &dyn Fn(&str) -> Option<OsString>,
    free: &dyn Fn(&Path) -> Option<u64>,
    what: &str,
    dir: &Path,
    set: &str,
) -> Option<String> {
    let system = env("SystemDrive")?;
    let system = drive(Path::new(&format!("{}\\", system.to_string_lossy())))?;
    if drive(dir)? != system {
        return None;
    }
    let left = dir.ancestors().find_map(free)?;
    (left < LOW).then(|| {
        format!(
            "{what} ({}) is on the system drive {system}:, which has {} free: set {set} to a folder on another drive",
            dir.display(),
            gigabytes(left)
        )
    })
}

/// [`system_drive_low`] for the cache (`NGFXE_CACHE`, else the user's cache folder) on this host: the warning before a
/// run that fills it (the gate, the A/B).
pub(crate) fn cache_low() -> Option<String> {
    let cache = crate::util::roots::cache_root().ok()?;
    system_drive_low(
        &ngfxe_host::roots::process_env,
        &crate::util::disk::free_bytes,
        "the cache",
        &cache,
        "NGFXE_CACHE",
    )
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use ngfxe_testkit::scratch::TempDir;

    use super::gate_tmp;

    /// The gate's temporary folder: the variable's, else beside the target directory (the lanes' `<target>-tmp`); in a
    /// git tree (beside the checkout's own `target`, or the variable naming a folder in one) refused, with the folder.
    #[test]
    fn the_gates_temporary_folder_sits_beside_the_build_outside_every_git_tree() {
        let scratch = TempDir::new("space-tmp").unwrap();
        let unset = |_: &str| None;
        let lane = scratch.path().join("t").join("lane");
        assert_eq!(gate_tmp(&unset, &lane), Ok(scratch.path().join("t").join("lane-tmp")));
        let checkout = scratch.path().join("checkout");
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        assert_eq!(
            gate_tmp(&unset, &checkout.join("target")),
            Err(checkout.join("target-tmp")),
            "beside the checkout's own target"
        );
        let named = |v: &str| (v == "NGFXE_GATE_TMP").then(|| OsString::from(scratch.path().join("mine")));
        assert_eq!(
            gate_tmp(&named, &checkout.join("target")),
            Ok(scratch.path().join("mine"))
        );
        let in_tree = |v: &str| (v == "NGFXE_GATE_TMP").then(|| OsString::from(checkout.join("tmp")));
        assert_eq!(gate_tmp(&in_tree, &lane), Err(checkout.join("tmp")));
        let empty = |v: &str| (v == "NGFXE_GATE_TMP").then(OsString::new);
        assert_eq!(gate_tmp(&empty, &lane), Ok(scratch.path().join("t").join("lane-tmp")));
    }

    /// A folder on the system drive with little free is warned of, by what it is and the variable that moves it; one
    /// with room, one on another drive, a host without `SystemDrive` and a drive that does not say are not. (A drive
    /// letter is Windows's alone.)
    #[cfg(windows)]
    #[test]
    fn a_folder_on_a_full_system_drive_is_warned_of() {
        use std::path::Path;

        use super::{LOW, system_drive_low};

        let env = |v: &str| (v == "SystemDrive").then(|| OsString::from("C:"));
        let low = |_: &Path| Some(12_300_000_000);
        let room = |_: &Path| Some(LOW + 1);
        let cache = Path::new("c:\\Users\\a\\AppData\\Local\\ngfxe");
        assert_eq!(
            system_drive_low(&env, &low, "the cache", cache, "NGFXE_CACHE").as_deref(),
            Some(
                "the cache (c:\\Users\\a\\AppData\\Local\\ngfxe) is on the system drive C:, which has 12.3 GB free: \
                 set NGFXE_CACHE to a folder on another drive"
            )
        );
        assert_eq!(system_drive_low(&env, &room, "the cache", cache, "NGFXE_CACHE"), None);
        let elsewhere = Path::new("D:\\t\\lane-cache");
        assert_eq!(
            system_drive_low(&env, &low, "the cache", elsewhere, "NGFXE_CACHE"),
            None
        );
        assert_eq!(
            system_drive_low(&|_: &str| None, &low, "the cache", cache, "NGFXE_CACHE"),
            None
        );
        assert_eq!(
            system_drive_low(&env, &|_: &Path| None, "the cache", cache, "NGFXE_CACHE"),
            None
        );
        // the free space is read at the nearest folder that exists
        let asked = std::cell::RefCell::new(Vec::new());
        let at_parent = |p: &Path| {
            asked.borrow_mut().push(p.to_path_buf());
            (p == Path::new("C:\\Users")).then_some(1)
        };
        let deep = Path::new("C:\\Users\\a\\b");
        assert!(system_drive_low(&env, &at_parent, "the cache", deep, "NGFXE_CACHE").is_some());
        assert_eq!(asked.borrow().len(), 3, "{:?}", asked.borrow());
    }
}
