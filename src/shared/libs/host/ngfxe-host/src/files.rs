// SPDX-License-Identifier: MPL-2.0

//! The files a session's options name, read and written as stdio's `fopen`/`fread`/`fwrite` see them: a file that
//! does not exist, one that does not open, one that opens and reads short, one refused by its length alone (so it
//! need not be read), and the output files a run writes.
//!
//! Behind the [`Store`] trait: [`Native`] is the file system; a running phone's store in the app core is
//! `ngfxe-app-driver`'s (on the web, over the worker's OPFS handles). The free functions are the native store's, for
//! the native frontends.
//!
//! [`write_atomic`] writes a file a frontend keeps (a phone's files, a die and its stamp in a die cache, a published
//! image) whole through a temporary sibling and a rename, so what is on disk is the file as it was or all new. Its
//! callers name the temporary ([`sibling`]: `.tmp` where one process owns the file; [`process_tmp`] where several may
//! write it) and may word a refusal their own way ([`AtomicError`]).
//!
//! Also a `/`-separated relative path (a die cache's, a manifest's) as the host's ([`under`]), and a file's SHA-256,
//! read in pieces ([`sha256_file`]).

use std::fmt;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};

/// Why a file was not read.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// It does not exist (`ENOENT`: `--rtc`'s new backup cell).
    Missing,
    /// It did not open (a directory, no access).
    CannotOpen,
    /// It opened and is this long, but its bytes were not read: a short read, or longer than the caller's limit.
    Unread(u64),
}

/// Where a frontend's files live: the operations the runner makes, with their semantics.
pub trait Store {
    /// A file written in place: a WAV whose header is patched when it is closed.
    type File: Write + Seek;

    /// A whole file, or why not; a file longer than `limit` bytes is not read (its length is enough for the refusal).
    ///
    /// # Errors
    /// [`ReadError`].
    fn read(&self, path: &str, limit: Option<u64>) -> Result<Vec<u8>, ReadError>;

    /// Writes `bytes` as the whole of `path` (created or truncated, written, closed).
    ///
    /// # Errors
    /// The host's.
    fn write(&self, path: &str, bytes: &[u8]) -> io::Result<()>;

    /// Creates (or truncates) `path` for writing in place.
    ///
    /// # Errors
    /// The host's.
    fn create(&self, path: &str) -> io::Result<Self::File>;
}

/// The native file system.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Native;

impl Store for Native {
    type File = BufWriter<File>;

    fn read(&self, path: &str, limit: Option<u64>) -> Result<Vec<u8>, ReadError> {
        read(path, limit)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        write(path, bytes)
    }

    fn create(&self, path: &str) -> io::Result<BufWriter<File>> {
        Ok(BufWriter::with_capacity(1 << 16, File::create(path)?))
    }
}

/// A whole file, or why not; a file longer than `limit` bytes is not read (its length is enough for the refusal).
///
/// # Errors
/// [`ReadError`].
pub fn read(path: &str, limit: Option<u64>) -> Result<Vec<u8>, ReadError> {
    let p = Path::new(path);
    if p.is_dir() {
        return Err(ReadError::CannotOpen);
    }
    let mut f = match File::open(p) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(ReadError::Missing),
        Err(_) => return Err(ReadError::CannotOpen),
    };
    let len = f.metadata().map(|m| m.len()).map_err(|_| ReadError::CannotOpen)?;
    if limit.is_some_and(|l| len > l) {
        return Err(ReadError::Unread(len));
    }
    let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    match f.read_to_end(&mut out) {
        Ok(_) if out.len() as u64 == len => Ok(out),
        _ => Err(ReadError::Unread(len)),
    }
}

