// SPDX-License-Identifier: MPL-2.0

//! A phone started from its kept state, a snapshot or its image, and released. The plan is both hosts'
//! (`ngfxe_app_shell::launch`: the session's options, the snapshot a restart takes and the die it restores onto, the
//! replay folders kept; `ngfxe_hostlink::frontend::inputs`: what a file's bytes are to the session); here this
//! storage's files are read and written, the links' WebSockets made, and the session opened.

use std::collections::VecDeque;
use std::rc::Rc;

use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::folder::{REPLAY_LOG, START_DIE};
use ngfxe_app_model::options::{KEEP_SOUNDS_WEB, PhoneOptions, SimChoice};
use ngfxe_app_proto::library::RestartFrom;
use ngfxe_app_proto::protocol::{DspMode, Event};
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::ImageSource;
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::inputs::InputError;
use ngfxe_emu_session::snapshot;
use ngfxe_hostlink::frontend::inputs as host_inputs;

use super::config::{save_recent, use_keymap};
use super::scan::{put_with, refresh, row, settle};
use super::{keeper_caught_up, now_unix, sleep_ms, store_of};
use crate::driver::{KeptSuite, Launch, Live, Phone};
use crate::dsp;
use crate::web::host::{Kept, plain};
use crate::web::owner;
use crate::web::{Shared, answer, display_blank, failed, kick_keeper, notice, schedule};
use ngfxe_app_model::store::layout::PhoneDir;
use ngfxe_app_shell::cards::RowKey;
use ngfxe_app_shell::journal::{Journal, Recovered};
use ngfxe_app_shell::kept;
use ngfxe_app_shell::launch as plan;
use ngfxe_app_shell::library;
use ngfxe_app_shell::startdie;
use ngfxe_app_shell::web::library::{KeptDie, kept_die};
use ngfxe_app_shell::web::phones::{record_of, write_record};
use ngfxe_app_shell::web::store::{Store, SyncFile};

/// The replay folders' numbers in a phone folder's `replays` (its folders whose names are numbers:
/// `ngfxe_app_shell::launch::replay_numbers`).
async fn replay_numbers(store: &Store, replays: &str) -> Vec<u64> {
    let listed = store.list(replays).await.unwrap_or_default();
    plan::replay_numbers(listed.into_iter().filter_map(|(n, d)| d.then_some(n)))
}

/// The die a snapshot restores onto (`ngfxe_app_shell::startdie`): among the folder's replays' start dies, newest
/// first, then the image, the one whose hash the snapshot names, with its path and bytes; `None` when none matches (or
/// the snapshot does not read).
pub(super) async fn snapshot_start(
    store: &Store,
    dir: &PhoneDir,
    snap: &str,
    image: &str,
) -> Option<(String, Vec<u8>)> {
    let head = store.read(snap).await.ok().flatten()?;
    let die = snapshot::die_of(head.get(..snapshot::HEAD)?)?;
    let replays = dir.replays();
    let ns = replay_numbers(store, &replays).await;
    let candidates = startdie::candidates(ns, |n| format!("{replays}/{n}/{START_DIE}"), image.to_owned());
    for c in candidates {
        if let Ok(Some(b)) = store.read(&c).await
            && startdie::die_hash(&b) == die
        {
            return Some((c, b));
        }
    }
    None
}

