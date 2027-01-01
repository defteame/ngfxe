// SPDX-License-Identifier: MPL-2.0

//! Files in and out of this browser's storage: what the person picked or dropped taken in (folders and an exported
//! instance's zip included), a row removed or reset, *Export phone instance*'s archive, *Export flash image…*'s file, a
//! file's hash.

use std::path::Path;

use ngfxe_app_model::command::{NotDeleted, Notice, PhoneCmd};
use ngfxe_app_model::folder::RECORD_FILE;
use ngfxe_app_model::options::SimChoice;
use ngfxe_app_proto::protocol::{Event, ImportReport, LeftOut};
use wasm_bindgen::JsValue;

use super::config::save_recent;
use super::from_memory;
use super::kept_images;
use super::power::{read_kept, snapshot_start};
use super::scan::{nand_of, refresh, row};
use super::{
    FILE_MS, NO_STORE, STAGE_MS, keeper_caught_up, not_answered, now_unix, storage_silent, store_of, wait_for_keeper,
    within,
};
use crate::exported::{self, Taken};
use crate::image_export;
use crate::keeper_wait;
use crate::web::phone_command;
use crate::web::{Shared, answer, failed, files, notice, owner};
use ngfxe_app_model::store::layout::{self, DIES, IMAGES, PhoneDir, Place};
use ngfxe_app_model::travel;
use ngfxe_app_proto::protocol::ImportFor;
use ngfxe_app_shell::cards::{RowKey, phone_key};
use ngfxe_app_shell::intake;
use ngfxe_app_shell::journal::{Committed, FolderReads as _, MediaRead, With, part_let_go};
use ngfxe_app_shell::kept;
use ngfxe_app_shell::startdie::NO_START_DIE;
use ngfxe_app_shell::storage::Storage as _;
use ngfxe_app_shell::web::store::Store;
use ngfxe_app_shell::zip::Instance;
use ngfxe_emu_proto::factory;
use ngfxe_emu_session::snapshot;

/// A picker's or a drop's images and folders taken into storage ([`layout::classify`]), with a report. Whatever would
/// be an image (a lone file, a folder's image-named file, a die cache's die) is first judged from its bytes
/// (`ngfxe_app_shell::intake`): only an image a phone ngfxe runs takes is kept, any other left out with the reason, and
/// a die left out takes what its revision folder holds beside it (stamp, origin, profile). The rest of a phone's set (a
/// phone folder's files, an exported phone's zip) is taken as it comes.
pub(super) async fn import(w: &Shared, paths: &[String], files: &[JsValue]) {
    let Some(store) = store_of(w) else {
        failed(w, format!("Import: {NO_STORE}: nothing taken in"));
        return;
    };
    let places = layout::classify(paths);
    // what the storage refused
    let mut report = Vec::new();
    let mut skipped = Vec::new();
    let (mut images, mut dies) = (0, 0);
    // the dies first: each judged, kept whole where a phone takes it, its folder left out where none does
    let mut left = Vec::new();
    // the models ngfxe runs, read once for all the files judged
    let models = intake::Models::read();
    let judged = Box::pin(take_dies(w, (&models, &store), &places, files, paths, &mut left)).await;
    dies += judged.taken.len();
    let mut phones_new = std::collections::BTreeSet::new();
    let mut phones_refused = std::collections::BTreeSet::new();
    let mut taken: Vec<String> = store
        .list(IMAGES)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    // each image taken, by its index, and the name it is kept by; each medium beside one, by its own index and its image's
    let mut kept_as: Vec<(usize, String)> = Vec::new();
    let mut beside: Vec<(usize, usize)> = Vec::new();
    // each image left out, by its index, and why: what was picked beside it is left out with it, for that reason
    let mut refused: Vec<(usize, String)> = Vec::new();
    // the images kept here, by name, with their bytes' SHA-256 as the last listing read them (and each this import
    // writes): a file of the same bytes is that image, not a second copy; and those found so, by index and as shown
    let mut here: Vec<(String, [u8; 32])> = w
        .borrow()
        .images
        .iter()
        .filter_map(|(p, (_, img))| Some((p.strip_prefix(IMAGES)?.strip_prefix('/')?.to_owned(), img.sha256)))
        .filter(|(n, _)| taken.contains(n))
        .collect();
    let mut already: Vec<(usize, String)> = Vec::new();
    for (i, ((place, file), given)) in places.into_iter().zip(files).zip(paths).enumerate() {
        let shown = files::name_of(file, given);
        // *Export phone instance*'s zip, by its name or by what it holds whatever its name (`crate::exported`; a zip is
        // never a flash image): its one phone folder taken in, a `.zip` of none refused; any other file by its place
        let first = files::head(file, SIGNATURE_LEN).await.unwrap_or_default();
        if exported::worth_reading(&shown, &first) {
            match Box::pin(import_zip(&store, file, &shown)).await {
                Some(Ok(folder)) => {
                    phones_new.insert(folder);
                    continue;
                }
                Some(Err(line)) => {
                    report.push(line);
                    continue;
                }
                None => {}
            }
        }
        match place {
            Place::Image(p) => {
                let name = layout::name_of(&p).to_owned();
                let free = layout::free_name(&name, |n| taken.iter().any(|t| t == n));
                let dst = format!("{IMAGES}/{free}");
                match Box::pin(take_image(w, (&models, &store), file, &shown, &dst, &here)).await {
                    Ok(Took::New(sha256)) => {
                        kept_as.push((i, free.clone()));
                        here.push((free.clone(), sha256));
                        taken.push(free);
                        images += 1;
                    }
                    // the same bytes kept here already: that image (what goes beside it goes there), said, not counted
                    Ok(Took::Here(name)) => {
                        kept_as.push((i, name));
                        already.push((i, shown.clone()));
                    }
                    Err(line) => {
                        refused.push((i, line.why.clone()));
                        left.push(line);
                    }
                }
            }
            // taken beside its image once that is (below)
            Place::Beside(image) => beside.push((i, image)),
            // a die taken or left out by its judgement (above), and what its folder holds beside it with it
            Place::Die(_) if judged.taken.contains(&i) => {}
            Place::Die(p) if judged.refused.iter().any(|d| d == layout::parent_of(&p)) => {}
            Place::Die(p) => {
                if let Err(e) = copy_file(&store, file, p.clone()).await {
                    report.push(LeftOut::new(p, e));
                }
            }
            Place::Phone { rel, .. } if !travel::travels(&rel) => {}
            Place::Phone { folder, rel } => {
                let d = PhoneDir::of(&folder);
                if phones_refused.contains(&folder) {
                    continue;
                }
                if !phones_new.contains(&folder) && is_kept(&store, &d).await {
                    report.push(LeftOut::new(
                        folder.clone(),
                        "a phone of that name is kept here already: not overwritten (Reset it first, or rename the \
                         folder)",
                    ));
                    phones_refused.insert(folder);
                    continue;
                }
                phones_new.insert(folder.clone());
                if let Err(e) = copy_file(&store, file, format!("{}/{rel}", d.path)).await {
                    // a phone not taken in whole is taken away again, so it can be tried once more
                    let _ = store.remove(&d.path).await;
                    report.push(LeftOut::new(format!("{folder}/{rel}"), e));
                    phones_new.remove(&folder);
                    phones_refused.insert(folder);
                }
            }
            Place::Skip(why) => skipped.push(why),
        }
    }
    // a medium beside an image (the 6230's NAND beside its NOR): beside the image under the name it is kept by, where it
    // was taken (`final-2.nor`'s is `final-2.nand`, as the session reads it); else left out with it, said for its
    // image's reason, so the report names both files
    let mut media: u32 = 0;
    let mut media_of: Vec<usize> = Vec::new();
    for (j, image) in beside {
        let (Some(file), Some(given)) = (files.get(j), paths.get(j)) else {
            continue;
        };
        let Some((_, name)) = kept_as.iter().find(|(i, _)| *i == image) else {
            if let Some((_, why)) = refused.iter().find(|(i, _)| *i == image) {
                left.push(LeftOut::new(files::name_of(file, given), why.clone()));
            }
            continue;
        };
        let slot = ngfxe_app_model::content::ext_of(layout::name_of(given));
        let dst = ngfxe_emu_session::open::media::beside(&format!("{IMAGES}/{name}"), &slot);
        match copy_file(&store, file, dst.clone()).await {
            Ok(_) => {
                media = media.saturating_add(1);
                media_of.push(image);
            }
            Err(e) => report.push(LeftOut::new(dst, e)),
        }
    }
    let mut phones = 0;
    for folder in &phones_new {
        match took_in(&store, &PhoneDir::of(folder)).await {
            Ok(()) => phones += 1,
            Err(e) => report.push(LeftOut::new(folder.clone(), e)),
        }
    }
    // an image found here already, said plainly: what came with it is said too
    let mut notes: Vec<String> = already
        .iter()
        .map(|(i, shown)| {
            if media_of.contains(i) {
                format!("{shown} was already imported; its NAND was added")
            } else {
                format!("{shown} was already imported")
            }
        })
        .collect();
    if let Some(note) = layout::skipped_note(&skipped) {
        notes.push(note);
    }
    // each file judged and left out, then what the storage refused
    left.extend(report);
    let report = ImportReport {
        images: u32::try_from(images + dies).unwrap_or(u32::MAX),
        phones,
        left_out: left,
        notes,
        media: (media > 0).then_some(media),
    };
    // the library first: a page's import ends at the report, so the rows it took in are listed by then (boxed: the
    // list's future is large and would otherwise sit in this frame)
    Box::pin(refresh(w)).await;
    answer(w, Event::ImportReport(Box::new(report)));
}

