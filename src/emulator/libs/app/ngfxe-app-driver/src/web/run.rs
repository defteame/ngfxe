// SPDX-License-Identifier: MPL-2.0

//! The core's loop: a message taken, a request served in its turn, a phone's command, the display, a tick of the
//! running phone, the keeper's files written, a download posted.

use std::rc::Rc;

use js_sys::{Array, Reflect};
use ngfxe_app_model::command::{Notice, PhoneCmd};
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::protocol::{Command, Event, PhoneCommand, envelope};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{OffscreenCanvas, OffscreenCanvasRenderingContext2d};

use super::host::{Display, noted, plain, with_phone};
use super::live::{camera_frame, camera_source, live_camera, live_mic, take_audio_port, to_phone};
use super::probe::probe_tick;
use super::{Core, Extras, Shared, blob_of, notice, owner, post, post_on, post_req};
use super::{Port, library};
use crate::display::{Drawing, Screen};
use crate::driver::{Job, Next};
use ngfxe_app_model::store::layout::{self, PhoneDir};
use ngfxe_app_shell::cards;
use ngfxe_app_shell::web::store::Store;
use ngfxe_app_shell::web::{set_timeout, unref};

/// How soon a stopped phone that finishes what it writes is looked at again while its loop waits, wall microseconds.
const SETTLE_LOOK_US: u64 = 20_000;

/// The longest the loop goes on without a turn that comes by a timer, wall milliseconds. WebKit fires a worker's timers
/// only while no message waits for the worker, and the loop's own next turn always waits as long as a phone starts fast
/// or runs behind real time: the keeper, which waits on timers, would write nothing until then.
const TIMERS_EVERY_MS: f64 = 250.0;

/// A message from the page: an envelope of the typed protocol.
pub(super) fn on_message(w: &Shared, data: &JsValue) {
    if !data.is_object() {
        return;
    }
    let field = |name: &str| Reflect::get(data, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED);
    if let Err(message) = envelope::check_version(field("protocol").as_f64()) {
        post(w, Event::Error { message });
        return;
    }
    let json = js_sys::JSON::stringify(&field("command"))
        .ok()
        .and_then(|s| s.as_string())
        .unwrap_or_default();
    let cmd = match envelope::command_of(&json) {
        Ok(c) => c,
        Err(message) => {
            post(w, Event::Error { message });
            return;
        }
    };
    let files = field("files");
    let x = Extras {
        files: if Array::is_array(&files) {
            Array::from(&files).iter().collect()
        } else {
            Vec::new()
        },
        port: field("port").dyn_into().ok(),
        memory: field("memory").dyn_into().ok(),
        canvas: field("canvas").dyn_into().ok(),
        pixels: field("pixels").dyn_into().ok(),
        req: envelope::request_id(field("req").as_f64()),
    };
    command(w, cmd, x);
}

