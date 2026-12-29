// SPDX-License-Identifier: MPL-2.0

//! What lies beside a die in this browser's storage (the SIM card's contents, the 6230's NAND), read for a phone's
//! start: each from beside the die it starts from (a kept phone's `upp.sim` and `upp.nand`, a die cache's `final.nand`,
//! a replay's `start.sim`, or its copy kept packed beside that name), by the session's rule
//! (`ngfxe_emu_session::open::media`), and kept beside the replay folder's copy of the die where the session opens from
//! that copy, as the copy is (`super::starts`), so its log names files that stay. The running phone keeps them with its
//! kept die (the driver's `crate::kept`).

use js_sys::wasm_bindgen::JsValue;
use ngfxe_app_model::command::Notice;
use ngfxe_app_model::folder::{
    CARD_FILE, CARD_MOVING_FILE, CARD_OUT_FILE, CardFrom, CardStep, MEDIA_DIR, card_left, card_steps,
};
use ngfxe_app_model::store::layout::PhoneDir;
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::image::PhoneImage;
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::inputs::InputError;
use ngfxe_emu_session::open::media::{MMC, beside, media_beside};

use super::starts::Copies;
use crate::kept::Own;
use crate::web::{Shared, answer, failed, owner};
use ngfxe_app_shell::web::store::Store;

/// What lies beside the die of the session `so` opens, into `inputs` (which holds its image): each read from beside
/// `from`, the die the phone starts from, and written beside the image the session opens where that is a copy of `from`.
/// One not in storage is given as missing: the session starts with a new SIM card and no memory card, and refuses a die
/// whose medium is missing unless the start has it laid erased (`crate::kept::lay_missing`).
/// `card`: the phone's own memory card, wherever it starts from (a snapshot's lies beside `from`).
/// `held`: files of the folder that are newer in its journal (`super::scan::settle`), each by its path in storage.
///
/// The memory card is kept once for every start that has it (`startdie::SHARED_CARDS`): one known already (by the note
/// beside the phone's own card, or by the name a replay folder gives it) is named on the copy's `start.hash` and nothing
/// is written; a new one is kept by the [`CardJob`] this returns.
pub(super) async fn read_beside(
    store: &Store,
    so: &SessionOptions,
    from: &str,
    card: Option<&str>,
    held: &[(String, Vec<u8>)],
    inputs: &mut SessionInputs,
    copies: &mut Copies,
) -> Option<CardJob> {
    let Some(ImageSource::Flash(image)) = &so.media.image else {
        return None;
    };
    let mut job = None;
    // never written beside an image that other phones are made from
    let copied = image.as_str() != from;
    for (slot, at) in media_beside(so, inputs) {
        let own = slot.0.rsplit_once('.').map_or(slot.0.as_str(), |(_, s)| s);
        let src = match card.filter(|_| own == MMC) {
            Some(card) => card.to_owned(),
            None => beside(from, own),
        };
        let newer = held.iter().find(|(p, _)| *p == src).map(|(_, b)| b.clone());
        let kept = match newer {
            Some(b) => Ok(Some(b)),
            None => match read_again(store, &src).await {
                // a replay's copy, kept packed beside its name, or its card kept once for every start that had it
                Ok(None) => match packed(store, &src, &slot.0).await {
                    Ok(None) => super::power::read_shared_card(store, &src).await,
                    r => r,
                },
                r => r,
            },
        };
        let read = match kept {
            Ok(Some(b)) if src != at && copied && own == MMC => {
                job = card_for(store, &at, &src, card, &b).await;
                Ok(b)
            }
            Ok(Some(b)) => {
                if src != at && copied {
                    let _ = copies.keep(store, &at, &b).await;
                }
                Ok(b)
            }
            Ok(None) => Err(InputError::missing(BlobKind::Image, &src)),
            // there, and not to be read: the session does not start over it
            Err(_) => Err(InputError::cannot_open(BlobKind::Image, &src)),
        };
        inputs.media.push((slot, read));
    }
    job
}

