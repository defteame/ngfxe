// SPDX-License-Identifier: MPL-2.0

//! The phones and their snapshots in the browser's storage (`docs/architecture/apps.md#the-apps-crates`): a phone made
//! from a flash image (its folder, its record `phone.toml`, its options), renamed, given another DSP, duplicated,
//! deleted; its snapshots listed, named, deleted. The cards are [`ngfxe_app_shell::cards`]'s, made from what
//! [`super::library`]'s scan read. What each operation writes is both hosts' ([`ngfxe_app_shell::phones`]), and the
//! shell reads and writes a folder's record and a new phone's place in the browser's storage
//! ([`ngfxe_app_shell::web::phones`]); here are the requests over the storage, and this host's refusals.

use std::collections::BTreeSet;

use ngfxe_app_model::command::{NotDeleted, Notice, PhoneCmd};
use ngfxe_app_model::folder;
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_proto::library::SnapshotInfo;
use ngfxe_app_proto::protocol::{DspMode, Event};

use super::library::{
    self, STAGE_MS, keeper_caught_up, not_answered, now_unix, refresh, store_of, wait_for_keeper, within,
};
use super::{Shared, answer, failed, notice, owner, post};
use crate::keeper_wait;
use ngfxe_app_model::store::layout::{self, PhoneDir};
use ngfxe_app_shell::cards::{self, RowKey};
use ngfxe_app_shell::kept;
use ngfxe_app_shell::phones as ops;
use ngfxe_app_shell::storage::Storage as _;
use ngfxe_app_shell::web::phones::{names, place, record_of, write_record};
use ngfxe_app_shell::web::store::Store;
use ngfxe_emu_session::open::media::{MMC, beside};

/// A phone's folder by its key (`phone:<slug>`).
fn dir_of_key(key: &str) -> Option<PhoneDir> {
    RowKey::parse(key).folder().map(PhoneDir::of)
}

/// `make_phone`: a new phone from a firmware image (the protocol's words).
pub(super) async fn make(w: &Shared, image: &str, name: &str, options: PhoneOptions, dsp: DspMode) {
    let Some(store) = store_of(w) else {
        failed(w, format!("The phone was not made: {}", library::NO_STORE));
        return;
    };
    if !store.exists(image).await {
        failed(w, format!("{image} is not in this browser's storage"));
        return;
    }
    let img = library::identify(w, &store, image).await;
    if !img.ok {
        failed(w, format!("This flash image cannot run: {}.", img.why));
        return;
    }
    let (name, dir) = place(&store, name, &cards::new_name(&img)).await;
    // its record, with what it is made as: its board, its DSP per slot, its fitted parts
    let mut record = ops::made(name, now_unix(), dsp, image, &img, &options);
    // what its image came without starts erased, as its page says
    let starts = ops::starts_from(&record.board);
    for slot in ops::beside_image(&record) {
        if store.missing(&beside(image, slot)).await == Ok(true) {
            if starts.contains(&slot) {
                failed(w, ops::not_made_without(slot));
                return;
            }
            record.without.push(slot.to_owned());
        }
    }
    let written = async {
        write_record(&store, &dir, &record).await?;
        store.write(&dir.stamp_path(), img.stamp().to_toml().as_bytes()).await?;
        store.write(&dir.options_path(), options.to_toml().as_bytes()).await
    }
    .await;
    if let Err(e) = written {
        let _ = store.remove(&dir.path).await;
        failed(w, format!("The phone was not made: {e}"));
        return;
    }
    Box::pin(refresh(w)).await;
    answer(
        w,
        Event::Made {
            key: cards::phone_key(dir.slug()),
        },
    );
}

/// What a change of a phone's record says while another tab starts the phone.
const OPENING: &str = "The phone was not changed: it is opening in another tab. Try again in a moment.";