/// A command of the typed protocol.
pub(super) fn command(w: &Shared, c: Command, x: Extras) {
    match c {
        Command::Phone(pc) => phone_typed(w, &pc),
        Command::Display {
            display: n,
            scale,
            dim,
            margin,
            plain,
            strength,
        } => {
            let how = Drawing::asked(scale, dim, margin, plain, strength);
            display(w, n.unwrap_or_default(), how, x.canvas);
        }
        Command::Audio => match x.port {
            Some(p) => take_audio_port(w, p, x.memory),
            None => notice(w, Notice::error("`audio` came without the worklet's port")),
        },
        Command::CheckKeymap { text } => library::check_keymap(w, &text, x.req),
        Command::SkinCheck { manifest, board } => super::skin_check::check(w, &manifest, board.as_deref(), x.req),
        Command::SkinImportSvg {
            manifest,
            view,
            svg,
            size,
            board,
        } => super::skin_svg::import(w, (&manifest, &view, &svg), size, board.as_deref(), x.req),
        Command::SkinExportSvg { manifest, view, size } => super::skin_svg::export(w, &manifest, &view, size, x.req),
        // the live sources are the phone's, as its keys are: never queued behind a request
        Command::LiveCamera { name } => live_camera(w, name),
        Command::CameraFrame { width, height } => camera_frame(w, width, height, x.pixels),
        Command::LiveMic { name } => live_mic(w, name, x.port),
        Command::CameraCard { lines } => to_phone(w, crate::driver::Live::Card(lines)),
        Command::CameraSource { scene, path } => camera_source(w, &scene, path),
        Command::WatchUses { on } => to_phone(w, crate::driver::Live::WatchUses(on)),
        Command::PreviewCamera { on } => to_phone(w, crate::driver::Live::Preview(on)),
        // the pre-built images are the worker script's (`@ngfxe/core`'s `images`), which answers them before they reach
        // the module: here only when the core was started without it
        Command::ImageOffer { .. } | Command::FetchImage { .. } | Command::CancelImage { .. } => post(
            w,
            Event::Error {
                message: "the pre-made images are served by @ngfxe/core's worker script, not by the core's module"
                    .to_owned(),
            },
        ),
        // content install, personal data, what the phone sent and the headset are the worker script's too (its content
        // layer and the PC's module): the core's module only lends the PC the phone's links, through its handle
        Command::Install { .. }
        | Command::Content { .. }
        | Command::ReadPersonal { .. }
        | Command::StopPersonal
        | Command::DeleteFiles { .. }
        | Command::MakeFolder { .. }
        | Command::StopDelete
        | Command::Synchronise { .. }
        | Command::StopSynchronise
        | Command::ClearReceived { .. }
        | Command::Headset { .. } => post(
            w,
            Event::Error {
                message: "the phone's cable is served by @ngfxe/core's worker script (its content layer and the PC's \
                          own module), not by the core's module"
                    .to_owned(),
            },
        ),
        // a phone's own files are read, saved and exported by the page's files worker (`@ngfxe/core`), which this core
        // hands the phone's flash (`super::phone_files`)
        Command::CloseFiles { key } => super::phone_files::close(w, &key),
        Command::FileBytes { .. }
        | Command::SaveFiles { .. }
        | Command::ExportFiles { .. }
        | Command::CancelFiles { .. } => post(
            w,
            Event::Error {
                message: "a phone's own files are read by @ngfxe/core's files worker, not by the core's module"
                    .to_owned(),
            },
        ),
        // a host's own dialogs, drops, folders, devices and window are the desktop's; this core announces none of their
        // capabilities, so a page asks for none of them here
        Command::Pick { .. }
        | Command::Drop { .. }
        | Command::OpenFolder { .. }
        | Command::SaveSound { .. }
        | Command::SaveText { .. }
        | Command::Devices
        | Command::CloseWindow
        | Command::HoldClose { .. }
        | Command::DropInto { .. } => post(
            w,
            Event::Error {
                message: "a host's own dialogs, folders, devices and window are the desktop app's: the browser's \
                          page has its own pickers and camera"
                    .to_owned(),
            },
        ),
        // the web's DSP choice is the page's own (its worker's module), and so is its sound's queue (its worklet's);
        // the driver's model ring takes it beside the worklet
        Command::Dsp { .. } => {}
        Command::AudioQueue { ms, floor_ms, adaptive } => {
            let mut wb = w.borrow_mut();
            let floor = floor_ms.unwrap_or(ngfxe_app_proto::protocol::sound_ring::KEY_FLOOR_MS);
            let adaptive = adaptive.unwrap_or(false);
            wb.audio_queue = ms;
            wb.audio_floor = floor;
            wb.audio_adaptive = adaptive;
            if let Some(p) = wb.phone.as_mut() {
                p.audio_queue(ms);
                p.audio_floor(floor);
                p.audio_adaptive(adaptive);
            }
        }
        // the page's network, or the page shown again: the way to the gateway waits for it, or tries again at once
        Command::Online { online } => {
            let g = Rc::clone(&w.borrow().services.gateway);
            super::internet::online(&g, online);
        }
        other => {
            // the page shows the phone from here on: a key pressed now is that phone's
            if matches!(other, Command::Open { .. }) {
                w.borrow_mut().early.get_or_insert_default();
            }
            w.borrow_mut().requests.push_back((other, x));
            serve_requests(w);
        }
    }
}

