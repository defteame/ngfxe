// SPDX-License-Identifier: MPL-2.0

//! What this browser's storage holds, identified (the images, each die cache's current die, the kept phones), and the
//! library's model made of it. The listing rule, the machine panel's rows and the cards are both hosts'
//! (`ngfxe_app_shell::{library, cards}`), and the shell reads what the storage holds of them
//! (`ngfxe_app_shell::web::library`); here the images are identified, as this core keeps them, and the model made.

use std::path::Path;
use std::rc::Rc;

use ngfxe_app_model::command::Notice;
use ngfxe_app_model::folder::ImageStamp;
use ngfxe_app_proto::library::{Model, Panel};
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::image::{PhoneImage, factory_stamp_of, factory_variant_of, identify_bytes, size_refusal};
use ngfxe_app_shell::intake;

use super::config::save_recent;
use super::store_of;
use crate::web::{Shared, notice, owner, post};
use ngfxe_app_model::store::layout::{self, DIES, IMAGES, PHONES, PhoneDir};
use ngfxe_app_shell::cards::{self, FolderFacts, ImageFacts, RowKey};
use ngfxe_app_shell::journal::{self, Media, Recovered};
use ngfxe_app_shell::kept;
use ngfxe_app_shell::library;
use ngfxe_app_shell::web::library::{
    KeptDie, current_die, folder_facts, kept_die, phone_options, size_of, source_of, stamp_of,
};
use ngfxe_app_shell::web::phones::record_of;
use ngfxe_app_shell::web::store::{Store, SyncFile};
use ngfxe_emu_proto::factory::STAMP;

/// The files of `with` written into the phone's folder `dir`, each whole.
///
/// # Errors
/// The storage's, for the first it refuses.
pub(in crate::web) async fn put_with(store: &Store, dir: &PhoneDir, with: &[journal::With]) -> Result<(), String> {
    for (rel, bytes) in with {
        // the journal names the files a kept state has, and no others
        let known = format!("{}/{rel}", dir.path) == dir.rtc()
            || rel == kept::FILE
            || rel
                .strip_prefix("media/")
                .is_some_and(ngfxe_app_model::folder::beside_die);
        if known {
            store.write(&format!("{}/{rel}", dir.path), bytes).await?;
        }
    }
    Ok(())
}

/// The NAND beside the kept die `die`, open; `None` for a phone that has none.
///
/// # Errors
/// It is there, or may be, and does not open.
async fn nand_open(store: &Store, die: &str, wait: f64) -> Result<Option<SyncFile>, String> {
    let path = nand_of(die);
    match store.open_existing_waiting(&path, wait).await {
        Some(f) => Ok(Some(f)),
        None if store.missing(&path).await? => Ok(None),
        None => Err("the kept NAND does not open".to_owned()),
    }
}

/// The path in the phone folder `dir` of the file `path` in storage.
pub(in crate::web) fn rel_to(dir: &PhoneDir, path: &str) -> String {
    let rel = path.strip_prefix(&dir.path).unwrap_or(path);
    rel.trim_start_matches('/').to_owned()
}

/// The file of the NAND, or of the DiskOnChip, beside the die `die` (`upp.nand` beside `upp.nor`).
pub(in crate::web) fn nand_of(die: &str) -> String {
    ngfxe_emu_session::open::media::beside(die, crate::kept::NAND)
}

/// The medium of its board the kept memory of the phone in `dir` is without, by slot (the 6230's NAND), only by the
/// storage's word: it was kept with all of them, and lost that one.
pub(in crate::web) async fn lost_medium(store: &Store, dir: &PhoneDir) -> Option<&'static str> {
    let record = record_of(store, dir).await?;
    for slot in ngfxe_app_shell::phones::beside_image(&record) {
        let path = ngfxe_emu_session::open::media::beside(&dir.die(), slot);
        if store.missing(&path).await == Ok(true) {
            return Some(slot);
        }
    }
    None
}

/// Why the file `path`, which is there and was waited for, does not open: the storage's words (another tab has it
/// open).
async fn unopened(store: &Store, path: &str) -> String {
    match store.open_waiting(path, 0.0).await {
        Ok(f) => {
            f.close();
            format!("{path}: it did not open in time")
        }
        Err(e) => e,
    }
}

