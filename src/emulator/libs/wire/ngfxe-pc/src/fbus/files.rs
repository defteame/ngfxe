// SPDX-License-Identifier: MPL-2.0

//! The phone's own files over the cable: one read whole, files deleted, or a folder with all that is in it, and a folder
//! made. Each is named by where it is and by what it was when the person chose it ([`FileRef`]), and nothing is done to a
//! file that is another now: the phone gives a deleted file's number to the next one made, and asks nobody before it
//! deletes.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use serde::Serialize;

use ngfxe_media::personal::When;
pub use ngfxe_phonet::fs::FOLDER;
use ngfxe_phonet::fs::{self, Answer, PN_FILE};

use super::{Error, Link};

/// How long the phone may take over a request: a delete in a large folder is the longest.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The largest file the phone is asked to sum before it is deleted, bytes. The phone sums a file in one go, its file
/// system's task busy all along, and its own watchdog resets it once one task has run 12 s on end: the 6230 summed a
/// 6.4 MB MP3 on its card for over 12 s, reset (`MTC:WD … Spinning task … Max run time: 12 s`) and then switched itself
/// off \[C:run\]. A larger file is known by its name, size and time alone \[S\].
pub const SUMMED_AT_MOST: u32 = 1 << 20;

/// Where a file is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum At {
    /// In the file system by number, by its object id.
    Id(u32),
    /// In the one by path (the 3220's Gallery), by its whole path.
    Path(String),
}

impl At {
    /// The file `name` in the folder `folder`, its names from the top, in the file system by path.
    #[must_use]
    pub fn path(folder: &[&str], name: &str) -> At {
        At::Path(fs::path(folder, name))
    }

    /// The file `name` in the folder `folder` of the memory card, its names from the card's top.
    #[must_use]
    pub fn on_card(folder: &[&str], name: &str) -> At {
        At::Path(fs::path_on(fs::CARD_DRIVE, folder, name))
    }
}

impl fmt::Display for At {
    /// By its number, or as a file by path: a name may be a person's, and no log holds one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            At::Id(id) => write!(f, "file {id:#010x}"),
            At::Path(_) => f.write_str("a file by path"),
        }
    }
}

/// A file as it was when it was chosen, or made. A field that is `None` was not known and is not compared; but a file with
/// no CRC is deleted only while it is empty, since nothing else tells what is in it. One of more than [`SUMMED_AT_MOST`]
/// bytes is deleted by its size and the rest, its CRC not asked for. A folder is one too, to be deleted,
/// never read: an empty one by `store_type` [`FOLDER`], another by the files and folders it [holds](FileRef::holds).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileRef {
    /// Where it is.
    pub at: At,
    /// Its name.
    pub name: String,
    /// The folder's object id; by path there is none.
    pub parent: Option<u32>,
    /// The type its store gives it; by path there is none, but for a folder [`FOLDER`].
    pub store_type: Option<u32>,
    /// The size its entry records (0 for a camera's photo).
    pub size: Option<u32>,
    /// When it was made, where its entry says.
    pub time: Option<When>,
    /// Its data's CRC (`ngfxe_phonet::fs::fs_crc16`); `None` for one with no data.
    pub crc: Option<u16>,
    /// Every file and folder in a folder, which go with it, the files in this order: all of it is compared before the first
    /// one is deleted, and one that is not among these keeps the whole folder.
    pub holds: Vec<FileRef>,
}

/// What came of one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum FileDone {
    /// Deleted.
    Deleted,
    /// It is not there any more.
    Gone,
    /// Another file is there now: left as it is.
    Changed,
    /// The phone refused, with its result.
    Refused(u8),
    /// Some of a folder's files are deleted; the phone refused the next, with its result.
    Part(u8),
}

/// What became of the files a person deleted, in their order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Deleted {
    /// One a file.
    pub files: Vec<FileDone>,
}

/// A file read whole.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub enum FileRead {
    /// Its bytes, as the phone's own CRC says they are.
    Whole(Vec<u8>),
    /// It is not there any more.
    Gone,
    /// Another file is there now.
    Changed,
    /// The phone refused, with its result.
    Refused(u8),
    /// It changed while it was read, twice over.
    Unsteady,
    /// It is larger than the caller takes.
    TooLarge(u64),
}

