// SPDX-License-Identifier: MPL-2.0

//! A session run unpaced to a step count, and what it came to. The same code runs natively (the tests' reference), in
//! the web core's module under Node (through `@ngfxe/core`'s `probe` on a `MessageChannel`) and in the core's worker in
//! a browser (sliced, yielding between slices as a phone runs; `bench --browser`): all must agree on every fold.
//!
//! The folds ([`ProbeResult`]): the boot guard's (`--fold-at`, the `FOLD` lines,
//! `docs/formats/hash-folds.md#the-boot-guard-fold`), the FNV-1a-64 of every line the session printed and their count,
//! the screen hash over the whole LCD (`docs/formats/hash-folds.md#the-screen-hash`), the SHA-256 of a D4SN snapshot of
//! the whole machine at the end (taken at the top of the step, as `--snapshot-at`), the SHA-256 of the die, the step
//! count, and the FNV-1a-64 of each second of the phone's sound ([`SoundSecond`]).
//!
//! The request is JSON ([`ProbeRequest`]) for test drivers in JavaScript; its options are the few the test boots and
//! speed classes use, as `ngfxe run` reads them.
//!
//! The translators' store ([`ProbeStore`]): a probe may take a store an earlier one kept and keep its own, under the
//! build's identity as the app does (`ngfxe_app_shell::xlat_store`), so a measure compares a phone's first start with
//! its next.

/// What to run and what it came to: the protocol's types (JSON; `ngfxe_app_proto::protocol`).
pub use ngfxe_app_proto::protocol::{ProbeRequest, ProbeResult, SoundSecond};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions, SpeechCodec};
use ngfxe_emu_proto::payload::{Scene, SnapshotCause, SoundAnswer};
use ngfxe_emu_session::line::Lines;
use ngfxe_emu_session::{AUDIO_RATE, GuestDuration, RunStop, Session, SessionInputs};

use crate::driver::SLICE_MAX;

/// A probe in progress.
pub struct Probe {
    session: Box<Session>,
    until: u64,
    slice: u64,
    events: Vec<Event>,
    result: ProbeResult,
    fnv: u64,
    start_steps: u64,
    hashes: bool,
    /// The steps between the clock's stamps (`ProbeRequest::stamp`; 0: none) and the step the next is due at.
    stamp: u64,
    next_stamp: u64,
    /// The build's identity a store is kept under, where the request asked to keep one ([`ProbeRequest::keep_store`]).
    keep_store: Option<String>,
    sound: SoundFold,
    /// The built-in sounds asked for and not yet handed to the caller ([`Probe::sounds_asked`]), where the request has
    /// them given ([`ProbeRequest::sounds`]).
    asked: Vec<[u8; 32]>,
    sounds: bool,
}

/// The phone's sound folded second by second ([`SoundSecond`]), however the session's drains cut it.
#[derive(Debug, Default)]
struct SoundFold {
    /// Each second's hash, its loudest sample and its samples; the last may still take some.
    seconds: Vec<(u64, u16, u32)>,
    /// The drain's room.
    pcm: Vec<i16>,
}

impl SoundFold {
    fn take(&mut self, pcm: &[i16]) {
        for s in pcm {
            if self.seconds.last().is_none_or(|l| l.2 == AUDIO_RATE) {
                self.seconds.push((ngfxe_digest::fnv::FNV1A64_OFFSET, 0, 0));
            }
            if let Some((fnv, peak, n)) = self.seconds.last_mut() {
                *fnv = ngfxe_digest::fnv::fnv1a64_u16_le(*fnv, s.cast_unsigned());
                *peak = (*peak).max(s.unsigned_abs());
                *n += 1;
            }
        }
    }

    /// The session's sound since the last drain.
    fn drain(&mut self, session: &mut Session) {
        let mut pcm = core::mem::take(&mut self.pcm);
        pcm.clear();
        session.drain_audio(&mut pcm);
        self.take(&pcm);
        self.pcm = pcm;
    }

    fn seconds(&self) -> Vec<SoundSecond> {
        let one = |&(fnv, peak, _): &(u64, u16, u32)| SoundSecond {
            fnv: format!("{fnv:016x}"),
            peak,
        };
        self.seconds.iter().map(one).collect()
    }
}

