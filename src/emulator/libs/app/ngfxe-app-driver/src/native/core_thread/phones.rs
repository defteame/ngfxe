// SPDX-License-Identifier: MPL-2.0

//! The phones and their snapshots in the desktop's folders (the web core's `web::phones` over the phone folders on
//! disk): what a scan reads of every phone folder and image for the cards ([`ngfxe_app_shell::cards`]); a phone made
//! from a flash image, renamed, given another DSP, duplicated, deleted; its snapshots listed, named, deleted; a die of
//! this ngfxe's cache deleted. What each operation writes is both hosts' (`ngfxe_app_shell::phones`: the records, the
//! names, the snapshots' list); here the folders are read and written, with this host's refusals.

use std::path::{Path, PathBuf};

use ngfxe_app_model::command::{NotDeleted, Notice, PhoneCmd};
use ngfxe_app_model::folder::{self, PhoneRecord};
use ngfxe_app_model::options::{PhoneOptions, SimChoice};
use ngfxe_app_model::recent::path_same;
use ngfxe_app_model::store::layout::ORIGIN_FILE;
use ngfxe_app_proto::library::{ImageSource, SnapshotInfo};
use ngfxe_app_proto::protocol::{DspMode, Event};
use ngfxe_app_shell::native::folders::{PhoneDir, Roots, copy_atomic, walk, write_atomic};
use ngfxe_app_shell::native::launch;
use ngfxe_app_shell::native::library::Found;
use ngfxe_app_shell::{kept, startdie};
use ngfxe_emu_session::snapshot;

use super::{Core, KEEPER_WAIT};
use ngfxe_app_shell::cards::{self, FolderFacts, ImageFacts, RowKey};
use ngfxe_app_shell::phones as ops;

/// A phone folder's record, when it has one that reads.
pub(super) fn record_of(dir: &PhoneDir) -> Option<PhoneRecord> {
    std::fs::read_to_string(dir.path.join(folder::RECORD_FILE))
        .ok()
        .and_then(|t| PhoneRecord::from_toml(&t))
}

/// Whether the folder `dir` of the phone of `record` has all of the phone's memory, or none yet.
///
/// # Errors
/// What an export and a duplicate end with: the part of it that was lost (`crate::kept::whole_memory`).
pub(super) fn whole_memory(dir: &PhoneDir, record: &PhoneRecord) -> Result<(), String> {
    if !dir.has_die() {
        return Ok(());
    }
    let die = dir.die();
    crate::kept::whole_memory(&ops::beside_image(record), |slot| {
        Path::new(&ngfxe_emu_session::open::media::beside(&die.to_string_lossy(), slot)).is_file()
    })
}

/// Writes a phone folder's record.
pub(super) fn write_record(dir: &PhoneDir, r: &PhoneRecord) -> Result<(), String> {
    write_atomic(&dir.path.join(folder::RECORD_FILE), r.to_toml().as_bytes())
}