impl fmt::Debug for FileRead {
    /// Its size, never its bytes: the jobs' outcomes go to the phone's log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileRead::Whole(b) => write!(f, "Whole({} bytes)", b.len()),
            FileRead::Gone => f.write_str("Gone"),
            FileRead::Changed => f.write_str("Changed"),
            FileRead::Refused(r) => write!(f, "Refused({r:#04x})"),
            FileRead::Unsteady => f.write_str("Unsteady"),
            FileRead::TooLarge(n) => write!(f, "TooLarge({n})"),
        }
    }
}

/// What came of a folder to be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum FolderDone {
    /// Made.
    Made,
    /// There is a file or a folder of that name.
    Taken,
    /// The folder it was to go into is not there any more, or another is.
    Gone,
    /// The phone refused, with its result.
    Refused(u8),
}

/// The result of a folder made by number whose name is taken there.
const TAKEN: u8 = 0x0A;
/// The result of a delete by number of a folder the phone keeps, or of one that is not empty.
const KEPT: u8 = 0x11;
/// The most entries of a folder that are taken: a listing that never ends is no folder's.
const ENTRIES: usize = 10_000;

/// The file system's answer to `payload`.
async fn ask(link: &mut Link, payload: &[u8]) -> Result<Answer, Error> {
    let want = payload.get(3).copied().unwrap_or_default().wrapping_add(1);
    let ids = [want, fs::REFUSED];
    let m = link.request_within(PN_FILE, payload, None, Some(&ids), TIMEOUT).await?;
    fs::answer(&m.payload).ok_or_else(|| Error::Malformed(format!("the file system's answer {want:#04x}")))
}

/// What is at a [`FileRef`]'s place now.
enum There {
    Same,
    Gone,
    Changed,
    Refused(u8),
}

/// Compares what is at `f`'s place with `f`, data and all: the CRC is the phone's own, asked for in the same session. To
/// `delete` it, one with no CRC must be empty.
async fn check(link: &mut Link, f: &FileRef, delete: bool) -> Result<There, Error> {
    let same = |known: Option<u32>, now: u32| known.is_none_or(|k| k == now);
    match &f.at {
        At::Id(id) => match ask(link, &fs::details(*id)).await? {
            Answer::Details {
                result: 1,
                name,
                fs_type,
                size,
                time,
                parent,
                ..
            } => {
                let is = name == f.name
                    && fs_type != FOLDER
                    && same(f.store_type, fs_type)
                    && same(f.parent, parent)
                    && same(f.size, size)
                    && (f.time.is_none() || f.time == time);
                if !is {
                    return Ok(There::Changed);
                }
                let Some(crc) = f.crc else {
                    if !delete {
                        return Ok(There::Same);
                    }
                    // the size an entry records is none of a photo's: whether anything is there, the phone says
                    return Ok(match ask(link, &fs::read(*id, 0, 1)).await? {
                        Answer::Read {
                            result: fs::PAST_END, ..
                        } => There::Same,
                        Answer::Read { result: 1, data } if data.is_empty() => There::Same,
                        Answer::Read { result: 1, .. } => There::Changed,
                        a => There::Refused(result(&a)),
                    });
                };
                if too_large(f) {
                    return Ok(There::Same);
                }
                match ask(link, &fs::crc(*id)).await? {
                    Answer::Crc { result: 1, crc: now } if now == crc => Ok(There::Same),
                    Answer::Crc { result: 1, .. } => Ok(There::Changed),
                    a => Ok(There::Refused(result(&a))),
                }
            }
            Answer::Details {
                result: fs::NO_OBJECT, ..
            } => Ok(There::Gone),
            a => Ok(There::Refused(result(&a))),
        },
        At::Path(path) => match ask(link, &fs::list(path)).await? {
            Answer::Listed {
                result: 0,
                size,
                time,
                name,
                folder: false,
                ..
            } => {
                let is = name == f.name && same(f.size, size) && (f.time.is_none() || f.time == time);
                if !is {
                    return Ok(There::Changed);
                }
                let Some(crc) = f.crc else {
                    // by path an entry's size is its data's
                    return Ok(if delete && size > 0 {
                        There::Changed
                    } else {
                        There::Same
                    });
                };
                if too_large(f) {
                    return Ok(There::Same);
                }
                let handle = match ask(link, &fs::open_read(path)).await? {
                    Answer::Opened { result: 0, handle } => handle,
                    a => return Ok(There::Refused(result(&a))),
                };
                let now = ask(link, &fs::path_crc(handle)).await?;
                let _ = ask(link, &fs::close(handle)).await?;
                match now {
                    Answer::Crc { result: 1, crc: now } if now == crc => Ok(There::Same),
                    Answer::Crc { result: 1, .. } => Ok(There::Changed),
                    a => Ok(There::Refused(result(&a))),
                }
            }
            Answer::Listed { result: 0, .. } => Ok(There::Changed),
            // an entry, or the folder it was in, that is not there
            Answer::Listed {
                result: fs::NONE | 0x06,
                ..
            } => Ok(There::Gone),
            a => Ok(There::Refused(result(&a))),
        },
    }
}

