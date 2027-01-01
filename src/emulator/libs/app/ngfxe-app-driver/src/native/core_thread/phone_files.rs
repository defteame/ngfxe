// SPDX-License-Identifier: MPL-2.0

//! A phone's own files on the desktop (*Phone content*, *Export all content…*): a files helper for each phone whose files are
//! open (`crate::native::files_helper`), fed with the running phone's flash at each write of its kept state
//! (`crate::driver::FilesFeed`), or told where a stopped phone's is. The helper reads, lists and writes; here its answers
//! go to the page, the host's dialogs say where a save goes, and a helper that says no word, reads too long, or dies, is
//! ended: the listing says so and the phone runs on. *Refresh* starts another, also for one that has said nothing yet.
//! Where the dialogs answer with places of the app's own ([`super::super::Options::owns_picks`]), what the helper wrote
//! there is brought on to where the person said (`Dialogs::bring`), off this thread, and only then it is saved.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ngfxe_app_model::folder::{PREBUILT_FILE, RECORD_FILE};
use ngfxe_app_proto::protocol::envelope::event_json;
use ngfxe_app_proto::protocol::{Event, FilesSaved, FilesSaving, FilesSource, FilesState, FilesView};
use ngfxe_app_shell::cards;
use ngfxe_app_shell::native::dialogs::Ask as Dialog;
use ngfxe_app_shell::native::folders::{PhoneDir, write_atomic};
use ngfxe_app_shell::native::savesfile;

use super::files::Asked;
use super::{Core, In, phones};
use crate::driver::{BLOCK, FilesFeed};
use crate::native::blob_message;
use crate::native::files_helper::{Answer, Ask, Flash, Helper, Starter, To, What};

/// How long a helper may read one flash, or answer for a file's bytes.
const READ: Duration = Duration::from_secs(10);
/// How often the running phone's flash is read again while a save waits for files the phone is writing.
const NUDGE: Duration = Duration::from_secs(3);
/// What the listing says when its helper was ended.
const UNREAD: &str = "This phone's files could not be read";
/// Why files are not read where the host has no helper.
const NO_HELPER: &str = "This host does not read a phone's files";

/// What was asked of a helper and is not answered yet.
enum Asking {
    /// A file's bytes, since when.
    Bytes { file: String, since: Instant },
    /// What a save would be called, before the dialog.
    Name { what: What, zip: bool },
    /// A save the helper writes.
    Save(Out),
    /// What it wrote is being brought to where the person said, whatever becomes of the helper.
    Bringing(Box<Bringing>),
}

/// A save, from the dialog's answer on.
#[derive(Clone)]
struct Out {
    /// What the dialog answered: the file, or the folder it goes into.
    at: PathBuf,
    /// It is one file on the person's disk: a file, or a zip of them.
    one: bool,
    /// The files it is of, as the helper counts them.
    of: u32,
}

/// A save on its way from a place of the app's own to the person's.
struct Bringing {
    out: Out,
    /// What the helper did.
    saved: Box<FilesSaved>,
    /// The person stopped it.
    stop: Arc<AtomicBool>,
    /// The files that are there, and their bytes.
    there: (u32, u64),
}

/// How a save comes along that is brought to where the person said.
pub(in crate::native) enum Way {
    /// The files that are there, and their bytes.
    There(u32, u64),
    /// Its end: where it is, in the person's words, or why not; of how many files.
    Over(Result<String, String>, u32),
}

/// The files at `path`, itself or in it.
fn files_at(path: &Path) -> u32 {
    let Ok(entries) = std::fs::read_dir(path) else { return 1 };
    entries.flatten().map(|e| files_at(&e.path())).sum()
}

/// Why a save ended before all of it was there, with what is.
fn cut_words(there: u32, why: &str) -> String {
    match there {
        0 => why.to_owned(),
        1 => format!("1 file was saved. {why}"),
        n => format!("{n} files were saved. {why}"),
    }
}

/// What was asked and is not answered yet, by its number, with the page's request.
type Asks = BTreeMap<u32, (Asking, Option<u32>)>;

/// What is on its way to the person's place, and what still needs the helper.
fn split(asked: Asks) -> (Asks, Asks) {
    asked
        .into_iter()
        .partition(|(_, (a, _))| matches!(a, Asking::Bringing(_)))
}

/// Whether a file's bytes were waited for too long, of what is `asked` of a helper. While a save is under way the wait does
/// not count: the helper may be held up by a slow disk, and ending it would cut the save short.
fn preview_late(asked: &mut Asks, now: Instant) -> bool {
    let saving = asked.values().any(|(a, _)| matches!(a, Asking::Save(_)));
    let mut late = false;
    for (a, _) in asked.values_mut() {
        if let Asking::Bytes { since, .. } = a {
            if saving {
                *since = now;
            }
            late |= now.saturating_duration_since(*since) >= READ;
        }
    }
    late
}

