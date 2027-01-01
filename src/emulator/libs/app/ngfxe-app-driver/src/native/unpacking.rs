// SPDX-License-Identifier: MPL-2.0

//! The folder a person's firmware packages are unpacked in ([`super::Options::unpack_in`]), for a host whose system ends
//! a program for the memory it takes: a package of 40 MB holds several hundred. The factory asks for a file for each
//! stream (`ngfxe_emu_factory::unpack`). A file is nobody's but this program's: where the system lets it, its name goes
//! as soon as it is open, so that it is gone with the program too, however that ends. Where a name is left all the same,
//! the folder is cleared at the program's next start ([`clear`]).

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ngfxe_emu_factory::unpack::{self, Place, PlaceFile};

/// What stays free on the disk, bytes: a phone that runs meanwhile writes its memory there.
const SPARE: u64 = 64 << 20;

/// What is said where the disk has no room for what a package holds: it follows "The build failed:" and the like.
const NO_ROOM: &str = "there is not enough room on this device to unpack the package; free some room and try again";

/// `read`, the packages it opens unpacked in the folder `dir` where the host names one, else in memory.
///
/// # Errors
/// Why the disk did not take them, in the person's words.
pub(super) fn within<T>(dir: Option<&Path>, read: impl FnOnce() -> T) -> Result<T, String> {
    match dir {
        Some(dir) => unpack::within(Arc::new(Folder::new(dir.to_owned())), read),
        None => Ok(read()),
    }
}

/// Takes away what an earlier run of the program left in `dir`.
pub fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// A folder on the disk.
struct Folder {
    dir: PathBuf,
    spare: u64,
}

impl Folder {
    fn new(dir: PathBuf) -> Folder {
        Folder { dir, spare: SPARE }
    }
}

/// Why the disk refused, in the person's words.
fn refused(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => NO_ROOM.to_owned(),
        _ => format!("the package was not unpacked: {}", ngfxe_host::files::refusal(e)),
    }
}

/// A new file in `dir`, under the first free name of this program's, and where it is.
fn fresh(dir: &Path) -> io::Result<(File, PathBuf)> {
    let mut n = 0_u32;
    loop {
        let path = dir.join(format!("{}-{n}", std::process::id()));
        match OpenOptions::new().read(true).write(true).create_new(true).open(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            r => return r.map(|f| (f, path)),
        }
    }
}

impl Place for Folder {
    fn file(&self, len: u64) -> Result<Box<dyn PlaceFile>, String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| refused(&e))?;
        if ngfxe_host::local::room(&self.dir).is_some_and(|free| free < len.saturating_add(self.spare)) {
            return Err(NO_ROOM.to_owned());
        }
        let (file, path) = fresh(&self.dir).map_err(|e| refused(&e))?;
        // an open file needs no name on Unix; Windows refuses, and the name goes with the file
        let named = std::fs::remove_file(&path).is_err().then_some(path);
        Ok(Box::new(Unpacked {
            file: Some(file),
            named,
        }))
    }
}

/// A stream's file, and its name where it still has one.
struct Unpacked {
    file: Option<File>,
    named: Option<PathBuf>,
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        drop(self.file.take());
        if let Some(path) = &self.named {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(unix)]
fn write_some(file: &File, data: &[u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(file, data, off)
}

#[cfg(unix)]
fn read_some(file: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, off)
}

#[cfg(windows)]
fn write_some(file: &File, data: &[u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(file, data, off)
}

#[cfg(windows)]
fn read_some(file: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, off)
}

/// `step` again where a signal broke it off.
fn whole(mut step: impl FnMut() -> io::Result<usize>) -> Result<usize, String> {
    loop {
        match step() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            r => return r.map_err(|e| refused(&e)),
        }
    }
}

impl PlaceFile for Unpacked {
    fn write_at(&self, mut off: u64, mut data: &[u8]) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        while !data.is_empty() {
            let n = whole(|| write_some(file, data, off))?;
            if n == 0 {
                return Err(refused(&io::ErrorKind::WriteZero.into()));
            }
            data = &data[n..];
            off += n as u64;
        }
        Ok(())
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, String> {
        let Some(file) = &self.file else { return Ok(0) };
        whole(|| read_some(file, buf, off))
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_app_shell::native::folders::write_atomic;
    use ngfxe_testkit::scratch::TempDir;

    use super::*;

    fn names(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, Iterator::count)
    }

    #[test]
    fn a_stream_s_file_holds_what_was_written_and_goes_with_it() {
        let dir = TempDir::new("unpacking").unwrap();
        let at = dir.path().join("cache").join("unpacking");
        let folder = Folder::new(at.clone());
        let (a, b) = (folder.file(10).unwrap(), folder.file(3 << 20).unwrap());
        a.write_at(0, b"0123456789").unwrap();
        let long: Vec<u8> = (0..3_u32 << 20).map(|i| i.to_le_bytes()[2]).collect();
        b.write_at(0, &long[..2 << 20]).unwrap();
        b.write_at(2 << 20, &long[2 << 20..]).unwrap();
        let mut some = [0; 4];
        assert_eq!(a.read_at(7, &mut some), Ok(3));
        assert_eq!(&some[..3], b"789");
        let mut all = vec![0; long.len()];
        let mut done = 0;
        while done < all.len() {
            done += b.read_at(done as u64, &mut all[done..]).unwrap();
        }
        assert!(all == long);
        // on Unix the folder is empty while they are read: a program that is ended leaves nothing
        if cfg!(unix) {
            assert_eq!(names(&at), 0);
        }
        drop((a, b));
        assert_eq!(names(&at), 0);
        // what has a name all the same goes at the next start
        write_atomic(&at.join("1-0"), b"left").unwrap();
        clear(&at);
        assert!(!at.exists());
    }

    #[test]
    fn a_disk_without_room_is_said_before_a_byte_is_written() {
        let dir = TempDir::new("unpacking-full").unwrap();
        let folder = Folder {
            dir: dir.path().to_owned(),
            spare: u64::MAX - 1,
        };
        if cfg!(unix) {
            assert_eq!(folder.file(10).err().as_deref(), Some(NO_ROOM));
        }
        assert_eq!(refused(&io::ErrorKind::StorageFull.into()), NO_ROOM);
        // a folder that can't be made: a file is in its place
        write_atomic(&dir.path().join("file"), b"x").unwrap();
        let why = Folder::new(dir.path().join("file").join("in")).file(1).err().unwrap();
        assert!(why.starts_with("the package was not unpacked: "), "{why}");
        // in memory where the host names no folder
        assert_eq!(within(None, || 7), Ok(7));
        assert_eq!(within(Some(dir.path()), || 7), Ok(7));
    }
}
