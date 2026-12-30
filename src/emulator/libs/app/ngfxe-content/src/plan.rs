// SPDX-License-Identifier: MPL-2.0

//! From what a person drops to an install plan: the files gathered into content (a JAD paired with its JAR), each
//! content matched with the build's [`ContentCaps`] — its route chosen, its limits kept, a refusal said when
//! the build does not take it — and the route's PC operations listed in order, as data ([`PcOp`]).
//!
//! The operations are as measured \[C\]; [`crate::install`] carries them out as the virtual PC's jobs,
//! [`ngfxe_phonet::fs`]'s bytes for the file-system ones:
//!
//! | Route | Operations |
//! |---|---|
//! | a suite over the cable | check the category's folder (`0x14`), the free bytes (`0x22`); make the suite's folder (`0x04`); write the JAD and the JAR (`0x02`, `0x0C`…, `0x42` against [`PlanFile::fs_crc`]) |
//! | a file over the cable | check the folder, the free bytes; write the file |
//! | a file over the cable by path (the S40 second edition's Gallery) | check the folder (`0x68` of its path: its entry) and that no file has the name (`0x68`: none); make the file (`0x72`), write it (`0x58`…), close it (`0x74`), and check the phone's entry holds its bytes (`0x68`) |
//! | a suite by folder browsing | OBEX CONNECT with the Folder Browsing target; SETPATH down the folder's aliases; SETPATH creating the suite's folder; PUT the JAD, PUT the JAR; DISCONNECT |
//! | a file by folder browsing | CONNECT; SETPATH down the aliases; PUT; DISCONNECT |
//! | a file onto a drive | one operation ([`PcOp::PcSuiteFile`]), its steps told by the phone's answers ([`crate::drive`]) |
//! | an inbox push | CONNECT (no target); PUT with the MIME type; DISCONNECT — then the person's steps on the phone |
//! | a phonebook write | one entry: the name, the first number (the peers' gnokii sequence, at the first free location) |
//!
//! Names are made safe for the phone: its forbidden characters (`"*/:<>?\|` on every build) dropped, control characters
//! dropped, cut to the build's longest name (by path, to what the path's [`phonet::PATH_MAX`] characters leave); a
//! picture or tone named with its format's extension (the file-transfer service types a file by it \[C\], the second
//! edition's Gallery too). A name taken on the phone is refused by the phone (result `0x0A`, OBEX Forbidden): the job
//! says so in [`ngfxe_phonet::fs::fs_result_words`]' terms.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use ngfxe_desc::content::{ContentCaps, ContentKind, FolderCaps, FsFolder, InstallRecipe, Route, Transport};

use crate::audio::{self, Mp3};
use crate::drive::DriveTo;
use crate::midlet::Suite;
use crate::sniff::sniff;
use crate::versit::{self, VCalendar, VCard};
use ngfxe_media::header::{self, Midi, Picture, PictureFormat};
use ngfxe_media::manifest::{Attributes, Grammar};
use ngfxe_media::{Kind, symbian};
use ngfxe_phonet::fs as phonet;
use ngfxe_phonet::fs::fs_crc16;

/// A file as the person handed it over.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Item {
    /// Its name (the last path component is used).
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

impl Item {
    /// An item.
    pub fn new(name: &str, bytes: &[u8]) -> Item {
        Item {
            name: String::from(name),
            bytes: bytes.to_vec(),
        }
    }

    /// The name's last component.
    pub fn file_name(&self) -> &str {
        self.name.rsplit(['/', '\\']).next().unwrap_or(&self.name)
    }
}

/// Content, checked.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Content {
    /// A MIDlet suite.
    Suite(Suite),
    /// A Symbian app: its file's name, its own name where the file gives one, its bytes.
    SymbianApp(String, Option<String>, Vec<u8>),
    /// A picture: its name, its header, its bytes.
    Picture(String, Picture, Vec<u8>),
    /// A MIDI tone.
    Midi(String, Midi, Vec<u8>),
    /// A Nokia ringing tone.
    NokiaTone(String, Vec<u8>),
    /// An AMR recording.
    Amr(String, Vec<u8>),
    /// A vCard.
    VCard(String, VCard, Vec<u8>),
    /// A vCalendar.
    VCalendar(String, VCalendar, Vec<u8>),
    /// An MP3 music file: its name, its first frames, its bytes.
    Mp3(String, Mp3, Vec<u8>),
    /// An AAC music file in ADTS frames.
    Aac(String, Vec<u8>),
    /// A 3GP video clip.
    ThreeGp(String, Vec<u8>),
    /// Any other file: its name, the extension it goes by (its form's where its bytes tell one, else its name's; empty for
    /// none), its bytes. It goes only into a folder a person chose.
    File(String, String, Vec<u8>),
}

impl Content {
    /// Its kind.
    pub fn kind(&self) -> ContentKind {
        match self {
            Content::Suite(_) => ContentKind::MidletSuite,
            Content::SymbianApp(..) => ContentKind::SymbianApp,
            Content::Picture(_, p, _) => match p.format {
                PictureFormat::Jpeg => ContentKind::Jpeg,
                PictureFormat::Gif => ContentKind::Gif,
                PictureFormat::Png => ContentKind::Png,
                PictureFormat::Bmp => ContentKind::Bmp,
                PictureFormat::Wbmp => ContentKind::Wbmp,
            },
            Content::Midi(..) => ContentKind::Midi,
            Content::NokiaTone(..) => ContentKind::NokiaTone,
            Content::Amr(..) => ContentKind::Amr,
            Content::VCard(..) => ContentKind::VCard,
            Content::VCalendar(..) => ContentKind::VCalendar,
            Content::Mp3(..) => ContentKind::Mp3,
            Content::Aac(..) => ContentKind::Aac,
            Content::ThreeGp(..) => ContentKind::ThreeGp,
            Content::File(..) => ContentKind::File,
        }
    }

