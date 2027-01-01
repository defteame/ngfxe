// SPDX-License-Identifier: MPL-2.0

//! Copies made for the app alone. On a host whose system gives an app documents and no paths, a picker hands the core
//! copies of what a person picked ([`super::Options::owns_picks`]), and so does another app that shares a file. They are
//! as large as the files are, and go as soon as nobody reads them: whoever does, or will later, keeps a [`Copies`]. The
//! firmware files a page shows are on a list of their own ([`super::Makings`]).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// Copies made for the app, files or whole folders, for whoever reads them: they go with the last one who keeps this. Of a
/// person's own files it holds none, and those stay.
#[derive(Clone, Debug, Default)]
pub(super) struct Copies(Option<Arc<Held>>);

#[derive(Debug)]
struct Held(Mutex<Vec<PathBuf>>);

impl Drop for Held {
    fn drop(&mut self) {
        remove(std::mem::take(self.0.get_mut().unwrap_or_else(PoisonError::into_inner)));
    }
}

impl Copies {
    /// `paths`, copies made for the app where the host `owns` what it hands over.
    pub(super) fn of(owns: bool, paths: &[PathBuf]) -> Copies {
        Copies((owns && !paths.is_empty()).then(|| Arc::new(Held(Mutex::new(paths.to_vec())))))
    }

    /// Those of them that are in `files` are somebody else's to delete from now on.
    pub(super) fn hand_over(&self, files: &[PathBuf]) {
        if let Some(held) = &self.0 {
            let mut held = held.0.lock().unwrap_or_else(PoisonError::into_inner);
            held.retain(|p| !files.contains(p));
        }
    }
}

/// Deletes copies made for the app, each with the folder it lay in where that is empty then.
pub(super) fn remove(copies: Vec<PathBuf>) {
    if copies.is_empty() {
        return;
    }
    let all = move || {
        for at in &copies {
            let _ = if at.is_dir() {
                std::fs::remove_dir_all(at)
            } else {
                std::fs::remove_file(at)
            };
            let _ = at.parent().map(std::fs::remove_dir);
        }
    };
    // a folder of hundreds of files takes a while: not on a thread that draws a phone
    let _ = std::thread::Builder::new().name("ngfxe-copies".to_owned()).spawn(all);
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use ngfxe_app_shell::native::folders::write_atomic;
    use ngfxe_testkit::scratch::TempDir;

    use super::*;

    /// Whether `at` goes soon: the copies are deleted on a thread.
    fn goes(at: &Path) -> bool {
        let until = Instant::now() + Duration::from_secs(20);
        while at.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        !at.exists()
    }

    #[test]
    fn copies_go_with_the_last_who_reads_them_and_a_person_s_own_files_stay() {
        let dir = TempDir::new("copies").unwrap();
        let file = |name: &str| {
            let at = dir.path().join(name);
            write_atomic(&at, b"a picture").unwrap();
            at
        };
        let (one, folder) = (file("1/a.jpg"), file("2/Pictures/deep/b.jpg"));
        let pictures = dir.path().join("2").join("Pictures");
        let first = Copies::of(true, &[one.clone(), pictures]);
        let second = first.clone();
        drop(first);
        assert!(one.exists() && folder.exists(), "read still");
        drop(second);
        assert!(
            goes(&dir.path().join("1")) && goes(&dir.path().join("2")),
            "with their folders"
        );
        // one of two is somebody else's by now: it stays, and its folder with it
        let (kept, gone) = (file("3/a.exe"), file("3/b.txt"));
        let copies = Copies::of(true, &[kept.clone(), gone.clone()]);
        copies.hand_over(std::slice::from_ref(&kept));
        drop(copies);
        assert!(goes(&gone) && kept.exists());
        // nothing of a person's is ever held
        let own = file("own/a.jpg");
        let copies = Copies::of(false, std::slice::from_ref(&own));
        assert!(copies.0.is_none());
        drop(copies);
        assert!(own.exists());
    }
}
