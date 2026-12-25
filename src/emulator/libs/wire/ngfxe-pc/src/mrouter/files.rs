// SPDX-License-Identifier: MPL-2.0

//! Work on a phone's files ([`crate::files`]) with its file service behind port 3000 (Series 60 1.x and 2.x).
//!
//! **The file service** (`scrfs.cs`) \[C:fw: the 6600's 5.53.0\]. A request is a command, a running number and
//! parameters; an answer is 0x11, that number, the phone's error number (Symbian's, negative, 0 for none) and what was
//! asked for. Numbers are little-endian; a text is its length in octets, two of them, and UTF-16. It does what the
//! phone's file server does with each call: nothing is asked on the phone's screen.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_bytes::endian::{le_u16, le_u32, le_u64};

use super::{Options, Session, Socket, text, visit};
use crate::error::Error;
use crate::files::{Drive, Entry, FileAnswer, FileStep, split};
use crate::io::Line;

/// The file service's library.
const LIBRARY: &str = "SCRFS";
/// The bytes of a file in one request or answer \[S\]; the phone's buffer has room for some more than 20,000
/// \[C:fw\].
const CHUNK: usize = 0x4000;
/// What an answer begins with.
const ANSWER: u16 = 0x11;

/// The service's commands used here.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Command {
    /// Closes what a command opened.
    Close = 0x01,
    OpenFolder = 0x10,
    /// As many of a folder's entries as fit an answer.
    ReadFolder = 0x12,
    /// The kind of each drive from A to Z, 0 for none.
    Drives = 0x13,
    Volume = 0x14,
    OpenFile = 0x16,
    Read = 0x18,
    Write = 0x19,
    Delete = 0x1B,
    Entry = 0x1C,
    Rename = 0x1F,
    /// Makes a folder and those it is in.
    MakeFolders = 0x20,
    RemoveFolder = 0x21,
    /// Makes a new file and opens it.
    Create = 0x29,
    /// The same, in the place of an old one.
    Replace = 0x2A,
}

/// A phone's error numbers (Symbian's).
mod number {
    pub(super) const NOT_FOUND: i32 = -1;
    pub(super) const NOT_SUPPORTED: i32 = -5;
    pub(super) const ALREADY_EXISTS: i32 = -11;
    pub(super) const PATH_NOT_FOUND: i32 = -12;
    pub(super) const IN_USE: i32 = -14;
    pub(super) const NOT_READY: i32 = -18;
    pub(super) const ACCESS_DENIED: i32 = -21;
    pub(super) const LOCKED: i32 = -22;
    pub(super) const END: i32 = -25;
    pub(super) const DISK_FULL: i32 = -26;
    pub(super) const BAD_NAME: i32 = -28;
}

/// What the error number `code` of a refusal ([`FileAnswer::Refused`]) means; empty for one that is not known here.
#[must_use]
pub fn words(code: u32) -> &'static str {
    match code.cast_signed() {
        number::NOT_FOUND => "there is no such file",
        number::NOT_SUPPORTED => "the phone cannot do this",
        number::PATH_NOT_FOUND => "there is no such folder",
        number::NOT_READY => "the drive is not ready",
        number::ACCESS_DENIED => "it cannot be changed",
        number::DISK_FULL => "the phone's memory is full",
        number::BAD_NAME => "the phone takes no such name",
        _ => "",
    }
}

/// Entry attributes: read-only, hidden, system, a folder.
const READ_ONLY: u32 = 0x01;
const HIDDEN: u32 = 0x02;
const SYSTEM: u32 = 0x04;
const FOLDER: u32 = 0x10;
/// The kind of a drive that is a ROM.
const KIND_ROM: u8 = 7;
/// How a file is opened: to read, with others who read; to write, alone.
const TO_READ: u32 = 0x001;
const TO_WRITE: u32 = 0x200;

/// Why a step did not come to its end: the phone's error number at a request, or the line's.
enum Stop {
    Number(&'static str, i32),
    Line(Error),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Stop {
        Stop::Line(e)
    }
}

/// `steps` one after the other with the file service of the phone logged in at `s`. Returns an answer for each; a
/// refusal is one, and the steps behind it are still done.
///
/// # Errors
/// The line's, and a phone without the service: the steps behind are not done.
pub async fn run<L: Line>(s: &mut Session<L>, steps: &[FileStep]) -> Result<Vec<FileAnswer>, Error> {
    let total: u64 = steps.iter().map(written).sum();
    let mut files = Files::open(s, total).await?;
    let mut out = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        out.push(match files.step(step).await {
            Ok(a) => a,
            Err(Stop::Number(what, code)) => refusal(what, step, code),
            Err(Stop::Line(e)) => return Err(e),
        });
        files.before += written(step);
        files.s.io().counted(k as u64 + 1, steps.len() as u64);
    }
    files.s.end(files.socket);
    Ok(out)
}