/// The memory card a start's replay folder has (`at`, its `start.mmc`), `src` the file it was read from (the phone's own
/// card, `own`, or a replay's), `bytes` as read: known already, it is named on the folder's `start.hash` and nothing is
/// written; else the [`CardJob`] that keeps it.
async fn card_for(store: &Store, at: &str, src: &str, own: Option<&str>, bytes: &[u8]) -> Option<CardJob> {
    let stamp = ngfxe_app_shell::startdie::card_stamp(bytes)?;
    let known = match own {
        Some(own) => store
            .read(&format!("{own}{}", ngfxe_app_shell::startdie::CARD_NOTE))
            .await
            .ok()
            .flatten()
            .and_then(|n| ngfxe_app_shell::startdie::card_noted(&n, stamp)),
        None => super::power::card_named(store, folder_of(src)).await,
    };
    if let Some(card) = known
        && super::power::name_shared_card(store, folder_of(at), card).await
    {
        return None;
    }
    Some(CardJob {
        at: at.to_owned(),
        src: src.to_owned(),
        stamp,
        own: own.map(str::to_owned),
    })
}

/// A path's folder.
fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(f, _)| f)
}

/// A start's memory card kept for its replay folder: read again from `src` and taken as it was at the start, by its
/// `stamp` (`startdie::card_at`); its state worked out (`ngfxe_card::Image::digest`), named on the folder's `start.hash`
/// first, kept as the shared file where it is new (`startdie::SHARED_CARDS`), and for the phone's own card (`own`) noted
/// beside it, so the next start writes none.
///
/// Run once the session runs, off the start's path, where the phone goes on from what its folder keeps: what it writes to
/// its card goes to the file's end. A phone that starts from anything else has its files written whole first, so there it
/// is run before the session opens.
pub(super) struct CardJob {
    at: String,
    src: String,
    stamp: (u64, u64),
    own: Option<String>,
}

impl CardJob {
    /// Runs it: whether the card is kept. Why it is not goes to the browser's console; the person is told by the running
    /// phone (`Phone::card_not_kept`).
    pub(super) async fn run(self, store: &Store) -> bool {
        let r = self.keep(store).await;
        if let Err(why) = &r {
            web_sys::console::info_1(&format!("the replay's memory card not kept: {why}").into());
        }
        r.is_ok()
    }

    /// The card's sectors and digest once it is kept, or why it is not, in words.
    async fn keep(self, store: &Store) -> Result<(u32, u64), String> {
        use ngfxe_app_shell::startdie;
        let file = match read_again(store, &self.src).await? {
            Some(b) => b,
            None => super::power::read_kept(store, &self.src)
                .await?
                .ok_or_else(|| format!("{} is gone", self.src))?,
        };
        let bytes =
            startdie::card_at(&file, self.stamp).ok_or_else(|| format!("{} changed since the start", self.src))?;
        let image = ngfxe_card::Image::open(bytes).map_err(|e| format!("{}: {e}", self.src))?;
        let card = (image.sectors(), image.digest());
        let folder = folder_of(&self.at);
        // named before it is written: a start's sweep keeps what a folder names
        super::power::name_card(store, folder, Some(card)).await?;
        let shared = super::power::shared_card(folder_of(folder), card);
        if !store.exists(&shared).await {
            store.write(&shared, bytes).await?;
        }
        if let Some(own) = &self.own {
            let note = startdie::card_note_text(self.stamp, card);
            let _ = store
                .write(&format!("{own}{}", startdie::CARD_NOTE), note.as_bytes())
                .await;
        }
        Ok(card)
    }
}

/// The copy of `path`, a file of the board's slot `slot`, kept packed beside its name (`ngfxe_app_model::folder::GZ`),
/// inflated; `None` where there is none.
async fn packed(store: &Store, path: &str, slot: &str) -> Result<Option<Vec<u8>>, String> {
    let at = format!("{path}{}", ngfxe_app_model::folder::GZ);
    let Some(gz) = read_again(store, &at).await? else {
        return Ok(None);
    };
    let most = ngfxe_emu_session::open::media::longest(slot, ngfxe_app_shell::image::STAGE_MAX);
    ngfxe_host::gzip::unpack(&gz, usize::try_from(most).unwrap_or(usize::MAX))
        .map(Some)
        .map_err(|why| format!("{at}: {why}"))
}

/// How often a file that is there and does not read is tried again, 200 ms apart.
const TRIES: u32 = 6;