    /// A kind sent as one file of its own: its name, the extension the phone files it under, its bytes, and whether
    /// the build's file limit is checked for it (not for a card or a calendar entry); `None` for a suite (its JAD and
    /// its JAR).
    fn file(&self) -> Option<(&str, &str, &[u8], bool)> {
        match self {
            Content::Suite(_) => None,
            Content::SymbianApp(n, _, b) => Some((n, "sis", b, true)),
            Content::Picture(n, p, b) => Some((n, p.format.extension(), b, true)),
            Content::Midi(n, _, b) => Some((n, "mid", b, true)),
            Content::NokiaTone(n, b) => Some((n, "nrt", b, true)),
            Content::Amr(n, b) => Some((n, "amr", b, true)),
            Content::VCard(n, _, b) => Some((n, "vcf", b, false)),
            Content::VCalendar(n, _, b) => Some((n, "vcs", b, false)),
            Content::Mp3(n, _, b) => Some((n, "mp3", b, true)),
            Content::Aac(n, b) => Some((n, "aac", b, true)),
            Content::ThreeGp(n, b) => Some((n, "3gp", b, true)),
            Content::File(n, e, b) => Some((n, e, b, true)),
        }
    }

    /// What it is called, for people.
    pub fn title(&self) -> String {
        match self {
            Content::Suite(s) => s.name.clone(),
            Content::SymbianApp(n, own, _) => own.as_ref().unwrap_or(n).clone(),
            Content::Picture(n, ..)
            | Content::Midi(n, ..)
            | Content::NokiaTone(n, ..)
            | Content::Amr(n, ..)
            | Content::VCalendar(n, ..)
            | Content::Mp3(n, ..)
            | Content::Aac(n, ..)
            | Content::ThreeGp(n, ..)
            | Content::File(n, ..) => n.clone(),
            Content::VCard(n, c, _) => {
                if c.name.is_empty() {
                    n.clone()
                } else {
                    c.name.clone()
                }
            }
        }
    }
}

/// Why something will not be installed: what, and why.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal {
    /// What was refused (a file's name, a suite's name).
    pub what: String,
    /// Why, as a sentence a person reads.
    pub why: String,
}

impl Refusal {
    fn new(what: &str, why: impl Into<String>) -> Refusal {
        Refusal {
            what: String::from(what),
            why: why.into(),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.what, self.why)
    }
}

impl core::error::Error for Refusal {}

/// A file stem without its extension.
fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(k) if k > 0 => &name[..k],
        _ => name,
    }
}

/// Gathers the dropped `items` into content: a JAD with the JAR its `MIDlet-Jar-URL` names (else the JAR of its
/// stem, else the only JAR), every other file checked alone. The results come in the items' order (a paired JAD and
/// JAR once, where the JAR was).
pub fn gather(items: &[Item]) -> Vec<Result<Content, Refusal>> {
    gather_from(items).into_iter().map(|(_, r)| r).collect()
}