/// [`read`], tried again for up to a second where the file is there and does not read: another program (a backup, a
/// scanner) may have it for a moment. One longer than `limit` is told at once.
///
/// # Errors
/// [`ReadError`].
pub fn read_again(path: &str, limit: Option<u64>) -> Result<Vec<u8>, ReadError> {
    let mut r = read(path, limit);
    for _ in 0..10 {
        match &r {
            Ok(_) | Err(ReadError::Missing) => break,
            Err(ReadError::Unread(n)) if limit.is_some_and(|l| *n > l) => break,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
        r = read(path, limit);
    }
    r
}

/// A text file (a signature set, a scenario): its bytes as text, a byte that is not UTF-8 replaced.
///
/// # Errors
/// [`ReadError`].
pub fn read_text(path: &str) -> Result<String, ReadError> {
    read(path, None).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Creates (or truncates) `path`, empty, and closes it (`--audio-out`'s check).
#[must_use]
pub fn create(path: &str) -> bool {
    File::create(path).is_ok()
}

/// Writes `bytes` as the whole of `path`.
///
/// # Errors
/// The host's.
pub fn write(path: &str, bytes: &[u8]) -> io::Result<()> {
    let mut f = File::create(path)?;
    f.write_all(bytes)?;
    f.flush()
}

/// The step of an atomic write that failed.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AtomicStep {
    /// The file's folder could not be made.
    Dir,
    /// The temporary could not be created, written or synced.
    Write,
    /// The temporary could not be renamed over the file.
    Rename,
}

/// Why an atomic write did not happen. As text it is `<at>: <the host's error>`; a caller may word it from the fields.
#[derive(Debug)]
pub struct AtomicError {
    /// The step that failed.
    pub step: AtomicStep,
    /// Where: the folder for [`AtomicStep::Dir`], the file itself for the other two.
    pub at: PathBuf,
    /// The host's error.
    pub error: io::Error,
}

impl fmt::Display for AtomicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at.display(), self.error)
    }
}

impl std::error::Error for AtomicError {}

/// Whether `dir` or an ancestor holds a `.git` (a work tree or a worktree): a place Nokia content (a die, a phone's
/// pictures, a run's scratch) must never be written.
#[must_use]
pub fn inside_git_tree(dir: &Path) -> bool {
    let start = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    start.ancestors().any(|a| a.join(".git").exists())
}

/// The SHA-256 of the file at `path`, read in 1 MiB pieces (a library's file, a manifest's): never held whole.
///
/// # Errors
/// The host's, opening or reading it.
pub fn sha256_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut f = File::open(path)?;
    let mut h = ngfxe_digest::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        let Some(piece) = buf.get(..n).filter(|p| !p.is_empty()) else {
            break;
        };
        h.update(piece);
    }
    Ok(h.finalize())
}

/// `rel`, a `/`-separated path (a die cache's, a manifest's, a table's), under `dir` with the host's separators: each
/// segment joined in turn, as [`Path::join`] joins it.
#[must_use]
pub fn under(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(dir.to_path_buf(), |p, s| p.join(s))
}

/// `path` with `suffix` after its whole name: the temporary sibling of an atomic write (`.tmp` for a file one process
/// owns).
#[must_use]
pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// The temporary of a file several processes may write (a die cache's): `path.tmp-<pid>`.
#[must_use]
pub fn process_tmp(path: &Path) -> PathBuf {
    sibling(path, &format!(".tmp-{}", std::process::id()))
}

/// Writes `bytes` as the whole of `path` through the sibling `tmp` and a rename (the folder made, the temporary
/// created, written and synced, then renamed over the file), so the file is either as it was or all new. A temporary
/// that did not become the file is removed.
///
/// # Errors
/// The step that failed, where, and the host's error.
pub fn write_atomic(path: &Path, tmp: &Path, bytes: &[u8]) -> Result<(), AtomicError> {
    fn failed(step: AtomicStep, at: &Path) -> impl FnOnce(io::Error) -> AtomicError + '_ {
        move |error| AtomicError {
            step,
            at: at.to_path_buf(),
            error,
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(failed(AtomicStep::Dir, dir))?;
    }
    let r = File::create(tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .map_err(failed(AtomicStep::Write, path))
        .and_then(|()| std::fs::rename(tmp, path).map_err(failed(AtomicStep::Rename, path)));
    if r.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    r
}

/// Why the host refused a write, in a person's words.
#[must_use]
pub fn refusal(e: &io::Error) -> &'static str {
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "the disk is full",
        io::ErrorKind::ReadOnlyFilesystem => "the disk can't be written to",
        io::ErrorKind::PermissionDenied => "its folder can't be written to",
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => "its folder is gone",
        _ => "the disk refused it",
    }
}