/// A phone folder's kept state as last committed (`ngfxe_app_shell::journal`): the newest whole record of its journal
/// written into its die and its NAND, the files it has (the SIM card, the clock) into theirs, then the journal
/// released, so a write cut short by a closed page or browser is finished before the die is read. Nothing to do where
/// the folder has no journal (a phone kept by IndexedDB, or closed whole). A storage with no room for those files
/// leaves them in the journal, which stays: what it still holds is returned, and is the phone's card and clock.
///
/// A record may hold only with a file that is written whole after it. Where that write was cut off with the old file
/// already empty, it is finished first ([`Store::finish`]): the record would count for none, and be let go, before the
/// file is there. The folder is held here, by the phone's start or for the change.
///
/// `wait`: how long a file another context holds is waited for, ms (a start's; a listing's none past the core's first
/// moments).
///
/// # Errors
/// The storage's (a file another tab's core holds): the folder stays as it was, its journal kept for later.
pub(in crate::web) async fn settle(store: &Store, dir: &PhoneDir, wait: f64) -> Result<Option<Recovered>, String> {
    let paths = dir.journal();
    let mut journal = Vec::with_capacity(2);
    for (slot, p) in paths.iter().enumerate() {
        if let Some(f) = store.open_existing_waiting(p, wait).await {
            journal.push((slot, f));
            continue;
        }
        // one that is there and does not open may hold the newest record
        let why = match store.missing(p).await {
            Ok(true) => continue,
            Ok(false) => unopened(store, p).await,
            Err(e) => e,
        };
        for (_, f) in &journal {
            f.close();
        }
        return Err(why);
    }
    if journal.is_empty() {
        return Ok(None);
    }
    for p in [dir.die(), nand_of(&dir.die()), super::media::own_card(dir)] {
        if let Err(e) = Box::pin(store.finish(&p, wait)).await {
            for (_, f) in &journal {
                f.close();
            }
            return Err(e);
        }
    }
    let found = match store.open_existing_waiting(&dir.die(), wait).await {
        // the folder has all of it: nothing of what is left is laid over a state that may be newer
        Some(die) if journal::part_let_go([0, 1].map(|i| journal.iter().any(|(slot, _)| *slot == i))) => {
            die.close();
            Ok(None)
        }
        Some(die) => {
            let files: Vec<_> = journal.iter().map(|(_, f)| f).collect();
            let nand = nand_open(store, &dir.die(), wait).await;
            let card = store.open_existing_waiting(&super::media::own_card(dir), wait).await;
            let card = card.map(|f| (super::media::own_card(dir), f));
            let r = nand.and_then(|nand| {
                // a DiskOnChip's file is added to, as a card's is
                let is_disk = |f: &SyncFile| f.read_at(0, 8).is_ok_and(|b| ngfxe_card::disk::is_file(&b));
                let (disk, nand) = match nand {
                    Some(f) if is_disk(&f) => (Some((nand_of(&dir.die()), f)), None),
                    nand => (None, nand),
                };
                let ends = card.into_iter().chain(disk);
                let ends: Vec<_> = ends.map(|(path, f)| (rel_to(dir, &path), f)).collect();
                let media = Media {
                    die: &die,
                    nand: nand.as_ref(),
                    ends: &ends,
                };
                let r = journal::recover(media, &files);
                for f in nand.iter().chain(ends.iter().map(|(_, f)| f)) {
                    f.close();
                }
                r
            });
            die.close();
            r
        }
        None => match store.missing(&dir.die()).await {
            // no die: nothing a record could be written into
            Ok(true) => Ok(None),
            Ok(false) => Err(unopened(store, &dir.die()).await),
            Err(e) => Err(e),
        },
    };
    let found = match found {
        Ok(f) => f.map(|r| Recovered {
            // its file's place among the two
            newest: (r.newest.0, journal[r.newest.1].0),
            ..r
        }),
        Err(e) => {
            for (_, f) in &journal {
                f.close();
            }
            return Err(e);
        }
    };
    if let Some(r) = &found
        && put_with(store, dir, &r.with).await.is_err()
    {
        for (_, f) in &journal {
            f.close();
        }
        return Ok(found);
    }
    // written into the folder (or nothing to write): the journal emptied, then let go
    let order = journal::let_go_order(found.map(|r| r.newest.1));
    let r = order
        .iter()
        .filter_map(|i| journal.iter().find(|(slot, _)| slot == i))
        .try_for_each(|(_, f)| f.truncate(0).and_then(|()| f.flush()));
    for (_, f) in &journal {
        f.close();
    }
    if r.is_ok() {
        for p in &paths {
            let _ = store.remove(p).await;
        }
    }
    r.map(|()| None)
}

