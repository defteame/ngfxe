// SPDX-License-Identifier: MPL-2.0

//! The library's side of the web core: the page's requests in their turn ([`request`]), over this browser's storage.
//! What the library lists and says, how a launch is planned and what a phone's operations write are both hosts'
//! (`ngfxe_app_shell`'s `library`, `cards`, `launch`, `phones`, `keys`), and storage reads and writes that need no
//! machine are the shell's too (`ngfxe_app_shell::web`: `library`, `phones`, `skins`); these modules serve the page's
//! requests over it, awaited.

mod config;
mod files;
mod from_memory;
mod kept_images;
mod power;
mod scan;
mod starts;

pub(super) use self::config::check_keymap;
pub(super) use self::files::{Kept, KeptState, kept_state, memory_in};
pub(super) use self::from_memory::{OwnFiles, written};
pub(super) use self::kept_images::{FromImage, sweep_after};
pub(super) use self::power::{closed, keep_again, load_snapshot, starts_duplicated, taken_over};
pub(super) use self::scan::nand_of;
pub(super) use self::scan::{identify, image_folders, image_key, phone_dir, refresh, row};

use std::future::Future;
use std::pin::Pin;
use std::task::Poll;

use ngfxe_app_model::command::PhoneState;
use ngfxe_app_proto::protocol::{Command, Event, ImportFor, ImportReport, SkinDraftOp};

use self::config::{hello, remember, write_config};
use self::files::{export, hash_file, import, remove, reset};
use self::power::power_on;
use super::{Extras, Shared, answer, kick_keeper, post, start_probe};
use crate::keeper_wait::{Look, Wait};
use ngfxe_app_shell::web::clear_timeout;
use ngfxe_app_shell::web::store::Store;

pub(super) fn store_of(w: &Shared) -> Option<Store> {
    w.borrow().store.clone()
}

/// Why a request that needs storage was not served: none is open yet (`hello` opens it), as a request's failure says it
/// ([`super::failed`]).
pub(super) const NO_STORE: &str = "this browser's storage is not open";

/// Seconds since 1970 now (`Date.now()`): the web core's one reading, its host's `unix` too.
pub(super) fn now_unix() -> i64 {
    (js_sys::Date::now() / 1_000.0) as i64
}

/// The browser's time zone now (`Date`'s offset): minutes east of UTC, daylight saving included, and the minutes of
/// daylight saving in it (the offset now less the lesser of 1 January's and 1 July's), as `ngfxe_host::local::zone`
/// reads the system's natively.
pub(super) fn zone() -> (i32, i32) {
    let now = js_sys::Date::new_0();
    let east = |d: &js_sys::Date| -(d.get_timezone_offset() as i32);
    let year = now.get_full_year();
    let jan = js_sys::Date::new_with_year_month_day(year, 0, 1);
    let jul = js_sys::Date::new_with_year_month_day(year, 6, 1);
    let off = east(&now);
    (off, (off - east(&jan).min(east(&jul))).max(0))
}

