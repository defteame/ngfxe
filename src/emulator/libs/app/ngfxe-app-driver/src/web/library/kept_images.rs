// SPDX-License-Identifier: MPL-2.0

//! The library's flash images kept for the phones that need them, before one gives way to another (a ready-made image
//! updated, a build, a die taken in) or is deleted, as the desktop keeps them (both hosts' rule:
//! [`ngfxe_app_shell::startdie`]). A phone's first session starts from the image itself, so the snapshots taken in it
//! have no copy of it among the phone's replays: every phone folder is looked at, and the image kept in each whose
//! snapshots need it, and in the folder of a phone that runs from it now, here or in another tab, whose next snapshot
//! may. No image goes before that is done, and none where it can't be. The requests are served in their turn, so no
//! phone starts here between the two.

use ngfxe_app_model::folder::REPLAYS_DIR;
use ngfxe_app_model::store::layout::{self, MEDIA_BESIDE_IMAGE, PHONES, PhoneDir};
use ngfxe_app_shell::startdie::{self, KEPT_IMAGES, PackedImage, Start};
use ngfxe_app_shell::web::phones::record_of;
use ngfxe_app_shell::web::store::Store;
use ngfxe_emu_session::open::media::beside;

use super::keeper_caught_up;
use super::power::{replay_numbers, snapshot_starts, start_key};
use crate::refusals;
use crate::web::{Shared, owner};

/// The phone that runs here from a flash image itself, with no copy of it in its replay folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::web) struct FromImage {
    /// The phone's folder.
    pub(super) dir: String,
    /// The image.
    pub(super) image: String,
    /// Another took the image's place since, or it was deleted: kept for the phone then.
    pub(super) gone: bool,
}

/// An image as it is kept: read once, and packed once, for the first phone that needs it.
#[derive(Default)]
pub(super) struct Kept {
    /// Its die and the die's hash, as read.
    read: Option<(Vec<u8>, u64)>,
    packed: Option<PackedImage>,
    /// The files written now.
    files: Vec<String>,
}

/// Keeps the image at `image`, if there is one, for each phone that needs it, before `new` takes its place (`None`: it
/// is deleted), and gives what was kept ([`changed`] is told it); nothing where `new` is that very image, with no
/// medium beside it.
///
/// # Errors
/// Why it could not be kept, in words: the image then stays, and nothing was kept.
pub(super) async fn keep(w: &Shared, store: &Store, image: &str, new: Option<&[u8]>) -> Result<Kept, String> {
    let mut kept = Kept::default();
    let r = keep_in(w, store, image, new, &mut kept).await;
    if r.is_err() {
        take_back(store, &kept).await;
    }
    r.map(|()| kept)
}

/// The change [`keep`] was for is made, or failed (`r`): the phone that runs from the image has it kept then; a failed
/// one that left the image as it was takes back what was kept, so a storage that is full has its room back. One with
/// other media beside it is not said to be as it was: one of those may be another's by now.
pub(super) async fn changed(
    w: &Shared,
    store: &Store,
    image: &str,
    kept: Kept,
    r: Result<(), String>,
) -> Result<(), String> {
    let stays = r.is_err() && {
        let there = store.read(image).await.ok().flatten();
        there.is_some_and(|b| {
            let whole = |p: &PackedImage| p.files.len() == 1 && startdie::die_hash(&startdie::laid(image, b)) == p.die;
            kept.packed.as_ref().is_none_or(whole)
        })
    };
    if stays {
        take_back(store, &kept).await;
    } else if let Some(f) = w.borrow_mut().from_image.as_mut().filter(|f| f.image == image) {
        f.gone = true;
    }
    r
}

/// What was kept now goes again.
async fn take_back(store: &Store, kept: &Kept) {
    for path in &kept.files {
        let _ = store.remove(path).await;
        let folder = layout::parent_of(path);
        if store.list(folder).await.is_ok_and(|l| l.is_empty()) {
            let _ = store.remove(folder).await;
        }
    }
}

/// [`keep`], what it writes noted in `kept`.
async fn keep_in(w: &Shared, store: &Store, image: &str, new: Option<&[u8]>, kept: &mut Kept) -> Result<(), String> {
    if store.missing(image).await? {
        return Ok(());
    }
    // a snapshot just taken is among those looked at
    keeper_caught_up(w).await;
    for (slug, is_dir) in store.list(PHONES).await? {
        if !is_dir {
            continue;
        }
        let dir = PhoneDir::of(&slug);
        let runs = runs_from(w, store, &dir, image).await;
        let (taken, all) = snapshot_starts(store, &dir).await;
        // one whose snapshots do not all read now may need it
        if !runs && all && taken.is_empty() {
            continue;
        }
        let needs = (runs || !all, taken.as_slice());
        match keep_for(store, &dir, image, needs, new, kept).await {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(why) => {
                let name = record_of(store, &dir).await.map_or(slug, |r| r.name);
                return Err(startdie::image_not_kept(&name, refusals::browser(&why)));
            }
        }
    }
    Ok(())
}