/// `steps` in a session of their own with the phone that calls on `line`: it logs in within `timeout`, and is logged
/// out after them. `seed` as [`Options::seed`](super::Options::seed).
///
/// # Errors
/// As [`Session::login`]'s and [`run`]'s.
pub async fn on<L: Line>(line: L, seed: u32, steps: &[FileStep], timeout: Duration) -> Result<Vec<FileAnswer>, Error> {
    visit(line, Options { log: None, seed }, timeout, async |s| {
        run(s, steps).await
    })
    .await
}

/// The bytes `step` gives the phone.
fn written(step: &FileStep) -> u64 {
    match step {
        FileStep::Write { data, .. } => data.len() as u64,
        _ => 0,
    }
}

/// The answer to a step that ended with the phone's error number `code` at the request `what`.
fn refusal(what: &'static str, step: &FileStep, code: i32) -> FileAnswer {
    let path = match step {
        FileStep::List { path }
        | FileStep::Read { path, .. }
        | FileStep::Write { path, .. }
        | FileStep::Rename { path, .. }
        | FileStep::MakeFolder { path }
        | FileStep::Delete { path }
        | FileStep::RemoveFolder { path }
        | FileStep::Open { path } => path.as_str(),
        FileStep::Drives | FileStep::Capability => "",
    };
    match code {
        number::ALREADY_EXISTS => FileAnswer::Exists,
        number::IN_USE | number::LOCKED => FileAnswer::InUse,
        _ => FileAnswer::Refused {
            what: format!("{what} '{path}'"),
            code: code.cast_unsigned(),
        },
    }
}

/// The path as the phone's file server takes it.
fn native(path: &str) -> Cow<'_, str> {
    if path.contains('/') {
        Cow::Owned(path.replace('/', "\\"))
    } else {
        Cow::Borrowed(path)
    }
}

/// The folder `path`, as the file server takes one: with a separator at its end.
fn folder(path: &str) -> String {
    let p = native(path);
    let mut p = String::from(p.trim_end_matches('\\'));
    p.push('\\');
    p
}

/// A text as a request has it.
fn put_text(b: &mut Vec<u8>, t: &str) {
    let units: Vec<u16> = t.encode_utf16().collect();
    b.extend_from_slice(&(units.len() as u16 * 2).to_le_bytes());
    b.extend(units.iter().flat_map(|u| u.to_le_bytes()));
}

fn short() -> Stop {
    Stop::Line(Error::Protocol(String::from(
        "the phone's file service sent a short answer",
    )))
}

/// The file service, open.
struct Files<'a, L> {
    s: &'a mut Session<L>,
    socket: Socket,
    /// The running number of the last request.
    number: u16,
    /// The bytes of the steps done, and of all.
    before: u64,
    total: u64,
}