/// The translators' store of a probe ([`ProbeRequest::store`], [`ProbeRequest::keep_store`]): the identity of the build
/// taking and keeping it (its version and the SHA-256 of its own program, as the app's stores are written: a store
/// another build kept is refused), and the store given, if any.
#[derive(Debug, Default)]
pub struct ProbeStore {
    /// The build's identity.
    pub build: String,
    /// The store given (`--store-in`'s bytes).
    pub given: Option<Vec<u8>>,
}

/// The first of the marks `next`, `next + every`, … past `steps` (`every` > 0; saturating).
fn next_mark(next: u64, every: u64, steps: u64) -> u64 {
    if next > steps {
        return next;
    }
    let past = (steps - next) / every + 1;
    next.saturating_add(past.saturating_mul(every))
}

/// The session options a request asks for.
#[must_use]
pub fn options_of(req: &ProbeRequest) -> SessionOptions {
    let mut o = SessionOptions::default();
    let path = HostPath(req.image.clone());
    o.media.image = Some(if req.firmware {
        ImageSource::Firmware(path)
    } else {
        ImageSource::Flash(path)
    });
    o.instruments.fold_at.clone_from(&req.fold_at);
    match req.net.as_deref() {
        Some("off") => o.net.cell.on = false,
        Some("gprs=1" | "gprs") => o.net.cell.gprs = true,
        // the codec the network assigns a call (`--net codec=NAME`), as `ngfxe run` and the bench take it: the held EFR
        // and AMR calls restore only with it (their options identity carries it)
        Some(net) if let Some(c) = net.strip_prefix("codec=").and_then(SpeechCodec::from_name) => {
            o.net.cell.air.codec = c;
        }
        _ => {}
    }
    o.camera.scene.clone_from(&req.camera);
    o.scripts.keys.clone_from(&req.keys);
    if let Some(s) = &req.snapshot {
        o.snapshots.restore = Some(HostPath(s.clone()));
    }
    o.outputs.quiet = req.quiet;
    // the session keeps its sound for a drain where a frontend writes a file of it: the probe folds it
    if !req.no_hashes {
        o.outputs.audio_out = Some(HostPath("probe.wav".to_owned()));
    }
    // `--dsp`: the stand-in unless the request names the phone's own DSP code (a module without LLE mode refuses it at
    // open, naming `--dsp`)
    o.machine.dsp = req.dsp.unwrap_or_default().choice();
    o
}