/// One phone's open files.
struct Open {
    /// Its number: an answer of a helper ended before is no answer.
    number: u32,
    helper: Option<Helper>,
    /// When its helper was started, until it says its first word.
    silent: Option<Instant>,
    /// The phone's folder.
    dir: PhoneDir,
    /// The page shows them (else they were opened for an export alone, or to prepare the phone).
    shown: bool,
    view: Box<FilesView>,
    /// What waits for an answer, by its number, with the page's request.
    asked: Asks,
    /// Exports that wait for the listing.
    exports: Vec<(What, bool, Option<u32>)>,
    /// Saves whose place is known and that wait for it, their helper gone while the dialog was open.
    saves: Vec<(What, To, Out, Option<u32>)>,
    /// Dialogs open for them.
    dialogs: u32,
    /// A flash is being read since.
    busy: Option<Instant>,
    /// The running phone's flash is read again at.
    nudge: Option<Instant>,
    /// Its helper ended while the program was out of sight.
    lost: bool,
}

/// The phones whose files are open, by the key the page opened each with.
pub(super) struct PhoneFiles {
    /// How a helper is started; none: no phone's files are read here.
    starter: Option<Arc<dyn Starter>>,
    open: BTreeMap<String, Open>,
    next: u32,
}

impl PhoneFiles {
    /// None open, read by the helpers of `starter`.
    pub(super) fn new(starter: Option<Arc<dyn Starter>>) -> PhoneFiles {
        PhoneFiles {
            starter,
            open: BTreeMap::new(),
            next: 0,
        }
    }

    /// Whether a phone's files can be read here.
    pub(super) const fn here(&self) -> bool {
        self.starter.is_some()
    }

    /// Whether a phone's files are open.
    pub(super) fn any(&self) -> bool {
        !self.open.is_empty()
    }

    fn number(&mut self) -> u32 {
        self.next = self.next.wrapping_add(1);
        self.next
    }

    /// The helper of `key`'s files, where one runs.
    fn helper(&self, key: &str) -> Option<&Helper> {
        self.open.get(key)?.helper.as_ref()
    }
}

/// The running phone's flash as its helper takes it.
pub(in crate::native) fn asked_of(f: &FilesFeed<'_>, unix_ms: u64) -> (Ask, Vec<u8>) {
    let dropped = |state| (Ask::Dropped { state }, Vec::new());
    let f = match f {
        FilesFeed::Restored => return dropped(FilesState::AfterSnapshot),
        FilesFeed::NoFiles => return dropped(FilesState::Ready),
        FilesFeed::Images(v) => return (Ask::Images, v.bytes()),
        FilesFeed::Card(file, guest_us) => return (Ask::Card { guest_us: *guest_us }, file.to_vec()),
        FilesFeed::Sim(card) => return (Ask::Sim, card.unwrap_or_default().to_vec()),
        FilesFeed::Flash(f) => f,
    };
    let mut bytes = Vec::with_capacity(f.blocks.len() * BLOCK);
    for b in f.blocks.iter() {
        bytes.extend_from_slice(f.memory.block(*b));
    }
    let block = |b: usize| u32::try_from(b).unwrap_or(u32::MAX);
    let flash = Flash {
        source: if f.kept {
            FilesSource::Kept
        } else {
            FilesSource::Session
        },
        at: Some(unix_ms),
        whole: f.whole,
        blocks: f.blocks.iter().map(|b| block(*b)).collect(),
        running: f.running,
        paused: f.paused,
        followed: f.followed,
        guest_us: f.guest_us,
        changed: f.changed.iter().map(|(b, us)| (block(*b), *us)).collect(),
    };
    (Ask::Flash(flash), bytes)
}

/// A listing without files, as it is being read or could not be.
fn empty(key: &str, state: FilesState, error: Option<&str>) -> Box<FilesView> {
    Box::new(FilesView {
        key: key.to_owned(),
        state,
        error: error.map(str::to_owned),
        ..FilesView::default()
    })
}

/// A file's bytes that could not be had, and why.
fn no_bytes(key: &str, id: String, why: &str) -> Event {
    Event::FileBytes {
        key: key.to_owned(),
        id,
        mime: None,
        total: None,
        error: Some(why.to_owned()),
    }
}

