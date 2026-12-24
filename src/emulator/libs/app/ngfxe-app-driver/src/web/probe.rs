// SPDX-License-Identifier: MPL-2.0

//! A probe run by the core: a session unpaced to a step count, in ticks, its folds posted, and the translators' store
//! it kept beside them where it was asked to keep one.

use ngfxe_app_proto::protocol::{Event, ProbeRequest};
use wasm_bindgen::JsValue;

use super::makers::{maker_busy_ms, makings};
use super::run::schedule;
use super::{Core, Shared, answer};
use crate::driver::Host;
use crate::probe::{Probe, ProbeStore};
use ngfxe_app_shell::web::{files, set_timeout, unref};

/// How long a built-in sound may take to come, milliseconds: the layer says nothing of one it could not load.
const SOUND_WAIT_MS: f64 = 60_000.0;

/// A probe running in the core's slices.
pub(super) struct ProbeRun {
    pub(super) probe: Probe,
    pub(super) t0: f64,
    pub(super) sliced: bool,
    /// The `probe` request's id: its result goes with it, posted from a slice after the request was served.
    pub(super) req: Option<u32>,
    /// The built-in sounds asked of the worker's sounds layer and not yet given.
    awaited: usize,
    /// Since when the run waits for them (the worker's clock).
    waits: Option<f64>,
}

/// The built-in sounds the probe's machine asks for ([`ProbeRequest::sounds`]), asked of the worker's sounds layer, and
/// the layer's answers given to the machine. True when a slice may run; false while one is awaited, which is no part of
/// the run's time.
fn sounds(core: &mut Core) -> Result<bool, String> {
    let Some(run) = core.probe.as_mut() else {
        return Ok(false);
    };
    for sha256 in run.probe.sounds_asked() {
        core.services.sound(sha256)?;
        run.awaited += 1;
    }
    if run.awaited == 0 {
        return Ok(true);
    }
    let mut answers = Vec::new();
    core.services.sound_answers(&mut answers);
    for a in answers {
        run.probe.give_sound(a);
        run.awaited = run.awaited.saturating_sub(1);
    }
    let now = core.services.perf.now();
    let since = *run.waits.get_or_insert(now);
    if run.awaited == 0 {
        run.t0 += now - since;
        run.waits = None;
        return Ok(true);
    }
    if now - since > SOUND_WAIT_MS {
        return Err("it did not come".to_owned());
    }
    Ok(false)
}

/// The answer of a probe that could not run, or not on.
fn refused(why: String) -> Event {
    Event::Probe(Box::new(crate::probe::ProbeResult {
        error: Some(why),
        ..crate::probe::ProbeResult::default()
    }))
}

/// A probe's slice: sliced like a phone at full speed (yielding between slices; shorter while the translator makes its
/// blocks on a second worker, [`crate::driver::Makings`]), or all at once in this task.
pub(super) fn probe_tick(w: &Shared) {
    let (done, sliced) = {
        let mut wb = w.borrow_mut();
        let core = &mut *wb;
        match sounds(core) {
            Ok(true) => {}
            Ok(false) => {
                // looked at again soon: an answer that comes wakes the loop, one that never comes does not
                if let Some(f) = core.tick_fn.clone() {
                    unref(&set_timeout(&f, 10));
                    core.scheduled = true;
                }
                return;
            }
            Err(why) => {
                let id = core.probe.take().and_then(|run| run.req);
                let e = refused(format!("a built-in sound: {why}"));
                super::post_req(&core.services.port, &e, None, id);
                return;
            }
        }
        let Some(run) = core.probe.as_mut() else { return };
        if run.sliced {
            let _ = run.probe.run(match makings() {
                crate::driver::Makings::Here => 0,
                crate::driver::Makings::Away => crate::driver::SLICE_MAKER,
                crate::driver::Makings::Waiting => crate::driver::SLICE_MAKING,
            });
            stamp(run, &core.services.perf);
        } else {
            while !run.probe.done() {
                let _ = run.probe.run(0);
                stamp(run, &core.services.perf);
            }
        }
        (run.probe.done(), run.sliced)
    };
    if !done {
        if sliced {
            schedule(w);
        }
        return;
    }
    let (run, perf) = {
        let mut wb = w.borrow_mut();
        (wb.probe.take(), wb.services.perf.clone())
    };
    if let Some(mut run) = run {
        let ms = perf.now() - run.t0;
        // the calibration after the run (and before it, at its start): a slower core shows itself
        run.probe.note_calibration(calibrate(&perf));
        // the store kept, before the session ends: its bytes beside the answer
        let kept = run.probe.kept_store();
        let r = run.probe.finish(ms);
        let blob = kept
            .and_then(|b| super::blob_of(&b, "application/octet-stream"))
            .map(JsValue::from);
        let port = w.borrow().services.port.clone();
        super::post_req(&port, &Event::Probe(Box::new(r)), blob.as_ref(), run.req);
    }
}

