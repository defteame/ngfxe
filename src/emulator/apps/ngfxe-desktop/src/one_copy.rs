// SPDX-License-Identifier: MPL-2.0

//! One copy of the app for each data folder (`docs/architecture/apps.md#one-copy-for-each-data-folder`): two would run
//! the same phone, and the last to stop would write its memory over the other's.
//!
//! - **The lock**: the first start locks `in-use` in its data folder (`Roots::in_use`) and holds the lock until its
//!   process ends. The lock is the system's, so it goes with the process, however that ends; the file itself is empty,
//!   stays, and means nothing.
//! - **A second start** brings the first one's window to the front ([`window`]) and ends. Started with an IMAGE, it says
//!   first that the image was not started.
//! - **No window**: the first copy is still starting, or closing with its phone being saved. The second start looks again
//!   until the lock is free, and then opens as usual. After [`WAIT`] it ends with words instead ([`NO_WINDOW`]), as it
//!   does where the window doesn't answer ([`SILENT`]).
//! - **No lock** (a drive that has none, a folder that can't be written): the app starts without.
//!
//! The window is found on Windows only; elsewhere a second start ends with the words.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use ngfxe_app_driver::native::Roots;
use ngfxe_digest::fnv::fnv1a64_of;
use tauri::WebviewWindow;

mod window;

/// How long a second start looks for the first copy's window or its end.
const WAIT: Duration = Duration::from_secs(10);
/// The time between two looks.
const STEP: Duration = Duration::from_millis(200);

/// The words where the first copy has no window, however long it was looked for.
const NO_WINDOW: &str = "ngfxe is already running with this data folder, but its window can't be found.\n\nIf you \
                         have just closed it, it may still be saving your phone: try again in a moment. If that \
                         doesn't help, end ngfxe in Task Manager and start it again.";
/// The words where its window doesn't answer.
const SILENT: &str = "ngfxe is already running, but it doesn't answer.\n\nTry again in a moment. If that doesn't help, \
                      end ngfxe in Task Manager and start it again. What its phone has not saved yet is then lost.";

/// The data folder, held for this copy while the program runs.
pub(crate) struct Held {
    /// The locked file; none where no lock can be taken.
    _lock: Option<File>,
    /// The folder's mark ([`mark_of`]).
    mark: usize,
}

impl Held {
    /// The mark for the app's window, by which a second start finds it.
    pub(crate) fn mark(&self) -> Mark {
        Mark(self.mark)
    }
}

/// What marks the window of the copy that holds a data folder.
#[derive(Clone, Copy)]
pub(crate) struct Mark(usize);

impl Mark {
    /// Marks the app's window.
    pub(crate) fn put_on(self, w: &WebviewWindow) {
        window::mark(w, self.0);
    }
}

/// A try to lock the data folder.
enum Lock {
    /// It is this copy's.
    Ours(File),
    /// Another copy holds it.
    Taken,
    /// No lock can be taken here.
    Impossible,
}

/// The first copy's window as a second start finds it.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "a window is found on Windows only; elsewhere the tests alone make the last two"
    )
)]
enum First<W> {
    /// None: the copy is starting or closing.
    NoWindow,
    /// One that doesn't answer.
    Silent,
    /// One that answers.
    Window(W),
}

