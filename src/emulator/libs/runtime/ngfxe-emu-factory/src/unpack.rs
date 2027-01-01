// SPDX-License-Identifier: MPL-2.0

//! Where a package is unpacked. A session keeps every stream it decodes, and a package of 40 MB holds several hundred:
//! in memory by default, which a desktop computer and a browser's page have. A host whose system ends a program for the
//! memory it takes gives a place on its disk instead ([`Place`]), for as long as it identifies a person's files, reads
//! their variants or builds from them ([`within`]). What is read from there is what memory would have held, byte for
//! byte.
//!
//! A build runs on one thread, and so does the reading of a file: the place is the thread's, as what is watched is
//! (`crate::watch`), since the sessions are opened far below the calls a host makes. A place that fails (a full disk)
//! makes the whole call fail, in the place's own words: a package half read would pass for one that holds less.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_bytes::{Cost, IoError, Memory, ReadAt, Source};
use ngfxe_fw_core::Error;
use ngfxe_fw_facade::set::Set;
use ngfxe_fw_facade::{Config, HostServices, Session, SpillExtent, SpillStore};

/// A stream of this length or more goes to the host's place; a shorter one stays in memory, as a session keeps it in
/// blocks of this size.
const FROM: u64 = 1 << 20;

/// A host's place for what a package unpacks to.
pub trait Place: Send + Sync {
    /// A file of `len` bytes there, gone with what is returned.
    ///
    /// # Errors
    /// Why there is none, in a person's words.
    fn file(&self, len: u64) -> Result<Box<dyn PlaceFile>, String>;
}

/// A file of a [`Place`]: written once from its start to its end, and read from anywhere.
pub trait PlaceFile: Send + Sync {
    /// Writes `data` at `off`, all of it.
    ///
    /// # Errors
    /// Why not, in a person's words.
    fn write_at(&self, off: u64, data: &[u8]) -> Result<(), String>;

    /// Reads into `buf` from `off`, as much as there is: how much.
    ///
    /// # Errors
    /// Why not, in a person's words.
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, String>;
}

thread_local! {
    /// The place this thread unpacks in, while [`within`] runs.
    static UNPACKS: Cell<Option<Arc<Unpacks>>> = const { Cell::new(None) };
}

/// The place this thread unpacks in now.
fn place() -> Option<Arc<Unpacks>> {
    UNPACKS.with(|u| {
        let now = u.take();
        u.set(now.clone());
        now
    })
}

/// A place in use, and the first thing that went wrong there.
struct Unpacks {
    place: Arc<dyn Place>,
    failed: Arc<Mutex<Option<String>>>,
}

/// Notes the first `why`, and gives it as a session's error.
fn noted(failed: &Mutex<Option<String>>, why: String) -> IoError {
    let mut f = failed.lock().unwrap_or_else(PoisonError::into_inner);
    let message = f.get_or_insert(why).clone().into_boxed_str();
    IoError::Backend { code: -1, message }
}

/// Puts back the place that was the thread's before, whatever ends the call.
struct Before(Option<Arc<Unpacks>>);

impl Drop for Before {
    fn drop(&mut self) {
        UNPACKS.set(self.0.take());
    }
}

/// `read`, every package it opens on this thread unpacked in `place`. What it unpacked is gone when it ends, however it
/// does.
///
/// # Errors
/// What went wrong in the place, in its words: then nothing `read` says holds.
pub fn within<T>(place: Arc<dyn Place>, read: impl FnOnce() -> T) -> Result<T, String> {
    let failed = Arc::new(Mutex::new(None));
    let unpacks = Unpacks {
        place,
        failed: Arc::clone(&failed),
    };
    let before = Before(UNPACKS.replace(Some(Arc::new(unpacks))));
    let r = read();
    drop(before);
    let failed = failed.lock().unwrap_or_else(PoisonError::into_inner).take();
    failed.map_or(Ok(r), Err)
}

/// A session of the facade's for a package, unpacked where this thread unpacks.
///
/// # Errors
/// [`Session::new`]'s.
pub(crate) fn session() -> Result<Session, Error> {
    match place() {
        None => Session::new(Config::default(), HostServices::default()),
        Some(unpacks) => {
            let cfg = Config {
                spill_threshold: FROM,
                ..Config::default()
            };
            Session::new(cfg, HostServices { spill: unpacks })
        }
    }
}

/// The set `files` make ([`Set::open`]), each file of them and what it holds where this thread unpacks.
///
/// # Errors
/// [`Set::open`]'s, and the place's.
pub(crate) fn set(files: Vec<(String, Vec<u8>)>) -> Result<Set, Error> {
    let s = session()?;
    let files = files.into_iter().map(|(n, b)| Ok((n, source(&b)?)));
    Set::open_in(s, files.collect::<Result<_, Error>>()?)
}

/// The package `bytes` as a source for a session: a copy, which lies where this thread unpacks.
///
/// # Errors
/// The place's.
pub(crate) fn source(bytes: &[u8]) -> Result<Source, Error> {
    let len = bytes.len() as u64;
    match place().filter(|_| len >= FROM) {
        None => Ok(Arc::new(Memory::from_arc(Arc::from(bytes)))),
        Some(unpacks) => {
            let file = unpacks.file(len)?;
            file.write_at(0, bytes)?;
            file.seal();
            Ok(Arc::new(file))
        }
    }
}