/// A phone folder's snapshots of the person's, counted.
fn snapshot_count(dir: &PhoneDir) -> u32 {
    let n = std::fs::read_dir(dir.snapshots())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| cards::persons_snapshot(&e.file_name().to_string_lossy()))
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Every phone folder (with a die or a record) and every image with its source, as the cards need them (on the scan
/// thread).
pub(super) fn facts(roots: &Roots, found: &Found, defaults: &PhoneOptions) -> (Vec<FolderFacts>, Vec<ImageFacts>) {
    let mut folders = Vec::new();
    for p in phone_dirs(roots) {
        let dir = PhoneDir::new(p);
        let record = record_of(&dir);
        let has_die = dir.has_die();
        if !has_die && record.is_none() {
            continue;
        }
        let die = found
            .phones
            .iter()
            .find(|(d, _, _)| d.path == dir.path)
            .map(|(_, _, i)| i.clone());
        folders.push(FolderFacts {
            slug: dir.slug(),
            record,
            stamp: dir.stamp(),
            die,
            options: dir.options(defaults),
            snapshots: snapshot_count(&dir),
            cards: dir.card_slot(),
        });
    }
    let images = found
        .images
        .iter()
        .map(|i| ImageFacts {
            key: i.path.display().to_string(),
            source: if i.from_cache {
                i.path
                    .parent()
                    .and_then(|d| std::fs::read_to_string(d.join(ORIGIN_FILE)).ok())
                    .map_or(ImageSource::Cache, |t| ImageSource::of_origin(&t))
            } else {
                ImageSource::File
            },
            // a medium lying beside it (the 6230's NAND beside its NOR), where a session reads it
            media: ngfxe_app_model::store::layout::MEDIA_BESIDE_IMAGE
                .iter()
                .find_map(|slot| {
                    std::fs::metadata(ngfxe_emu_session::open::media::beside(
                        &i.path.display().to_string(),
                        slot,
                    ))
                    .ok()
                    .filter(std::fs::Metadata::is_file)
                    .map(|m| m.len())
                }),
            img: i.clone(),
        })
        .collect();
    (folders, images)
}

/// The phones' root's folders, sorted ([`facts`]): the listing in its own frame, as a phone's face is large and
/// clippy's stack threshold counts every copy.
#[inline(never)]
pub(super) fn phone_dirs(roots: &Roots) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(roots.phones())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// The size of everything under `p`, bytes; a linked folder inside is not followed.
pub(super) fn size_of(p: &Path) -> u64 {
    match std::fs::metadata(p) {
        Ok(m) if m.is_file() => m.len(),
        Ok(m) if m.is_dir() => size_under(p),
        _ => 0,
    }
}

/// The size of the folder `dir`'s files, bytes: a link to a file counts as its file.
fn size_under(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => size_under(&e.path()),
            Ok(t) if t.is_symlink() => std::fs::metadata(e.path())
                .ok()
                .filter(|m| m.is_file())
                .map_or(0, |m| m.len()),
            Ok(_) => std::fs::symlink_metadata(e.path()).map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

impl Core {
    /// A phone's folder by its key (`phone:<slug>`), when it is one of the phones' root.
    fn phone_dir(&self, key: &str) -> Option<PhoneDir> {
        RowKey::parse(key).folder().map(|slug| PhoneDir::of(&self.roots, slug))
    }

    /// A row's phone folder: a phone's own (when it exists), else its image's.
    pub(super) fn dir_for(&self, key: &str) -> Option<PhoneDir> {
        if RowKey::parse(key).is_phone() {
            return self.phone_dir(key).filter(|d| d.path.is_dir());
        }
        let img = self.found.image(key, self.windows)?;
        Some(ngfxe_app_shell::native::library::dir_of(&self.roots, key, &img))
    }

    /// The phones' names and the folders taken.
    fn phone_names(&self) -> (Vec<String>, Vec<String>) {
        let names = self
            .folders
            .iter()
            .filter_map(|f| f.record.as_ref().map(|r| r.name.clone()))
            .collect();
        let slugs = std::fs::read_dir(self.roots.phones())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        (names, slugs)
    }

    /// A new phone's name made safe and unique, and a free folder for it (`ngfxe_app_shell::phones::place`).
    fn place(&self, name: &str, fallback: &str) -> (String, PhoneDir) {
        let (names, slugs) = self.phone_names();
        let (name, slug) = ops::place(name, fallback, &names, &slugs);
        (name, PhoneDir::of(&self.roots, &slug))
    }

    /// The library after a phone folder changed: a scan (on its thread), then the model, and for a phone just made,
    /// `made` once the model lists it.
    pub(super) fn phones_changed(&mut self, made: Option<String>) {
        if let Some(key) = made {
            self.made.push((key, self.serving));
        }
        self.start_scan();
        self.library();
    }

    /// The image and folder a phone's key runs (the web core's `row`): a phone made from an image runs from its image,
    /// its memory kept over it as its options say; a phone whose die is the only copy runs from its die.
    pub(super) fn phone_row(&self, key: &str) -> Option<(ngfxe_app_shell::native::images::PhoneImage, PhoneDir)> {
        let dir = self.phone_dir(key)?;
        if let Some(f) = self.folders.iter().find(|f| f.slug == dir.slug())
            && f.record.is_some()
            && let Some(i) = f.image(&self.facts)
        {
            return Some((i.img.clone(), dir));
        }
        let img = self.found.image(key, self.windows)?;
        Some((img, dir))
    }

    /// `make_phone` (the protocol's words).
    pub(super) fn make_phone(&mut self, image: &str, name: &str, options: &PhoneOptions, dsp: DspMode) {
        let Some(img) = self
            .found
            .images
            .iter()
            .find(|i| path_same(&i.path.display().to_string(), image, self.windows))
            .cloned()
        else {
            return self.failed(format!("{image} is not among the flash images"));
        };
        if !img.ok {
            return self.failed(format!("This flash image cannot run: {}.", img.why));
        }
        let (name, dir) = self.place(name, &cards::new_name(&img));
        // its record, with what it is made as: its board, its DSP per slot, its fitted parts
        let now = i64::try_from(ngfxe_app_shell::native::folders::unix_now()).unwrap_or(0);
        let at = img.path.display().to_string();
        let mut record = ops::made(name, now, dsp, &at, &img, options);
        // what its image came without starts erased, as its page says
        let starts = ops::starts_from(&record.board);
        for slot in ops::beside_image(&record) {
            let medium = std::fs::metadata(ngfxe_emu_session::open::media::beside(&at, slot));
            if medium.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                if starts.contains(&slot) {
                    return self.failed(ops::not_made_without(slot));
                }
                record.without.push(slot.to_owned());
            }
        }
        let r = write_record(&dir, &record)
            .and_then(|()| dir.save_stamp(&img.stamp()))
            .and_then(|()| dir.save_options(options));
        if let Err(e) = r {
            let _ = std::fs::remove_dir_all(&dir.path);
            return self.failed(format!("The phone was not made: {e}"));
        }
        self.phones_changed(Some(cards::phone_key(&dir.slug())));
    }

    /// `edit_phone`.
    pub(super) fn edit_phone(&mut self, key: &str, name: Option<String>, dsp: Option<DspMode>) {
        let Some(dir) = self.phone_dir(key).filter(|d| d.path.is_dir()) else {
            return self.notice(Notice::error(format!("{key} is not a phone")));
        };
        let mut r = record_of(&dir).unwrap_or_default();
        if let Some(n) = name {
            let (names, _) = self.phone_names();
            if let Err(why) = ops::rename(&mut r, &n, &names) {
                return self.notice(Notice::error(why));
            }
        } else {
            ops::name_if_nameless(&mut r, &dir.slug());
        }
        if let Some(d) = dsp {
            r.set_dsp(ops::dsp_word(d));
        }
        if let Err(e) = write_record(&dir, &r) {
            self.notice(Notice::error(format!("The phone was not changed: {e}")));
        }
        self.phones_changed(None);
    }

    /// `copy_phone`: with a snapshot, the copy's memory is the one in it (`crate::snapshot_memory`).
    pub(super) fn copy_phone(&mut self, key: &str, name: &str, snapshot: Option<&str>) {
        let Some(from) = self.phone_dir(key).filter(|d| d.path.is_dir()) else {
            return self.failed(format!("{key} is not a phone"));
        };
        if let Some(file) = snapshot.filter(|f| !Self::snapshot_in(&from, f)) {
            return self.failed(format!("{file} is not a snapshot of that phone"));
        }
        // the running phone's memory as it is now, and what the keeper was given before
        let running = self
            .phone
            .as_ref()
            .is_some_and(|p| Path::new(p.dir()) == from.path || super::slash(&from.path) == p.dir());
        if running {
            let _ = self.with_phone(|p, host| p.command(PhoneCmd::Persist, host));
        }
        // what the keeper was given before now goes into the copy too, waited for as both hosts wait
        // (`crate::keeper_wait`): never a copy without it
        if let Some(why) = crate::keeper_wait::late(self.services.keeper.wait_written()) {
            return self.failed(format!("The phone was not duplicated: {why}"));
        }
        if let Err(why) = from.finish() {
            return self.failed(format!("The phone was not duplicated: {why}"));
        }
        let memory = snapshot.map(|file| self.memory_of(&from, file));
        let memory = match memory.transpose() {
            Ok(m) => m,
            Err(why) => return self.failed(format!("The phone was not made from the snapshot: {why}")),
        };
        let old = record_of(&from).unwrap_or_default();
        // all of its memory or no copy; one made from a snapshot takes none of it
        if memory.is_none()
            && let Err(why) = whole_memory(&from, &old)
        {
            return self.failed(format!("The phone was not duplicated: {why}"));
        }
        let (name, to) = self.place(name, &ops::copy_name(&old, &from.slug()));
        // the files the web's duplicate takes (one rule, `ngfxe_app_shell::cards::duplicated`, with the starts its
        // snapshots need), each whole or not at all (an app closed mid-way leaves no truncated file); its record last
        let wanted = taken_on(&from).unwrap_or_default();
        let keys = starts_kept(&from, &wanted);
        let files = walk(&from.path, "", usize::MAX);
        let files: Vec<&str> = files.iter().map(|(rel, _)| rel.as_str()).collect();
        let starts = startdie::starts_duplicated(&files, &keys, &wanted);
        let taken = |r: &&&str| match memory {
            Some(_) => cards::taken_beside_a_snapshot(r),
            None => cards::duplicated(r) || starts.contains(r),
        };
        for rel in files.iter().filter(taken) {
            if let Err(e) = copy_atomic(&from.path.join(rel), &to.path.join(rel)) {
                let _ = std::fs::remove_dir_all(&to.path);
                return self.failed(format!("The phone was not duplicated: {rel}: {e}"));
            }
        }
        // the snapshot's memory in place of the phone's, written under this machine behaviour and kept from here on
        let put = memory.map_or(Ok(()), |m| {
            for (rel, b) in &m.files {
                write_atomic(&to.path.join(folder::MEDIA_DIR).join(rel), b).map_err(|e| format!("{rel}: {e}"))?;
            }
            let row = self.phone_row(key);
            let ours = crate::kept::behaviour_of(row.as_ref().map(|(img, _)| img));
            let machine = to.path.join(kept::FILE);
            let found = std::fs::read_to_string(&machine).ok();
            write_atomic(&machine, kept::made_from_a_snapshot(found.as_deref(), ours).as_bytes())?;
            let options = to.options(&self.recent.defaults);
            to.save_options(&PhoneOptions {
                keep_state: true,
                ..options
            })
        });
        if let Err(why) = put {
            let _ = std::fs::remove_dir_all(&to.path);
            return self.failed(format!("The phone was not made from the snapshot: {why}"));
        }
        let now = i64::try_from(ngfxe_app_shell::native::folders::unix_now()).unwrap_or(0);
        let r = ops::copied(old, name, now);
        if let Err(e) = write_record(&to, &r) {
            let _ = std::fs::remove_dir_all(&to.path);
            return self.failed(format!("The phone was not duplicated: {e}"));
        }
        self.phones_changed(Some(cards::phone_key(&to.slug())));
    }

    /// `remove` of a phone's key: its folder, all of it (not while it runs), and its translators' stores.
    pub(super) fn remove_phone(&mut self, key: &str) {
        let Some(dir) = self.phone_dir(key).filter(|d| d.path.is_dir()) else {
            return self.notice(Notice::error(format!("{key} is not a phone")));
        };
        if self.phone.as_ref().is_some_and(|p| super::slash(&dir.path) == p.dir()) {
            return self.notice(Notice::error("Stop it first"));
        }
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        if let Err(e) = std::fs::remove_dir_all(&dir.path) {
            self.notice(Notice::not_deleted(NotDeleted::Phone(e.to_string())));
        } else {
            // its translators' stores once it is gone, every version's: no phone takes them now (one that does not go
            // is a leftover)
            let phone = dir.slug();
            for e in std::fs::read_dir(self.roots.xlat_stores())
                .into_iter()
                .flatten()
                .flatten()
            {
                if ngfxe_app_shell::xlat_store::of_phone(&e.file_name().to_string_lossy(), &phone) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        self.phones_changed(None);
    }

    /// `remove` of a die of this ngfxe's own cache (a flash image deleted): its revision's folder, with its stamp and
    /// origin, once it is kept for the phones whose snapshots need it (`super::kept_images`; it stays where it can't
    /// be). Another cache is read-only. `false` when `key` is no such die.
    pub(super) fn remove_die(&mut self, key: &str) -> bool {
        let Some(own) = self.roots.caches.first() else {
            return false;
        };
        let path = PathBuf::from(key);
        let Some(img) = self
            .found
            .images
            .iter()
            .find(|i| i.from_cache && path_same(&i.path.display().to_string(), key, self.windows))
        else {
            return false;
        };
        let Some(rev) = img.path.parent().map(Path::to_path_buf) else {
            return false;
        };
        if !path.starts_with(own) {
            self.notice(Notice::error(format!(
                "{key} is in a cache this app only reads ({}): it stays",
                rev.display()
            )));
            return true;
        }
        // what the keeper was given before now (a snapshot just taken) is among the snapshots looked at
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        let kept = std::sync::Arc::clone(&self.images.kept);
        let gone = || std::fs::remove_dir_all(&rev).map_err(|e| e.to_string());
        if let Err(why) = kept.give_way(&img.path, gone).flatten() {
            self.notice(Notice::not_deleted(NotDeleted::Image(why)));
        }
        self.phones_changed(None);
        true
    }

    /// An image picked for a host that keeps such files itself ([`super::super::Options::owns_picks`]), with its folder, once
    /// it is kept for the phones whose snapshots need it. `false` where it stays, and why is said; `true` where it went or
    /// is the person's own file, and only its row goes.
    pub(super) fn remove_own_image(&mut self, key: &str) -> bool {
        let path = PathBuf::from(key);
        let own = self.roots.images();
        let Some(folder) = path
            .parent()
            .filter(|f| self.owns_picks && f.parent() == Some(own.as_path()))
        else {
            return true;
        };
        // what the keeper was given before now (a snapshot just taken) is among the snapshots looked at
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        let kept = std::sync::Arc::clone(&self.images.kept);
        let gone = || std::fs::remove_dir_all(folder).map_err(|e| e.to_string());
        match kept.give_way(&path, gone).flatten() {
            Ok(()) => true,
            Err(why) => {
                self.notice(Notice::not_deleted(NotDeleted::Image(why)));
                false
            }
        }
    }

    /// The folder a snapshot command names: a phone's, or (an empty key) the running phone's.
    fn snapshot_folder(&self, key: &str) -> Option<PhoneDir> {
        if key.is_empty() {
            return self.phone.as_ref().map(|p| PhoneDir::new(PathBuf::from(p.dir())));
        }
        self.phone_dir(key)
    }

    /// `snapshots`: a phone's snapshots, newest first, once the keeper has written what it was given.
    pub(super) fn snapshots(&mut self, key: &str) {
        let Some(dir) = self.snapshot_folder(key) else {
            return self.notice(Notice::error("No phone is running"));
        };
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        let mut list: Vec<SnapshotInfo> = std::fs::read_dir(dir.snapshots())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                if !n.ends_with(".snap") {
                    return None;
                }
                let file = super::slash(&e.path());
                let given = std::fs::read_to_string(folder::snapshot_name_file(&file)).ok();
                let size = e.metadata().map_or(0, |m| m.len());
                Some(ops::snapshot_info(&n, file, size, given.as_deref()))
            })
            .collect();
        ops::newest_first(&mut list);
        self.post(&Event::Snapshots {
            key: cards::phone_key(&dir.slug()),
            list,
        });
    }

    /// A snapshot's file checked to be one of the folder's.
    fn snapshot_in(dir: &PhoneDir, file: &str) -> bool {
        let p = Path::new(file);
        p.parent().is_some_and(|d| d == dir.snapshots()) && file.ends_with(".snap")
    }

    /// The memory in the snapshot `file` of the phone in `dir` ([`memory_in`]).
    fn memory_of(&self, dir: &PhoneDir, file: &str) -> Result<crate::snapshot_memory::Memory, String> {
        let row = self.phone_row(&cards::phone_key(&dir.slug()));
        let image = row.map_or_else(|| dir.die(), |(img, _)| img.path);
        memory_in(dir, Path::new(file), &image, dir.options(&self.recent.defaults).sim)
    }

    /// The snapshot `file` did not load into the running phone: why, with the memory in another version's snapshot of it
    /// offered as a phone of its own, and one from an earlier run as a start of this phone from there.
    pub(super) fn snapshot_not_loaded(&mut self, mut e: crate::driver::NotOpened, file: &str) {
        let Some(dir) = self.phone.as_ref().map(|p| PhoneDir::new(PathBuf::from(p.dir()))) else {
            return;
        };
        let key = cards::phone_key(&dir.slug());
        let whose = if e.asks_whose() {
            self.whose(&dir, file)
        } else {
            crate::snapshot_memory::Whose::default()
        };
        // what a start from there would be refused for, looked at while the phone still runs
        if e.taken_by.is_none() && whose.listed().is_some() {
            let kept = dir.options(&self.recent.defaults);
            e.taken_by = self.phone.as_ref().and_then(|p| p.start_refused_by(&e.head, &kept));
        }
        let offered = e.taken_by.is_some() && Self::snapshot_in(&dir, file);
        let memory = offered.then(|| self.memory_of(&dir, file).ok()).flatten();
        self.notice(crate::snapshot_memory::not_loaded(e, &key, file, memory, &whose));
    }

    /// Whose the snapshot `file` is, which the running phone in `dir` did not take: this phone's from an earlier run, or
    /// another's of the phones here, by the start dies each folder keeps.
    fn whose(&self, dir: &PhoneDir, file: &str) -> crate::snapshot_memory::Whose {
        use crate::snapshot_memory::{Owner, Whose};
        let slug = dir.slug();
        let name = |slug: &str| {
            let f = self.folders.iter().find(|f| f.slug == slug)?;
            f.record.as_ref().map(|r| r.name.clone())
        };
        let this = name(&slug).unwrap_or_default();
        let image = self.phone_row(&cards::phone_key(&slug));
        let image = image.map_or_else(|| dir.die(), |(img, _)| img.path);
        let mut card = None;
        let owner = if let Some(die) = snapshot_named(dir, Path::new(file), &image) {
            card = self.card_in_the_way(dir, Path::new(file), &die);
            let given = std::fs::read_to_string(folder::snapshot_name_file(file)).ok();
            let run = crate::snapshot_memory::earlier_run(&cards::phone_key(&slug), file, given.as_deref());
            Owner::This {
                listed: Self::snapshot_in(dir, file).then_some(run),
            }
        } else {
            let others = self.folders.iter().filter(|f| f.slug != slug);
            die_named(Path::new(file))
                .and_then(|die| {
                    others
                        .filter(|f| started_on(&PhoneDir::of(&self.roots, &f.slug), die))
                        .find_map(|f| name(&f.slug))
                })
                .map_or(Owner::Unknown, Owner::Other)
        };
        Whose { this, owner, card }
    }

    /// What the running phone in `dir`, started again from its snapshot `file`, taken on the start die `die`, would be
    /// refused with for its memory card (`crate::kept::card_in_the_way`).
    fn card_in_the_way(&self, dir: &PhoneDir, file: &Path, die: &Path) -> Option<&'static str> {
        use ngfxe_emu_session::open::media::{MMC, beside};
        if !dir.card_out().exists() || !dir.options(&self.recent.defaults).keep_state {
            return None;
        }
        let now = self.phone.as_ref()?.memory_card()?;
        let laid = launch::read_from(Path::new(&beside(&die.display().to_string(), MMC))).ok();
        crate::kept::card_in_the_way(&std::fs::read(file).ok()?, laid.as_deref(), &now)
    }

    /// Where the flash image the phone's snapshot `file` holds is read from, if it is one of that phone's.
    pub(super) fn image_in(&mut self, key: &str, file: &str) -> Option<super::files::ImageFrom> {
        let dir = self.snapshot_folder(key).filter(|d| Self::snapshot_in(d, file))?;
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        let row = self.phone_row(&cards::phone_key(&dir.slug()));
        Some(super::files::ImageFrom::Snapshot {
            file: PathBuf::from(file),
            replays: dir.replays(),
            image: row.map_or_else(|| dir.die(), |(img, _)| img.path),
        })
    }

    /// `name_snapshot`.
    pub(super) fn name_snapshot(&mut self, key: &str, file: &str, name: &str) {
        let Some(dir) = self.snapshot_folder(key).filter(|d| Self::snapshot_in(d, file)) else {
            return self.notice(Notice::error(format!("{file} is not a snapshot of that phone")));
        };
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        let clean = folder::clean_name(name);
        let path = PathBuf::from(folder::snapshot_name_file(file));
        let r = if clean.is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            }
        } else {
            write_atomic(&path, clean.as_bytes())
        };
        if let Err(e) = r {
            self.notice(Notice::error(format!("The snapshot was not named: {e}")));
        }
        self.snapshots(&cards::phone_key(&dir.slug()));
    }

    /// The running phone kept a capture from before a failure: once it is on disk, the folder's oldest beyond those
    /// kept go (`folder::captures_let_go`), as a snapshot the person deletes does, with the image kept for them alone;
    /// then the phone's snapshots to the page again. One that did not reach the disk lets none go.
    pub(super) fn captured(&mut self) {
        let Some(dir) = self.snapshot_folder("") else { return };
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        let newest = self.with_phone(|p, _| p.last_capture().map(PathBuf::from)).flatten();
        if let Some(newest) = newest.filter(|p| p.is_file()) {
            let names: Vec<String> = std::fs::read_dir(dir.snapshots())
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let written = newest.file_name().unwrap_or_default().to_string_lossy();
            let gone = folder::captures_let_go(&names, &written);
            for name in &gone {
                let file = dir.snapshots().join(name);
                let _ = self.with_phone(|p, _| p.forget_snapshot(&super::slash(&file)));
                // one that stays is no loss: it goes with the next
                let _ = std::fs::remove_file(&file);
            }
            if !gone.is_empty() {
                self.images.kept.sweep(&dir);
            }
        }
        self.snapshots("");
    }

    /// `remove_snapshot`.
    pub(super) fn remove_snapshot(&mut self, key: &str, file: &str) {
        let Some(dir) = self.snapshot_folder(key).filter(|d| Self::snapshot_in(d, file)) else {
            return self.notice(Notice::error(format!("{file} is not a snapshot of that phone")));
        };
        let _ = self.services.keeper.flush(KEEPER_WAIT);
        let _ = self.with_phone(|p, _| p.forget_snapshot(file));
        let _ = std::fs::remove_file(folder::snapshot_name_file(file));
        if let Err(e) = std::fs::remove_file(file) {
            self.notice(Notice::error(format!("The snapshot was not deleted: {e}")));
        }
        self.images.kept.sweep(&dir);
        self.snapshots(&cards::phone_key(&dir.slug()));
        self.phones_changed(None);
    }
}

