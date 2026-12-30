// SPDX-License-Identifier: MPL-2.0

//! The files helper: the process the desktop app reads one phone's files in, and saves them from. It is the app's own
//! program started in this mode, so a phone's flash that breaks a reader ends this process, never the app and the phone
//! that runs in it. It reads what it is asked from its standard input ([`super::wire`]), answers on its standard output,
//! and ends when its input does.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::time::Instant;

use ngfxe_media_image::preview;

use super::disk::{self, Meanwhile};
use super::read_flash;
use super::wire::{self, Answer, Ask, Flash, What};
use crate::batch::{About, Batch};
use crate::reader::{CARD_MAX, GONE, Head, MadeFrom, Reader, SIM_MAX};

/// The helper's state.
struct Helper<W> {
    reader: Reader,
    about: About,
    elsewhere: bool,
    out: W,
    rx: Receiver<(Ask, Vec<u8>)>,
    /// What came while a save ran and waits for its end.
    later: Vec<(Ask, Vec<u8>)>,
    /// The save under way, and whether it was stopped.
    saving: Option<u32>,
    stopped: bool,
    /// The last [`Meanwhile::go_on`] took a flash, or what else a save waits for: [`Meanwhile::flash`] has it already.
    came: bool,
    /// The app is gone: nothing more to do.
    gone: bool,
}

/// Runs the helper over `input` and `out` until `input` ends.
pub fn run(input: impl Read + Send + 'static, out: impl Write) {
    let (tx, rx) = channel();
    // the asks read off the pipe as they come, so the app never waits to hand over a flash
    let reading = std::thread::Builder::new()
        .name("ngfxe-files-in".to_owned())
        .spawn(move || {
            let mut input = std::io::BufReader::with_capacity(1 << 16, input);
            while let Ok(Some(m)) = wire::read::<Ask>(&mut input) {
                if tx.send(m).is_err() {
                    break;
                }
            }
        });
    if reading.is_err() {
        return;
    }
    let mut h = Helper {
        reader: Reader::new(""),
        about: About::default(),
        elsewhere: false,
        out,
        rx,
        later: Vec::new(),
        saving: None,
        stopped: false,
        came: false,
        gone: false,
    };
    while !h.gone {
        let m = if h.later.is_empty() {
            match h.rx.recv() {
                Ok(m) => m,
                Err(_) => break,
            }
        } else {
            h.later.remove(0)
        };
        h.take(m.0, m.1);
    }
}

