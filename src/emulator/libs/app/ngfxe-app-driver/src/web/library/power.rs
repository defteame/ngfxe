// SPDX-License-Identifier: MPL-2.0

//! A phone started from its kept state, a snapshot or its image, and released. The plan is both hosts'
//! (`ngfxe_app_shell::launch`: the session's options, the snapshot a restart takes and the die it restores onto, the
//! replay folders kept; `ngfxe_hostlink::frontend::inputs`: what a file's bytes are to the session); here this
//! storage's files are read and written, the links' WebSockets made, and the session opened.

use std::collections::VecDeque;
use std::rc::Rc;

use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::folder::{GZ, REPLAY_LOG, START_DIE, START_HASH, snapshot_name_file};
use ngfxe_app_model::options::{KEEP_SOUNDS_WEB, PhoneOptions, SimChoice, computer_time};
use ngfxe_app_proto::library::{PhoneLeft, RestartFrom};
use ngfxe_app_proto::protocol::{DspMode, Event};
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::ImageSource;
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::inputs::InputError;
use ngfxe_emu_session::snapshot;
use ngfxe_hostlink::frontend::inputs as host_inputs;

use super::config::{save_recent, use_keymap};
use super::from_memory;
use super::media::own_card;
use super::scan::{dir_of, lost_medium, nand_of, put_with, refresh, rel_to, row, settle};
use super::starts::{self, Copies};
use super::{keeper_caught_up, now_unix, sleep_ms, store_of, zone};
use crate::driver::{KeptSuite, Launch, Live, Phone};
use crate::dsp;
use crate::kept::DieFrom;
use crate::web::host::{Kept, plain};
use crate::web::owner;
use crate::web::{Shared, answer, display_blank, failed, kick_keeper, notice, opens_as, schedule, serve_requests};
use ngfxe_app_model::store::layout::{PHONES, PhoneDir};
use ngfxe_app_shell::cards::{RowKey, phone_key};
use ngfxe_app_shell::journal::{Added, Commit, Journal, Media, Recovered, State, With};
use ngfxe_app_shell::kept;
use ngfxe_app_shell::launch as plan;
use ngfxe_app_shell::library;
use ngfxe_app_shell::startdie;
use ngfxe_app_shell::web::library::{KeptDie, kept_die, phone_options};
use ngfxe_app_shell::web::phones::{record_of, write_record};
use ngfxe_app_shell::web::store::{Store, SyncFile};
use ngfxe_card::disk::{Disk, End, Written};

/// The replay folders' numbers in a phone folder's `replays` (its folders whose names are numbers:
/// `ngfxe_app_shell::launch::replay_numbers`).
pub(super) async fn replay_numbers(store: &Store, replays: &str) -> Vec<u64> {
    let listed = store.list(replays).await.unwrap_or_default();
    plan::replay_numbers(listed.into_iter().filter_map(|(n, d)| d.then_some(n)))
}

/// The die a snapshot restores onto (`ngfxe_app_shell::startdie`): among the folder's replays' start dies, newest
/// first, then the image kept for the folder's snapshots, then the library's, the one whose hash the snapshot names,
/// with its path and its bytes as laid; `None` when none matches (or the snapshot does not read). Of two that are the
/// same die, the one with the snapshot's memory card beside it, or with none. A replay's copy is read only where the
/// hash kept beside it is the snapshot's.
pub(super) async fn snapshot_start(
    store: &Store,
    dir: &PhoneDir,
    snap: &str,
    image: &str,
) -> Option<(String, Vec<u8>)> {
    let head = store.head(snap, snapshot::HEAD).await.ok().flatten()?;
    let die = snapshot::die_of(head.get(..snapshot::HEAD)?)?;
    let replays = dir.replays();
    let ns = replay_numbers(store, &replays).await;
    let kept = format!("{replays}/{}/{}", startdie::KEPT_IMAGES, startdie::kept_image_name(die));
    let start = |n: u64| format!("{replays}/{n}/{START_DIE}");
    let candidates = startdie::candidates(ns, start, kept.clone(), image.to_owned());
    // only a phone of several media may have a memory card in: its snapshot read whole for the card it was taken with
    let several = snapshot::d4sn::version_of(&head) == Some(snapshot::d4sn::VERSION_4);
    let file = if several {
        store.read(snap).await.ok().flatten()
    } else {
        None
    };
    let mut first = None;
    for c in candidates {
        let read = if c == image {
            // a firmware file as a session lays it
            let b = store.read(&c).await.ok().flatten();
            b.map(|b| startdie::image_as(&c, b, die))
        } else if c == kept {
            read_kept(store, &c).await.ok().flatten()
        } else {
            let folder = c.rsplit_once('/').map_or("", |(f, _)| f);
            if start_hash(store, folder).await != Some(die) {
                continue;
            }
            read_kept(store, &c).await.ok().flatten()
        };
        if let Some(b) = read
            && startdie::die_hash(&b) == die
        {
            let fits = match &file {
                Some(f) => super::media::card_fits(store, f, &c).await,
                None => !several,
            };
            if fits {
                return Some((c, b));
            }
            first = first.or(Some((c, b)));
        }
    }
    first
}

/// A file a session starts from as this storage keeps it (an image, a kept die, a replay's copy of its start media):
/// the file itself, else its copy kept packed beside its name ([`GZ`]), inflated (at most a stage's worth). `None`:
/// neither is there.
///
/// # Errors
/// The storage's, or why the packed copy does not inflate.
pub(super) async fn read_kept(store: &Store, path: &str) -> Result<Option<Vec<u8>>, String> {
    read_upto(store, path, ngfxe_app_shell::image::STAGE_MAX).await
}

/// [`read_kept`], a packed copy inflated to at most `most` bytes: a DiskOnChip's is longer than an image.
///
/// # Errors
/// As [`read_kept`]'s.
pub(super) async fn read_upto(store: &Store, path: &str, most: u64) -> Result<Option<Vec<u8>>, String> {
    if let Some(b) = store.read(path).await? {
        return Ok(Some(b));
    }
    let packed = format!("{path}{GZ}");
    let Some(gz) = store.read(&packed).await? else {
        // a replay's card, kept once for every start that had it
        return read_shared_card(store, path).await;
    };
    ngfxe_host::gzip::unpack(&gz, usize::try_from(most).unwrap_or(usize::MAX))
        .map(Some)
        .map_err(|why| format!("{packed}: {why}"))
}

/// The file of the card `card` among a phone's replays' shared cards (`startdie::SHARED_CARDS`), `replays` their folder.
pub(super) fn shared_card(replays: &str, card: (u32, u64)) -> String {
    format!(
        "{replays}/{}/{}",
        startdie::SHARED_CARDS,
        startdie::shared_card_name(card)
    )
}

/// The card a replay folder's start had, as its `start.hash` names it; `None` where it names none, or nothing yet.
pub(super) async fn card_named(store: &Store, folder: &str) -> Option<(u32, u64)> {
    let text = store.read(&format!("{folder}/{START_HASH}")).await.ok().flatten()?;
    startdie::card_of_text(&text).flatten()
}

/// Sets the card line of a replay folder's `start.hash`, its die's line kept.
///
/// # Errors
/// The storage's, or that it holds no die's hash.
pub(super) async fn name_card(store: &Store, folder: &str, card: Option<(u32, u64)>) -> Result<(), String> {
    let at = format!("{folder}/{START_HASH}");
    let text = store.read(&at).await?.ok_or_else(|| format!("{at} is gone"))?;
    let t = startdie::with_card_line(&text, card).ok_or_else(|| format!("{at}: no die's hash on it"))?;
    store.write(&at, t.as_bytes()).await
}

/// Names a card kept already on a replay folder's `start.hash` (a start that has it writes nothing more); whether it is
/// kept.
pub(super) async fn name_shared_card(store: &Store, folder: &str, card: (u32, u64)) -> bool {
    let replays = folder.rsplit_once('/').map_or("", |(f, _)| f);
    store.exists(&shared_card(replays, card)).await && name_card(store, folder, Some(card)).await.is_ok()
}

/// A replay folder's card (`path`, its `start.mmc`) read from the shared cards, as its `start.hash` names it; `None`
/// where the path is no replay's card, or it names none.
///
/// # Errors
/// The storage's.
pub(super) async fn read_shared_card(store: &Store, path: &str) -> Result<Option<Vec<u8>>, String> {
    let copy = format!(
        "{}.{}",
        START_DIE.trim_end_matches(".nor"),
        ngfxe_emu_session::open::media::MMC
    );
    let Some((folder, name)) = path.rsplit_once('/') else {
        return Ok(None);
    };
    if name != copy {
        return Ok(None);
    }
    let Some(card) = card_named(store, folder).await else {
        return Ok(None);
    };
    let replays = folder.rsplit_once('/').map_or("", |(f, _)| f);
    store.read(&shared_card(replays, card)).await
}

/// Removes the phone's shared cards no replay folder names any more (`startdie::SHARED_CARDS`): a start's last step,
/// once its own folder names its card.
async fn sweep_cards(store: &Store, dir: &PhoneDir) {
    let root = dir.replays();
    let mut named = Vec::new();
    for n in replay_numbers(store, &root).await {
        if let Some(card) = card_named(store, &format!("{root}/{n}")).await {
            named.push(startdie::shared_card_name(card));
        }
    }
    let cards = format!("{root}/{}", startdie::SHARED_CARDS);
    for (name, is_dir) in store.list(&cards).await.unwrap_or_default() {
        if !is_dir && !named.contains(&name) {
            let _ = store.remove(&format!("{cards}/{name}")).await;
        }
    }
}

/// Keeps `die`, the die a session starts from, as its replay folder's copy ([`Copies::keep`]: `replay`'s `start.nor`)
/// with its hash beside it ([`START_HASH`]), and gives the copy's name.
///
/// # Errors
/// The copy's write (the hash's is no matter: it is written again at its first need).
async fn keep_start(store: &Store, copies: &mut Copies, replay: &str, die: &[u8]) -> Result<String, String> {
    let copy = format!("{replay}/{START_DIE}");
    copies.keep(store, &copy, die).await?;
    let hash = startdie::hash_text(startdie::die_hash(die));
    let _ = store.write(&format!("{replay}/{START_HASH}"), hash.as_bytes()).await;
    Ok(copy)
}

