// SPDX-License-Identifier: MPL-2.0

//! One phone's files, followed ([`Reader`]): its flash whole, then the blocks that change while it runs; the listing the
//! page shows ([`FilesView`]); a file's bytes. The host feeds it ([`Reader::flash`], [`Reader::dropped`]) and asks it. A
//! phone with a NAND beside its NOR (the 6230) hands over both as one flash, the NAND's blocks after the NOR's. One
//! with a DiskOnChip (the 9500, the 7710) hands over its C: alone, as it sees it (`ngfxe_card::volumes::drive`): as
//! long as what is in use of it, so it is handed over whole again when that grows. Before it come the images it starts from,
//! once ([`Reader::images`]): its Z: is in them.
//!
//! The stability rule. A running phone writes a file over seconds, and answers before its flash holds it, so a file is
//! taken only once it is settled: none of its records lies in a block that changed in the last [`QUIET_US`] of the
//! phone's own time, or its bytes have been the same that long. Until then its row says it is being written, and a save
//! waits for it. A recording or a clip stays in the phone's working memory until it is stopped: meanwhile its file is
//! there with nothing in it, or an AMR file's first bytes alone, so such a file waits for [`BEGUN_US`], longer than a
//! recording lasts. A file with two live copies of one record (the phone moving its pages) is not settled either. A file
//! that reaches its format's end is a sign, never proof: a file pieced from two writings can end in the new one. A file
//! that came with the phone is settled as soon as its bytes are the factory's.
//!
//! A phone that does not run is at rest: a file that is not whole there was cut short, and is taken as it is.
//!
//! A Series 60 phone's C: drive reads whole or not at all (`ngfxe_fw_media`). While the phone runs, a drive it is changing
//! leaves the last listing as it is, and the next change is read again. Where there is no listing to keep, the card's files
//! are listed, if one is in, and why the phone's memory is not among them. A drive that is damaged for good is told beside the
//! listing that stands, or beside its files where they read all the same, and they can still be saved.
//!
//! A memory card in the phone's slot is one more place ([`Reader::card`]): its files are listed under [`places::CARD`] beside the
//! flash's, once that is read; where the flash can't be read they are the whole listing, with why the phone's own are not in
//! it. A card's file by itself has only its own ([`Reader::card_alone`]). The phone writes a file on it over seconds too, so the
//! same rule holds: a file is taken once the card has not changed for [`QUIET_US`], or its own bytes have not.
//!
//! Such a phone's drives are listed whole beside that, the system's files too ([`mod@crate::drives`]): the listing has a line a
//! drive. Its ROM is read once for each flash handed over whole, and is there where C: does not read. While C: is being changed, a
//! file of it that is not in the listing is one that is being written.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

use ngfxe_app_proto::protocol::{
    AppHeld, DriveName, FileFrom, FileGroup, FileHeld, FileMark, FileView, FilesSource, FilesState, FilesView,
    FolderHeld, PersonalKept, PhoneFile, PhoneFolder, Space, predefined, series60,
};
use ngfxe_media::Kind;
use ngfxe_media::names::display_name;
use ngfxe_media::personal::When;

use ngfxe_card::Image;
use ngfxe_fw_media::{
    Card, Entry, Folder, Mark, Media, Multimedia, PhoneTime, PrebuiltSet, Refusal, Rom, Store, is_persons, is_series60,
    is_symbian,
};

use crate::apps::{self, App};
use crate::drives::{self, Drive, OnDrive, id_of};
use crate::messages::{self, Message};
use crate::personal::{self, Sim};
use crate::places::{self, Place};

/// The flash's blocks, bytes: what a running phone's changes are told in.
pub const BLOCK: usize = 64 * 1024;

/// How long nothing of a file may have changed before it is taken from a running phone, microseconds of the phone's own
/// time. \[C:run\]: the phone answers a file written over its cable 2.2 to 6.8 s before its flash holds the last of it.
pub const QUIET_US: u64 = 7_000_000;

/// How long a file that is only begun (empty, or an AMR file without a sound) may stay so before it is taken as it is: the
/// phones record for three minutes at most, by their guides, and write none of it before its end \[C:run\].
pub const BEGUN_US: u64 = 200_000_000;

/// The largest flash read, bytes: a full drive on a DiskOnChip has 85 MiB.
pub const FLASH_MAX: usize = 96 << 20;

/// The largest memory card's file read, bytes.
pub const CARD_MAX: usize = ngfxe_card::FILE_MAX as usize;

/// The largest file of a SIM card read, bytes: many times one's.
pub const SIM_MAX: usize = 1 << 16;

/// The last part of the name of a NAND's file, which lies beside its phone's NOR (`upp.nand` beside `upp.nor`).
pub const NAND: &str = "nand";

/// The most bytes of files held at once: more than any phone's file store.
const DATA_MAX: usize = 96 << 20;

/// What a piece of the phone's flash is ([`Reader::flash`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    /// Where it came from.
    pub source: FilesSource,
    /// When it was kept or read, milliseconds since 1970.
    pub at: Option<u64>,
    /// It is the whole flash; else the blocks named.
    pub whole: bool,
    /// The blocks its bytes are, in order (with `whole`, nothing is looked up in it).
    pub blocks: Vec<u32>,
    /// The phone runs, and may write on.
    pub running: bool,
    /// It is paused: what it is writing stays as it is.
    pub paused: bool,
    /// The blocks' changes are known since the phone started, not only since its files were opened.
    pub followed: bool,
    /// The phone's own time, microseconds.
    pub guest_us: u64,
    /// The blocks seen to change, each with the phone's own time it was last seen to.
    pub changed: Vec<(u32, u64)>,
}