impl Probe {
    /// A probe of `image` as `req` asks, from `snapshot` when given, with `scene`'s bytes (a PNG, JPEG, BMP or PPM) in
    /// front of the camera when `--camera` names a picture, the die's other `media` beside the image, each by its
    /// file's name ([`ProbeRequest::media`]), the translators' `store` where the request takes or keeps one, and the
    /// `line` the caller lends to a second worker, as it lends it to a phone.
    ///
    /// # Errors
    /// A picture that does not decode; a store asked for without the build's identity; the session's refusal, in its
    /// words.
    pub fn open(
        req: &ProbeRequest,
        image: Vec<u8>,
        snapshot: Option<Vec<u8>>,
        scene: Option<Vec<u8>>,
        media: Vec<(String, Vec<u8>)>,
        store: Option<ProbeStore>,
        line: Option<Lines>,
    ) -> Result<Probe, String> {
        let o = options_of(req);
        let mut inputs = SessionInputs {
            image: Some(Ok(image)),
            builtin_signatures: !req.no_landmarks,
            restore: snapshot.map(Ok),
            sounds: req.sounds,
            line,
            ..SessionInputs::default()
        };
        // each medium given beside the image, in the slot whose file it is named as (a medium no slot names is refused)
        if !media.is_empty() {
            let beside = ngfxe_emu_session::open::media::media_beside(&o, &inputs);
            let name = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_owned();
            for (given, bytes) in media {
                let Some((slot, _)) = beside.iter().find(|(_, p)| name(p) == name(&given)) else {
                    return Err(format!(
                        "{given}: no medium of this phone is kept in a file of that name"
                    ));
                };
                inputs.media.push((slot.clone(), Ok(bytes)));
            }
        }
        // the translators' store: the one given taken, records kept from the start where the request keeps one
        if (req.store.is_some() || req.keep_store) && store.is_none() {
            return Err("the probe's store needs the build's identity, and the core has none".to_owned());
        }
        let mut keep_store = None;
        if let Some(s) = store {
            if let Some(b) = s.given {
                inputs.xlat_store = ngfxe_emu_session::XlatStore::of(b, &s.build);
            }
            inputs.xlat_record = req.keep_store;
            keep_store = req.keep_store.then_some(s.build);
        }
        // the host switches (`crate::switches`): LLE mode's DSP translator on unless the request turns it off, and the
        // node's speed switches the request names (the core's own fill in what a request leaves out)
        let speed: Vec<(String, bool)> = req.speed.iter().map(|s| (s.name.clone(), s.on)).collect();
        crate::switches::apply(&mut inputs, req.xlat != Some(false), &speed);
        if let (Some(name), Some(bytes)) = (&req.camera, scene) {
            let im = ngfxe_host::image::decode(&bytes).map_err(|e| format!("{name}: {}", e.why))?;
            let (w, h) = (
                u16::try_from(im.w).map_err(|_| format!("{name}: too wide"))?,
                u16::try_from(im.h).map_err(|_| format!("{name}: too tall"))?,
            );
            inputs.camera = Some(Ok(Scene {
                name: name.clone(),
                width: w,
                height: h,
                rgb: im.rgb,
            }));
        }
        let session = Session::open_app(o, inputs).map_err(|e| {
            let mut lines: Vec<String> = e.printed.iter().map(|l| l.text.clone()).collect();
            lines.extend(e.lines.iter().cloned());
            lines.join("\n")
        })?;
        let start = session.steps();
        Ok(Probe {
            until: start.saturating_add(req.steps),
            slice: if req.slice == 0 {
                SLICE_MAX
            } else {
                req.slice.min(SLICE_MAX)
            },
            session: Box::new(session),
            events: Vec::new(),
            // the node's speed switches, as set: the session opened, so the node took every one
            result: ProbeResult {
                speed: req.speed.clone(),
                ..ProbeResult::default()
            },
            fnv: ngfxe_digest::fnv::FNV1A64_OFFSET,
            start_steps: start,
            hashes: !req.no_hashes,
            stamp: req.stamp.unwrap_or(0),
            next_stamp: start.saturating_add(req.stamp.unwrap_or(0)),
            keep_store,
            sound: SoundFold::default(),
            asked: Vec::new(),
            sounds: req.sounds,
        })
    }

    /// Runs one slice (at most `max` steps; 0: the request's slice), no further than the request's steps; returns the
    /// step count after.
    pub fn run(&mut self, max: u64) -> u64 {
        if self.done() {
            return self.session.steps();
        }
        let n = if max == 0 { self.slice } else { max.min(self.slice) };
        let left = self.until.saturating_sub(self.session.steps());
        let stop = self.session.run(GuestDuration::Steps(n.min(left)));
        self.result.slices += 1;
        self.sound.drain(&mut self.session);
        self.take_events();
        match stop {
            RunStop::Budget | RunStop::Off | RunStop::Paused | RunStop::Need(_) => {}
            RunStop::Ended(why) => self.result.stop = Some(format!("{why:?}")),
            RunStop::Broken(why) => self.result.stop = Some(format!("broken: {why}")),
        }
        self.session.steps()
    }

    fn take_events(&mut self) {
        self.events.clear();
        self.session.drain_events(&mut self.events);
        for e in &self.events {
            if let Event::SoundRequest { sha256 } = e
                && self.sounds
            {
                self.asked.push(*sha256);
            }
            for l in e.lines() {
                self.result.lines += 1;
                self.fnv = ngfxe_digest::fnv::fnv1a64(self.fnv, l.text.as_bytes());
                self.fnv = ngfxe_digest::fnv::fnv1a64(self.fnv, b"\n");
                if l.text.starts_with("FOLD") {
                    self.result.folds.push(l.text.clone());
                } else if l.text.starts_with("store ") {
                    // the store given: taken, or why not (the opening's line)
                    self.result.store = Some(l.text.clone());
                }
            }
        }
    }