/// A replay folder's start die's hash: the one kept beside its copy, else, in a folder an earlier version wrote, its
/// copy read and hashed, and the hash written beside it; `None` where it keeps no copy.
async fn start_hash(store: &Store, folder: &str) -> Option<u64> {
    let at = format!("{folder}/{START_HASH}");
    if let Ok(Some(b)) = store.read(&at).await
        && let Some(h) = startdie::hash_of_text(&b)
    {
        return Some(h);
    }
    let die = read_kept(store, &format!("{folder}/{START_DIE}"))
        .await
        .ok()
        .flatten()?;
    let h = startdie::die_hash(&die);
    let _ = store.write(&at, startdie::hash_text(h).as_bytes()).await;
    Some(h)
}

/// The starts a phone folder's snapshots were taken on (`startdie::Start`): each die from its head
/// (`snapshot::die_of`), and for a phone of several media the memory card it was laid with (`snapshot::card_of`: the
/// snapshot read whole); and whether every one of them read now: where one did not, what they need is not known.
pub(super) async fn snapshot_starts(store: &Store, dir: &PhoneDir) -> (Vec<startdie::Start>, bool) {
    let folder = dir.snapshots();
    let mut starts = Vec::new();
    let listed = store.list(&folder).await;
    let mut all = listed.is_ok();
    for (name, is_dir) in listed.unwrap_or_default() {
        if is_dir || !name.ends_with(".snap") {
            continue;
        }
        let path = format!("{folder}/{name}");
        let Ok(Some(head)) = store.head(&path, snapshot::HEAD).await else {
            all = false;
            continue;
        };
        let Some(die) = head.get(..snapshot::HEAD).and_then(snapshot::die_of) else {
            continue;
        };
        let card = if snapshot::d4sn::version_of(&head) == Some(snapshot::d4sn::VERSION_4) {
            let Ok(Some(file)) = store.read(&path).await else {
                all = false;
                continue;
            };
            snapshot::card_of(&file)
        } else {
            None
        };
        starts.push(startdie::Start { die, card });
    }
    (starts, all)
}

/// Whether the snapshot at `snap` names the die it was taken on: it reads, and is one.
async fn names_a_die(store: &Store, snap: &str) -> bool {
    die_named(store, snap).await.is_some()
}

/// The die the snapshot at `snap` names by its hash, if it reads.
async fn die_named(store: &Store, snap: &str) -> Option<u64> {
    let head = store.head(snap, snapshot::HEAD).await.ok().flatten()?;
    snapshot::die_of(head.get(..snapshot::HEAD)?)
}

/// Whether a run of the phone in `dir` started on the die whose hash is `die`: a replay folder names it, or the image is
/// kept for the phone's snapshots. The snapshots themselves say nothing here: a picked one of another phone may lie
/// among them.
async fn started_on(store: &Store, dir: &PhoneDir, die: u64) -> bool {
    let root = dir.replays();
    for n in replay_numbers(store, &root).await {
        if start_hash(store, &format!("{root}/{n}")).await == Some(die) {
            return true;
        }
    }
    let kept = store.list(&format!("{root}/{}", startdie::KEPT_IMAGES)).await;
    let image = startdie::kept_file(die, "nor");
    kept.unwrap_or_default().iter().any(|(name, _)| *name == image)
}

/// Whose the snapshot `snap` is, which the running phone in `dir` did not take: this phone's from an earlier run, or
/// another's of the phones here, by the start dies each folder keeps. A file picked is among the phone's own snapshots
/// by now, so an earlier run's starts from there.
async fn whose(w: &Shared, store: &Store, dir: &PhoneDir, snap: &str) -> crate::snapshot_memory::Whose {
    use crate::snapshot_memory::{Owner, Whose};
    let image = Box::pin(row(w, store, &phone_key(dir.slug()))).await;
    let image = image.map_or_else(|| dir.die(), |(img, _)| img.path.display().to_string());
    let this = record_of(store, dir).await.map(|r| r.name).unwrap_or_default();
    let (mut owner, mut card) = (Owner::Unknown, None);
    if let Some((die, _)) = Box::pin(snapshot_start(store, dir, snap, &image)).await {
        card = Box::pin(card_in_the_way(w, store, dir, snap, &die)).await;
        let given = store.read(&snapshot_name_file(snap)).await.ok().flatten();
        let given = given.map(|b| String::from_utf8_lossy(&b).into_owned());
        let run = crate::snapshot_memory::earlier_run(&phone_key(dir.slug()), snap, given.as_deref());
        owner = Owner::This { listed: Some(run) };
    } else if let Some(die) = die_named(store, snap).await {
        for (slug, is_dir) in store.list(PHONES).await.unwrap_or_default() {
            let other = PhoneDir::of(&slug);
            if !is_dir || slug == dir.slug() || !started_on(store, &other, die).await {
                continue;
            }
            if let Some(r) = record_of(store, &other).await {
                owner = Owner::Other(r.name);
                break;
            }
        }
    }
    Whose { this, owner, card }
}

/// What the running phone in `dir`, started again from its snapshot `snap`, taken on the start die `die`, would be refused
/// with for its memory card (`crate::kept::card_in_the_way`).
async fn card_in_the_way(w: &Shared, store: &Store, dir: &PhoneDir, snap: &str, die: &str) -> Option<&'static str> {
    use ngfxe_emu_session::open::media::{MMC, beside};
    let base = w.borrow().recent.defaults.clone();
    if !super::media::card_out(store, dir).await || !phone_options(store, dir, &base).await.keep_state {
        return None;
    }
    let now = crate::web::with_phone(w, |p, _| p.memory_card()).flatten()?;
    let laid = read_kept(store, &beside(die, MMC)).await.ok().flatten();
    let file = store.read(snap).await.ok().flatten()?;
    crate::kept::card_in_the_way(&file, laid.as_deref(), &now)
}

/// A replay folder's start as a snapshot restores onto it (`startdie::Start`): its die's hash ([`start_hash`]) and the
/// memory card copied beside its die, as `start.hash` says it on its second line, else read from the copy (packed or
/// not) and written there; no card where it keeps none.
pub(super) async fn start_key(store: &Store, folder: &str) -> Option<startdie::Start> {
    let die = start_hash(store, folder).await?;
    let at = format!("{folder}/{START_HASH}");
    if let Ok(Some(text)) = store.read(&at).await
        && let Some(card) = startdie::card_of_text(&text)
    {
        return Some(startdie::Start { die, card });
    }
    let copy =
        ngfxe_emu_session::open::media::beside(&format!("{folder}/{START_DIE}"), ngfxe_emu_session::open::media::MMC);
    let card = read_kept(store, &copy)
        .await
        .ok()
        .flatten()
        .and_then(|b| ngfxe_card::Image::open(&b).ok())
        .map(|c| (c.sectors(), c.digest()));
    let start = startdie::Start { die, card };
    let _ = store.write(&at, startdie::start_text(&start).as_bytes()).await;
    Some(start)
}

/// The files among `files` (the phone folder's) a duplicate of the phone in `dir` takes of its replays
/// ([`startdie::starts_duplicated`]): its replays looked at only where it has snapshots.
pub(in crate::web) async fn starts_duplicated<'a>(store: &Store, dir: &PhoneDir, files: &[&'a str]) -> Vec<&'a str> {
    let (wanted, _) = snapshot_starts(store, dir).await;
    let mut keys = Vec::new();
    if !wanted.is_empty() {
        let root = dir.replays();
        for n in replay_numbers(store, &root).await {
            keys.extend(start_key(store, &format!("{root}/{n}")).await.map(|s| (n, s)));
        }
    }
    startdie::starts_duplicated(files, &keys, &wanted)
}

/// The next replay folder's path in a phone folder (the oldest beyond [`ngfxe_app_model::folder::REPLAYS_KEPT`]
/// pruned, but for those whose start die a kept snapshot was taken on), and the last one's `start.nor` if it keeps
/// one (packed beside that name, or as it is: [`read_kept`]).
async fn next_replay(store: &Store, dir: &PhoneDir) -> (String, Option<String>) {
    let root = dir.replays();
    let ns = replay_numbers(store, &root).await;
    // which is next and which go is both hosts' rule; a folder's hash looked at only where a snapshot may need it
    let wanted = if plan::prunable(&ns).is_empty() {
        Vec::new()
    } else {
        snapshot_starts(store, dir).await.0
    };
    let mut keys = Vec::new();
    if !wanted.is_empty() {
        for &n in &ns {
            if let Some(k) = start_key(store, &format!("{root}/{n}")).await {
                keys.push((n, k));
            }
        }
    }
    let r = plan::replays(ns.clone(), &plan::needed(&ns, &keys, &wanted));
    let last_start = match r.last {
        Some(n) => {
            let p = format!("{root}/{n}/{START_DIE}");
            (store.exists(&p).await || store.exists(&format!("{p}{GZ}")).await).then_some(p)
        }
        None => None,
    };
    for old in r.pruned {
        let _ = store.remove(&format!("{root}/{old}")).await;
    }
    (format!("{root}/{}", r.next), last_start)
}

/// Deletes the oldest of a phone folder's whole sounds, leaving the newest `kept` (both hosts' rule:
/// [`crate::driver::takes::let_go`]); returns the paths left, oldest first.
async fn prune_takes(store: &Store, dir: &PhoneDir, kept: usize) -> Vec<String> {
    let folder = format!("{}/{}", dir.path, crate::driver::takes::DIR);
    let files: Vec<String> = store
        .list(&folder)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, d)| !d)
        .map(|(n, _)| n)
        .collect();
    let mut takes = crate::driver::takes::takes_of(files);
    for n in crate::driver::takes::let_go(&mut takes, kept) {
        let _ = store.remove(&format!("{folder}/{n}")).await;
    }
    takes.iter().map(|n| format!("{folder}/{n}")).collect()
}