/// A file of the phone as it was last read.
#[derive(Clone, Debug)]
pub struct Row {
    /// Its id for the page.
    pub id: String,
    /// The file as its store has it.
    pub entry: Entry,
    /// Its bytes; those of all the files a Series 60 phone's message is in.
    pub data: Vec<u8>,
    /// Its kind in the browser.
    pub group: FileGroup,
    /// What its folder is for.
    pub place: Place,
    /// Where it came from.
    pub from: Option<FileFrom>,
    /// It came with the phone, a Java app's descriptor where its JAR did ([`apps`]).
    pub prebuilt: bool,
    /// Its bytes are those it came with.
    factory: bool,
    /// It does not reach its format's end, or its length is not the one recorded.
    pub cut: bool,
    /// It no longer changes: it can be taken.
    pub settled: bool,
    /// The blocks its records lie in.
    blocks: Vec<u32>,
    /// The phone's own time its bytes were first seen as they are, microseconds.
    since: u64,
}

impl Row {
    /// Whether it is only begun: nothing in it yet, or an AMR file's magic number alone.
    fn begun(&self) -> bool {
        self.data.is_empty() || matches!(self.entry.kind.kind, Kind::Amr | Kind::AmrWb) && self.data.len() <= 9
    }

    /// Its name as it may be shown.
    #[must_use]
    pub fn shown(&self) -> String {
        let n = display_name(&self.entry.name);
        if n.is_empty() { String::from("(no name)") } else { n }
    }
}

/// What is said of a file of a drive whose bytes are not all in the phone's memory.
const NO_BYTES: &str = "This file can't be read";
/// What is said of a file that is not in the listing (any more).
pub(crate) const GONE: &str = "This file is no longer on the phone as it was listed";

/// A file as a batch or a preview takes it: the phone's own, a part of a message, or an app's icon.
#[derive(Clone, Debug)]
pub struct Held<'r> {
    /// What it is.
    pub kind: Kind,
    /// Its bytes.
    pub data: Cow<'r, [u8]>,
    /// It no longer changes: it can be taken.
    pub settled: bool,
}

/// Why a phone's files are not listed where nothing in its memory says where they are: it is damaged, or keeps them in a way
/// that is not read. The same of a running Series 60 phone whose memory does not read, and has not changed for a while.
const UNREAD: &str = "This phone's memory can't be read";
/// The same of a Symbian OS phone that has no such memory yet: its first start makes it.
const NOT_STARTED: &str = "This phone's memory can't be shown until it has been started once";
/// The same of one that is off: a start ends a clean-up that was cut off.
const CUT_OFF: &str = "This phone's memory can't be read. Starting the phone may help.";
/// The same of one whose memory is damaged, which no start repairs.
const DAMAGED: &str =
    "This phone's memory is damaged. Only a reset to factory state repairs it, and that erases the phone.";

/// The time as a page reads it (`2004-12-07T18:03:00`); none where the phone's clock was never set or is no date.
#[must_use]
pub fn time_text(t: &PhoneTime) -> Option<String> {
    let ok = (1980..=2107).contains(&t.year)
        && (1..=12).contains(&t.month)
        && (1..=31).contains(&t.day)
        && t.hour < 24
        && t.minute < 60
        && t.second < 60;
    ok.then(|| {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        )
    })
}

/// A file's kind in the browser, by what it is.
#[must_use]
pub const fn group_of(kind: Kind) -> FileGroup {
    match kind {
        Kind::Jpeg | Kind::ThreeGp | Kind::Mp4 => FileGroup::Photos,
        Kind::Gif | Kind::Png | Kind::Bmp | Kind::Wbmp | Kind::NokiaPicture => FileGroup::Pictures,
        Kind::Midi | Kind::NokiaTone | Kind::Amr | Kind::AmrWb | Kind::Wav => FileGroup::Sounds,
        Kind::Mp3 | Kind::Aac => FileGroup::Music,
        Kind::Jar | Kind::Jad | Kind::JavaData | Kind::Sis => FileGroup::Apps,
        Kind::Theme => FileGroup::Themes,
        Kind::Mms => FileGroup::Messages,
        Kind::Zip
        | Kind::Settings
        | Kind::VCard
        | Kind::VCalendar
        | Kind::Html
        | Kind::Wml
        | Kind::Smil
        | Kind::Xml
        | Kind::Text
        | Kind::Unknown => FileGroup::Other,
    }
}

/// The blocks `extents` lie in.
fn blocks_of(extents: &[Range<usize>]) -> Vec<u32> {
    let mut out: Vec<u32> = extents
        .iter()
        .filter(|r| !r.is_empty())
        .flat_map(|r| (r.start / BLOCK) as u32..=((r.end - 1) / BLOCK) as u32)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// What a delete names the file `e` by, its bytes `data`.
fn held(e: &Entry, data: &[u8]) -> FileHeld {
    FileHeld {
        id: (e.store == Store::FileManager).then_some(e.id.0),
        folder: e.folder.clone(),
        name: e.name.clone(),
        store_type: e.store_type,
        size: e.recorded_size,
        time: e.time.as_ref().and_then(time_text).and_then(|t| When::parse(&t)),
        // a file with nothing in it has none
        crc: (!data.is_empty()).then_some(e.crc16),
        app: None,
        card: false,
    }
}

/// A folder's names from the top, its own the last.
fn path_of(f: &Folder) -> Vec<String> {
    let mut path = f.folder.clone();
    path.push(f.name.clone());
    path
}

/// A folder of the Gallery as the page lists it; `None` for another, and for the Gallery itself, which holds folders. Those
/// the phone made for itself stay.
fn gallery_folder(f: &Folder) -> Option<PhoneFolder> {
    let path = path_of(f);
    if path.len() < 2 || places::place(&path) != Place::Gallery {
        return None;
    }
    let stays = f.attrs.system() || f.attrs.hidden() || predefined::is(&f.name) || predefined::unnamed(&path);
    let folder: Vec<String> = path.iter().map(|f| places::shown(f)).collect();
    let held = FolderHeld {
        id: (f.store == Store::FileManager).then_some(f.id.0),
        words: folder.join(" › "),
        path,
        card: false,
    };
    Some(PhoneFolder { folder, held, stays })
}

/// A person's folder in the own memory of a Series 60 phone, as the page lists it; `None` for another.
fn own_folder(f: &Folder) -> Option<PhoneFolder> {
    let path = path_of(f);
    if f.store != Store::Drive || !series60::is_persons(&path) || !is_persons(&f.folder, &f.name, true) {
        return None;
    }
    let folder = places::on_series60(&path);
    let stays = series60::stays(&path);
    let held = FolderHeld {
        id: None,
        words: folder.join(" › "),
        path,
        card: false,
    };
    Some(PhoneFolder { folder, held, stays })
}

/// What a phone was made from, which says what of the image came with it ([`Reader::prebuilt_of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MadeFrom {
    /// The factory's die: every file on it came with the phone, the ones in a person's own folders too (the 3100's
    /// pictures are in Gallery › Images).
    Factory,
    /// An image brought in from elsewhere, such as a used phone's: its files in a person's own folders are that person's.
    Elsewhere,
}