    /// The built-in sounds the machine asked for since the last call, where the request has them given
    /// ([`ProbeRequest::sounds`]): the caller answers each with [`Probe::give_sound`] before the next slice. Called
    /// before the first slice too, for those the machine's state needs.
    pub fn sounds_asked(&mut self) -> Vec<[u8; 32]> {
        self.take_events();
        core::mem::take(&mut self.asked)
    }

    /// A built-in sound for the machine, heard from the next slice's first step; the session checks it against the
    /// SHA-256 it was asked for by.
    pub fn give_sound(&mut self, a: SoundAnswer) {
        self.session.command(Command::SoundAnswer(Box::new(a)));
    }

    /// The caller's clock at a slice's end, `ms` after the probe started: a stamp ([`ProbeResult::stamps`]) when the
    /// run crossed one more of the request's stretches ([`ProbeRequest::stamp`]).
    pub fn stamp(&mut self, ms: f64) {
        let steps = self.session.steps();
        if self.stamp == 0 || steps < self.next_stamp {
            return;
        }
        self.result.stamps.push((steps, ms));
        // the translator's first line beside it: the makings and the entries at a resume point by guest second
        if let Some(r) = crate::xlat::xlat_report(&self.session) {
            self.result
                .stamp_xlat
                .push(r.lines().next().unwrap_or_default().to_owned());
        }
        self.next_stamp = next_mark(self.next_stamp, self.stamp, steps);
    }

    /// The stamps taken so far ([`ProbeResult::stamps`]).
    #[must_use]
    pub fn stamps(&self) -> usize {
        self.result.stamps.len()
    }

    /// The block makers' time making so far, `ms`, beside the last stamp ([`ProbeResult::stamp_maker_ms`]).
    pub fn note_maker(&mut self, ms: f64) {
        self.result.stamp_maker_ms.push(ms);
    }

    /// A calibration loop's time, `ms` ([`ProbeResult::calibration_ms`]).
    pub fn note_calibration(&mut self, ms: f64) {
        self.result.calibration_ms.push(ms);
    }

    /// Whether the run is over: its steps reached, or a stop short of them.
    #[must_use]
    pub fn done(&self) -> bool {
        self.result.stop.is_some() || self.session.steps() >= self.until
    }

    /// The machine's step count.
    #[must_use]
    pub fn steps(&self) -> u64 {
        self.session.steps()
    }

    /// The translators' store the session came to, where the request keeps one ([`ProbeRequest::keep_store`]), its
    /// size noted in the result ([`ProbeResult::store_bytes`]): taken before [`Probe::finish`], which ends the session.
    /// `None` where none is kept, or the machine has no translators.
    pub fn kept_store(&mut self) -> Option<Vec<u8>> {
        let b = self.session.xlat_store(self.keep_store.as_deref()?)?;
        self.result.store_bytes = Some(u64::try_from(b.len()).unwrap_or(u64::MAX));
        Some(b)
    }

    /// What the probe came to, `ms` of wall time after it started (the caller's clock): the end's snapshot and hashes
    /// taken now, then the run's end (its report holds the boot guard's `FOLD` lines).
    #[must_use]
    pub fn finish(mut self, ms: f64) -> ProbeResult {
        let steps = self.session.steps();
        if let Some(f) = self.session.frames().first() {
            self.result.screen_fnv = ngfxe_digest::fold::screen_hash(f.rgb, f.width, 0, 0, f.width, f.height)
                .map_or_else(String::new, |h| format!("{h:016x}"));
        }
        if self.hashes {
            self.take_events();
            self.session.command(Command::SaveSnapshot);
            self.events.clear();
            self.session.drain_events(&mut self.events);
            for e in &self.events {
                if let Event::Snapshot(t) = e
                    && t.cause == SnapshotCause::Command
                {
                    self.result.snapshot_sha256 = ngfxe_digest::sha256_hex(&t.bytes).to_string();
                }
            }
            self.result.die_sha256 = ngfxe_digest::sha256_hex(&crate::kept::medium(&self.session)).to_string();
        }
        // LLE mode's DSP translator's counts, when one ran (its inspector)
        self.result.xlat = crate::xlat::xlat_report(&self.session);
        // the MCU's translator's, when one ran
        self.result.mcu_xlat = crate::xlat::mcu_xlat_report(&self.session);
        self.session.end();
        self.sound.drain(&mut self.session);
        self.take_events();
        let mut r = core::mem::take(&mut self.result);
        r.sound = self.sound.seconds();
        r.steps = steps;
        r.ran = steps.saturating_sub(self.start_steps);
        r.lines_fnv = format!("{:016x}", self.fnv);
        r.ms = ms;
        r.msteps_per_s = if ms > 0.0 {
            r.ran as f64 / (ms / 1_000.0) / 1e6
        } else {
            0.0
        };
        r
    }
}