/// A request from the page, in its turn.
#[allow(
    clippy::large_stack_frames,
    reason = "an async fn's poll frame as an unoptimised build lays it out (each arm's awaits are boxed); a worker's \
              stack is 1 MiB"
)]
pub async fn request(w: &Shared, msg: Command, x: Extras) {
    match msg {
        Command::Hello {
            protocol,
            macos,
            store,
            links,
            internet,
            xlat,
            speed,
            log,
            keep_live_inputs,
        } => {
            // LLE mode's DSP translator, on unless the page turns it off; the node's speed switches as the page set
            // them
            w.borrow_mut().xlat = xlat != Some(false);
            w.borrow_mut().speed = speed;
            // the browser's log keeps the trace transport's port traffic only where the page asks: a host log switch,
            // never the node's
            w.borrow_mut().trace_ports = log.iter().any(|s| s == ngfxe_app_model::flags::TRACE_PORTS);
            // the phones' live media kept beside their replay logs: a log-taking tool's ask alone
            w.borrow_mut().keep_live = keep_live_inputs;
            Box::pin(hello(w, protocol, macos, store, links, internet.unwrap_or_default(), x)).await;
        }
        Command::Refresh => Box::pin(refresh(w)).await,
        Command::Import { purpose, paths } => match purpose {
            ImportFor::Images => Box::pin(import(w, &paths, &x.files)).await,
            ImportFor::Probe => answer(
                w,
                Event::ImportReport(Box::new(ImportReport::notes(vec![
                    "a probe's files travel with the probe: nothing taken in".to_owned(),
                ]))),
            ),
            ImportFor::Skins => {
                let report = Box::pin(super::skins::install(w, &paths, &x.files)).await;
                // the library first: the faces list the new packages by the report's end
                Box::pin(refresh(w)).await;
                answer(w, Event::ImportReport(Box::new(report)));
                Box::pin(super::skins::library(w)).await;
            }
            p => {
                let mut report = ImportReport::default();
                for (i, f) in x.files.iter().enumerate() {
                    let hint = paths.get(i).map_or("", String::as_str);
                    match Box::pin(files::import_one(w, p, f, hint)).await {
                        Ok(note) => report.notes.push(note),
                        Err(l) => report.left_out.push(l),
                    }
                }
                // every import ends with its report
                answer(w, Event::ImportReport(Box::new(report)));
            }
        },
        Command::Remove { key } => remove(w, &key).await,
        Command::Reset { key } => reset(w, &key).await,
        Command::Export { key, without_history } => Box::pin(export(w, &key, !without_history)).await,
        Command::ExportImage { key, name, snapshot } => {
            Box::pin(files::export_image(w, &key, &name, snapshot.as_deref())).await;
        }
        Command::InsertCard { key, from, replace } => {
            Box::pin(media::move_cards(w, &key, Some(from), replace, x.files.first())).await;
        }
        Command::TakeOutCard { key, replace } => Box::pin(media::move_cards(w, &key, None, replace, None)).await,
        Command::SaveCard { key, name } => Box::pin(media::save_card(w, &key, &name)).await,
        Command::CardAdd { .. } | Command::CardFolder { .. } | Command::CardDelete { .. } => {
            super::failed(w, "Memory card: a browser's page changes the card itself");
        }
        Command::ReadCard { key } => Box::pin(media::read_card(w, &key)).await,
        Command::WriteCard { key, digest } => Box::pin(media::write_card(w, &key, &digest, &x.files)).await,
        Command::PickCardFiles => super::failed(w, "Memory card: a browser's page picks the files itself"),
        Command::Open {
            key,
            options,
            from,
            dsp,
            fast,
            left,
        } => {
            // after a failure the page starts the phone again: the failed one is let go first
            if w.borrow()
                .phone
                .as_ref()
                .is_some_and(|p| !matches!(p.state(), PhoneState::Running))
            {
                closed(w);
            }
            Box::pin(power_on(w, &key, options, from, dsp.unwrap_or_default(), (fast, left))).await;
            // what was asked of a phone that did not open is not the next one's
            let mut wb = w.borrow_mut();
            wb.early = None;
            if wb.phone.is_none() {
                wb.pending.clear();
            }
        }
        Command::WriteConfig { name, text } => Box::pin(write_config(w, name, text)).await,
        Command::Probe { request, sliced } => Box::pin(start_probe(w, request, sliced, x.files)).await,
        Command::Hash { path } => hash_file(w, &path).await,
        Command::SkinFile { id, file, draft } => Box::pin(super::skins::picture(w, id, file, draft)).await,
        // the person's skin library (`ngfxe_app_shell::skinedit`, both hosts' rules)
        Command::SkinList => Box::pin(super::skins::library(w)).await,
        Command::SkinExport { package, paths } => Box::pin(super::skins::export(w, &package, &paths, &x.files)).await,
        Command::SkinDuplicate {
            from,
            id,
            title,
            paths,
            replace,
        } => {
            let d = super::skins::Duplicate {
                from: &from,
                id: &id,
                title: &title,
                paths: &paths,
                handles: &x.files,
                replace,
            };
            Box::pin(super::skins::duplicate(w, d)).await;
        }
        Command::SkinRename { package, title } => Box::pin(super::skins::rename(w, &package, &title)).await,
        Command::SkinOpen { package } => super::skin_open::open(w, &package),
        Command::SkinSave {
            package,
            manifest,
            files,
            copies,
        } => Box::pin(super::skin_save::save(w, &package, &manifest, (&files, &copies))).await,
        Command::SkinSaveCopy {
            from,
            manifest,
            paths,
            replace,
            files,
            copies,
        } => {
            let c = super::skin_save::Copy {
                from: &from,
                manifest: &manifest,
                paths: &paths,
                handles: &x.files,
                replace,
                files: &files,
                copies: &copies,
            };
            Box::pin(super::skin_save::save_copy(w, c)).await;
        }
        Command::SkinNew { manifest, files } => Box::pin(super::skin_save::make_new(w, &manifest, &files)).await,
        Command::SkinDraft {
            op: SkinDraftOp::Discard,
            id,
            ..
        } => Box::pin(super::skins::discard(w, &id)).await,
        Command::SkinDraft {
            op: SkinDraftOp::Keep,
            id,
            package,
            manifest,
            editor,
            files,
            copies,
        } => {
            let k = super::skins::Keep {
                id: &id,
                package: package.as_deref(),
                manifest: manifest.as_deref(),
                editor: editor.as_deref(),
                files: &files,
                copies: &copies,
            };
            Box::pin(super::skins::keep(w, k)).await;
        }
        Command::SkinDraft {
            op: SkinDraftOp::Read,
            id,
            ..
        } => Box::pin(super::skins::read_draft(w, &id)).await,
        Command::Remember { key, options } => remember(w, &key, options).await,
        // the phones and their snapshots (`super::phones`)
        Command::MakePhone {
            image,
            name,
            options,
            dsp,
        } => Box::pin(super::phones::make(w, &image, &name, options, dsp)).await,
        Command::EditPhone { key, name, dsp } => Box::pin(super::phones::edit(w, &key, name, dsp)).await,
        Command::CopyPhone { key, name, snapshot } => {
            Box::pin(super::phones::copy(w, &key, &name, snapshot.as_deref())).await;
        }
        Command::Snapshots { key } => Box::pin(super::phones::snapshots(w, &key)).await,
        Command::NameSnapshot { key, file, name } => Box::pin(super::phones::name(w, &key, &file, &name)).await,
        Command::RemoveSnapshot { key, file } => Box::pin(super::phones::remove_snapshot(w, &key, &file)).await,
        // *Storage…* (`super::storage`)
        Command::Storage => Box::pin(super::storage::storage(w)).await,
        Command::RemoveLeftovers => Box::pin(super::storage::remove_leftovers(w)).await,
        Command::ClearData => Box::pin(super::storage::clear(w)).await,
        Command::ClearCache => Box::pin(super::storage::clear_cache(w)).await,
        // a phone's own files: its flash to the page's files worker (`super::phone_files`)
        Command::OpenFiles { key } => Box::pin(super::phone_files::open(w, &key, x.port)).await,
        Command::RefreshFiles { key } => Box::pin(super::phone_files::read(w, &key)).await,
        // the firmware table and the builds are the worker script's (`@ngfxe/core`), before the core's module
        Command::Firmware
        | Command::FirmwareFiles { .. }
        | Command::BuildImage { .. }
        | Command::FirmwareVariants { .. }
        | Command::CancelBuild { .. }
        | Command::LetGoFirmware { .. } => {
            post(
                w,
                Event::Error {
                    message: "the firmware table and the builds are served by @ngfxe/core's worker script, not by the \
                              core's module"
                        .to_owned(),
                },
            );
        }
        // taken at once, never queued (`super::command`)
        Command::Phone(_)
        | Command::Display { .. }
        | Command::Audio
        | Command::CheckKeymap { .. }
        | Command::SkinCheck { .. }
        | Command::SkinImportSvg { .. }
        | Command::SkinExportSvg { .. }
        | Command::LiveCamera { .. }
        | Command::CameraFrame { .. }
        | Command::CameraCard { .. }
        | Command::CameraSource { .. }
        | Command::WatchUses { .. }
        | Command::PreviewCamera { .. }
        | Command::LiveMic { .. }
        | Command::ImageOffer { .. }
        | Command::FetchImage { .. }
        | Command::CancelImage { .. }
        | Command::Install { .. }
        | Command::Content { .. }
        | Command::ReadPersonal { .. }
        | Command::StopPersonal
        | Command::DeleteFiles { .. }
        | Command::MakeFolder { .. }
        | Command::StopDelete
        | Command::Synchronise { .. }
        | Command::StopSynchronise
        | Command::ClearReceived { .. }
        | Command::Headset { .. }
        | Command::MakeCard { .. }
        | Command::Pick { .. }
        | Command::Drop { .. }
        | Command::OpenFolder { .. }
        | Command::SaveSound { .. }
        | Command::SaveText { .. }
        | Command::Devices
        | Command::CloseWindow
        | Command::HoldClose { .. }
        | Command::DropInto { .. }
        | Command::CloseFiles { .. }
        | Command::FileBytes { .. }
        | Command::SaveFiles { .. }
        | Command::ExportFiles { .. }
        | Command::CancelFiles { .. }
        | Command::Dsp { .. }
        | Command::AudioQueue { .. }
        | Command::Online { .. } => {}
    }
}

