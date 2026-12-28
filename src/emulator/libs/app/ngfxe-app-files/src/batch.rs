// SPDX-License-Identifier: MPL-2.0

//! What a save or an export takes, and where each file goes ([`Batch`]): the files chosen, or *Export all content…*'s
//! kinds with its README; safe names, free of each other on every computer; the files the phone is still writing waited
//! for. A host takes the files one by one ([`Batch::next`]) and writes them where it writes: a zip in a browser, a
//! folder on a person's computer.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque, btree_map};

use ngfxe_app_proto::protocol::{FileGroup, FilesSaved, FilesSaving, LeftOut, PersonalData, PersonalList};
use ngfxe_media::names::{Taken, folder_name, host_file_name, zip_path};
use ngfxe_media::personal::{NoSim, TextMessage, When, package};
use ngfxe_media::{Kind, names};

use crate::drives::{self, OnDrive};
use crate::messages::{Message, Piece};
use crate::places::{CARD, PHONE_MEMORY, Place, shown};
use crate::reader::{Reader, Row, group_of};
use ngfxe_fw_media::PhoneTime;

/// What a batch says of the phone and the day.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    /// The phone instance's name (`My 6220`).
    pub name: String,
    /// Its model (`Nokia 6220 (RH-20)`).
    pub model: String,
    /// Its firmware (`V 06.34`).
    pub firmware: String,
    /// The day, the person's (`2026-12-07`).
    pub today: String,
}

impl About {
    /// The model without its maker and type designator (`6220`); `Phone` where there is none.
    fn short(&self) -> &str {
        let m = self.model.split(" (").next().unwrap_or_default();
        let m = m.strip_prefix("Nokia ").unwrap_or(m).trim();
        if m.is_empty() || m == "?" { "Phone" } else { m }
    }
}

/// What *Export all content…* takes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "native", derive(serde::Serialize, serde::Deserialize))]
pub struct Chosen {
    /// The kinds.
    pub groups: Vec<FileGroup>,
    /// The files that came with the phone too.
    pub prebuilt: bool,
    /// The phone's drives whole, where it has them: the system's files too.
    pub drives: bool,
    /// The phone's personal data, where the page has read it.
    pub personal: Option<Box<PersonalData>>,
}

/// A file to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its id in the listing.
    pub id: String,
    /// Where it goes: `/`-separated safe names.
    pub path: String,
    /// What it is.
    pub kind: Kind,
    /// The time the phone gave it.
    pub time: Option<PhoneTime>,
    /// Its name as the listing shows it.
    name: String,
    /// The id a save was asked for it by: its own, or its message's. Empty in an export.
    asked: String,
}

impl Item {
    /// The same, asked for by `id`.
    fn asked(mut self, id: &str) -> Item {
        id.clone_into(&mut self.asked);
        self
    }
}

/// A file of the batch's own: personal data in a form a computer opens, or the README.
#[derive(Clone, PartialEq, Eq)]
pub struct Made {
    /// Where it goes: `/`-separated safe names.
    pub path: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// It is one of the files counted; the README is not.
    counted: bool,
}

impl core::fmt::Debug for Made {
    /// Its path and length, never what it says.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} ({} bytes)", self.path, self.bytes.len())
    }
}

/// What [`Batch::next`] has for the host.
#[derive(Debug, PartialEq, Eq)]
pub enum Next<'r> {
    /// A file to write, and its bytes.
    File(Item, Cow<'r, [u8]>),
    /// A file of the batch's own.
    Made(Made),
    /// Only files the phone is still writing are left: ask again when its flash was read again, or give up
    /// ([`Batch::give_up`]).
    Waiting,
    /// Nothing is left.
    Done,
}

/// A save or an export.
#[derive(Clone, Debug, Default)]
pub struct Batch {
    key: String,
    /// The batch's own name, without an extension: a zip's, a new folder's.
    pub name: String,
    /// Its only file, of a save of one.
    only: Option<Item>,
    /// The personal data's files, written first.
    made: VecDeque<Made>,
    left: VecDeque<Item>,
    waiting: Vec<Item>,
    of: u32,
    done: u32,
    bytes: u64,
    left_out: Vec<LeftOut>,
    /// The ids a save was asked for of which something is left out.
    missed: BTreeSet<String>,
    /// An export's README, made once everything else is written.
    readme: Option<Readme>,
    /// The folders at the top written into, with their files and bytes.
    tops: BTreeMap<String, (u32, u64)>,
}