/// How many of a file's first bytes the import looks at: a zip's signature's (`crate::exported`).
const SIGNATURE_LEN: u32 = 4;

/// What an import made of an image: written, its bytes' SHA-256; or found kept here already (the same bytes), by the
/// name it is kept by.
enum Took {
    New([u8; 32]),
    Here(String),
}

/// An image taken into storage at `dst` once judged (`ngfxe_app_shell::intake`): read whole (one larger than any image
/// is judged by size alone, never read), judged, and written whole or not at all, unless one of `here` (the images
/// kept, by name, with their SHA-256) has the same bytes; else the file (`shown`) left out, with the reason. A die
/// there already is kept first for the phones whose snapshots need it ([`kept_images`]); where it can't be, it stays.
/// `models`: the models ngfxe runs.
async fn take_image(
    w: &Shared,
    (models, store): (&intake::Models, &Store),
    file: &JsValue,
    shown: &str,
    dst: &str,
    here: &[(String, [u8; 32])],
) -> Result<Took, LeftOut> {
    if let Some(l) = files::size_of(file).and_then(|n| intake::too_large(shown, n)) {
        return Err(l);
    }
    let bytes = files::read(file).await.map_err(|e| LeftOut::new(shown, e))?;
    let img = intake::judge(models, Path::new(dst), shown, &bytes)?;
    if let Some((name, _)) = here.iter().find(|(_, sha256)| *sha256 == img.sha256) {
        return Ok(Took::Here(name.clone()));
    }
    let refused = |e: String| LeftOut::new(shown, e);
    let kept = Box::pin(kept_images::keep(w, store, dst, Some(&bytes)))
        .await
        .map_err(refused)?;
    let written = store.write(dst, &bytes).await;
    // what was read of the one there before says nothing of this one, though both have one size
    w.borrow_mut().images.remove(dst);
    Box::pin(kept_images::changed(w, store, dst, kept, written))
        .await
        .map_err(refused)?;
    Ok(Took::New(img.sha256))
}

/// The dies an import judged first, by index among its files: each one taken, and the revision folders whose die was
/// left out (what they hold beside it goes with it).
struct Dies {
    /// The dies taken.
    taken: Vec<usize>,
    /// The folders of the dies left out.
    refused: Vec<String>,
}

/// Judges and takes the dies among an import's `places` (a die cache's `final.nor`s) first ([`take_image`]): each a
/// phone ngfxe runs takes written whole, each other left out (`left`), named by its path in what was picked or dropped.
async fn take_dies(
    w: &Shared,
    (models, store): (&intake::Models, &Store),
    places: &[Place],
    files: &[JsValue],
    paths: &[String],
    left: &mut Vec<LeftOut>,
) -> Dies {
    let mut d = Dies {
        taken: Vec::new(),
        refused: Vec::new(),
    };
    for (i, (place, (file, given))) in places.iter().zip(files.iter().zip(paths)).enumerate() {
        let Place::Die(p) = place else { continue };
        if !factory::is_die(layout::name_of(p)) {
            continue;
        }
        let shown = layout::clean(given).unwrap_or_else(|| given.clone());
        match Box::pin(take_image(w, (models, store), file, &shown, p, &[])).await {
            Ok(_) => d.taken.push(i),
            Err(line) => {
                left.push(line);
                d.refused.push(layout::parent_of(p).to_owned());
            }
        }
    }
    d
}