/// The translators' store of the phone folder `dir` (`ngfxe_app_shell::xlat_store`) for a session: records kept from
/// the start (`inputs.xlat_record`), and where stores are taken (`xlat_store::TAKEN`) the newest of this version for it
/// taken (`inputs.xlat_store`; another module's of the version is refused by its key); the stores beyond the cap
/// removed first (another version's, then the oldest; this phone's stay). Where the session keeps the store; `None`
/// while stores are not written (`xlat_store::WRITTEN`: no records kept, none taken, none removed) or before the worker
/// script handed over the build's identity (`crate::web::exports::set_build`).
async fn xlat_store(
    store: &Store,
    dir: &PhoneDir,
    inputs: &mut SessionInputs,
) -> Option<Box<crate::driver::StorePlace>> {
    use ngfxe_app_shell::xlat_store::{self as xs, CAP, DIR};
    if !xs::WRITTEN {
        return None;
    }
    let build = crate::web::exports::build_identity()?;
    let phone = dir.slug().to_owned();
    let mut l = ngfxe_app_shell::storage_use::Listing::default();
    for (name, folder) in store.list(DIR).await.unwrap_or_default() {
        if !folder {
            let p = format!("{DIR}/{name}");
            let n = store.size(&p).await.ok().flatten();
            l.files.push((p, n));
        }
    }
    let stores = xs::stores(&l);
    for p in xs::over_cap(&stores, &build, CAP, &phone) {
        let _ = store.remove(&p).await;
    }
    if xs::TAKEN
        && let Some(k) = xs::newest(&stores, &phone, &build)
        && let Ok(Some(b)) = store.read(&k.path).await
    {
        inputs.xlat_store = ngfxe_emu_session::XlatStore::of(b, &build);
    }
    inputs.xlat_record = true;
    Some(Box::new(crate::driver::StorePlace {
        dir: DIR.to_owned(),
        old: xs::own(&stores, &phone, &build),
        phone,
        build,
    }))
}

/// The Java apps offered over the air the phone's folder keeps (`folder::OTA_DIR`), in name order: each descriptor
/// beside its archive, within the operator's server's bounds.
async fn kept_suites(store: &Store, dir: &PhoneDir) -> Vec<KeptSuite> {
    let folder = format!("{}/{}", dir.path, ngfxe_app_model::folder::OTA_DIR);
    let names: Vec<String> = store
        .list(&folder)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, d)| !d)
        .map(|(n, _)| n)
        .collect();
    let mut kept = Vec::new();
    for name in ngfxe_app_model::folder::ota_suites(names.iter().map(String::as_str)) {
        let jad = store.read(&format!("{folder}/{name}.jad")).await.ok().flatten();
        let jar = store.read(&format!("{folder}/{name}.jar")).await.ok().flatten();
        kept.extend(KeptSuite::read(&name, jad, jar));
    }
    kept
}

/// The phone's mailbox its folder keeps (`folder::MAILBOX_DIR`).
async fn kept_mailbox(store: &Store, dir: &PhoneDir) -> Option<ngfxe_emu_proto::payload::Mailbox> {
    use ngfxe_app_model::mailbox;
    let folder = format!("{}/{}", dir.path, ngfxe_app_model::folder::MAILBOX_DIR);
    let list = store
        .read(&format!("{folder}/{}", mailbox::LIST))
        .await
        .ok()
        .flatten()?;
    let mut octets = Vec::new();
    for name in mailbox::files(&list) {
        octets.push(store.read(&format!("{folder}/{name}")).await.ok().flatten());
    }
    mailbox::kept(&list, octets)
}

/// What a power-on says of a phone another tab of this browser runs ([`owner::acquire`]).
const HELD: &str = "This phone is open in another tab: take it over in All phones, or close it there.";

/// What a power-on says of a phone whose files another tab was still writing at the end of its wait.
const WRITING: &str = "Another tab is still writing this phone's files: try again in a moment, or close that tab.";

/// What a power-on says of a phone another tab took over while it was opening.
const TAKEN: &str = "This phone was taken over in another tab.";

/// What a phone whose state cannot be kept reports, once, as it runs (`why`: in a person's words). The bar's mark shows
/// it meanwhile (`CoreStats::not_kept`).
fn not_kept(why: &str) -> String {
    let why = if why.trim().is_empty() {
        "the storage refused it"
    } else {
        why
    };
    format!(
        "This phone's state can't be kept here ({why}): it runs, but nothing it does will be kept. Save a snapshot to \
         keep a moment: it comes as a download."
    )
}

/// What a power-on says of a row that is gone (deleted since the page listed it, in another tab too).
const GONE: &str = "That flash image is no longer in this browser's storage";

/// The page is told the phone did not open (its lock let go, where no phone holds it).
fn refuse(w: &Shared, lines: Vec<String>) {
    not_opened(w, PhoneState::Refused(lines));
}

/// [`refuse`] with the state that says why. The copies the start had made by then are packed as after a stop.
fn not_opened(w: &Shared, state: PhoneState) {
    {
        let mut wb = w.borrow_mut();
        if wb.phone.is_none()
            && let Some(o) = wb.owned.take()
        {
            o.release();
        }
    }
    answer(w, Event::State { state });
    starts::pack_soon(w, starts::STOPPED_MS);
}