/// Each replay folder's start in the phone folder `dir` (`launch::start_key`), by its number; none looked at where no
/// snapshot was taken on any (`wanted`).
fn starts_kept(dir: &PhoneDir, wanted: &[startdie::Start]) -> Vec<(u64, startdie::Start)> {
    if wanted.is_empty() {
        return Vec::new();
    }
    let root = dir.replays();
    let start = |n: u64| Some((n, launch::start_key(&root.join(n.to_string()))?));
    launch::replay_numbers_in(&root).into_iter().filter_map(start).collect()
}

/// The start die a snapshot names (`ngfxe_app_shell::startdie`): among the folder's replays' start dies, newest first,
/// then the image kept for the folder's snapshots, then the library's, the one whose hash the snapshot's head holds;
/// `None` when none matches or the snapshot does not read (the launch then falls back as both hosts do:
/// `ngfxe_app_shell::launch::snapshot_from`). Of two that are the same die, the one with the snapshot's memory card
/// beside it, or with none.
pub(super) fn snapshot_named(dir: &PhoneDir, snap: &Path, image: &Path) -> Option<PathBuf> {
    snapshot_start(dir, snap, image).map(|(p, _)| p)
}

/// The die the snapshot `snap` names by its hash, if it reads.
fn die_named(snap: &Path) -> Option<u64> {
    use std::io::Read as _;
    let mut head = [0u8; snapshot::HEAD];
    std::fs::File::open(snap).ok()?.read_exact(&mut head).ok()?;
    snapshot::die_of(&head)
}