/// The caller's clock at a slice's end ([`Probe::stamp`]), and beside a new stamp the block makers' time so far
/// ([`Probe::note_maker`]).
fn stamp(run: &mut ProbeRun, perf: &web_sys::Performance) {
    let n = run.probe.stamps();
    run.probe.stamp(perf.now() - run.t0);
    if run.probe.stamps() > n {
        run.probe.note_maker(maker_busy_ms());
    }
}

/// A calibration: a fixed integer loop's time in this worker, milliseconds (the same 20 M rounds of a xorshift each
/// time), so a slower or throttled core shows beside a run's rates.
fn calibrate(perf: &web_sys::Performance) -> f64 {
    let t0 = perf.now();
    let mut x: u32 = 0x9E37_79B9;
    let mut acc: u32 = 0;
    for _ in 0..20_000_000u32 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        acc = acc.wrapping_add(x);
    }
    core::hint::black_box(acc);
    perf.now() - t0
}

/// Starts a probe: the image, then the snapshot and the scene when the request names them, then the die's other media,
/// then the translators' store it takes ([`ProbeRequest::store`]), travel beside it. A store is taken and kept under
/// the build's identity the worker script handed over (`crate::web::exports::build_identity`).
pub(super) async fn start_probe(w: &Shared, mut req: ProbeRequest, sliced: bool, files: Vec<JsValue>) {
    // LLE mode's DSP translator: as the request says, else as the page's `hello` asked
    if req.xlat.is_none() {
        req.xlat = Some(w.borrow().xlat);
    }
    // the node's speed switches: as the request names them, else as the page's `hello` asked (`?mcuxlat=on|off`)
    if req.speed.is_empty() {
        req.speed.clone_from(&w.borrow().speed);
    }
    let fail = |w: &Shared, e: String| answer(w, refused(e));
    let mut it = files.iter();
    let image = match it.next() {
        Some(f) => files::read(f).await,
        None => return fail(w, "the probe has no image".to_owned()),
    };
    let image = match image {
        Ok(b) => b,
        Err(e) => return fail(w, e),
    };
    let snapshot = if req.snapshot.is_some() {
        match it.next() {
            Some(f) => match files::read(f).await {
                Ok(b) => Some(b),
                Err(e) => return fail(w, e),
            },
            None => return fail(w, "the probe names a snapshot and has no file for it".to_owned()),
        }
    } else {
        None
    };
    // a picture's bytes only where the camera names one (`pattern` and `none` come with no file)
    let scene = if req.camera.as_deref().is_some_and(|c| c != "pattern" && c != "none") {
        match it.next() {
            Some(f) => match files::read(f).await {
                Ok(b) => Some(b),
                Err(e) => return fail(w, e),
            },
            None => None,
        }
    } else {
        None
    };
    // the die's other media, by their names
    let mut media = Vec::new();
    for name in &req.media {
        let Some(f) = it.next() else {
            return fail(
                w,
                format!("the probe names {name} beside its image and has no file for it"),
            );
        };
        match files::read(f).await {
            Ok(b) => media.push((name.clone(), b)),
            Err(e) => return fail(w, e),
        }
    }
    // the translators' store given, under the build's identity
    let given = if req.store.is_some() {
        match it.next() {
            Some(f) => match files::read(f).await {
                Ok(b) => Some(b),
                Err(e) => return fail(w, e),
            },
            None => return fail(w, "the probe names a store and has no file for it".to_owned()),
        }
    } else {
        None
    };
    let store = crate::web::exports::build_identity().map(|build| ProbeStore { build, given });
    match Probe::open(&req, image, snapshot, scene, media, store, super::lines()) {
        Ok(mut probe) => {
            probe.note_calibration(calibrate(&w.borrow().services.perf));
            let t0 = w.borrow().services.perf.now();
            // a sound comes between two slices
            let sliced = sliced || req.sounds;
            let req = w.borrow().serving;
            w.borrow_mut().probe = Some(Box::new(ProbeRun {
                probe,
                t0,
                sliced,
                req,
                awaited: 0,
                waits: None,
            }));
            schedule(w);
        }
        Err(e) => fail(w, e),
    }
}