/// Whether `f` is larger than the phone is asked to sum ([`SUMMED_AT_MOST`]): its size, compared already, says it is.
fn too_large(f: &FileRef) -> bool {
    f.size.is_some_and(|n| n > SUMMED_AT_MOST)
}

/// An answer's result, for a refusal.
fn result(a: &Answer) -> u8 {
    match a {
        Answer::Made { result, .. }
        | Answer::Written { result }
        | Answer::Free { result, .. }
        | Answer::Crc { result, .. }
        | Answer::Details { result, .. }
        | Answer::Listed { result, .. }
        | Answer::Read { result, .. }
        | Answer::Removed { result }
        | Answer::Opened { result, .. }
        | Answer::Path { result, .. } => *result,
        Answer::Other(m) => *m,
    }
}

/// Asks the phone to delete `f`, a folder once it is empty: its result where it refused.
async fn remove(link: &mut Link, f: &FileRef) -> Result<Option<u8>, Error> {
    let (a, done) = match &f.at {
        At::Id(id) => (ask(link, &fs::remove(*id)).await?, 1),
        At::Path(path) if is_folder(f) => (ask(link, &fs::path_remove_folder(path)).await?, 0),
        At::Path(path) => (ask(link, &fs::path_remove(path)).await?, 0),
    };
    let r = result(&a);
    let deleted = r == done && matches!(a, Answer::Removed { .. } | Answer::Path { .. });
    Ok((!deleted).then_some(r))
}

/// Whether `f` is a folder.
fn is_folder(f: &FileRef) -> bool {
    f.store_type == Some(FOLDER) || !f.holds.is_empty()
}

/// What a folder holds now: by number, or by the names there and whether each is a folder.
enum Holds {
    Ids(Vec<u32>),
    Names(Vec<(String, bool)>),
}

impl Holds {
    fn count(&self) -> usize {
        match self {
            Holds::Ids(ids) => ids.len(),
            Holds::Names(names) => names.len(),
        }
    }

    /// Whether `f` is among them.
    fn has(&self, f: &FileRef) -> bool {
        match (self, &f.at) {
            (Holds::Ids(ids), At::Id(id)) => ids.contains(id),
            (Holds::Names(names), At::Path(_)) => {
                names.iter().any(|(n, folder)| *n == f.name && *folder == is_folder(f))
            }
            _ => false,
        }
    }
}

/// What is at a folder's place now.
enum FolderNow {
    /// That folder; `own`: one the phone made for itself.
    There {
        own: bool,
        holds: Holds,
    },
    Gone,
    Changed,
    Refused(u8),
}