/// Whether a run of the phone in `dir` started on the die whose hash is `die`: a replay folder names it, or the image is
/// kept for the phone's snapshots. The snapshots themselves say nothing here: a picked one of another phone may lie
/// among them.
fn started_on(dir: &PhoneDir, die: u64) -> bool {
    let root = dir.replays();
    let image = root.join(startdie::KEPT_IMAGES).join(startdie::kept_file(die, "nor"));
    let mut replays = launch::replay_numbers_in(&root).into_iter();
    image.is_file() || replays.any(|n| launch::start_hash(&root.join(n.to_string())) == Some(die))
}

/// [`snapshot_named`]'s start die, with its bytes as laid.
fn snapshot_start(dir: &PhoneDir, snap: &Path, image: &Path) -> Option<(PathBuf, Vec<u8>)> {
    use std::io::Read as _;
    let mut head = [0u8; snapshot::HEAD];
    let die = std::fs::File::open(snap)
        .and_then(|mut f| f.read_exact(&mut head))
        .ok()
        .and_then(|()| snapshot::die_of(&head))?;
    let find = |fits: &dyn Fn(&Path) -> bool| launch::start_die(&dir.replays(), image, die, fits);
    let with_card = || {
        // only a phone of several media may have a card in
        let several = snapshot::d4sn::version_of(&head) == Some(snapshot::d4sn::VERSION_4);
        let file = several.then(|| std::fs::read(snap).ok()).flatten()?;
        find(&|die| {
            use ngfxe_emu_session::open::media::{MMC, beside};
            // a replay's card is kept packed beside its name, as its die is
            let at = beside(&die.display().to_string(), MMC);
            let card = launch::read_from(Path::new(&at)).ok();
            snapshot::card_fits(&file, card.as_deref())
        })
    };
    with_card().or_else(|| find(&|_| true))
}