/// What a README says besides the files.
#[derive(Clone, Debug, Default)]
struct Readme {
    about: About,
    /// The kinds left out by the person, with how many files each has.
    unchosen: Vec<(FileGroup, u32)>,
    /// The multimedia messages left out by the person.
    messages: usize,
    /// The files of the phone's drives left out by the person.
    drives: u32,
    /// The files that came with the phone left out by the person.
    prebuilt: u32,
    /// The personal data's files, each with what it holds.
    records: Vec<(String, String)>,
    /// What there is to say of the personal data that is not here.
    absent: Vec<String>,
}

/// Personal data's lists as a README names them, the one each is read with, and whether `p` has read it and how many it
/// holds. A template is no message.
fn lists(p: &PersonalData) -> [(&'static str, PersonalList, Option<usize>); 6] {
    let f = &p.found;
    let c = f.calendar.as_ref();
    let texts = |m: &Vec<TextMessage>| m.iter().filter(|m| !m.template).count();
    [
        ("Contacts", PersonalList::Contacts, f.contacts.as_ref().map(Vec::len)),
        ("Text messages", PersonalList::Messages, f.messages.as_ref().map(texts)),
        ("Calendar", PersonalList::Calendar, c.map(|c| c.events.len())),
        ("To-do list", PersonalList::Calendar, c.map(|c| c.todos.len())),
        ("Notes", PersonalList::Calendar, c.map(|c| c.notes.len())),
        ("Calls", PersonalList::Calls, f.calls.as_ref().map(Vec::len)),
    ]
}

/// `names` in a sentence's beginning: `Contacts, calendar and calls`.
fn listed(names: &[&str]) -> String {
    let mut t = String::new();
    for (k, n) in names.iter().enumerate() {
        match k {
            0 => t.push_str(n),
            _ if k + 1 == names.len() => t = format!("{t} and {}", n.to_lowercase()),
            _ => t = format!("{t}, {}", n.to_lowercase()),
        }
    }
    t
}

impl Readme {
    /// Says what `p` holds in `files`, and what of it is not here.
    fn personal(&mut self, p: &PersonalData, files: &[(String, &'static str)], prebuilt: bool) {
        let mut notes = 0;
        for (path, about) in files {
            if path.starts_with(NOTES) {
                notes += 1;
            } else {
                self.records.push((path.clone(), (*about).to_owned()));
            }
        }
        if notes > 0 {
            let what = format!("the notes, each a text: {}", crate::batch::files(notes));
            self.records.push((NOTES.to_owned(), what));
        }
        let of = lists(p);
        // that the phone has none is said only of a list that was read whole
        for (held, unread, words) in [
            (None, false, "not included"),
            (None, true, "could not be read"),
            (Some(0), false, "the phone has none"),
            (Some(0), true, "none that could be read"),
        ] {
            let those: Vec<_> = of
                .iter()
                .filter(|(_, list, n)| *n == held && p.unread.contains(list) == unread)
                .map(|(name, ..)| *name)
                .collect();
            if !those.is_empty() {
                self.absent.push(format!("{}: {words}.", listed(&those)));
            }
        }
        let came = p.found.messages.iter().flatten().filter(|m| m.prebuilt).count();
        if came > 0 && !prebuilt {
            self.absent
                .push(format!("Templates that came with the phone: {came}, not chosen."));
        }
        if let Some(why) = p.no_sim {
            let why = match why {
                NoSim::Out => "there is no card in the phone",
                NoSim::Pin => "its PIN has not been given",
                NoSim::NotGiven => "the phone doesn't share it with a computer",
                NoSim::Unread => "it could not be read",
            };
            self.absent.push(format!("What the SIM card keeps: {why}."));
        }
        if p.lost > 0 {
            self.absent.push(format!("Entries that could not be read: {}.", p.lost));
        }
    }
}

/// What a kind is called in a sentence.
const fn words(g: FileGroup) -> &'static str {
    match g {
        FileGroup::Photos => "photos and videos",
        FileGroup::Pictures => "pictures",
        FileGroup::Sounds => "sounds",
        FileGroup::Music => "music",
        FileGroup::Apps => "apps and games",
        FileGroup::Themes => "themes",
        FileGroup::Messages => "messages",
        FileGroup::Other => "other files",
    }
}

/// The day `about` gives, as its beginning.
fn made_on(about: &About) -> When {
    When::parse(&format!("{}T00:00:00", about.today)).unwrap_or(LONG_AGO)
}

/// What the one list of `p` is called in a name; `None` where it holds several.
fn one_list(p: &PersonalData) -> Option<&'static str> {
    let f = &p.found;
    match (&f.messages, &f.calls, &f.calendar, &f.contacts) {
        (Some(_), None, None, _) => Some("messages"),
        (None, Some(_), None, _) => Some("calls"),
        (None, None, Some(_), None) => Some("calendar"),
        (None, None, None, Some(_)) => Some("contacts"),
        _ => None,
    }
}

/// `m` as the batch's only file: by its own name, in no folder.
fn alone(m: &Made) -> Item {
    let name = m.path.rsplit('/').next().unwrap_or(&m.path).to_owned();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    Item {
        id: String::new(),
        path: name.clone(),
        kind: Kind::of_extension(ext).unwrap_or(Kind::Unknown),
        time: None,
        name,
        asked: String::new(),
    }
}

/// What the names of the files the contacts are written to begin with.
const CONTACTS: &str = "Contacts.";
/// The folder of an export the notes go into.
const NOTES: &str = "Notes/";
/// The top folder of an export the Java apps go into.
const APPS: &str = "Apps and games";
/// The top folder of an export everything outside the Gallery and the apps goes into.
const OTHER: &str = "Other files";
/// The top folder of an export the messages go into.
const MESSAGES: &str = "Messages";
/// Where in it a multimedia message's own folder is.
const MULTIMEDIA: &str = "Messages/Multimedia/";
/// The top folder of an export the phone's drives go into, each in a folder by its letter.
const FILE_SYSTEM: &str = "File system";

/// The kind a part of a message is named by: never one a computer runs.
const fn saved_as(kind: Kind) -> Kind {
    match kind {
        Kind::Jar => Kind::Zip,
        k => k,
    }
}

impl Batch {
    /// The files `ids` of `reader`, in that order, and the `personal` data beside them: contacts beside messages or calls are
    /// there for the names alone. The files of one Java app go by its name, those of several each in a folder by its own. Files
    /// of a drive's list keep their folders, from the first that is not the same for all of them.
    #[must_use]
    pub fn save(reader: &Reader, key: &str, ids: &[String], personal: Option<&PersonalData>, about: &About) -> Batch {
        let mut taken = Taken::default();
        let mut b = Batch {
            key: key.to_owned(),
            ..Batch::default()
        };
        let mut groups: Vec<FileGroup> = Vec::new();
        let suites = suites(reader);
        let suite = |id: &String| suites.get(reader.row(id)?.entry.folder.as_slice());
        let apps: BTreeSet<&String> = ids.iter().filter_map(suite).collect();
        let on_drives: Vec<&OnDrive> = ids.iter().filter_map(|id| reader.on_drive(id)).collect();
        let shared = drives::shared(&on_drives);
        for id in ids {
            if let Some(f) = reader.on_drive(id) {
                groups.push(FileGroup::Other);
                let path = taken.free(&f.path(shared));
                b.left.push_back(on_drive(id, f, path, f.shown()).asked(id));
                continue;
            }
            if let Some(m) = reader.messages().iter().find(|m| m.row.id == *id) {
                groups.push(FileGroup::Messages);
                b.message(m, "Message ", id, &mut taken);
                continue;
            }
            if let Some((m, p)) = reader.messages().iter().find_map(|m| Some((m, m.piece(id)?))) {
                groups.push(group_of(p.kind.kind));
                let path = taken.free(&host_file_name(&p.name, saved_as(p.kind.kind)));
                b.left.push_back(piece(m, p, path).asked(id));
                continue;
            }
            let Some(r) = reader.row(id) else {
                b.left_out.push(LeftOut::new("A file", GONE));
                b.missed.insert(id.clone());
                continue;
            };
            groups.push(r.group);
            let path = match suite(id) {
                Some(app) if apps.len() > 1 => zip_path([app.as_str()], &r.entry.name, r.entry.saved_as()),
                _ => host_file_name(&r.entry.name, r.entry.saved_as()),
            };
            b.left.push_back(item(r, taken.free(&path)).asked(id));
        }
        let mut list = None;
        if let Some(p) = personal {
            let names_only = p.found.messages.is_some() || p.found.calls.is_some();
            for f in package(&p.found, made_on(about), true) {
                if !(names_only && f.path.starts_with(CONTACTS)) {
                    let path = taken.free(&f.path);
                    b.made.push_back(Made {
                        path,
                        bytes: f.bytes,
                        counted: true,
                    });
                }
            }
            list = one_list(p).filter(|w| groups.iter().all(|g| words(*g) == *w));
        }
        groups.dedup();
        b.of = u32::try_from(b.left.len() + b.made.len()).unwrap_or(u32::MAX);
        b.only = match (b.left.front(), b.made.front()) {
            (Some(i), None) if b.left.len() == 1 => Some(i.clone()),
            (None, Some(m)) if b.made.len() == 1 => Some(alone(m)),
            _ => None,
        };
        b.name = match (&b.only, list, groups.as_slice()) {
            (Some(i), ..) => i.path.clone(),
            (_, Some(list), _) => named(about, list),
            (_, None, _) if apps.len() == 1 && personal.is_none() && ids.iter().all(|id| suite(id).is_some()) => {
                apps.first().map_or_else(String::new, |app| folder_name(app))
            }
            (_, None, [one]) if *one != FileGroup::Other && personal.is_none() => named(about, words(*one)),
            _ => named(about, "files"),
        };
        b
    }

    /// Everything `chosen` in `reader`, and a README. With the drives a person's own files are there twice, by their kinds
    /// and in their places on the drives.
    #[must_use]
    pub fn export(reader: &Reader, key: &str, chosen: &Chosen, about: &About) -> Batch {
        let Chosen {
            groups,
            prebuilt,
            drives,
            personal,
        } = chosen;
        let prebuilt = *prebuilt;
        let mut taken = Taken::default();
        // the README's own name is the batch's
        let _ = taken.free(README);
        let suites = suites(reader);
        let mut b = Batch {
            key: key.to_owned(),
            name: named(about, "export"),
            ..Batch::default()
        };
        let mut readme = Readme {
            about: about.clone(),
            ..Readme::default()
        };
        if let Some(p) = personal {
            let mut files = Vec::new();
            for f in package(&p.found, made_on(about), prebuilt) {
                let path = taken.free(&f.path);
                files.push((path.clone(), f.about));
                b.made.push_back(Made {
                    path,
                    bytes: f.bytes,
                    counted: true,
                });
            }
            readme.personal(p, &files, prebuilt);
        } else {
            readme.personal(&PersonalData::default(), &[], prebuilt);
        }
        for r in reader.rows() {
            if !groups.contains(&r.group) {
                match readme.unchosen.iter_mut().find(|(g, _)| *g == r.group) {
                    Some((_, n)) => *n += 1,
                    None => readme.unchosen.push((r.group, 1)),
                }
            } else if r.prebuilt && !prebuilt {
                readme.prebuilt += 1;
            } else {
                let path = taken.free(&export_path(reader, r, &suites));
                b.left.push_back(item(r, path));
            }
        }
        // the listing has the memory card's files alone, or those of a memory that is damaged, as they were last read
        let own = !reader.messages().is_empty() || reader.rows().iter().any(|r| r.place != Place::Card);
        let what = if own {
            "Files the phone saved last may be missing"
        } else {
            "The phone's own files"
        };
        let unread = reader.error().map(|why| why.trim_end_matches('.'));
        readme.absent.extend(unread.map(|why| format!("{what}: {why}.")));
        if groups.contains(&FileGroup::Messages) {
            for m in reader.messages() {
                b.message(m, MULTIMEDIA, "", &mut taken);
            }
        } else {
            readme.messages = reader.messages().len();
        }
        for (id, f, came) in reader.on_drives() {
            if !drives {
                readme.drives += 1;
            } else if came && !prebuilt {
                // one of a kind that was chosen is counted there
                let listed = drives::listed(id).and_then(|id| reader.row(id));
                readme.prebuilt += u32::from(listed.is_none_or(|r| !groups.contains(&r.group)));
            } else {
                let path = taken.free(&format!("{FILE_SYSTEM}/{}", f.path(0)));
                b.left.push_back(on_drive(id, f, path, f.whole()));
            }
        }
        b.of = u32::try_from(b.left.len() + b.made.len()).unwrap_or(u32::MAX);
        b.readme = Some(readme);
        b
    }

    /// A text of the facts of `m` and its parts, in a folder of its own whose name begins with `at`; a save was asked for it
    /// by `id`.
    fn message(&mut self, m: &Message, at: &str, id: &str, taken: &mut Taken) {
        for p in [&m.facts].into_iter().chain(&m.parts) {
            let name = host_file_name(&p.name, saved_as(p.kind.kind));
            let path = taken.free(&format!("{at}{}/{name}", m.label));
            self.left.push_back(piece(m, p, path).asked(id));
        }
    }

    /// `item` is left out, and why.
    fn leave(&mut self, item: &Item, why: &str) {
        self.left_out.push(LeftOut::new(item.name.clone(), why));
        if !item.asked.is_empty() {
            self.missed.insert(item.asked.clone());
        }
    }

    /// The files to write.
    #[must_use]
    pub const fn of(&self) -> u32 {
        self.of
    }

    /// The batch's only file, where it has one and no README: what a host asks a name for. It comes as [`Next::File`], or as
    /// [`Next::Made`] where it is the batch's own.
    #[must_use]
    pub const fn only(&self) -> Option<&Item> {
        self.only.as_ref()
    }

    /// What to write next. A file the phone is still writing goes to the back; what is taken counts as written
    /// ([`Batch::failed`] takes it back).
    pub fn next<'r>(&mut self, reader: &'r Reader) -> Next<'r> {
        if let Some(m) = self.made.pop_front() {
            self.done += 1;
            self.bytes += m.bytes.len() as u64;
            return Next::Made(m);
        }
        // files waited for that have settled meanwhile, once the others are written: there may be thousands of both
        if self.left.is_empty() {
            for i in std::mem::take(&mut self.waiting) {
                if reader.held(&i.id).is_some_and(|r| !r.settled) {
                    self.waiting.push(i);
                } else {
                    self.left.push_back(i);
                }
            }
        }
        while let Some(i) = self.left.pop_front() {
            let Some(r) = reader.held(&i.id) else {
                let why = if reader.on_drive(&i.id).is_some() {
                    NO_BYTES
                } else {
                    GONE
                };
                self.leave(&i, why);
                continue;
            };
            if !r.settled {
                self.waiting.push(i);
                continue;
            }
            self.done += 1;
            self.bytes += r.data.len() as u64;
            let top = i.path.split('/').next().filter(|t| t.len() < i.path.len());
            if let Some(top) = top {
                let t = self.tops.entry(top.to_owned()).or_default();
                *t = (t.0 + 1, t.1 + r.data.len() as u64);
            }
            return Next::File(i, r.data);
        }
        if !self.waiting.is_empty() {
            return Next::Waiting;
        }
        match self.readme.take() {
            Some(r) => Next::Made(Made {
                path: README.to_owned(),
                bytes: self.readme_text(&r).into_bytes(),
                counted: false,
            }),
            None => Next::Done,
        }
    }

    /// The file `item` of `len` bytes, taken last, was not written, and why.
    pub fn failed(&mut self, item: &Item, len: usize, why: &str) {
        self.done = self.done.saturating_sub(1);
        self.bytes = self.bytes.saturating_sub(len as u64);
        self.leave(item, why);
    }

    /// `made`, taken last, was not written, and why.
    pub fn not_made(&mut self, made: &Made, why: &str) {
        if made.counted {
            self.done = self.done.saturating_sub(1);
            self.bytes = self.bytes.saturating_sub(made.bytes.len() as u64);
        }
        self.left_out.push(LeftOut::new(made.path.clone(), why));
    }

    /// The files still being written are left out, with the reason (`reader`'s phone paused, or still at it).
    pub fn give_up(&mut self, reader: &Reader) {
        let why = if reader.paused() { PAUSED } else { STILL_WRITTEN };
        for i in std::mem::take(&mut self.waiting) {
            self.leave(&i, why);
        }
    }

    /// How far it is.
    #[must_use]
    pub fn progress(&self) -> FilesSaving {
        FilesSaving {
            key: self.key.clone(),
            done: self.done,
            of: self.of,
            waiting: self.waiting.iter().map(|i| i.name.clone()).collect(),
        }
    }

    /// What it did, written as `name` (and at `path`, where the host has one).
    #[must_use]
    pub fn saved(&self, name: &str, path: Option<String>, cancelled: bool) -> FilesSaved {
        FilesSaved {
            key: self.key.clone(),
            name: name.to_owned(),
            path,
            cancelled,
            files: self.done,
            bytes: self.bytes,
            left_out: self.left_out.clone(),
            missed: self.missed.iter().cloned().collect(),
        }
    }

    /// The README: the phone, the day, what is here, what is not and why.
    fn readme_text(&self, r: &Readme) -> String {
        let a = &r.about;
        let mut t = String::new();
        let model = if a.model.is_empty() { "A phone" } else { &a.model };
        line(&mut t, &format!("{model}, firmware {}", or_unknown(&a.firmware)));
        if !a.name.is_empty() {
            line(
                &mut t,
                &format!("The files of \"{}\", taken {}.", names::display_name(&a.name), a.today),
            );
        } else {
            line(&mut t, &format!("Its files, taken {}.", a.today));
        }
        let system = self.tops.contains_key(FILE_SYSTEM);
        if system || !r.records.is_empty() || self.tops.contains_key(MESSAGES) {
            line(&mut t, "");
            line(&mut t, "This holds other people's names and numbers.");
        }
        if system {
            line(&mut t, "System files may hold saved passwords.");
        }
        line(&mut t, "");
        line(&mut t, "What is here");
        if self.tops.is_empty() && r.records.is_empty() {
            line(&mut t, "  Nothing: the phone has no file of the kinds chosen.");
        }
        for (path, what) in &r.records {
            line(&mut t, &format!("  {path} - {what}"));
        }
        for (top, (n, bytes)) in &self.tops {
            let what = match top.as_str() {
                APPS => "the phone's Java apps, each in its own folder",
                OTHER => "files from the phone's other folders",
                MESSAGES => "the phone's multimedia messages, each in its own folder",
                PHONE_MEMORY => "the files in the phone's own memory, in the phone's folders",
                CARD => "the files on the memory card, in the card's folders",
                FILE_SYSTEM => "every file of the phone's drives, the system's too, by each drive's letter",
                _ => "the phone's Gallery, in the phone's own folders",
            };
            line(&mut t, &format!("  {top}/ - {what}: {}, {}", files(*n), size(*bytes)));
        }
        line(&mut t, "");
        line(
            &mut t,
            "Each file of the phone's is as the phone holds it, with the date the phone gave it. The phone's clock has",
        );
        line(&mut t, "no time zone, and may have been wrong.");
        line(&mut t, "");
        line(&mut t, "What is not here");
        for a in &r.absent {
            line(&mut t, &format!("  {a}"));
        }
        let settings = "The phone's settings and profiles, voice tags, wallet, bookmarks and composed tunes";
        let why = if system {
            "only in File system, in the phone's own formats"
        } else {
            "ngfxe reads none"
        };
        line(&mut t, &format!("  {settings}: {why}."));
        for (g, n) in &r.unchosen {
            line(&mut t, &format!("  {}: {}, not chosen.", capital(words(*g)), files(*n)));
        }
        if r.messages > 0 {
            line(&mut t, &format!("  Multimedia messages: {}, not chosen.", r.messages));
        }
        if r.drives > 0 {
            line(&mut t, &format!("  {FILE_SYSTEM}: {}, not chosen.", files(r.drives)));
        }
        if r.prebuilt > 0 {
            line(
                &mut t,
                &format!(
                    "  Pre-built content: {} that came with the phone, not chosen.",
                    files(r.prebuilt)
                ),
            );
        }
        for l in &self.left_out {
            line(&mut t, &format!("  {}: {}", l.name, l.why));
        }
        t
    }
}