/// A phone command of the typed protocol: the driver's command for it on the running (or opening) phone's face.
fn phone_typed(w: &Shared, pc: &PhoneCommand) {
    let face = if for_the_next(w, pc) {
        None
    } else {
        let wb = w.borrow();
        wb.phone
            .as_ref()
            .map(|p| p.face().clone())
            .or_else(|| wb.opening.clone())
    };
    let Some(face) = face else {
        if let Some(early) = w.borrow_mut().early.as_mut() {
            early.push(pc.clone());
            return;
        }
        // keys with no phone go nowhere, as a window's keys do
        if !matches!(
            pc,
            PhoneCommand::Key { .. } | PhoneCommand::FocusLost | PhoneCommand::Press { .. }
        ) {
            notice(w, Notice::error("No phone is running"));
        }
        return;
    };
    let name = match pc {
        PhoneCommand::SaveSnapshot { name } => name.clone(),
        _ => None,
    };
    match pc.to_cmd(&face) {
        Ok(c) => phone_command_named(w, c, name),
        Err(why) => notice(w, Notice::error(why)),
    }
}

/// Whether the page asks this of the phone whose start waits until the one before it has finished what it writes, as on
/// a restart. That the state is written it asks of the one before.
fn for_the_next(w: &Shared, pc: &PhoneCommand) -> bool {
    w.borrow().early.is_some() && settling(w) && !matches!(pc, PhoneCommand::Persist)
}

/// The phone that opens has this face: what the page asked of it before that waits with what it asks until it runs.
pub(super) fn opens_as(w: &Shared, face: Face) {
    w.borrow_mut().opening = Some(face);
    let early = w.borrow_mut().early.take();
    for pc in early.into_iter().flatten() {
        phone_typed(w, &pc);
    }
}

/// A command for the running phone: applied now (queued while it opens); a snapshot to load is read first. A phone that
/// was stopped and still finishes what it writes takes none but the page's that asks for its state, as it goes away.
pub(super) fn phone_command(w: &Shared, cmd: PhoneCmd) {
    phone_command_named(w, cmd, None);
}

/// [`phone_command`], with the name the person gave the snapshot it saves.
pub(super) fn phone_command_named(w: &Shared, cmd: PhoneCmd, name: Option<String>) {
    if w.borrow().opening.is_some() {
        w.borrow_mut().pending.push((cmd, name));
        return;
    }
    if settling(w) && !matches!(cmd, PhoneCmd::Persist) {
        return;
    }
    // a snapshot's name, kept beside it once it is written
    if matches!(cmd, PhoneCmd::SaveSnapshot) {
        let _ = with_phone(w, |p, _| p.name_next_snapshot(name));
    }
    match cmd {
        PhoneCmd::LoadSnapshot(path) => {
            let w2 = Rc::clone(w);
            wasm_bindgen_futures::spawn_local(async move {
                library::load_snapshot(&w2, path).await;
            });
        }
        // at once, or once the phone has finished what it writes: the loop runs it on until then ([`tick`]), and the
        // requests wait ([`serve_requests`])
        PhoneCmd::Close => {
            if with_phone(w, |p, host| p.settle_begin(host)) == Some(true) {
                schedule(w);
            } else {
                close(w);
            }
        }
        c => {
            // what a person leaves is written at once: the appends' batch flushed at a pause, a snapshot, or a
            // requested persist (the page sends it when hidden or leaving)
            if matches!(c, PhoneCmd::Persist | PhoneCmd::Pause(true) | PhoneCmd::SaveSnapshot) {
                w.borrow_mut().appends_forced = true;
            }
            let _ = with_phone(w, |p, host| p.command(c, host));
            schedule(w);
        }
    }
}

/// Whether the running phone was stopped and finishes what it writes ([`crate::driver::Phone::settle_begin`]).
fn settling(w: &Shared) -> bool {
    w.borrow().phone.as_ref().is_some_and(crate::driver::Phone::settling)
}