/// Waits until the keeper has written every job it was given before now, so a snapshot or screenshot just taken is in
/// storage after; not until it is idle, since a phone at full speed gives it an append every slice (`[C]` Chrome 153:
/// waiting for idleness ran out its 7.5 to 15.7 s limit). It is waited for while it makes progress (a live source's
/// kept media can leave a backlog of many small files), at most 5 s without progress and 2 minutes in all.
pub(super) async fn keeper_caught_up(w: &Shared) {
    let mark = keeper_mark(w);
    let mut last = 0;
    let mut stuck = 0;
    for _ in 0..12_000 {
        if w.borrow().services.jobs.caught_up(mark) {
            return;
        }
        let done = w.borrow().jobs_done;
        if done > last {
            last = done;
            stuck = 0;
        } else {
            stuck += 1;
            if stuck >= 500 {
                return;
            }
        }
        sleep_ms(10).await;
    }
}

/// Kicks the keeper, the appends' batch included, and returns the mark of everything given before now
/// ([`crate::keeper::Queue::caught_up`]): by the jobs' numbers, not a count of jobs written, which appends given later
/// and merged into earlier jobs would reach before a snapshot given now is written.
fn keeper_mark(w: &Shared) -> u64 {
    w.borrow_mut().appends_forced = true;
    kick_keeper(w);
    w.borrow().services.jobs.given()
}