/// *Export phone instance*'s zip taken in (`crate::exported`: its one phone folder): each file written into the phone's
/// folder in storage, never over a kept phone; returns the folder's name, or the file left out, or `None` for a file
/// that is no phone's zip and not named a zip (its place decides).
async fn import_zip(store: &Store, file: &JsValue, shown: &str) -> Option<Result<String, LeftOut>> {
    let bytes = match files::read(file).await {
        Ok(b) => b,
        Err(e) => return Some(Err(LeftOut::new(shown, e))),
    };
    let i = match exported::take(shown, &bytes) {
        Taken::Phone(i) => i,
        Taken::Refused(e) => return Some(Err(LeftOut::new(shown, e))),
        Taken::Other => return None,
    };
    Some(keep_instance(store, i, shown).await)
}

/// Whether the folder `d` holds a phone already, one that has not run yet too: an import is never written into it, and only
/// a folder an import made is taken away again.
async fn is_kept(store: &Store, d: &PhoneDir) -> bool {
    store.list(&d.path).await.map_or(true, |l| !l.is_empty())
}

/// An exported phone's files written into its folder in storage, never over a kept phone: the folder's name, else the
/// file left out.
async fn keep_instance(store: &Store, i: Instance, shown: &str) -> Result<String, LeftOut> {
    let d = PhoneDir::of(&i.folder);
    if is_kept(store, &d).await {
        return Err(LeftOut::new(
            shown,
            format!(
                "its phone instance ({}) is kept here already: not overwritten",
                i.folder
            ),
        ));
    }
    for (rel, b) in &i.files {
        let Some(b) = travel::taken_in(rel, b) else { continue };
        if let Err(e) = store.write(&format!("{}/{rel}", d.path), &b).await {
            // what is not taken in whole is taken away again, so it can be tried once more
            let _ = store.remove(&d.path).await;
            return Err(LeftOut::new(shown, format!("{}/{rel}: {e}", i.folder)));
        }
    }
    Ok(i.folder)
}

/// An imported phone's folder `d` once it is all there, each file an import decides about as `ngfxe_app_model::travel`
/// settles it; taken away again where that fails.
async fn took_in(store: &Store, d: &PhoneDir) -> Result<(), String> {
    for name in travel::CHECKED {
        let at = format!("{}/{name}", d.path);
        let had = store.read(&at).await.ok().flatten();
        let done = match travel::settled(name, had.as_deref()) {
            Some(b) => store.write(&at, &b).await,
            None => store.remove(&at).await,
        };
        if let Err(e) = done {
            let _ = store.remove(&d.path).await;
            return Err(format!("{name}: {e}"));
        }
    }
    Ok(())
}

/// Copies a picked file into storage at `dst`, whole and at once (`Store::begin`: a page closed mid-way leaves no part
/// of it); returns `dst`.
pub(super) async fn copy_file(store: &Store, file: &JsValue, dst: String) -> Result<String, String> {
    // boxed: its future is large and would otherwise sit in each caller's frame
    Box::pin(async move {
        let w = store.begin(&dst).await?;
        match files::copy_into(file, w.file()).await {
            Ok(_) => w.commit().await.map(|()| dst),
            Err(e) => {
                w.abandon().await;
                Err(e)
            }
        }
    })
    .await
}

pub(super) async fn remove(w: &Shared, key: &str) {
    let Some(store) = store_of(w) else { return };
    let row = RowKey::parse(key);
    if let RowKey::Skin(id) = row {
        match crate::web::skins::remove(w, id).await {
            Ok(()) => notice(w, Notice::info(format!("The skin {id} is removed"))),
            Err(e) => notice(w, Notice::error(format!("The skin {id} is not removed: {e}"))),
        }
        Box::pin(crate::web::skins::library(w)).await;
    } else if row.is_phone() {
        // a phone, all of it
        return Box::pin(crate::web::phones::remove(w, key)).await;
    } else if key.starts_with(IMAGES) {
        // a flash image file the person imported: a storage refusal is reported (the desktop's words), and the library
        // lists what stays
        if let Err(e) = let_go(w, &store, key, key).await {
            notice(w, Notice::not_deleted(NotDeleted::Image(e)));
        } else {
            w.borrow_mut().images.remove(key);
            w.borrow_mut().recent.remove(key, false);
            save_recent(w).await;
            // and the media kept beside it (the 6230's NAND): nothing of the image stays
            for (name, is_dir) in store.list(IMAGES).await.unwrap_or_default() {
                if !is_dir && layout::medium_beside_image(&name, layout::name_of(key)) {
                    let _ = store.remove(&format!("{IMAGES}/{name}")).await;
                }
            }
        }
    } else if let Some(rest) = key.strip_prefix(DIES).and_then(|r| r.strip_prefix('/'))
        && factory::is_die(layout::name_of(key))
        && !rest.starts_with('.')
    {
        // a die cache's die (a flash image deleted, a download removed): its revision's folder, with its stamp and
        // origin; a storage refusal is reported
        let dir = layout::parent_of(key).to_owned();
        match let_go(w, &store, key, &dir).await {
            Ok(()) => w.borrow_mut().images.retain(|p, _| !p.starts_with(&dir)),
            Err(e) => notice(w, Notice::not_deleted(NotDeleted::Image(e))),
        }
    }
    refresh(w).await;
}

/// The flash image `image` deleted with `path`, the file or the folder that goes, once it is kept for the phones whose
/// snapshots need it ([`kept_images`]).
///
/// # Errors
/// Why it stays: it could not be kept, or the storage's words.
async fn let_go(w: &Shared, store: &Store, image: &str, path: &str) -> Result<(), String> {
    let kept = Box::pin(kept_images::keep(w, store, image, None)).await?;
    let removed = store.remove(path).await;
    Box::pin(kept_images::changed(w, store, image, kept, removed)).await
}

/// `reset` of a phone: its kept state goes ([`forget_state`]), or why it stays is said; then the library listed again.
pub(super) async fn reset(w: &Shared, key: &str) {
    let Some(store) = store_of(w) else { return };
    if let Some((_, d)) = row(w, &store, key).await
        && let Err(why) = forget_state(w, &store, &d).await
    {
        notice(w, Notice::not_deleted(NotDeleted::Kept(why)));
    }
    refresh(w).await;
}