/// `edit_phone`: a phone's name and DSP.
pub(super) async fn edit(w: &Shared, key: &str, name: Option<String>, dsp: Option<DspMode>) {
    let Some(store) = store_of(w) else { return };
    let Some(dir) = dir_of_key(key) else {
        notice(w, Notice::error(format!("{key} is not a phone")));
        return;
    };
    if store.list(&dir.path).await.unwrap_or_default().is_empty() {
        notice(w, Notice::error(format!("{key} is not in this browser's storage")));
        return;
    }
    // held from the look at its record to the end of the write: a start in another tab writes it too
    let Some(files) = owner::hold(w, &dir, owner::CLAIM_MS).await else {
        notice(w, Notice::error(OPENING.to_owned()));
        return;
    };
    let mut r = record_of(&store, &dir).await.unwrap_or_default();
    if let Some(n) = name {
        let (names, _) = names(&store).await;
        if let Err(why) = ops::rename(&mut r, &n, &names) {
            notice(w, Notice::error(why));
            return;
        }
    } else {
        ops::name_if_nameless(&mut r, dir.slug());
    }
    if let Some(d) = dsp {
        r.set_dsp(ops::dsp_word(d));
    }
    match write_record(&store, &dir, &r).await {
        Ok(()) => library::written(w, &dir.record_path(), r.to_toml().as_bytes()),
        Err(e) => notice(w, Notice::error(format!("The phone was not changed: {e}"))),
    }
    drop(files);
    Box::pin(refresh(w)).await;
}

/// `copy_phone`: a phone duplicated under a new name. It never fails silently or hangs: the keeper is waited for by
/// both hosts' rule ([`crate::keeper_wait`]) and each stage that waits on storage is bounded ([`library::STAGE_MS`]); a
/// stage given up ends the duplicate with a message naming it ([`not_duplicated`]), leaving no copy. With a `snapshot` of
/// the phone's, the copy's memory is the one in it (`crate::snapshot_memory`).
pub(super) async fn copy(w: &Shared, key: &str, name: &str, snapshot: Option<&str>) {
    let Some(store) = store_of(w) else {
        failed(w, format!("The phone was not duplicated: {}", library::NO_STORE));
        return;
    };
    let Some(from) = dir_of_key(key) else {
        failed(w, format!("{key} is not a phone"));
        return;
    };
    if let Some(file) = snapshot.filter(|f| !snapshot_in(&from, f)) {
        failed(w, format!("{file} is not a snapshot of that phone"));
        return;
    }
    let files = match within(STAGE_MS, Box::pin(store.walk(&from.path))).await {
        Some(Ok(files)) => files,
        Some(Err(e)) => return not_duplicated(w, &format!("the phone's files were not listed: {e}")),
        None => return not_duplicated(w, &not_answered("listing the phone's files")),
    };
    if files.is_empty() {
        failed(w, format!("{key} is not in this browser's storage"));
        return;
    }
    // the running phone's memory as it is now, and what its keeper was given before
    let running = w.borrow().phone.as_ref().is_some_and(|p| p.dir() == from.path);
    if running {
        let _ = super::with_phone(w, |p, host| p.command(PhoneCmd::Persist, host));
    }
    // what the keeper was given before now goes into the copy too: never a copy without it
    if let Some(why) = keeper_wait::late(wait_for_keeper(w).await) {
        return not_duplicated(w, &why);
    }
    let memory = match snapshot {
        None => None,
        Some(file) => match Box::pin(memory_of(w, &store, &from, (key, file))).await {
            Ok(m) => Some(m),
            Err(why) => return not_from_snapshot(w, &why),
        },
    };
    let Some(old) = within(STAGE_MS, Box::pin(record_of(&store, &from))).await else {
        return not_duplicated(w, &not_answered("reading the phone's record"));
    };
    let old = old.unwrap_or_default();
    let Some((name, to)) = within(STAGE_MS, place(&store, name, &ops::copy_name(&old, from.slug()))).await else {
        return not_duplicated(w, &not_answered("finding a folder for the copy"));
    };
    let (files, newer) = match Box::pin(kept_files(&store, &from, files)).await {
        Ok(f) => f,
        Err(why) => return not_duplicated(w, &why),
    };
    // all of its memory or no copy; one made from a snapshot takes none of it
    let there = |path: &str| newer.iter().any(|(p, _)| p == path);
    if memory.is_none()
        && there(&from.die())
        && let Err(why) = crate::kept::whole_memory(&ops::beside_image(&old), |slot| there(&beside(&from.die(), slot)))
    {
        return not_duplicated(w, &why);
    }
    // the files a duplicate takes (both hosts' one rule, `ngfxe_app_shell::cards::duplicated`, with the starts its
    // snapshots need)
    let all: Vec<&str> = files.iter().map(String::as_str).collect();
    let starts = match within(STAGE_MS, Box::pin(library::starts_duplicated(&store, &from, &all))).await {
        Some(s) => s,
        None => return not_duplicated(w, &not_answered("looking at the phone's snapshots")),
    };
    let taken = files.iter().filter(|r| match memory {
        Some(_) => cards::taken_beside_a_snapshot(r),
        None => cards::duplicated(r) || starts.contains(&r.as_str()),
    });
    let taken: Vec<&str> = taken.map(String::as_str).collect();
    if let Err(why) = Box::pin(copy_files(&store, (&from, &to), &taken, newer)).await {
        Box::pin(let_go(&store, &to)).await;
        return not_duplicated(w, &why);
    }
    if let Some(m) = memory
        && let Err(why) = Box::pin(put_memory(w, &store, (key, &to), m)).await
    {
        Box::pin(let_go(&store, &to)).await;
        return not_from_snapshot(w, &why);
    }
    let r = ops::copied(old, name, now_unix());
    let written = match within(STAGE_MS, Box::pin(write_record(&store, &to, &r))).await {
        Some(r) => r,
        None => Err(not_answered("writing the copy's record")),
    };
    if let Err(why) = written {
        Box::pin(let_go(&store, &to)).await;
        return not_duplicated(w, &why);
    }
    Box::pin(refresh(w)).await;
    answer(
        w,
        Event::Made {
            key: cards::phone_key(to.slug()),
        },
    );
}

