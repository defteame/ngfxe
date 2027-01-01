// SPDX-License-Identifier: MPL-2.0

//! A phone's memory card on the desktop: put in (new, from the files, the folder or the image the host's dialog gives, or the one
//! taken out), taken out, and saved as a raw image. The phone's folder keeps both cards
//! (`ngfxe_app_shell::native::folders::PhoneDir::move_cards`), by the rule both hosts have
//! (`ngfxe_app_model::folder::card_steps`). A card is read and made off the core's thread. The files on the card in the slot
//! change as a card reader changes them, the phone switched off: files put into one of its folders, a folder made, files
//! and folders deleted (`ngfxe_app_files::card`).

use std::path::PathBuf;

use ngfxe_app_files::card::{Image, add_files, add_folder, delete_files, delete_folders};
use ngfxe_app_files::native::card::{from_files, from_image, given, now};
use ngfxe_app_model::command::Notice;
use ngfxe_app_model::files::{FileHeld, FolderHeld};
use ngfxe_app_model::folder::{CardFrom, NO_CARD, card_steps};
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::native::dialogs::{Ask, written_by};
use ngfxe_app_shell::native::folders::{PhoneDir, write_atomic};

use super::files::Asked;
use super::{Core, In};
use crate::native::copies::Copies;

/// What is said of a phone that runs: its battery lies over the card.
const RUNS: &str = "Memory card: the phone runs: stop it first";
/// What is said of a change that names what is not on the card: a phone's own memory is never written from outside.
const FOLDER_ELSEWHERE: &str = "Memory card: that folder is not on it";
const FILE_ELSEWHERE: &str = "Memory card: that file is not on it";
/// What is said of a phone that is not there, or has no slot.
const NONE: &str = "Memory card: that phone is no longer here, or has no slot for one";

impl Core {
    /// The folder of the phone `key`, which has a slot and does not run; else it is said why not.
    fn card_dir(&self, key: &str) -> Option<PhoneDir> {
        let slot = |f: &&ngfxe_app_shell::cards::FolderFacts| {
            let m = f.machine(&self.facts).and_then(|i| i.machine.as_ref());
            f.key() == key && m.is_some_and(|m| m.face.card_slot)
        };
        let dir = self.folders.iter().find(slot).and_then(|_| self.dir_for(key));
        let Some(dir) = dir else {
            self.failed(NONE);
            return None;
        };
        if self
            .phone
            .as_ref()
            .is_some_and(|p| dir.path == std::path::Path::new(p.dir()))
        {
            self.failed(RUNS);
            return None;
        }
        Some(dir)
    }

    /// *Insert card…* (`Command::MakeCard`): what the host's dialog has to give is asked for, the phone running on if it runs.
    pub(super) fn make_card(&mut self, from: CardFrom, mb: u32) {
        match Ask::card(from) {
            Some(ask) => {
                self.ask(Asked::Card(from, mb), ask);
            }
            None => self.card_of(from, mb, Vec::new(), &Copies::default()),
        }
    }

    /// The card made of what the dialog gave, off this thread.
    pub(super) fn card_of(&mut self, from: CardFrom, mb: u32, paths: Vec<PathBuf>, copies: &Copies) {
        if paths.is_empty() && Ask::card(from).is_some() {
            // a dialog given up
            self.post(&Event::MemoryCard {
                key: String::new(),
                done: false,
                put: Vec::new(),
            });
            return;
        }
        let (me, req, copies) = (self.me.clone(), self.serving, copies.clone());
        let spawned = std::thread::Builder::new()
            .name("ngfxe-card".to_owned())
            .spawn(move || {
                let _copies = copies;
                let made = match (from, paths.first()) {
                    (CardFrom::Image, Some(p)) => from_image(p),
                    _ => from_files(mb, &paths),
                };
                let _ = me.send(In::CardMade(made.map(|c| c.to_file()), req));
            });
        if spawned.is_err() {
            self.failed("Memory card: no thread to make it");
        }
    }

    /// The card made, kept until it goes in, or why not.
    pub(super) fn card_made(&mut self, made: Result<Vec<u8>, String>) {
        match made {
            Ok(b) => {
                self.made_card = Some(b);
                self.post(&Event::MemoryCard {
                    key: String::new(),
                    done: true,
                    put: Vec::new(),
                });
            }
            Err(why) => self.failed(why),
        }
    }