/// The next replay folder's path in a phone folder (the oldest beyond [`ngfxe_app_model::folder::REPLAYS_KEPT`]
/// pruned), and the last one's `start.nor` if it keeps one.
async fn next_replay(store: &Store, dir: &PhoneDir) -> (String, Option<String>) {
    let ns = replay_numbers(store, &dir.replays()).await;
    // which is next and which go is both hosts' rule
    let r = plan::replays(ns);
    let last_start = match r.last {
        Some(n) => {
            let p = format!("{}/{n}/{START_DIE}", dir.replays());
            store.exists(&p).await.then_some(p)
        }
        None => None,
    };
    for old in r.pruned {
        let _ = store.remove(&format!("{}/{old}", dir.replays())).await;
    }
    (format!("{}/{}", dir.replays(), r.next), last_start)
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

/// What a power-on says of a phone another tab of this browser runs ([`owner::acquire`]).
const HELD: &str = "This phone is open in another tab: take it over from Home, or close it there.";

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

/// The page is told the phone did not open (its lock let go, where no phone holds it).
fn refuse(w: &Shared, lines: Vec<String>) {
    {
        let mut wb = w.borrow_mut();
        if wb.phone.is_none()
            && let Some(o) = wb.owned.take()
        {
            o.release();
        }
    }
    answer(
        w,
        Event::State {
            state: PhoneState::Refused(lines),
        },
    );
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
    let Some((img, dir)) = row(w, &store, key).await else {
        refuse(
            w,
            vec!["That flash image is no longer in this browser's storage".to_owned()],
        );
        return;
    };
    // one owner per phone across the origin's tabs (`crate::web::owner`): its lock before any of its files; another tab
    // running it, or one ending, is waited for a moment, then reported
    match owner::acquire(w, &dir.path).await {
        Ok(Some(o)) => w.borrow_mut().owned = Some(o),
        Ok(None) => {
            refuse(w, vec![HELD.to_owned()]);
            return;
        }
        // the engine's own failure: the phone runs unowned, as where the engine has no Web Locks
        Err(_) => {}
    }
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
    // the card and the clock a full storage left in the journal: newer than the folder's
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
        .is_some_and(|j| j.with.iter().any(|(rel, _)| rel != "rtc.txt"));
    if o.keep_state && o.sim != SimChoice::None && !newer_card {
        match super::media::card_ready(&store, &dir.die()).await {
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
    let place = plan::Place {
        image: &img_path,
        slug: dir.slug(),
        die: &die,
        rtc: &rtc,
        has_die: matches!(kept, KeptDie::Die(_)),
        empty_die: kept == KeptDie::Empty,
    };
    let planned = plan::plan(&img, &o, &place, |p| {
        (p == o.camera_file && camera_ok) || (p == o.mic_file.as_str() && mic_ok)
    });
    let l = match planned {
        Ok(l) => l,
        Err(why) => {
            refuse(w, vec![why]);
            return;
        }
    };
    let face = {
        let installed = Rc::clone(&w.borrow().skins);
        library::face_with_installed(&img, &installed.packages)
    };
    w.borrow_mut().opening = Some(face.clone());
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
        RestartFrom::Kept => None,
    };
    // a snapshot restores only onto the die its session started from: the start die whose hash it names (any of the
    // phone's snapshots, `ngfxe_app_shell::startdie`), found before the oldest replays are pruned
    let snap_start = match &snap {
        Some(sp) => Box::pin(snapshot_start(&store, &dir, sp, &img_path)).await,
        None => None,
    };
    let (replay, last_start) = next_replay(&store, &dir).await;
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
        held = snap_start.map(|(_, bytes)| bytes);
        so.media.image = Some(plan::source(&start_from, whole));
        restore = Some(s.clone());
    }
    for note in l.notes {
        notice(w, Notice::info(note));
    }
    // what the phone was made as, where today's defaults differ
    if is_phone && let Some(r) = record_of(&store, &dir).await {
        let resolved = img.machine.as_ref().map_or("", |m| m.board_id.as_str());
        ngfxe_app_shell::pins::apply(&r, &mut so, resolved);
    }
    // the page's DSP is the session's machine option, never the phone's `options.toml`; in LLE mode the cell and the
    // microphone follow the options as for the stand-in
    so.machine.dsp = dsp_choice.clone();
    let read = match held {
        Some(b) => Ok(Some(b)),
        None => store.read(&start_from).await,
    };
    let Ok(Some(mut bytes)) = read else {
        w.borrow_mut().opening = None;
        refuse(w, vec![format!("cannot read {start_from}")]);
        return;
    };
    // a session from the kept die opens from the replay's copy of it, so its log names a file that stays; so does one
    // from a snapshot, so the snapshots taken in it find their die (`ngfxe_app_shell::startdie`)
    if plan::copies_start(from_kept_die, snap.is_some(), whole) {
        let copy = format!("{replay}/{START_DIE}");
        if store.write(&copy, &bytes).await.is_ok() {
            so.media.image = Some(ImageSource::Flash(HostPath(copy)));
        }
    }
    let mut inputs = Box::new(SessionInputs {
        image: Some(Ok(core::mem::take(&mut bytes))),
        builtin_signatures: true,
        ..SessionInputs::default()
    });
    if let Some(s) = &restore {
        so.snapshots.restore = Some(HostPath(s.clone()));
        inputs.restore = Some(match store.read(s).await {
            Ok(Some(b)) => Ok(b),
            _ => Err(InputError::cannot_open(BlobKind::Restore, s)),
        });
    }
    super::media::read_beside(&store, &so, &start_from, &newer, &mut inputs).await;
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
                .map(|s| Some(host_inputs::rtc_state(&ngfxe_host::rtc::advanced(&s, now))))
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
    // the folder: its options, its record of the image, the launcher's memory. Options refused here are refused with the
    // phone's state: said once, by the phone (`Phone::look_kept`)
    w.borrow_mut().services.refusals = crate::refusals::Refusals::default();
    if let Err(e) = store.write(&dir.options_path(), o.to_toml().as_bytes()).await {
        let why = plain(&dir.options_path(), &e);
        w.borrow_mut().services.refusals.file(why);
    }
    if !is_phone && o.keep_state {
        let _ = store.write(&dir.stamp_path(), img.stamp().to_toml().as_bytes()).await;
    }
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
    use_keymap(w, text, Some(&face.name_refs()));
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
        plugs: l.plugs.clone(),
        sensors: l.sensors.clone(),
        takes,
        sounds_kept: o.sounds_kept_at(KEEP_SOUNDS_WEB),
        buzzer: o.buzzer,
        ota: kept_suites(&store, &dir).await,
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
        // a new phone, a new relay socket
        wb.services.relay.close();
        Phone::open(launch, &mut wb.services)
    };
    match opened {
        Ok(mut p) => {
            // this computer's camera and microphone asked for on demand: the phone's use of them watched
            p.watch_uses(o.asks());
            // its kept die, whole from the phone's first moment, open for its changed blocks, and its journal; the
            // machine runs only after (`schedule`, below)
            let mut keep_later = false;
            if o.keep_state {
                // a session started from the kept die, restoring nothing, holds what the file holds
                let as_kept = from_kept_die && snap.is_none();
                let with = p.kept_with(now_unix());
                let opened = Box::pin(open_kept(&store, &dir, &p.kept_medium(), &with, as_kept, journal)).await;
                match opened {
                    Ok(Some(k)) => w.borrow_mut().services.keep = Some(k),
                    // a phone with no medium the session can read keeps none
                    Ok(None) => {}
                    // said once, and marked while it lasts; tried again now and then (`keep_later`)
                    Err(e) => {
                        let why = plain("the kept state", &e);
                        notice(w, Notice::error(not_kept(&why)));
                        p.keep_off(&why);
                        keep_later = true;
                    }
                }
            }
            // its kept state is written under its machine's behaviour from now on (`crate::kept`)
            if o.keep_state {
                let _ = store
                    .write(
                        &format!("{}/{}", dir.path, kept::FILE),
                        kept::text(p.behaviour()).as_bytes(),
                    )
                    .await;
            }
            // when it was last started: its record, made without a name (named from its firmware) for a phone without
            // one
            if is_phone {
                let record = record_of(&store, &dir).await;
                let r = ngfxe_app_shell::phones::started(record, &img, now_unix());
                let _ = write_record(&store, &dir, &r).await;
            }
            // taken over by another tab while it was opening: stopped before it runs, its files let go
            if w.borrow().owned.as_ref().is_some_and(owner::Owned::stolen) {
                let kept = w.borrow_mut().services.keep.take();
                if let Some(k) = kept {
                    k.die.close();
                    for f in k.journal.iter().flatten() {
                        f.close();
                    }
                }
                {
                    let mut wb = w.borrow_mut();
                    wb.opening = None;
                    wb.pending.clear();
                }
                refuse(w, vec![TAKEN.to_owned()]);
                return;
            }
            let (pending, camera, mic) = {
                let mut wb = w.borrow_mut();
                let mut p = p;
                p.audio_queue(wb.audio_queue);
                p.trace_ports_logged(wb.trace_ports);
                wb.phone = Some(p);
                wb.phones = wb.phones.wrapping_add(1);
                wb.opening = None;
                (
                    core::mem::take(&mut wb.pending),
                    wb.live_camera.clone(),
                    wb.services.mic.as_ref().map(|m| m.name.clone()),
                )
            };
            // the page's live sources, attached before: the new phone sees and hears them from its start
            if camera.is_some() {
                crate::web::to_phone(w, Live::Camera(camera));
            }
            if mic.is_some() {
                crate::web::to_phone(w, Live::Mic(mic));
            }
            for c in pending {
                crate::web::phone_command(w, c);
            }
            crate::web::phone_files::reopened(w);
            kick_keeper(w);
            schedule(w);
            if keep_later {
                let w2 = Rc::clone(w);
                wasm_bindgen_futures::spawn_local(async move {
                    keep_later_on(&w2, dir).await;
                });
            }
        }
        Err(lines) => {
            {
                let mut wb = w.borrow_mut();
                wb.opening = None;
                wb.pending.clear();
            }
            kick_keeper(w);
            refuse(w, lines);
        }
    }
}