/// [`gather`], each result with the items it was made of (their indices: a paired JAD's, then its JAR's).
pub fn gather_from(items: &[Item]) -> Vec<(Vec<usize>, Result<Content, Refusal>)> {
    let kinds: Vec<Kind> = items.iter().map(|i| sniff(&i.bytes, i.file_name())).collect();
    let jars: Vec<usize> = (0..items.len()).filter(|&k| kinds[k] == Kind::Jar).collect();
    let jads: Vec<usize> = (0..items.len()).filter(|&k| kinds[k] == Kind::Jad).collect();
    // each JAR's JAD, when one was given
    let mut jad_of: Vec<Option<usize>> = alloc::vec![None; items.len()];
    let mut used = alloc::vec![false; items.len()];
    for &d in &jads {
        let a = Attributes::parse(&items[d].bytes, Grammar::Jad).ok();
        let url = a
            .as_ref()
            .and_then(|a| a.get("MIDlet-Jar-URL"))
            .map(|u| u.rsplit(['/', '\\']).next().unwrap_or(u));
        let by_url = url.and_then(|u| jars.iter().copied().find(|&j| items[j].file_name() == u));
        let by_stem = jars
            .iter()
            .copied()
            .find(|&j| stem(items[j].file_name()) == stem(items[d].file_name()));
        let only = (jars.len() == 1 && jads.len() == 1).then(|| jars[0]);
        if let Some(j) = by_url.or(by_stem).or(only)
            && jad_of[j].is_none()
        {
            jad_of[j] = Some(d);
            used[d] = true;
        }
    }
    let mut out = Vec::new();
    for (k, item) in items.iter().enumerate() {
        let name = item.file_name();
        let from = match (kinds[k], jad_of[k]) {
            (Kind::Jar, Some(d)) => alloc::vec![d, k],
            _ => alloc::vec![k],
        };
        let r = match kinds[k] {
            Kind::Jar => {
                let jad = jad_of[k].map(|d| items[d].bytes.as_slice());
                Suite::check(&item.bytes, jad)
                    .map(Content::Suite)
                    .map_err(|e| Refusal::new(name, e.to_string()))
            }
            Kind::Jad if used[k] => continue,
            Kind::Jad => Err(Refusal::new(
                name,
                "a JAD without its JAR: add the JAR it describes (nothing here downloads it from its MIDlet-Jar-URL)",
            )),
            Kind::Sis => Ok(Content::SymbianApp(
                String::from(name),
                symbian::app_name(&item.bytes),
                item.bytes.clone(),
            )),
            Kind::Jpeg | Kind::Gif | Kind::Png | Kind::Bmp | Kind::Wbmp => header::picture(&item.bytes, name)
                .map(|p| Content::Picture(String::from(name), p, item.bytes.clone()))
                .map_err(|e| Refusal::new(name, e.to_string())),
            Kind::Midi => header::midi(&item.bytes)
                .map(|m| Content::Midi(String::from(name), m, item.bytes.clone()))
                .map_err(|e| Refusal::new(name, e.to_string())),
            Kind::NokiaTone => Ok(Content::NokiaTone(String::from(name), item.bytes.clone())),
            Kind::VCard => versit::vcard(&item.bytes)
                .map(|c| Content::VCard(String::from(name), c, item.bytes.clone()))
                .map_err(|e| Refusal::new(name, e.to_string())),
            Kind::VCalendar => versit::vcalendar(&item.bytes)
                .map(|c| Content::VCalendar(String::from(name), c, item.bytes.clone()))
                .map_err(|e| Refusal::new(name, e.to_string())),
            // narrowband in its file form (RFC 4867 §5); the wideband one no phone here takes
            Kind::Amr if item.bytes.starts_with(b"#!AMR\n") => Ok(Content::Amr(String::from(name), item.bytes.clone())),
            Kind::Amr => Err(Refusal::new(
                name,
                "a wideband AMR recording: no phone here takes one as content",
            )),
            Kind::Mp3 => Ok(match audio::mp3(&item.bytes) {
                Some(m) => Content::Mp3(String::from(name), m, item.bytes.clone()),
                // a tag with no MPEG audio after it
                None => file_of(name, &item.bytes),
            }),
            // AAC in ADTS frames; in an MP4 file (`ftyp` with an audio brand) it is an M4A
            Kind::Aac if audio::adts(&item.bytes) => Ok(Content::Aac(String::from(name), item.bytes.clone())),
            Kind::ThreeGp => Ok(Content::ThreeGp(String::from(name), item.bytes.clone())),
            _ => Ok(file_of(name, &item.bytes)),
        };
        out.push((from, r));
    }
    out
}

/// A file of no kind the phones take as content (`name`, `bytes`): the extension it goes by, its form's where its bytes
/// tell one (an M4A, a WAV, an MP4, a theme), else its name's.
fn file_of(name: &str, bytes: &[u8]) -> Content {
    let ext = match ngfxe_media::sniff(bytes, ngfxe_media::Hint::name(name)).kind {
        Kind::Aac => String::from("m4a"),
        Kind::Wav => String::from("wav"),
        Kind::Mp4 => String::from("mp4"),
        Kind::Theme => String::from("nth"),
        _ => match name.rfind('.') {
            Some(k) if k > 0 => name[k + 1..].to_ascii_lowercase(),
            _ => String::new(),
        },
    };
    Content::File(String::from(name), ext, bytes.to_vec())
}

/// The bytes a second the cable carries to the phone and the phone files, measured: 96,038 bytes of a recording written by
/// path in 8.9 s of the phone's time, the FBUS line's 115,200 bit/s \[C:run: 05.50\].
pub const CABLE_BYTES_PER_S: u64 = 10_400;

/// The phone's time over the cable above which a plan says how long it takes, seconds \[S\].
const SAY_TIME_FROM_S: u64 = 30;

/// What the build says of a file of `ext` it keeps but does not open, as one sentence after its name: its measured
/// words (`doesn't play WAV files.`), else that it does not open files of that extension (the Gallery's question mark).
fn unopened_words(caps: &ContentCaps, ext: &str) -> String {
    match caps.unopened(ext) {
        Some(u) => format!("The {} {}", caps.model(), u.words),
        None if ext.is_empty() => format!("The {} doesn't open this file.", caps.model()),
        None => format!("The {} doesn't open {} files.", caps.model(), ext.to_ascii_uppercase()),
    }
}

/// The note on a file the build keeps but does not open, put into a folder a person chose.
fn kept_unopened_words(caps: &ContentCaps, ext: &str) -> String {
    format!(
        "{} It keeps this one; opening it says \"File format not supported\".",
        unopened_words(caps, ext)
    )
}

/// The note on an MP3 the build stops on: its first frame a tag frame whose header differs from the music's.
fn mp3_first_frame_words(caps: &ContentCaps) -> String {
    format!(
        "The {} stops on this MP3 after a moment, or switches itself off: its first frame, a tag as ffmpeg writes it, \
         differs from the music's. Without that frame (ffmpeg -write_xing 0) it plays.",
        caps.model()
    )
}