impl Core {
    /// Whether `key` names the running phone (empty, or its own).
    fn is_running(&self, key: &str) -> bool {
        self.phone.as_ref().is_some_and(|p| {
            key.is_empty()
                || cards::RowKey::parse(key)
                    .folder()
                    .is_some_and(|slug| Path::new(p.dir()).file_name().is_some_and(|n| n == slug))
        })
    }

    /// `open_files`.
    pub(super) fn open_files(&mut self, key: &str) {
        if let Some(o) = self.files.open.get_mut(key).filter(|o| o.helper.is_some()) {
            o.shown = true;
            let v = o.view.clone();
            self.post(&Event::Files(v));
            return;
        }
        self.start_files(key, true);
    }

    /// `refresh_files`.
    pub(super) fn refresh_files(&mut self, key: &str) {
        let reads = |o: &Open| o.helper.is_some() && o.silent.is_none();
        match self.files.open.get(key).map(|o| (reads(o), o.shown)) {
            Some((true, _)) => self.read_files(key),
            Some((false, shown)) => {
                self.start_files(key, shown);
            }
            None => {}
        }
    }

    /// `close_files`: a save under way goes on.
    pub(super) fn close_files(&mut self, key: &str) {
        if let Some(o) = self.files.open.get_mut(key) {
            o.shown = false;
            self.files_let_go(key);
        }
    }

    /// `cancel_files`: the save under way, and the exports that wait for the listing, which no helper was asked for yet.
    pub(super) fn cancel_files(&mut self, key: &str) {
        if let Some(h) = self.files.helper(key) {
            h.ask(Ask::Cancel);
        }
        let Some(o) = self.files.open.get_mut(key) else { return };
        for (a, _) in o.asked.values() {
            if let Asking::Bringing(b) = a {
                b.stop.store(true, Ordering::Relaxed);
            }
        }
        let saves = std::mem::take(&mut o.saves).into_iter().map(|(_, _, out, req)| {
            self.dialogs.dropped(&out.at);
            req
        });
        let waited: Vec<_> = std::mem::take(&mut o.exports)
            .into_iter()
            .map(|(.., req)| req)
            .chain(saves)
            .collect();
        for req in waited {
            let off = FilesSaved {
                key: key.to_owned(),
                cancelled: true,
                ..FilesSaved::default()
            };
            self.answer_files(req, &Event::FilesSaved(Box::new(off)));
        }
        self.files_let_go(key);
    }

    /// `file_bytes`.
    pub(super) fn file_bytes(&mut self, key: &str, id: String, max: Option<u32>, picture: bool) {
        let n = self.files.number();
        let req = self.serving;
        let Some(h) = self.files.helper(key) else {
            return self.post(&no_bytes(key, id, "This phone's files are not open"));
        };
        h.ask(Ask::Bytes {
            id: n,
            file: id.clone(),
            max,
            picture,
        });
        let since = Instant::now();
        self.files_asked(key, n, Asking::Bytes { file: id, since }, req);
    }

    /// `save_files`.
    pub(super) fn save_files(&mut self, key: &str, what: What) {
        if self.files.helper(key).is_none() {
            self.failed("This phone's files are not open");
            return;
        }
        self.name_save(key, what, false);
    }

    /// `export_files`: a phone whose files are not open is read for it.
    pub(super) fn export_files(&mut self, key: &str, what: What, zip: bool) {
        if self.files.helper(key).is_none() {
            let shown = self.files.open.get(key).is_some_and(|o| o.shown);
            if !self.start_files(key, shown) {
                let why = self.files.open.get(key).and_then(|o| o.view.error.clone());
                self.failed(why.unwrap_or_else(|| UNREAD.to_owned()));
                self.files_let_go(key);
                return;
            }
        }
        let req = self.serving;
        let Some(o) = self.files.open.get_mut(key) else { return };
        if o.view.state == FilesState::Ready {
            return self.name_save(key, what, zip);
        }
        o.exports.push((what, zip, req));
        // files that could not be read are tried again
        if o.view.state == FilesState::Failed {
            self.read_files(key);
        }
    }

    fn files_asked(&mut self, key: &str, n: u32, a: Asking, req: Option<u32>) {
        if let Some(o) = self.files.open.get_mut(key) {
            o.asked.insert(n, (a, req));
        }
    }

    /// What a save would be called, asked before its dialog.
    fn name_save(&mut self, key: &str, what: What, zip: bool) {
        let n = self.files.number();
        let req = self.serving;
        if let Some(h) = self.files.helper(key) {
            h.ask(Ask::Plan {
                id: n,
                what: what.clone(),
            });
        }
        self.files_asked(key, n, Asking::Name { what, zip }, req);
    }