/// Starts a row's phone: the plan both hosts make (`ngfxe_app_shell::launch`: the session's options, the snapshot a
/// restart takes and the die it restores onto, the replay folders kept), over what this browser's storage holds.
#[allow(
    clippy::large_stack_frames,
    reason = "the poll frame as an unoptimised build lays it out (the options and inputs are boxed); a worker's \
              stack is 1 MiB"
)]
pub(in crate::web) async fn power_on(
    w: &Shared,
    key: &str,
    options: PhoneOptions,
    from: RestartFrom,
    web_dsp: DspMode,
    (fast, left): (Option<bool>, Option<PhoneLeft>),
) {
    let Some(store) = store_of(w) else { return };
    if w.borrow().phone.is_some() {
        failed(w, "A phone runs already: stop it first");
        return;
    }
    // the page's DSP: the phone's own DSP code is the LLE module's alone
    let dsp_choice = match dsp::choice(web_dsp) {
        Ok(d) => d,
        Err(why) => {
            refuse(w, vec![why.to_owned()]);
            return;
        }
    };
    let Some(dir) = dir_of(w, &store, key).await else {
        refuse(w, vec![GONE.to_owned()]);
        return;
    };
    // one owner per phone across the origin's tabs (`crate::web::owner`): its lock before any of its files, so before the
    // look for its image too (`row`), which would wait, unsaid, for a file another tab still holds open; another tab
    // running it, or one ending, is waited for a moment, then reported. Its folder is held until the phone runs or this
    // gives up: what another tab had begun to write there is written, and a tab that takes the phone over meanwhile looks
    // at it after the last of what is written here
    let _files = match owner::acquire(w, &dir).await {
        Ok(owner::Start::Ours(own, files)) => {
            w.borrow_mut().owned = Some(own);
            Some(files)
        }
        Ok(owner::Start::Runs) => {
            refuse(w, vec![HELD.to_owned()]);
            return;
        }
        Ok(owner::Start::Writes) => {
            refuse(w, vec![WRITING.to_owned()]);
            return;
        }
        // the engine's own failure: the phone runs unowned, as where the engine has no Web Locks
        Err(_) => None,
    };
    // the folder's kept state as last committed: a journal's newest record written into its die (a write cut short by a
    // closed page or browser) before anything reads the die, so no die is started from part-way
    let journal = match settle(&store, &dir, owner::WAIT_MS).await {
        Ok(j) => j,
        Err(e) => {
            let why = plain("the journal", &e);
            refuse(
                w,
                vec![format!(
                    "This phone's kept state cannot be read now ({why}): try again in a moment"
                )],
            );
            return;
        }
    };
    let Some((img, _)) = row(w, &store, key).await else {
        refuse(w, vec![GONE.to_owned()]);
        return;
    };
    // the card, the clock and the state's record a full storage left in the journal: newer than the folder's
    let newer: Vec<(String, Vec<u8>)> = journal
        .iter()
        .flat_map(|j| &j.with)
        .map(|(rel, b)| (format!("{}/{rel}", dir.path), b.clone()))
        .collect();
    let is_phone = RowKey::parse(key).is_phone();
    let mut o = options.clone();
    // a phone whose die is the only copy of its firmware keeps it (a phone made from an image keeps its memory as its
    // options say)
    if is_phone && img.path.display().to_string() == dir.die() {
        o.keep_state = true;
    }
    // the card's file is written as the phone closes: one that holds no card is moved aside first, and one that is there
    // and does not read is no new card (a phone with no card in it never writes the file)
    let newer_card = journal
        .as_ref()
        .is_some_and(|j| j.with.iter().any(|(rel, _)| rel.starts_with("media/")));
    let sim = (o.sim != SimChoice::None && !newer_card).then_some(&crate::kept::SIM_CARD);
    for own in sim
        .into_iter()
        .chain([&crate::kept::MEMORY_CARD])
        .filter(|_| o.keep_state)
    {
        match super::media::card_ready(&store, &dir.die(), own).await {
            Ok(None) => {}
            Ok(Some(n)) => notice(w, n),
            Err(why) => {
                refuse(w, vec![why]);
                return;
            }
        }
    }
    // the plan (the options' check, then the image's; the session's options as the image's board can honour them,
    // anything it cannot left out and reported, never refused, the phone's kept options `o` untouched), over what this
    // storage holds: the files the options name, the folder's die
    let camera_ok = o.camera_file.is_empty() || store.exists(&o.camera_file).await;
    let mic_ok = !o.mic_wav() || store.exists(o.mic_file.as_str()).await;
    let img_path = img.path.display().to_string();
    let (die, rtc) = (dir.die(), dir.rtc());
    let kept = kept_die(&store, &die).await;
    // no memory of its own only by the storage's word: else the phone would start from its image, over it
    if o.keep_state && kept == KeptDie::None && !store.missing(&die).await.is_ok_and(|m| m) {
        refuse(w, vec![crate::kept::MEMORY_UNREAD.to_owned()]);
        return;
    }
    // a part of its memory lost: said before a file of this start is made, and what is left stays
    if o.keep_state
        && matches!(kept, KeptDie::Die(_))
        && matches!(from, RestartFrom::Kept)
        && let Some(slot) = Box::pin(lost_medium(&store, &dir)).await
    {
        let image = img_path != die;
        refuse(w, vec![crate::kept::lost(slot, DieFrom::Kept { image })]);
        return;
    }
    let record = format!("{}/{}", dir.path, kept::FILE);
    let record = match newer.iter().find(|(p, _)| *p == record) {
        Some((_, b)) => Some(b.clone()),
        None => store.read(&record).await.ok().flatten(),
    };
    let place = plan::Place {
        image: &img_path,
        slug: dir.slug(),
        die: &die,
        rtc: &rtc,
        has_die: matches!(kept, KeptDie::Die(_)),
        empty_die: kept == KeptDie::Empty,
        settings_due: kept::settings_due(record.and_then(|b| String::from_utf8(b).ok()).as_deref()),
    };
    let planned = plan::plan(&img, &o, &place, |p| {
        (p == o.camera_file && camera_ok) || (p == o.mic_file.as_str() && mic_ok)
    });
    let mut l = match planned {
        Ok(l) => l,
        Err(why) => {
            refuse(w, vec![why]);
            return;
        }
    };
    // the network's time: the computer's clock and zone as the phone starts, in the session's options (so its replay
    // log holds them)
    let (offset, dst) = zone();
    l.options.net.cell.time = computer_time(now_unix(), offset, dst);
    let face = {
        let installed = Rc::clone(&w.borrow().skins);
        library::face_with_installed(&img, &installed.packages)
    };
    opens_as(w, face.clone());
    // its board: its skins fitted again when the library changes while it runs
    w.borrow_mut().running_board = img.machine.as_ref().map(|m| m.board_id.clone());
    let from_kept_die = l.from_kept_die;
    let snap = match from {
        RestartFrom::Snapshot(s) => Some(s),
        RestartFrom::NewestSnapshot => {
            let names: Vec<String> = store
                .list(&dir.snapshots())
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|(n, d)| !d && n.ends_with(".snap"))
                .map(|(n, _)| n)
                .collect();
            // the newest of the phone's own mode where there is one (an LLE phone's `snap-lle-…`)
            match plan::newest_snapshot(names, |n| dsp::snapshot_of(&dsp_choice, n)) {
                Some(n) => Some(format!("{}/{n}", dir.snapshots())),
                None => {
                    w.borrow_mut().opening = None;
                    refuse(w, vec![String::from("No snapshot yet")]);
                    return;
                }
            }
        }
        // this core keeps no moment to go on from
        RestartFrom::Kept | RestartFrom::Resume => None,
    };
    // a snapshot restores only onto the die its session started from: the start die whose hash it names (any of the
    // phone's snapshots, `ngfxe_app_shell::startdie`), found before the oldest replays are pruned
    let snap_start = match &snap {
        Some(sp) => Box::pin(snapshot_start(&store, &dir, sp, &img_path)).await,
        None => None,
    };
    // none here is that die: said now, before anything of the phone changes
    if let Some(sp) = &snap
        && snap_start.is_none()
        && img.whole_die
        && names_a_die(&store, sp).await
    {
        w.borrow_mut().opening = None;
        refuse(w, vec![startdie::SNAPSHOT_WITHOUT_IMAGE.to_owned()]);
        return;
    }
    let (replay, last_start) = next_replay(&store, &dir).await;
    // the images kept for snapshots deleted since
    super::kept_images::sweep(&store, &dir).await;
    // LLE mode's whole sounds (from any earlier run): the folder keeps the newest the phone keeps, as the desktop does
    // a browser keeps captured sounds unless the phone says not: off, the folder's are let go
    let takes = prune_takes(&store, &dir, o.sounds_kept_at(KEEP_SOUNDS_WEB)).await;
    let mut so = Box::new(l.options);
    let (mut start_from, mut whole) = (l.from, l.whole);
    let mut restore = None;
    let mut held = None;
    if let Some(s) = &snap {
        // the start die the snapshot names; else the last session's copy of its kept die, else the image itself (the
        // session then says why it refuses)
        let named = snap_start.as_ref().map(|(p, _)| p.as_str());
        (start_from, whole) = plan::snapshot_from(named, last_start.as_deref(), &img_path, img.whole_die);
        // a firmware file is opened as the file it is, and the session lays it
        held = snap_start.map(|(_, bytes)| bytes).filter(|_| whole);
        so.media.image = Some(plan::source(&start_from, whole));
        restore = Some(s.clone());
    }
    for note in l.notes {
        notice(w, Notice::info(note));
    }
    // what the phone was made as, where today's defaults differ, and what its image came without
    let mut without = None;
    if is_phone && let Some(r) = record_of(&store, &dir).await {
        let resolved = img.machine.as_ref().map_or("", |m| m.board_id.as_str());
        ngfxe_app_shell::pins::apply(&r, &mut so, resolved);
        without = Some(r.without);
    }
    // the page's DSP is the session's machine option, never the phone's `options.toml`; in LLE mode the cell and the
    // microphone follow the options as for the stand-in
    so.machine.dsp = dsp_choice.clone();
    let read = match held {
        Some(b) => Ok(Some(b)),
        None => read_kept(&store, &start_from).await,
    };
    let Ok(Some(mut bytes)) = read else {
        w.borrow_mut().opening = None;
        refuse(w, vec![format!("cannot read {start_from}")]);
        return;
    };
    // a session from the kept die opens from the replay's copy of it, so its log names a file that stays; so does one
    // from a snapshot, so the snapshots taken in it find their die (`ngfxe_app_shell::startdie`). The copy is kept
    // by the name the log gives, or packed beside it (`starts`), with its hash
    let mut copies = Copies::new(&store).await;
    let own_card = own_card(&dir);
    let card = whole && store.exists(&own_card).await;
    if plan::copies_start(from_kept_die, snap.is_some(), whole, card)
        && let Ok(copy) = keep_start(&store, &mut copies, &replay, &bytes).await
    {
        so.media.image = Some(ImageSource::Flash(HostPath(copy)));
    }
    // a session that opens from the library's image itself: an image that goes while it runs is kept for its snapshots
    let from_library =
        matches!(&so.media.image, Some(ImageSource::Flash(p) | ImageSource::Firmware(p)) if p.as_str() == img_path)
            .then(|| super::kept_images::FromImage {
                dir: dir.path.clone(),
                image: img_path.clone(),
                gone: false,
            });
    let mut inputs = Box::new(SessionInputs {
        image: Some(Ok(core::mem::take(&mut bytes))),
        builtin_signatures: true,
        // where the page has a second worker, the phone may run a part of itself there
        line: crate::web::lines(),
        ..SessionInputs::default()
    });
    if let Some(s) = &restore {
        so.snapshots.restore = Some(HostPath(s.clone()));
        inputs.restore = Some(match store.read(s).await {
            Ok(Some(b)) => Ok(b),
            _ => Err(InputError::cannot_open(BlobKind::Restore, s)),
        });
    }
    let own = snap.is_none().then_some(own_card.as_str());
    let mut card_job = super::media::read_beside(&store, &so, &start_from, own, &newer, &mut inputs, &mut copies).await;
    // a phone that goes on from nothing its folder keeps has its files written whole as it opens, its card's too: the
    // card as the start lays it is kept before that
    let mut card_lost = false;
    if !from_kept_die && let Some(job) = card_job.take() {
        card_lost = !job.run(&store).await;
    }
    // a medium that is not there is laid erased where the phone never had it; lost, the start is refused in plain words,
    // since the session would name files
    let from = match (&snap, from_kept_die) {
        (Some(_), _) => DieFrom::Snapshot,
        (None, true) => DieFrom::Kept { image: img_path != die },
        (None, false) => DieFrom::Image {
            without: without.as_deref(),
        },
    };
    let starts = ngfxe_app_shell::phones::starts_from(&ngfxe_app_shell::cards::board_of(&o, Some(&img)));
    if let Err(why) = crate::kept::lay_missing(&mut inputs, &starts, from) {
        w.borrow_mut().opening = None;
        refuse(w, vec![why]);
        return;
    }
    sweep_cards(&store, &dir).await;
    let cardless = crate::kept::without_its_card(&inputs);
    // the card in the phone's folder, where the snapshot has another
    let mut card = crate::kept::CardAtStart::default();
    if o.keep_state && snap.is_some() {
        card = match super::media::card_at_start(&store, &dir, &inputs).await {
            Ok(c) => c,
            Err(why) => {
                w.borrow_mut().opening = None;
                refuse(w, vec![why]);
                return;
            }
        };
    }
    // LLE mode's DSP translator, on unless the page turned it off (`?xlat=off`); its warm start is the profiles kept
    // for the phone (its folder's, its program's, its factory's), and it is kept again in the first two (`dsp`)
    let xlat = w.borrow().xlat;
    // ... and the node's speed switches as the page set them (`?mcuxlat=on|off`): the host switches, the only way a
    // feature flag reaches a phone (`crate::switches`)
    let speed: Vec<(String, bool)> = w.borrow().speed.iter().map(|s| (s.name.clone(), s.on)).collect();
    crate::switches::apply(&mut inputs, xlat, &speed);
    let mut xlat_profiles: Vec<(String, u32)> = Vec::new();
    if dsp::lle(&dsp_choice) && xlat {
        let program = match &inputs.image {
            Some(Ok(b)) => ngfxe_app_shell::dsp::program_of(b),
            _ => None,
        };
        let kept = core::iter::once(ngfxe_app_shell::dsp::xlat_profile_of(&dir.path))
            .chain(program.map(|id| ngfxe_app_shell::dsp::program_profile_of(&id)));
        let mut read = Vec::new();
        for p in kept {
            let b = store.read(&p).await.ok().flatten().unwrap_or_default();
            xlat_profiles.push((p, ngfxe_app_shell::dsp::profile_entries(&b).unwrap_or(0)));
            read.push(b);
        }
        if let Some(f) = ngfxe_app_shell::dsp::factory_profile_of(&img_path)
            && let Ok(Some(b)) = store.read(&f).await
        {
            read.push(b);
        }
        inputs.dsp_xlat_profile = ngfxe_app_shell::dsp::warm_start(read);
    }
    // the translators' store kept for this phone and build: taken, and written again as it grows
    let xlat_store = xlat_store(&store, &dir, &mut inputs).await;
    let mut clock_ahead = 0;
    if o.keep_state {
        let now = now_unix();
        let clock = match newer.iter().find(|(p, _)| *p == dir.rtc()).map(|(_, b)| b.clone()) {
            Some(b) => Ok(Some(b)),
            None => store.read(&dir.rtc()).await,
        };
        inputs.rtc = Some(match clock {
            // an empty file holds no clock (from a save cut short): the clock starts fresh, as with none
            Ok(Some(b)) if b.is_empty() => Ok(None),
            Ok(Some(b)) => ngfxe_host::rtc::parse(&b)
                .map(|s| {
                    clock_ahead = ngfxe_host::rtc::ahead(&s, now);
                    Some(host_inputs::rtc_state(&ngfxe_host::rtc::advanced(&s, now)))
                })
                .map_err(|e| host_inputs::refused(BlobKind::Rtc, &dir.rtc(), e.code_name())),
            _ => Ok(None),
        });
    }
    // what a file's bytes are to the session is every host's (`ngfxe_hostlink::frontend::inputs`); here they are read
    // from this storage. `live` names no file (the page's camera, pushed)
    if let Some(spec) = so.camera.file().map(str::to_owned) {
        inputs.camera = Some(match store.read(&spec).await {
            Ok(Some(b)) => host_inputs::scene(&spec, ngfxe_host::image::decode(&b)),
            _ => Err(InputError::cannot_open(BlobKind::Camera, &spec)),
        });
    }
    if let Some(p) = so.mic.as_ref().and_then(|m| m.file()).map(str::to_owned) {
        let wav = store.read(&p).await.ok().flatten();
        inputs.mic = Some(host_inputs::pcm(&p, wav.as_deref()));
    }
    // taken over by another tab already: nothing written, and that tab waits no longer
    if stolen(w) {
        given_up(w);
        return;
    }
    // the folder: its options, its record of the image, the launcher's memory. Options refused here are refused with the
    // phone's state: said once, by the phone (`Phone::look_kept`)
    w.borrow_mut().services.refusals = crate::refusals::Refusals::default();
    w.borrow_mut().services.beside_lost = false;
    if let Err(e) = store.write(&dir.options_path(), o.to_toml().as_bytes()).await {
        let why = plain(&dir.options_path(), &e);
        w.borrow_mut().services.refusals.file(why);
    }
    let mut own = vec![(dir.options_path(), o.to_toml().into_bytes())];
    if !is_phone && o.keep_state {
        let stamp = img.stamp().to_toml().into_bytes();
        let _ = store.write(&dir.stamp_path(), &stamp).await;
        own.push((dir.stamp_path(), stamp));
    }
    let card_out = is_phone && super::media::card_out(&store, &dir).await;
    from_memory::begins(w, own, card_out);
    {
        let mut wb = w.borrow_mut();
        wb.recent.defaults = o.clone();
        if !is_phone && !img.from_cache {
            wb.recent.add(key, false);
        }
    }
    save_recent(w).await;
    // the PC tools' links open once the phone runs, through `ngfxe bridge` where the page may reach it
    let bridge = ngfxe_app_model::env::link_origins(&w.borrow().links);
    let ports = crate::driver::Ports::take(&mut so, bridge);
    let snapshots: Vec<String> = {
        let mut v: Vec<String> = store
            .list(&dir.snapshots())
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|(n, d)| !d && n.ends_with(".snap"))
            .map(|(n, _)| format!("{}/{n}", dir.snapshots()))
            .collect();
        v.sort();
        v
    };
    // the key map as stored, checked against this phone's keys (the built-in one if it has errors, which the page is
    // told)
    let text = w.borrow().keys.text();
    use_keymap(w, text, Some(&face.targets()));
    let map = w.borrow().keys.map();
    // the person's live media kept only where the page's core was made by a log-taking tool's test entry (read before
    // the launch, which awaits the folder's apps: no borrow held across it)
    let keep_live = w.borrow().keep_live;
    let launch = Launch {
        options: *so,
        inputs: *inputs,
        face: face.clone(),
        map,
        dir: dir.path.clone(),
        keep: o.keep_state.then(|| (dir.die(), dir.rtc())),
        // `open_kept` writes another die whole, with its files, before the phone runs
        as_kept: true,
        replay: Some(format!("{replay}/{REPLAY_LOG}")),
        snapshots,
        sound: o.sound,
        keep_live,
        xlat_profiles,
        xlat_store,
        moment: None,
        plugs: l.plugs.clone(),
        sensors: l.sensors.clone(),
        left,
        takes,
        sounds_kept: o.sounds_kept_at(KEEP_SOUNDS_WEB),
        buzzer: o.buzzer,
        ota: kept_suites(&store, &dir).await,
        mailbox: kept_mailbox(&store, &dir).await,
        fast_start: face.abilities.starts_fast(fast).then_some(clock_ahead),
        ports,
    };
    answer(
        w,
        Event::Opened {
            face: Box::new(face.clone()),
            folder: format!("this browser's {}", dir.path),
        },
    );
    display_blank(w, Some(&face));
    let opened = {
        let mut wb = w.borrow_mut();
        Phone::open(launch, &mut wb.services)
    };
    match opened {
        Ok(mut p) => {
            // taken over by another tab: its memory, written whole where it is another than the folder's, is left as it is
            if stolen(w) {
                given_up(w);
                return;
            }
            // this computer's camera and microphone asked for on demand: the phone's use of them watched
            p.watch_uses(o.asks());
            // its kept die, whole from the phone's first moment, open for its changed blocks, and its journal; the
            // machine runs only after (`schedule`, below)
            let mut keep_later = false;
            if o.keep_state {
                // a session started from the kept die, restoring nothing, holds what the file holds
                let as_kept = from_kept_die && snap.is_none();
                if !as_kept {
                    p.beside_anew();
                }
                let with = p.kept_with(now_unix());
                let disk = p.kept_disk();
                let media = Memories {
                    die: &p.kept_medium(),
                    nand: &p.kept_nand(),
                    disk: disk.as_ref().map(|(d, _)| d),
                };
                let mut opened = Box::pin(open_kept(&store, &dir, media, &with, as_kept, journal)).await;
                // a full storage: once more, with the copies of this start packed
                if opened.is_err()
                    && Box::pin(copies.make_room(&store)).await
                    && let Ok(held) = settle(&store, &dir, 0.0).await
                {
                    opened = Box::pin(open_kept(&store, &dir, media, &with, as_kept, held)).await;
                }
                match opened {
                    Ok(Some((k, written))) => {
                        w.borrow_mut().services.keep = Some(k);
                        p.nand_kept();
                        if let (Some(written), Some((_, count))) = (written, disk) {
                            p.disk_kept(written, count);
                        }
                    }
                    // a phone with no medium the session can read keeps none
                    Ok(None) => {}
                    // refused because another tab took the phone over: given up below
                    Err(_) if stolen(w) => {}
                    // said once, and marked while it lasts; tried again now and then (`keep_later`)
                    Err(e) => {
                        let why = plain("the kept state", &e);
                        notice(w, Notice::error(not_kept(&why)));
                        p.keep_off(&why);
                        keep_later = true;
                    }
                }
            }
            if let Some(n) = card.said.take() {
                notice(w, n);
            }
            // the phone's cards in the list as they are now
            if card.moves() {
                Box::pin(refresh(w)).await;
            }
            // its kept state is written under its machine's behaviour from now on (`crate::kept`)
            if o.keep_state {
                let _ = store
                    .write(&format!("{}/{}", dir.path, kept::FILE), p.kept_record().as_bytes())
                    .await;
            }
            // when it was last started: its record, made without a name (named from its firmware) for a phone without
            // one
            if is_phone {
                let record = record_of(&store, &dir).await;
                let r = ngfxe_app_shell::phones::started(record, &img, now_unix());
                from_memory::more(w, dir.record_path(), r.to_toml().into_bytes());
                let _ = write_record(&store, &dir, &r).await;
            }
            // taken over by another tab while it was opening: stopped before it runs, its files let go
            if stolen(w) {
                let kept = w.borrow_mut().services.keep.take();
                if let Some(k) = kept {
                    k.close();
                }
                given_up(w);
                return;
            }
            let (pending, camera, mic) = {
                let mut wb = w.borrow_mut();
                let mut p = p;
                p.audio_queue(wb.audio_queue);
                p.audio_floor(wb.audio_floor);
                p.audio_adaptive(wb.audio_adaptive);
                p.trace_ports_logged(wb.trace_ports);
                wb.phone = Some(p);
                wb.from_image = from_library;
                wb.phones = wb.phones.wrapping_add(1);
                wb.opening = None;
                (
                    core::mem::take(&mut wb.pending),
                    wb.live_camera.clone(),
                    wb.services.mic.as_ref().map(|m| m.name.clone()),
                )
            };
            // a canvas the page gave while the phone opened: its picture now, not at the phone's next one, which a phone
            // back from a snapshot may not draw for minutes
            if w.borrow().services.displays.values().any(|d| d.screen.waits()) {
                let _ = crate::web::with_phone(w, |p, host| p.refresh(host));
            }
            // the page's live sources, attached before: the new phone sees and hears them from its start
            if camera.is_some() {
                crate::web::to_phone(w, Live::Camera(camera));
            }
            if mic.is_some() {
                crate::web::to_phone(w, Live::Mic(mic));
            }
            for (c, name) in pending {
                crate::web::phone_command_named(w, c, name);
            }
            crate::web::phone_files::reopened(w);
            if card_lost {
                let _ = crate::web::with_phone(w, |p, host| p.card_not_kept(host));
            }
            kick_keeper(w);
            schedule(w);
            // a card new to the replays kept once the machine runs, off the start's path
            if let Some(job) = card_job {
                let store = store.clone();
                let (w2, dir) = (Rc::clone(w), dir.clone());
                wasm_bindgen_futures::spawn_local(async move {
                    // not after another tab took the phone over: a start there sweeps the cards no replay names
                    let files = owner::hold(&w2, &dir, owner::WAIT_MS).await;
                    if !runs(&w2, &dir) {
                        return;
                    }
                    // held elsewhere all that time: nothing is written, and the card is not kept
                    let kept = files.is_some() && job.run(&store).await;
                    if !kept && runs(&w2, &dir) {
                        let _ = crate::web::with_phone(&w2, |p, host| p.card_not_kept(host));
                    }
                });
            }
            if keep_later {
                let w2 = Rc::clone(w);
                wasm_bindgen_futures::spawn_local(async move {
                    keep_later_on(&w2, dir).await;
                });
            }
        }
        Err(e) => {
            {
                let mut wb = w.borrow_mut();
                wb.opening = None;
                wb.pending.clear();
            }
            if card.moves() {
                super::media::card_back(&store, &dir, &card).await;
            }
            kick_keeper(w);
            // another version's snapshot: the memory in it is offered as a phone of its own
            let file = snap.filter(|_| e.taken_by.is_some()).unwrap_or_default();
            let memory = match e.taken_by {
                Some(_) => Box::pin(super::memory_in(&store, &dir, (&file, &img_path), o.sim))
                    .await
                    .ok(),
                None => None,
            };
            let key = phone_key(dir.slug());
            let e = crate::kept::said_of_card(e, cardless);
            not_opened(w, crate::snapshot_memory::refused(e, &key, &file, memory));
        }
    }
}

