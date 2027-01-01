// SPDX-License-Identifier: MPL-2.0

//! A batch written to a person's disk. Nothing is ever overwritten: a name already there gets a number
//! (`Image001 (2).jpg`), since every phone names its photos from `Image001.jpg` on. Nothing cut short is ever under a name
//! of its own: each file, and a zip, is written whole under a name that is only ngfxe's (`Part`) and then takes the free
//! name. What a save that was ended left under such a name is taken away at the next one into the same folder. A file keeps
//! the date the phone gave it. On Windows a file that came from someone else's phone instance, and a JAR and a web page always, is
//! marked as from the internet, as a browser marks a download, so Windows asks before it runs or trusts one.

use std::fs::{File, FileTimes, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ngfxe_app_proto::protocol::{FilesSaved, LeftOut};
use ngfxe_media::Kind;

use crate::batch::{Batch, Item, Next};
use crate::reader::{Reader, time_text};
use crate::zip::ZipOut;
use ngfxe_fw_media::PhoneTime;

/// How many numbers are tried for a free name.
const TRIES: u32 = 10_000;

/// Where a batch goes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum To {
    /// One file, at this path.
    File(PathBuf),
    /// Each file into this folder.
    Folder(PathBuf),
    /// A new folder of the batch's own name in this one.
    NewFolder(PathBuf),
    /// One zip, at this path.
    Zip(PathBuf),
}