    /// Starts a helper for `key`'s files and gives it what it needs; whether it runs.
    fn start_files(&mut self, key: &str, shown: bool) -> bool {
        self.unfollow(key);
        let number = self.files.number();
        let before = self.files.open.remove(key);
        let dir = if self.is_running(key) {
            self.phone.as_ref().map(|p| PhoneDir::new(PathBuf::from(p.dir())))
        } else {
            self.dir_for(key)
        };
        let started = match (&self.files.starter, &dir) {
            (None, _) => Err(NO_HELPER.to_owned()),
            (_, None) => Err("No phone is running".to_owned()),
            (Some(starter), Some(_)) => {
                let (me, at) = (self.me.clone(), key.to_owned());
                let say = move |a: Option<(Answer, Vec<u8>)>| {
                    let _ = me.send(In::PhoneFiles(at.clone(), number, a.map(Box::new)));
                };
                Helper::start(&**starter, say).map_err(|e| format!("{UNREAD}: {e}"))
            }
        };
        let (helper, view) = match started {
            Ok(h) => (Some(h), empty(key, FilesState::Reading, None)),
            Err(why) => (None, empty(key, FilesState::Failed, Some(&why))),
        };
        let runs = helper.is_some();
        let (asked, exports, saves, dialogs) = before
            .map(|o| (o.asked, o.exports, o.saves, o.dialogs))
            .unwrap_or_default();
        // what is brought to the person's place needs no helper
        let (bringing, asked) = split(asked);
        let o = Open {
            number,
            helper,
            silent: runs.then(Instant::now),
            dir: dir.unwrap_or_else(|| PhoneDir::new(PathBuf::new())),
            shown,
            view: view.clone(),
            asked: bringing,
            exports,
            saves,
            dialogs,
            busy: None,
            nudge: None,
            lost: false,
        };
        self.files.open.insert(key.to_owned(), o);
        self.refuse_asked(key, asked);
        if shown {
            self.post(&Event::Files(view));
        }
        if runs {
            self.introduce(key);
            self.follow(key);
            self.read_files(key);
        }
        runs
    }

    /// Tells a new helper whose files it reads, and what tells the pre-built ones.
    fn introduce(&self, key: &str) {
        let Some((o, h)) = self.files.open.get(key).and_then(|o| Some((o, o.helper.as_ref()?))) else {
            return;
        };
        let slug = o.dir.slug();
        let (phones, _) = cards::cards(&self.folders, &self.facts);
        let card = phones.into_iter().find(|c| c.key == cards::phone_key(&slug));
        let record = phones::record_of(&o.dir);
        let card_drive = card.as_ref().and_then(|c| c.card_slot?.drive);
        let (name, model, firmware) = card.map(|c| (c.name, c.model, c.firmware)).unwrap_or_default();
        h.ask(Ask::Start {
            key: key.to_owned(),
            name,
            model,
            firmware,
            card_drive,
            elsewhere: record.as_ref().is_some_and(|r| r.imported),
        });
        if let Ok(tsv) = std::fs::read_to_string(o.dir.path.join(PREBUILT_FILE)) {
            h.ask(Ask::Prebuilt { tsv });
        } else if record.is_some()
            && let Some((path, factory)) = self.image_file(&slug)
        {
            h.ask(Ask::Image { path, factory });
        }
    }

    /// The flash image the phone in the folder `slug` was made from, where it is on this computer, and whether it is a
    /// die the factory made (one of a die cache's): then every file on it came with the phone.
    fn image_file(&self, slug: &str) -> Option<(PathBuf, bool)> {
        let f = self.folders.iter().find(|f| f.slug == slug)?;
        f.image(&self.facts).map(|i| (i.img.path.clone(), i.img.from_cache))
    }

    /// The running phone's flash goes to `key`'s helper from now on, where it is that phone's.
    fn follow(&mut self, key: &str) {
        if !self.is_running(key) {
            return;
        }
        self.services.files.retain(|(k, _)| k != key);
        if let Some(h) = self.files.helper(key) {
            self.services.files.push((key.to_owned(), h.sender()));
            let _ = self.with_phone(|p, _| p.files_anew());
        }
    }

    fn unfollow(&mut self, key: &str) {
        let was = self.services.files.len();
        self.services.files.retain(|(k, _)| k != key);
        if was > 0 && self.services.files.is_empty() {
            let _ = self.with_phone(|p, _| p.close_files());
        }
    }