/// Looks at the folder `f`: whether it is the one that was chosen, and what is in it.
async fn look(link: &mut Link, f: &FileRef) -> Result<FolderNow, Error> {
    let path = match &f.at {
        At::Id(id) => {
            return Ok(match ask(link, &fs::details(*id)).await? {
                Answer::Details {
                    result: 1,
                    name,
                    fs_type: FOLDER,
                    time,
                    parent,
                    children,
                    own,
                    ..
                } if name == f.name && f.parent.is_none_or(|p| p == parent) && (f.time.is_none() || f.time == time) => {
                    FolderNow::There {
                        own,
                        holds: Holds::Ids(children),
                    }
                }
                Answer::Details { result: 1, .. } => FolderNow::Changed,
                Answer::Details {
                    result: fs::NO_OBJECT, ..
                } => FolderNow::Gone,
                a => FolderNow::Refused(result(&a)),
            });
        }
        At::Path(path) => path,
    };
    // a drive's top is there, and has no entry
    let own = !f.name.is_empty()
        && match ask(link, &fs::list(path)).await? {
            Answer::Listed {
                result: 0,
                name,
                folder: true,
                own,
                ..
            } if name == f.name => own,
            Answer::Listed { result: 0, .. } => return Ok(FolderNow::Changed),
            Answer::Listed {
                result: fs::NONE | 0x06,
                ..
            } => return Ok(FolderNow::Gone),
            a => return Ok(FolderNow::Refused(result(&a))),
        };
    let mut names = Vec::new();
    let mut a = ask(link, &fs::list_in(path)).await?;
    loop {
        match a {
            Answer::Listed { result: fs::NONE, .. } => break,
            Answer::Listed {
                result: r @ (0 | fs::MORE),
                name,
                folder,
                ..
            } => {
                names.push((name, folder));
                if r == 0 {
                    break;
                }
            }
            a => return Ok(FolderNow::Refused(result(&a))),
        }
        if names.len() == ENTRIES {
            return Err(Error::Malformed(String::from("a folder's listing with no end")));
        }
        let entry = link.wait(|m| m.typ == PN_FILE && m.msgid() == Some(fs::LIST + 1), TIMEOUT);
        let entry = entry
            .await
            .ok_or_else(|| Error::NoAnswer(String::from("the rest of a folder's listing")))?;
        a = fs::answer(&entry.payload)
            .ok_or_else(|| Error::Malformed(String::from("an entry of a folder's listing")))?;
    }
    Ok(FolderNow::There {
        own,
        holds: Holds::Names(names),
    })
}

/// Deletes the folder `f` with the files and folders it holds, all of it compared first. One of them that is gone already
/// was deleted by a try that did not get to its end: what is left goes. A folder the phone made for itself stays, and
/// with it all the rest.
async fn delete_folder(link: &mut Link, f: &FileRef) -> Result<FileDone, Error> {
    // the folders from the outermost, and the files in them
    let (mut folders, mut files) = (Vec::from([f]), Vec::new());
    let mut looked = 0;
    while let Some(&d) = folders.get(looked) {
        let now = match look(link, d).await? {
            FolderNow::There { own: false, holds } => holds,
            FolderNow::There { own: true, .. } => return Ok(FileDone::Refused(KEPT)),
            FolderNow::Gone if looked == 0 => return Ok(FileDone::Gone),
            FolderNow::Gone | FolderNow::Changed => return Ok(FileDone::Changed),
            FolderNow::Refused(r) => return Ok(FileDone::Refused(r)),
        };
        let left: Vec<&FileRef> = d.holds.iter().filter(|h| now.has(h)).collect();
        if left.len() != now.count() {
            return Ok(FileDone::Changed);
        }
        let (inner, theirs): (Vec<_>, Vec<_>) = left.into_iter().partition(|h| is_folder(h));
        folders.extend(inner);
        files.extend(theirs);
        looked += 1;
    }
    for f in &files {
        match check(link, f, true).await? {
            There::Same => {}
            There::Gone | There::Changed => return Ok(FileDone::Changed),
            There::Refused(r) => return Ok(FileDone::Refused(r)),
        }
    }
    for (k, f) in files.iter().chain(folders.iter().rev()).enumerate() {
        if let Some(r) = remove(link, f).await? {
            return Ok(if k == 0 {
                FileDone::Refused(r)
            } else {
                FileDone::Part(r)
            });
        }
    }
    Ok(FileDone::Deleted)
}

/// Makes the folder `name` in `into`, where that is still the folder that was chosen.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone stopped answering.
pub async fn make_folder(link: &mut Link, into: &FileRef, name: &str) -> Result<FolderDone, Error> {
    match look(link, into).await? {
        FolderNow::There { .. } => {}
        FolderNow::Gone | FolderNow::Changed => return Ok(FolderDone::Gone),
        FolderNow::Refused(r) => return Ok(FolderDone::Refused(r)),
    }
    let (a, done) = match &into.at {
        At::Id(id) => (ask(link, &fs::make_folder(*id, name)).await?, 1),
        At::Path(path) => {
            let path = format!("{path}\\{name}");
            if matches!(ask(link, &fs::list(&path)).await?, Answer::Listed { result: 0, .. }) {
                return Ok(FolderDone::Taken);
            }
            (ask(link, &fs::path_make_folder(&path)).await?, 0)
        }
    };
    Ok(match a {
        Answer::Made { result: TAKEN, .. } => FolderDone::Taken,
        Answer::Made { .. } | Answer::Path { .. } if result(&a) == done => FolderDone::Made,
        a => FolderDone::Refused(result(&a)),
    })
}