/// `path` read, tried again for a moment where it is there and does not read; `None` only where the storage says there is
/// no such file.
async fn read_again(store: &Store, path: &str) -> Result<Option<Vec<u8>>, String> {
    let mut tries = 1;
    loop {
        let r = match store.missing(path).await {
            Ok(true) => return Ok(None),
            Ok(false) => store.read(path).await,
            Err(e) => Err(e),
        };
        match r {
            Ok(Some(b)) => return Ok(Some(b)),
            Ok(None) if tries >= TRIES => return Err(format!("{path}: there, and not to be read")),
            Err(e) if tries >= TRIES => return Err(e),
            _ => {}
        }
        tries += 1;
        super::sleep_ms(200).await;
    }
}

/// The file of `own` (the SIM card's contents, the memory card) beside the kept die `die` made sure of before a start, as the
/// desktop's core does: nothing to say, or that it held none and was moved aside.
///
/// # Errors
/// What the start is refused with: it is there and does not read, or does not move.
pub(super) async fn card_ready(store: &Store, die: &str, own: &Own) -> Result<Option<Notice>, String> {
    let at = beside(die, own.slot);
    if let Some((dir, _)) = die
        .rsplit_once(&format!("/{MEDIA_DIR}/"))
        .filter(|_| at.ends_with(CARD_FILE))
    {
        settle_cards(store, &card_places(dir))
            .await
            .map_err(|_| own.unread.to_owned())?;
    }
    let refused = |e: String| {
        web_sys::console::info_1(&format!("the card's file {at} not read: {e}").into());
        own.unread.to_owned()
    };
    match read_again(store, &at).await.map_err(refused)? {
        None => return Ok(None),
        Some(b) if (own.holds)(&b) => return Ok(None),
        Some(_) => {}
    }
    let mut n = 1;
    while !store.missing(&crate::kept::card_aside(&at, n)).await.map_err(refused)? {
        n += 1;
    }
    let free = crate::kept::card_aside(&at, n);
    store.rename(&at, &free).await.map_err(refused)?;
    let name = ngfxe_app_model::store::layout::name_of(&free);
    Ok(Some((own.aside)(name)))
}

/// Forgets what is kept beside a phone's die (`die`, its folder's `upp.nor`: `upp.sim`, the 6230's `upp.nand`, by
/// `ngfxe_app_model::folder::reset_beside`) with the die at its Reset, as the desktop's folder does, so the phone starts
/// again from its image's. Its memory card stays in.
pub(super) async fn forget_beside(store: &Store, die: &str) {
    let Some((dir, _)) = die.rsplit_once('/') else { return };
    for (name, folder) in store.list(dir).await.unwrap_or_default() {
        if !folder && ngfxe_app_model::folder::reset_beside(&name) {
            let _ = store.remove(&format!("{dir}/{name}")).await;
        }
    }
}

/// The places of the memory cards in the phone folder `dir`: in the slot, taken out, and on the way.
fn card_places(dir: &str) -> [String; 3] {
    [CARD_FILE, CARD_OUT_FILE, CARD_MOVING_FILE].map(|n| format!("{dir}/{MEDIA_DIR}/{n}"))
}

/// The storage's refusal in a person's words; its own go to the console.
fn plain(raw: String) -> String {
    web_sys::console::info_1(&format!("the memory card's files: {raw}").into());
    crate::refusals::browser(&raw).to_owned()
}

/// Moves a card's file, tried again for a moment while something reads it (a listing of the phones).
async fn moved_to(store: &Store, from: &str, to: &str) -> Result<(), String> {
    let mut tries = 1;
    loop {
        let Err(e) = store.rename(from, to).await else {
            return Ok(());
        };
        if tries >= TRIES || store.missing(from).await != Ok(false) {
            return Err(plain(e));
        }
        tries += 1;
        super::sleep_ms(200).await;
    }
}

/// The memory card in the slot of the phone in `dir`.
pub(super) fn own_card(dir: &PhoneDir) -> String {
    let [card, ..] = card_places(&dir.path);
    card
}

/// Whether a memory card taken out of the phone in `dir` lies there.
pub(super) async fn card_out(store: &Store, dir: &PhoneDir) -> bool {
    let [_, out, _] = card_places(&dir.path);
    store.missing(&out).await == Ok(false)
}