    /// The phone's flash read now: the running phone's kept and handed over, a stopped one's from its folder, or its flash
    /// image where it has no memory of its own.
    pub(super) fn read_files(&mut self, key: &str) {
        if self.is_running(key) && self.with_phone(|p, host| p.read_files(host)) == Some(true) {
            return;
        }
        let Some((o, h)) = self.files.open.get(key).and_then(|o| Some((o, o.helper.as_ref()?))) else {
            return;
        };
        let dir = &o.dir;
        let finished = dir.finish();
        // the card first: its files are listed even where the phone's own memory can't be had
        if finished.is_ok() && dir.card().is_file() {
            h.ask(Ask::StillCard { path: dir.card() });
        }
        if finished.is_ok() && dir.has_die() {
            use ngfxe_emu_session::open::media::{SIM, beside};
            let sim = PathBuf::from(beside(&dir.die().to_string_lossy(), SIM));
            h.ask(Ask::StillSim { path: sim });
        }
        let ask = if let Err(why) = finished {
            Ask::Failed {
                why: format!("This phone's memory cannot be read now: {why}"),
            }
        } else if dir.has_die() {
            let saved = std::fs::read(dir.rtc())
                .ok()
                .and_then(|b| ngfxe_host::rtc::parse(&b).ok());
            Ask::Still {
                path: dir.die(),
                source: FilesSource::Kept,
                at: saved.and_then(|s| u64::try_from(s.saved_unix).ok()?.checked_mul(1_000)),
            }
        } else if let Some((path, _)) = self.image_file(&dir.slug()) {
            Ask::Still {
                path,
                source: FilesSource::Image,
                at: None,
            }
        } else {
            Ask::Failed {
                why: "This phone has no memory of its own, and its flash image is not here".to_owned(),
            }
        };
        h.ask(ask);
    }

    /// A phone opened while the files of the one before it are still open (it restarted): they are dropped and read
    /// again.
    pub(super) fn files_reopened(&mut self) {
        let keys: Vec<String> = self.files.open.keys().filter(|k| self.is_running(k)).cloned().collect();
        for key in keys {
            if let Some(h) = self.files.helper(&key) {
                h.ask(Ask::Dropped {
                    state: FilesState::AfterRestart,
                });
                self.follow(&key);
                self.read_files(&key);
            }
        }
    }

    /// The phone `key` just made: its pre-built files listed and kept while its flash image is here.
    pub(super) fn files_prepare(&mut self, key: &str) {
        let (phones, _) = cards::cards(&self.folders, &self.facts);
        let readable = phones.iter().any(|c| c.key == key && c.files);
        if readable && self.files.here() && !self.files.open.contains_key(key) {
            self.start_files(key, false);
        }
    }

    /// An answer of `key`'s helper (none: its process ended).
    pub(super) fn files_answer(&mut self, key: &str, number: u32, a: Option<Box<(Answer, Vec<u8>)>>) {
        let Some(o) = self.files.open.get_mut(key).filter(|o| o.number == number) else {
            return;
        };
        let Some(a) = a else {
            return self.files_fail(key);
        };
        let (a, bytes) = *a;
        o.silent = None;
        match a {
            Answer::Busy => o.busy = Some(Instant::now()),
            Answer::Idle => o.busy = None,
            Answer::View(v) => {
                o.view.clone_from(&v);
                if o.shown {
                    self.post(&Event::Files(v));
                }
                self.files_listed(key);
            }
            Answer::Prebuilt { tsv } => {
                // a folder deleted meanwhile is not made again
                if o.dir.path.join(RECORD_FILE).is_file() {
                    let _ = write_atomic(&o.dir.path.join(PREBUILT_FILE), tsv.as_bytes());
                }
            }
            Answer::Bytes { id, total, mime } => {
                if let Some((Asking::Bytes { file, .. }, req)) = o.asked.remove(&id) {
                    let e = Event::FileBytes {
                        key: key.to_owned(),
                        id: file,
                        mime: Some(mime).filter(|m| !m.is_empty()),
                        total,
                        error: None,
                    };
                    self.services.outlet.frame(blob_message(&event_json(&e, req), &bytes));
                }
                self.files_let_go(key);
            }
            Answer::Planned { id, name, one } => self.files_named(key, id, &name, one),
            Answer::Saving { id, mut saving } => {
                if let Some((Asking::Save(out), _)) = o.asked.get_mut(&id) {
                    out.of = saving.of;
                    // none is where the person said yet
                    if self.owns_picks && !out.one {
                        saving.done = 0;
                    }
                }
                if !saving.waiting.is_empty() && o.nudge.is_none() {
                    o.nudge = Some(Instant::now() + NUDGE);
                }
                self.post(&Event::FilesSaving(saving));
            }
            Answer::Saved { id, saved } => match o.asked.remove(&id) {
                Some((Asking::Save(out), req)) if self.owns_picks => self.bring_files(key, id, (out, req), saved),
                asked => {
                    self.answer_files(asked.and_then(|(_, r)| r), &Event::FilesSaved(saved));
                    self.files_let_go(key);
                }
            },
            Answer::Refused { id, why } => {
                if let Some((a, req)) = o.asked.remove(&id) {
                    self.files_refused(key, a, req, (&why, &why));
                }
                self.files_let_go(key);
            }
        }
    }