/// The note on a file that takes long over the FBUS cable: about how long, in the phone's time.
fn cable_time_words(bytes: u64) -> Option<String> {
    let s = bytes / CABLE_BYTES_PER_S;
    if s <= SAY_TIME_FROM_S {
        return None;
    }
    let minutes = s.div_ceil(60);
    let time = if minutes <= 1 {
        String::from("About a minute")
    } else {
        format!("About {minutes} minutes")
    };
    Some(format!(
        "{time} over the cable (10 KB a second of the phone's time). Quicker: switch the phone off and add it to its \
         memory card."
    ))
}

/// Where a file-system operation puts something.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FsRef {
    /// A folder the build has (its id, from [`ContentCaps::folders`]).
    Folder(u32),
    /// The folder an earlier [`PcOp::FsMakeFolder`] made (its slot).
    Made(u8),
}

/// Which OBEX service a connection is for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ObexTarget {
    /// The phone's inbox: no Target header; the phone shows what arrives.
    Inbox,
    /// Folder browsing: the Target header `F9EC7BC4-953C-11D2-984E-525400DC9E09` (IrOBEX 1.2 §9.1.2).
    FolderBrowsing,
}

/// One PC operation, in the order a plan lists them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PcOp {
    /// `0x14`: the object `id` must be a folder named `name` (the build's predefined folder); else stop.
    FsCheckFolder {
        /// Its id.
        id: u32,
        /// Its name on the phone.
        name: String,
    },
    /// `0x22`: drive 1 must have `bytes` free; else stop ("the phone's memory is full").
    FsNeedSpace {
        /// The bytes the plan writes.
        bytes: u64,
    },
    /// `0x04`: a folder named `name` under `parent`; its id kept in `slot`.
    FsMakeFolder {
        /// Where.
        parent: FsRef,
        /// Its name.
        name: String,
        /// The slot its id is kept in.
        slot: u8,
    },
    /// `0x02` an empty file of `fs_type` named as `file` is, then `0x0C` writes of at most `chunk` bytes at rising
    /// offsets, then `0x42`: the phone's CRC must equal the file's [`PlanFile::fs_crc`].
    FsWriteFile {
        /// Where.
        parent: FsRef,
        /// Which of the plan's files.
        file: usize,
        /// Its file type.
        fs_type: u32,
        /// The largest write.
        chunk: u32,
    },
    /// By path, `0x68`: the entry at `path` must be the folder `name` (the build's predefined folder); else stop.
    FsPathCheckFolder {
        /// The folder's path (`A:\\predefgallery\\predeftones`).
        path: String,
        /// Its name, as its entry gives it.
        name: String,
    },
    /// By path, `0x68`: no entry at `path` — no file has the name (the phone's open would put the new file in its
    /// place, so the plan stops instead and says so).
    FsPathFree {
        /// The file's path.
        path: String,
    },
    /// By path: the file at `path` made (`0x72`), `file`'s bytes written in pieces of at most `chunk` (`0x58`), closed
    /// (`0x74`); then its entry (`0x68`) must hold that many bytes.
    FsPathWriteFile {
        /// The file's path.
        path: String,
        /// Which of the plan's files.
        file: usize,
        /// The largest write.
        chunk: u32,
    },
    /// OBEX CONNECT.
    ObexConnect {
        /// For which service.
        target: ObexTarget,
    },
    /// OBEX SETPATH: down into `name`, making it when `create`.
    ObexSetPath {
        /// The folder (an alias of the phone's, or a new folder's name).
        name: String,
        /// Make it when it is not there.
        create: bool,
    },
    /// One of the plan's files put on a drive of the phone's by PC Suite's service ([`crate::drive`]).
    PcSuiteFile {
        /// Where.
        to: DriveTo,
        /// Which file.
        file: usize,
        /// The phone opens it there.
        open: bool,
        /// Opened, it stays there until the PC deletes it.
        stays: bool,
    },
    /// OBEX PUT of one of the plan's files: its name, its Length, its bytes; a Type header when `mime` is given.
    ObexPut {
        /// Which file.
        file: usize,
        /// The Type header.
        mime: Option<String>,
    },
    /// OBEX DISCONNECT.
    ObexDisconnect,
    /// One phonebook entry in the phone's memory: a name and a number, at the first free location.
    PhonebookWrite {
        /// The name.
        name: String,
        /// The number.
        number: String,
    },
}

impl PcOp {
    /// A check that writes nothing (a folder's name, the free space, a free name): the installer sends a run of them as
    /// one job.
    #[must_use]
    pub const fn is_check(&self) -> bool {
        matches!(
            self,
            PcOp::FsCheckFolder { .. }
                | PcOp::FsNeedSpace { .. }
                | PcOp::FsPathCheckFolder { .. }
                | PcOp::FsPathFree { .. }
        )
    }
}

/// A file a plan sends.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PlanFile {
    /// Its name on the phone.
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// The phone's CRC of the bytes ([`ngfxe_phonet::fs::fs_crc16`]): what `0x42` answers once they are written.
    pub fs_crc: u16,
}

impl PlanFile {
    fn new(name: String, bytes: Vec<u8>) -> PlanFile {
        let fs_crc = fs_crc16(&bytes);
        PlanFile { name, bytes, fs_crc }
    }
}