/// Waits for the keeper as *Export phone instance* and a duplicate do (both hosts' rule, [`crate::keeper_wait`]): until
/// everything given before now is written ([`Look::CaughtUp`]), or returns the look that gave up (nothing written for a
/// while, or not caught up in time). The clock is the wall's (`Date.now()`).
pub(super) async fn wait_for_keeper(w: &Shared) -> Look {
    let mark = keeper_mark(w);
    let now = || js_sys::Date::now() as u64;
    let mut wait = Wait::new(now(), w.borrow().jobs_done);
    loop {
        let (done, caught_up) = {
            let wb = w.borrow();
            (wb.jobs_done, wb.services.jobs.caught_up(mark))
        };
        match wait.look(now(), done, caught_up) {
            Look::Writing => {}
            l => return l,
        }
        sleep_ms(10).await;
    }
}

/// `fut`'s answer, or `None` when it has none within `ms` (`fut` then dropped): the bound on a request's stage that
/// waits on storage, which may never answer. Its timer, cleared once `fut` answers, holds a Node core's event loop open
/// while it waits, as [`sleep_ms`]'s does: what waits is work still due.
pub(super) async fn within<T>(ms: i32, fut: impl Future<Output = T>) -> Option<T> {
    let mut timer = wasm_bindgen::JsValue::UNDEFINED;
    let late = js_sys::Promise::new(&mut |ok, _| {
        timer = super::set_timeout(&ok, ms);
    });
    let mut late = wasm_bindgen_futures::JsFuture::from(late);
    let mut fut = Box::pin(fut);
    let answer = std::future::poll_fn(|cx| {
        if let Poll::Ready(v) = fut.as_mut().poll(cx) {
            return Poll::Ready(Some(v));
        }
        Pin::new(&mut late).poll(cx).map(|_| None)
    })
    .await;
    clear_timeout(&timer);
    answer
}

/// How long a stage of *Export phone instance* or a duplicate that waits on storage (a row looked up, a folder listed,
/// a file read or written) may go unanswered before the request gives up and says which ([`not_answered`]): a storage
/// request the browser never answers would otherwise hold it, and every request after it, for good. The keeper's wait
/// follows both hosts' rule ([`crate::keeper_wait`]).
pub(super) const STAGE_MS: i32 = 30_000;

/// How long one file read for a phone's own files (*Phone content*) may take before that request is given up: longer than
/// the store waits for an access handle (30 s, the file then read without one), so that only a storage that answers
/// nothing ends it.
pub(super) const FILE_MS: i32 = STAGE_MS + 5_000;

/// A stage that did not answer in [`STAGE_MS`]: `stage`, what it was doing.
pub(super) fn not_answered(stage: &str) -> String {
    format!("{stage} did not answer in {} s", STAGE_MS / 1_000)
}

/// What is said where it was the storage, whatever was asked of it.
pub(super) fn storage_silent() -> String {
    format!(
        "{}: try again, or reload the page.",
        not_answered("This browser's storage")
    )
}

/// Sleeps `ms` (an awaited `setTimeout`). Unlike the shell's storage waits, its timer holds a Node core's event loop
/// open: what waits here is work still due (the keeper's appends, the internet's backoff), which must run before the
/// process ends.
pub async fn sleep_ms(ms: i32) {
    let p = js_sys::Promise::new(&mut |ok, _| {
        let _ = super::set_timeout(&ok, ms);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(p).await;
}

/// What lies beside a die, read for a phone's start: the SIM card's contents, the 6230's NAND.
mod media;
pub(super) use media::kept_card;