/// The memory card's top and its folders, as the page lists them: files put there go onto the card. `listed` says which are,
/// and `shown` gives a folder's names, [`places::CARD`] the first.
fn card_folders(
    card: &Card,
    listed: impl Fn(&Folder) -> bool,
    shown: impl Fn(&[String]) -> Vec<String>,
) -> Vec<PhoneFolder> {
    let folder_of = |path: Vec<String>| {
        let raw: Vec<String> = std::iter::once(places::CARD.to_owned())
            .chain(path.iter().cloned())
            .collect();
        let folder = shown(&raw);
        let held = FolderHeld {
            id: None,
            words: folder.join(" › "),
            path,
            card: true,
        };
        PhoneFolder {
            folder,
            held,
            stays: false,
        }
    };
    let mut out: Vec<PhoneFolder> = std::iter::once(folder_of(Vec::new()))
        .chain(
            card.folders()
                .iter()
                .filter(|f| listed(f))
                .map(|f| folder_of(path_of(f))),
        )
        .collect();
    out.sort_by(|a, b| a.folder.cmp(&b.folder));
    out
}

/// A phone's files, followed.
#[derive(Default)]
pub struct Reader {
    key: String,
    die: Vec<u8>,
    state: FilesState,
    source: FilesSource,
    at: Option<u64>,
    error: Option<String>,
    prebuilt: Option<PrebuiltSet>,
    rows: Vec<Row>,
    messages: Vec<Message>,
    apps: Vec<App>,
    /// The lists of a person's, of a phone that keeps them in its files.
    personal: Vec<PersonalKept>,
    /// Its SIM card, whose contacts and texts join them.
    sim: Sim,
    /// The Gallery's folders.
    folders: Vec<PhoneFolder>,
    /// The apps' folders, of a phone whose apps a delete may take.
    app_folders: Vec<Folder>,
    /// Where the file stores lie, as blocks: a change elsewhere needs no reading.
    spans: Vec<u32>,
    running: bool,
    paused: bool,
    /// The phone's own time the flash was first handed over at, of a phone whose changes were not followed before.
    looked_from: Option<u64>,
    guest_us: u64,
    changed: BTreeMap<u32, u64>,
    /// The memory card's files, and the phone's own time the card last changed, microseconds.
    card: Option<(Card, u64)>,
    /// How full the phone's memory is, where that is known.
    memory: Option<Space>,
    /// Its flash is a Series 60 phone's.
    series60: bool,
    /// Its ROM's drive, Z:.
    rom: Option<Rom>,
    /// The letter the phone has for its memory card's drive, where another than [`drives::CARD`] ([`Reader::card_drive`]).
    card_letter: Option<char>,
    /// Its drives whole, its own memory's, its card's and its ROM's, those that were read.
    drives: [Option<Drive>; 3],
    /// Its C: drive changed since it was last read whole: its files' places may be others' now.
    changing: bool,
    /// What is wrong with its C: drive: why it is not in the listing, where it did not read whole and there is no listing of
    /// it to keep, or that it is damaged beside its files.
    unread: Option<&'static str>,
    /// The listing changed since [`Reader::view`].
    news: bool,
}

impl Reader {
    /// The files of the phone the page calls `key`, not read yet.
    #[must_use]
    pub fn new(key: &str) -> Reader {
        Reader {
            key: key.to_owned(),
            news: true,
            ..Reader::default()
        }
    }

    /// The phone's programs know its memory card's drive by `letter` (`D`); without this it is Series 60's, `E`.
    pub fn card_drive(&mut self, letter: Option<char>) {
        self.card_letter = letter;
        self.read_card_drive();
    }

    /// The files that came with the phone, as its folder keeps them ([`PrebuiltSet::to_tsv`]).
    pub fn prebuilt(&mut self, tsv: &str) {
        // a list that does not read tells nothing apart, and the listing says so
        if let Some(set) = PrebuiltSet::from_tsv(tsv) {
            self.prebuilt_set(set);
        }
    }