/// How one content goes to one build.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct InstallPlan {
    /// What is installed, for people.
    pub title: String,
    /// Its kind.
    pub kind: ContentKind,
    /// The transport.
    pub transport: Transport,
    /// The recipe the build's route gives.
    pub recipe: InstallRecipe,
    /// The files sent.
    pub files: Vec<PlanFile>,
    /// The operations, in order.
    pub ops: Vec<PcOp>,
    /// What the person does first (turn infrared on).
    pub before: Vec<&'static str>,
    /// What the phone will ask the person.
    pub after: Vec<&'static str>,
    /// Where it lands, in the phone's words; a file that goes by its kind may land on the memory card instead
    /// ([`crate::Install::lands`]).
    pub lands: String,
    /// What the content asks that the phone may not give.
    pub warnings: Vec<String>,
    /// About how long a large file takes over the FBUS cable, and what is quicker. Not over the USB cable in its place.
    pub slow: Option<String>,
}

impl InstallPlan {
    /// The bytes the plan sends.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes.len() as u64).sum()
    }
}

/// A folder of the phone's a person put files into.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PutInto {
    /// Its id in the file system's drive 1; `None` where the messages by path reach it alone.
    pub id: Option<u32>,
    /// Its path: the names from the top, its own the last, as the phone has them.
    pub path: Vec<String>,
    /// The same for a person.
    pub words: String,
    /// It is on the memory card, its path from the card's top.
    pub card: bool,
}

/// How a plan is made: which transports are there, the file system's largest write, and where a file goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options<'a> {
    /// The transports a route may use (the frontend's links).
    pub transports: &'a [Transport],
    /// The largest file-system write (the recipes stay under the build's measured largest).
    pub chunk: u32,
    /// The folder a file written over the cable goes into; `None`: the build's own for its kind. A suite, a card and a
    /// calendar entry go where the phone keeps those whatever this says ([`goes_into`]).
    pub into: Option<&'a PutInto>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options {
            transports: &[Transport::Fbus, Transport::Irda, Transport::Bluetooth],
            chunk: 4096,
            into: None,
        }
    }
}

/// Whether a route's file goes into a folder a person chose ([`Options::into`]).
#[must_use]
pub const fn goes_into(recipe: &InstallRecipe) -> bool {
    matches!(
        recipe,
        InstallRecipe::FsFile { .. }
            | InstallRecipe::FsPathFile { .. }
            | InstallRecipe::FsPathInto
            | InstallRecipe::PcSuiteFile { .. }
    )
}

/// `name` made safe for the phone, at most `max` characters, `fallback` when nothing is left.
pub fn phone_name(name: &str, forbidden: &str, max: usize, fallback: &str) -> String {
    let mut s: String = name
        .chars()
        .filter(|c| !c.is_control() && !forbidden.contains(*c))
        .collect();
    s = s.trim().to_owned();
    if s.chars().count() > max {
        s = s.chars().take(max).collect::<String>().trim_end().to_owned();
    }
    if s.is_empty() { String::from(fallback) } else { s }
}

/// `name`'s stem with `ext` (the format's extension), cut to `max` characters keeping the extension.
fn with_extension(name: &str, ext: &str, forbidden: &str, max: usize) -> String {
    let st = phone_name(
        stem(name),
        forbidden,
        max.saturating_sub(ext.len() + 1).max(1),
        "content",
    );
    format!("{st}.{ext}")
}

fn folder_of(caps: &ContentCaps, role: FsFolder, what: &str) -> Result<&'static FolderCaps, Refusal> {
    caps.folder(role)
        .ok_or_else(|| Refusal::new(what, format!("{} has no folder for it in its content caps", caps.title)))
}

/// The id of the folder `role` in the file system's drive 1, and its name there: a route by id's.
fn folder_id(caps: &ContentCaps, role: FsFolder, what: &str) -> Result<(u32, String), Refusal> {
    let f = folder_of(caps, role, what)?;
    let id = f.id.ok_or_else(|| {
        Refusal::new(
            what,
            format!(
                "{}'s content caps give its folder {role:?} no id in the file system",
                caps.title
            ),
        )
    })?;
    Ok((id, String::from(f.name)))
}

/// The plan for `content` on the build `caps` describes.
///
/// # Errors
///
/// A [`Refusal`]: the build does not take the kind, or not over the transports given; the content is over a
/// limit of the build's; a vCard for the phonebook has no name or no number.
pub fn plan(content: &Content, caps: &ContentCaps, opts: &Options<'_>) -> Result<InstallPlan, Refusal> {
    let kind = content.kind();
    let Some(&route) = routes_for(caps, kind, opts.transports).first() else {
        return Err(Refusal::new(
            &content.title(),
            no_route(caps, kind, "which is not open here"),
        ));
    };
    plan_route(content, caps, route, opts)
}

/// The build's routes for `kind` over the transports given, in its order of preference: the first is the one a plan
/// takes when no other is chosen.
#[must_use]
pub fn routes_for(caps: &ContentCaps, kind: ContentKind, transports: &[Transport]) -> Vec<&'static Route> {
    caps.routes_of(kind)
        .filter(|r| transports.contains(&r.transport))
        .collect()
}