/// The running phone closed.
fn close(w: &Shared) {
    w.borrow_mut().appends_forced = true;
    let _ = with_phone(w, |p, host| p.close(host));
    library::closed(w);
}

/// Display `n` (the typed protocol's `display`): a canvas the page transferred, or another drawing for the one held.
pub(super) fn display(w: &Shared, n: u8, how: Drawing, canvas: Option<OffscreenCanvas>) {
    if let Some(canvas) = canvas {
        let ctx = match canvas.get_context("2d") {
            Ok(Some(c)) => c.dyn_into::<OffscreenCanvasRenderingContext2d>(),
            _ => {
                notice(w, Notice::error("The display's canvas gives no 2D context"));
                return;
            }
        };
        let Ok(ctx) = ctx else {
            notice(w, Notice::error("The display's canvas gives no 2D context"));
            return;
        };
        ctx.set_image_smoothing_enabled(false);
        let mut screen = Screen::new(how);
        let face = {
            let wb = w.borrow();
            wb.phone
                .as_ref()
                .map(|p| p.face().clone())
                .or_else(|| wb.opening.clone())
        };
        if let Some(face) = face {
            screen.opening(&face, n);
        }
        let d = Display {
            canvas,
            ctx,
            screen,
            told: None,
        };
        w.borrow_mut().services.displays.insert(n, d);
        // the running phone's picture and light now, not at its next change
        let _ = with_phone(w, |p, host| p.refresh(host));
    } else if let Some(d) = w.borrow_mut().services.displays.get_mut(&n) {
        d.screen.set(how);
    } else {
        notice(w, Notice::error("No display: its first `display` carries the canvas"));
        return;
    }
    let port = w.borrow().services.port.clone();
    if let Some(d) = w.borrow_mut().services.displays.get_mut(&n) {
        d.redraw(n, &port);
        if d.told.is_none() {
            let (width, height) = d.screen.size();
            let scale = d.screen.scale();
            d.told = Some((width, height, scale));
            let e = Event::Display {
                display: n,
                width,
                height,
                scale,
            };
            post_on(&port, &e, None);
        }
    }
}

/// The displays show a phone of this face opening, each screen blank at its size, or none.
pub(super) fn display_blank(w: &Shared, face: Option<&Face>) {
    let port = w.borrow().services.port.clone();
    for (n, d) in &mut w.borrow_mut().services.displays {
        match face {
            Some(face) if face.lcd_w > 0 && face.lcd_h > 0 => {
                d.screen.opening(face, *n);
                d.redraw(*n, &port);
            }
            _ => d
                .ctx
                .clear_rect(0.0, 0.0, f64::from(d.canvas.width()), f64::from(d.canvas.height())),
        }
    }
}

/// Starts the request queue unless it runs: each request in its turn, the storage's work awaited. None begins while a
/// stopped phone finishes what it writes: a start, a deletion or an export of it comes after its last file
/// ([`library::closed`]).
pub(super) fn serve_requests(w: &Shared) {
    {
        let mut wb = w.borrow_mut();
        if wb.services.busy || wb.requests.is_empty() {
            return;
        }
        wb.services.busy = true;
    }
    let w2 = Rc::clone(w);
    wasm_bindgen_futures::spawn_local(async move {
        while !settling(&w2) {
            let next = w2.borrow_mut().requests.pop_front();
            let Some((msg, extras)) = next else { break };
            // the request's answers go with its id while it is served
            w2.borrow_mut().serving = extras.req;
            library::request(&w2, msg, extras).await;
            w2.borrow_mut().serving = None;
        }
        w2.borrow_mut().services.busy = false;
    });
}

/// Runs the loop again soon (a `MessageChannel` round trip, its ends alternating), unless already scheduled.
pub(super) fn schedule(w: &Shared) {
    let mut wb = w.borrow_mut();
    if wb.scheduled {
        return;
    }
    wb.scheduled = true;
    wb.tick_first = !wb.tick_first;
    let port = if wb.tick_first {
        &wb.tick_ports.0
    } else {
        &wb.tick_ports.1
    };
    let _ = port.post_message(&JsValue::NULL);
}