/// The file at `path`; `None` only where the storage itself says that there is none (a lookup that failed reads as none
/// too: `Store::missing`).
///
/// # Errors
/// The storage's, or a file that is there and does not open.
async fn read_known(store: &Store, path: &str) -> Result<Option<Vec<u8>>, String> {
    let b = store.read(path).await?;
    if b.is_none() && !store.missing(path).await? {
        return Err("it is there and does not open".to_owned());
    }
    Ok(b)
}

/// The folder of a copy given up, removed as far as the storage lets it.
async fn let_go(store: &Store, to: &PhoneDir) {
    let _ = within(STAGE_MS, store.remove(&to.path)).await;
}

/// The files `taken` of the phone `from` copied into the new folder `to`, those in `newer` with the bytes given there.
async fn copy_files(
    store: &Store,
    (from, to): (&PhoneDir, &PhoneDir),
    taken: &[&str],
    mut newer: Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    for rel in taken {
        let src = format!("{}/{rel}", from.path);
        let at = newer.iter().position(|(p, _)| *p == src);
        let newer = at.map(|k| core::mem::take(&mut newer[k].1));
        Box::pin(copy_file(store, (&src, newer), &format!("{}/{rel}", to.path), rel)).await?;
    }
    Ok(())
}

/// The file `rel` of a phone copied to `to`: the bytes given, else those of `src` (none there: nothing to copy).
async fn copy_file(store: &Store, (src, newer): (&str, Option<Vec<u8>>), to: &str, rel: &str) -> Result<(), String> {
    let b = match newer {
        Some(b) => b,
        None => match within(STAGE_MS, read_known(store, src)).await {
            Some(Ok(Some(b))) => b,
            Some(Ok(None)) => return Ok(()),
            Some(Err(e)) => return Err(format!("{rel}: {e}")),
            None => return Err(not_answered(&format!("reading {rel}"))),
        },
    };
    match within(STAGE_MS, store.write(to, &b)).await {
        Some(r) => r.map_err(|e| format!("{rel}: {e}")),
        None => Err(not_answered(&format!("writing {rel}"))),
    }
}