/// Why the build has no route for `kind` over the transports at hand ([`routes_for`] gave none): it does not
/// take the kind, or takes it only over others, which it names and `absent` says are not there ("which is not open
/// here").
#[must_use]
pub fn no_route(caps: &ContentCaps, kind: ContentKind, absent: &str) -> String {
    // a file of no kind a build takes, as the check said it before any build took files into a chosen folder
    if kind == ContentKind::File && !caps.takes(kind) {
        return String::from("a file of a kind the phones do not take");
    }
    if caps.takes(kind) {
        let over: Vec<&str> = caps.routes_of(kind).map(|r| r.transport.words()).collect();
        format!(
            "{} takes {} only over {}, {absent}",
            caps.title,
            kind.words(),
            over.join(" or ")
        )
    } else {
        format!("{} does not take {}", caps.title, kind.words())
    }
}

/// The plan for `content` by `route` — one of the build's routes for its kind ([`ContentCaps::routes_of`]): the one a
/// person chose where the build offers more than one ([`plan`] takes the first over the transports open).
///
/// # Errors
///
/// As [`plan`]; a route for another kind is refused.
pub fn plan_route(
    content: &Content,
    caps: &ContentCaps,
    route: &Route,
    opts: &Options<'_>,
) -> Result<InstallPlan, Refusal> {
    let kind = content.kind();
    let title = content.title();
    if route.kind != kind {
        return Err(Refusal::new(
            &title,
            format!(
                "the route chosen carries {}, and this is {}",
                route.kind.words(),
                kind.words()
            ),
        ));
    }
    let l = &caps.limits;
    let forbidden = l.name_forbidden.value().unwrap_or("\"*/:<>?\\|");
    let mut name_max = usize::from(l.name_max.value().unwrap_or(99));
    // by path the whole path counts: the folder's characters, a separator and the name's at most `phonet::PATH_MAX`
    let by_path = match route.recipe {
        InstallRecipe::FsPathFile { folder } => Some(path_of(caps, folder, opts.into, &title)?),
        InstallRecipe::FsPathInto => match opts.into {
            Some(i) => Some(into_path(i)),
            // no folder chosen: the build takes such a file only into one
            None => return Err(Refusal::new(&title, refusal_of(content, caps))),
        },
        _ => None,
    };
    if let Some(dir) = by_path {
        name_max = name_max.min(phonet::PATH_MAX.saturating_sub(dir.chars().count() + 1));
    }
    let chunk = opts.chunk.min(l.fbus_write_max.value().unwrap_or(opts.chunk)).max(1);
    let mut warnings = Vec::new();
    let mut slow = None;
    let mut files: Vec<PlanFile> = Vec::new();
    let mut ops: Vec<PcOp> = Vec::new();
    match (content, route.recipe) {
        (Content::Suite(s), InstallRecipe::FsSuite { game, other, .. })
        | (Content::Suite(s), InstallRecipe::ObexFolderSuite { game, other }) => {
            suite_fits(s, caps)?;
            warnings.extend(s.platform_warnings(&caps.java, caps.title));
            let (folder_name, jar_name) = suite_names(s, forbidden, name_max);
            let jad_name = format!("{}.jad", stem(&jar_name));
            let jad = s.jad_for(&jar_name);
            let jad_max = l.jad_max.value().unwrap_or(u32::MAX) as usize;
            if jad.len() > jad_max {
                return Err(Refusal::new(
                    &title,
                    format!(
                        "the JAD is {} bytes; {} reads JADs of at most {jad_max}",
                        jad.len(),
                        caps.title
                    ),
                ));
            }
            files.push(PlanFile::new(jad_name, jad));
            files.push(PlanFile::new(jar_name, s.jar.clone()));
            let role = if s.is_game() { game } else { other };
            match route.recipe {
                InstallRecipe::FsSuite { jad_type, jar_type, .. } => {
                    let (id, fname) = folder_id(caps, role, &title)?;
                    ops.push(PcOp::FsCheckFolder { id, name: fname });
                    ops.push(PcOp::FsNeedSpace { bytes: 0 });
                    ops.push(PcOp::FsMakeFolder {
                        parent: FsRef::Folder(id),
                        name: folder_name,
                        slot: 0,
                    });
                    ops.push(PcOp::FsWriteFile {
                        parent: FsRef::Made(0),
                        file: 0,
                        fs_type: jad_type,
                        chunk,
                    });
                    ops.push(PcOp::FsWriteFile {
                        parent: FsRef::Made(0),
                        file: 1,
                        fs_type: jar_type,
                        chunk,
                    });
                }
                _ => {
                    let aliases = folder_of(caps, role, &title)?.browsed();
                    ops.push(PcOp::ObexConnect {
                        target: ObexTarget::FolderBrowsing,
                    });
                    for a in aliases {
                        ops.push(PcOp::ObexSetPath {
                            name: String::from(*a),
                            create: false,
                        });
                    }
                    ops.push(PcOp::ObexSetPath {
                        name: folder_name,
                        create: true,
                    });
                    ops.push(PcOp::ObexPut { file: 0, mime: None });
                    ops.push(PcOp::ObexPut { file: 1, mime: None });
                    ops.push(PcOp::ObexDisconnect);
                }
            }
        }
        // the JAR alone: the phone's installer reads the suite's manifest and asks its questions from it
        (Content::Suite(s), InstallRecipe::ObexInbox { .. } | InstallRecipe::PcSuiteFile { .. }) => {
            suite_fits(s, caps)?;
            warnings.extend(s.platform_warnings(&caps.java, caps.title));
            let (_, jar_name) = suite_names(s, forbidden, name_max);
            files.push(PlanFile::new(jar_name.clone(), s.jar.clone()));
            file_ops(caps, route.recipe, &title, (chunk, opts.into), &jar_name, &mut ops)?;
        }
        (Content::VCard(_, c, _), InstallRecipe::PhonebookWrite) => {
            let Some((_, number)) = c.numbers.first() else {
                return Err(Refusal::new(
                    &title,
                    "the card has no telephone number for the phonebook",
                ));
            };
            if c.name.trim().is_empty() {
                return Err(Refusal::new(&title, "the card has no name for the phonebook"));
            }
            if c.numbers.len() > 1
                || c.properties
                    .iter()
                    .any(|p| !matches!(p.name.as_str(), "VERSION" | "N" | "FN" | "TEL"))
            {
                warnings.push(String::from(
                    "only the name and the first number go into Contacts this way",
                ));
            }
            ops.push(PcOp::PhonebookWrite {
                name: c.name.clone(),
                number: number.clone(),
            });
        }
        // every kind sent as one file: its name, its size within the build's file limit where that is checked
        (c, r) => {
            let Some((n, ext, b, checked)) = c.file() else {
                return Err(Refusal::new(
                    &title,
                    format!(
                        "the build's route for {} is a recipe that does not carry it ({r:?})",
                        kind.words()
                    ),
                ));
            };
            if checked && let Some(why) = over_file_max(b.len(), caps) {
                return Err(Refusal::new(&title, why));
            }
            let named = if ext.is_empty() {
                phone_name(n, forbidden, name_max, "file")
            } else {
                with_extension(n, ext, forbidden, name_max)
            };
            files.push(PlanFile::new(named, b.to_vec()));
            file_ops(caps, r, &title, (chunk, opts.into), &files[0].name, &mut ops)?;
            match c {
                // what the build takes into a chosen folder alone, it keeps and doesn't open
                _ if matches!(r, InstallRecipe::FsPathInto) => warnings.push(kept_unopened_words(caps, ext)),
                Content::Mp3(_, m, _) if m.tag_differs() && caps.mp3_first_frame.value() == Some(true) => {
                    warnings.push(mp3_first_frame_words(caps));
                }
                _ => {}
            }
            let media = matches!(
                c,
                Content::SymbianApp(..)
                    | Content::Mp3(..)
                    | Content::Aac(..)
                    | Content::ThreeGp(..)
                    | Content::File(..)
            );
            if media && route.transport == Transport::Fbus {
                slow = cable_time_words(b.len() as u64);
            }
        }
    }
    let before = caps
        .transport(route.transport)
        .map(|t| t.before.iter().map(|s| s.text).collect())
        .unwrap_or_default();
    let mut plan = InstallPlan {
        title,
        kind,
        transport: route.transport,
        recipe: route.recipe,
        files,
        ops,
        before,
        after: route.after.iter().map(|s| s.text).collect(),
        lands: opts
            .into
            .filter(|_| goes_into(&route.recipe))
            .map_or_else(|| String::from(route.lands), |i| i.words.clone()),
        warnings,
        slow,
    };
    // the free-space check covers the plan's bytes
    let total = plan.bytes();
    for op in &mut plan.ops {
        if let PcOp::FsNeedSpace { bytes } = op {
            *bytes = total;
        }
    }
    Ok(plan)
}

