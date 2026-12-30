// SPDX-License-Identifier: MPL-2.0

//! What the browser's storage holds for the library, read without a machine: a file's size ([`size_of`]), a phone
//! folder's kept die ([`kept_die`]), a die cache's current die ([`current_die`]), where an image came from
//! ([`source_of`]), a phone's options ([`phone_options`]), its snapshot count ([`snapshot_count`]), and a phone folder
//! as the cards need it ([`folder_facts`], its die identified by the caller). The listing rule, the panel's rows and
//! the cards are both hosts' ([`crate::library`], [`crate::cards`]); the scan over storage, the images identified, the
//! library's model and the machine behaviour a kept phone is judged by are the session driver's, as on the desktop.

use ngfxe_app_model::folder::{CARD_FILE, CARD_OUT_FILE, ImageStamp, MEDIA_DIR};
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_model::store::layout::{self, IMAGES, ORIGIN_FILE, PhoneDir};
use ngfxe_app_proto::library::{CardSlot, ImageSource};
use ngfxe_emu_proto::factory::{self, DIE};

use super::phones::record_of;
use super::store::Store;
use crate::cards::{self, FolderFacts};
use crate::image::PhoneImage;
use crate::library;

/// A file's size in storage, without reading it where the storage can say.
pub async fn size_of(store: &Store, path: &str) -> Option<u64> {
    let f = store.open_existing(path).await?;
    let n = f.size().ok();
    f.close();
    n
}

/// A phone folder's kept die as storage holds it ([`kept_die`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptDie {
    /// None: the phone has no memory of its own yet.
    None,
    /// An empty file (from a start or save cut short): no memory either (`crate::launch::Place::empty_die`).
    Empty,
    /// A die: its size, or `None` where it cannot be opened now (another tab's core holds it).
    Die(Option<u64>),
}

/// A phone folder's kept die at `die` (both hosts' rule: an empty file is no memory).
pub async fn kept_die(store: &Store, die: &str) -> KeptDie {
    if !store.exists(die).await {
        return KeptDie::None;
    }
    match size_of(store, die).await {
        Some(0) => KeptDie::Empty,
        n => KeptDie::Die(n),
    }
}

/// A build folder's current die: its newest revision's `r<N>/final.nor` (the order is both hosts',
/// [`crate::library::revisions`]), else its own `final.nor`.
pub async fn current_die(store: &Store, build: &str) -> Option<String> {
    let entries = store.list(build).await.ok()?;
    let folders = entries.iter().filter(|(_, is_dir)| *is_dir).map(|(n, _)| n.as_str());
    for rev in library::revisions(folders) {
        let die = format!("{build}/{rev}/{DIE}");
        if store.exists(&die).await {
            return Some(die);
        }
    }
    entries
        .iter()
        .any(|(n, d)| !d && factory::is_die(n))
        .then(|| format!("{build}/{DIE}"))
}

/// Where a flash image in storage came from: an imported image file (`images/`), else a die cache's die, pre-built or
/// built where its `origin` file says so.
pub async fn source_of(store: &Store, path: &str) -> ImageSource {
    if path.starts_with(IMAGES) {
        return ImageSource::File;
    }
    match store
        .read(&format!("{}/{}", layout::parent_of(path), ORIGIN_FILE))
        .await
    {
        Ok(Some(b)) => ImageSource::of_origin(&String::from_utf8_lossy(&b)),
        _ => ImageSource::Cache,
    }
}

/// A phone folder's snapshots of the person's, counted.
pub async fn snapshot_count(store: &Store, dir: &PhoneDir) -> u32 {
    let n = store
        .list(&dir.snapshots())
        .await
        .unwrap_or_default()
        .iter()
        .filter(|(n, d)| !d && cards::persons_snapshot(n))
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A phone folder's options: its `options.toml` read over `base`, else `base`.
pub async fn phone_options(store: &Store, dir: &PhoneDir, base: &PhoneOptions) -> PhoneOptions {
    match store.read(&dir.options_path()).await {
        Ok(Some(b)) => PhoneOptions::from_toml(&String::from_utf8_lossy(&b), base).unwrap_or_else(|_| base.clone()),
        _ => base.clone(),
    }
}

/// The stamp of the image a phone was made from, where its folder has one that reads.
pub async fn stamp_of(store: &Store, dir: &PhoneDir) -> Option<ImageStamp> {
    match store.read(&dir.stamp_path()).await {
        Ok(Some(b)) => ImageStamp::from_toml(&String::from_utf8_lossy(&b)),
        _ => None,
    }
}

/// A phone folder as the cards need it: `None` for a folder that is no phone (neither a memory of its own nor a
/// record). Its die, where it has one, is the image `identify` makes of the die's path (the web core's, which keeps
/// what it identified), named by the folder.
pub async fn folder_facts(
    store: &Store,
    slug: &str,
    defaults: &PhoneOptions,
    identify: impl AsyncFnOnce(&str) -> PhoneImage,
) -> Option<FolderFacts> {
    let d = PhoneDir::of(slug);
    let has_die = matches!(kept_die(store, &d.die()).await, KeptDie::Die(_));
    let record = record_of(store, &d).await;
    if !has_die && record.is_none() {
        return None;
    }
    let stamp = stamp_of(store, &d).await;
    let die = if has_die {
        Some(*own_die(&d, slug, identify).await)
    } else {
        None
    };
    Some(FolderFacts {
        slug: slug.to_owned(),
        record,
        stamp,
        die,
        options: phone_options(store, &d, defaults).await,
        snapshots: snapshot_count(store, &d).await,
        cards: card_slot(store, &d).await,
    })
}

/// A phone folder's own die as `identify` makes it, named by the folder. Boxed: an awaited value is moved several times,
/// and [`folder_facts`] holds many large ones already.
async fn own_die(dir: &PhoneDir, slug: &str, identify: impl AsyncFnOnce(&str) -> PhoneImage) -> Box<PhoneImage> {
    let mut img = Box::new(identify(&dir.die()).await);
    slug.clone_into(&mut img.name);
    img
}

/// A phone folder's memory card and the one taken out.
async fn card_slot(store: &Store, d: &PhoneDir) -> CardSlot {
    let size = async |name: &str| {
        let at = format!("{}/{MEDIA_DIR}/{name}", d.path);
        let (head, len) = store.read_head(&at, 24).await.ok().flatten()?;
        ngfxe_card::Image::size_in(&head, len)
    };
    CardSlot {
        card: size(CARD_FILE).await,
        out: size(CARD_OUT_FILE).await,
        drive: None,
    }
}