/// Whether `dir` is the running phone's folder (its journal in use: never settled under it).
fn running(w: &Shared, dir: &PhoneDir) -> bool {
    w.borrow().phone.as_ref().is_some_and(|p| p.dir() == dir.path)
}

/// Identifies the image at `path` in storage (cached by its size): never fails, an image that cannot run says why.
pub(in crate::web) async fn identify(w: &Shared, store: &Store, path: &str) -> PhoneImage {
    let size = size_of(store, path).await;
    if let Some(n) = size
        && let Some((m, img)) = w.borrow().images.get(path)
        && *m == n
    {
        return img.clone();
    }
    let mut img = PhoneImage::at(Path::new(path));
    if path.starts_with(IMAGES) {
        // an image opened is named by its file (a cache's die by its build: `PhoneImage::at`)
        layout::name_of(path).clone_into(&mut img.name);
    }
    let Some(n) = size else {
        // not to be opened now (another tab's core holds it; the running phone's die is shared, not refused): the last
        // identification, else the file read as it stands without a handle (its card then offers Start, which asks to
        // take it over), not kept as this core's
        if let Some((_, i)) = w.borrow().images.get(path) {
            return i.clone();
        }
        match store.read_unheld(path).await {
            Ok(Some(bytes)) => {
                img.size = bytes.len() as u64;
                match size_refusal(img.size) {
                    Some((kind, why)) => (img.refusal, img.why) = (Some(kind), why),
                    None => identify_bytes(&mut img, &bytes),
                }
            }
            // refused at each read (that tab writing it meanwhile): plain words on its card until the next listing
            // reads it again
            Err(_) => "in use in another tab".clone_into(&mut img.why),
            Ok(None) => "no longer in this browser's storage".clone_into(&mut img.why),
        }
        // read as another tab's core may be writing it: never a verdict to act on (`intake::Models::unusable`)
        img.judged = false;
        return img;
    };
    img.size = n;
    if let Some((kind, why)) = size_refusal(n) {
        // the file's own size, read: what it holds is judged
        (img.refusal, img.why) = (Some(kind), why);
        img.judged = true;
    } else {
        match store.read(path).await {
            Ok(Some(bytes)) => identify_bytes(&mut img, &bytes),
            _ => "cannot be opened".clone_into(&mut img.why),
        }
    }
    let stamp = format!("{}/{STAMP}", layout::parent_of(path));
    if let Ok(Some(b)) = store.read(&stamp).await {
        img.factory = factory_stamp_of(&b);
        img.variant = factory_variant_of(&b);
    }
    w.borrow_mut().images.insert(path.to_owned(), (n, img.clone()));
    img
}

/// Everything in storage, identified: the images, each build's current die, the kept phones; and every phone folder and
/// flash image with its key and source, for the cards ([`ngfxe_app_shell::cards`]).
struct Scan {
    images: Vec<PhoneImage>,
    phones: Vec<(PhoneDir, Option<ImageStamp>, PhoneImage)>,
    folders: Vec<FolderFacts>,
    facts: Vec<ImageFacts>,
}

/// Everything in storage, identified ([`Scan`]): each of its three parts (the images, the phone folders, each image's
/// facts) in its own boxed future, so no one frame holds all three (a worker's stack is 1 MiB, and an unoptimised build
/// lays out every part's locals in an `async fn`'s one frame).
async fn scan(w: &Shared, store: &Store) -> Scan {
    let images = Box::pin(scan_images(w, store)).await;
    let (phones, folders) = Box::pin(scan_folders(w, store)).await;
    let facts = Box::pin(scan_facts(store, &images)).await;
    Scan {
        images,
        phones,
        folders,
        facts,
    }
}

/// The images of `images/` by name: each file but a medium kept beside another (the 6230's NAND beside its NOR,
/// `layout::medium_beside_image`), which goes with its image and is no image of its own.
async fn images_of(store: &Store) -> Vec<String> {
    let files: Vec<String> = store
        .list(IMAGES)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, is_dir)| (!is_dir).then_some(name))
        .collect();
    files
        .iter()
        .filter(|n| !files.iter().any(|o| layout::medium_beside_image(n, o)))
        .cloned()
        .collect()
}

