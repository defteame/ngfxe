// SPDX-License-Identifier: MPL-2.0

//! A phone started from its kept state, a snapshot or its image, and released. The plan is both hosts'
//! (`ngfxe_app_shell::launch`: the session's options, the snapshot a restart takes and the die it restores onto, the
//! replay folders kept; `ngfxe_hostlink::frontend::inputs`: what a file's bytes are to the session); here this
//! storage's files are read and written, the links' WebSockets made, and the session opened.

use std::rc::Rc;

use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::folder::{REPLAY_LOG, START_DIE};
use ngfxe_app_model::options::{KEEP_SOUNDS_WEB, PhoneOptions};
use ngfxe_app_proto::library::RestartFrom;
use ngfxe_app_proto::protocol::{DspMode, Event};
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::ImageSource;
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::inputs::InputError;
use ngfxe_emu_session::snapshot;
use ngfxe_hostlink::frontend::inputs as host_inputs;
use ngfxe_hostlink::web::{WsEndpoint, url};

use super::config::{save_recent, use_keymap};
use super::scan::{refresh, row, settle};
use super::{keeper_caught_up, now_unix, sleep_ms, store_of};
use crate::driver::{KeptSuite, Launch, Live, Phone};
use crate::dsp;
use crate::web::host::Kept;
use crate::web::owner;
use crate::web::{Shared, answer, display_blank, failed, kick_keeper, notice, schedule};
use ngfxe_app_model::store::layout::PhoneDir;
use ngfxe_app_shell::cards::RowKey;
use ngfxe_app_shell::journal::Journal;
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
async fn snapshot_start(store: &Store, dir: &PhoneDir, snap: &str, image: &str) -> Option<(String, Vec<u8>)> {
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

/// What a phone whose state cannot be kept reports, once, as it runs (`why`: the storage's words). The bar's mark shows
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
    if let Err(why) = settle(&store, &dir, owner::WAIT_MS).await {
        refuse(
            w,
            vec![format!(
                "This phone's kept state cannot be read now ({why}): try again in a moment"
            )],
        );
        return;
    }
    let is_phone = RowKey::parse(key).is_phone();
    let mut o = options.clone();
    // a phone whose die is the only copy of its firmware keeps it (a phone made from an image keeps its memory as its
    // options say)
    if is_phone && img.path.display().to_string() == dir.die() {
        o.keep_state = true;
    }
    // the plan (the options' check, then the image's; the session's options as the image's board can honour them,
    // anything it cannot left out and reported, never refused, the phone's kept options `o` untouched), over what this
    // storage holds: the files the options name, the folder's die
    let camera_ok = o.camera_file.is_empty() || store.exists(&o.camera_file).await;
    let mic_ok = !o.mic_wav() || store.exists(o.mic_file.as_str()).await;
    let img_path = img.path.display().to_string();
    let (die, rtc) = (dir.die(), dir.rtc());
    let kept = kept_die(&store, &die).await;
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
    // LLE mode's DSP translator: on unless the page turned it off (`?xlat=off`: the interpreter alone, diagnostic); the
    // profiles kept for the phone are its warm start (its folder's, its DSP program's from any earlier phone of that
    // program, the one its factory left beside its image), and it is kept again in the first two
    // (`ngfxe_app_shell::dsp`)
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
        inputs.rtc = Some(match store.read(&dir.rtc()).await {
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
    // the folder: its options, its record of the image, the launcher's memory. Options the storage refuses are reported
    // as the keeper's notices are (the file named before the storage's words, which name none when the temporary's
    // write was refused), as the desktop's core reports them at start: a plain error, since a start names no Save's
    // options not kept (a Save's own `remember` does that)
    if let Err(e) = store.write(&dir.options_path(), o.to_toml().as_bytes()).await {
        notice(w, Notice::error(format!("{} NOT written: {e}", dir.options_path())));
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
    // the host links: a WebSocket each to `ngfxe bridge`, listening where the options say
    let base = w.borrow().links.clone();
    let mut endpoints: [Option<WsEndpoint>; 2] = [None, None];
    let mut listening: ngfxe_hostlink::links::Listening = [None, None];
    for (i, (name, spec)) in [("fbus", &so.links.fbus_tcp), ("ir", &so.links.ir_tcp)]
        .into_iter()
        .enumerate()
    {
        let Some(spec) = spec else { continue };
        if base.is_empty() {
            // the hosted site's links are off (its `env.json`'s `links: null`)
            listening[i] = Some(Err(ngfxe_app_model::env::LINKS_OFF.to_owned()));
            continue;
        }
        match WsEndpoint::open(&url(&base, name, spec)) {
            Ok(mut ep) => {
                let mut answer = None;
                for _ in 0..250 {
                    if let Some(a) = ep.answer() {
                        answer = Some(a);
                        break;
                    }
                    sleep_ms(20).await;
                }
                let a = answer.unwrap_or_else(|| Err("the link's server did not answer in 5 s".to_owned()));
                if a.is_ok() {
                    endpoints[i] = Some(ep);
                }
                listening[i] = Some(a);
            }
            Err(e) => listening[i] = Some(Err(e)),
        }
    }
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
        replay: Some(format!("{replay}/{REPLAY_LOG}")),
        snapshots,
        sound: o.sound,
        keep_live,
        xlat_profiles,
        plugs: l.plugs.clone(),
        sensors: l.sensors.clone(),
        takes,
        sounds_kept: o.sounds_kept_at(KEEP_SOUNDS_WEB),
        ota: kept_suites(&store, &dir).await,
    };
    answer(
        w,
        Event::Opened {
            face: Box::new(face.clone()),
            folder: format!("this browser's {}", dir.path),
        },
    );
    display_blank(w, Some((face.lcd_w, face.lcd_h)));
    let opened = {
        let mut wb = w.borrow_mut();
        // a new phone, a new relay socket
        wb.services.relay.close();
        Phone::open(launch, endpoints, listening, &mut wb.services)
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
                match Box::pin(open_kept(&store, &dir, &p.kept_medium(), as_kept)).await {
                    Ok(Some(k)) => w.borrow_mut().services.keep = Some(k),
                    // a phone with no medium the session can read keeps none
                    Ok(None) => {}
                    // said once, and marked while it lasts; tried again now and then (`keep_later`)
                    Err(why) => {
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
/// (`crate::web::host`'s `persist`: committed through the journal first, then written in place, so the folder holds the
/// last state kept or the new one, never a mix: `ngfxe_app_shell::journal`). The die is first written whole and at once
/// (`Store::write`: a temporary moved over it) as the phone's medium is now (`medium`), unless the file already holds
/// it (`as_kept`: the session started from it and restored nothing), so the folder never holds a truncated die or one
/// of another moment (a restored snapshot). Invariant: a kept die is never left empty to be filled at the first save; a
/// page closed in its first seconds would leave a phone that cannot start again. The journal's files are emptied (the
/// opening's [`settle`] wrote what they held). A file another context holds (a tab that ran the phone, ending) is
/// waited for a moment ([`owner::WAIT_MS`]). `Ok(None)`: a phone with no medium keeps none.
///
/// # Errors
/// Why they cannot be written or opened (the storage refusing them): the phone runs, its state not kept.
async fn open_kept(store: &Store, dir: &PhoneDir, medium: &[u8], as_kept: bool) -> Result<Option<Kept>, String> {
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
    let why = if as_kept {
        None
    } else {
        store.write(die, medium).await.err()
    };
    let f = match why {
        None => store.open_existing_waiting(die, owner::WAIT_MS).await,
        Some(_) => None,
    };
    let why = match f {
        Some(f) if f.size().is_ok_and(|n| n == medium.len() as u64) => {
            // IndexedDB puts the die whole, with its clock: no journal
            if f.is_idb() {
                return Ok(Some(Kept {
                    die: f,
                    journal: None,
                    state: Journal::new(),
                }));
            }
            match open_journal(store, dir).await {
                Ok(journal) => {
                    return Ok(Some(Kept {
                        die: f,
                        journal: Some(journal),
                        state: Journal::new(),
                    }));
                }
                Err(e) => {
                    f.close();
                    Some(e)
                }
            }
        }
        Some(f) => {
            f.close();
            why
        }
        None => why,
    };
    Err(why.unwrap_or_else(|| "it does not open, or is not the size of the phone's memory".to_owned()))
}

/// A phone whose keep did not open at start, its keep retried now and then while it runs: once it opens (the storage
/// recovered), the state is kept from then on (its die written whole as the phone's memory is then; reported once, the
/// bar's mark gone). Ends with the phone.
async fn keep_later_on(w: &Shared, dir: PhoneDir) {
    let Some(store) = store_of(w) else { return };
    loop {
        sleep_ms(KEEP_AGAIN_MS).await;
        let medium = {
            let wb = w.borrow();
            match wb.phone.as_ref() {
                Some(p) if p.dir() == dir.path && p.keep_wanted() => p.kept_medium().into_owned(),
                _ => return,
            }
        };
        let Ok(Some(k)) = Box::pin(open_kept(&store, &dir, &medium, false)).await else {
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

/// The journal's two files of `dir`, open and empty (made when missing).
async fn open_journal(store: &Store, dir: &PhoneDir) -> Result<[SyncFile; 2], String> {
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
    let (keep, had, dir) = {
        let mut wb = w.borrow_mut();
        let dir = wb.phone.as_ref().map(|p| PhoneDir {
            path: p.dir().to_owned(),
        });
        let had = wb.phone.take().is_some();
        wb.running_board = None;
        // its own connections end with it
        wb.services.relay.close();
        (wb.services.keep.take(), had, dir)
    };
    if let Some(k) = keep {
        k.die.close();
        if let Some(journal) = k.journal {
            for f in &journal {
                f.close();
            }
            // a die that took every record holds the state, so the journal is released; one behind keeps it for the
            // next opening to write
            if !taken
                && !k.state.behind()
                && let Some(dir) = dir
                && let Some(store) = store_of(w)
            {
                wasm_bindgen_futures::spawn_local(async move {
                    for p in dir.journal() {
                        let _ = store.remove(&p).await;
                    }
                });
            }
        }
    }
    // the phone's lock let go, its files closed first
    let owned = w.borrow_mut().owned.take();
    if let Some(o) = owned {
        o.release();
    }
    w.borrow_mut().appends_forced = true;
    kick_keeper(w);
    display_blank(w, None);
    if had {
        // the library once the phone's files are written (a snapshot or screenshot just taken, the session's last
        // lines): the page then reports the phone closed, since a page reloaded earlier would lose what the keeper had
        // not written
        let w2 = Rc::clone(w);
        wasm_bindgen_futures::spawn_local(async move {
            keeper_caught_up(&w2).await;
            refresh(&w2).await;
        });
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