/// The running phone's kept files (`dir`'s die, and in OPFS its journal), open for the die's changing blocks
/// (`crate::web::host`'s `persist`: committed through the journal first, with the SIM card and the clock, then written in
/// place, so the folder holds the last state kept or the new one, never a mix: `ngfxe_app_shell::journal`). The die is
/// first written whole and at once (`Store::write`: a temporary moved over it) as the phone's medium is now (`medium`),
/// with the files of that moment (`with`), unless the folder already holds them (`as_kept`: the session started from it
/// and restored nothing), so the folder never holds a truncated die or a mix of two moments (a restored snapshot).
/// Invariant: a kept die is never left empty to be filled at the first save; a page closed in its first seconds would leave
/// a phone that cannot start again. `held`: what the folder's journal still holds ([`settle`]); it goes on from there. A
/// file another context holds (a tab that ran the phone, ending) is waited for a moment ([`owner::WAIT_MS`]). `Ok(None)`: a
/// phone with no medium keeps none.
///
/// # Errors
/// Why they cannot be written or opened (the storage refusing them): the phone runs, its state not kept, and the folder
/// holds the state before, whole.
async fn open_kept(
    store: &Store,
    dir: &PhoneDir,
    medium: &[u8],
    with: &[(String, Vec<u8>)],
    as_kept: bool,
    held: Option<Recovered>,
) -> Result<Option<Kept>, String> {
    // a phone with no medium the session can read keeps none (never an empty file)
    if medium.is_empty() {
        return Ok(None);
    }
    let die = dir.die();
    let die = die.as_str();
    // a die another context still holds (its tab ending) let go first: written whole over it then
    if !as_kept
        && store.exists(die).await
        && let Some(f) = store.open_existing_waiting(die, owner::WAIT_MS).await
    {
        f.close();
    }
    // IndexedDB puts die and files in one transaction: no journal
    if store.is_idb() {
        if !as_kept {
            let mut all: Vec<(&str, &[u8])> = vec![(die, medium)];
            all.extend(with.iter().map(|(p, b)| (p.as_str(), b.as_slice())));
            store.put_together(&all).await?;
        }
        let f = open_die(store, die, medium.len()).await?;
        return Ok(Some(Kept {
            die: f,
            journal: None,
            state: Journal::new(),
            given: VecDeque::new(),
        }));
    }
    let journal = open_journal(store, dir, held.is_none()).await?;
    let close = |f: &[SyncFile; 2]| f.iter().for_each(SyncFile::close);
    let mut state = held.map_or_else(Journal::new, Journal::resumed);
    if !as_kept {
        // the files first, in a record for this die alone: they are the folder's from the moment the die is
        let rel = |p: &str| {
            p.strip_prefix(&dir.path)
                .unwrap_or(p)
                .trim_start_matches('/')
                .to_owned()
        };
        let with = with.iter().map(|(p, b)| (rel(p), b.clone())).collect();
        let begun = state.begin([&journal[0], &journal[1]], medium, with);
        let written = match begun {
            Ok(()) => store.write(die, medium).await,
            Err(e) => Err(e),
        };
        if let Err(e) = written {
            close(&journal);
            return Err(e);
        }
    }
    match open_die(store, die, medium.len()).await {
        Ok(f) => Ok(Some(Kept {
            die: f,
            journal: Some(journal),
            state,
            given: VecDeque::new(),
        })),
        Err(e) => {
            close(&journal);
            Err(e)
        }
    }
}