    /// The files that came with the phone, read from the flash image it was made from; the text to keep for it. From the
    /// factory's die, all of them, at their paths with their contents ([`MadeFrom::Factory`]); from an image brought in,
    /// all but what is a person's by its folder ([`places::own`]: a used phone's image has its user's photos). A file the
    /// phone holds at such a path with other content is not one: the person changed or replaced it.
    ///
    /// # Errors
    /// Why the image's files could not be read.
    pub fn prebuilt_of(&mut self, image: &[u8], from: MadeFrom) -> Result<String, String> {
        let set = match Media::open(image) {
            // made before the phone's first start, which makes the drive its files are on
            Err(Refusal::NoDrive) => PrebuiltSet::default(),
            Err(e) => return Err(e.to_string()),
            Ok(media) if from == MadeFrom::Factory => PrebuiltSet::of(&media),
            Ok(media) => PrebuiltSet::of_those(&media, |e| !places::own(&e.folder)),
        };
        let tsv = set.to_tsv();
        self.prebuilt_set(set);
        Ok(tsv)
    }

    fn prebuilt_set(&mut self, set: PrebuiltSet) {
        self.prebuilt = Some(set);
        if !self.die.is_empty() {
            self.read();
        }
        self.news = true;
    }

    /// Whether the files that came with the phone are known.
    #[must_use]
    pub const fn knows_prebuilt(&self) -> bool {
        self.prebuilt.is_some()
    }

    /// What was read is no longer the phone's, which went back to a snapshot, or restarted: its flash whole follows. Or
    /// the phone has no file system (`Ready`): no flash follows, its listing is empty, and no file came with it.
    pub fn dropped(&mut self, state: FilesState) {
        if state == FilesState::Ready {
            self.prebuilt.get_or_insert_with(PrebuiltSet::default);
        }
        self.die = Vec::new();
        self.rows.clear();
        self.messages.clear();
        self.apps.clear();
        self.personal.clear();
        self.sim = Sim::Unread;
        self.folders.clear();
        self.app_folders.clear();
        self.spans.clear();
        self.changed.clear();
        self.looked_from = None;
        self.card = None;
        self.rom = None;
        self.drives = [None, None, None];
        self.changing = false;
        self.unread = None;
        self.state = state;
        self.error = None;
        self.news = true;
    }

    /// The flash could not be had or read, and why. The card stays: its files are listed, with why the phone's own are not.
    pub fn failed(&mut self, why: &str) {
        let (card, before) = (self.card.take(), self.known());
        self.dropped(FilesState::Failed);
        self.memory = None;
        self.error = Some(why.to_owned());
        self.card = card;
        self.read_card_drive();
        self.list_card_alone(&before);
        self.settle();
    }

    /// The card's files as the whole listing, where the phone's own can't be read ([`Reader::error`]), and the ROM's drive beside
    /// them; without either there is none.
    fn list_card_alone(&mut self, before: &BTreeMap<String, (u16, usize, u64)>) {
        self.state = if self.card.is_some() || self.drives.iter().any(Option::is_some) {
            FilesState::Ready
        } else {
            FilesState::Failed
        };
        self.rows.clear();
        self.list_card(before);
        self.apps = apps::of(&mut self.rows, self.series60, std::mem::take(&mut self.apps));
    }

    /// The memory card in the phone's slot as its file, or none: the files on it join the listing, once the phone's own
    /// memory is read. A card that comes before it is held until then: its files alone would pass for all the phone has. Where
    /// that memory can't be read they are listed, with why it is not.
    /// `changed_us`: the phone's own time, microseconds, where it runs and the card just changed. A card whose files can't be
    /// read (not formatted yet, or not as a phone reads it) lists none.
    pub fn card(&mut self, file: Option<&[u8]>, changed_us: u64) {
        self.card_image(file.and_then(|f| Image::open(f).ok()), changed_us);
    }

    /// As [`Reader::card`], of a card whose file nothing else needs: it is let go as soon as the card is read from it,
    /// for it is as large as the card, and what is read of it is as large again.
    pub fn card_file(&mut self, file: Vec<u8>, changed_us: u64) {
        let image = Image::open(&file).ok();
        drop(file);
        self.card_image(image, changed_us);
    }

    fn card_image(&mut self, image: Option<Image>, changed_us: u64) {
        let read = image.and_then(|i| Card::open(&i).ok());
        self.card = read.map(|c| (c, changed_us));
        self.read_card_drive();
        self.guest_us = self.guest_us.max(changed_us);
        let before = self.known();
        // a running phone's last listing takes the card beside its files
        if self.error.is_some() && self.spans.is_empty() {
            self.list_card_alone(&before);
        } else if self.state == FilesState::Ready {
            self.rows.retain(|r| r.place != Place::Card);
            self.list_card(&before);
            self.apps = apps::of(&mut self.rows, self.series60, std::mem::take(&mut self.apps));
        } else {
            return;
        }
        self.settle();
        self.news = true;
    }

    /// The SIM card in the phone, as the file beside its memory has it (`upp.sim`), or none: of a phone that keeps its
    /// person's lists in its files, what the card has joins them. With no list to join (a listing that failed, a phone
    /// with other files) it is no news.
    pub fn sim(&mut self, file: Option<&[u8]>) {
        let sim = Sim::of(file);
        self.news |= !self.personal.is_empty() && self.sim != sim;
        self.sim = sim;
    }

    /// The card's files as a drive of a Series 60 phone.
    fn read_card_drive(&mut self) {
        let card = self.card.as_ref().filter(|_| self.series60);
        let letter = self.card_letter.unwrap_or(drives::CARD);
        self.drives[1] = card.map(|(c, _)| Drive::of_card(c, letter));
    }

    /// A memory card's file with no phone's memory to follow: its files are the whole listing.
    pub fn card_alone(&mut self, file: &[u8]) {
        self.state = FilesState::Ready;
        self.card(Some(file), 0);
    }

    /// The card whose files are in the listing.
    fn card_listed(&self) -> Option<&Card> {
        let (card, _) = self.card.as_ref()?;
        (self.state == FilesState::Ready).then_some(card)
    }