/// When an export was made, where the day is not known.
const LONG_AGO: When = When {
    year: 1980,
    month: 1,
    day: 1,
    hour: 0,
    minute: 0,
    second: 0,
};
/// The README's name.
pub const README: &str = "README.txt";
/// Why a file is not written: it is gone.
const GONE: &str = "it is no longer on the phone as it was listed";
/// Why a file is not written: its bytes are not all in the phone's memory.
const NO_BYTES: &str = "it can't be read";
/// Why a file is not written: the phone never finished.
const STILL_WRITTEN: &str = "the phone is still writing it";
/// Why a file is not written: the phone is paused in the middle of it.
const PAUSED: &str = "the phone was paused while it wrote it";

fn line(t: &mut String, l: &str) {
    t.push_str(l);
    t.push_str("\r\n");
}

fn or_unknown(s: &str) -> &str {
    if s.is_empty() || s == "?" { "unknown" } else { s }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn files(n: u32) -> String {
    format!("{n} {}", if n == 1 { "file" } else { "files" })
}

/// A size for a person, as the apps write one (`22 KB`, `1.5 MB`).
fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", (bytes + 500) / 1_000),
        _ => format!("{}.{} MB", bytes / 1_000_000, bytes % 1_000_000 / 100_000),
    }
}

/// `what` of the phone on the day, as a file's or a folder's name.
fn named(a: &About, what: &str) -> String {
    folder_name(&format!("{} {what} {}", a.short(), a.today))
}