/// [`keep`] for the phone in `dir`, which needs the image whatever its snapshots name (`needs.0`) or whose snapshots
/// were taken on `needs.1`. `false`: nothing gives way, `new` being the image that is there.
async fn keep_for(
    store: &Store,
    dir: &PhoneDir,
    image: &str,
    needs: (bool, &[Start]),
    new: Option<&[u8]>,
    kept: &mut Kept,
) -> Result<bool, String> {
    let (bytes, hash) = match &mut kept.read {
        Some(r) => r,
        None => {
            let bytes = store
                .read(image)
                .await?
                .ok_or_else(|| format!("{image} does not read"))?;
            if new == Some(bytes.as_slice()) && beside_it(store, image).await?.is_empty() {
                return Ok(false);
            }
            let die = startdie::laid(image, bytes);
            let hash = startdie::die_hash(&die);
            kept.read.insert((die, hash))
        }
    };
    if !needs.0 && !needed(store, dir, *hash, needs.1).await {
        return Ok(true);
    }
    // packed once, for the first phone that needs it
    if kept.packed.is_none() {
        kept.packed = Some(pack(store, image, bytes, *hash).await?);
    }
    let folder = format!("{}/{KEPT_IMAGES}", dir.replays());
    if let Some(p) = &kept.packed
        && !store
            .exists(&format!("{folder}/{}", startdie::kept_file(p.die, "nor")))
            .await
    {
        // the die last, so an image that is there is whole
        for (name, b) in &p.files {
            let path = format!("{folder}/{name}");
            kept.files.push(path.clone());
            store.write(&path, b).await?;
        }
    }
    Ok(true)
}

/// Whether the phone in `dir` runs from the image at `image` itself now: here, or in another tab as far as this one can
/// say (a phone made from that image, or a folder with no record).
async fn runs_from(w: &Shared, store: &Store, dir: &PhoneDir, image: &str) -> bool {
    let here = w
        .borrow()
        .from_image
        .as_ref()
        .is_some_and(|f| !f.gone && f.dir == dir.path && f.image == image);
    here || (owner::elsewhere(w, dir).await && record_of(store, dir).await.is_none_or(|r| r.image == image))
}

/// The media that lie beside the image at `image`, each by its slot.
async fn beside_it(store: &Store, image: &str) -> Result<Vec<&'static str>, String> {
    let mut slots = Vec::new();
    for slot in MEDIA_BESIDE_IMAGE {
        if !store.missing(&beside(image, slot)).await? {
            slots.push(slot);
        }
    }
    Ok(slots)
}

/// The image at `image`, whose die is `die`, of hash `hash`, with the media beside it, as it is kept.
async fn pack(store: &Store, image: &str, die: &[u8], hash: u64) -> Result<PackedImage, String> {
    let mut files = Vec::new();
    for slot in beside_it(store, image).await? {
        let at = beside(image, slot);
        let b = store.read(&at).await?.ok_or_else(|| format!("{at} does not read"))?;
        files.push((startdie::kept_file(hash, slot), ngfxe_host::gzip::pack(&b)));
    }
    files.push((startdie::kept_file(hash, "nor"), ngfxe_host::gzip::pack(die)));
    Ok(PackedImage { die: hash, files })
}

/// Whether the phone in `dir`, whose snapshots were taken on `taken`, needs the image whose hash is `die`
/// (`startdie::needs_image`): its replay folders looked at only where a snapshot names it.
async fn needed(store: &Store, dir: &PhoneDir, die: u64, taken: &[Start]) -> bool {
    if !taken.iter().any(|t| t.die == die) {
        return false;
    }
    let root = dir.replays();
    let mut held = Vec::new();
    for n in replay_numbers(store, &root).await {
        held.extend(start_key(store, &format!("{root}/{n}")).await);
    }
    startdie::needs_image(die, taken, &held)
}

/// Removes the images kept in the phone folder `dir` that no snapshot there names any more (`startdie::kept_stays`),
/// and what a write cut short left there; none where its snapshots do not all read now.
pub(super) async fn sweep(store: &Store, dir: &PhoneDir) {
    let root = format!("{}/{KEPT_IMAGES}", dir.replays());
    let files = store.list(&root).await.unwrap_or_default();
    if files.is_empty() {
        return;
    }
    let (taken, true) = snapshot_starts(store, dir).await else {
        return;
    };
    let named: Vec<u64> = taken.iter().map(|t| t.die).collect();
    let mut left = false;
    for (name, _) in files {
        if startdie::kept_stays(&name, &named) {
            left = true;
        } else {
            let _ = store.remove(&format!("{root}/{name}")).await;
        }
    }
    if !left {
        let _ = store.remove(&root).await;
    }
}

/// [`sweep`] once a snapshot of the phone in `dir` was deleted, but not while the phone runs from an image itself, or
/// runs in another tab: its next snapshot may need the one kept.
pub(in crate::web) async fn sweep_after(w: &Shared, store: &Store, dir: &PhoneDir) {
    let here = w.borrow().from_image.as_ref().is_some_and(|f| f.dir == dir.path);
    if !here && !owner::elsewhere(w, dir).await {
        sweep(store, dir).await;
    }
}

/// What *Export phone instance* with its history adds for the phone in `dir` made from the image at `image`: the image,
/// as it is kept, where a snapshot needs it, each file by its path in the phone's folder; nothing where none does, or
/// it is kept there already.
///
/// # Errors
/// The image, or a medium beside it, does not read: the zip's snapshots would not start.
pub(super) async fn for_export(store: &Store, dir: &PhoneDir, image: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let (taken, _) = snapshot_starts(store, dir).await;
    if taken.is_empty() {
        return Ok(Vec::new());
    }
    let Some(bytes) = store.read(image).await? else {
        return Ok(Vec::new());
    };
    let die = startdie::laid(image, bytes);
    let hash = startdie::die_hash(&die);
    let kept = format!("{}/{KEPT_IMAGES}/{}", dir.replays(), startdie::kept_file(hash, "nor"));
    if store.exists(&kept).await || !needed(store, dir, hash, &taken).await {
        return Ok(Vec::new());
    }
    let files = pack(store, image, &die, hash).await?.files;
    Ok(files
        .into_iter()
        .map(|(n, b)| (format!("{REPLAYS_DIR}/{KEPT_IMAGES}/{n}"), b))
        .collect())
}