/// The kept state of the phone in `d` removed, and which machine behaviour wrote it: its next start is from its flash
/// image.
///
/// # Errors
/// Why it stays, with nothing of it gone: the phone runs, here or in another tab, or the storage's words for its die.
async fn forget_state(w: &Shared, store: &Store, d: &PhoneDir) -> Result<(), String> {
    if w.borrow().phone.as_ref().is_some_and(|p| p.dir() == d.path) {
        return Err("stop it first.".to_owned());
    }
    let own = owner::claim(w, d, owner::CLAIM_MS).await.ok_or(owner::OPEN_ELSEWHERE)?;
    let gone = forget_files(w, store, d).await;
    own.let_go().await;
    gone
}

/// The files of the kept state in `d`, which this tab holds, removed.
///
/// # Errors
/// Why it stays, with nothing of it gone: the storage's words for its die.
async fn forget_files(w: &Shared, store: &Store, d: &PhoneDir) -> Result<(), String> {
    // the die first: while it is there the phone is as it was, its journal and clock with it
    let gone = store.remove(&d.die()).await;
    if gone.is_ok() {
        w.borrow_mut().images.remove(&d.die());
        // what stays of these keeps no state without the die: a start empties a journal beside no die (`scan::settle`)
        let [j0, j1] = d.journal();
        for p in [d.rtc(), j0, j1, format!("{}/{}", d.path, kept::FILE)] {
            let _ = store.remove(&p).await;
            w.borrow_mut().images.remove(&p);
        }
        let _ = store
            .remove(&format!("{}/{}", d.path, ngfxe_app_model::folder::MAILBOX_DIR))
            .await;
        super::media::forget_beside(store, &d.die()).await;
    }
    gone
}

async fn read_any(store: &Store, path: &str) -> Result<Option<Vec<u8>>, String> {
    match store.read(path).await {
        Ok(b) => Ok(b),
        Err(_) => store.read_unheld(path).await,
    }
}

/// How long a file of a phone that the storage refuses to read is asked for again, milliseconds (a running phone's, in
/// another tab, written as it is read; within [`STAGE_MS`]).
const REFUSED_MS: f64 = 10_000.0;

/// How long after a refusal it is asked for again, milliseconds.
const REFUSED_AGAIN_MS: i32 = 100;

/// A phone's file by `read_any`, asked for again for up to [`REFUSED_MS`] while the storage refuses it: `None` only where
/// the storage itself says that there is none (a lookup that failed reads as none too: `Store::missing`).
///
/// # Errors
/// The storage's, once the time is up: a file that may be there and does not read.
async fn read_sure(store: &Store, path: &str) -> Result<Option<Vec<u8>>, String> {
    let start = js_sys::Date::now();
    loop {
        let why = match read_any(store, path).await {
            Ok(Some(b)) => return Ok(Some(b)),
            Ok(None) => match store.missing(path).await {
                Ok(true) => return Ok(None),
                Ok(false) => "it is there and does not open".to_owned(),
                Err(e) => e,
            },
            Err(e) => e,
        };
        if js_sys::Date::now() - start >= REFUSED_MS {
            return Err(why);
        }
        super::sleep_ms(REFUSED_AGAIN_MS).await;
    }
}

/// A phone folder's die, its NAND and its journal as Export reads them ([`ngfxe_app_shell::journal::read_committed`]),
/// each by `read_sure`: a file open here through its one handle (it is shared), one another tab holds as it stands.
pub(in crate::web) struct Kept<'a> {
    pub(in crate::web) store: &'a Store,
    pub(in crate::web) dir: &'a PhoneDir,
}

impl ngfxe_app_shell::journal::FolderReads for Kept<'_> {
    async fn journal(&self) -> Result<Vec<Vec<u8>>, String> {
        let read = async |p: &str| {
            let b = read_sure(self.store, p).await;
            b.map_err(|e| format!("{}: {e}", layout::name_of(p)))
        };
        let [p0, p1] = &self.dir.journal();
        let files = [read(p0).await?, read(p1).await?];
        let let_go = part_let_go(files.each_ref().map(Option::is_some));
        Ok(files
            .into_iter()
            .map(|b| b.filter(|_| !let_go).unwrap_or_default())
            .collect())
    }

    async fn media(&self) -> Result<Option<MediaRead>, String> {
        let read = async |path: String| {
            let b = read_sure(self.store, &path).await;
            b.map_err(|e| format!("{}: {e}", layout::name_of(&path)))
        };
        let die = self.dir.die();
        let Some(bytes) = read(die.clone()).await? else {
            return Ok(None);
        };
        // one that has none, or lost it
        let nand = read(nand_of(&die)).await?.unwrap_or_default();
        Ok(Some((bytes, nand)))
    }
}

/// A phone folder's memory as it was last kept ([`kept_state`]).
pub(in crate::web) struct KeptState {
    /// The memory its files are in ([`ngfxe_card::volumes::files_in`]).
    pub(in crate::web) die: Vec<u8>,
    /// When it was kept, in milliseconds since 1970, where its clock's file says.
    pub(in crate::web) at: Option<f64>,
    /// Its SIM card as its file; `None`: there is none, or it does not read.
    pub(in crate::web) sim: Option<Vec<u8>>,
}