    /// What the helper wrote for `out` is brought to where the person said, on a thread of its own: the phone runs on.
    fn bring_files(&mut self, key: &str, id: u32, (out, req): (Out, Option<u32>), saved: Box<FilesSaved>) {
        // stopped before anything was there, or nothing to bring; an export's zip has its README where it has no file
        if saved.cancelled || (out.one && !out.at.is_file()) {
            self.dialogs.dropped(&out.at);
            let none = FilesSaved {
                files: 0,
                bytes: 0,
                name: String::new(),
                path: None,
                ..*saved
            };
            self.answer_files(req, &Event::FilesSaved(Box::new(none)));
            return self.files_let_go(key);
        }
        let (me, dialogs, at) = (self.me.clone(), Arc::clone(&self.dialogs), out.at.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, to) = (Arc::clone(&stop), key.to_owned());
        let spawned = std::thread::Builder::new()
            .name("ngfxe-files-out".to_owned())
            .spawn(move || {
                let all = files_at(&at);
                let (say, k) = (me.clone(), to.clone());
                let brought = move |files, bytes| {
                    let _ = say.send(In::FilesWay(k.clone(), id, Way::There(files, bytes)));
                    !stopped.load(Ordering::Relaxed)
                };
                let r = dialogs.bring(&at, Arc::new(brought));
                let _ = me.send(In::FilesWay(to, id, Way::Over(r, all)));
            });
        if spawned.is_err() {
            self.dialogs.dropped(&out.at);
            let message = "Nothing was saved: no thread to write the files".to_owned();
            self.answer_files(req, &Event::Failed { message });
            return self.files_let_go(key);
        }
        let there = (0, 0);
        let b = Bringing {
            out,
            saved,
            stop,
            there,
        };
        self.files_asked(key, id, Asking::Bringing(Box::new(b)), req);
    }

    /// How far the save `id` of `key`'s files is on its way to where the person said.
    pub(super) fn files_way(&mut self, key: &str, id: u32, way: Way) {
        let Some(o) = self.files.open.get_mut(key) else { return };
        let Some((Asking::Bringing(b), _)) = o.asked.get_mut(&id) else {
            return;
        };
        let (r, all) = match way {
            Way::There(files, bytes) => {
                let more = files != b.there.0;
                b.there = (files, bytes);
                if more && !b.out.one {
                    let saving = FilesSaving {
                        key: key.to_owned(),
                        done: files.min(b.out.of),
                        of: b.out.of,
                        waiting: Vec::new(),
                    };
                    self.post(&Event::FilesSaving(Box::new(saving)));
                }
                return;
            }
            Way::Over(r, all) => (r, all),
        };
        let Some((Asking::Bringing(b), req)) = o.asked.remove(&id) else {
            return;
        };
        let (stopped, there, mut saved) = (b.stop.load(Ordering::Relaxed), b.there, b.saved);
        let e = match r {
            Ok(at) => {
                saved.name = Path::new(&at)
                    .file_name()
                    .map_or_else(|| at.clone(), |n| n.to_string_lossy().into_owned());
                saved.path = Some(at);
                if stopped && !b.out.one && there.0 < all {
                    saved.cancelled = true;
                    saved.files = there.0.min(saved.files);
                    saved.bytes = there.1;
                }
                Event::FilesSaved(saved)
            }
            Err(_) if stopped => Event::FilesSaved(Box::new(FilesSaved {
                key: key.to_owned(),
                cancelled: true,
                ..FilesSaved::default()
            })),
            Err(why) => Event::Failed {
                message: cut_words(there.0, &why),
            },
        };
        self.answer_files(req, &e);
        self.files_let_go(key);
    }

    /// Posts `e` as the answer to the page's request `req`.
    fn answer_files(&mut self, req: Option<u32>, e: &Event) {
        let before = std::mem::replace(&mut self.serving, req);
        self.post(e);
        self.serving = before;
    }