/// One turn of the loop: a slice of the probe, or the phone's slices (one, or several back to back while it runs behind
/// real time), then a yield, a sleep, or nothing. A yield costs (`[C]`: ~0.4 ms in Chrome, 2.4–3.0 ms in Firefox, after
/// every 4 ms slice), so while the phone is behind, a turn runs its slices on for as long as the driver says
/// ([`crate::driver::Phone::turn_us`]) and takes the page's keys and commands at its end, still between two slices. A
/// phone ahead of real time sleeps, one that never is has a turn by a timer now and then ([`TIMERS_EVERY_MS`]), and a
/// slice that waits on the loop (a link pumped, a request's storage, the translator's makings) is never run on
/// ([`crate::driver::Phone::may_run_on`]).
pub(super) fn tick(w: &Shared) {
    w.borrow_mut().scheduled = false;
    if w.borrow().probe.is_some() {
        probe_tick(w);
        return;
    }
    let turn = w.borrow().services.perf.now();
    let mut next;
    loop {
        let on;
        (next, on) = with_phone(w, |p, host| {
            let next = p.step(host);
            let on = (next == Next::Yield && p.may_run_on(host)).then(|| p.turn_us() as f64 / 1_000.0);
            (next, on)
        })
        .unwrap_or((Next::Wait, None));
        let more = on.is_some_and(|ms| {
            let wb = w.borrow();
            !wb.scheduled && !wb.services.busy && wb.requests.is_empty() && wb.services.perf.now() - turn < ms
        });
        if !more {
            break;
        }
        let _ = with_phone(w, |p, _| p.run_on());
    }
    if settling(w) {
        if with_phone(w, |p, host| p.settled(host)) == Some(true) {
            close(w);
            return;
        }
        // one that waits is looked at again soon: its time to finish is the wall's
        if matches!(next, Next::Wait) {
            next = Next::Sleep(SETTLE_LOOK_US);
        }
    }
    let ms = match next {
        // the timers that are due fire before this turn's
        Next::Yield if turn - w.borrow().timer_at >= TIMERS_EVERY_MS => 0,
        Next::Yield => {
            schedule(w);
            return;
        }
        Next::Sleep(us) => i32::try_from(us.div_ceil(1_000).max(1)).unwrap_or(i32::MAX),
        Next::Wait => return,
    };
    let mut wb = w.borrow_mut();
    if wb.scheduled {
        return;
    }
    if let Some(f) = wb.tick_fn.clone() {
        unref(&set_timeout(&f, ms));
        wb.scheduled = true;
        wb.timer_at = wb.services.perf.now();
    }
}

/// The keeper's next batch, begun if it is due: the mark it ends at ([`crate::keeper::Queue::caught_up`]), or how long
/// until it is, in milliseconds. Appends are batched at their storage's pace, unless a whole file or a flush is waiting,
/// or no phone runs ([`crate::keeper::keeper_due`]).
fn batch(wb: &mut Core) -> Result<u64, f64> {
    let every = crate::keeper::append_every_ms(wb.store.as_ref().is_some_and(Store::is_idb));
    let now = wb.services.perf.now();
    let forced = wb.appends_forced || wb.phone.is_none();
    if !crate::keeper::keeper_due(wb.services.jobs.iter(), now, wb.appends_at, every, forced) {
        return Err((wb.appends_at + every - now).clamp(1.0, every));
    }
    wb.appends_forced = false;
    if wb.services.jobs.iter().any(Job::appends) {
        wb.appends_at = now;
    }
    Ok(wb.services.jobs.given())
}