impl Unpacks {
    fn file(&self, len: u64) -> Result<Extent, IoError> {
        let file = self.place.file(len).map_err(|why| noted(&self.failed, why))?;
        Ok(Extent {
            file,
            len,
            sealed: AtomicBool::new(false),
            failed: Arc::clone(&self.failed),
        })
    }
}

impl SpillStore for Unpacks {
    fn alloc(&self, len: u64) -> Result<Box<dyn SpillExtent>, Error> {
        Ok(Box::new(self.file(len)?))
    }
}

/// A file of the place as a session's store for one stream.
struct Extent {
    file: Box<dyn PlaceFile>,
    len: u64,
    sealed: AtomicBool,
    failed: Arc<Mutex<Option<String>>>,
}

impl ReadAt for Extent {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let left = usize::try_from(self.len.saturating_sub(off)).unwrap_or(usize::MAX);
        let n = left.min(buf.len());
        match buf.get_mut(..n) {
            Some(b) if n > 0 => self.file.read_at(off, b).map_err(|why| noted(&self.failed, why)),
            _ => Ok(0),
        }
    }

    fn cost(&self) -> Cost {
        Cost::Local
    }
}

impl SpillExtent for Extent {
    fn write_at(&self, off: u64, data: &[u8]) -> Result<(), IoError> {
        if self.sealed.load(Ordering::Acquire) || off.saturating_add(data.len() as u64) > self.len {
            return Err(IoError::UnexpectedEof {
                offset: off,
                wanted: data.len() as u64,
                len: self.len,
            });
        }
        self.file.write_at(off, data).map_err(|why| noted(&self.failed, why))
    }

    fn seal(&self) {
        self.sealed.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// A place in memory that counts its files and has `room` bytes.
    #[derive(Default)]
    struct Shelf {
        room: u64,
        files: Arc<AtomicUsize>,
        made: AtomicUsize,
    }

    struct Box_(Mutex<Vec<u8>>, Arc<AtomicUsize>);

    impl Drop for Box_ {
        fn drop(&mut self) {
            self.1.fetch_sub(1, Ordering::Relaxed);
        }
    }

    impl Place for Shelf {
        fn file(&self, len: u64) -> Result<Box<dyn PlaceFile>, String> {
            if len > self.room {
                return Err("there is no room on the shelf".to_owned());
            }
            self.files.fetch_add(1, Ordering::Relaxed);
            self.made.fetch_add(1, Ordering::Relaxed);
            let bytes = vec![0; usize::try_from(len).unwrap()];
            Ok(Box::new(Box_(Mutex::new(bytes), Arc::clone(&self.files))))
        }
    }

    impl PlaceFile for Box_ {
        fn write_at(&self, off: u64, data: &[u8]) -> Result<(), String> {
            let at = usize::try_from(off).unwrap();
            self.0.lock().unwrap()[at..at + data.len()].copy_from_slice(data);
            Ok(())
        }

        fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, String> {
            let bytes = self.0.lock().unwrap();
            let from = &bytes[usize::try_from(off).unwrap()..];
            let n = from.len().min(buf.len());
            buf[..n].copy_from_slice(&from[..n]);
            Ok(n)
        }
    }

    fn package() -> Vec<u8> {
        (0..(3 << 20) + 77_u32).map(|i| i.to_le_bytes()[1] ^ 0x5A).collect()
    }

    #[test]
    fn a_package_lies_in_the_place_while_it_is_read_and_is_gone_after() {
        let shelf = Arc::new(Shelf {
            room: u64::MAX,
            ..Shelf::default()
        });
        let bytes = package();
        let read = within(Arc::clone(&shelf) as Arc<dyn Place>, || {
            let s = source(&bytes).unwrap();
            assert!(s.as_slice().is_none(), "not in memory");
            assert_eq!(shelf.files.load(Ordering::Relaxed), 1);
            let mut all = vec![0; bytes.len()];
            s.read_exact_at(0, &mut all).unwrap();
            let mut end = [0; 8];
            assert_eq!(s.read_at(s.len() - 3, &mut end).unwrap(), 3);
            assert_eq!(s.read_at(s.len(), &mut end).unwrap(), 0);
            // a short one is not worth a file
            assert!(source(&bytes[..100]).unwrap().as_slice().is_some());
            all
        });
        assert!(read.is_ok_and(|r| r == bytes));
        assert_eq!(shelf.files.load(Ordering::Relaxed), 0, "nothing stays");
        // outside of the call it is memory's again
        assert_eq!(source(&bytes).unwrap().as_slice(), Some(bytes.as_slice()));
        assert_eq!(shelf.made.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_place_that_is_full_is_the_answer_whatever_was_read() {
        let shelf = Arc::new(Shelf {
            room: 1 << 20,
            ..Shelf::default()
        });
        let r = within(Arc::clone(&shelf) as Arc<dyn Place>, || {
            // what a reader makes of a package it can't open
            source(&package()).map_or("no package", |_| "a package")
        });
        assert_eq!(r, Err("there is no room on the shelf".to_owned()));
        // the next call starts anew
        assert_eq!(within(shelf, || 7), Ok(7));
    }

    #[test]
    fn a_call_that_panics_leaves_no_place_behind() {
        let shelf = Arc::new(Shelf::default());
        let r = std::panic::catch_unwind(|| within(shelf, || panic!("a fault in a format")));
        assert!(r.is_err());
        assert!(place().is_none());
    }
}