/// The memory in the snapshot `snap` of the phone folder `dir`, whose flash image is `image`: read over the start die it
/// names, with the memory card kept beside that die (`crate::snapshot_memory`). `sim`: what the phone's options have in
/// its SIM card holder.
///
/// # Errors
/// In words: the snapshot or its start die does not read.
pub(super) fn memory_in(
    dir: &PhoneDir,
    snap: &Path,
    image: &Path,
    sim: SimChoice,
) -> Result<crate::snapshot_memory::Memory, String> {
    use ngfxe_emu_session::open::media::{MMC, SIM, beside};
    let file = std::fs::read(snap).map_err(|e| format!("{}: {e}", snap.display()))?;
    let (start, laid) = snapshot_start(dir, snap, image).ok_or_else(|| startdie::NO_START_DIE.to_owned())?;
    let at_start = |slot| beside(&start.display().to_string(), slot);
    let disk = |slot| launch::read_upto(Path::new(&at_start(slot)), ngfxe_card::disk::FILE_MAX).ok();
    let its = crate::snapshot_memory::BesideDie {
        card: launch::read_from(Path::new(&at_start(MMC))).ok(),
        disk: snapshot::read_over(&file).and_then(disk),
    };
    let with_sim = sim != SimChoice::None && Path::new(&beside(&dir.die().to_string_lossy(), SIM)).is_file();
    crate::snapshot_memory::memory(&file, &laid, its, dir.card().is_file(), with_sim)
}

