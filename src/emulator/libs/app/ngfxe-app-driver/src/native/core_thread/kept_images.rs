// SPDX-License-Identifier: MPL-2.0

//! The library's flash images kept for the phones that need them, before one gives way to another (a ready-made image
//! updated, a build) or is deleted (both hosts' rule: [`ngfxe_app_shell::startdie`]). A phone's first session starts
//! from the image itself, so the snapshots taken in it have no copy of it among the phone's replays: every phone folder
//! is looked at, and the image kept in each whose snapshots need it, and in the folder of a phone that runs from it
//! now, whose next snapshot will. No image goes before that is done, and none where it can't be.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use ngfxe_app_model::recent::path_same;
use ngfxe_app_shell::native::folders::{PhoneDir, Roots};
use ngfxe_app_shell::native::launch;
use ngfxe_app_shell::native::premade::GivesWay;
use ngfxe_app_shell::startdie::{self, PackedImage, Start};

use super::phones::{phone_dirs, record_of, taken_on};

/// The phone that runs from a flash image itself, with no copy of it in its replay folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FromImage {
    /// The phone's folder.
    pub(super) dir: PathBuf,
    /// The image.
    pub(super) image: PathBuf,
    /// Another took the image's place since, or it was deleted: kept for the phone then.
    pub(super) gone: bool,
}

/// The images' keeper: the phones' folders, and the phone that runs from an image, locked while an image gives way and
/// while a phone starts, so no phone starts from an image on its way out.
pub(in crate::native) struct KeptImages {
    roots: Roots,
    from: Mutex<Option<FromImage>>,
}

impl KeptImages {
    /// For the phones of `roots`.
    pub(in crate::native) fn new(roots: Roots) -> KeptImages {
        KeptImages {
            roots,
            from: Mutex::new(None),
        }
    }

    /// The phone that runs from an image itself, held: no image gives way meanwhile.
    pub(super) fn running_from(&self) -> MutexGuard<'_, Option<FromImage>> {
        self.from.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the image at `image` for the phones that need it, then runs `change`, which replaces or deletes it, and
    /// gives its answer. Where that fails with the image there as it was, what was kept for it goes again: a disk that
    /// is full has its room back.
    ///
    /// # Errors
    /// Why it could not be kept: `change` was not run, and nothing was kept.
    pub(super) fn give_way(
        &self,
        image: &Path,
        change: impl FnOnce() -> Result<(), String>,
    ) -> Result<Result<(), String>, String> {
        let mut from = self.running_from();
        let (kept, whole) = self.keep(image, from.as_ref());
        whole.inspect_err(|_| kept.take_back())?;
        let changed = change();
        if changed.is_err() && kept.stays_at(image) {
            kept.take_back();
        } else if let Some(f) = from.as_mut().filter(|f| same(&f.image, image)) {
            f.gone = true;
        }
        Ok(changed)
    }

    /// The phone that ran is closed, its snapshots written: an image that went while it ran from it stays kept for
    /// those alone.
    pub(super) fn closed(&self) {
        if let Some(f) = self.running_from().take().filter(|f| f.gone) {
            sweep_now(&PhoneDir::new(f.dir));
        }
    }

    /// The images kept in the phone folder `dir` that no snapshot there needs any more removed, but not while the phone
    /// runs from an image itself: its next snapshot may need the one kept.
    pub(super) fn sweep(&self, dir: &PhoneDir) {
        let from = self.running_from();
        if from.as_ref().is_none_or(|f| f.dir != dir.path) {
            sweep_now(dir);
        }
    }

    /// Keeps the image at `image`, if there is one, for each phone that needs it: what was kept, and why it could not
    /// be for one of them. `from`: the phone that runs from an image now.
    fn keep(&self, image: &Path, from: Option<&FromImage>) -> (Kept, Result<(), String>) {
        let mut kept = Kept::default();
        let r = self.keep_in(image, from, &mut kept);
        (kept, r)
    }