/// Whether the build runs the suite `s`: its JAR within the build's largest and its file limit, its data within what a
/// suite may ask for.
fn suite_fits(s: &Suite, caps: &ContentCaps) -> Result<(), Refusal> {
    let l = &caps.limits;
    let n = s.jar.len() as u64;
    let refused = |why: String| Err(Refusal::new(&s.name, why));
    if let Some(max) = l.jar_max.value().filter(|&max| n > u64::from(max)) {
        return refused(format!(
            "the JAR is {n} bytes; {} runs suites of at most {max} bytes (it would list this one as broken)",
            caps.title
        ));
    }
    if let Some(why) = over_file_max(s.jar.len(), caps) {
        return refused(why);
    }
    if let (Some(d), Some(max)) = (s.data_size, l.data_size_max.value())
        && d > max
    {
        return refused(format!(
            "the suite asks for {d} bytes of data (MIDlet-Data-Size); {} gives at most {max}",
            caps.title
        ));
    }
    Ok(())
}

/// Why a file of `n` bytes is too large for the build; `None` when it is not.
fn over_file_max(n: usize, caps: &ContentCaps) -> Option<String> {
    let max = caps.limits.file_max.value().filter(|&max| n as u64 > u64::from(max))?;
    Some(format!(
        "{n} bytes, larger than the {max} bytes {} keeps in one file",
        caps.title
    ))
}

/// The suite's folder on the phone and its JAR's name there, the JAD's own for it where it gives one.
fn suite_names(s: &Suite, forbidden: &str, name_max: usize) -> (String, String) {
    let folder = phone_name(&s.name, forbidden, name_max.saturating_sub(4), "MIDlet");
    let jar = match s.jad_jar_name() {
        Some(n) if n.to_ascii_lowercase().ends_with(".jar") => phone_name(n, forbidden, name_max, "MIDlet.jar"),
        _ => format!("{folder}.jar"),
    };
    (folder, jar)
}

/// The path of the folder `into` names.
fn into_path(into: &PutInto) -> String {
    let names: Vec<&str> = into.path.iter().map(String::as_str).collect();
    phonet::path(&names, "")
}