/// What a start comes to.
enum Start<W> {
    /// The app opens, with the lock where one could be taken.
    Open(Option<File>),
    /// Another copy is open, and this is its window.
    Another(W),
    /// Another copy holds the folder and shows no window that answers: the words to end with.
    Words(&'static str),
}

/// Takes the data folder for this copy; or, where another copy has it, brings that one's window to the front and
/// returns the code to end with. `say` tells the person in words, `image` is the IMAGE this start was given.
#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the desktop app's own start, before its window: how long it looks for another copy's window or its end"
)]
pub(crate) fn hold(roots: &Roots, image: Option<&Path>, say: fn(&str)) -> Result<Held, ExitCode> {
    let file = roots.in_use();
    let until = std::time::Instant::now() + WAIT;
    let start = decide(
        || lock(&file),
        || window::find(mark_of(&roots.data)),
        || {
            std::thread::sleep(STEP);
            std::time::Instant::now() < until
        },
    );
    match start {
        Start::Open(lock) => Ok(Held {
            _lock: lock,
            mark: mark_of(&roots.data),
        }),
        Start::Another(w) => {
            // said before the window comes to the front, which would cover the words
            if let Some(i) = image {
                say(&format!(
                    "ngfxe is already running, so {} was not started. Close ngfxe first, or add the image in its window.",
                    i.display()
                ));
            }
            window::front(&w);
            Err(if image.is_none() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Start::Words(words) => {
            say(words);
            Err(ExitCode::FAILURE)
        }
    }
}

/// Tries the lock, then looks for the other copy's window, until one of them settles the start or `again` (which
/// waits between two looks) says the time is over.
fn decide<W>(
    mut lock: impl FnMut() -> Lock,
    mut first: impl FnMut() -> First<W>,
    mut again: impl FnMut() -> bool,
) -> Start<W> {
    loop {
        match lock() {
            Lock::Ours(f) => return Start::Open(Some(f)),
            Lock::Impossible => return Start::Open(None),
            Lock::Taken => {}
        }
        let words = match first() {
            First::Window(w) => return Start::Another(w),
            First::Silent => SILENT,
            First::NoWindow => NO_WINDOW,
        };
        if !again() {
            return Start::Words(words);
        }
    }
}

/// Locks `file`, made with its folder where missing.
fn lock(file: &Path) -> Lock {
    let opened = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| File::options().create(true).truncate(false).write(true).open(file));
    let Ok(f) = opened else { return Lock::Impossible };
    match f.try_lock() {
        Ok(()) => Lock::Ours(f),
        Err(TryLockError::WouldBlock) => Lock::Taken,
        Err(TryLockError::Error(_)) => Lock::Impossible,
    }
}

/// The mark of the data folder `dir`: a hash of its full path, the same however the folder was named at the start;
/// never 0, which is no mark.
fn mark_of(dir: &Path) -> usize {
    let full = std::fs::canonicalize(dir)
        .or_else(|_| std::path::absolute(dir))
        .unwrap_or_else(|_| dir.to_path_buf());
    let h = fnv1a64_of(full.as_os_str().as_encoded_bytes());
    // a 32-bit system keeps the lower half
    usize::try_from(h)
        .or_else(|_| usize::try_from(h & 0xFFFF_FFFF))
        .unwrap_or(1)
        .max(1)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use ngfxe_testkit::scratch::TempDir;

    use super::*;

    /// [`decide`] for a copy whose lock is `locks` and whose window is `windows` at each look, the last standing on,
    /// with `looks` more looks after the first; and how many looks it took.
    fn start(locks: &[Option<bool>], windows: &[First<u8>], looks: usize) -> (Start<u8>, usize) {
        let n = Cell::new(0);
        let at = |len: usize| n.get().min(len - 1);
        let s = decide(
            || match locks[at(locks.len())] {
                Some(true) => Lock::Ours(File::open(std::env::current_exe().unwrap()).unwrap()),
                Some(false) => Lock::Taken,
                None => Lock::Impossible,
            },
            || match windows[at(windows.len())] {
                First::NoWindow => First::NoWindow,
                First::Silent => First::Silent,
                First::Window(w) => First::Window(w),
            },
            || {
                n.set(n.get() + 1);
                n.get() <= looks
            },
        );
        (s, n.get())
    }

    #[test]
    fn the_first_start_opens_with_the_lock_and_one_without_locks_opens_as_well() {
        assert!(matches!(
            start(&[Some(true)], &[First::Window(1)], 0),
            (Start::Open(Some(_)), 0)
        ));
        assert!(matches!(start(&[None], &[First::Window(1)], 0), (Start::Open(None), 0)));
    }

    #[test]
    fn a_second_start_finds_the_window_at_once_or_once_it_is_there() {
        assert!(matches!(
            start(&[Some(false)], &[First::Window(7)], 0),
            (Start::Another(7), 0)
        ));
        // the first copy is still starting, or was busy for a moment
        let later = [First::NoWindow, First::Silent, First::Window(7)];
        assert!(matches!(start(&[Some(false)], &later, 5), (Start::Another(7), 2)));
    }

    #[test]
    fn a_start_while_the_first_copy_closes_opens_when_it_is_gone() {
        let locks = [Some(false), Some(false), Some(false), Some(true)];
        assert!(matches!(
            start(&locks, &[First::NoWindow], 5),
            (Start::Open(Some(_)), 3)
        ));
    }

    #[test]
    fn a_copy_that_never_answers_ends_the_start_with_words() {
        assert!(matches!(
            start(&[Some(false)], &[First::NoWindow], 5),
            (Start::Words(NO_WINDOW), 6)
        ));
        assert!(matches!(
            start(&[Some(false)], &[First::Silent], 5),
            (Start::Words(SILENT), 6)
        ));
    }

    #[test]
    fn the_lock_is_one_s_until_it_goes_and_the_file_left_behind_is_none() {
        let t = TempDir::new("one-copy").unwrap();
        let file = Roots::under(t.path()).in_use();
        let Lock::Ours(first) = lock(&file) else {
            panic!("the first start's lock, its folder made")
        };
        assert!(matches!(lock(&file), Lock::Taken));
        // another data folder is another lock
        assert!(matches!(
            lock(&Roots::under(&t.path().join("other")).in_use()),
            Lock::Ours(_)
        ));
        drop(first);
        assert!(file.is_file());
        assert!(matches!(lock(&file), Lock::Ours(_)));
    }

    #[test]
    fn a_folder_that_cannot_be_made_starts_without_a_lock() {
        let t = TempDir::new("one-copy-none").unwrap();
        let in_the_way = t.path().join("data");
        File::create(&in_the_way).unwrap();
        assert!(matches!(lock(&Roots::under(t.path()).in_use()), Lock::Impossible));
    }

    #[test]
    fn a_folder_s_mark_is_the_folder_s_however_it_is_named() {
        let t = TempDir::new("one-copy-mark").unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        assert_ne!(mark_of(&a), 0);
        assert_eq!(mark_of(&a), mark_of(&b.join("..").join("a")));
        assert_ne!(mark_of(&a), mark_of(&b));
        #[cfg(windows)]
        assert_eq!(mark_of(&a), mark_of(&t.path().join("A")));
    }
}