    /// Each file listed, by id: its checksum, its length, and since when it is as it is.
    fn known(&self) -> BTreeMap<String, (u16, usize, u64)> {
        let messages = self.messages.iter().map(|m| &m.row);
        self.rows
            .iter()
            .chain(messages)
            .map(|r| (r.id.clone(), (r.entry.crc16, r.data.len(), r.since)))
            .collect()
    }

    /// The card's files put at the listing's end.
    fn list_card(&mut self, before: &BTreeMap<String, (u16, usize, u64)>) {
        let Some((card, changed_us)) = &self.card else { return };
        let mut held = 0_usize;
        for e in card.entries() {
            if self.series60 && !is_persons(&e.folder, &e.name, false) {
                continue;
            }
            let data = card.read(e.id).unwrap_or_default();
            held = held.saturating_add(data.len());
            if held > DATA_MAX {
                break;
            }
            let mut entry = e.clone();
            entry.folder.insert(0, places::CARD.to_owned());
            let id = id_of(e.id, &e.path());
            let since = match before.get(&id) {
                Some((crc, len, since)) if *crc == e.crc16 && *len == data.len() => *since,
                _ => *changed_us,
            };
            self.rows.push(Row {
                group: group_of(e.kind.kind),
                place: Place::Card,
                from: None,
                prebuilt: false,
                factory: false,
                cut: e.marks.has(Mark::CutShort) || e.marks.has(Mark::NoData) || data.is_empty(),
                settled: true,
                blocks: Vec::new(),
                since,
                data,
                entry,
                id,
            });
        }
    }

    /// The images a phone with a DiskOnChip starts from, as the volume of it they lie in (`ngfxe_card::images::volume`): its
    /// ROM's drive is in them. They come before the drive it keeps its files on, once, as it never changes them.
    pub fn images(&mut self, volume: Vec<u8>) {
        self.rom = Some(Rom::of_images(volume));
    }

    /// The phone's flash, or the blocks of it that changed.
    pub fn flash(&mut self, head: Head, bytes: Vec<u8>) {
        if head.whole {
            if bytes.len() > FLASH_MAX {
                self.failed("This phone's memory is larger than any phone's");
                return;
            }
            self.die = bytes;
            self.series60 = is_symbian(&self.die);
            // a DiskOnChip's came by itself
            if !self.series60 || is_series60(&self.die) {
                self.rom = self.series60.then(|| Rom::of(&self.die));
            }
            let rom = self.rom.as_ref().filter(|r| !r.nodes().is_empty());
            self.drives = [
                None,
                None,
                rom.map(|r| Drive::of_nodes(DriveName::BuiltIn, r.nodes().iter().cloned())),
            ];
            self.read_card_drive();
        } else if self.die.is_empty() || !self.lay(&head.blocks, &bytes) {
            // blocks of a flash never handed over, or of another size
            self.failed("This phone's memory was not handed over whole");
            return;
        }
        if head.whole {
            self.looked_from = (head.running && !head.followed).then_some(head.guest_us);
            self.changed.clear();
        }
        self.source = head.source;
        self.at = head.at;
        self.running = head.running;
        self.paused = head.paused;
        self.guest_us = head.guest_us;
        self.changed.extend(head.changed.iter().copied());
        // a change outside the file stores costs no reading; the rows' state follows the phone's time either way
        let met = head.blocks.iter().any(|b| self.spans.binary_search(b).is_ok());
        if head.whole || met || self.spans.is_empty() && !head.blocks.is_empty() {
            self.read();
        } else {
            self.settle();
        }
        // the time beside the list is news by itself
        self.news = true;
    }

    /// `bytes` laid into the flash as `blocks`; `false` where they do not fit.
    fn lay(&mut self, blocks: &[u32], bytes: &[u8]) -> bool {
        let mut rest = bytes;
        for b in blocks {
            let at = (*b as usize).saturating_mul(BLOCK);
            let Some(to) = self.die.get_mut(at..) else { return false };
            let n = to.len().min(BLOCK);
            if n == 0 || rest.len() < n {
                return false;
            }
            let (block, more) = rest.split_at(n);
            to[..n].copy_from_slice(block);
            rest = more;
        }
        rest.is_empty()
    }

    /// The listing read from the flash.
    fn read(&mut self) {
        // the stores are read in the flash where it lies
        let die = std::mem::take(&mut self.die);
        let read = match &self.rom {
            Some(rom) => Media::open_with(&die, rom),
            None => Media::open(&die),
        }
        .map(|m| self.list(m));
        self.changing = read.is_err();
        // a running phone's store may be between two states (its pages being moved): the last listing stands
        match read {
            Err(Refusal::Drive(e)) if self.running && !self.spans.is_empty() => {
                if e.lasts() {
                    self.unread = Some(DAMAGED);
                }
                self.settle();
            }
            Err(Refusal::Drive(e)) if e.lasts() => self.no_memory(DAMAGED),
            Err(Refusal::Drive(_)) if self.running => self.no_memory(UNREAD),
            Err(Refusal::Drive(_)) => self.no_memory(CUT_OFF),
            Err(Refusal::NoDrive) => self.no_memory(NOT_STARTED),
            Err(e) if !self.running || self.rows.is_empty() && self.messages.is_empty() => {
                self.failed(&match e {
                    Refusal::NoStores(_) => UNREAD.to_owned(),
                    e => e.to_string(),
                });
            }
            Ok(()) | Err(_) => {}
        }
        // kept whatever was read: a later change may mend it
        self.die = die;
    }

    /// Lists no file of the phone's memory, which did not read whole: the card's alone, once `why` is told.
    fn no_memory(&mut self, why: &'static str) {
        self.unread = Some(why);
        self.memory = None;
        self.drives[0] = None;
        self.folders.clear();
        self.app_folders.clear();
        self.spans.clear();
        self.messages.clear();
        self.rows.clear();
        self.apps.clear();
        self.personal.clear();
        self.state = match self.state {
            FilesState::Ready | FilesState::Failed => FilesState::Reading,
            reading => reading,
        };
        self.settle();
    }