/// Whether another tab took the phone that is opening over.
fn stolen(w: &Shared) -> bool {
    w.borrow().owned.as_ref().is_some_and(owner::Owned::stolen)
}

/// A phone taken over by another tab as it was opening: given up, and said.
fn given_up(w: &Shared) {
    {
        let mut wb = w.borrow_mut();
        wb.opening = None;
        wb.pending.clear();
    }
    refuse(w, vec![TAKEN.to_owned()]);
}

/// Whether the phone of `dir` runs here.
fn runs(w: &Shared, dir: &PhoneDir) -> bool {
    w.borrow().phone.as_ref().is_some_and(|p| p.dir() == dir.path)
}

/// A phone's memories as its session holds them now, for the files its folder keeps them in ([`open_kept`]).
#[derive(Clone, Copy)]
struct Memories<'a> {
    /// Its die.
    die: &'a [u8],
    /// The NAND beside it; empty for a phone that has none.
    nand: &'a [u8],
    /// The DiskOnChip beside it, where it has one: its file is added to.
    disk: Option<&'a Disk>,
}

/// The running phone's kept files (`dir`'s die, and in OPFS its journal), open for the die's changing blocks
/// (`crate::web::host`'s `persist`: committed through the journal first, with the SIM card and the clock, then written
/// in place, so the folder holds the last state kept or the new one, never a mix: `ngfxe_app_shell::journal`). The die
/// is first written whole and at once (`Store::write`: a temporary moved over it) as the phone's medium is now
/// (`now.die`), with the files of that moment (`with`), unless the folder already holds them (`as_kept`: the session
/// started from it and restored nothing), so the folder never holds a truncated die or a mix of two moments (a restored
/// snapshot). A phone with a NAND has it kept as its die is, whole from the same moment on: the NAND is written first
/// where the folder has no die, and where it has both, what differs from them goes in as a commit does ([`put_anew`]);
/// so a DiskOnChip, whose file's state is given back where it was not `as_kept`, for what is added to it from now on.
/// Invariant: a kept die is never left empty to be filled at the first save; a page closed in its first seconds would
/// leave a phone that cannot start again. `held`: what the folder's journal still holds ([`settle`]); it goes on from
/// there. A file another context holds (a tab that ran the phone, ending) is waited for a moment ([`owner::WAIT_MS`]).
/// `Ok(None)`: a phone with no medium keeps none.
///
/// # Errors
/// Why they cannot be written or opened (the storage refusing them): the phone runs, its state not kept, and the folder
/// holds the state before, whole.
async fn open_kept(
    store: &Store,
    dir: &PhoneDir,
    now: Memories<'_>,
    with: &[(String, Vec<u8>)],
    as_kept: bool,
    held: Option<Recovered>,
) -> Result<Option<(Kept, Option<Written>)>, String> {
    // a phone with no medium the session can read keeps none (never an empty file)
    if now.die.is_empty() {
        return Ok(None);
    }
    let die = dir.die();
    let die = die.as_str();
    let nand_path = nand_of(die);
    // a die another context still holds (its tab ending) let go first: written whole over it then
    let two = !now.nand.is_empty() || now.disk.is_some();
    for p in [die, nand_path.as_str()].into_iter().take(if two { 2 } else { 1 }) {
        if !as_kept
            && store.exists(p).await
            && let Some(f) = store.open_existing_waiting(p, owner::WAIT_MS).await
        {
            f.close();
        }
    }
    // IndexedDB puts die and files in one transaction: no journal
    if store.is_idb() {
        let (die, written) = Box::pin(open_put_together(store, dir, now, with, as_kept)).await?;
        let kept = Kept {
            die,
            nand: None,
            ends: Vec::new(),
            journal: None,
            state: Journal::new(),
            given: VecDeque::new(),
            held: None,
            late: VecDeque::new(),
        };
        return Ok(Some((kept, written)));
    }
    let journal = open_journal(store, dir, held.is_none()).await?;
    let close = |f: &[SyncFile; 2]| f.iter().for_each(SyncFile::close);
    let mut state = held.map_or_else(Journal::new, Journal::resumed);
    let mut written = None;
    if !as_kept {
        // the files first, in a record for this die alone: they are the folder's from the moment the die is
        let with: Vec<With> = with.iter().map(|(p, b)| (rel_to(dir, p), b.clone())).collect();
        match Box::pin(put_anew(store, dir, now, with, (&journal, &mut state))).await {
            Ok(w) => written = w,
            Err(e) => {
                close(&journal);
                return Err(e);
            }
        }
    }
    match Box::pin(open_memories(store, dir, now)).await {
        Ok((die, nand)) => {
            let ends = Box::pin(open_ends(store, dir, now.disk.is_some(), as_kept)).await;
            let kept = Kept {
                die,
                nand,
                ends,
                journal: Some(journal),
                state,
                given: VecDeque::new(),
                held: None,
                late: VecDeque::new(),
            };
            Ok(Some((kept, written)))
        }
        Err(e) => {
            close(&journal);
            Err(e)
        }
    }
}