    /// [`KeptImages::keep`], what it keeps noted in `kept`.
    fn keep_in(&self, image: &Path, from: Option<&FromImage>, kept: &mut Kept) -> Result<(), String> {
        let runs = |dir: &PhoneDir| from.is_some_and(|f| !f.gone && f.dir == dir.path && same(&f.image, image));
        let phones: Vec<(PhoneDir, Option<Vec<Start>>)> = phone_dirs(&self.roots)
            .into_iter()
            .map(PhoneDir::new)
            .map(|dir| {
                let taken = taken_on(&dir);
                (dir, taken)
            })
            // one whose snapshots do not all read now may need it
            .filter(|(dir, taken)| runs(dir) || taken.as_ref().is_none_or(|t| !t.is_empty()))
            .collect();
        let none = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        if phones.is_empty() || std::fs::metadata(image).is_err_and(|e| none(&e)) {
            return Ok(());
        }
        let not_kept = |dir: &PhoneDir, why: &str| {
            let name = record_of(dir).map_or_else(|| dir.slug(), |r| r.name);
            startdie::image_not_kept(&name, why)
        };
        let mut read: Option<(Vec<u8>, u64)> = None;
        for (dir, taken) in &phones {
            if read.is_none() {
                let die = std::fs::read(image).map_err(|e| not_kept(dir, &e.to_string()))?;
                let hash = startdie::die_hash(&die);
                read = Some((die, hash));
            }
            let Some((die, hash)) = read.as_ref() else { continue };
            let needs = runs(dir) || taken.as_ref().is_none_or(|t| needed(dir, *hash, t));
            if !needs {
                continue;
            }
            // packed once, for the first phone that needs it
            if kept.image.is_none() {
                kept.image = Some(launch::pack_image(image, die).map_err(|why| not_kept(dir, &why))?);
            }
            if let Some(p) = &kept.image
                && launch::keep_image(&dir.replays(), p).map_err(|why| not_kept(dir, &why))?
            {
                kept.phones.push(dir.replays());
            }
        }
        Ok(())
    }
}

/// An image just kept: as it is packed, and the replay folders' folder of each phone it was put in now.
#[derive(Default)]
struct Kept {
    image: Option<PackedImage>,
    phones: Vec<PathBuf>,
}

impl Kept {
    /// Whether the image kept is still the one at `image`, whole. One with other media beside it is not said to be: one
    /// of those may be another's by now.
    fn stays_at(&self, image: &Path) -> bool {
        self.image
            .as_ref()
            .is_none_or(|p| p.files.len() == 1 && std::fs::read(image).is_ok_and(|b| startdie::die_hash(&b) == p.die))
    }

    /// What was kept now goes again.
    fn take_back(&self) {
        if let Some(p) = &self.image {
            for replays in &self.phones {
                launch::drop_image(replays, p);
            }
        }
    }
}

impl GivesWay for KeptImages {
    fn give_way(&self, die: &Path, replace: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
        KeptImages::give_way(self, die, replace)?
    }
}

/// The images kept in the phone folder `dir` that no snapshot there names removed (`launch::sweep_images`); none where
/// its snapshots do not all read now.
pub(super) fn sweep_now(dir: &PhoneDir) {
    let root = dir.replays().join(startdie::KEPT_IMAGES);
    if root.is_dir()
        && let Some(taken) = taken_on(dir)
    {
        let named: Vec<u64> = taken.iter().map(|t| t.die).collect();
        launch::sweep_images(dir, &named);
    }
}

/// Whether two paths are one image's.
fn same(a: &Path, b: &Path) -> bool {
    path_same(&a.display().to_string(), &b.display().to_string(), cfg!(windows))
}

/// Whether the phone in `dir`, whose snapshots were taken on `taken`, needs the image whose hash is `die`
/// ([`startdie::needs_image`]): its replay folders looked at only where a snapshot names it.
fn needed(dir: &PhoneDir, die: u64, taken: &[Start]) -> bool {
    taken.iter().any(|t| t.die == die) && {
        let root = dir.replays();
        let held: Vec<Start> = launch::replay_numbers_in(&root)
            .into_iter()
            .filter_map(|n| launch::start_key(&root.join(n.to_string())))
            .collect();
        startdie::needs_image(die, taken, &held)
    }
}

/// What *Export phone instance* with its history adds for the phone in `dir` made from the image at `image`: the image,
/// as it is kept, where a snapshot needs it, each file by its path in the phone's folder; nothing where none does, or
/// it is kept there already.
///
/// # Errors
/// The image, or a medium beside it, does not read: the zip's snapshots would not start.
pub(super) fn for_export(dir: &PhoneDir, image: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let taken = taken_on(dir).unwrap_or_default();
    if taken.is_empty() || !image.is_file() {
        return Ok(Vec::new());
    }
    let bytes = std::fs::read(image).map_err(|e| format!("{}: {e}", image.display()))?;
    let die = startdie::laid(&image.display().to_string(), bytes);
    let hash = startdie::die_hash(&die);
    let kept = launch::packed(&launch::kept_image(&dir.replays(), hash));
    if kept.is_file() || !needed(dir, hash, &taken) {
        return Ok(Vec::new());
    }
    let folder = format!("{}/{}", ngfxe_app_model::folder::REPLAYS_DIR, startdie::KEPT_IMAGES);
    let files = launch::pack_image(image, &die)?.files;
    Ok(files.into_iter().map(|(n, b)| (format!("{folder}/{n}"), b)).collect())
}