    /// Where the listing stands while the phone's memory is not in it, was last read before, or is damaged, for `why`.
    fn stand_unread(&mut self, why: &str) {
        let quiet = |t: u64| self.guest_us.saturating_sub(t) >= QUIET_US;
        let last = self.changed.values().max().copied().max(self.looked_from);
        // while a running phone writes, the next change may make it whole; what was told once stays until one does
        let told = self.error.as_deref() == Some(why);
        let soon = self.running && !told && !last.is_none_or(quiet);
        self.error = (!soon).then(|| why.to_owned());
        if !soon && !matches!(self.state, FilesState::Ready | FilesState::Failed) {
            self.list_card_alone(&BTreeMap::new());
        }
    }

    /// The listing of `media`.
    fn list(&mut self, mut media: Media<'_>) {
        if let Some(set) = &self.prebuilt {
            media.mark(set);
        }
        self.unread = media.damaged().then_some(DAMAGED);
        let mut multimedia = Vec::new();
        if self.series60 {
            let read = media.multimedia().ok();
            let lost = read.as_ref().map_or(0, |k| k.lost);
            self.personal = personal::lists(&media, lost, &self.personal, self.running);
            multimedia = match read {
                Some(k) => k.records.into_iter().map(|m| self.taken_apart(&media, m)).collect(),
                // a running phone may be changing them
                None if self.running => std::mem::take(&mut self.messages),
                None => Vec::new(),
            };
        }
        self.spans = blocks_of(media.spans());
        self.memory = media.volume_space().map(|(used, size)| Space { used, size });
        self.drives[0] = self.series60.then(|| Drive::of_nodes(DriveName::Phone, media.nodes()));
        let kept = if self.series60 { own_folder } else { gallery_folder };
        self.folders = media.folders().iter().filter_map(kept).collect();
        self.folders.sort_by(|a, b| a.folder.cmp(&b.folder));
        let listed = media.entries().iter().any(|e| places::list_of_apps(&e.folder, &e.name));
        let of_an_app = |f: &&Folder| !listed && f.store == Store::FileManager && places::one_app(&path_of(f));
        self.app_folders = media.folders().iter().filter(of_an_app).cloned().collect();
        let before = self.known();
        self.rows.clear();
        self.messages = multimedia;
        let mut held = 0_usize;
        for e in media.entries() {
            let place = places::place(&e.folder);
            let data = media.read(e.id).unwrap_or_default();
            held = held.saturating_add(data.len());
            if held > DATA_MAX {
                break;
            }
            let id = id_of(e.id, &e.path());
            let since = match before.get(&id) {
                Some((crc, len, since)) if *crc == e.crc16 && *len == data.len() => *since,
                _ => self.guest_us,
            };
            let message = place == Place::Messages;
            let factory = !message && e.marks.has(Mark::Prebuilt);
            let row = Row {
                group: if message {
                    FileGroup::Messages
                } else if apps::part(e).is_some() {
                    FileGroup::Apps
                } else {
                    group_of(e.kind.kind)
                },
                place,
                from: places::from(&e.folder),
                // a message in an image someone used is a person's, whatever it was imported with
                prebuilt: factory,
                factory,
                // a write that was interrupted leaves a file with nothing in it
                cut: e.marks.has(Mark::CutShort) || e.marks.has(Mark::NoData) || data.is_empty(),
                settled: true,
                blocks: blocks_of(&media.extents(e.id)),
                since,
                data: data.into_owned(),
                entry: e.clone(),
                id,
            };
            // the message store's names hold the senders' numbers: shown as messages, never as files
            if message {
                self.messages.push(Message::of(row));
            } else {
                self.rows.push(row);
            }
        }
        self.list_card(&before);
        messages::label(&mut self.messages);
        self.apps = apps::of(&mut self.rows, self.series60, std::mem::take(&mut self.apps));
        self.state = FilesState::Ready;
        // what was told of a damaged memory stays told
        if self.unread.is_none() {
            self.error = None;
        }
        self.settle();
    }

    /// The message `m` of a Series 60 phone, whose files are in `media`: it waits for all of them, as a file for its bytes.
    fn taken_apart(&self, media: &Media<'_>, mut m: Multimedia) -> Message {
        let data = std::mem::take(&mut m.bytes);
        let id = id_of(m.file.id, &m.file.path());
        let before = self.messages.iter().map(|m| &m.row).find(|r| r.id == id);
        let same = before.filter(|r| r.entry.crc16 == m.file.crc16 && r.data == data);
        let extents: Vec<Range<usize>> = m.files.iter().flat_map(|f| media.extents(*f)).collect();
        let row = Row {
            id,
            entry: m.file.clone(),
            group: FileGroup::Messages,
            place: Place::Messages,
            from: None,
            prebuilt: false,
            factory: false,
            cut: false,
            settled: true,
            blocks: blocks_of(&extents),
            since: same.map_or(self.guest_us, |r| r.since),
            data,
        };
        Message::taken_apart(row, m)
    }