/// Deletes `files`, each only while it is the file that was chosen, and counts them as it goes.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone stopped answering: the files before are deleted.
pub async fn delete(link: &mut Link, files: &[FileRef]) -> Result<Deleted, Error> {
    let mut out = Vec::new();
    for (k, f) in files.iter().enumerate() {
        link.io()
            .note(&format!("delete {} ({} of {})", f.at, k + 1, files.len()));
        out.push(if is_folder(f) {
            delete_folder(link, f).await?
        } else {
            match check(link, f, true).await? {
                There::Gone => FileDone::Gone,
                There::Changed => FileDone::Changed,
                There::Refused(r) => FileDone::Refused(r),
                There::Same => remove(link, f).await?.map_or(FileDone::Deleted, FileDone::Refused),
            }
        });
        link.io().counted((k + 1) as u64, files.len() as u64);
    }
    Ok(Deleted { files: out })
}

/// Reads `f` whole, up to `limit` bytes, where it is still the file that was chosen. What was read is held against the
/// phone's CRC of the file afterwards: a file the phone writes meanwhile is read once more.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone stopped answering.
pub async fn read(link: &mut Link, f: &FileRef, limit: usize) -> Result<FileRead, Error> {
    read_told(link, f, limit, true).await
}

/// [`read`], its bytes told as progress only where `told`: a contact's picture is a part of something else.
pub(super) async fn read_told(link: &mut Link, f: &FileRef, limit: usize, told: bool) -> Result<FileRead, Error> {
    match check(link, f, false).await? {
        There::Same => {}
        There::Gone => return Ok(FileRead::Gone),
        There::Changed => return Ok(FileRead::Changed),
        There::Refused(r) => return Ok(FileRead::Refused(r)),
    }
    for _ in 0..2 {
        let (got, crc) = match &f.at {
            At::Id(id) => {
                let got = pieces(link, f, limit, (1, fs::PAST_END, told), |at, n| fs::read(*id, at, n)).await?;
                (got, ask(link, &fs::crc(*id)).await?)
            }
            At::Path(path) => {
                let handle = match ask(link, &fs::open_read(path)).await? {
                    Answer::Opened { result: 0, handle } => handle,
                    a => return Ok(FileRead::Refused(result(&a))),
                };
                let got = pieces(link, f, limit, (0, fs::PATH_PAST_END, told), |at, n| {
                    fs::path_read(handle, at, n)
                })
                .await?;
                let crc = ask(link, &fs::path_crc(handle)).await?;
                let _ = ask(link, &fs::close(handle)).await?;
                (got, crc)
            }
        };
        match (got, crc) {
            (Ok(data), Answer::Crc { result: 1, crc }) => {
                if fs::fs_crc16(&data) == crc {
                    return Ok(FileRead::Whole(data));
                }
            }
            (Ok(_), a) => return Ok(FileRead::Refused(result(&a))),
            (Err(stop), _) => return Ok(stop),
        }
    }
    Ok(FileRead::Unsteady)
}

/// The file's bytes piece by piece until one is short, each asked for by `request` (its offset and its length) and
/// answered with the result `done`, or `past` beyond the end; `Err` where it stops before the end.
async fn pieces(
    link: &mut Link,
    f: &FileRef,
    limit: usize,
    (done, past, told): (u8, u8, bool),
    request: impl Fn(u32, u16) -> Vec<u8>,
) -> Result<Result<Vec<u8>, FileRead>, Error> {
    let mut data = Vec::new();
    loop {
        let at = data.len() as u32;
        match ask(link, &request(at, fs::PIECE)).await? {
            Answer::Read { result, .. } if result == past => return Ok(Ok(data)),
            Answer::Read { result, data: piece } if result == done => {
                data.extend_from_slice(&piece);
                if data.len() > limit {
                    return Ok(Err(FileRead::TooLarge(data.len() as u64)));
                }
                if told {
                    // a photo's entry records no size: what came is all that is known
                    let whole = f.size.map_or(0, u64::from).max(data.len() as u64);
                    link.io().progress(data.len() as u64, whole);
                }
                if piece.len() < usize::from(fs::PIECE) {
                    return Ok(Ok(data));
                }
            }
            a => return Ok(Err(FileRead::Refused(result(&a)))),
        }
    }
}