/// The firmware images in storage, identified: the images added, then each build's current die (by name).
async fn scan_images(w: &Shared, store: &Store) -> Vec<PhoneImage> {
    let mut images = Vec::new();
    for name in images_of(store).await {
        images.push(Box::pin(identify(w, store, &format!("{IMAGES}/{name}"))).await);
    }
    let mut dies = Vec::new();
    for (build, is_dir) in store.list(DIES).await.unwrap_or_default() {
        if is_dir && let Some(d) = current_die(store, &format!("{DIES}/{build}")).await {
            let mut img = Box::pin(identify(w, store, &d)).await;
            img.from_cache = true;
            dies.push(img);
        }
    }
    dies.sort_by(|a, b| a.name.cmp(&b.name));
    images.extend(dies);
    images
}

/// The folders the flash images in storage keep their own phones in (`phones/<slug>`, each image's slug).
pub(in crate::web) async fn image_folders(w: &Shared, store: &Store) -> std::collections::BTreeSet<String> {
    Box::pin(scan_images(w, store))
        .await
        .iter()
        .map(PhoneImage::slug)
        .collect()
}

/// A write cut short in the folder of a phone that does not run here, finished ([`settle`]) with the folder held for the
/// change. One that another tab runs, or starts now, is left as it is: its journal is that tab's.
async fn finish(w: &Shared, store: &Store, dir: &PhoneDir) {
    let [a, b] = &dir.journal();
    if !store.exists(a).await && !store.exists(b).await {
        return;
    }
    if let Some(own) = Box::pin(owner::claim_unasked(w, dir)).await {
        let _ = Box::pin(settle(store, dir, 0.0)).await;
        own.let_go().await;
    }
}

/// The phone folders in storage: each folder's facts and each kept phone (its folder, its image's stamp, its die
/// identified), a write cut short finished first, except under a phone that runs, here or in another tab.
async fn scan_folders(
    w: &Shared,
    store: &Store,
) -> (Vec<(PhoneDir, Option<ImageStamp>, PhoneImage)>, Vec<FolderFacts>) {
    let mut phones = Vec::new();
    let mut folders = Vec::new();
    let defaults = w.borrow().recent.defaults.clone();
    for (slug, is_dir) in store.list(PHONES).await.unwrap_or_default() {
        if !is_dir {
            continue;
        }
        let d = PhoneDir::of(&slug);
        if !running(w, &d) {
            Box::pin(finish(w, store, &d)).await;
        }
        if let Some(f) = Box::pin(folder_facts(store, &slug, &defaults, async |die: &str| {
            identify(w, store, die).await
        }))
        .await
        {
            if let Some(img) = &f.die {
                phones.push((PhoneDir::of(&slug), f.stamp.clone(), img.clone()));
            }
            folders.push(f);
        }
    }
    (phones, folders)
}

/// Each firmware image's facts for the cards: its key (its path), where it came from, and the medium kept beside it.
async fn scan_facts(store: &Store, images: &[PhoneImage]) -> Vec<ImageFacts> {
    let mut facts = Vec::new();
    for img in images {
        let key = img.path.display().to_string();
        facts.push(ImageFacts {
            source: source_of(store, &key).await,
            media: media_beside(store, &key).await,
            key,
            img: img.clone(),
        });
    }
    facts
}

/// The size of the medium kept beside the image at `key` (the 6230's NAND beside its NOR, `layout::MEDIA_BESIDE_IMAGE`,
/// where a session reads it), where one is.
async fn media_beside(store: &Store, key: &str) -> Option<u64> {
    for slot in layout::MEDIA_BESIDE_IMAGE {
        if let Some(n) = size_of(store, &ngfxe_emu_session::open::media::beside(key, slot)).await {
            return Some(n);
        }
    }
    None
}

