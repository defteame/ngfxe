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
//! [`write_together`] writes a phone's kept state, its files all new or all as they were, and [`write_and_add_together`]
//! adds to a long file (a memory card's) in the same moment.
//!
//! Also a `/`-separated relative path (a die cache's, a manifest's) as the host's ([`under`]), a file's SHA-256, read
//! in pieces ([`sha256_file`]), and a file that may be kept packed beside its own name ([`read_or_packed`]).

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

/// [`read`] of a file that may be kept packed beside its own name ([`crate::gzip`]): `path` itself, else `path` with
/// [`crate::gzip::SUFFIX`] inflated, at most `limit` bytes either way. A phone folder keeps its replays' copies of
/// their start media so, under the names their sessions' logs give.
///
/// # Errors
/// [`ReadError`]: [`ReadError::Missing`] where neither is there; one packed that does not inflate whole within `limit`
/// does not open.
pub fn read_or_packed(path: &str, limit: Option<u64>) -> Result<Vec<u8>, ReadError> {
    or_packed(read(path, limit), path, limit, read)
}

/// [`read_again`] of a file that may be kept packed beside its own name, as [`read_or_packed`].
///
/// # Errors
/// [`ReadError`], as [`read_or_packed`].
pub fn read_again_or_packed(path: &str, limit: Option<u64>) -> Result<Vec<u8>, ReadError> {
    or_packed(read_again(path, limit), path, limit, read_again)
}

/// `plain`, else what `read` finds packed beside `path`, inflated.
fn or_packed(
    plain: Result<Vec<u8>, ReadError>,
    path: &str,
    limit: Option<u64>,
    read: fn(&str, Option<u64>) -> Result<Vec<u8>, ReadError>,
) -> Result<Vec<u8>, ReadError> {
    if !matches!(plain, Err(ReadError::Missing)) {
        return plain;
    }
    let packed = read(&format!("{path}{}", crate::gzip::SUFFIX), limit)?;
    let most = limit.map_or(usize::MAX, |l| usize::try_from(l).unwrap_or(usize::MAX));
    crate::gzip::unpack(&packed, most).map_err(|_| ReadError::CannotOpen)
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
    /// The temporary could not be renamed over the file, or an addition laid on it.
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

/// What is said of a write that found no room. The page goes by these words (`storageWords.ts`) to say what helps.
pub const NO_ROOM: &str = if cfg!(target_os = "android") {
    "there is no room left on this device"
} else {
    "the disk is full"
};

/// Why the host refused a write, in a person's words.
#[must_use]
pub fn refusal(e: &io::Error) -> &'static str {
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => NO_ROOM,
        io::ErrorKind::ReadOnlyFilesystem => "the disk can't be written to",
        io::ErrorKind::PermissionDenied => "its folder can't be written to",
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => "its folder is gone",
        _ => "the disk refused it",
    }
}