/// Whether the snapshot `snap` was taken with the memory card beside the die `die`, or with none where there is none.
pub(super) async fn card_fits(store: &Store, snap: &[u8], die: &str) -> bool {
    // a replay's card is kept packed beside its name, as its die is
    let card = super::power::read_kept(store, &beside(die, MMC)).await.ok().flatten();
    ngfxe_emu_session::snapshot::card_fits(snap, card.as_deref())
}

/// What a start from the snapshot in `inputs` does with the memory card in the folder `dir` (`crate::kept::card_at_start`), which
/// is taken out here where the snapshot's takes its place.
///
/// # Errors
/// What the start is refused with.
pub(super) async fn card_at_start(
    store: &Store,
    dir: &PhoneDir,
    inputs: &SessionInputs,
) -> Result<crate::kept::CardAtStart, String> {
    let [card, out, _] = &card_places(&dir.path);
    let said = |e: String| format!("The phone's memory card can't be moved now ({e}): try again in a moment");
    let now = match store.missing(card).await.map_err(said)? {
        true => None,
        false => store.read(card).await.map_err(said)?,
    };
    let is_out = !store.missing(out).await.map_err(said)?;
    let at_start = crate::kept::card_at_start(inputs, now.as_deref(), is_out)?;
    if at_start.take_out {
        moved_to(store, card, out).await.map_err(said)?;
    }
    if let Some(put) = &at_start.put
        && let Err(e) = store.write(card, put).await
    {
        card_back(store, dir, &at_start).await;
        return Err(said(plain(e)));
    }
    Ok(at_start)
}

/// The cards as they were before [`card_at_start`], where the phone did not start.
pub(super) async fn card_back(store: &Store, dir: &PhoneDir, at_start: &crate::kept::CardAtStart) {
    let [card, out, _] = &card_places(&dir.path);
    if at_start.put.is_some() {
        let _ = store.remove(card).await;
    }
    if at_start.take_out {
        let _ = moved_to(store, out, card).await;
    }
}

/// The memory card the phone folder `dir` keeps, where it has one that is read.
pub(in crate::web) async fn kept_card(store: &Store, dir: &PhoneDir) -> Option<Vec<u8>> {
    let [card, ..] = card_places(&dir.path);
    if !store.exists(&card).await {
        return None;
    }
    store.read(&card).await.ok().flatten()
}

/// A memory card that a move left on its way put where it belongs, as the desktop's folder does.
async fn settle_cards(store: &Store, [card, out, moving]: &[String; 3]) -> Result<(), String> {
    if store.missing(moving).await.map_err(plain)? {
        return Ok(());
    }
    let there = [store.missing(card).await, store.missing(out).await];
    let [is_in, is_out] = there.map(|m| m.map(|m| !m).map_err(plain));
    match card_left(is_in?, is_out?) {
        Some(CARD_FILE) => moved_to(store, moving, card).await,
        Some(_) => moved_to(store, moving, out).await,
        None => store.remove(moving).await.map_err(plain),
    }
}

/// The card the page gave for `key` (made by its files worker, or the person's image), as its file, whole at `moving`.
async fn new_card(store: &Store, given: &JsValue, moving: &str) -> Result<(), String> {
    let taken = super::files::copy_file(store, given, moving.to_owned()).await;
    let read = match taken {
        Ok(_) => store.read(moving).await.map_err(plain),
        Err(e) => Err(plain(e)),
    };
    let made = read.and_then(|b| {
        let b = b.ok_or_else(|| String::from("its file is gone"))?;
        ngfxe_card::Image::open(&b)
            .map(|c| c.to_file())
            .map_err(|e| e.to_string())
    });
    let written = match made {
        Ok(f) => store.write(moving, &f).await.map_err(plain),
        Err(e) => Err(e),
    };
    if written.is_err() {
        // never half a card where a later move would take it for one left on its way
        let _ = store.remove(moving).await;
    }
    written
}

/// Puts a card in the slot of the phone `key`, or takes it out (`from`: none), as the desktop's core does, by the rule both have
/// (`ngfxe_app_model::folder::card_steps`). `given`: a new card's file, as the page gave it.
pub(super) async fn move_cards(w: &Shared, key: &str, from: Option<CardFrom>, replace: bool, given: Option<&JsValue>) {
    let done = moved(w, key, from, replace, given).await;
    match done {
        Ok(()) => {
            super::scan::refresh(w).await;
            answer(
                w,
                Event::MemoryCard {
                    key: key.to_owned(),
                    done: true,
                    put: Vec::new(),
                },
            );
        }
        Err(why) => failed(w, format!("Memory card: {}", crate::refusals::after_colon(&why))),
    }
}