/// Kicks the keeper: the phone's files written one job after another, in order, the appends to a file queued since
/// merged into one ([`crate::keeper::Queue::take`]).
pub(super) fn kick_keeper(w: &Shared) {
    let mut mark = {
        let mut wb = w.borrow_mut();
        if wb.keeping || wb.services.jobs.is_empty() || wb.store.is_none() {
            return;
        }
        match batch(&mut wb) {
            Ok(mark) => {
                wb.keeping = true;
                mark
            }
            // a held batch is kicked again when it is due, so no append waits on a slice that may never come (a phone
            // closed, paused)
            Err(left) => {
                if !wb.appends_timer {
                    wb.appends_timer = true;
                    let w2 = Rc::clone(w);
                    wasm_bindgen_futures::spawn_local(async move {
                        library::sleep_ms(left.ceil() as i32).await;
                        w2.borrow_mut().appends_timer = false;
                        kick_keeper(&w2);
                    });
                }
                return;
            }
        }
    };
    let w2 = Rc::clone(w);
    wasm_bindgen_futures::spawn_local(async move {
        // the folder the next file is for, held until the queue is through or goes on with another's: a tab that takes
        // the phone over starts it once what is on its way is written, and what waits is dropped (`library::taken_over`)
        let mut held: Option<(PhoneDir, Rc<owner::Owned>)> = None;
        loop {
            // through with the batch: what was given meanwhile is the next one
            {
                let mut wb = w2.borrow_mut();
                if wb.services.jobs.caught_up(mark) {
                    let Ok(next) = batch(&mut wb) else { break };
                    mark = next;
                }
            }
            let next = {
                let wb = w2.borrow();
                let next = wb.services.jobs.iter().next();
                next.map(|j| j.path().or(wb.replay_path.as_deref()).and_then(PhoneDir::holding))
            };
            let Some(dir) = next else { break };
            if dir.as_ref() != held.as_ref().map(|(d, _)| d) {
                held = None;
                if let Some(d) = dir {
                    // never given up: a snapshot may wait
                    let Some(own) = owner::hold(&w2, &d, f64::INFINITY).await else {
                        continue;
                    };
                    held = Some((d, own));
                    // the queue may have been dropped meanwhile
                    continue;
                }
            }
            let (next, hashes, store) = {
                let mut wb = w2.borrow_mut();
                let next = wb.services.jobs.take();
                (next, wb.services.hashes_due(), wb.store.clone())
            };
            let Some((job, n)) = next else { break };
            // a phone taken over as it closed here: its files are the other tab's, but for the person's snapshot
            let gone = held.as_ref().is_some_and(|(d, _)| owner::taken(&w2, d));
            if gone && !matches!(job, Job::Snapshot { .. }) {
                let mut wb = w2.borrow_mut();
                wb.jobs_done += n;
                wb.services.jobs.done();
                continue;
            }
            let Some(store) = store else {
                let mut wb = w2.borrow_mut();
                wb.jobs_done += n;
                wb.services.jobs.done();
                break;
            };
            // what is refused is the phone's to say, once for all its files (`Phone::look_kept`); the person's snapshot
            // is answered here
            match job {
                Job::Write { path, bytes } => {
                    let r = store.write(&path, &bytes).await;
                    let refused = r.err();
                    // a state may wait for it
                    if !Box::pin(super::host::disk_written(&w2, &store, &path, refused.as_deref())).await {
                        match refused {
                            None => super::host::end_open(&w2, &store, &path).await,
                            Some(e) => {
                                w2.borrow_mut().services.beside_lost |= beside_die(&path);
                                file_refused(&w2, &path, &e);
                            }
                        }
                    }
                }
                // a cache's file: one refused is no loss, noted in the console alone
                Job::Cache { path, bytes } => {
                    if let Err(e) = store.write(&path, &bytes).await {
                        noted(&path, &e);
                    }
                }
                Job::Add { path, add } => match store.add(&path, (add.at, add.after), &add.bytes).await {
                    Ok(()) => super::host::end_open(&w2, &store, &path).await,
                    Err(e) => {
                        w2.borrow_mut().services.beside_lost = true;
                        file_refused(&w2, &path, &e);
                    }
                },
                Job::Log { path, lines } => Box::pin(kept_lines(&w2, &store, &path, &lines)).await,
                Job::ReplayOpen { path, header } => match store.write(&path, &header).await {
                    Ok(()) => w2.borrow_mut().replay_path = Some(path),
                    Err(e) => {
                        w2.borrow_mut().replay_path = None;
                        file_refused(&w2, &path, &e);
                    }
                },
                Job::Replay(bytes) => {
                    let path = w2.borrow().replay_path.clone();
                    if let Some(p) = path
                        && let Err(e) = match super::host::hashed(bytes, hashes).await {
                            Ok(bytes) => store.append(&p, &bytes).await,
                            Err(e) => Err(e),
                        }
                    {
                        // it ends here: records after a gap would replay another run
                        w2.borrow_mut().replay_path = None;
                        file_refused(&w2, &p, &e);
                    }
                }
                // made a record as it was given (`Host::job`)
                Job::Supplied { .. } => {}
                // a file let go (an old sound kept whole): one that stays is no loss, and not said
                Job::Remove { path } => {
                    let _ = store.remove(&path).await;
                }
                Job::Snapshot { path, bytes, name } => {
                    Box::pin(kept_snapshot(&w2, &store, &path, &bytes, name)).await;
                }
                Job::Capture { path, bytes } => Box::pin(kept_capture(&w2, &store, &path, &bytes)).await,
            }
            let mut wb = w2.borrow_mut();
            wb.jobs_done += n;
            wb.services.jobs.done();
        }
        w2.borrow_mut().keeping = false;
        // appends given meanwhile wait for their time
        kick_keeper(&w2);
    });
}