/// Why a file the person asked for was not written: [`NO_ROOM`] alone where there was none, else what `or` says of the
/// file and the host's error.
#[must_use]
pub fn refused(e: &io::Error, or: impl FnOnce() -> String) -> String {
    match refusal(e) {
        NO_ROOM => NO_ROOM.to_owned(),
        _ => or(),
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

/// The temporary of what [`write_and_add_together`] adds to a file.
fn added_tmp(path: &Path) -> PathBuf {
    sibling(path, ".add.tmp")
}

/// How the marker of [`write_and_add_together`] names an addition: `+AT PATH`.
const ADDED: char = '+';

/// What [`write_and_add_together`] adds to a file beside the files it writes whole: the file `rel` (its path under the
/// folder, `/`-separated) keeps its first `at` bytes, the last of which are `before`, and `bytes` follow them; what lay
/// past `at` (the rest of an addition cut short) goes. A file is either written whole or added to, not both at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Added<'a> {
    /// The file, under the folder.
    pub rel: &'a str,
    /// Where its new bytes begin.
    pub at: u64,
    /// What it holds just before `at`: the file the addition was made for.
    pub before: &'a [u8],
    /// The new bytes.
    pub bytes: &'a [u8],
}

/// Writes `files` (each its path under `dir`, `/`-separated, and all its bytes) so that all of them change or none does,
/// whatever stops it: each is written and synced beside its place first, then `dir`'s `marker` names them all (the moment
/// they change), then each is renamed into place. One that cannot be renamed yet (another program has it open) waits for
/// [`finish_together`], which a reader of the files calls first and which this calls too.
///
/// # Errors
/// The step that failed, where, and the host's error: every file is as it was.
pub fn write_together(dir: &Path, marker: &str, files: &[(String, Vec<u8>)]) -> Result<(), AtomicError> {
    write_and_add_together(dir, marker, files, &[])
}

/// [`write_together`], with `adds` added to their files in the same moment: all of it changes or none does, whatever stops
/// it. Each addition's bytes are written and synced beside its file first and the file is checked to be the one it was made
/// for (what it holds before the addition's start); the marker names each (`+AT PATH`) beside the whole files; it is laid by
/// [`finish_together`], which cuts its file at its start and writes it there, so a lay cut short and done again leaves the
/// same file.
///
/// # Errors
/// The step that failed, where, and the host's error (for a file that is not the one an addition was made for, or one both
/// written whole and added to: [`AtomicStep::Write`] and invalid data): every file is as it was.
pub fn write_and_add_together(
    dir: &Path,
    marker: &str,
    files: &[(String, Vec<u8>)],
    adds: &[Added<'_>],
) -> Result<(), AtomicError> {
    finish_together(dir, marker)?;
    let names = prepare(dir, files, adds)?;
    let at = dir.join(marker);
    if let Err(e) = write_atomic(&at, &sibling(&at, ".tmp"), names.as_bytes()) {
        discard(dir, files, adds);
        return Err(e);
    }
    // they have changed: what is left to do is done now, or by whoever comes next
    let _ = finish_together(dir, marker);
    Ok(())
}

/// The temporaries of `files` and of `adds`, written and synced beside their places, each addition's file checked first:
/// the marker's text, which names them all, the whole files first. A failure leaves no temporary.
fn prepare(dir: &Path, files: &[(String, Vec<u8>)], adds: &[Added<'_>]) -> Result<String, AtomicError> {
    let failed = |step, at: &Path, error| AtomicError {
        step,
        at: at.to_path_buf(),
        error,
    };
    let write = |path: &Path, tmp: &Path, bytes: &[u8]| {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| failed(AtomicStep::Dir, d, e))?;
        }
        File::create(tmp)
            .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
            .map_err(|e| failed(AtomicStep::Write, path, e))
    };
    let add = |a: &Added<'_>| {
        let path = under(dir, a.rel);
        if files.iter().any(|(rel, _)| rel == a.rel) {
            let why = io::Error::new(io::ErrorKind::InvalidData, "a file both written whole and added to");
            return Err(failed(AtomicStep::Write, &path, why));
        }
        check_before(&path, a).map_err(|e| failed(AtomicStep::Write, &path, e))?;
        write(&path, &added_tmp(&path), a.bytes)
    };
    let written = files
        .iter()
        .try_for_each(|(rel, bytes)| {
            let path = under(dir, rel);
            write(&path, &together_tmp(&path), bytes)
        })
        .and_then(|()| adds.iter().try_for_each(add));
    if let Err(e) = written {
        discard(dir, files, adds);
        return Err(e);
    }
    let mut names: String = files.iter().map(|(rel, _)| format!("{rel}\n")).collect();
    for a in adds {
        names.push_str(&format!("{ADDED}{} {}\n", a.at, a.rel));
    }
    Ok(names)
}

/// Whether the file at `path` is the one `a` was made for: at least `a.at` bytes long, holding `a.before` just before it.
fn check_before(path: &Path, a: &Added<'_>) -> io::Result<()> {
    let other = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "another file than the one the addition was made for",
        )
    };
    let mut f = File::open(path)?;
    let from = a.at.checked_sub(a.before.len() as u64).ok_or_else(other)?;
    if f.metadata()?.len() < a.at {
        return Err(other());
    }
    let mut held = vec![0; a.before.len()];
    f.seek(io::SeekFrom::Start(from))?;
    f.read_exact(&mut held)?;
    if held != a.before {
        return Err(other());
    }
    Ok(())
}

/// The temporaries of `files` and `adds` removed, where they are.
fn discard(dir: &Path, files: &[(String, Vec<u8>)], adds: &[Added<'_>]) {
    for (rel, _) in files {
        let _ = std::fs::remove_file(together_tmp(&under(dir, rel)));
    }
    for a in adds {
        let _ = std::fs::remove_file(added_tmp(&under(dir, a.rel)));
    }
}

/// Finishes a [`write_together`] or a [`write_and_add_together`] that was cut short once its files had changed; nothing to do
/// for one cut short before. Never while another thread or program may be writing them. Each whole file is renamed into
/// place and each addition laid, in the marker's order; what was done already is passed over or done again to the same end,
/// and the marker goes last.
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
    let inside = |rel: &str| {
        let plain = |c| matches!(c, std::path::Component::Normal(_));
        !rel.is_empty() && Path::new(rel).components().all(plain)
    };
    for line in names.lines() {
        match line.strip_prefix(ADDED) {
            Some(added) => {
                let Some((start, rel)) = added.split_once(' ') else {
                    continue;
                };
                if let (Ok(start), true) = (start.parse::<u64>(), inside(rel)) {
                    lay(&under(dir, rel), start)?;
                }
            }
            None if inside(line) => {
                let path = under(dir, line);
                match std::fs::rename(together_tmp(&path), &path) {
                    Ok(()) => {}
                    // renamed already
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(failed(AtomicStep::Rename, &path, e)),
                }
            }
            None => {}
        }
    }
    std::fs::remove_file(&at).map_err(|e| failed(AtomicStep::Rename, &at, e))
}