/// The file at `path`, of at most `most` bytes (a memory card's).
fn read_up_to(path: &Path, most: usize) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > most as u64 {
        return Err("it is larger than any memory card".to_owned());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

/// The person's day as a name carries it.
fn today() -> String {
    let (y, m, d) = ngfxe_host::local::today();
    format!("{y:04}-{m:02}-{d:02}")
}

impl<W: Write> Helper<W> {
    fn answer(&mut self, a: &Answer, bytes: &[&[u8]]) {
        self.gone |= wire::write(&mut self.out, a, bytes).is_err();
    }

    /// A flash read: the app told when it begins and when it is done, then the listing where it changed.
    fn reading(&mut self, f: impl FnOnce(&mut Reader)) {
        self.answer(&Answer::Busy, &[]);
        f(&mut self.reader);
        if let Some(v) = self.reader.news() {
            self.answer(&Answer::View(Box::new(v)), &[]);
        }
        self.answer(&Answer::Idle, &[]);
    }

    fn batch(&mut self, what: &What) -> Batch {
        self.about.today = today();
        let key = self.reader.key().to_owned();
        match what {
            What::Files(ids, personal) => Batch::save(&self.reader, &key, ids, personal.as_deref(), &self.about),
            What::Everything(chosen) => Batch::export(&self.reader, &key, chosen, &self.about),
        }
    }

    fn take(&mut self, ask: Ask, bytes: Vec<u8>) {
        match ask {
            Ask::Start {
                key,
                name,
                model,
                firmware,
                card_drive,
                elsewhere,
            } => {
                self.reader = Reader::new(&key);
                self.reader.card_drive(card_drive);
                self.elsewhere = elsewhere;
                self.about = About {
                    name,
                    model,
                    firmware,
                    today: String::new(),
                };
            }
            Ask::Images => self.reading(|r| r.images(bytes)),
            Ask::Flash(f) => self.reading(|r| r.flash(head(f), bytes)),
            Ask::Still { path, source, at } => self.reading(|r| match read_flash(&path) {
                Ok(flash) => {
                    let h = Head {
                        source,
                        at,
                        whole: true,
                        followed: true,
                        ..Head::default()
                    };
                    if let Some(images) = flash.images {
                        r.images(images);
                    }
                    r.flash(h, flash.bytes);
                }
                Err(e) => r.failed(&format!("This phone's memory could not be read: {e}")),
            }),
            Ask::Card { guest_us } => self.reading(|r| r.card(Some(&bytes), guest_us)),
            Ask::StillCard { path } => self.reading(|r| {
                if let Ok(b) = read_up_to(&path, CARD_MAX) {
                    r.card(Some(&b), 0);
                }
            }),
            Ask::Sim => self.reading(|r| r.sim(Some(&bytes[..]).filter(|b| !b.is_empty()))),
            Ask::StillSim { path } => self.reading(|r| {
                // one that is there and can't be read holds no card
                let card = path.exists().then(|| read_up_to(&path, SIM_MAX).unwrap_or_default());
                r.sim(card.as_deref());
            }),
            Ask::Prebuilt { tsv } => self.reading(|r| r.prebuilt(&tsv)),
            Ask::Image { path, factory } => {
                let from = if factory {
                    MadeFrom::Factory
                } else {
                    MadeFrom::Elsewhere
                };
                let mut made = None;
                self.reading(|r| made = read_flash(&path).and_then(|f| r.prebuilt_of(&f.bytes, from)).ok());
                // an image without a file store tells nothing apart, and the listing says so
                if let Some(tsv) = made {
                    self.answer(&Answer::Prebuilt { tsv }, &[]);
                }
            }
            Ask::Dropped { state } => self.reading(|r| r.dropped(state)),
            Ask::Failed { why } => self.reading(|r| r.failed(&why)),
            Ask::Bytes {
                id,
                file,
                picture: true,
                ..
            } => self.picture(id, &file),
            Ask::Bytes { id, file, max, .. } => self.bytes(id, &file, max),
            Ask::Plan { id, what } => {
                let b = self.batch(&what);
                let one = b.only().is_some();
                self.answer(&Answer::Planned { id, name: b.name, one }, &[]);
            }
            Ask::Save { id, what, to } => {
                let mut b = self.batch(&what);
                self.saving = Some(id);
                self.stopped = false;
                let elsewhere = self.elsewhere;
                let r = disk::save(&mut b, &to, elsewhere, self);
                self.saving = None;
                match r {
                    Ok(s) => self.answer(&Answer::Saved { id, saved: Box::new(s) }, &[]),
                    Err(why) => self.answer(&Answer::Refused { id, why }, &[]),
                }
            }
            Ask::Cancel => self.stopped = true,
        }
    }

    fn bytes(&mut self, id: u32, file: &str, max: Option<u32>) {
        let mime = self.reader.held(file).map_or("", |h| h.kind.mime()).to_owned();
        let r = self.reader.bytes(file, max).map(|(b, total)| (b.into_owned(), total));
        match r {
            Ok((b, total)) => self.answer(&Answer::Bytes { id, total, mime }, &[&b]),
            Err(why) => self.answer(&Answer::Refused { id, why }, &[]),
        }
    }

    /// A file's picture, decoded here: this process is the one a hostile file may end.
    fn picture(&mut self, id: u32, file: &str) {
        let packed = match self.reader.held(file) {
            Some(h) => preview(h.kind, &h.data)
                .map(|p| p.pack())
                .map_err(|r| r.code().to_owned()),
            None => Err(GONE.to_owned()),
        };
        match packed {
            Ok(b) => {
                let mime = String::new();
                self.answer(&Answer::Bytes { id, total: None, mime }, &[&b]);
            }
            Err(why) => self.answer(&Answer::Refused { id, why }, &[]),
        }
    }

    /// What came while a save runs: the flash, a file's bytes and a stop at once, the rest after it. Whether the files
    /// were read again.
    fn between(&mut self, ask: Ask, bytes: Vec<u8>) -> bool {
        match ask {
            Ask::Images
            | Ask::Flash(_)
            | Ask::Card { .. }
            | Ask::Sim
            | Ask::Dropped { .. }
            | Ask::Failed { .. }
            | Ask::Prebuilt { .. } => {
                self.take(ask, bytes);
                true
            }
            Ask::Bytes { .. } | Ask::Plan { .. } | Ask::Cancel => {
                self.take(ask, bytes);
                false
            }
            Ask::Save { id, .. } => {
                let why = "Another save of this phone's files is under way".to_owned();
                self.answer(&Answer::Refused { id, why }, &[]);
                false
            }
            Ask::Start { .. }
            | Ask::Still { .. }
            | Ask::StillCard { .. }
            | Ask::StillSim { .. }
            | Ask::Image { .. } => {
                self.later.push((ask, bytes));
                false
            }
        }
    }
}

impl<W: Write> Meanwhile for Helper<W> {
    fn reader(&self) -> &Reader {
        &self.reader
    }

    fn go_on(&mut self, b: &Batch) -> bool {
        if let Some(id) = self.saving {
            let saving = Box::new(b.progress());
            self.answer(&Answer::Saving { id, saving }, &[]);
        }
        self.came = false;
        loop {
            match self.rx.try_recv() {
                Ok((ask, bytes)) => self.came |= self.between(ask, bytes),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.gone = true;
                    break;
                }
            }
        }
        !self.stopped && !self.gone
    }

    fn flash(&mut self, until: Instant) -> bool {
        if std::mem::take(&mut self.came) {
            return true;
        }
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok((ask, bytes)) => {
                    if self.between(ask, bytes) || self.stopped {
                        return true;
                    }
                }
                Err(RecvTimeoutError::Timeout) => return false,
                Err(RecvTimeoutError::Disconnected) => {
                    self.gone = true;
                    return false;
                }
            }
        }
    }
}

fn head(f: Flash) -> Head {
    Head {
        source: f.source,
        at: f.at,
        whole: f.whole,
        blocks: f.blocks,
        running: f.running,
        paused: f.paused,
        followed: f.followed,
        guest_us: f.guest_us,
        changed: f.changed,
    }
}