/// Why `content`, of no kind the build takes, is refused where no folder was chosen for it, in the phone's terms.
fn refusal_of(content: &Content, caps: &ContentCaps) -> String {
    match content {
        Content::File(_, ext, _) => unopened_words(caps, ext),
        Content::SymbianApp(..) => unopened_words(caps, "sis"),
        c => no_route(caps, c.kind(), "which is not open here"),
    }
}

/// The path of the folder a file by path goes into: the one `into` names, else the build's for `role`.
fn path_of(caps: &ContentCaps, role: FsFolder, into: Option<&PutInto>, what: &str) -> Result<String, Refusal> {
    if let Some(i) = into {
        let names: Vec<&str> = i.path.iter().map(String::as_str).collect();
        return Ok(phonet::path(&names, ""));
    }
    let f = folder_of(caps, role, what)?;
    if f.aliases.is_empty() {
        return Err(Refusal::new(
            what,
            format!("{}'s content caps give its folder {role:?} no path", caps.title),
        ));
    }
    Ok(phonet::path(f.aliases, ""))
}

/// The operations of one file (the plan's file 0, named `name` on the phone) by `recipe`, in writes of `chunk` bytes, into
/// the folder `into` where a person chose one.
fn file_ops(
    caps: &ContentCaps,
    recipe: InstallRecipe,
    what: &str,
    (chunk, into): (u32, Option<&PutInto>),
    name: &str,
    ops: &mut Vec<PcOp>,
) -> Result<(), Refusal> {
    let own = |i: &PutInto| i.path.last().cloned().unwrap_or_default();
    match recipe {
        InstallRecipe::FsPathFile { folder } => {
            let dir = path_of(caps, folder, into, what)?;
            let folder_name = match into {
                Some(i) => own(i),
                None => String::from(folder_of(caps, folder, what)?.name),
            };
            let path = format!("{dir}\\{name}");
            ops.push(PcOp::FsPathCheckFolder {
                path: dir,
                name: folder_name,
            });
            ops.push(PcOp::FsPathFree { path: path.clone() });
            ops.push(PcOp::FsPathWriteFile { path, file: 0, chunk });
        }
        InstallRecipe::FsPathInto => {
            let i = into.ok_or_else(|| Refusal::new(what, "no folder was chosen for it"))?;
            let dir = into_path(i);
            let path = format!("{dir}\\{name}");
            ops.push(PcOp::FsPathCheckFolder {
                path: dir,
                name: own(i),
            });
            ops.push(PcOp::FsPathFree { path: path.clone() });
            ops.push(PcOp::FsPathWriteFile { path, file: 0, chunk });
        }
        InstallRecipe::FsFile { folder, fs_type } => {
            let (id, name) = match into {
                Some(i) => (i.id, own(i)),
                None => {
                    let (id, name) = folder_id(caps, folder, what)?;
                    (Some(id), name)
                }
            };
            let id = id.ok_or_else(|| Refusal::new(what, "the phone takes no file of this kind into that folder"))?;
            ops.push(PcOp::FsCheckFolder { id, name });
            ops.push(PcOp::FsNeedSpace { bytes: 0 });
            ops.push(PcOp::FsWriteFile {
                parent: FsRef::Folder(id),
                file: 0,
                fs_type,
                chunk,
            });
        }
        InstallRecipe::ObexFolderFile { folder } => {
            let aliases = folder_of(caps, folder, what)?.browsed();
            ops.push(PcOp::ObexConnect {
                target: ObexTarget::FolderBrowsing,
            });
            for a in aliases {
                ops.push(PcOp::ObexSetPath {
                    name: String::from(*a),
                    create: false,
                });
            }
            ops.push(PcOp::ObexPut { file: 0, mime: None });
            ops.push(PcOp::ObexDisconnect);
        }
        InstallRecipe::PcSuiteFile {
            card,
            phone,
            open,
            stays,
        } => {
            // a path without its drive is none the phone can take
            let unreached = || Refusal::new(what, "the phone's memory card can't be reached");
            let to = match into {
                Some(i) if i.card => DriveTo::folder(Some(caps.card_drive().ok_or_else(unreached)?), &i.path),
                Some(i) => DriveTo::folder(None, &i.path),
                None if card.is_some() && recipe.card_drive().is_none() => return Err(unreached()),
                None => DriveTo::Kind {
                    card: card.map(|c| String::from(c.path)),
                    phone: String::from(phone),
                },
            };
            ops.push(PcOp::PcSuiteFile {
                to,
                file: 0,
                open: open && into.is_none(),
                stays,
            });
        }
        InstallRecipe::ObexInbox { mime } => {
            ops.push(PcOp::ObexConnect {
                target: ObexTarget::Inbox,
            });
            ops.push(PcOp::ObexPut {
                file: 0,
                mime: Some(String::from(mime)),
            });
            ops.push(PcOp::ObexDisconnect);
        }
        r => {
            return Err(Refusal::new(
                what,
                format!("the build's route is a recipe that does not carry one file ({r:?})"),
            ));
        }
    }
    Ok(())
}

/// Plans every item: [`gather`], then [`plan`] each content.
pub fn plan_all(items: &[Item], caps: &ContentCaps, opts: &Options<'_>) -> Vec<Result<InstallPlan, Refusal>> {
    gather(items)
        .into_iter()
        .map(|c| c.and_then(|c| plan(&c, caps, opts)))
        .collect()
}