    /// Which files can be taken now, by the stability rule.
    fn settle(&mut self) {
        if let Some(why) = self.unread {
            self.stand_unread(why);
        }
        let now = self.guest_us;
        for r in self.rows.iter_mut().chain(self.messages.iter_mut().map(|m| &mut m.row)) {
            let enough = if r.begun() { BEGUN_US } else { QUIET_US };
            let quiet = |since: u64| now.saturating_sub(since) >= enough;
            // a file that is the factory's byte for byte is whole, whatever its blocks do
            r.settled = if !self.running || r.factory {
                true
            } else if r.entry.marks.has(Mark::TwoCopies) {
                false
            } else {
                let on_card = self.card.as_ref().map(|(_, at)| at).filter(|_| r.place == Place::Card);
                let touched = r.blocks.iter().filter_map(|b| self.changed.get(b)).chain(on_card).max();
                // before the flash was first looked at, nothing is known of a phone that keeps nothing
                let still = touched.copied().max(self.looked_from).is_none_or(quiet);
                still || quiet(r.since)
            };
        }
    }

    /// What the page calls the phone.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The files as last read, folder by folder.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The multimedia messages as last read, oldest first.
    #[must_use]
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// The Java apps as last read, by name.
    #[must_use]
    pub fn apps(&self) -> &[App] {
        &self.apps
    }

    /// The file `id`.
    #[must_use]
    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    /// The file `id` of a drive's list.
    #[must_use]
    pub fn on_drive(&self, id: &str) -> Option<&OnDrive> {
        self.drives().find_map(|d| d.file(id))
    }

    /// Every file of the drives with its id in its drive's list, drive by drive, and whether it came with the phone: all of
    /// the ROM's did.
    pub fn on_drives(&self) -> impl Iterator<Item = (&str, &OnDrive, bool)> {
        self.drives().flat_map(Drive::files).map(move |(id, f)| {
            let listed = || self.row(drives::listed(id).unwrap_or(id));
            let came = f.drive() == DriveName::BuiltIn || listed().is_some_and(|r| r.prebuilt);
            (id, f, came)
        })
    }

    /// The drives as they are listed.
    fn drives(&self) -> impl Iterator<Item = &Drive> {
        let ready = self.state == FilesState::Ready;
        self.drives.iter().flatten().filter(move |_| ready)
    }