/// [`open_kept`] in IndexedDB: the die and what lies beside it put with the files `with` of the same moment, unless the
/// folder already holds them (`as_kept`), then the die open; with what is in its DiskOnChip's file, where that was
/// written.
///
/// # Errors
/// As [`open_kept`]'s.
async fn open_put_together(
    store: &Store,
    dir: &PhoneDir,
    now: Memories<'_>,
    with: &[(String, Vec<u8>)],
    as_kept: bool,
) -> Result<(SyncFile, Option<Written>), String> {
    let die = dir.die();
    let die = die.as_str();
    let nand_path = nand_of(die);
    let mut written = None;
    if !as_kept {
        let file;
        let mut all: Vec<(&str, &[u8])> = vec![(die, now.die)];
        if !now.nand.is_empty() {
            all.push((&nand_path, now.nand));
        }
        if let Some(d) = now.disk {
            let whole = Written::whole(d);
            file = whole.1;
            written = Some(whole.0);
            all.push((&nand_path, &file));
        }
        all.extend(with.iter().map(|(p, b)| (p.as_str(), b.as_slice())));
        store.put_together(&all).await?;
    }
    Ok((open_die(store, die, now.die.len()).await?, written))
}

/// The kept die, and the NAND beside it where the phone has one, open.
///
/// # Errors
/// Why one of them does not open: neither is open then.
async fn open_memories(
    store: &Store,
    dir: &PhoneDir,
    now: Memories<'_>,
) -> Result<(SyncFile, Option<SyncFile>), String> {
    let path = dir.die();
    let die = open_die(store, &path, now.die.len()).await?;
    if now.nand.is_empty() {
        return Ok((die, None));
    }
    match open_die(store, &nand_of(&path), now.nand.len()).await {
        Ok(nand) => Ok((die, Some(nand))),
        Err(e) => {
            die.close();
            Err(e)
        }
    }
}

/// The files that are added to at their ends, open, each by its path in the folder: the card's, where the phone opened
/// with it (`as_kept`), and the DiskOnChip's, where the phone has one (`disk`). One that does not open is left out.
async fn open_ends(store: &Store, dir: &PhoneDir, disk: bool, as_kept: bool) -> Vec<(String, SyncFile)> {
    let card = as_kept.then(|| own_card(dir));
    let disk = disk.then(|| nand_of(&dir.die()));
    let mut ends = Vec::new();
    for path in card.into_iter().chain(disk) {
        if let Some(f) = store.open_existing(&path).await {
            ends.push((rel_to(dir, &path), f));
        }
    }
    ends
}