/// The library's model (the native host's panels and cards, over storage).
pub(super) async fn model(w: &Shared, store: &Store) -> Model {
    let s = Box::pin(scan(w, store)).await;
    let installed = Rc::clone(&w.borrow().skins);
    let defaults = w.borrow().recent.defaults.clone();
    let mut m = Model {
        defaults: defaults.clone(),
        machine_behaviour: ngfxe_emu_session::MACHINE_BEHAVIOUR,
        ..Model::default()
    };
    // the keys the panels and options are listed by beside the phone folders' own: each image by its path, then each kept
    // phone whose image is not listed (both hosts' rule, `ngfxe_app_shell::library`)
    let mut keys: Vec<String> = Vec::new();
    for (key, img) in library::listed(&s.images) {
        let dir = PhoneDir::of(&img.slug());
        let kept = img.ok && matches!(Box::pin(kept_die(store, &dir.die())).await, KeptDie::Die(_));
        keys.push(key.clone());
        // a panel is large: it goes into the model in a future of its own, never by this function's stack
        Box::pin(async {
            let row = panel(store, img, &dir, None, kept, &installed.packages).await;
            m.panels.push((key.clone(), row));
        })
        .await;
        if kept && let Some(b) = other_behaviour(store, &dir, crate::kept::goes_on(Some(img))).await {
            m.kept_behaviours.push((key.clone(), b));
        }
        m.options
            .push((key, Box::pin(phone_options(store, &dir, &defaults)).await));
    }
    for (dir, stamp, img) in library::unlisted(&s.images, &s.phones, |(dir, _, _)| dir.slug().to_owned()) {
        let key = cards::phone_key(dir.slug());
        keys.push(key.clone());
        Box::pin(async {
            let row = panel(store, img, dir, stamp.as_ref(), true, &installed.packages).await;
            m.panels.push((key.clone(), row));
        })
        .await;
        if let Some(b) = other_behaviour(store, dir, crate::kept::goes_on(Some(img))).await {
            m.kept_behaviours.push((key.clone(), b));
        }
        let mut o = Box::pin(phone_options(store, dir, &defaults)).await;
        o.keep_state = true;
        m.options.push((key, o));
    }
    // every phone folder is a phone and every image a flash image; each phone's panel and options by key where the keys
    // above do not list it
    let (phones, images) = cards::cards(&s.folders, &s.facts);
    for f in &s.folders {
        let key = f.key();
        if keys.contains(&key) {
            continue;
        }
        let dir = PhoneDir::of(&f.slug);
        let image = f.image(&s.facts);
        if let Some(img) = f.machine(&s.facts) {
            let kept = f.die.is_some();
            Box::pin(async {
                let row = panel(store, img, &dir, f.stamp.as_ref(), kept, &installed.packages).await;
                m.panels.push((key.clone(), row));
            })
            .await;
        }
        if f.die.is_some()
            && let Some(b) = Box::pin(other_behaviour(store, &dir, crate::kept::goes_on(f.machine(&s.facts)))).await
        {
            m.kept_behaviours.push((key.clone(), b));
        }
        let mut o = f.options.clone();
        // a phone whose die is the only copy of its firmware keeps it, whatever its options say
        o.keep_state |= image.is_none();
        m.options.push((key, o));
    }
    m.phones = phones;
    m.images = images;
    m.sources = format!(
        "Kept in this browser ({}): the flash images and phone instances you gave it -- Export phone instance \
         keeps a copy of one (a browser may clear a page's storage)",
        store.kind()
    );
    m
}

/// The machine behaviour a kept phone's state was last written under, when it doesn't go on from it in this core
/// (`goes_on`: [`crate::kept::goes_on`]): its folder's `machine.txt`, or [`kept::UNRECORDED`] where there is none. `None`
/// for one it goes on from.
async fn other_behaviour(store: &Store, dir: &PhoneDir, goes_on: impl Fn(u32) -> bool) -> Option<u32> {
    let text = match store.read(&format!("{}/{}", dir.path, kept::FILE)).await {
        Ok(Some(b)) => Some(String::from_utf8_lossy(&b).into_owned()),
        _ => None,
    };
    kept::other(text.as_deref(), goes_on)
}

/// A row's machine panel: its rows are both hosts' (`ngfxe_app_shell::library::panel`), from what this browser's
/// storage says (where the phone's folder is, whether it exists).
async fn panel(
    store: &Store,
    img: &PhoneImage,
    dir: &PhoneDir,
    stamp: Option<&ImageStamp>,
    kept: bool,
    installed: &[ngfxe_app_shell::skin::Listed],
) -> Panel {
    let has_folder = img.ok && !store.list(&dir.path).await.unwrap_or_default().is_empty();
    library::panel(&library::PanelFacts {
        img,
        kept,
        place: &format!("this browser's {}", dir.path),
        source: stamp,
        has_folder,
        installed,
        note: None,
    })
}

/// Lists and identifies everything again and sends the model to the page, after removing stored images no phone can run
/// ([`clean`]).
pub(in crate::web) async fn refresh(w: &Shared) {
    let Some(store) = store_of(w) else { return };
    Box::pin(clean(w, &store)).await;
    let m = model(w, &store).await;
    post(w, Event::Library(Box::new(m)));
}