/// The part `p` of `m`, or its facts, as a file to write.
fn piece(m: &Message, p: &Piece, path: String) -> Item {
    Item {
        id: p.id.clone(),
        path,
        kind: p.kind.kind,
        time: m.row.entry.time,
        name: p.name.clone(),
        asked: String::new(),
    }
}

/// The file `f` of a drive's list, which goes to `path` and is called `name` where it is left out.
fn on_drive(id: &str, f: &OnDrive, path: String, name: String) -> Item {
    Item {
        id: id.to_owned(),
        path,
        kind: f.kind(),
        time: f.time,
        name,
        asked: String::new(),
    }
}

fn item(r: &Row, path: String) -> Item {
    Item {
        id: r.id.clone(),
        path,
        kind: r.entry.kind.kind,
        time: r.entry.time,
        name: r.shown(),
        asked: String::new(),
    }
}

/// The folders an export puts the Java apps' files in, by the phone's: each app's own name, and one that has another's a
/// number.
fn suites(reader: &Reader) -> BTreeMap<&[String], String> {
    let rows = reader.rows();
    let mut named: BTreeMap<String, u32> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for a in reader.apps() {
        let Some(r) = a.files.first().map(|i| &rows[*i]).filter(|r| r.place == Place::Java) else {
            continue;
        };
        if let (btree_map::Entry::Vacant(to), Some(name)) = (out.entry(r.entry.folder.as_slice()), a.own_name()) {
            let n = named.entry(name.to_lowercase()).or_default();
            *n += 1;
            to.insert(if *n == 1 { name } else { format!("{name} ({n})") });
        }
    }
    out
}

/// Where an export puts `r`: the Gallery by the phone's own folders, a Java app's files in its folder, the rest apart; a
/// Series 60 phone's own files under its memory's name, as the card's are under the card's.
fn export_path(reader: &Reader, r: &Row, suites: &BTreeMap<&[String], String>) -> String {
    let e = &r.entry;
    let kind = r.entry.saved_as();
    let folders = reader.shown(&e.folder);
    match (r.place, e.folder.as_slice()) {
        (Place::Gallery | Place::Card, _) => zip_path(folders.iter().map(String::as_str), &e.name, kind),
        (Place::Java, [_, .., last]) => {
            let own = shown(last);
            let suite = suites.get(e.folder.as_slice()).unwrap_or(&own);
            zip_path([APPS, suite.as_str()], &e.name, kind)
        }
        _ if reader.series60() => {
            // the files at its top are listed under its name
            let below = folders.iter().skip_while(|f| *f == PHONE_MEMORY);
            zip_path(
                std::iter::once(PHONE_MEMORY).chain(below.map(String::as_str)),
                &e.name,
                kind,
            )
        }
        _ => zip_path(
            std::iter::once(OTHER).chain(folders.iter().map(String::as_str)),
            &e.name,
            kind,
        ),
    }
}