    /// The file `f` of a drive, its bytes read now; `None` where they are not all there.
    fn held_on_drive(&self, f: &OnDrive) -> Option<Held<'_>> {
        let quiet = |t: u64| self.guest_us.saturating_sub(t) >= QUIET_US;
        let settled = !self.running
            || match f.drive() {
                DriveName::BuiltIn => true,
                DriveName::Card => self.card.as_ref().is_none_or(|(_, at)| quiet(*at)),
                DriveName::Phone => {
                    let places: Vec<Range<usize>> = f.places().iter().map(|p| p.range.clone()).collect();
                    let touched = blocks_of(&places)
                        .iter()
                        .filter_map(|b| self.changed.get(b))
                        .max()
                        .copied();
                    !self.changing && touched.max(self.looked_from).is_none_or(quiet)
                }
            };
        let data = match f.bytes(&self.die, self.rom.as_ref(), self.card.as_ref().map(|(c, _)| c)) {
            Some(data) => data,
            // what lies there now may be another file's
            None if !settled => Cow::Borrowed(&[][..]),
            None => return None,
        };
        Some(Held {
            kind: f.kind(),
            data,
            settled,
        })
    }

    /// The file `id`, a drive's list or a file of it, a message's part, or an app's icon.
    #[must_use]
    pub fn held(&self, id: &str) -> Option<Held<'_>> {
        // a person's file is held as the listing has it, from whichever list it was opened
        if let Some(r) = self.row(drives::listed(id).unwrap_or(id)) {
            return Some(Held {
                kind: r.entry.kind.kind,
                data: Cow::Borrowed(&r.data),
                settled: r.settled,
            });
        }
        if let Some(f) = self.on_drive(id) {
            return self.held_on_drive(f);
        }
        if let Some(list) = self.drives().find_map(|d| d.list(id)) {
            return Some(Held {
                kind: Kind::Unknown,
                data: Cow::Borrowed(list),
                settled: true,
            });
        }
        let part = self.messages.iter().find_map(|m| {
            m.piece(id).map(|p| Held {
                kind: p.kind.kind,
                data: Cow::Borrowed(&p.data),
                settled: m.row.settled,
            })
        });
        part.or_else(|| apps::icon(&self.apps, &self.rows, id))
    }

    /// Where the listing stands.
    #[must_use]
    pub const fn state(&self) -> FilesState {
        self.state
    }

    /// Whether the phone runs, and a file that is being written may settle yet.
    #[must_use]
    pub const fn running(&self) -> bool {
        self.running
    }

    /// Whether the phone is paused: a file it is writing cannot settle until it runs again.
    #[must_use]
    pub const fn paused(&self) -> bool {
        self.paused
    }

    /// Why the files could not be read.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The listing as the page shows it, where it changed since it was last asked for.
    pub fn news(&mut self) -> Option<FilesView> {
        std::mem::take(&mut self.news).then(|| self.view())
    }

    /// The listing as the page shows it.
    #[must_use]
    pub fn view(&self) -> FilesView {
        let listed = |f: &Folder| !self.series60 || is_persons(&f.folder, &f.name, true);
        FilesView {
            key: self.key.clone(),
            state: self.state,
            source: self.source,
            at: self.at,
            prebuilt: self.prebuilt.is_some(),
            files: self.rows.iter().map(|r| self.file_of(r)).collect(),
            messages: self.messages.iter().map(|m| m.view(self.view_of(&m.row))).collect(),
            personal: self.personal.iter().map(|k| self.sim.beside(k)).collect(),
            apps: self
                .apps
                .iter()
                .map(|a| a.view(&self.rows, |r| self.view_of(r), self.app_held(a)))
                .collect(),
            folders: self
                .folders
                .iter()
                .cloned()
                .chain(
                    self.card_listed()
                        .into_iter()
                        .flat_map(|c| card_folders(c, listed, |f| self.shown(f))),
                )
                .collect(),
            memory: self.memory,
            drives: self.drives().map(|d| d.view().clone()).collect(),
            card: self.card_listed().map(|c| {
                let (used, size) = c.space();
                Space { used, size }
            }),
            error: self.error.clone(),
        }
    }

    /// Whether the phone is a Series 60 one, known once its flash was handed over.
    #[must_use]
    pub const fn series60(&self) -> bool {
        self.series60
    }

    /// Whether the card's file `r` is a part of an app a Series 60 phone installed there.
    fn installed(&self, r: &Row) -> bool {
        let top = r.entry.folder.get(1);
        self.series60 && top.is_some_and(|top| top.eq_ignore_ascii_case("System"))
    }

    /// The names of `folder` (raw, from the top) for a person. Where the phone's own letter for the card's drive isn't Series
    /// 60's, neither are its names for the card's folders.
    pub(crate) fn shown(&self, folder: &[String]) -> Vec<String> {
        if self.series60 && self.card_letter.is_some_and(|l| l != drives::CARD) {
            places::on_my_files(folder)
        } else if self.series60 {
            places::on_series60(folder)
        } else {
            folder.iter().map(|f| places::shown(f)).collect()
        }
    }

    /// A file of [`Reader::rows`] as the page shows it.
    #[must_use]
    pub fn file_of(&self, r: &Row) -> PhoneFile {
        PhoneFile {
            view: self.view_of(r),
            group: r.group,
            folder: self.shown(&r.entry.folder),
            from: r.from,
            crc: r.entry.crc16,
            // what lies beside the Gallery's folders is the phone's own (its content package, which it does not delete); a
            // file on the card is named from the card's top
            held: match r.place {
                Place::Gallery if r.entry.folder.len() > 1 && r.settled => Some(held(&r.entry, &r.data)),
                // what is installed there goes with the phone's own *Remove*
                Place::Card if r.settled && !self.installed(r) => Some(FileHeld {
                    folder: r.entry.folder.get(1..).unwrap_or_default().to_vec(),
                    card: true,
                    ..held(&r.entry, &r.data)
                }),
                // on a drive with folders of a person's; the ROM's tones have the same names
                Place::Other if r.entry.store == Store::Drive && r.settled && series60::is_persons(&r.entry.folder) => {
                    Some(held(&r.entry, &r.data))
                }
                _ => None,
            },
        }
    }

    /// What a delete names the app `a` by: its folder with every file in it, whatever it is, where it is the only app there
    /// and nothing of it is being written. Its descriptor goes first and its JAR last: what is left of an app whose JAR is
    /// gone, the phone shows crossed out, while one without its descriptor is there as before \[C:run\].
    fn app_held(&self, a: &App) -> Option<FileHeld> {
        let folder = &self.rows.get(*a.files.first()?)?.entry.folder;
        let f = self.app_folders.iter().find(|f| path_of(f) == *folder)?;
        let mut all: Vec<&Row> = self.rows.iter().filter(|r| r.entry.folder == *folder).collect();
        let parts = all.iter().filter(|r| apps::part(&r.entry).is_some()).count();
        if parts != a.files.len() || all.iter().any(|r| !r.settled) {
            return None;
        }
        all.sort_by_key(|r| match apps::part(&r.entry) {
            Some(Kind::Jad) => 0,
            Some(Kind::Jar) => 2,
            _ => 1,
        });
        Some(FileHeld {
            id: Some(f.id.0),
            folder: f.folder.clone(),
            name: f.name.clone(),
            store_type: None,
            size: None,
            time: None,
            crc: None,
            app: Some(AppHeld {
                name: a.name(&self.rows),
                files: all.iter().map(|r| held(&r.entry, &r.data)).collect(),
            }),
            card: false,
        })
    }

    fn view_of(&self, r: &Row) -> FileView {
        let e = &r.entry;
        let mut marks = Vec::new();
        if r.prebuilt {
            marks.push(FileMark::Prebuilt);
        }
        if e.marks.has(Mark::ForwardLocked) {
            marks.push(FileMark::ForwardLocked);
        }
        // a phone whose changes are not known yet shows only the files that are visibly unfinished as being written
        let unknown = self
            .looked_from
            .is_some_and(|f| self.guest_us.saturating_sub(f) < QUIET_US);
        if !r.settled && (r.cut || r.begun() || e.marks.has(Mark::TwoCopies) || !unknown) {
            marks.push(FileMark::BeingWritten);
        } else if r.settled && r.cut {
            marks.push(FileMark::CutShort);
        }
        let stored = e.store_type.and_then(Kind::of_store_type);
        FileView {
            id: r.id.clone(),
            name: Some(r.shown()),
            kind: e.kind.kind,
            kind_by: e.kind.by,
            size: r.data.len() as u64,
            time: e.time.as_ref().and_then(time_text),
            store_type: e.store_type,
            stored_as: stored.filter(|k| *k != e.kind.kind && e.kind.kind != Kind::Unknown),
            marks,
        }
    }

    /// A file's bytes for a preview: at most `max` of its first ones, and its whole length where they are not all.
    ///
    /// # Errors
    /// The file is not in the listing (any more).
    pub fn bytes(&self, id: &str, max: Option<u32>) -> Result<(Cow<'_, [u8]>, Option<u64>), String> {
        let why = if self.on_drive(id).is_some() { NO_BYTES } else { GONE };
        let data = self.held(id).ok_or(why)?.data;
        match max.map(|m| m as usize) {
            Some(m) if m < data.len() => {
                let whole = data.len() as u64;
                let first = match data {
                    Cow::Borrowed(d) => Cow::Borrowed(&d[..m]),
                    Cow::Owned(mut d) => {
                        d.truncate(m);
                        Cow::Owned(d)
                    }
                };
                Ok((first, Some(whole)))
            }
            _ => Ok((data, None)),
        }
    }
}