    /// The listing came: the exports that waited for it go on, or are refused with it; files opened to prepare a phone are
    /// let go.
    fn files_listed(&mut self, key: &str) {
        let Some(o) = self.files.open.get_mut(key) else { return };
        let why = match o.view.state {
            FilesState::Ready => None,
            FilesState::Failed => Some(o.view.error.clone().unwrap_or_else(|| UNREAD.to_owned())),
            FilesState::Reading | FilesState::AfterSnapshot | FilesState::AfterRestart => return,
        };
        for (what, to, out, req) in std::mem::take(&mut o.saves) {
            match &why {
                None => self.save_to(key, what, to, out, req),
                Some(why) => self.files_refused(key, Asking::Save(out), req, (why, why)),
            }
        }
        let Some(o) = self.files.open.get_mut(key) else { return };
        for (what, zip, req) in std::mem::take(&mut o.exports) {
            let before = std::mem::replace(&mut self.serving, req);
            match &why {
                None => self.name_save(key, what, zip),
                Some(why) => self.failed(why.clone()),
            }
            self.serving = before;
        }
        self.files_let_go(key);
    }

    /// A save's name is known: the host asks where it goes.
    fn files_named(&mut self, key: &str, id: u32, name: &str, one: bool) {
        let Some(o) = self.files.open.get_mut(key) else { return };
        let Some((Asking::Name { what, zip }, req)) = o.asked.remove(&id) else {
            return;
        };
        let ask = match &what {
            What::Files(..) if one => Dialog::save_file(name),
            What::Files(ids, None) => Dialog::save_files(ids.len()),
            What::Files(_, Some(_)) => Dialog::save_as_files(name),
            What::Everything(..) if zip => Dialog::export_zip(&format!("{name}.zip")),
            What::Everything(..) => Dialog::export_everything(),
        };
        let dir = savesfile::read(&self.roots.config, &o.dir.slug());
        o.dialogs += 1;
        let asked = Asked::PhoneFiles {
            key: key.to_owned(),
            what,
            one,
            zip,
        };
        let before = std::mem::replace(&mut self.serving, req);
        if !self.ask(asked, Dialog { dir, ..ask }) {
            self.files_dialog_over(key);
        }
        self.serving = before;
    }

    fn files_dialog_over(&mut self, key: &str) {
        if let Some(o) = self.files.open.get_mut(key) {
            o.dialogs = o.dialogs.saturating_sub(1);
        }
        self.files_let_go(key);
    }

    /// The dialog's answer for a save of `key`'s files: where it goes (none: given up).
    pub(super) fn files_to(&mut self, key: &str, what: What, (one, zip): (bool, bool), chosen: Option<PathBuf>) {
        let req = self.serving;
        let Some(chosen) = chosen else {
            self.post(&Event::FilesSaved(Box::new(FilesSaved {
                key: key.to_owned(),
                cancelled: true,
                ..FilesSaved::default()
            })));
            return self.files_dialog_over(key);
        };
        let Some(o) = self.files.open.get(key) else {
            self.dialogs.dropped(&chosen);
            return self.failed(UNREAD);
        };
        let (slug, shown, reads) = (o.dir.slug(), o.shown, o.helper.is_some());
        let beside = chosen.parent().map(Path::to_owned);
        let out = Out {
            at: chosen.clone(),
            one: one || zip,
            of: 0,
        };
        let (to, folder) = match (&what, one, zip) {
            (What::Files(..), true, _) => (To::File(chosen), beside),
            (What::Files(..), false, _) => (To::Folder(chosen.clone()), Some(chosen)),
            (What::Everything(..), _, true) => (To::Zip(chosen), beside),
            (What::Everything(..), _, false) => (To::NewFolder(chosen.clone()), Some(chosen)),
        };
        // a folder not remembered is asked for again: nothing lost
        if let Some(folder) = folder.filter(|_| !self.owns_picks) {
            let _ = savesfile::save(&self.roots.config, &slug, &folder);
        }
        if reads {
            self.save_to(key, what, to, out, req);
        } else if self.start_files(key, shown) {
            // its helper was ended while the dialog was open, as a system may that is short of memory
            if let Some(o) = self.files.open.get_mut(key) {
                o.saves.push((what, to, out, req));
            }
        } else {
            self.files_refused(key, Asking::Save(out), req, (UNREAD, UNREAD));
        }
        self.files_dialog_over(key);
    }

    /// Asks `key`'s helper for a save whose place is known.
    fn save_to(&mut self, key: &str, what: What, to: To, out: Out, req: Option<u32>) {
        let n = self.files.number();
        if let Some(h) = self.files.helper(key) {
            h.ask(Ask::Save { id: n, what, to });
        }
        self.files_asked(key, n, Asking::Save(out), req);
    }

