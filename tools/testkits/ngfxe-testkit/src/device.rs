// SPDX-License-Identifier: MPL-2.0

//! A host device two tests must not open at once — a camera every process of the machine shares (OBS Virtual Camera,
//! whose second opener fails, either one): [`hold`] takes the device's lock and keeps it while its [`Held`] lives.
//!
//! The lock is an exclusive lock of the operating system on a file of the user's ngfxe folder (`<user
//! cache>/locks/device-<name>.lock`, [`ngfxe_host::roots::user_cache`]): one for every checkout and every run of this
//! user's, whatever its `TEMP` or `NGFXE_CACHE` names. The system lets go of it when the guard drops or the process
//! ends, so a test that crashed holds nothing. A second holder asks again until its bound ([`WAIT`]), then is refused
//! with a message naming the lock and the wait — never a device that "did not start".

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a test waits for a device another holds before it says so: far over the longest hold (the live camera
/// test's, its start and first frame within their own bounds; the desktop app's camera scene well under a minute).
pub const WAIT: Duration = Duration::from_secs(180);

/// How often a waiting test asks again.
const POLL: Duration = Duration::from_millis(200);

/// A device's lock, held until it is dropped.
#[derive(Debug)]
pub struct Held {
    _file: File,
    path: PathBuf,
    waited: Duration,
}

impl Held {
    /// The lock's file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How long the holder waited for it.
    #[must_use]
    pub fn waited(&self) -> Duration {
        self.waited
    }
}

/// The folder the devices' locks are in: the user's ngfxe folder's `locks`, made where it is missing.
///
/// # Errors
/// No user's folder (its variable unset), or one that cannot be made.
pub fn lock_dir() -> Result<PathBuf, String> {
    let base = ngfxe_host::roots::user_cache().map_err(|var| format!("no user's ngfxe folder: {var} is not set"))?;
    let dir = base.join("locks");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Holds the device `name` (a file name's word: `obs-virtual-camera`), waiting up to `bound` while another holds it.
///
/// # Errors
/// The lock's folder or file not to be had, or the device still held by another after `bound`, each as a message.
pub fn hold(name: &str, bound: Duration) -> Result<Held, String> {
    hold_in(&lock_dir()?, name, bound)
}

/// [`hold`] with the lock in `dir` (a test's own folder).
///
/// # Errors
/// As [`hold`].
pub fn hold_in(dir: &Path, name: &str, bound: Duration) -> Result<Held, String> {
    let path = dir.join(format!("device-{name}.lock"));
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{name}: cannot open its lock {}: {e}", path.display()))?;
    let t0 = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => {
                return Ok(Held {
                    _file: file,
                    path,
                    waited: t0.elapsed(),
                });
            }
            Err(TryLockError::WouldBlock) => {
                let waited = t0.elapsed();
                if waited >= bound {
                    return Err(format!(
                        "{name}: in use by another test: its lock {} held through the {:.1} s waited; not opened",
                        path.display(),
                        bound.as_secs_f64()
                    ));
                }
                std::thread::sleep(POLL.min(bound - waited));
            }
            Err(TryLockError::Error(e)) => return Err(format!("{name}: cannot lock {}: {e}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::hold_in;
    use crate::scratch::TempDir;

    /// A held device refuses a second holder after its bound, with a message naming the lock and the wait; let go, the
    /// second holds it at once; another device's lock is its own.
    #[test]
    fn a_held_device_refuses_a_second_holder_in_words_until_it_is_let_go() {
        let tmp = TempDir::new("device-lock").unwrap();
        let path = tmp.path().join("device-test-camera.lock");
        let first = hold_in(tmp.path(), "test-camera", Duration::from_secs(1)).unwrap();
        assert_eq!(first.path(), path);
        assert!(first.waited() < Duration::from_secs(1));
        let t0 = Instant::now();
        let why = hold_in(tmp.path(), "test-camera", Duration::from_millis(600)).unwrap_err();
        assert!(t0.elapsed() >= Duration::from_millis(600), "{:?}", t0.elapsed());
        assert_eq!(
            why,
            format!(
                "test-camera: in use by another test: its lock {} held through the 0.6 s waited; not opened",
                path.display()
            )
        );
        // another device's lock is its own, held beside the first
        let other = hold_in(tmp.path(), "test-mic", Duration::from_millis(100)).unwrap();
        drop(first);
        let second = hold_in(tmp.path(), "test-camera", Duration::from_secs(1)).unwrap();
        assert!(second.waited() < Duration::from_millis(500));
        drop((second, other));
    }

    /// A lock whose folder is not a folder is reported, naming the lock.
    #[test]
    fn a_lock_that_cannot_be_opened_is_said() {
        let tmp = TempDir::new("device-lock-file").unwrap();
        let not_a_folder = tmp.path().join("not-a-folder");
        std::fs::write(&not_a_folder, b"x").unwrap();
        let why = hold_in(&not_a_folder, "test-camera", Duration::from_millis(10)).unwrap_err();
        assert!(why.starts_with("test-camera: cannot open its lock "), "{why}");
        assert!(why.contains("device-test-camera.lock"), "{why}");
    }
}