    /// The card made last, or the one taken out, put in (`Command::InsertCard`).
    pub(super) fn insert_card(&mut self, key: &str, from: CardFrom, replace: bool) {
        let new = self.made_card.take().filter(|_| from != CardFrom::Out);
        if new.is_none() && from != CardFrom::Out {
            self.failed("Memory card: there is none to put in");
            return;
        }
        self.move_cards(key, Some(from), replace, new.as_deref());
    }

    /// *Take out* (`Command::TakeOutCard`).
    pub(super) fn take_out_card(&mut self, key: &str, replace: bool) {
        self.move_cards(key, None, replace, None);
    }

    /// The cards moved as both hosts' rule says, where the phone still does not run.
    fn move_cards(&mut self, key: &str, from: Option<CardFrom>, replace: bool, new: Option<&[u8]>) {
        let Some(dir) = self.card_dir(key) else { return };
        // a phone that was just stopped has its last state on the way to its folder
        if let Some(words) = crate::keeper_wait::given_up(self.services.keeper.wait_written()) {
            self.failed(words);
            return;
        }
        let done = dir.finish().and_then(|()| {
            let (is_in, is_out) = (dir.card().exists(), dir.card_out().exists());
            let steps = card_steps(from, is_in, is_out, replace).map_err(str::to_owned)?;
            dir.move_cards(steps, new)
        });
        match done {
            Ok(()) => {
                self.cards_again(&dir);
                self.post(&Event::MemoryCard {
                    key: key.to_owned(),
                    done: true,
                    put: Vec::new(),
                });
            }
            Err(why) => self.failed(format!("Memory card: {}", crate::refusals::after_colon(&why))),
        }
    }

    /// *Add files…* into a folder of a card (`Command::PickCardFiles`): the host's dialog asks for them, a running phone running on.
    pub(super) fn pick_card_files(&mut self) {
        match Ask::card(CardFrom::Files) {
            Some(ask) => {
                self.ask(Asked::CardFiles, ask);
            }
            None => self.failed("Memory card: this host has no dialog for files"),
        }
    }

    /// The files the dialog gave, kept for the next `Command::CardAdd`; none: it was given up.
    pub(super) fn card_files_picked(&mut self, paths: Vec<PathBuf>, copies: &Copies) {
        let done = !paths.is_empty();
        self.card_files = (paths, copies.clone());
        self.post(&Event::MemoryCard {
            key: String::new(),
            done,
            put: Vec::new(),
        });
    }

    /// The files picked last put into `folder` of the card of the phone `key`, which does not run, or with none each into
    /// its kind's own (`Command::CardAdd`).
    pub(super) fn card_add(&mut self, key: &str, folder: Option<&FolderHeld>) {
        let (paths, _copies) = std::mem::take(&mut self.card_files);
        if paths.is_empty() {
            self.failed("Memory card: no files to put on it");
            return;
        }
        if folder.is_some_and(|f| !f.card) {
            self.failed(FOLDER_ELSEWHERE);
            return;
        }
        self.change_card(key, |image| {
            let files = given(&paths)?;
            add_files(image, folder.map(|f| f.path.as_slice()), &files, now()?)
        });
    }

    /// A folder `name` made in `folder` of the card of the phone `key`, which does not run (`Command::CardFolder`).
    pub(super) fn card_folder(&mut self, key: &str, folder: &FolderHeld, name: &str) {
        if !folder.card {
            self.failed(FOLDER_ELSEWHERE);
            return;
        }
        self.change_card(key, |image| Ok(vec![add_folder(image, &folder.path, name, now()?)?]));
    }

    /// `files`, and `folders` with all there is in them, deleted from the card of the phone `key`, which does not run
    /// (`Command::CardDelete`).
    pub(super) fn card_delete(&mut self, key: &str, files: &[FileHeld], folders: &[FolderHeld]) {
        if files.iter().any(|f| !f.card) {
            self.failed(FILE_ELSEWHERE);
            return;
        }
        if folders.iter().any(|f| !f.card) {
            self.failed(FOLDER_ELSEWHERE);
            return;
        }
        let named: Vec<(Vec<String>, String)> = files.iter().map(|f| (f.folder.clone(), f.name.clone())).collect();
        let folders: Vec<Vec<String>> = folders.iter().map(|f| f.path.clone()).collect();
        self.change_card(key, |image| {
            delete_files(image, &named)?;
            delete_folders(image, &folders)?;
            Ok(Vec::new())
        });
    }