    /// What has waited long enough: a helper that says no word or reads too long ended, the running phone's flash read
    /// again for a save that waits.
    pub(super) fn files_tick(&mut self) {
        // out of sight the system may hold a helper up, or end it
        if self.files.open.is_empty() || self.away.is_some() {
            return;
        }
        let now = Instant::now();
        let late = |t: Instant| now.saturating_duration_since(t) >= READ;
        let begins = self.files.starter.as_ref().map_or(READ, |s| s.begins());
        let mute = |t: Instant| now.saturating_duration_since(t) >= begins;
        let (mut ended, mut again) = (Vec::new(), Vec::new());
        for (key, o) in &mut self.files.open {
            if o.silent.is_some_and(mute) || o.busy.is_some_and(late) || preview_late(&mut o.asked, now) {
                ended.push(key.clone());
            } else if o.nudge.is_some_and(|t| now >= t) {
                o.nudge = None;
                again.push(key.clone());
            }
        }
        for key in ended {
            self.files_fail(&key);
        }
        for key in again {
            self.read_files(&key);
        }
    }

    /// The program is in sight again: a helper's time starts anew, and one that the system ended meanwhile is started again.
    pub(super) fn files_back(&mut self) {
        let now = Instant::now();
        let mut lost = Vec::new();
        for (key, o) in &mut self.files.open {
            if std::mem::take(&mut o.lost) {
                lost.push((key.clone(), o.shown));
            }
            for since in [&mut o.silent, &mut o.busy].into_iter().flatten() {
                *since = now;
            }
            for (a, _) in o.asked.values_mut() {
                if let Asking::Bytes { since, .. } = a {
                    *since = now;
                }
            }
        }
        for (key, shown) in lost {
            self.start_files(&key, shown);
        }
    }

    /// The helper died, or was too slow: ended, its requests refused, and the listing says so.
    fn files_fail(&mut self, key: &str) {
        self.unfollow(key);
        let Some(o) = self.files.open.get_mut(key) else { return };
        o.helper = None;
        o.lost = self.away.is_some();
        o.silent = None;
        o.busy = None;
        o.nudge = None;
        o.view = empty(key, FilesState::Failed, Some(UNREAD));
        let (shown, v) = (o.shown, o.view.clone());
        let (bringing, asked) = split(std::mem::take(&mut o.asked));
        o.asked = bringing;
        self.refuse_asked(key, asked);
        if shown {
            self.post(&Event::Files(v));
        }
        self.files_listed(key);
    }

    /// What was asked of a helper that is no more.
    fn refuse_asked(&mut self, key: &str, asked: Asks) {
        for (a, req) in asked.into_values() {
            self.files_refused(key, a, req, ("This file could not be read", UNREAD));
        }
    }

    /// The answer to what was asked and is not done: a file's bytes for the first reason, a save for the second, and
    /// nothing is left where it was to go.
    fn files_refused(&mut self, key: &str, a: Asking, req: Option<u32>, (bytes, save): (&str, &str)) {
        let e = match a {
            Asking::Bytes { file, .. } => no_bytes(key, file, bytes),
            Asking::Name { .. } => Event::Failed {
                message: save.to_owned(),
            },
            Asking::Save(out) => {
                self.dialogs.dropped(&out.at);
                Event::Failed {
                    message: save.to_owned(),
                }
            }
            // on its way: it answers for itself
            Asking::Bringing(_) => return,
        };
        self.answer_files(req, &e);
    }

    /// Files nobody shows and nothing is asked of are let go, their helper ended.
    fn files_let_go(&mut self, key: &str) {
        let done = self.files.open.get(key).is_some_and(|o| {
            !o.shown
                && o.asked.is_empty()
                && o.exports.is_empty()
                && o.saves.is_empty()
                && o.dialogs == 0
                && o.view.state != FilesState::Reading
        });
        if done {
            self.unfollow(key);
            self.files.open.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_s_wait_does_not_count_while_a_save_runs() {
        let t = Instant::now();
        let bytes = |since| {
            let file = String::from("a");
            (Asking::Bytes { file, since }, None)
        };
        let mut asked = BTreeMap::from([(1, bytes(t))]);
        assert!(!preview_late(&mut asked, t + READ / 2));
        assert!(preview_late(&mut asked, t + READ));
        let out = Out {
            at: PathBuf::new(),
            one: false,
            of: 0,
        };
        // a save to a slow folder: the helper answers nothing for a minute, and is not ended
        let mut asked = BTreeMap::from([(1, bytes(t)), (2, (Asking::Save(out), None))]);
        let minute = t + Duration::from_secs(60);
        assert!(!preview_late(&mut asked, t + READ) && !preview_late(&mut asked, minute));
        // saved: the preview has its own time from there
        asked.remove(&2);
        assert!(!preview_late(&mut asked, minute + READ / 2));
        assert!(preview_late(&mut asked, minute + READ));
    }
}