/// The start the snapshot `snap` was taken on (`ngfxe_app_shell::startdie::Start`): the die its head names
/// (`ngfxe_emu_session::snapshot::die_of`), and for a phone of several media the memory card it was laid with, which
/// its `mmc.medium` records (`snapshot::card_of`: the snapshot read whole); `None` where it does not read.
pub(super) fn start_of(snap: &Path) -> Option<startdie::Start> {
    start_in(snap).ok().flatten()
}

/// [`start_of`], with why a snapshot does not read now; `None` for a file that holds no snapshot, or is gone.
fn start_in(snap: &Path) -> std::io::Result<Option<startdie::Start>> {
    use std::io::{ErrorKind, Read as _};
    let mut head = [0u8; snapshot::HEAD];
    match std::fs::File::open(snap).and_then(|mut f| f.read_exact(&mut head)) {
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::UnexpectedEof) => return Ok(None),
        r => r?,
    }
    let Some(die) = snapshot::die_of(&head) else {
        return Ok(None);
    };
    let several = snapshot::d4sn::version_of(&head) == Some(snapshot::d4sn::VERSION_4);
    let card = if several {
        snapshot::card_of(&std::fs::read(snap)?)
    } else {
        None
    };
    Ok(Some(startdie::Start { die, card }))
}

/// The starts the snapshots of the phone folder `dir` were taken on ([`start_of`]); `None` where its snapshots do not
/// all read now: then what they need is not known.
pub(super) fn taken_on(dir: &PhoneDir) -> Option<Vec<startdie::Start>> {
    let entries = match std::fs::read_dir(dir.snapshots()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        r => r.ok()?,
    };
    let mut starts = Vec::new();
    for e in entries {
        let p = e.ok()?.path();
        if p.extension().is_some_and(|x| x == "snap") {
            starts.extend(start_in(&p).ok()?);
        }
    }
    Some(starts)
}

/// The firmware this ngfxe runs and builds: the factory's table as the protocol carries it (`cargo xtask gen ts` holds
/// the two types to each other field for field), with the models of a family being brought up where this build has
/// one ([`super::build::table`]).
pub(super) fn support() -> ngfxe_app_proto::support::Support {
    ngfxe_app_factory::support::from_table(super::build::table())
}