    /// The card in the slot of the phone `key`, which does not run, changed by `change` (the paths it put on the card) and
    /// its file written whole; the phones and the phone's files, where they are open, read again.
    fn change_card(&mut self, key: &str, change: impl FnOnce(&mut Image) -> Result<Vec<String>, String>) {
        let Some(dir) = self.card_dir(key) else { return };
        // a phone that was just stopped has its last state, and its card, on the way to its folder
        if let Some(words) = crate::keeper_wait::given_up(self.services.keeper.wait_written()) {
            self.failed(words);
            return;
        }
        let done = dir.finish().and_then(|()| {
            let file = std::fs::read(dir.card()).map_err(|_| NO_CARD.to_owned())?;
            let mut image = Image::open(&file).map_err(|e| e.to_string())?;
            let put = change(&mut image)?;
            write_atomic(&dir.card(), &image.to_file()).map_err(|e| e.to_string())?;
            Ok(put)
        });
        match done {
            Ok(put) => {
                self.cards_again(&dir);
                self.read_files(key);
                self.post(&Event::MemoryCard {
                    key: key.to_owned(),
                    done: true,
                    put,
                });
            }
            Err(why) => self.failed(format!("Memory card: {}", crate::refusals::after_colon(&why))),
        }
    }

    /// The cards of the phone in `dir` read again, and the phones listed.
    pub(super) fn cards_again(&mut self, dir: &PhoneDir) {
        let slug = dir.slug();
        if let Some(f) = self.folders.iter_mut().find(|f| f.slug == slug) {
            f.cards = dir.card_slot();
        }
        self.library();
    }

    /// *Save card image…* (`Command::SaveCard`): where it goes asked of the save dialog.
    pub(super) fn save_card(&mut self, key: &str, name: &str) {
        let dir = if key.is_empty() {
            self.phone.as_ref().map(|p| PhoneDir::new(PathBuf::from(p.dir())))
        } else {
            self.dir_for(key)
        };
        let Some(card) = dir.map(|d| d.card()) else {
            self.failed(NONE);
            return;
        };
        let name = name.to_owned();
        self.ask(
            Asked::SaveCard {
                name: name.clone(),
                card,
            },
            Ask::save_card(&name),
        );
    }

    /// Whether the card in the file `card` is the running phone's, and it may be writing to it.
    fn writes_card(&self, card: &std::path::Path) -> bool {
        self.phone
            .as_ref()
            .is_some_and(|p| card.starts_with(p.dir()) && p.card_busy())
    }

    /// The card's raw image written where the save dialog said, off this thread: the file whole or not at all.
    pub(super) fn write_card(&mut self, name: String, card: PathBuf, to: Option<PathBuf>) {
        let Some(to) = to else {
            self.post(&Event::Saved { name, path: None });
            return;
        };
        // a running phone's card as it is now, whole
        if self.writes_card(&card) {
            self.dialogs.dropped(&to);
            self.failed(format!("Save card image: {}", ngfxe_app_model::folder::CARD_BUSY));
            return;
        }
        let _ = self.with_phone(|p, host| p.command(ngfxe_app_model::command::PhoneCmd::Persist, host));
        if let Some(words) = crate::keeper_wait::given_up(self.services.keeper.wait_written()) {
            self.dialogs.dropped(&to);
            self.failed(words);
            return;
        }
        let (me, req) = (self.me.clone(), self.serving);
        let dialogs = std::sync::Arc::clone(&self.dialogs);
        let spawned = std::thread::Builder::new()
            .name("ngfxe-card".to_owned())
            .spawn(move || {
                let r = written_by(&*dialogs, &to, || {
                    from_image(&card).and_then(|c| write_atomic(&to, &c.raw()))
                });
                let _ = me.send(In::CardSaved(name, r, req));
            });
        if spawned.is_err() {
            self.failed("Save card image: no thread to write the file");
        }
    }

    /// *Save card image…*'s file written, or why not.
    pub(super) fn card_saved(&mut self, name: String, r: Result<String, String>) {
        match r {
            Ok(at) => {
                self.notice(Notice::info(format!("Exported: {at} (the memory card's image)")));
                self.post(&Event::Saved { name, path: Some(at) });
            }
            Err(e) => self.failed(format!("Save card image: {e}")),
        }
    }
}