/// `path` with `n` in its name, before its extension where it has one (`a (2).jpg`; a folder's whole name is its stem).
fn numbered(path: &Path, n: u32, folder: bool) -> PathBuf {
    if n < 2 {
        return path.to_owned();
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = match name.rsplit_once('.') {
        Some((stem, ext)) if !folder && !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    };
    path.with_file_name(name)
}

/// The first free name of `path`, with a number where it needs one, that `take` takes: `take` refuses one already there.
fn free(path: &Path, folder: bool, take: impl Fn(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    for n in 1..TRIES {
        let p = numbered(path, n, folder);
        match take(&p) {
            Ok(()) => return Ok(p),
            // a folder where the file would go is refused as a permission on Windows
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists || p.exists() => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name is left there",
    ))
}

/// What a file being written is called: [`PART`], sixteen hexadecimal digits, [`PART_EXT`].
const PART: &str = ".ngfxe-saving-";
const PART_EXT: &str = ".part";

/// How long a file under such a name was not written to before it is an ended save's: a save waits for the phone a minute
/// and a half at most.
const LEFT: Duration = Duration::from_secs(600);

/// Whether `name` is one only a save here makes.
fn is_part(name: &str) -> bool {
    name.strip_prefix(PART)
        .and_then(|n| n.strip_suffix(PART_EXT))
        .is_some_and(|n| n.len() == 16 && n.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// Takes away what ended saves left in `dir`: files by a name only ngfxe makes, not written to for [`LEFT`].
fn clean(dir: &Path) {
    /// The most names looked at.
    const LOOK: usize = 20_000;
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten().take(LOOK) {
        let ours = e.file_name().to_str().is_some_and(is_part) && e.file_type().is_ok_and(|t| t.is_file());
        let old = || {
            e.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
        };
        if ours && old().is_some_and(|t| t >= LEFT) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// A file being written beside where it will be: taken away when it is dropped before [`Part::keep`].
struct Part {
    at: PathBuf,
    file: Option<File>,
    /// The write the tests refuse, counted down to it: a disk that is full for one file and takes the next.
    #[cfg(test)]
    refuse: Option<u32>,
}

impl Part {
    /// A new one beside `path`.
    fn beside(path: &Path) -> io::Result<Part> {
        let dir = path.parent().unwrap_or(Path::new(""));
        for n in 0..=u32::MAX {
            let at = dir.join(format!("{PART}{:08x}{n:08x}{PART_EXT}", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&at) {
                Ok(f) => {
                    return Ok(Part {
                        at,
                        file: Some(f),
                        #[cfg(test)]
                        refuse: None,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        #[cfg(test)]
        if let Some(n) = self.refuse.as_mut() {
            *n = n.wrapping_sub(1);
            if *n == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
        }
        self.file.as_mut().map_or(Ok(()), |f| f.write_all(bytes))
    }

    /// Whole: it takes the first free name of `path`.
    fn keep(mut self, path: &Path) -> io::Result<PathBuf> {
        if let Some(f) = self.file.take() {
            f.sync_all()?;
        }
        free(path, false, |p| take_name(&self.at, p))
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        drop(self.file.take());
        // gone where it was kept
        let _ = std::fs::remove_file(&self.at);
    }
}

/// The file at `from` is at `to`, where nothing was before: a second name for it, the first one the caller's to take away.
/// Where a disk has no second names (a memory stick), the name is taken with an empty file, which the whole one replaces.
fn take_name(from: &Path, to: &Path) -> io::Result<()> {
    match std::fs::hard_link(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => replace_own(from, to),
    }
}

/// [`take_name`] on a disk without second names.
fn replace_own(from: &Path, to: &Path) -> io::Result<()> {
    drop(OpenOptions::new().write(true).create_new(true).open(to)?);
    std::fs::rename(from, to).inspect_err(|_| {
        let _ = std::fs::remove_file(to);
    })
}

/// Writes `bytes` as a new file at `path` or the first free name beside it, dated `time`; what it became. Until it is whole
/// it is under no name of its own.
///
/// # Errors
/// The host's.
pub fn write_new(path: &Path, bytes: &[u8], time: Option<&PhoneTime>) -> io::Result<PathBuf> {
    let mut part = Part::beside(path)?;
    part.write(bytes)?;
    let p = part.keep(path)?;
    // its date last: a file being written is told from one left behind by when it was last written to
    if let Some(t) = time.filter(|t| time_text(t).is_some())
        && let Some(at) = ngfxe_host::local::instant((t.year, t.month, t.day, t.hour, t.minute, t.second))
        && let Ok(f) = OpenOptions::new().write(true).open(&p)
    {
        let _ = f.set_times(FileTimes::new().set_modified(at));
    }
    Ok(p)
}

/// Marks `path` as from the internet (Windows: the file's `Zone.Identifier` stream); nothing where the file system has no
/// such streams.
fn mark(path: &Path) {
    if cfg!(windows) {
        let mut s = path.as_os_str().to_owned();
        s.push(":Zone.Identifier");
        let stream = OpenOptions::new().write(true).create(true).truncate(true).open(s);
        let _ = stream.and_then(|mut f| f.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n"));
    }
}

/// Whether a file of `kind` is marked whoever's phone it is from.
const fn always_marked(kind: Kind) -> bool {
    matches!(kind, Kind::Jar | Kind::Html | Kind::Wml | Kind::Xml | Kind::Smil)
}

/// A host error in a person's words.
fn words(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::StorageFull if cfg!(target_os = "android") => "there is no room left on this device".to_owned(),
        io::ErrorKind::StorageFull => "the disk is full".to_owned(),
        io::ErrorKind::PermissionDenied => "the folder does not take files".to_owned(),
        io::ErrorKind::NotFound => "the folder is gone".to_owned(),
        _ => e.to_string(),
    }
}

/// What a save does between its files, and while it waits.
pub trait Meanwhile {
    /// The phone's files as they are now.
    fn reader(&self) -> &Reader;
    /// How far `b` is, about ten times a second and when it starts to wait, and what came meanwhile taken; `false`: the
    /// person stopped it.
    fn go_on(&mut self, b: &Batch) -> bool;
    /// The phone's flash read again, in the last [`Meanwhile::go_on`] or waited for until `until`; `false`: it was not.
    fn flash(&mut self, until: Instant) -> bool;
}

/// How long a save waits in all for files the phone is still writing.
pub const WRITING: Duration = Duration::from_secs(90);

/// How often a save says how far it is.
const SAY: Duration = Duration::from_millis(100);

/// Where the files of a batch go as it is written.
enum Sink {
    File(PathBuf),
    Folder(PathBuf),
    Zip(Box<Archive>),
}

/// A zip being written, and where it will be.
struct Archive {
    to: PathBuf,
    part: Part,
    zip: ZipOut,
}

impl Archive {
    /// A file added. What was counted and not written would leave every file after it at the wrong place, so a failure
    /// here is the archive's end.
    fn add(&mut self, path: &str, bytes: &[u8], time: Option<&PhoneTime>) -> Result<(), Refused> {
        let header = self.zip.file(path, bytes, time).map_err(Refused::All)?;
        self.part
            .write(&header)
            .and_then(|()| self.part.write(bytes))
            .map_err(|e| Refused::All(words(&e)))
    }

    /// The whole archive under a name of its own.
    fn end(mut self) -> Result<PathBuf, String> {
        let last = self.zip.finish()?;
        self.part
            .write(&last)
            .and_then(|()| self.part.keep(&self.to))
            .map_err(|e| words(&e))
    }
}

/// Why a file was not written.
enum Refused {
    /// It alone: it is left out, and the rest goes on.
    File(String),
    /// Nothing more can be.
    All(String),
}

/// A file that is in no listing of a phone's files: one the running phone sent to the PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    /// Its name as any computer takes it.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// Writes `files` as a batch's are written, one to its path or each into the folder: what it did. A file that is not
/// written is left out with why, and the rest goes on.
///
/// # Errors
/// The folder is not there and cannot be made, or `to` is for a batch alone, in words.
pub fn save_given(files: Vec<Given>, to: &To) -> Result<FilesSaved, String> {
    let dir = match to {
        To::File(p) => p.parent(),
        To::Folder(d) => {
            std::fs::create_dir_all(d).map_err(|e| format!("Nothing saved: {}", words(&e)))?;
            Some(d.as_path())
        }
        To::NewFolder(_) | To::Zip(_) => return Err("Nothing saved: these files go one by one".to_owned()),
    };
    dir.into_iter().for_each(clean);
    let mut out = FilesSaved::default();
    let mut at = None;
    for f in files {
        let path = match to {
            To::Folder(d) => d.join(&f.name),
            To::File(p) | To::NewFolder(p) | To::Zip(p) => p.clone(),
        };
        match write_new(&path, &f.bytes, None) {
            Ok(p) => {
                if always_marked(f.kind) {
                    mark(&p);
                }
                out.files += 1;
                out.bytes += u64::try_from(f.bytes.len()).unwrap_or(u64::MAX);
                at = Some(p);
            }
            Err(e) => out.left_out.push(LeftOut::new(f.name, words(&e))),
        }
    }
    if let To::Folder(d) = to {
        at = Some(d.clone());
    }
    out.name = at
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    out.path = at.map(|p| p.display().to_string());
    Ok(out)
}

/// Writes `b` to `to`, its files marked as from the internet where `elsewhere`: what it did. The files being written by
/// the phone are waited for, [`WRITING`] at most.
///
/// # Errors
/// Nothing could be written there, or a zip not to its end (then there is none), in words.
pub fn save(b: &mut Batch, to: &To, elsewhere: bool, m: &mut impl Meanwhile) -> Result<FilesSaved, String> {
    let sink = match to {
        To::File(p) => {
            p.parent().into_iter().for_each(clean);
            Sink::File(p.clone())
        }
        To::Folder(d) => {
            std::fs::create_dir_all(d).map_err(|e| format!("Nothing saved: {}", words(&e)))?;
            clean(d);
            Sink::Folder(d.clone())
        }
        To::NewFolder(d) => {
            clean(d);
            let p = free(&d.join(&b.name), true, |p| std::fs::create_dir(p))
                .map_err(|e| format!("Nothing exported: {}", words(&e)))?;
            Sink::Folder(p)
        }
        To::Zip(p) => {
            p.parent().into_iter().for_each(clean);
            Sink::Zip(Box::new(Archive {
                to: p.clone(),
                part: Part::beside(p).map_err(|e| format!("Nothing exported: {}", words(&e)))?,
                zip: ZipOut::new(),
            }))
        }
    };
    write_all(b, sink, elsewhere, m)
}

/// [`save`] into `sink`.
fn write_all(b: &mut Batch, mut sink: Sink, elsewhere: bool, m: &mut impl Meanwhile) -> Result<FilesSaved, String> {
    let until = Instant::now() + WRITING;
    let mut said = Instant::now();
    let mut wrote = None;
    if !m.go_on(b) {
        return Ok(ended(b, sink, wrote, true));
    }
    loop {
        let step = match b.next(m.reader()) {
            Next::File(i, d) => {
                let r = put(&mut sink, &i, &d, elsewhere);
                let len = d.len();
                Some((i, len, r))
            }
            Next::Made(f) => {
                match text_file(&mut sink, &f.path, &f.bytes) {
                    Ok(p) => wrote = wrote.or(p),
                    Err(Refused::File(e)) => b.not_made(&f, &e),
                    Err(Refused::All(e)) => return Err(format!("Nothing exported: {e}")),
                }
                None
            }
            Next::Waiting => {
                if !m.go_on(b) {
                    return Ok(ended(b, sink, wrote, true));
                }
                // a paused phone writes nothing on: only a flash that came already tells more
                let until = if m.reader().paused() { Instant::now() } else { until };
                if !m.flash(until) {
                    b.give_up(m.reader());
                }
                None
            }
            Next::Done => break,
        };
        match step {
            Some((_, _, Ok(p))) => wrote = wrote.or(p),
            Some((i, len, Err(Refused::File(e)))) => b.failed(&i, len, &e),
            Some((_, _, Err(Refused::All(e)))) => return Err(format!("Nothing exported: {e}")),
            None => {}
        }
        if said.elapsed() >= SAY {
            said = Instant::now();
            if !m.go_on(b) {
                return Ok(ended(b, sink, wrote, true));
            }
        }
    }
    let sink = match sink {
        Sink::Zip(a) => {
            let p = a.end().map_err(|e| format!("Nothing exported: {e}"))?;
            if elsewhere {
                mark(&p);
            }
            wrote = Some(p.clone());
            Sink::File(p)
        }
        s => s,
    };
    let _ = m.go_on(b);
    Ok(ended(b, sink, wrote, false))
}

/// A file of the batch into the sink: where it went, a file of its own.
fn put(sink: &mut Sink, i: &Item, d: &[u8], elsewhere: bool) -> Result<Option<PathBuf>, Refused> {
    let path = match sink {
        Sink::File(p) => p.clone(),
        Sink::Folder(dir) => under(dir, &i.path).map_err(Refused::File)?,
        Sink::Zip(a) => return a.add(&i.path, d, i.time.as_ref()).map(|()| None),
    };
    let p = write_new(&path, d, i.time.as_ref()).map_err(|e| Refused::File(words(&e)))?;
    if elsewhere || always_marked(i.kind) {
        mark(&p);
    }
    Ok(Some(p))
}

/// A file of the batch's own into the sink: where it went, as [`put`] says it. A page a browser opens is marked as from
/// the internet, like the phone's own.
fn text_file(sink: &mut Sink, path: &str, text: &[u8]) -> Result<Option<PathBuf>, Refused> {
    let at = match sink {
        Sink::File(p) => p.clone(),
        Sink::Folder(dir) => under(dir, path).map_err(Refused::File)?,
        Sink::Zip(a) => return a.add(path, text, None).map(|()| None),
    };
    let p = write_new(&at, text, None).map_err(|e| Refused::File(words(&e)))?;
    if path.ends_with(".html") {
        mark(&p);
    }
    Ok(Some(p))
}

/// The path of `rel` (`/`-separated safe names) in `dir`, its folders made.
fn under(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = rel.split('/').fold(dir.to_owned(), |p, name| p.join(name));
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| words(&e))?;
    }
    Ok(p)
}

/// The batch's end: what it wrote and where; a zip given up was never there.
fn ended(b: &Batch, sink: Sink, wrote: Option<PathBuf>, cancelled: bool) -> FilesSaved {
    let at = match sink {
        Sink::File(_) => wrote,
        Sink::Folder(d) => Some(d),
        Sink::Zip(_) => None,
    };
    let name = at
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    b.saved(&name, at.map(|p| p.display().to_string()), cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::{About, Chosen};
    use crate::reader::Head;
    use ngfxe_app_proto::protocol::FileGroup;
    use ngfxe_testkit::scratch::TempDir;
    use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
    use std::time::SystemTime;

    /// A phone at rest with three pictures.
    struct Still(Reader);

    impl Still {
        fn new() -> Still {
            let gif = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";
            let files = ["a", "b", "c"].map(|n| FileSpec::new(&format!("Gallery/Graphics/{n}.gif"), 0x2_0005, gif));
            let spec = PhoneSpec {
                files: files.to_vec(),
                ..PhoneSpec::default()
            };
            let mut r = Reader::new("");
            let head = Head {
                whole: true,
                followed: true,
                ..Head::default()
            };
            r.flash(head, phone(&spec).die);
            Still(r)
        }

        fn export(&self) -> Batch {
            let chosen = Chosen {
                groups: vec![FileGroup::Pictures],
                prebuilt: true,
                ..Chosen::default()
            };
            Batch::export(&self.0, "", &chosen, &About::default())
        }
    }

    impl Meanwhile for Still {
        fn reader(&self) -> &Reader {
            &self.0
        }
        fn go_on(&mut self, _: &Batch) -> bool {
            true
        }
        fn flash(&mut self, _: Instant) -> bool {
            false
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .expect("the folder")
            .map(|e| e.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// One write refused, whichever it is, and the next ones taken: no zip, and why.
    #[test]
    fn a_write_a_zip_lost_is_its_end() {
        let dir = TempDir::new("zip-refused").expect("a scratch folder");
        let to = dir.path().join("all.zip");
        let mut m = Still::new();
        // a header and a file for each of the three and the README, then the directory
        for n in 1..=9 {
            let mut part = Part::beside(&to).expect("a file");
            part.refuse = Some(n);
            let zip = ZipOut::new();
            let sink = Sink::Zip(Box::new(Archive {
                to: to.clone(),
                part,
                zip,
            }));
            let r = write_all(&mut m.export(), sink, false, &mut m);
            assert_eq!(r, Err("Nothing exported: the disk is full".to_owned()), "write {n}");
            assert!(names(dir.path()).is_empty(), "write {n}: {:?}", names(dir.path()));
        }
        let r = save(&mut m.export(), &To::Zip(to.clone()), false, &mut m).expect("whole");
        assert_eq!((r.files, names(dir.path())), (3, vec!["all.zip".to_owned()]));
        let all = ngfxe_zip::members(
            &std::fs::read(&to).expect("the zip"),
            &ngfxe_zip::Rules {
                limits: ngfxe_zip::Limits::total(1 << 20),
                names: ngfxe_zip::Names::Strict,
                form: ngfxe_zip::Form::Exact,
            },
        );
        assert_eq!(all.map(|a| a.len()), Ok(4));
    }

    /// Files that came from the running phone go where the person said, each whole, none over one that is there; one that
    /// can't be written doesn't keep the others.
    #[test]
    fn files_from_a_running_phone_go_where_they_are_told() {
        let dir = TempDir::new("given").expect("a scratch folder");
        let given = |name: &str, bytes: &[u8]| Given {
            name: name.to_owned(),
            kind: Kind::VCard,
            bytes: bytes.to_vec(),
        };
        let to = dir.path().join("Iris.vcf");
        for (n, name) in [(1, "Iris.vcf"), (2, "Iris (2).vcf")] {
            let r = save_given(vec![given("other.vcf", b"iris")], &To::File(to.clone())).expect("saved");
            assert_eq!((r.files, r.bytes, r.name.as_str()), (1, 4, name));
            assert_eq!(names(dir.path()).len(), n);
        }
        let into = dir.path().join("cards");
        let files = vec![
            given("a.vcf", b"a"),
            given("a.vcf", b"b"),
            given("no/such/folder.vcf", b"c"),
        ];
        let r = save_given(files, &To::Folder(into.clone())).expect("saved");
        assert_eq!((r.files, r.bytes, r.name.as_str()), (2, 2, "cards"));
        assert_eq!(
            r.left_out.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["no/such/folder.vcf"]
        );
        assert_eq!(
            std::fs::read(into.join("a (2).vcf")).ok().as_deref(),
            Some(b"b".as_slice())
        );
        assert!(save_given(Vec::new(), &To::Zip(to)).is_err());
    }

    /// A process ended as it wrote leaves nothing under a name of the person's, and what it leaves goes at the next save.
    #[test]
    fn what_an_ended_save_leaves_is_known_by_its_name_and_taken_away() {
        let dir = TempDir::new("ended-save").expect("a scratch folder");
        let d = dir.path();
        let to = d.join("a.gif");
        // the process ends as it writes: nothing is cleaned up
        let mut part = std::mem::ManuallyDrop::new(Part::beside(&to).expect("a file"));
        part.write(b"half").expect("written");
        drop(part.file.take());
        let left = part.at.clone();
        assert_eq!(names(d).len(), 1);
        assert!(is_part(&names(d)[0]) && !to.exists(), "{:?}", names(d));
        // names of the same look that a save here never makes, and a folder
        let others = [
            ".ngfxe-saving-0123456789abcde.part",
            ".ngfxe-saving-0123456789abcdeF.part",
            ".ngfxe-saving-0123456789abcdef.part.jpg",
            "ngfxe-saving-0123456789abcdef.part",
        ];
        for n in others {
            assert!(!is_part(n), "{n}");
            write_new(&d.join(n), b"mine", None).expect("a file");
        }
        let folder = d.join(".ngfxe-saving-00000000000000ff.part");
        std::fs::create_dir(&folder).expect("a folder");
        let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let age = |p: &Path| {
            let f = OpenOptions::new().write(true).open(p).expect("a file");
            f.set_times(FileTimes::new().set_modified(long_ago)).expect("dated");
        };
        others.iter().for_each(|n| age(&d.join(n)));
        let mut m = Still::new();
        let ids = vec![m.0.rows()[0].id.clone()];
        let mut once = |to: &To| {
            let mut b = Batch::save(&m.0, "", &ids, None, &About::default());
            save(&mut b, to, false, &mut m).expect("saved")
        };
        // written to a moment ago: another save's, perhaps
        assert_eq!(once(&To::File(to.clone())).name, "a.gif");
        assert!(left.exists());
        age(&left);
        once(&To::Folder(d.to_owned()));
        assert!(!left.exists(), "taken away");
        assert!(
            folder.is_dir() && others.iter().all(|n| d.join(n).exists()),
            "{:?}",
            names(d)
        );
    }

    /// The disk of a memory stick has no second names for a file: the whole file replaces the empty one that took the name,
    /// and nothing else.
    #[test]
    fn a_name_is_taken_without_second_names_too() {
        let dir = TempDir::new("no-links").expect("a scratch folder");
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        write_new(&from, b"whole", None).expect("a file");
        replace_own(&from, &to).expect("taken");
        assert_eq!(
            (std::fs::read(&to).ok().as_deref(), from.exists()),
            (Some(&b"whole"[..]), false)
        );
        write_new(&from, b"another", None).expect("a file");
        for take in [replace_own, take_name] {
            let e = take(&from, &to).expect_err("it is there already");
            assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(&to).ok().as_deref(), Some(&b"whole"[..]));
        }
    }
}