/// Removes the stored images that no phone ngfxe runs can take (not a flash image, or one of a phone ngfxe does not
/// run, judged from the stored file itself, never one that could not be read): this app's own copies, the person's
/// picked files untouched. Reported once in a notice naming them, nothing where there are none. Only `images/`: a die
/// cache's dies are the factory's and the registry's, judged when an import brings one. An image of a family this
/// module is built without stays: the page loads that family's module for it, and that module judges it
/// (`PhoneImage::held`).
async fn clean(w: &Shared, store: &Store) {
    let models = intake::Models::read();
    let mut gone = Vec::new();
    for name in images_of(store).await {
        let path = format!("{IMAGES}/{name}");
        let img = Box::pin(identify(w, store, &path)).await;
        if !models.unusable(&img) || img.held.is_some() {
            continue;
        }
        // one of such a family that no model's length names, by its marks
        if let Ok(Some(bytes)) = store.read(&path).await
            && intake::family_built_without(&bytes).is_some()
        {
            continue;
        }
        // what the storage refuses stays, listed as before: removed at a listing after
        if store.remove(&path).await.is_ok() {
            w.borrow_mut().images.remove(&path);
            w.borrow_mut().recent.remove(&path, false);
            // with what was kept beside it (the 6230's NAND)
            for (other, is_dir) in store.list(IMAGES).await.unwrap_or_default() {
                if !is_dir && layout::medium_beside_image(&other, &name) {
                    let _ = store.remove(&format!("{IMAGES}/{other}")).await;
                }
            }
            gone.push(name);
        }
    }
    if !gone.is_empty() {
        save_recent(w).await;
        notice(w, Notice::info(intake::removed_words(&gone, intake::Kept::Copy)));
    }
}

/// The folder of the phone `key` names.
#[must_use]
pub(in crate::web) fn phone_dir(key: &str) -> Option<PhoneDir> {
    RowKey::parse(key).folder().map(PhoneDir::of)
}

/// The key of the flash image the phone in `dir` was made from, where this browser has it, and whether it is a die the
/// factory made (one of the die cache's): then every file on it came with the phone. The phone's record and stamp and the
/// images say so: no phone's own memory is read (the page asks while a new phone runs, whose memory nothing has
/// identified yet).
pub(in crate::web) async fn image_key(w: &Shared, store: &Store, dir: &PhoneDir) -> Option<(String, bool)> {
    let f = FolderFacts {
        slug: dir.slug().to_owned(),
        record: Some(record_of(store, dir).await?),
        stamp: stamp_of(store, dir).await,
        ..FolderFacts::default()
    };
    let images: Vec<ImageFacts> = Box::pin(scan_images(w, store))
        .await
        .into_iter()
        .map(|img| ImageFacts {
            key: img.path.display().to_string(),
            img,
            ..ImageFacts::default()
        })
        .collect();
    f.image(&images).map(|i| (i.key.clone(), i.img.from_cache))
}

/// The folder of a row: a phone's by its key alone, before anything in it is opened, whether it is still there or not
/// ([`row`] says); an image's by what the image holds.
pub(super) async fn dir_of(w: &Shared, store: &Store, key: &str) -> Option<PhoneDir> {
    match phone_dir(key) {
        Some(d) => Some(d),
        None => Box::pin(row(w, store, key)).await.map(|(_, d)| d),
    }
}

/// The image and folder of a row.
pub(in crate::web) async fn row(w: &Shared, store: &Store, key: &str) -> Option<(PhoneImage, PhoneDir)> {
    if let RowKey::Phone(slug) = RowKey::parse(key) {
        let d = PhoneDir::of(slug);
        // a phone made from an image runs from its image, its memory kept over it as the options say; a phone whose die
        // is the only copy (imported, or its image gone) runs from its die
        if record_of(store, &d).await.is_some() {
            let s = Box::pin(scan(w, store)).await;
            if let Some(i) = s
                .folders
                .iter()
                .find(|f| f.slug == slug)
                .and_then(|f| f.image(&s.facts))
            {
                return Some((i.img.clone(), d));
            }
        }
        if !matches!(Box::pin(kept_die(store, &d.die())).await, KeptDie::Die(_)) {
            return None;
        }
        let mut img = Box::pin(identified(w, store, &d.die())).await;
        slug.clone_into(&mut img.name);
        return Some((*img, d));
    }
    if !store.exists(key).await {
        return None;
    }
    let img = Box::pin(identified(w, store, key)).await;
    let d = PhoneDir::of(&img.slug());
    Some((*img, d))
}

/// The image at `path`, identified, for [`row`]. Boxed: an awaited value is moved several times, and an image is large
/// (`clippy::large_stack_frames`).
async fn identified(w: &Shared, store: &Store, path: &str) -> Box<PhoneImage> {
    Box::new(identify(w, store, path).await)
}