/// A phone folder's memory as it was last kept, the running phone's of another tab too ([`Kept`]), with the SIM card and
/// the clock as they were kept with it ([`kept_with`]). What a phone with a DiskOnChip starts from there is given to
/// `starts_from`. `None`: it has no memory.
///
/// # Errors
/// The storage's words.
pub(in crate::web) async fn kept_state(
    store: &Store,
    dir: &PhoneDir,
    starts_from: impl FnOnce(&ngfxe_card::volumes::Volume<'_>),
) -> Result<Option<KeptState>, String> {
    let kept = Kept { store, dir };
    let read = within(STAGE_MS, ngfxe_app_shell::journal::read_committed(&kept)).await;
    let read = read.ok_or_else(|| not_answered("reading the phone's memory"))??;
    let Some(Committed { die, nand, with, .. }) = read.filter(|c| !c.die.is_empty()) else {
        return Ok(None);
    };
    let clock = kept_with(store, dir, &with, &dir.rtc()).await?;
    let at = clock
        .and_then(|b| ngfxe_host::rtc::parse(&b).ok())
        .map(|s| s.saved_unix as f64 * 1_000.0);
    let die = ngfxe_card::volumes::files_in(die, nand, starts_from).map_err(|e| e.to_string())?;
    let card = ngfxe_emu_session::open::media::beside(&dir.die(), ngfxe_emu_session::open::media::SIM);
    let sim = kept_with(store, dir, &with, &card).await?;
    Ok(Some(KeptState { die, at, sim }))
}

/// The file at `path` that is kept with the die of `dir`: the journal's (`with`), which is the newer one while the phone
/// runs, as the file is written when the phone stops; else its own. `None`: there is none, or it does not read.
///
/// # Errors
/// The storage did not answer.
async fn kept_with(store: &Store, dir: &PhoneDir, with: &[With], path: &str) -> Result<Option<Vec<u8>>, String> {
    if let Some((_, b)) = with.iter().find(|(rel, _)| format!("{}/{rel}", dir.path) == path) {
        return Ok(Some(b.clone()));
    }
    let own = within(FILE_MS, read_any(store, path)).await;
    Ok(own.ok_or_else(storage_silent)?.ok().flatten())
}

/// What the zip of a phone that never ran adds, by its path in the folder: the memory it would start with, its flash
/// image laid as its first die (`ngfxe_app_shell::startdie::first_die`), and each medium lying beside the image (a
/// 6230's NAND, `layout::MEDIA_BESIDE_IMAGE`) beside that die, where a session reads it, erased where the phone was made
/// of an image without it (`crate::kept::first_medium`), so the zip brings the phone back, whole, in a browser without
/// that image.
///
/// # Errors
/// No image is named, its image or a medium beside it does not read, or the image does not lay: an export without it
/// would not bring the phone back as it would start.
async fn first_memory(store: &Store, dir: &PhoneDir) -> Result<Vec<(String, Vec<u8>)>, String> {
    let Some(record) = ngfxe_app_shell::web::phones::record_of(store, dir)
        .await
        .filter(|r| !r.image.is_empty())
    else {
        return Err("the phone's memory is not in this browser's storage".to_owned());
    };
    let bytes = match read_any(store, &record.image).await {
        Ok(Some(b)) => b,
        Ok(None) => {
            return Err(format!(
                "it has never run and its flash image {} is not here",
                record.image
            ));
        }
        Err(e) => return Err(format!("it has never run and its flash image does not read ({e})")),
    };
    let name = record.image.rsplit('/').next().unwrap_or(&record.image);
    let die = ngfxe_app_shell::startdie::first_die(name, &bytes)?;
    let rel = dir
        .die()
        .strip_prefix(&format!("{}/", dir.path))
        .map(str::to_owned)
        .ok_or_else(|| "its memory's place is outside its folder".to_owned())?;
    let mut first = vec![(rel.clone(), die)];
    let board = ngfxe_app_shell::phones::beside_image(&record);
    for slot in layout::MEDIA_BESIDE_IMAGE {
        let at = ngfxe_emu_session::open::media::beside(&record.image, slot);
        match read_any(store, &at).await {
            Ok(Some(b)) => first.push((ngfxe_emu_session::open::media::beside(&rel, slot), b)),
            Ok(None) => first.extend(
                crate::kept::first_medium(&record, &board, slot)?
                    .map(|b| (ngfxe_emu_session::open::media::beside(&rel, slot), b)),
            ),
            Err(e) => {
                return Err(format!(
                    "it has never run and the {slot} beside its flash image does not read ({e})"
                ));
            }
        }
    }
    Ok(first)
}

/// Export given up: `stage`, what it was doing, did not answer in [`STAGE_MS`].
fn unanswered(stage: &str) -> String {
    format!("Export: {}: nothing exported", not_answered(stage))
}

/// The files of the phone's folder `dir` for its zip; `None`: there is no phone in it, neither its record nor its memory,
/// as after the browser deleted the site's files (a running phone's too, whose open files still read).
///
/// # Errors
/// Why nothing is exported: the folder does not list, asked again for up to [`REFUSED_MS`].
async fn listed(store: &Store, dir: &PhoneDir) -> Result<Option<Vec<String>>, String> {
    let walk = async {
        let start = js_sys::Date::now();
        loop {
            match store.walk(&dir.path).await {
                Err(_) if js_sys::Date::now() - start < REFUSED_MS => super::sleep_ms(REFUSED_AGAIN_MS).await,
                r => return r,
            }
        }
    };
    let walked = within(STAGE_MS, walk)
        .await
        .ok_or_else(|| unanswered("listing the phone's files"))?;
    let files = match walked {
        Ok(files) => files,
        // the whole database's word (IndexedDB)
        Err(e) if crate::refusals::browser(&e) == crate::driver::GONE => return Ok(None),
        Err(e) => {
            return Err(format!(
                "Export: the phone's files were not listed: {e}: nothing exported"
            ));
        }
    };
    let die = dir.die();
    let phone = |f: &String| f == RECORD_FILE || format!("{}/{f}", dir.path) == die;
    Ok(files.iter().any(phone).then_some(files))
}

/// Why there is no zip of a phone that does not run and whose files the browser deleted.
const FILES_GONE: &str = "Export: the phone's files are no longer in this browser's storage: nothing exported";

/// The flash image the snapshots of the phone in `dir` were taken on, where only the library has it, for its zip
/// ([`kept_images::for_export`]); `key`: the phone's row, empty for the one that runs.
///
/// # Errors
/// Why nothing is exported.
async fn image_of_the_history(
    w: &Shared,
    store: &Store,
    dir: &PhoneDir,
    key: &str,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let key = if key.is_empty() {
        phone_key(dir.slug())
    } else {
        key.to_owned()
    };
    let Some((img, _)) = row(w, store, &key).await else {
        return Ok(Vec::new());
    };
    let image = img.path.display().to_string();
    match within(STAGE_MS, Box::pin(kept_images::for_export(store, dir, &image))).await {
        Some(r) => r.map_err(|e| format!("Export: {e}: nothing exported")),
        None => Err(unanswered("reading the phone's flash image")),
    }
}

/// The zip *Export phone instance* makes of a phone's folder: its pieces, kept by the browser as they are made, never whole
/// in this module's memory.
pub(super) struct Archive {
    zip: ngfxe_app_shell::zip::Stream,
    parts: js_sys::Array,
    dir: PhoneDir,
    unix: u64,
}

impl Archive {
    /// An empty one, of the phone's folder `dir`.
    pub(super) fn of(dir: &PhoneDir) -> Archive {
        Archive {
            zip: ngfxe_app_shell::zip::Stream::new(),
            parts: js_sys::Array::new(),
            dir: dir.clone(),
            unix: u64::try_from(now_unix()).unwrap_or(0),
        }
    }

    fn give(&self, b: &[u8]) {
        self.parts.push(&js_sys::Uint8Array::from(b));
    }

    /// The folder's file `rel` as `b`, as it is.
    ///
    /// # Errors
    /// The zip's words.
    fn file(&mut self, rel: &str, b: &[u8]) -> Result<(), String> {
        let header = self.zip.file(&format!("{}/{rel}", self.dir.slug()), b, self.unix)?;
        self.give(&header);
        self.give(b);
        Ok(())
    }

    /// The folder's file at `path` in storage, as an export without the history gives it out ([`travel::given_out`]).
    ///
    /// # Errors
    /// The zip's words.
    pub(super) fn file_at(&mut self, path: &str, b: &[u8]) -> Result<(), String> {
        let rel = path.strip_prefix(&self.dir.path).and_then(|r| r.strip_prefix('/'));
        let Some((rel, b)) = rel.and_then(|rel| Some((rel, travel::given_out(rel, b, false)?))) else {
            return Ok(());
        };
        self.file(rel, &b)
    }

    /// The zip handed to the page as a file.
    ///
    /// # Errors
    /// In Export's words: the browser does not take it in whole.
    async fn given(self, w: &Shared) -> Result<(), String> {
        let name = format!("{}.zip", self.dir.slug());
        let Archive { zip, parts, .. } = self;
        let end = zip.finish().map_err(|e| format!("Export: {e}: nothing exported"))?;
        parts.push(&js_sys::Uint8Array::from(&end[..]));
        let given = crate::web::try_download_parts(w, &name, &parts, "application/zip");
        if within(STAGE_MS, given).await.unwrap_or(false) {
            Ok(())
        } else {
            Err(format!(
                "Export: the browser would not make a file of {name}: nothing exported"
            ))
        }
    }
}

/// *Export phone instance*: a row's phone folder (an empty key: the running phone's) as a zip download, its kept state
/// written first. The zip holds the folder's state as last committed (its die read between two agreeing reads of its
/// journal, with the journal's newest record laid over it, [`Kept`]; never the journal itself), so never a mix of two
/// moments, whether the phone runs here, in another tab or nowhere; if the running phone's state could not be kept
/// since, it says the zip holds the older one. The zip holds every file the folder listed or there is none: only a file of
/// the history may go meanwhile ([`travel::past`]), as a running phone's oldest do. Where the browser deleted the files of
/// the phone that runs here ([`listed`]), the zip is made from the phone itself ([`from_memory`]). It never fails silently:
/// a stage the storage does not answer in time ([`STAGE_MS`]; the keeper's wait: [`crate::keeper_wait`]), a folder not
/// listed, or with no phone in it, a file that does not read ([`REFUSED_MS`]) or a zip not made, or not taken in whole by
/// the browser, each ends it with an error naming what, exporting nothing.
pub(super) async fn export(w: &Shared, key: &str, history: bool) {
    if let Err(why) = Box::pin(zipped(w, key, history)).await {
        failed(w, why);
    }
}

/// [`export`]'s work.
///
/// # Errors
/// Why nothing is exported.
async fn zipped(w: &Shared, key: &str, history: bool) -> Result<(), String> {
    let store = store_of(w).ok_or_else(|| format!("Export: {NO_STORE}: nothing exported"))?;
    let running = w.borrow().phone.as_ref().map(|p| PhoneDir {
        path: p.dir().to_owned(),
    });
    let dir = match running.clone() {
        // the phone that runs, by its row's key too, which the list has no longer once its files are gone
        Some(d) if key.is_empty() || phone_key(d.slug()) == key => d,
        None if key.is_empty() => return Err("Export: no phone runs: nothing exported".to_owned()),
        _ => match within(STAGE_MS, row(w, &store, key)).await {
            Some(Some((_, d))) => d,
            Some(None) => {
                return Err(format!(
                    "Export: {key} is not in this browser's storage: nothing exported"
                ));
            }
            None => return Err(unanswered("finding the phone in this browser's storage")),
        },
    };
    let runs = running.as_ref() == Some(&dir);
    let mut unkept_since = None;
    if runs {
        unkept_since = crate::web::with_phone(w, |p, host| {
            p.command(PhoneCmd::Persist, host);
            p.unkept_since()
        })
        .flatten();
    }
    // what the keeper was given before now (a snapshot or a screenshot just taken) goes into the zip too: never a zip
    // without it
    if let Some(words) = keeper_wait::given_up(wait_for_keeper(w).await) {
        return Err(words);
    }
    let whole = match listed(&store, &dir).await? {
        Some(files) => Box::pin(from_folder(w, &store, &dir, (key, history), files)).await?,
        None => None,
    };
    if let Some(zip) = whole {
        zip.given(w).await?;
        if let Some(since) = unkept_since {
            let ago = now_unix().saturating_sub(since);
            notice(w, Notice::error(crate::refusals::exported_older(ago, false)));
        }
        return Ok(());
    }
    if !runs {
        return Err(FILES_GONE.to_owned());
    }
    let (zip, card_out) = from_memory::export(w, &dir)?;
    zip.given(w).await?;
    if let Some(words) = crate::refusals::exported_from_memory(history, card_out) {
        notice(w, Notice::error(words));
    }
    Ok(())
}

/// The zip of the phone's folder `dir`, which has `files`, with its history or without; `key`: its row. `None`: the
/// browser deleted the files meanwhile.
///
/// # Errors
/// Why nothing is exported.
async fn from_folder(
    w: &Shared,
    store: &Store,
    dir: &PhoneDir,
    (key, history): (&str, bool),
    mut files: Vec<String>,
) -> Result<Option<Archive>, String> {
    // the die as committed with its card and its clock, all of one moment, its journal never in the zip (a file open is
    // read through its one handle)
    let journal_paths = dir.journal();
    let die_path = dir.die();
    let nand_path = nand_of(&die_path);
    let kept = Kept { store, dir };
    // boxed: held in this frame, its future alone would take it past a frame's limit
    let state = within(STAGE_MS, Box::pin(ngfxe_app_shell::journal::read_committed(&kept)))
        .await
        .ok_or_else(|| unanswered("reading the phone's memory"))?
        // never a zip without it: taken in again, it would be a phone that never ran
        .map_err(|e| format!("Export: the phone's memory did not read: {e}: nothing exported"))?;
    let with = state.as_ref().map_or(&[][..], |s| s.with.as_slice());
    if let Some(s) = &state {
        let record = Box::pin(ngfxe_app_shell::web::phones::record_of(store, dir)).await;
        let board = record.as_ref().map(ngfxe_app_shell::phones::beside_image);
        crate::kept::whole_memory(&board.unwrap_or_default(), |slot| {
            slot != crate::kept::NAND || !s.nand.is_empty()
        })
        .map_err(|e| format!("Export: {e}: nothing exported"))?;
    }
    // a phone that never ran (no memory kept, none committed) carries the memory it would start with
    let mut first = if state.is_none() {
        // boxed: its reads' future is large and would otherwise sit in this frame
        within(STAGE_MS, Box::pin(first_memory(store, dir)))
            .await
            .ok_or_else(|| unanswered("reading the phone's flash image"))?
            .map_err(|e| format!("Export: {e}: nothing exported"))?
    } else {
        Vec::new()
    };
    // the history's snapshots go with the flash image they were taken on, where only the library has it
    if history {
        first.extend(Box::pin(image_of_the_history(w, store, dir, key)).await?);
    }
    // the memory's, whatever the listing said, and those the folder has no file of yet
    let media = state.iter().flat_map(|s| [(&die_path, &s.die), (&nand_path, &s.nand)]);
    let media = media
        .filter(|(_, b)| !b.is_empty())
        .filter_map(|(p, _)| p.strip_prefix(&dir.path)?.strip_prefix('/'));
    for rel in media.chain(with.iter().map(|(rel, _)| rel.as_str())) {
        if !files.iter().any(|f| f == rel) {
            files.push(rel.to_owned());
        }
    }
    let mut zip = Archive::of(dir);
    let not_made = |e: String| format!("Export: {e}: nothing exported");
    for rel in files {
        let path = format!("{}/{rel}", dir.path);
        // a file `first` stands in for goes once, as `first` has it: never two of one name in the zip
        if journal_paths.contains(&path) || !travel::goes(&rel, history) || first.iter().any(|(f, _)| *f == rel) {
            continue;
        }
        // a file open here (the running phone's kept die, the log the keeper is writing) is read through its one handle
        // (`store`'s owners), never a second
        let newer = with.iter().find(|(r, _)| *r == rel).map(|(_, b)| b.clone());
        let read = if path == die_path || path == nand_path {
            // gone since the walk (the phone reset), or a die without its NAND
            let Some(s) = &state else { continue };
            Ok(Some(if path == die_path { &s.die } else { &s.nand }.clone()))
        } else if newer.is_some() {
            Ok(newer)
        } else {
            within(STAGE_MS, read_sure(store, &path))
                .await
                .ok_or_else(|| unanswered(&format!("reading {rel}")))?
        };
        let b = match read {
            Ok(Some(mut b)) => {
                let added = state.iter().flat_map(|s| &s.added).filter(|a| a.path == rel);
                added.for_each(|a| a.lay_on(&mut b));
                b
            }
            // gone since the walk (a replay pruned)
            Ok(None) if travel::past(&rel) => continue,
            Ok(None) => return Err(format!("Export: {rel} went as it was read: nothing exported")),
            Err(e) => return Err(format!("Export: {rel} did not read: {e}: nothing exported")),
        };
        let Some(b) = travel::given_out(&rel, &b, history) else {
            continue;
        };
        zip.file(&rel, &b).map_err(not_made)?;
    }
    for (rel, b) in &first {
        zip.file(rel, b).map_err(not_made)?;
    }
    // a browser that deletes a site's files deletes them all, and an open one still reads: the phone is looked for again,
    // so that none of the files that went meanwhile passes for one of the history
    Ok(listed(store, dir).await?.map(|_| zip))
}

/// *Export flash image…*: a flash image's bytes as kept, downloaded under `name` (a die's own file name is `final.nor`
/// whatever its firmware, so the page names it), and each medium kept beside it (the 6230's NAND) downloaded after it
/// under the same name with its own extension (`crate::image_export`). Imported again together, the files are an image
/// like any other. Like *Export phone instance*, it never fails silently: each read is bounded ([`STAGE_MS`]), a
/// download the browser cannot make is reported, and every ending with nothing exported says so ("...: nothing
/// exported", the words the page's wait knows). Every file is read and made before the first is handed over, so an
/// export that fails hands over none. With `snapshot`, the flash image of the phone `key` as that snapshot of it holds
/// it, its NAND too.
pub(super) async fn export_image(w: &Shared, key: &str, name: &str, snapshot: Option<&str>) {
    let Some(store) = store_of(w) else {
        failed(w, format!("Export flash image: {NO_STORE}: nothing exported"));
        return;
    };
    let files = match snapshot {
        Some(file) => match within(STAGE_MS, Box::pin(image_in(w, &store, key, file))).await {
            Some(Ok(media)) => Ok(image_export::of_media(name, media)),
            Some(Err(e)) => Err(e),
            None => Err(not_answered(&format!("reading {key}"))),
        },
        None => Box::pin(kept_image(&store, key, name)).await,
    };
    let why = match files {
        Ok(files) => {
            let given = crate::web::try_downloads(w, &files, "application/octet-stream");
            match within(STAGE_MS, given).await {
                Some(Ok(())) => return,
                Some(Err(refused)) => format!("the browser would not make a file of {refused}"),
                None => not_answered("making the file"),
            }
        }
        Err(why) => why,
    };
    failed(w, format!("Export flash image: {why}: nothing exported"));
}

/// The kept image `key`'s files for its export ([`export_image`]): the image under `name`, then each medium kept beside
/// it under its name beside that one (none where it has none). Each read is bounded on its own ([`STAGE_MS`]), and one
/// that does not answer is said by its file.
async fn kept_image(store: &Store, key: &str, name: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let image = match within(STAGE_MS, store.read(key)).await {
        Some(Ok(Some(b))) => b,
        Some(Ok(None)) => return Err(format!("{key} is not in this browser's storage")),
        Some(Err(e)) => return Err(e),
        None => return Err(not_answered(&format!("reading {key}"))),
    };
    let mut files = vec![(name.to_owned(), image)];
    for (at, out) in image_export::beside_files(key, name) {
        match within(STAGE_MS, store.read(&at)).await {
            Some(Ok(Some(b))) => files.push((out, b)),
            Some(Ok(None)) => {}
            Some(Err(e)) => return Err(e),
            None => return Err(not_answered(&format!("reading {at}"))),
        }
    }
    Ok(files)
}

/// The phone's media as the snapshot `file` of the phone `key` holds them, its flash image first.
async fn image_in(w: &Shared, store: &Store, key: &str, file: &str) -> Result<Vec<snapshot::Medium>, String> {
    let dir = crate::web::phones::folder_with(w, key, file)
        .ok_or_else(|| format!("{file} is not a snapshot of that phone"))?;
    keeper_caught_up(w).await;
    let image = Box::pin(row(w, store, &phone_key(dir.slug()))).await;
    let image = image.map_or_else(|| dir.die(), |(img, _)| img.path.display().to_string());
    let bytes = store.read(file).await?.ok_or_else(|| format!("{file} is gone"))?;
    let (start, laid) = snapshot_start(store, &dir, file, &image)
        .await
        .ok_or_else(|| NO_START_DIE.to_owned())?;
    let mut disk = read_over(store, &start, &bytes).await;
    snapshot::media(&bytes, &laid, &mut |_| disk.take())
}

/// The file beside the die `start` that the snapshot `bytes` is read over (`snapshot::read_over`), where it has one.
async fn read_over(store: &Store, start: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let at = ngfxe_emu_session::open::media::beside(start, snapshot::read_over(bytes)?);
    super::power::read_upto(store, &at, ngfxe_card::disk::FILE_MAX)
        .await
        .ok()
        .flatten()
}

/// The memory in the snapshot `file` of the phone folder `dir`, whose flash image is `image`: read over the start die it
/// names, with the memory card kept beside that die (`crate::snapshot_memory`). `sim`: what the phone's options have in
/// its SIM card holder.
///
/// # Errors
/// In words: the snapshot or its start die does not read.
pub(in crate::web) async fn memory_in(
    store: &Store,
    dir: &PhoneDir,
    (file, image): (&str, &str),
    sim: SimChoice,
) -> Result<crate::snapshot_memory::Memory, String> {
    use ngfxe_emu_session::open::media::{MMC, beside};
    let snap = store.read(file).await?.ok_or_else(|| format!("{file} is gone"))?;
    let (start, laid) = snapshot_start(store, dir, file, image)
        .await
        .ok_or_else(|| NO_START_DIE.to_owned())?;
    let its = crate::snapshot_memory::BesideDie {
        card: read_kept(store, &beside(&start, MMC)).await.ok().flatten(),
        disk: read_over(store, &start, &snap).await,
    };
    let has_card = store.exists(&super::media::own_card(dir)).await;
    let with_sim = sim != SimChoice::None && has_sim(store, dir).await;
    crate::snapshot_memory::memory(&snap, &laid, its, has_card, with_sim)
}

/// Whether the phone in `dir` has a SIM card of its own kept: its file, or the journal's, which has it first
/// ([`kept_with`]).
async fn has_sim(store: &Store, dir: &PhoneDir) -> bool {
    let card = ngfxe_emu_session::open::media::beside(&dir.die(), ngfxe_emu_session::open::media::SIM);
    if store.exists(&card).await {
        return true;
    }
    let journal = within(FILE_MS, Kept { store, dir }.journal()).await;
    let Some(Ok(journal)) = journal else { return false };
    journal
        .iter()
        .filter_map(|b| ngfxe_app_shell::journal::parse(b))
        .any(|r| r.with.iter().any(|(rel, _)| format!("{}/{rel}", dir.path) == card))
}

/// A stored file's SHA-256 and size (the running phone's kept die read through its open handle: `store`'s owners).
pub(super) async fn hash_file(w: &Shared, path: &str) {
    // its failure is its own answer's (`error`): the page waits for the path's hash
    let Some(store) = store_of(w) else {
        answer(
            w,
            Event::Hash {
                path: path.to_owned(),
                size: None,
                sha256: None,
                error: Some(NO_STORE.to_owned()),
            },
        );
        return;
    };
    let e = match store.sha256(path).await.ok().flatten() {
        Some((size, sha256)) => Event::Hash {
            path: path.to_owned(),
            size: Some(size),
            sha256: Some(ngfxe_digest::HexDigits::<64>::of(&sha256).to_string()),
            error: None,
        },
        None => Event::Hash {
            path: path.to_owned(),
            size: None,
            sha256: None,
            error: Some("no such file".to_owned()),
        },
    };
    answer(w, e);
}

/// A picker's file for the camera, the microphone or a snapshot taken into storage: the `imported` answer and the
/// report's note, else the file left out.
pub(super) async fn import_one(
    w: &Shared,
    purpose: ImportFor,
    file: &JsValue,
    path_hint: &str,
) -> Result<String, LeftOut> {
    let Some(store) = w.borrow().store.clone() else {
        return Err(LeftOut::new(path_hint, NO_STORE));
    };
    let dir = match purpose {
        ImportFor::Snapshot => w
            .borrow()
            .phone
            .as_ref()
            .map_or_else(|| layout::MEDIA.to_owned(), |p| format!("{}/snapshots", p.dir())),
        _ => layout::MEDIA.to_owned(),
    };
    let names: Vec<String> = store
        .list(&dir)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let given = files::name_of(file, path_hint);
    let name = layout::free_name(&given, |n| names.iter().any(|x| x == n));
    let path = format!("{dir}/{name}");
    let r = copy_file(&store, file, path.clone()).await;
    match r {
        Ok(_) => {
            answer(
                w,
                Event::Imported {
                    purpose,
                    path: path.clone(),
                },
            );
            if purpose == ImportFor::Snapshot {
                phone_command(w, PhoneCmd::LoadSnapshot(Some(path.clone())));
            }
            // a picture for the camera or a sound for the microphone: both hosts' note, by the name picked
            Ok(crate::picked::note(purpose, &given).unwrap_or_else(|| format!("{given}: {path}")))
        }
        Err(e) => {
            notice(w, Notice::error(format!("{given} not imported: {e}")));
            Err(LeftOut::new(given, e))
        }
    }
}