/// The phone's `files` with those of its state as last committed, and that state's bytes by their paths in storage: all of
/// one moment, since a running phone's card and clock are newer in its journal than in their files.
async fn kept_files(
    store: &Store,
    from: &PhoneDir,
    files: Vec<String>,
) -> Result<(BTreeSet<String>, Vec<(String, Vec<u8>)>), String> {
    let kept = library::Kept { store, dir: from };
    let state = match within(STAGE_MS, ngfxe_app_shell::journal::read_committed(&kept)).await {
        Some(Ok(s)) => s,
        Some(Err(e)) => return Err(format!("the phone's memory did not read: {e}")),
        None => return Err(not_answered("reading the phone's memory")),
    };
    let mut files: BTreeSet<String> = files.into_iter().collect();
    let mut newer = Vec::new();
    let [die, nand] = [from.die(), library::nand_of(&from.die())];
    let Some(s) = state else {
        // no memory of its own: a NAND without its die is none
        files.retain(|rel| ![&die, &nand].contains(&&format!("{}/{rel}", from.path)));
        return Ok((files, newer));
    };
    {
        newer.push((die, s.die));
        // each file with what it may not have yet
        let lay = |at: &str, b: &mut Vec<u8>| {
            let its = s.added.iter().filter(|a| format!("{}/{}", from.path, a.path) == at);
            its.for_each(|a| a.lay_on(b));
        };
        // the memory card's
        let card = beside(&from.die(), MMC);
        if s.added.iter().any(|a| format!("{}/{}", from.path, a.path) == card)
            && let Some(Ok(Some(mut b))) = within(STAGE_MS, read_known(store, &card)).await
        {
            lay(&card, &mut b);
            newer.push((card, b));
        }
        let mut its = s.nand;
        if !its.is_empty() {
            lay(&nand, &mut its);
            newer.push((nand, its));
        }
        for (rel, b) in s.with {
            newer.push((format!("{}/{rel}", from.path), b));
            files.insert(rel);
        }
    }
    Ok((files, newer))
}

/// A duplicate given up: why, said (the copy begun let go by its caller).
fn not_duplicated(w: &Shared, why: &str) {
    failed(w, format!("The phone was not duplicated: {why}"));
}

/// A phone from a snapshot's memory given up, as [`not_duplicated`].
fn not_from_snapshot(w: &Shared, why: &str) {
    failed(w, format!("The phone was not made from the snapshot: {why}"));
}

/// The memory in the snapshot `file` of the phone `key`, whose folder is `from`.
///
/// # Errors
/// In words: the snapshot, or the die it was taken on, does not read.
pub(super) async fn memory_of(
    w: &Shared,
    store: &Store,
    from: &PhoneDir,
    (key, file): (&str, &str),
) -> Result<crate::snapshot_memory::Memory, String> {
    let row = Box::pin(library::row(w, store, key)).await;
    let image = row.map_or_else(|| from.die(), |(img, _)| img.path.display().to_string());
    let base = w.borrow().recent.defaults.clone();
    let sim = ngfxe_app_shell::web::library::phone_options(store, from, &base)
        .await
        .sim;
    within(STAGE_MS, Box::pin(library::memory_in(store, from, (file, &image), sim)))
        .await
        .unwrap_or_else(|| Err(not_answered("reading the snapshot")))
}