/// The phone's die and its NAND (`medium`, `nand`) and the files `with` of the same moment made the state its folder
/// keeps, where that holds another or none: whatever stops it, the folder has the state it had, whole, or this one. A die
/// of another size, or without what lies beside it, is no state of this phone's, and goes first.
///
/// # Errors
/// The storage's.
async fn put_anew(
    store: &Store,
    dir: &PhoneDir,
    now: Memories<'_>,
    with: Vec<With>,
    (journal, state): (&[SyncFile; 2], &mut Journal),
) -> Result<Option<Written>, String> {
    let files = [&journal[0], &journal[1]];
    let (medium, nand) = (now.die, now.nand);
    let die = dir.die();
    let die = die.as_str();
    let mut written = None;
    if let Some(disk) = now.disk {
        let path = nand_of(die);
        if let Some(w) = Box::pin(disk_added(store, dir, (medium, disk), &with, (files, &mut *state))).await? {
            return Ok(Some(w));
        }
        if let Ok(old) = open_die(store, die, medium.len()).await {
            let (w, file) = Written::whole(disk);
            let r = Box::pin(disk_whole(store, dir, (&old, medium), &file, &with, (files, state))).await;
            old.close();
            return r.map(|()| Some(w));
        }
        // no memory of this phone's here, since a die is none without its disk: the disk first, and the die last
        if store.exists(die).await {
            store.remove(die).await?;
        }
        written = Some(disk_first(store, &path, disk).await?);
    }
    if !nand.is_empty() {
        let nand_path = nand_of(die);
        let old = open_die(store, die, medium.len()).await.ok();
        let old_nand = open_die(store, &nand_path, nand.len()).await.ok();
        let was = old.as_ref().zip(old_nand.as_ref());
        // two files can't change at one moment: what differs from those there is committed, as while the phone runs
        let done = was.map(|(d, n)| {
            let of_die = medium.len().div_ceil(crate::driver::BLOCK);
            let mut changed = differing(d, medium)?;
            changed.extend(differing(n, nand)?.iter().map(|b| of_die + b));
            let s = State {
                image: medium,
                nand,
                block: crate::driver::BLOCK,
                changed: &changed,
                with: &with,
                added: &[],
            };
            let media = Media {
                die: d,
                nand: Some(n),
                ends: &[],
            };
            match state.commit(media, files, &s) {
                Commit::Kept | Commit::KeptBehind(_) => Ok(None),
                Commit::NotKept(e) => Err(e),
            }
        });
        for f in old.iter().chain(&old_nand) {
            f.close();
        }
        if let Some(r) = done {
            return r;
        }
        // no memory here yet, since a die is none without its NAND: the NAND first, and the die last
        if store.exists(die).await {
            store.remove(die).await?;
        }
        store.write(&nand_path, nand).await?;
    }
    state.begin(files, (medium, nand), with)?;
    store.write(die, medium).await?;
    Ok(written)
}

/// The DiskOnChip `disk` as the file `path`, whole and all at once, handed to the storage a part at a time: its phone is
/// starting, and a page's memory never gives back what it once grew by.
///
/// # Errors
/// The storage's: no file is there then.
async fn disk_first(store: &Store, path: &str, disk: &Disk) -> Result<Written, String> {
    /// The bytes handed over at a time, a block more at most.
    const PART: usize = 1 << 20;
    let whole = store.begin(path).await?;
    let mut part = Vec::with_capacity(PART.saturating_add(ngfxe_card::disk::BLOCK));
    let (mut at, mut done) = (0u64, Ok(()));
    let mut write = |part: &mut Vec<u8>| {
        if done.is_ok() {
            done = whole.file().write_at(at, part);
        }
        at = at.saturating_add(part.len() as u64);
        part.clear();
    };
    let written = Written::in_pieces(disk, &mut |b| {
        part.extend_from_slice(b);
        if part.len() >= PART {
            write(&mut part);
        }
    });
    write(&mut part);
    match done {
        Ok(()) => whole.commit().await.map(|()| written),
        Err(e) => {
            whole.abandon().await;
            Err(e)
        }
    }
}

/// The die `medium` and the DiskOnChip `disk` made what the folder `dir` keeps, with the files `with`, where it has both
/// already and the chip's file can take what differs at its end: one commit, as while the phone runs. Gives that file's
/// state then. `None`, and nothing done, where the folder has no such two, or the file is better written whole: a chip of
/// another phone's making, or too much that differs.
///
/// # Errors
/// The storage's: the folder has the state it had.
async fn disk_added(
    store: &Store,
    dir: &PhoneDir,
    (medium, disk): (&[u8], &Disk),
    with: &[With],
    (files, state): ([&SyncFile; 2], &mut Journal),
) -> Result<Option<Written>, String> {
    let die = dir.die();
    let path = nand_of(&die);
    let Ok(old) = open_die(store, &die, medium.len()).await else {
        return Ok(None);
    };
    let Some(file) = store.open_existing_waiting(&path, owner::WAIT_MS).await else {
        old.close();
        return Ok(None);
    };
    let ends = [(rel_to(dir, &path), file)];
    let mut lay = |ends: &[(String, SyncFile); 1]| -> Result<Option<Written>, String> {
        let [(rel, file)] = ends;
        let there = file.read_all()?;
        let (Some(end), Ok(was)) = (End::of(&there), Disk::open(&there)) else {
            return Ok(None);
        };
        drop(there);
        let Some(mut w) = Written::opened(&was, end) else {
            return Ok(None);
        };
        let Some(a) = w.add(disk) else {
            return Ok(None);
        };
        let added = Added {
            path: rel.clone(),
            at: a.at,
            after: a.after,
            bytes: a.bytes,
        };
        let s = State {
            image: medium,
            nand: &[],
            block: crate::driver::BLOCK,
            changed: &differing(&old, medium)?,
            with,
            added: if added.bytes.is_empty() {
                &[]
            } else {
                std::slice::from_ref(&added)
            },
        };
        let media = Media {
            die: &old,
            nand: None,
            ends,
        };
        match state.commit(media, files, &s) {
            Commit::Kept | Commit::KeptBehind(_) => Ok(Some(w)),
            Commit::NotKept(e) => Err(e),
        }
    };
    let done = lay(&ends);
    old.close();
    ends[0].1.close();
    done
}

/// The die `medium` and the DiskOnChip in the file `disk`, written whole, made what the folder `dir` keeps, with the files
/// `with`, over its open die `old` and whatever disk is beside it: one commit, which holds from the moment the file is
/// there.
///
/// # Errors
/// The storage's: the folder has the state it had, or this one, as an opening finds ([`settle`]).
async fn disk_whole(
    store: &Store,
    dir: &PhoneDir,
    (old, medium): (&SyncFile, &[u8]),
    disk: &[u8],
    with: &[With],
    (files, state): ([&SyncFile; 2], &mut Journal),
) -> Result<(), String> {
    let path = nand_of(&dir.die());
    let rel = rel_to(dir, &path);
    let s = State {
        image: medium,
        nand: &[],
        block: crate::driver::BLOCK,
        changed: &differing(old, medium)?,
        with,
        added: &[],
    };
    state.commit_with(Added::needed(rel.clone(), disk), files, &s)?;
    store.write(&path, disk).await?;
    let file = store.open_existing_waiting(&path, owner::WAIT_MS).await;
    let ends: Vec<_> = file.into_iter().map(|f| (rel.clone(), f)).collect();
    let media = Media {
        die: old,
        nand: None,
        ends: &ends,
    };
    let r = state.arrived(media, files);
    for (_, f) in &ends {
        f.close();
    }
    r.map(|_| ())
}

/// The blocks of the open file `was` that differ from `now`, of its size.
fn differing(was: &SyncFile, now: &[u8]) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    for (i, b) in now.chunks(crate::driver::BLOCK).enumerate() {
        if was.read_at((i * crate::driver::BLOCK) as u64, b.len())? != b {
            out.push(i);
        }
    }
    Ok(out)
}

/// The kept die at `die`, or the NAND beside one, open, of `len` bytes.
async fn open_die(store: &Store, die: &str, len: usize) -> Result<SyncFile, String> {
    let f = store.open_existing_waiting(die, owner::WAIT_MS).await;
    match f {
        Some(f) if f.size().is_ok_and(|n| n == len as u64) => Ok(f),
        f => {
            if let Some(f) = f {
                f.close();
            }
            Err("the kept die does not open, or is not the size of the phone's memory".to_owned())
        }
    }
}

/// The running phone's state can't be kept in the files it has open (`raw`: the storage's words): they are let go, it is
/// said once, and the keep begins again from what the folder holds ([`keep_later_on`]).
pub(in crate::web) fn keep_again(w: &Shared, raw: &str) {
    let why = plain("the kept state", raw);
    let dir = {
        let mut wb = w.borrow_mut();
        if let Some(k) = wb.services.keep.take() {
            k.close();
        }
        let Some(p) = wb.phone.as_mut() else { return };
        p.keep_off(&why);
        PhoneDir {
            path: p.dir().to_owned(),
        }
    };
    notice(w, Notice::error(not_kept(&why)));
    let w2 = Rc::clone(w);
    wasm_bindgen_futures::spawn_local(async move {
        keep_later_on(&w2, dir).await;
    });
}

/// A phone whose keep did not open at start, or was let go ([`keep_again`]), its keep retried now and then while it runs: once it opens (the storage
/// recovered), the state is kept from then on (its die written whole as the phone's memory is then; reported once, the
/// bar's mark gone). Ends with the phone. The folder is held from the look whether the phone still runs here until its state
/// is written whole (`owner::hold`): a tab that takes the phone over meanwhile starts it from that state, never from part
/// of the one before.
async fn keep_later_on(w: &Shared, dir: PhoneDir) {
    let Some(store) = store_of(w) else { return };
    loop {
        sleep_ms(KEEP_AGAIN_MS).await;
        let files = owner::hold(w, &dir, owner::WAIT_MS).await;
        if !runs(w, &dir) {
            return;
        }
        if files.is_none() {
            continue;
        }
        // what the folder's journal may still hold goes first
        let Ok(held) = settle(&store, &dir, 0.0).await else {
            continue;
        };
        let (medium, nand, disk, with) = {
            let wb = w.borrow();
            match wb.phone.as_ref() {
                Some(p) if p.dir() == dir.path && p.keep_wanted() => {
                    let nand = p.kept_nand().into_owned();
                    (
                        p.kept_medium().into_owned(),
                        nand,
                        p.kept_disk(),
                        p.kept_with(now_unix()),
                    )
                }
                _ => return,
            }
        };
        let now = Memories {
            die: &medium,
            nand: &nand,
            disk: disk.as_ref().map(|(d, _)| d),
        };
        let Ok(Some((k, written))) = Box::pin(open_kept(&store, &dir, now, &with, false, held)).await else {
            continue;
        };
        // still the same phone, still unkept: kept from now on; else let go
        let still = w
            .borrow()
            .phone
            .as_ref()
            .is_some_and(|p| p.dir() == dir.path && p.keep_wanted());
        if !still {
            k.close();
            return;
        }
        w.borrow_mut().services.keep = Some(k);
        let _ = crate::web::with_phone(w, |p, host| {
            p.keep_on(host, (medium, nand));
            if let (Some(written), Some((_, count))) = (written, disk) {
                p.disk_kept(written, count);
            }
        });
        return;
    }
}