/// Lays the addition to the file at `path` that begins at `start`, from its temporary: the file cut there, the bytes
/// written there and synced, then the temporary removed. Nothing to do once that is gone; laid again (a stop before it
/// went), the file ends the same.
fn lay(path: &Path, start: u64) -> Result<(), AtomicError> {
    let failed = |error| AtomicError {
        step: AtomicStep::Rename,
        at: path.to_path_buf(),
        error,
    };
    let tmp = added_tmp(path);
    let bytes = match std::fs::read(&tmp) {
        Ok(b) => b,
        // laid already
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(failed(e)),
    };
    cut(path, start)
        .and_then(|mut f| {
            f.seek(io::SeekFrom::Start(start))?;
            f.write_all(&bytes)?;
            f.sync_all()
        })
        .map_err(failed)?;
    std::fs::remove_file(&tmp).map_err(failed)
}

/// The file at `path` cut to its first `start` bytes, open for writing.
fn cut(path: &Path, start: u64) -> io::Result<File> {
    let f = std::fs::OpenOptions::new().write(true).open(path)?;
    f.set_len(start)?;
    Ok(f)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The marker the tests write.
    const MARKER: &str = "commit.txt";
    /// The memory card's file, as the keep before left it: 16 bytes, its last 8 the check an addition is made after.
    const CARD: &str = "media/a.mmc";
    /// Where the addition begins, what lies before it, and its bytes.
    const AT: u64 = 16;
    const BEFORE: [u8; 8] = [7; 8];
    const NEW: [u8; 4] = [9; 4];

    /// A folder of its own for the test `name`, empty, holding the keep before: its die, NAND and clock, each of
    /// `1`s, and the card's file.
    fn kept_before(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ngfxe_host_together_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (rel, bytes) in files(1) {
            write_atomic(&under(&d, &rel), &sibling(&under(&d, &rel), ".tmp"), &bytes).unwrap();
        }
        write_atomic(&under(&d, CARD), &sibling(&under(&d, CARD), ".tmp"), &[7; 16]).unwrap();
        d
    }

    /// The whole files of the keep `n`.
    fn files(n: u8) -> Vec<(String, Vec<u8>)> {
        vec![
            ("media/a.nor".to_owned(), vec![n; 5]),
            ("media/a.nand".to_owned(), vec![n; 7]),
            ("rtc.txt".to_owned(), vec![n; 1]),
        ]
    }

    /// The card's piece of the keep.
    fn adds() -> [Added<'static>; 1] {
        [Added {
            rel: CARD,
            at: AT,
            before: &BEFORE,
            bytes: &NEW,
        }]
    }

    /// What the folder holds, each file in turn, the card's last.
    fn held(d: &Path) -> Vec<Vec<u8>> {
        let rels = files(0).into_iter().map(|(rel, _)| rel).chain([CARD.to_owned()]);
        rels.map(|rel| std::fs::read(under(d, &rel)).unwrap()).collect()
    }

    /// The keep before, whole.
    fn before() -> Vec<Vec<u8>> {
        let mut all: Vec<Vec<u8>> = files(1).into_iter().map(|(_, b)| b).collect();
        all.push(vec![7; 16]);
        all
    }

    /// The keep, whole: the addition once.
    fn after() -> Vec<Vec<u8>> {
        let mut all: Vec<Vec<u8>> = files(2).into_iter().map(|(_, b)| b).collect();
        let mut card = vec![7; 16];
        card.extend_from_slice(&NEW);
        all.push(card);
        all
    }

    /// No marker and no temporary is left in `d`.
    fn tidy(d: &Path) -> bool {
        let names = |dir: &Path| -> Vec<String> {
            std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        };
        let all = names(d).into_iter().chain(names(&d.join("media")));
        all.filter(|n| n == MARKER || n.ends_with(".tmp")).count() == 0
    }

    /// The marker of the keep written: the moment it changes.
    fn mark(d: &Path) {
        let names = prepare(d, &files(2), &adds()).unwrap();
        let at = d.join(MARKER);
        write_atomic(&at, &sibling(&at, ".tmp"), names.as_bytes()).unwrap();
    }

    /// Each whole file of the keep renamed into its place, as the marker's first lines are finished.
    fn renamed(d: &Path) {
        for (rel, _) in files(2) {
            let path = under(d, &rel);
            std::fs::rename(together_tmp(&path), &path).unwrap();
        }
    }

    #[test]
    fn a_keep_with_an_addition_is_written_whole() {
        let d = kept_before("whole");
        write_and_add_together(&d, MARKER, &files(2), &adds()).unwrap();
        assert_eq!(held(&d), after());
        assert!(tidy(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stopped once the temporaries are written and synced, before the marker names them: the next opening finds the
    /// keep before, whole, and the next keep goes over the temporaries.
    #[test]
    fn a_stop_before_the_marker_leaves_the_keep_before_whole() {
        let d = kept_before("unnamed");
        prepare(&d, &files(2), &adds()).unwrap();
        finish_together(&d, MARKER).unwrap();
        assert_eq!(held(&d), before());
        write_and_add_together(&d, MARKER, &files(2), &adds()).unwrap();
        assert_eq!(held(&d), after());
        assert!(tidy(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stopped once the marker names the state and the addition: the next opening finishes the keep, whole.
    #[test]
    fn a_stop_once_the_marker_names_them_ends_with_the_keep_whole() {
        let d = kept_before("named");
        mark(&d);
        finish_together(&d, MARKER).unwrap();
        assert_eq!(held(&d), after());
        assert!(tidy(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stopped with the state's files in their places and the addition not laid: the next opening lays it.
    #[test]
    fn a_stop_before_the_addition_is_laid_ends_with_the_keep_whole() {
        let d = kept_before("unlaid");
        mark(&d);
        renamed(&d);
        finish_together(&d, MARKER).unwrap();
        assert_eq!(held(&d), after());
        assert!(tidy(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stopped with the addition laid and synced, its temporary and the marker still there: laid again, it is there once.
    #[test]
    fn a_stop_after_the_append_ends_with_the_addition_once() {
        let d = kept_before("laid");
        mark(&d);
        renamed(&d);
        let mut f = cut(&under(&d, CARD), AT).unwrap();
        f.seek(io::SeekFrom::Start(AT)).unwrap();
        f.write_all(&NEW).unwrap();
        f.sync_all().unwrap();
        drop(f);
        finish_together(&d, MARKER).unwrap();
        assert_eq!(held(&d), after());
        assert!(tidy(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A lay stopped twice: once half written, then, in the next opening's finish, after the cut and before the write.
    /// The opening after that ends with the keep whole and the addition once.
    #[test]
    fn a_lay_stopped_twice_ends_with_the_addition_once() {
        let d = kept_before("twice");
        let card = under(&d, CARD);
        mark(&d);
        renamed(&d);
        let mut f = cut(&card, AT).unwrap();
        f.seek(io::SeekFrom::Start(AT)).unwrap();
        f.write_all(&NEW[..2]).unwrap();
        drop(f);
        // the next opening: the renames are done, the file cut, and it stops again
        drop(cut(&card, AT).unwrap());
        assert_eq!(std::fs::read(&card).unwrap(), [7; 16]);
        finish_together(&d, MARKER).unwrap();
        assert_eq!(held(&d), after());
        assert!(tidy(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An addition made for another file than the one there refuses the keep: every file as it was, no temporary left;
    /// and a file both written whole and added to is refused so too.
    #[test]
    fn an_addition_for_another_file_refuses_the_whole_keep() {
        let d = kept_before("other");
        let other = [Added {
            before: &[8; 8],
            ..adds()[0]
        }];
        let e = write_and_add_together(&d, MARKER, &files(2), &other).unwrap_err();
        assert_eq!(
            (e.step, e.error.kind()),
            (AtomicStep::Write, io::ErrorKind::InvalidData)
        );
        assert_eq!(held(&d), before());
        assert!(tidy(&d));
        let past = [Added { at: 40, ..adds()[0] }];
        assert!(write_and_add_together(&d, MARKER, &files(2), &past).is_err());
        let mut both = files(2);
        both.push((CARD.to_owned(), vec![0; 3]));
        assert!(write_and_add_together(&d, MARKER, &both, &adds()).is_err());
        assert_eq!(held(&d), before());
        assert!(tidy(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A marker that names an addition outside the folder, or one it cannot read, lays nothing there.
    #[test]
    fn a_marker_s_addition_outside_the_folder_is_passed_over() {
        let d = kept_before("outside");
        let sub = d.join("media");
        std::fs::write(d.join("out.bin"), [1; 4]).unwrap();
        std::fs::write(d.join("out.bin.add.tmp"), [5; 4]).unwrap();
        std::fs::write(sub.join(MARKER), "+0 ../out.bin\n+x a.mmc\n+3\n").unwrap();
        finish_together(&sub, MARKER).unwrap();
        assert_eq!(std::fs::read(d.join("out.bin")).unwrap(), [1; 4]);
        assert!(!sub.join(MARKER).exists());
        assert_eq!(held(&d), before());
        let _ = std::fs::remove_dir_all(&d);
    }
}