/// The kept die at `die`, open, of `len` bytes.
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

/// A phone whose keep did not open at start, its keep retried now and then while it runs: once it opens (the storage
/// recovered), the state is kept from then on (its die written whole as the phone's memory is then; reported once, the
/// bar's mark gone). Ends with the phone.
async fn keep_later_on(w: &Shared, dir: PhoneDir) {
    let Some(store) = store_of(w) else { return };
    loop {
        sleep_ms(KEEP_AGAIN_MS).await;
        // what the folder's journal may still hold goes first
        let Ok(held) = settle(&store, &dir, 0.0).await else {
            continue;
        };
        let (medium, with) = {
            let wb = w.borrow();
            match wb.phone.as_ref() {
                Some(p) if p.dir() == dir.path && p.keep_wanted() => {
                    (p.kept_medium().into_owned(), p.kept_with(now_unix()))
                }
                _ => return,
            }
        };
        let Ok(Some(k)) = Box::pin(open_kept(&store, &dir, &medium, &with, false, held)).await else {
            continue;
        };
        // still the same phone, still unkept: kept from now on; else let go
        let still = w
            .borrow()
            .phone
            .as_ref()
            .is_some_and(|p| p.dir() == dir.path && p.keep_wanted());
        if !still {
            k.die.close();
            if let Some(j) = &k.journal {
                for f in j {
                    f.close();
                }
            }
            return;
        }
        w.borrow_mut().services.keep = Some(k);
        let _ = crate::web::with_phone(w, |p, host| p.keep_on(host, medium));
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
    let (mut keep, had, dir, told) = {
        let mut wb = w.borrow_mut();
        let dir = wb.phone.as_ref().map(|p| PhoneDir {
            path: p.dir().to_owned(),
        });
        let told = wb.phone.as_ref().is_some_and(|p| p.unkept_since().is_some());
        let had = wb.phone.take().is_some();
        wb.running_board = None;
        // its own connections end with it
        wb.services.relay.close();
        (wb.services.keep.take(), had, dir, told)
    };
    if let Some(k) = &keep {
        k.die.close();
        for f in k.journal.iter().flatten() {
            f.close();
        }
    }
    // taken over: nothing more is written into the folder, its journal the new owner's
    if taken {
        keep = None;
    }
    let owned = w.borrow_mut().owned.take();
    w.borrow_mut().appends_forced = true;
    kick_keeper(w);
    display_blank(w, None);
    let w2 = Rc::clone(w);
    wasm_bindgen_futures::spawn_local(async move {
        if let (Some(k), Some(dir), Some(store)) = (keep, dir, store_of(&w2)) {
            let_go(&w2, k, &dir, &store, told).await;
        }
        // the phone's lock let go, its files closed and whole first
        if let Some(o) = owned {
            o.release();
        }
        if had {
            // the library once the phone's files are written (a snapshot or screenshot just taken, the session's last
            // lines): the page then reports the phone closed, since a page reloaded earlier would lose what the keeper
            // had not written
            keeper_caught_up(&w2).await;
            refresh(&w2).await;
        }
    });
}

/// How long a closed phone's last state waits for IndexedDB's answer, in looks of 50 ms.
const ANSWER_LOOKS: u32 = 200;

/// A closed phone's kept files let go: in IndexedDB once the browser has answered for its last state (a refusal said
/// unless the person was `told` already), in OPFS once its card and its clock are in their own files. A die that took every
/// record then holds the state, so the journal is released; one behind, or a storage with no room for those files, leaves
/// it for the next opening.
async fn let_go(w: &Shared, mut k: Kept, dir: &PhoneDir, store: &Store, told: bool) {
    if k.journal.is_some() {
        if !k.state.behind() && put_with(store, dir, k.state.with()).await.is_ok() {
            for p in dir.journal() {
                let _ = store.remove(&p).await;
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
            let _ = crate::web::with_phone(w, |p, host| p.load(&path, b, host));
            schedule(w);
        }
        _ => notice(w, Notice::error(format!("Snapshot not loaded: {path}: cannot read it"))),
    }
}