/// A whole probe in one go on this thread (the native reference): `clock` gives milliseconds.
#[must_use]
pub fn run(
    req: &ProbeRequest,
    image: Vec<u8>,
    snapshot: Option<Vec<u8>>,
    scene: Option<Vec<u8>>,
    clock: &dyn Fn() -> f64,
) -> ProbeResult {
    match Probe::open(req, image, snapshot, scene, Vec::new(), None, None) {
        Ok(mut p) => {
            let t0 = clock();
            while !p.done() {
                let _ = p.run(0);
                p.stamp(clock() - t0);
            }
            let ms = clock() - t0;
            p.finish(ms)
        }
        Err(e) => ProbeResult {
            error: Some(e),
            ..ProbeResult::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_read_from_json_and_become_options() {
        let r: ProbeRequest = serde_json::from_str(
            r#"{"steps": 5, "image": "d/final.nor", "fold_at": "1,100", "net": "off", "keys": "10:lsk"}"#,
        )
        .unwrap();
        assert_eq!((r.steps, r.slice, r.firmware), (5, 0, false));
        let o = options_of(&r);
        assert!(!o.net.cell.on);
        assert_eq!(o.instruments.fold_at.as_deref(), Some("1,100"));
        assert_eq!(o.scripts.keys.as_deref(), Some("10:lsk"));
        assert!(matches!(o.media.image, Some(ImageSource::Flash(_))));
        assert_eq!(
            o.machine.dsp,
            ngfxe_emu_proto::options::DspChoice::Hle,
            "the stand-in unless named"
        );
        let lle: ProbeRequest = serde_json::from_str(r#"{"steps": 5, "image": "d/final.nor", "dsp": "lle"}"#).unwrap();
        assert_eq!(options_of(&lle).machine.dsp, ngfxe_emu_proto::options::DspChoice::Lle);
        let amr: ProbeRequest =
            serde_json::from_str(r#"{"steps": 5, "image": "d/final.nor", "net": "codec=amr12.2"}"#).unwrap();
        let o = options_of(&amr);
        assert!(o.net.cell.on, "a codec keeps the cell");
        assert_eq!(o.net.cell.air.codec, SpeechCodec::Amr12_2);
        let bad: ProbeRequest =
            serde_json::from_str(r#"{"steps": 5, "image": "d/final.nor", "net": "codec=x"}"#).unwrap();
        assert_eq!(
            options_of(&bad).net.cell.air.codec,
            SpeechCodec::Fr,
            "an unknown codec: the default"
        );
    }

    /// The clock stamps: the request's stretch read, the next mark past a slice that crossed several, and a result
    /// without stamps as on the wire.
    #[test]
    fn the_clocks_stamps_are_asked_for_and_marked() {
        let r: ProbeRequest =
            serde_json::from_str(r#"{"steps": 5, "image": "d/final.nor", "stamp": 26000000}"#).unwrap();
        assert_eq!(r.stamp, Some(26_000_000));
        assert_eq!(
            serde_json::from_str::<ProbeRequest>(r#"{"steps": 5}"#).unwrap().stamp,
            None
        );
        assert_eq!(next_mark(100, 10, 99), 100);
        assert_eq!(next_mark(100, 10, 100), 110);
        assert_eq!(next_mark(100, 10, 135), 140);
        assert_eq!(next_mark(u64::MAX - 5, 10, u64::MAX), u64::MAX);
        let plain = serde_json::to_string(&ProbeResult::default()).unwrap();
        assert!(!plain.contains("stamps"), "{plain}");
        let stamped = ProbeResult {
            stamps: vec![(26_000_000, 1_000.5)],
            ..ProbeResult::default()
        };
        assert!(
            serde_json::to_string(&stamped)
                .unwrap()
                .contains(r#""stamps":[[26000000,1000.5]]"#)
        );
    }

    /// The sound folds to the same seconds however it comes cut, the last second as long as the run left it.
    #[test]
    fn the_sound_folds_second_by_second() {
        let n = AUDIO_RATE as usize;
        let mut pcm = vec![0i16; n];
        pcm.extend((0..n + 5).map(|k| i16::try_from(k % 700).unwrap() - 900));
        let mut whole = SoundFold::default();
        whole.take(&pcm);
        let mut cut = SoundFold::default();
        for part in pcm.chunks(777) {
            cut.take(part);
        }
        let seconds = whole.seconds();
        assert_eq!(seconds, cut.seconds());
        assert_eq!(seconds.iter().map(|s| s.peak).collect::<Vec<_>>(), [0, 900, 300]);
        let bytes = |p: &[i16]| p.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>();
        for (s, p) in seconds.iter().zip(pcm.chunks(n)) {
            assert_eq!(s.fnv, format!("{:016x}", ngfxe_digest::fnv::fnv1a64_of(&bytes(p))));
        }
        assert!(SoundFold::default().seconds().is_empty());
        // a sample changed shows in its own second alone
        pcm[n + 1] += 1;
        let mut other = SoundFold::default();
        other.take(&pcm);
        let differ: Vec<bool> = seconds
            .iter()
            .zip(other.seconds())
            .map(|(a, b)| a.fnv != b.fnv)
            .collect();
        assert_eq!(differ, [false, true, false]);
    }

    /// The sound is kept to be folded unless the hashes are left out, and the built-in sounds are asked for only where
    /// the request says so; neither is on the wire unless asked for.
    #[test]
    fn the_sound_goes_with_the_hashes() {
        let r: ProbeRequest = serde_json::from_str(r#"{"steps": 5, "image": "d/final.nor", "sounds": true}"#).unwrap();
        assert!(r.sounds && options_of(&r).outputs.audio_out.is_some());
        let bare: ProbeRequest =
            serde_json::from_str(r#"{"steps": 5, "image": "d/final.nor", "no_hashes": true}"#).unwrap();
        assert!(!bare.sounds && options_of(&bare).outputs.audio_out.is_none());
        for plain in [
            serde_json::to_string(&ProbeRequest::default()).unwrap(),
            serde_json::to_string(&ProbeResult::default()).unwrap(),
        ] {
            assert!(!plain.contains("sound"), "{plain}");
        }
    }

    /// A store taken and kept: the request's fields read, neither on the wire unless asked for, and a store asked for
    /// without the build's identity refused before the session opens.
    #[test]
    fn a_store_is_asked_for_and_needs_the_builds_identity() {
        let r: ProbeRequest =
            serde_json::from_str(r#"{"steps": 5, "image": "d/final.nor", "store": "a.store", "keep_store": true}"#)
                .unwrap();
        assert_eq!((r.store.as_deref(), r.keep_store), (Some("a.store"), true));
        for plain in [
            serde_json::to_string(&ProbeRequest::default()).unwrap(),
            serde_json::to_string(&ProbeResult::default()).unwrap(),
        ] {
            assert!(!plain.contains("store"), "{plain}");
        }
        let refused = run(&r, vec![0u8; 4096], None, None, &|| 0.0);
        assert!(
            refused.error.as_deref().is_some_and(|e| e.contains("build's identity")),
            "{refused:?}"
        );
    }

    #[test]
    fn an_image_that_is_not_one_is_refused_in_the_sessions_words() {
        let r = run(
            &ProbeRequest {
                steps: 10,
                image: "x.bin".into(),
                ..ProbeRequest::default()
            },
            vec![0u8; 4096],
            None,
            None,
            &|| 0.0,
        );
        assert!(r.error.is_some(), "{r:?}");
    }
}