/// The file at `path` moved aside, under the first free name of `path.bad`, `path.bad2`, …: where it is now.
///
/// # Errors
/// The host's: it is where it was.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let mut to = sibling(path, ".bad");
    let mut n = 1_u32;
    while to.symlink_metadata().is_ok() {
        n += 1;
        to = sibling(path, &format!(".bad{n}"));
    }
    std::fs::rename(path, &to)?;
    Ok(to)
}

/// The temporary of a file [`write_together`] writes.
fn together_tmp(path: &Path) -> PathBuf {
    sibling(path, ".next.tmp")
}

/// Writes `files` (each its path under `dir`, `/`-separated, and all its bytes) so that all of them change or none does,
/// whatever stops it: each is written and synced beside its place first, then `dir`'s `marker` names them all (the moment
/// they change), then each is renamed into place. One that cannot be renamed yet (another program has it open) waits for
/// [`finish_together`], which a reader of the files calls first and which this calls too.
///
/// # Errors
/// The step that failed, where, and the host's error: every file is as it was.
pub fn write_together(dir: &Path, marker: &str, files: &[(String, Vec<u8>)]) -> Result<(), AtomicError> {
    finish_together(dir, marker)?;
    let failed = |step, at: &Path, error| AtomicError {
        step,
        at: at.to_path_buf(),
        error,
    };
    let write = |rel: &str, bytes: &[u8]| {
        let path = under(dir, rel);
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| failed(AtomicStep::Dir, d, e))?;
        }
        File::create(together_tmp(&path))
            .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
            .map_err(|e| failed(AtomicStep::Write, &path, e))
    };
    let names: String = files.iter().map(|(rel, _)| format!("{rel}\n")).collect();
    let at = dir.join(marker);
    let written = files
        .iter()
        .try_for_each(|(rel, bytes)| write(rel, bytes))
        .and_then(|()| write_atomic(&at, &sibling(&at, ".tmp"), names.as_bytes()));
    if written.is_err() {
        for (rel, _) in files {
            let _ = std::fs::remove_file(together_tmp(&under(dir, rel)));
        }
        return written;
    }
    // they have changed: what is left to do is done now, or by whoever comes next
    let _ = finish_together(dir, marker);
    Ok(())
}

/// Finishes a [`write_together`] that was cut short once its files had changed; nothing to do for one cut short before.
/// Never while another thread or program may be writing them.
///
/// # Errors
/// The step that failed, where, and the host's error: the files are still to be finished, and must not be read.
pub fn finish_together(dir: &Path, marker: &str) -> Result<(), AtomicError> {
    let at = dir.join(marker);
    let failed = |step, at: &Path, error| AtomicError {
        step,
        at: at.to_path_buf(),
        error,
    };
    let names = match std::fs::read_to_string(&at) {
        Ok(n) => n,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(failed(AtomicStep::Rename, &at, e)),
    };
    // names of this folder's files alone, whoever wrote them
    let inside = |rel: &&str| {
        let plain = |c| matches!(c, std::path::Component::Normal(_));
        !rel.is_empty() && Path::new(rel).components().all(plain)
    };
    for rel in names.lines().filter(inside) {
        let path = under(dir, rel);
        match std::fs::rename(together_tmp(&path), &path) {
            Ok(()) => {}
            // renamed already
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(failed(AtomicStep::Rename, &path, e)),
        }
    }
    std::fs::remove_file(&at).map_err(|e| failed(AtomicStep::Rename, &at, e))
}

/// A file a run appends to as it goes (a trace): created at once, written in pieces.
pub struct Appender {
    f: BufWriter<File>,
}

impl Appender {
    /// Creates (or truncates) `path`.
    ///
    /// # Errors
    /// The host's.
    pub fn create(path: &str) -> io::Result<Appender> {
        Ok(Appender {
            f: BufWriter::with_capacity(1 << 20, File::create(path)?),
        })
    }

    /// Appends `bytes`.
    ///
    /// # Errors
    /// The host's.
    pub fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.f.write_all(bytes)
    }

    /// Flushes what is buffered.
    ///
    /// # Errors
    /// The host's.
    pub fn flush(&mut self) -> io::Result<()> {
        self.f.flush()
    }
}