/// Whether the file `path` lies beside a phone's die: what was refused of it is given again.
fn beside_die(path: &str) -> bool {
    ngfxe_app_model::folder::beside_die(layout::name_of(path))
}

/// A file of the running phone's that is not tried again was refused for `raw`.
fn file_refused(w: &Shared, path: &str, raw: &str) {
    let why = plain(path, raw);
    w.borrow_mut().services.refusals.file(why);
}

/// A log's lines written by the keeper, after what it says of those that were refused before them; lines refused are
/// counted, and the first refusal is noted in the console.
async fn kept_lines(w: &Shared, store: &Store, path: &str, lines: &[String]) {
    let (mut text, missing) = w.borrow_mut().services.refusals.gap(path);
    for l in lines {
        text.push_str(l);
        text.push('\n');
    }
    let r = if text.is_empty() {
        Ok(())
    } else {
        store.append(path, text.as_bytes()).await
    };
    let lost = missing + lines.len() as u64;
    let raw = r.as_ref().err().cloned();
    let r = r.map_err(|e| crate::refusals::browser(&e).to_owned());
    let new = w.borrow_mut().services.refusals.log(path, lost, r);
    if let Some(raw) = raw.filter(|_| new) {
        noted(path, &raw);
    }
}

/// The person's snapshot written by the keeper: the file, then its name; "Snapshot saved" said only once the file is
/// in storage, or why it is not. Either way the phone's snapshots go to the page again, listed from storage once the
/// keeper has written what it was given (`phones::snapshots`), so a saved snapshot is always in the list that follows.
/// The phone is named by its folder, not as the running one: it may be stopped by then.
async fn kept_snapshot(w: &Shared, store: &Store, path: &str, bytes: &[u8], name: Option<String>) {
    match store.write(path, bytes).await {
        Ok(()) => {
            if let Some(n) = name {
                let file = ngfxe_app_model::folder::snapshot_name_file(path);
                if let Err(e) = store.write(&file, n.as_bytes()).await {
                    let why = plain(&file, &e);
                    notice(w, Notice::error(format!("The snapshot's name was not kept: {why}")));
                }
            }
            notice(w, Notice::info("Snapshot saved"));
        }
        Err(e) => {
            // *Load the last snapshot* does not look for it
            let _ = with_phone(w, |p, _| p.forget_snapshot(path));
            let why = plain(path, &e);
            // its download was posted as it was taken: the page shows this in that one's place
            notice(w, Notice::error(crate::refusals::only_downloaded(&why)));
        }
    }
    list_again(w, path);
}