/// The folder of the phone `key`, which has a slot and runs in no tab, held for a change ([`owner::claim`]): let go once the
/// card is changed, so no tab starts the phone meanwhile.
///
/// # Errors
/// Why it can't be touched now, in a person's words.
async fn card_dir(w: &Shared, store: &Store, key: &str) -> Result<(PhoneDir, owner::Owned), String> {
    let row = Box::pin(super::scan::row(w, store, key)).await;
    let slot = |(img, _): &(PhoneImage, PhoneDir)| img.machine.as_ref().is_some_and(|m| m.face.card_slot);
    let (_, dir) = row
        .filter(slot)
        .ok_or("that phone is no longer here, or has no slot for one")?;
    if w.borrow().phone.as_ref().is_some_and(|p| p.dir() == dir.path) {
        return Err(String::from("the phone runs: stop it first"));
    }
    // a phone that was just stopped has its last state on the way to its folder
    Box::pin(super::keeper_caught_up(w)).await;
    let own = Box::pin(owner::claim(w, &dir, owner::CLAIM_MS)).await;
    let own = own.ok_or("this phone is open in another tab: close it there first")?;
    Ok((dir, own))
}

async fn moved(
    w: &Shared,
    key: &str,
    from: Option<CardFrom>,
    replace: bool,
    given: Option<&JsValue>,
) -> Result<(), String> {
    let store = super::store_of(w).ok_or(super::NO_STORE)?;
    let (dir, own) = Box::pin(card_dir(w, &store, key)).await?;
    let places = card_places(&dir.path);
    Box::pin(settle_cards(&store, &places)).await?;
    let [card, out, moving] = &places;
    let is_in = !store.missing(card).await.map_err(plain)?;
    let is_out = !store.missing(out).await.map_err(plain)?;
    let steps = card_steps(from, is_in, is_out, replace)?;
    if steps.contains(&CardStep::PutNew) {
        let given = given.ok_or("the page gave no card")?;
        Box::pin(new_card(&store, given, moving)).await?;
    }
    for s in steps {
        Box::pin(step(&store, &places, *s)).await?;
    }
    own.let_go().await;
    Ok(())
}

/// One step of a card's move.
async fn step(store: &Store, [card, out, moving]: &[String; 3], s: CardStep) -> Result<(), String> {
    match s {
        CardStep::DropOut => store.remove(out).await.map_err(plain),
        CardStep::TakeOut => moved_to(store, card, out).await,
        CardStep::PutNew => moved_to(store, moving, card).await,
        CardStep::PutBack => moved_to(store, out, card).await,
        CardStep::Swap => {
            moved_to(store, out, moving).await?;
            moved_to(store, card, out).await?;
            moved_to(store, moving, card).await
        }
    }
}

/// What is said where the card in the slot is no longer the one the page read ([`write_card`]).
const CHANGED_MEANWHILE: &str = "The memory card changed meanwhile. Try again.";

/// The card's digest as the page is told it ([`Event::CardRead`]).
fn digest_of(card: &ngfxe_card::Image) -> String {
    format!("{:016x}", card.digest())
}

/// The memory card of the phone `key`, which runs in no tab, as its file to the page (`Command::ReadCard`), with its
/// digest: the page changes it as a card reader does, in a files worker of its own, and puts it back ([`write_card`]).
/// This module links no reader of a card's files (`cargo xtask web`).
pub(super) async fn read_card(w: &Shared, key: &str) {
    let read = async {
        let store = super::store_of(w).ok_or(super::NO_STORE)?;
        let (dir, own) = Box::pin(card_dir(w, &store, key)).await?;
        let places = card_places(&dir.path);
        Box::pin(settle_cards(&store, &places)).await?;
        let file = store.read(&places[0]).await.map_err(plain)?;
        own.let_go().await;
        let file = file.ok_or(ngfxe_app_model::folder::NO_CARD)?;
        let digest = digest_of(&ngfxe_card::Image::open(&file).map_err(|e| e.to_string())?);
        Ok::<_, String>((file, digest))
    };
    match read.await {
        Ok((file, digest)) => {
            let e = Event::CardRead {
                key: key.to_owned(),
                digest,
            };
            if !crate::web::answer_blob(w, &e, &file, "application/octet-stream") {
                failed(w, "Memory card: the browser would not make a file of the card");
            }
        }
        Err(why) => failed(w, format!("Memory card: {}", crate::refusals::after_colon(&why))),
    }
}