/// The memory of a snapshot of the phone `key` written into the new phone folder `to`, under this machine behaviour,
/// which keeps it from here on whatever the options it took say.
///
/// # Errors
/// In words: what was not written.
async fn put_memory(
    w: &Shared,
    store: &Store,
    (key, to): (&str, &PhoneDir),
    memory: crate::snapshot_memory::Memory,
) -> Result<(), String> {
    for (name, b) in &memory.files {
        let at = format!("{}/{}/{name}", to.path, folder::MEDIA_DIR);
        match within(STAGE_MS, store.write(&at, b)).await {
            Some(r) => r.map_err(|e| format!("{name}: {e}"))?,
            None => return Err(not_answered(&format!("writing {name}"))),
        }
    }
    let row = Box::pin(library::row(w, store, key)).await;
    let ours = crate::kept::behaviour_of(row.as_ref().map(|(img, _)| img));
    let machine = format!("{}/{}", to.path, kept::FILE);
    let found = store.read(&machine).await?;
    let found = found.map(|b| String::from_utf8_lossy(&b).into_owned());
    let text = kept::made_from_a_snapshot(found.as_deref(), ours);
    store.write(&machine, text.as_bytes()).await?;
    let base = w.borrow().recent.defaults.clone();
    let options = ngfxe_app_shell::web::library::phone_options(store, to, &base).await;
    let options = PhoneOptions {
        keep_state: true,
        ..options
    };
    store.write(&to.options_path(), options.to_toml().as_bytes()).await
}

/// `remove` of a phone's key: its folder, all of it (not while it runs, here or in another tab), and its translators'
/// stores.
pub(super) async fn remove(w: &Shared, key: &str) {
    let Some(store) = store_of(w) else { return };
    let Some(dir) = dir_of_key(key) else {
        notice(w, Notice::error(format!("{key} is not a phone")));
        return;
    };
    if w.borrow().phone.as_ref().is_some_and(|p| p.dir() == dir.path) {
        notice(w, Notice::error("Stop it first"));
        return;
    }
    keeper_caught_up(w).await;
    // refused before anything of it goes: IndexedDB would let a running phone's folder be removed under it
    if let Some(own) = owner::claim(w, &dir, owner::CLAIM_MS).await {
        match store.remove(&dir.path).await {
            Err(e) => notice(w, Notice::not_deleted(NotDeleted::Phone(e))),
            // its stores once it is gone (a phone that stays keeps them)
            Ok(()) => remove_stores(&store, dir.slug()).await,
        }
        own.let_go().await;
    } else {
        let why = owner::OPEN_ELSEWHERE.to_owned();
        notice(w, Notice::not_deleted(NotDeleted::Phone(why)));
    }
    Box::pin(refresh(w)).await;
}

/// The translators' stores of the phone folder `phones/<phone>`, every build's, removed with the phone: no phone takes
/// them now (`ngfxe_app_shell::xlat_store::of_phone`). One that does not go is left for *Remove leftovers*.
async fn remove_stores(store: &Store, phone: &str) {
    use ngfxe_app_shell::xlat_store::{DIR, of_phone};
    for (name, folder) in store.list(DIR).await.unwrap_or_default() {
        if !folder && of_phone(&name, phone) {
            let _ = store.remove(&format!("{DIR}/{name}")).await;
        }
    }
}

/// The folder of the phone a snapshot command names, where `file` is one of its snapshots.
pub(super) fn folder_with(w: &Shared, key: &str, file: &str) -> Option<PhoneDir> {
    folder_of(w, key).filter(|d| snapshot_in(d, file))
}

/// The folder a snapshot command names: a phone's, or (an empty key) the running phone's.
fn folder_of(w: &Shared, key: &str) -> Option<PhoneDir> {
    if key.is_empty() {
        return w.borrow().phone.as_ref().map(|p| PhoneDir {
            path: p.dir().to_owned(),
        });
    }
    dir_of_key(key)
}

/// A phone's snapshots, newest first.
pub(super) async fn list(store: &Store, dir: &PhoneDir) -> Vec<SnapshotInfo> {
    let entries = store.list(&dir.snapshots()).await.unwrap_or_default();
    let mut out = Vec::new();
    for (n, is_dir) in &entries {
        if *is_dir || !n.ends_with(".snap") {
            continue;
        }
        let file = format!("{}/{n}", dir.snapshots());
        let given = match store.read(&folder::snapshot_name_file(&file)).await {
            Ok(Some(b)) => Some(String::from_utf8_lossy(&b).into_owned()),
            _ => None,
        };
        let size = match store.open_existing(&file).await {
            Some(f) => {
                let s = f.size().unwrap_or(0);
                f.close();
                s
            }
            None => 0,
        };
        out.push(ops::snapshot_info(n, file, size, given.as_deref()));
    }
    ops::newest_first(&mut out);
    out
}