/// The capture from before a failure written by the keeper; once it is in storage the oldest go (`phones::captured`).
/// The phone's snapshots go to the page again, as [`kept_snapshot`]'s do.
async fn kept_capture(w: &Shared, store: &Store, path: &str, bytes: &[u8]) {
    match store.write(path, bytes).await {
        Ok(()) => super::phones::captured(w, store, path).await,
        Err(e) => file_refused(w, path, &e),
    }
    list_again(w, path);
}

/// The snapshots of the phone whose snapshot `path` is go to the page again, in their turn.
fn list_again(w: &Shared, path: &str) {
    let key = cards::phone_key(super::phones::folder_holding(path).slug());
    w.borrow_mut()
        .requests
        .push_back((Command::Snapshots { key }, Extras::default()));
    serve_requests(w);
}

/// A download's media type by its name: a screenshot's PNG, a zip, else bytes (a snapshot).
pub(super) fn media_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e) {
        Some("png") => "image/png",
        Some("zip") => "application/zip",
        _ => "application/octet-stream",
    }
}

/// A file for the person as a download, unless the browser makes no file of the bytes: whether it was posted (if not,
/// the caller reports it in its own words: a waiting page, *Export phone instance*, *Export flash image…*).
pub(super) fn try_download(w: &Shared, name: &str, bytes: &[u8], kind: &str) -> bool {
    let Some(b) = blob_of(bytes, kind) else {
        return false;
    };
    let (port, req) = {
        let wb = w.borrow();
        (wb.services.port.clone(), wb.serving)
    };
    post_req(&port, &Event::Download { name: name.to_owned() }, Some(&b), req);
    true
}

/// [`try_download`] of several files answering one request (*Export flash image…*'s image and the NAND beside it), in
/// order: every file is made first and [`whole`], then each posted, so none is handed over unless all are. Else the name
/// of the first the browser makes no file of (the caller reports it in its own words).
pub(super) async fn try_downloads(w: &Shared, files: &[(String, Vec<u8>)], kind: &str) -> Result<(), String> {
    let mut made = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        made.push((name, blob_of(bytes, kind).ok_or_else(|| name.clone())?));
    }
    for (name, b) in &made {
        if !whole(b).await {
            return Err((*name).clone());
        }
    }
    let (port, req) = {
        let wb = w.borrow();
        (wb.services.port.clone(), wb.serving)
    };
    for (name, b) in made {
        post_req(&port, &Event::Download { name: name.clone() }, Some(&b), req);
    }
    Ok(())
}

/// Whether the browser has all of the file `b`: it takes the bytes in after it made the file, and where it finds no room
/// for them the file does not read.
async fn whole(b: &web_sys::Blob) -> bool {
    match b.slice_with_f64((b.size() - 1.0).max(0.0)) {
        Ok(end) => wasm_bindgen_futures::JsFuture::from(end.array_buffer()).await.is_ok(),
        Err(_) => false,
    }
}

/// [`try_download`] of a file whose bytes are `parts`, `Uint8Array`s one after another, once it is [`whole`].
pub(super) async fn try_download_parts(w: &Shared, name: &str, parts: &Array, kind: &str) -> bool {
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(kind);
    let Ok(b) = web_sys::Blob::new_with_u8_array_sequence_and_options(parts, &opts) else {
        return false;
    };
    if !whole(&b).await {
        return false;
    }
    let (port, req) = {
        let wb = w.borrow();
        (wb.services.port.clone(), wb.serving)
    };
    post_req(&port, &Event::Download { name: name.to_owned() }, Some(&b), req);
    true
}

/// A download posted on `port` (a notice when the browser makes no file of the bytes).
pub(super) fn post_download(port: &Port, name: &str, bytes: &[u8], kind: &str) {
    match blob_of(bytes, kind) {
        Some(b) => post_on(port, &Event::Download { name: name.to_owned() }, Some(&b)),
        None => post_on(
            port,
            &Event::Notice(Notice::error(format!(
                "{name}: the browser would not make a file of it"
            ))),
            None,
        ),
    }
}