/// The card the page changed ([`read_card`]) put back in the slot of the phone `key`, which runs in no tab
/// (`Command::WriteCard`): the card's file it gave beside the message, written whole where the card there is still the one
/// it read (`digest`), and of the same size.
pub(super) async fn write_card(w: &Shared, key: &str, digest: &str, given: &[JsValue]) {
    let written = async {
        let given = given.first().ok_or("the page gave no card")?;
        let store = super::store_of(w).ok_or(super::NO_STORE)?;
        let (dir, own) = Box::pin(card_dir(w, &store, key)).await?;
        let places = card_places(&dir.path);
        Box::pin(settle_cards(&store, &places)).await?;
        // the card there first, let go once told: a full 128 MB card is held twice at most, never three times
        let sectors = {
            let file = store.read(&places[0]).await.map_err(plain)?;
            let file = file.ok_or(ngfxe_app_model::folder::NO_CARD)?;
            let there = ngfxe_card::Image::open(&file).map_err(|e| e.to_string())?;
            if digest_of(&there) != digest {
                return Err(String::from(CHANGED_MEANWHILE));
            }
            there.sectors()
        };
        let file = ngfxe_app_shell::web::files::read(given).await?;
        let changed = ngfxe_card::Image::open(&file).map_err(|e| e.to_string())?;
        if !file.starts_with(&ngfxe_card::MAGIC) || changed.sectors() != sectors {
            return Err(String::from("the page gave another card"));
        }
        drop(changed);
        store.write(&places[0], &file).await.map_err(plain)?;
        own.let_go().await;
        Ok(())
    };
    let done: Result<(), String> = written.await;
    card_changed(w, key, done).await;
}

/// What a change of a card did: the phones and the phone's files, where they are open, read again, and the page answered.
async fn card_changed(w: &Shared, key: &str, changed: Result<(), String>) {
    match changed {
        Ok(()) => {
            super::scan::refresh(w).await;
            Box::pin(crate::web::phone_files::read(w, key)).await;
            answer(
                w,
                Event::MemoryCard {
                    key: key.to_owned(),
                    done: true,
                    put: Vec::new(),
                },
            );
        }
        Err(why) => failed(w, format!("Memory card: {}", crate::refusals::after_colon(&why))),
    }
}

/// *Save card image…*: the card of the phone `key` (empty: the running phone's, as it is now) as a raw image, downloaded.
pub(super) async fn save_card(w: &Shared, key: &str, name: &str) {
    let saved = async {
        let store = super::store_of(w).ok_or(super::NO_STORE)?;
        let running = w.borrow().phone.as_ref().map(|p| p.dir().to_owned());
        let dir = if key.is_empty() {
            running.clone()
        } else {
            super::scan::row(w, &store, key).await.map(|(_, d)| d.path)
        };
        let dir = dir.ok_or("that phone is no longer here")?;
        let now = if running.as_ref() == Some(&dir) {
            if w.borrow().phone.as_ref().is_some_and(|p| p.card_busy()) {
                return Err(String::from(ngfxe_app_model::folder::CARD_BUSY));
            }
            w.borrow().phone.as_ref().and_then(|p| p.memory_card())
        } else {
            let places = card_places(&dir);
            // a card left on its way by a move cut short; one another tab moves now is that tab's
            if let Some(own) = owner::claim(w, &PhoneDir { path: dir }, 0.0).await {
                settle_cards(&store, &places).await?;
                own.let_go().await;
            }
            let file = store.read(&places[0]).await?;
            let card = file.map(|f| ngfxe_card::Image::open(&f)).transpose();
            card.map_err(|e| e.to_string())?
        };
        let now = now.ok_or(ngfxe_app_model::folder::NO_CARD)?;
        let raw = now.raw();
        if crate::web::try_download(w, name, &raw, "application/octet-stream") {
            Ok(())
        } else {
            Err(format!("the browser would not make a file of {name}"))
        }
    };
    if let Err(why) = saved.await {
        let why: String = why;
        failed(w, format!("Save card image: {why}"));
    }
}