/// A phone's snapshots to the page (`snapshots`), once the keeper has written what it was given.
pub(super) async fn snapshots(w: &Shared, key: &str) {
    let Some(store) = store_of(w) else { return };
    let Some(dir) = folder_of(w, key) else {
        notice(w, Notice::error("No phone is running"));
        return;
    };
    keeper_caught_up(w).await;
    let list = list(&store, &dir).await;
    post(
        w,
        Event::Snapshots {
            key: cards::phone_key(dir.slug()),
            list,
        },
    );
}

/// A snapshot's file checked to be one of the folder's.
fn snapshot_in(dir: &PhoneDir, file: &str) -> bool {
    layout::parent_of(file) == dir.snapshots() && file.ends_with(".snap")
}

/// `name_snapshot`.
pub(super) async fn name(w: &Shared, key: &str, file: &str, name: &str) {
    let Some(store) = store_of(w) else { return };
    let Some(dir) = folder_with(w, key, file) else {
        notice(w, Notice::error(format!("{file} is not a snapshot of that phone")));
        return;
    };
    keeper_caught_up(w).await;
    if !store.exists(file).await {
        notice(w, Notice::error(format!("{file} is gone")));
        return;
    }
    let clean = folder::clean_name(name);
    let path = folder::snapshot_name_file(file);
    let r = if clean.is_empty() {
        store.remove(&path).await
    } else {
        store.write(&path, clean.as_bytes()).await
    };
    if let Err(e) = r {
        notice(w, Notice::error(format!("The snapshot was not named: {e}")));
    }
    Box::pin(snapshots(w, &cards::phone_key(dir.slug()))).await;
}

/// The folder of the phone whose snapshot `file` is (`phones/<folder>/snapshots/<file>`).
pub(super) fn folder_holding(file: &str) -> PhoneDir {
    PhoneDir::of(layout::name_of(layout::parent_of(layout::parent_of(file))))
}

/// The capture from before a failure `file` is in storage: its folder's oldest beyond those kept go
/// (`folder::captures_let_go`), as a snapshot the person deletes does, with the image kept for them alone. In the
/// keeper's turn, so what was given before is written.
pub(super) async fn captured(w: &Shared, store: &Store, file: &str) {
    let dir = folder_holding(file);
    let names: Vec<String> = store
        .list(&dir.snapshots())
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let gone = folder::captures_let_go(&names, layout::name_of(file));
    for name in &gone {
        let old = format!("{}/{name}", dir.snapshots());
        let _ = super::with_phone(w, |p, _| p.forget_snapshot(&old));
        // one that stays is no loss: it goes with the next
        let _ = store.remove(&old).await;
    }
    if !gone.is_empty() {
        library::sweep_after(w, store, &dir).await;
    }
}

/// `remove_snapshot`.
pub(super) async fn remove_snapshot(w: &Shared, key: &str, file: &str) {
    let Some(store) = store_of(w) else { return };
    let Some(dir) = folder_with(w, key, file) else {
        notice(w, Notice::error(format!("{file} is not a snapshot of that phone")));
        return;
    };
    keeper_caught_up(w).await;
    let _ = super::with_phone(w, |p, _| p.forget_snapshot(file));
    let _ = store.remove(&folder::snapshot_name_file(file)).await;
    if let Err(e) = store.remove(file).await {
        notice(w, Notice::error(format!("The snapshot was not deleted: {e}")));
    }
    library::sweep_after(w, &store, &dir).await;
    Box::pin(snapshots(w, &cards::phone_key(dir.slug()))).await;
    Box::pin(refresh(w)).await;
}