impl<'a, L: Line> Files<'a, L> {
    async fn open(s: &'a mut Session<L>, total: u64) -> Result<Files<'a, L>, Error> {
        let socket = s.library(LIBRARY, "file").await?;
        Ok(Files {
            s,
            socket,
            number: 0,
            before: 0,
            total,
        })
    }

    /// One request, and what the phone answered behind its error number.
    async fn ask(&mut self, c: Command, what: &'static str, parameters: &[u8]) -> Result<Vec<u8>, Stop> {
        self.number = self.number.wrapping_add(1);
        let mut b = Vec::with_capacity(parameters.len() + 8);
        b.extend_from_slice(&(parameters.len() as u32 + 4).to_le_bytes());
        b.extend_from_slice(&(c as u16).to_le_bytes());
        b.extend_from_slice(&self.number.to_le_bytes());
        b.extend_from_slice(parameters);
        self.s.write(self.socket, &b)?;
        let len = self.s.read(self.socket, 4).await?;
        let len = le_u32(&len, 0).ok_or_else(short)? as usize;
        let mut answer = self.s.read(self.socket, len).await?;
        if le_u16(&answer, 0) != Some(ANSWER) || le_u16(&answer, 2) != Some(self.number) {
            return Err(Stop::Line(Error::Protocol(String::from(
                "the phone's file service answered something else",
            ))));
        }
        match le_u32(&answer, 4).ok_or_else(short)?.cast_signed() {
            0 => Ok(answer.split_off(8)),
            e => Err(Stop::Number(what, e)),
        }
    }

    /// A request about one path.
    async fn ask_path(&mut self, c: Command, what: &'static str, path: &str) -> Result<Vec<u8>, Stop> {
        let mut b = Vec::new();
        put_text(&mut b, path);
        self.ask(c, what, &b).await
    }

    /// Opens `path` with a mode or a set of attributes; its number for the requests that follow.
    async fn open_at(&mut self, c: Command, what: &'static str, how: u32, path: &str) -> Result<u32, Stop> {
        let mut b = Vec::from(how.to_le_bytes());
        put_text(&mut b, path);
        let a = self.ask(c, what, &b).await?;
        le_u32(&a, 0).ok_or_else(short)
    }

    async fn close(&mut self, open: u32) -> Result<(), Stop> {
        self.ask(Command::Close, "closing", &open.to_le_bytes()).await?;
        Ok(())
    }

    async fn step(&mut self, step: &FileStep) -> Result<FileAnswer, Stop> {
        Ok(match step {
            FileStep::Drives => FileAnswer::Drives(self.drives().await?),
            FileStep::List { path } => FileAnswer::Entries(self.list(&folder(path)).await?),
            FileStep::Read { path, limit } => self.get(&native(path), *limit).await?,
            FileStep::Write {
                path,
                data,
                make,
                replace,
                modified: _, // this service is told no date
            } => {
                self.put(&native(path), data, *make, *replace).await?;
                FileAnswer::Done
            }
            FileStep::Rename { path, name } => {
                let path = native(path);
                let path = path.trim_end_matches('\\');
                let mut b = Vec::new();
                put_text(&mut b, path);
                put_text(&mut b, &format!("{}{name}", folder(split(path).0)));
                self.ask(Command::Rename, "renaming", &b).await?;
                FileAnswer::Done
            }
            FileStep::MakeFolder { path } => {
                self.make(&folder(path)).await?;
                FileAnswer::Done
            }
            FileStep::Delete { path } => {
                self.ask_path(Command::Delete, "deleting", &native(path)).await?;
                FileAnswer::Done
            }
            FileStep::RemoveFolder { path } => {
                self.ask_path(Command::RemoveFolder, "deleting", &folder(path)).await?;
                FileAnswer::Done
            }
            FileStep::Open { .. } | FileStep::Capability => FileAnswer::NotOffered,
        })
    }

    /// The drives there are. One that does not answer for its volume, as an empty card slot, is left out.
    async fn drives(&mut self) -> Result<Vec<Drive>, Stop> {
        let kinds = self.ask(Command::Drives, "listing the drives", &[]).await?;
        let mut out = Vec::new();
        for (k, &kind) in kinds.iter().take(26).enumerate().filter(|(_, k)| **k != 0) {
            match self.ask(Command::Volume, "a drive", &(k as u32).to_le_bytes()).await {
                Ok(v) => out.push(Drive {
                    path: format!("{}:", char::from(b'A' + k as u8)),
                    name: text_at(&v, 36).filter(|n| !n.is_empty()),
                    size: le_u64(&v, 20),
                    free: le_u64(&v, 28),
                    writable: Some(kind != KIND_ROM),
                }),
                Err(Stop::Number(..)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    async fn list(&mut self, folder: &str) -> Result<Vec<Entry>, Stop> {
        const WHAT: &str = "looking into";
        let all = FOLDER | HIDDEN | SYSTEM;
        let open = self.open_at(Command::OpenFolder, WHAT, all, folder).await?;
        let mut out = Vec::new();
        let end = loop {
            match self.ask(Command::ReadFolder, WHAT, &open.to_le_bytes()).await {
                Ok(b) => match entries(&b) {
                    Some(e) if !e.is_empty() => out.extend(e),
                    _ => break Err(short()),
                },
                Err(Stop::Number(_, number::END)) => break Ok(()),
                Err(e) => break Err(e),
            }
        };
        if !matches!(end, Err(Stop::Line(_))) {
            self.close(open).await?;
        }
        end.map(|()| out)
    }

    /// The bytes of a file of at most `limit`.
    async fn get(&mut self, path: &str, limit: usize) -> Result<FileAnswer, Stop> {
        const WHAT: &str = "reading";
        let e = self.ask_path(Command::Entry, WHAT, path).await?;
        let size = le_u32(&e, 12).ok_or_else(short)? as usize;
        if size > limit {
            return Ok(FileAnswer::TooLarge);
        }
        let open = self.open_at(Command::OpenFile, WHAT, TO_READ, path).await?;
        let mut out: Vec<u8> = Vec::with_capacity(size);
        let mut b = Vec::from(open.to_le_bytes());
        b.extend_from_slice(&(CHUNK as u32).to_le_bytes());
        let end = loop {
            match self.ask(Command::Read, WHAT, &b).await {
                Ok(some) if some.is_empty() => break Ok(FileAnswer::Bytes(Vec::new())),
                Ok(some) => out.extend(some),
                Err(e) => break Err(e),
            }
            if out.len() > limit {
                break Ok(FileAnswer::TooLarge); // it grew
            }
            self.s.io().progress(out.len() as u64, size as u64);
        };
        if !matches!(end, Err(Stop::Line(_))) {
            self.close(open).await?;
        }
        end.map(|a| match a {
            FileAnswer::Bytes(_) => FileAnswer::Bytes(out),
            a => a,
        })
    }

    async fn put(&mut self, path: &str, data: &[u8], make: bool, replace: bool) -> Result<(), Stop> {
        const WHAT: &str = "writing";
        let c = if replace { Command::Replace } else { Command::Create };
        let open = match self.open_at(c, WHAT, TO_WRITE, path).await {
            Err(Stop::Number(_, number::PATH_NOT_FOUND)) if make => {
                self.make(&folder(split(path).0)).await?;
                self.open_at(c, WHAT, TO_WRITE, path).await?
            }
            r => r?,
        };
        let mut result = Ok(());
        let mut done = 0;
        for chunk in data.chunks(CHUNK) {
            let mut b = Vec::from(open.to_le_bytes());
            b.extend_from_slice(chunk);
            result = self.ask(Command::Write, WHAT, &b).await.map(|_| ());
            if result.is_err() {
                break;
            }
            done += chunk.len() as u64;
            self.s.io().progress(self.before + done, self.total);
        }
        if !matches!(result, Err(Stop::Line(_))) {
            self.close(open).await?;
        }
        if let Err(Stop::Number(..)) = result {
            // a part of a file is of no use to anybody
            match self.ask_path(Command::Delete, WHAT, path).await {
                Err(Stop::Line(e)) => return Err(Stop::Line(e)),
                Ok(_) | Err(Stop::Number(..)) => {}
            }
        }
        result
    }

    /// Makes a folder and those it is in; one that is there already is as good.
    async fn make(&mut self, folder: &str) -> Result<(), Stop> {
        match self.ask_path(Command::MakeFolders, "making the folder", folder).await {
            Ok(_) | Err(Stop::Number(_, number::ALREADY_EXISTS)) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// The text at `at` of an answer that has a structure of the phone's as it stands in its memory: a word with its length
/// in characters, and UTF-16.
fn text_at(b: &[u8], at: usize) -> Option<String> {
    let units = (le_u32(b, at)? & 0x0FFF_FFFF) as usize;
    b.get(at + 4..at + 4 + units * 2).map(text)
}

/// The entries in an answer, `None` when it is cut short. Each is, in words of four octets: the length of its short
/// name and that of its type; its attributes, its size, the time of its last change (two words) and the three numbers
/// of its kind; then its name as [`text_at`] reads one, its short name and its type, up to a whole word.
fn entries(b: &[u8]) -> Option<Vec<Entry>> {
    const NAME: usize = 36;
    let mut out = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let e = &b[at..];
        let (short, kind) = (le_u32(e, 0)? as usize, le_u32(e, 4)? as usize);
        let attributes = le_u32(e, 8)?;
        let name = text_at(e, NAME)?;
        let end = NAME + 4 + ((le_u32(e, NAME)? & 0x0FFF_FFFF) as usize * 2).next_multiple_of(4);
        let folder = attributes & FOLDER != 0;
        out.push(Entry {
            name,
            folder,
            size: if folder { None } else { le_u32(e, 12).map(u64::from) },
            modified: le_u64(e, 16).and_then(time),
            permissions: Some(String::from(if attributes & READ_ONLY != 0 { "R" } else { "RWD" })),
        });
        at += end + short.checked_mul(2)?.checked_add(kind)?.checked_next_multiple_of(4)?;
    }
    Some(out)
}

/// The phone's time (microseconds since its year 0, UTC) as an entry has it: `20040921T120000Z`.
fn time(us: u64) -> Option<String> {
    /// 1 January 1970 in seconds of the phone's.
    const UNIX: u64 = 62_168_256_000;
    let s = (us / 1_000_000).checked_sub(UNIX)?;
    let (days, s) = (s / 86_400, s % 86_400);
    // the civil date of a day by eras of 400 years, the year from March (Howard Hinnant)
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    Some(format!(
        "{y:04}{m:02}{:02}T{:02}{:02}{:02}Z",
        doy - (153 * mp + 2) / 5 + 1,
        s / 3_600,
        s / 60 % 60,
        s % 60
    ))
}