/// How often a phone whose keep did not open asks for it again, ms.
const KEEP_AGAIN_MS: i32 = 15_000;

/// The journal's two files of `dir`, open (made when missing), and `empty` unless they still hold a record.
async fn open_journal(store: &Store, dir: &PhoneDir, empty: bool) -> Result<[SyncFile; 2], String> {
    let [p0, p1] = dir.journal();
    let j0 = store.open_waiting(&p0, owner::WAIT_MS).await?;
    let j1 = match store.open_waiting(&p1, owner::WAIT_MS).await {
        Ok(f) => f,
        Err(e) => {
            j0.close();
            return Err(e);
        }
    };
    let emptied = [&j0, &j1]
        .into_iter()
        .filter(|_| empty)
        .try_for_each(|f| f.truncate(0).and_then(|()| f.flush()));
    match emptied {
        Ok(()) => Ok([j0, j1]),
        Err(e) => {
            j0.close();
            j1.close();
            Err(e)
        }
    }
}

/// The phone was closed (or failed and is released): its files closed, the loop idle, and the launcher's model sent
/// again once the keeper has written what it was given before (the page's sign that the phone's files are in storage).
pub(in crate::web) fn closed(w: &Shared) {
    closed_as(w, false);
}

/// The phone taken over by another tab of this browser (its lock stolen: `crate::web::owner`): stopped at once with
/// nothing more written into the folder (no last commit, its queued files dropped, its journal left to the new owner),
/// its files closed, and its page told.
pub(in crate::web) fn taken_over(w: &Shared) {
    if w.borrow().phone.is_none() {
        return;
    }
    let _ = crate::web::with_phone(w, |p, host| {
        p.keep_off("this phone runs in another tab now");
        p.close(host);
    });
    w.borrow_mut().services.jobs.clear();
    closed_as(w, true);
    notice(w, Notice::error("This phone was taken over in another tab."));
}

/// [`closed`]; `taken`: by another tab ([`taken_over`]) — nothing queued written, the journal left as it is.
fn closed_as(w: &Shared, taken: bool) {
    if taken {
        w.borrow_mut().services.jobs.clear();
    }
    let (mut keep, had, dir, told, from) = {
        let mut wb = w.borrow_mut();
        let dir = wb.phone.as_ref().map(|p| PhoneDir {
            path: p.dir().to_owned(),
        });
        let told = wb.phone.as_ref().is_some_and(|p| p.unkept_since().is_some());
        let had = wb.phone.take().is_some();
        wb.running_board = None;
        // its own connections end with it
        wb.services.relay.close();
        (wb.services.keep.take(), had, dir, told, wb.from_image.take())
    };
    // an image that went while the phone ran from it stays kept for the snapshots it has, and for those alone
    let swept = from.filter(|f| f.gone && !taken).and_then(|_| dir.clone());
    if let Some(k) = &keep {
        if taken {
            k.die.keep_off();
        }
        k.close();
    }
    // taken over: nothing more is written into the folder, its journal the new owner's
    if taken {
        keep = None;
    }
    let owned = w.borrow_mut().owned.take();
    w.borrow_mut().letting_go += 1;
    w.borrow_mut().appends_forced = true;
    kick_keeper(w);
    display_blank(w, None);
    let w2 = Rc::clone(w);
    wasm_bindgen_futures::spawn_local(async move {
        if let (Some(k), Some(dir), Some(store)) = (keep, dir, store_of(&w2)) {
            // a state that waits for its DiskOnChip's file: the keeper is writing that
            if k.state.waits_for().is_some() {
                keeper_caught_up(&w2).await;
            }
            let files = owner::hold(&w2, &dir, owner::WAIT_MS).await;
            // taken over by another tab as it closed: its journal is the new owner's
            let ours = files.is_some() && !owned.as_ref().is_some_and(owner::Owned::stolen);
            let_go(&w2, k, &dir, &store, (told, ours)).await;
        }
        // the phone's lock let go, its files closed and whole first
        if let Some(store) = store_of(&w2) {
            store.closed().await;
        }
        if let Some(o) = owned {
            o.let_go().await;
        }
        w2.borrow_mut().letting_go -= 1;
        if had {
            // the library once the phone's files are written (a snapshot or screenshot just taken, the session's last
            // lines): the page then reports the phone closed, since a page reloaded earlier would lose what the keeper
            // had not written
            keeper_caught_up(&w2).await;
            if let (Some(dir), Some(store)) = (swept, store_of(&w2)) {
                super::kept_images::sweep_after(&w2, &store, &dir).await;
            }
            refresh(&w2).await;
        }
        starts::pack_soon(&w2, starts::STOPPED_MS);
    });
    // what was asked while the phone finished what it writes
    serve_requests(w);
}

/// How long a closed phone's last state waits for IndexedDB's answer, in looks of 50 ms.
const ANSWER_LOOKS: u32 = 200;

/// A closed phone's kept files let go: in IndexedDB once the browser has answered for its last state (a refusal said
/// unless the person was `told` already), in OPFS once its card and its clock are in their own files. A die that took every
/// record then holds the state, so the journal is released; one behind, a storage with no room for those files, or a
/// folder that is another tab's now (not `ours`), leaves it for the next opening.
async fn let_go(w: &Shared, mut k: Kept, dir: &PhoneDir, store: &Store, (told, ours): (bool, bool)) {
    if k.journal.is_some() {
        if ours
            && let Err(raw) = Box::pin(last_held(store, dir, &mut k)).await
            && !told
        {
            let why = plain("the kept state", &raw);
            notice(w, crate::driver::last_changes_not_kept(&why));
        }
        if ours && !k.state.behind() && put_with(store, dir, k.state.with()).await.is_ok() {
            let files = dir.journal();
            for i in k.state.let_go_order() {
                if store.remove(&files[i]).await.is_err() {
                    break;
                }
            }
        }
        return;
    }
    let mut refused = None;
    for _ in 0..ANSWER_LOOKS {
        while let Some(r) = k.answered() {
            refused = r.err();
        }
        if k.given.is_empty() {
            break;
        }
        sleep_ms(50).await;
    }
    if let Some(why) = refused.filter(|_| !told) {
        notice(w, crate::driver::last_changes_not_kept(&why));
    }
}

/// What a closed phone's folder was still to get where a state waited for its DiskOnChip's file as it closed: that state,
/// now that the keeper is through, then the last one, held back until then.
///
/// # Errors
/// The storage's: the folder has the state before, or that one.
async fn last_held(store: &Store, dir: &PhoneDir, k: &mut Kept) -> Result<(), String> {
    let refused = |what: &str| format!("the phone's {what} does not open");
    while let Some(rel) = k.state.waits_for().map(str::to_owned) {
        let path = format!("{}/{rel}", dir.path);
        // each open again: closed with the phone
        let die = store.open_existing_waiting(&dir.die(), owner::WAIT_MS).await;
        k.die = die.ok_or_else(|| refused("memory"))?;
        let journal = open_journal(store, dir, false).await;
        k.journal = Some(journal.inspect_err(|_| k.die.close())?);
        let disk = store.open_existing_waiting(&path, owner::WAIT_MS).await;
        k.ends = disk.into_iter().map(|f| (rel.clone(), f)).collect();
        let next = k.arrived().and_then(|()| k.commit_held());
        k.close();
        if let Some(file) = next? {
            store.write(&path, &file).await?;
        }
    }
    Ok(())
}

/// Loads a snapshot into the running phone: a file of storage, or the folder's newest.
pub(in crate::web) async fn load_snapshot(w: &Shared, path: Option<String>) {
    let Some(store) = store_of(w) else { return };
    let path = match path {
        Some(p) => p,
        None => {
            let newest = w
                .borrow()
                .phone
                .as_ref()
                .and_then(|p| p.newest_snapshot().map(str::to_owned));
            match newest {
                Some(p) => p,
                None => {
                    notice(w, Notice::error("No snapshot yet"));
                    return;
                }
            }
        }
    };
    // the keeper may still be writing it: what it was given before now goes first
    keeper_caught_up(w).await;
    match store.read(&path).await {
        Ok(Some(b)) => {
            let loaded = crate::web::with_phone(w, |p, host| (p.load(&path, b, host), p.dir().to_owned()));
            schedule(w);
            let Some((Some(mut e), dir)) = loaded else { return };
            let dir = PhoneDir { path: dir };
            let key = phone_key(dir.slug());
            let whose = if e.asks_whose() {
                Box::pin(whose(w, &store, &dir, &path)).await
            } else {
                crate::snapshot_memory::Whose::default()
            };
            // its own from an earlier run: what a start from there would be refused for, looked at while the phone still
            // runs
            if e.taken_by.is_none() && whose.listed().is_some() {
                let base = w.borrow().recent.defaults.clone();
                let kept = phone_options(&store, &dir, &base).await;
                e.taken_by = crate::web::with_phone(w, |p, _| p.start_refused_by(&e.head, &kept)).flatten();
            }
            // another version's snapshot, or one the phone would not go on from as it is set: the memory in it is offered
            // as a phone of its own
            let memory = match e.taken_by {
                Some(_) => {
                    let read = crate::web::phones::memory_of(w, &store, &dir, (&key, &path));
                    Box::pin(read).await.ok()
                }
                None => None,
            };
            // the phone it was for stopped while its files were read: nothing is said of it over the next one
            if crate::web::with_phone(w, |p, _| p.dir() == dir.path) != Some(true) {
                return;
            }
            notice(w, crate::snapshot_memory::not_loaded(e, &key, &path, memory, &whose));
        }
        _ => notice(w, Notice::error(format!("Snapshot not loaded: {path}: cannot read it"))),
    }
}
