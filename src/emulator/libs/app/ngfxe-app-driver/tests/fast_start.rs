// SPDX-License-Identifier: MPL-2.0

//! A phone started fast (`Launch::fast_start`) beside the same phone started as ever, over dies of `ngfxe factory`'s
//! cache, on a clock made here (a slice takes a millisecond of it, a sleep what it asks for): the machine runs the same
//! steps to the same state, every sample of the start's sounds is handed on as it was made and at its own pace, and
//! played to its end by an output that queues it first, without a gap on a computer slower than the phone too, its clock
//! is kept on time, a key ends it, and so does a pause. And the desktop app's core starts a phone so where its page asks
//! for it, and only there. The whole starts run in an optimised build: the phone with a buzzer's tune in the default tier's
//! `desktop-trials` step, the one with a speaker's in the long tier's `features-wd2-app-card`. Skips loudly without a die,
//! and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    reason = "a trial: its files, its words; a session's options and inputs on the test thread's stack"
)]

mod support;

use std::collections::VecDeque;
use std::path::Path;

use ngfxe_app_driver::driver::takes::FLOOR;
use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::protocol::sound_ring::Hearing;
use ngfxe_app_shell::image::{PhoneImage, identify_file};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;

/// The build started: a phone with a buzzer's tune, or one with a speaker's where its family is built.
const BUILDS: &[&str] = if cfg!(feature = "wd2") {
    &["rh51-v4.0421.4"]
} else {
    &["rh20-0408"]
};
/// The host time a slice takes, microseconds: four times as fast as the phone.
const SLICE_COSTS: u64 = 1_000;
/// What a slice lasts on the phone, microseconds: a computer that needs more is slower than the phone.
const REAL_TIME: u64 = 4_000;
/// The phone's time each start is followed for, microseconds: past the end of the fast start, 26.5 s with the 7610.
const FOLLOWED: u64 = 30_000_000;
/// How far a chunk of sound may stand from its place in time, microseconds: the 50 ms an output holds before it plays,
/// made as fast as the computer can, the chunk itself, a slice and the pacer's slack.
const OFF_BY: u64 = 66_000;

/// A chunk of sound handed on: the host's time, its first sample's place in the stream, its samples.
type Chunk = (u64, u64, Vec<i16>);

/// An output as the browser's worklet is one (`@ngfxe/core`'s `src/audio-worklet.ts`), in short: a ring that plays once
/// 50 ms are in it, or a queue's length of a sound that starts after 300 ms of silence, its faint beginning too. An adaptive
/// queue plays a sound at once (`calm`) until the ring ran dry, unless it is told that one begins.
struct Output {
    queue: usize,
    adaptive: bool,
    calm: bool,
    /// Each sample with its place in the phone's sound.
    ring: VecDeque<(u64, i16)>,
    goal: usize,
    plays: bool,
    at: u64,
    since_loud: usize,
    /// Tells the faint beginning of a sound from a soft place in one that goes on.
    hearing: Hearing,
    /// The place of the last sample of a sound it played, and when it played it, microseconds.
    last: Option<(u64, u64)>,
    /// The times it stood still within a sound.
    gaps: usize,
    /// The samples of a sound it played, and those it let go.
    played: usize,
    lost: usize,
}

impl Default for Output {
    fn default() -> Self {
        Output {
            queue: 0,
            adaptive: false,
            calm: false,
            ring: VecDeque::new(),
            goal: Output::TARGET,
            plays: false,
            at: 0,
            since_loud: usize::MAX / 2,
            hearing: Hearing::default(),
            last: None,
            gaps: 0,
            played: 0,
            lost: 0,
        }
    }
}

impl Output {
    const TARGET: usize = 800;

    fn heard(samples: impl Iterator<Item = (u64, i16)>) -> usize {
        samples.filter(|(_, s)| s.unsigned_abs() > FLOOR).count()
    }

    /// The next `n` samples played, from `at` on.
    fn play(&mut self, n: usize, at: u64) {
        for (i, (place, s)) in (0..).zip(self.ring.drain(..n)) {
            if s.unsigned_abs() > FLOOR {
                let now = at + i * 1_000 / 16;
                // half a second of silence is between two sounds; within one every sample comes in its time
                if let Some((before, then)) = self.last
                    && place - before < 8_000
                    && now - then > (place - before) * 1_000 / 16 + 1_000
                {
                    self.gaps += 1;
                }
                self.last = Some((place, now));
                self.played += 1;
            }
        }
    }

    fn play_to(&mut self, now: u64) {
        let due = usize::try_from((now - self.at) * 16 / 1_000).unwrap();
        if self.plays {
            self.play(due.min(self.ring.len()), self.at);
            if self.ring.is_empty() {
                (self.plays, self.goal, self.calm) = (false, Self::TARGET, false);
            }
        }
        self.at += due as u64 * 1_000 / 16;
    }

    fn push(&mut self, now: u64, first: u64, samples: &[i16]) {
        self.play_to(now);
        for (place, &s) in (first..).zip(samples) {
            self.hearing.sample(s.unsigned_abs());
            let begins = self.queue > 0
                && !self.calm
                && self.goal <= Self::TARGET
                && self.since_loud >= 4_800
                && self.since_loud >= self.ring.len();
            if s.unsigned_abs() >= 256 || (begins && self.hearing.rested() && s.unsigned_abs() > FLOOR) {
                if begins {
                    self.lost += Self::heard(self.ring.drain(..));
                    (self.plays, self.goal) = (false, self.queue);
                }
                self.hearing.loud();
                self.since_loud = 0;
            } else {
                self.since_loud += 1;
            }
            self.ring.push_back((place, s));
        }
        self.goal = self.goal.max(Self::TARGET);
        self.plays |= self.ring.len() >= self.goal;
        if self.plays && self.ring.len() > 2 * self.goal {
            let over = self.ring.len() - self.goal;
            self.lost += Self::heard(self.ring.drain(..over));
        }
    }

    fn flush(&mut self, now: u64) {
        self.play_to(now);
        self.lost += Self::heard(self.ring.drain(..));
        (self.plays, self.goal, self.calm) = (false, Self::TARGET, self.adaptive);
    }

    /// A sound begins with what is pushed next.
    fn begin(&mut self, now: u64) {
        self.play_to(now);
        self.calm = false;
        if self.queue > 0 && self.goal <= Self::TARGET {
            self.lost += Self::heard(self.ring.drain(..));
            (self.plays, self.goal) = (false, self.queue);
        }
        self.hearing.loud();
        self.since_loud = 0;
    }
}

/// A host with a clock of its own that keeps the sound and the snapshots given to it.
#[derive(Default)]
struct Hears {
    now: u64,
    sound: Vec<Chunk>,
    output: Output,
    snaps: Vec<Vec<u8>>,
}

impl Host for Hears {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _e: PageEvent) {}
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
    fn pcm(&mut self, first: u64, samples: &[i16], _side: &[i16]) {
        self.sound.push((self.now, first, samples.to_vec()));
        self.output.push(self.now, first, samples);
    }
    fn audio_flush(&mut self) {
        self.output.flush(self.now);
    }
    fn audio_queue_next(&mut self) {
        self.output.begin(self.now);
    }
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, _job: Job) {}
    fn download(&mut self, name: &str, bytes: Vec<u8>) {
        if name.starts_with("snap") {
            self.snaps.push(bytes);
        }
    }
    fn storage_waits(&self) -> bool {
        false
    }
}

fn launch(die: &Path, dir: &TempDir, fast: bool) -> Box<Launch> {
    let bytes = std::fs::read(die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let mut img = PhoneImage::at(die);
    identify_file(&mut img, &bytes);
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    options.machine.dsp = DspChoice::Lle;
    let ports = Ports::take(&mut options, Vec::new());
    let nand = std::fs::read(die.with_extension("nand")).ok();
    Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes)),
            builtin_signatures: true,
            media: nand
                .map(|b| (MediaSlot("tiku.nand".to_owned()), Ok(b)))
                .into_iter()
                .collect(),
            ..SessionInputs::default()
        },
        face: img.machine.expect("its machine").face,
        map: KeyMap::builtin(),
        dir: dir.path().display().to_string(),
        keep: Some((
            format!("{}/upp.nor", dir.path().display()),
            format!("{}/rtc.txt", dir.path().display()),
        )),
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: true,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        plugs: Vec::new(),
        moment: None,
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: fast.then_some(0),
        ports,
    })
}

struct Started {
    p: Box<Phone<TcpEndpoint>>,
    h: Hears,
    /// The host's time a slice takes, microseconds.
    costs: u64,
    _dir: TempDir,
}

impl Started {
    fn new(die: &Path, fast: bool) -> Started {
        let dir = TempDir::new("fast-start").expect("a scratch directory");
        let mut h = Hears::default();
        let p = Phone::<TcpEndpoint>::open(*launch(die, &dir, fast), &mut h).expect("the phone opens");
        Started {
            p: Box::new(p),
            h,
            costs: SLICE_COSTS,
            _dir: dir,
        }
    }

    fn guest_us(&self) -> u64 {
        self.p.session().status().guest_us
    }

    /// Runs to the phone's time `to`; how much of the host's it took.
    fn run_to(&mut self, to: u64) -> u64 {
        let from = self.h.now;
        while self.guest_us() < to {
            self.h.now += self.costs;
            match self.p.step(&mut self.h) {
                Next::Sleep(us) => self.h.now += us,
                Next::Yield => {
                    if self.p.may_run_on(&self.h) {
                        self.p.run_on();
                    }
                }
                Next::Wait => panic!("the phone stopped at {} us", self.guest_us()),
            }
        }
        self.h.now - from
    }

    fn state(&mut self) -> Vec<u8> {
        self.p.command(PhoneCmd::SaveSnapshot, &mut self.h);
        self.h.snaps.pop().expect("a snapshot handed on")
    }

    /// The phone's clock at a start `after` seconds from now, seconds: from what its folder keeps now.
    fn clock(&self, after: i64) -> u64 {
        let kept = self.p.kept_with(self.h.unix());
        let (_, rtc) = kept
            .iter()
            .find(|(p, _)| p.ends_with("rtc.txt"))
            .expect("its clock's file");
        let kept = ngfxe_host::rtc::parse(rtc).expect("the clock reads");
        ngfxe_host::rtc::advanced(&kept, self.h.unix() + after).seconds
    }

    /// Whether the phone's next half second takes the host as long.
    fn at_real_time(&mut self) -> bool {
        let to = self.guest_us() + 500_000;
        self.run_to(to).abs_diff(500_000) < 20_000
    }
}

fn loud(c: &[i16]) -> bool {
    c.iter().any(|s| s.unsigned_abs() > FLOOR)
}

/// The same machine, its sounds whole and at their own pace, and the start sooner over.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_fast_start_changes_nothing_but_the_wait() {
    for build in BUILDS {
        let Some(die) = support::die_of(build, "a phone started fast") else {
            continue;
        };
        let (mut ever, mut fast) = (Started::new(&die, false), Started::new(&die, true));
        let (took, sooner) = (ever.run_to(FOLLOWED), fast.run_to(FOLLOWED));
        let gained = (took - sooner + 500_000) / 1_000_000;
        let late = ever.clock(3600) - fast.clock(3600);
        assert!(
            late.abs_diff(gained) <= 1,
            "{build}: its clock {late} s back an hour later, for a start {gained} s sooner over"
        );
        assert_eq!(fast.clock(0), ever.clock(0), "{build}: a clock that goes back at once");
        assert_eq!(
            fast.p.session().steps(),
            ever.p.session().steps(),
            "{build}: the same slices"
        );
        assert!(fast.state() == ever.state(), "{build}: another state of the machine");
        let mut heard = 0;
        let mut most = 0;
        // every chunk with sound in it was handed on, sample for sample
        let at_real: std::collections::HashMap<u64, i16> = fast
            .h
            .sound
            .iter()
            .flat_map(|(_, first, c)| (*first..).zip(c.iter().copied()))
            .collect();
        for (_, first, c) in ever.h.sound.iter().filter(|(_, _, c)| loud(c)) {
            for (i, s) in (*first..).zip(c).filter(|(_, s)| s.unsigned_abs() > FLOOR) {
                assert_eq!(at_real.get(&i), Some(s), "{build}: sample {i}");
                heard += 1;
            }
        }
        // and at its own pace, from a sound's first chunk to its last
        let (mut t0, mut i0, mut last) = (0, 0, None);
        for (now, first, _) in fast.h.sound.iter().filter(|(_, _, c)| loud(c)) {
            // after half a second of silence another sound begins: the phone ran fast before it
            if last.is_none_or(|l| first - l >= 8_000) {
                (t0, i0) = (*now, *first);
            }
            last = Some(*first);
            most = most.max(now.abs_diff(t0 + (first - i0) * 1_000 / 16));
        }
        say(&format!(
            "{build}: {} s of the phone in {:.1} s, as ever {:.1} s; {heard} loud samples, at most {:.1} ms off, its clock \
             {late} s back an hour later",
            FOLLOWED / 1_000_000,
            sooner as f64 / 1e6,
            took as f64 / 1e6,
            most as f64 / 1e3
        ));
        assert!(heard > 0, "{build}: its start made no sound");
        assert!(most <= OFF_BY, "{build}: a chunk of sound {most} us from its place");
        assert!(sooner + 1_000_000 < took, "{build}: no sooner");
        assert!(fast.at_real_time(), "{build}: not at real time after its start");
    }
}

/// An output plays every sound of the start to its end and without a gap, the short ones too: with no queue on a computer
/// sixteen times as fast as the phone, behind a queue on one four times as fast, and behind an adaptive one, as a browser
/// has, on that too and on one that takes a quarter longer than the phone. A start as ever has gaps on the last alone.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn every_sound_of_a_fast_start_is_played_to_its_end() {
    for build in BUILDS {
        let Some(die) = support::die_of(build, "a fast start's sounds") else {
            continue;
        };
        for (queue_ms, adaptive, costs) in [
            (0, false, SLICE_COSTS / 4),
            (1_500, false, SLICE_COSTS),
            (1_500, true, SLICE_COSTS),
            (1_500, true, 5_000),
        ] {
            let mut played = [0; 2];
            for (fast, played) in [false, true].into_iter().zip(&mut played) {
                let mut s = Started::new(&die, fast);
                s.p.audio_queue(queue_ms);
                s.p.audio_adaptive(adaptive);
                s.h.output.queue = queue_ms as usize * 16;
                (s.h.output.adaptive, s.h.output.calm) = (adaptive, adaptive);
                s.costs = costs;
                s.run_to(FOLLOWED);
                let o = &s.h.output;
                assert_eq!(
                    o.lost, 0,
                    "{build}: fast {fast}, a queue of {queue_ms} ms: samples not played"
                );
                assert!(
                    o.gaps == 0 || (!fast && costs > REAL_TIME),
                    "{build}: fast {fast}, a queue of {queue_ms} ms, {costs} us a slice: {} gaps in its sounds",
                    o.gaps
                );
                assert_eq!(
                    Output::heard(o.ring.iter().copied()),
                    0,
                    "{build}: still to play at the end"
                );
                *played = o.played;
            }
            let [ever, fast] = played;
            say(&format!(
                "{build}: a queue of {queue_ms} ms, {costs} us a slice: {fast} samples of its sounds played, as ever {ever}"
            ));
            assert!(ever > 0, "{build}: its start made no sound");
            assert_eq!(fast, ever, "{build}: samples not played");
        }
    }
}

/// A key and a pause each end it, at once and for good.
#[test]
fn a_key_or_a_pause_ends_a_fast_start() {
    let Some(die) = support::die_or_skip("a fast start ended") else {
        return;
    };
    for ends in [
        &[PhoneCmd::Hold { key: 1, ms: 200 }][..],
        &[PhoneCmd::Pause(true), PhoneCmd::Pause(false)],
        &[PhoneCmd::FullSpeed(true), PhoneCmd::FullSpeed(false)],
    ] {
        let mut s = Started::new(&die, true);
        let took = s.run_to(200_000);
        assert!(took < 100_000, "fast from its first slice: {took} us");
        for c in ends {
            s.p.command(c.clone(), &mut s.h);
        }
        assert!(s.at_real_time(), "{ends:?}: not at real time");
    }
}

/// The desktop app's core: a phone opened with `fast` starts so (its log says when that is over, here at a pause), and one
/// opened without does not.
#[cfg(feature = "native")]
mod desktop {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
    use ngfxe_app_proto::protocol::PROTOCOL;
    use ngfxe_testkit::scratch::TempDir;
    use serde_json::{Value, json};

    const LONG: Duration = Duration::from_secs(300);

    struct Tap(Mutex<Sender<Value>>);

    impl Outlet for Tap {
        fn event(&self, envelope: String) {
            let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
            let _ = self.0.lock().unwrap().send(v["event"].clone());
        }

        fn frame(&self, _message: Vec<u8>) {}
    }

    /// The events until one `last` takes, it with them.
    fn until(rx: &Receiver<Value>, what: &str, last: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut seen = Vec::new();
        loop {
            let e = rx
                .recv_timeout(LONG)
                .unwrap_or_else(|_| panic!("{what}: nothing within {} s", LONG.as_secs()));
            let done = last(&e);
            seen.push(e);
            if done {
                return seen;
            }
        }
    }

    #[test]
    fn the_desktop_core_starts_a_phone_fast_where_its_page_asks() {
        let Some(die) = super::support::die_or_skip("the desktop core's fast start") else {
            return;
        };
        for fast in [None, Some(false), Some(true)] {
            let scratch = TempDir::new("fast-start-desktop").expect("a scratch directory");
            let roots = Roots::under(scratch.path());
            std::fs::create_dir_all(&roots.config).unwrap();
            std::fs::create_dir_all(&roots.caches[0]).unwrap();
            let (tx, rx) = channel();
            let mut options = Options::new(roots, false);
            options.image = Some(die.clone());
            let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
            let send = |c: Value| core.post(json!({ "protocol": PROTOCOL, "command": c }).to_string());
            send(json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
            let lib = until(&rx, "the library", |e| e["type"] == "library" && e["busy"] == false);
            let defaults = lib.last().expect("the library")["defaults"].clone();
            let mut open = json!({
                "type": "open", "key": die.display().to_string(), "options": defaults, "from": "kept", "dsp": "lle"
            });
            if let Some(fast) = fast {
                open["fast"] = json!(fast);
            }
            send(open);
            let mut seen = until(&rx, "running", |e| e["type"] == "state" && e["state"] == "running");
            send(json!({ "type": "phone", "cmd": "pause" }));
            seen.extend(until(&rx, "paused", |e| e["type"] == "status" && e["paused"] == true));
            let over = seen
                .iter()
                .filter(|e| e["type"] == "log")
                .flat_map(|e| e["lines"].as_array().into_iter().flatten())
                .filter(|l| l.as_str().is_some_and(|l| l.starts_with("fast start")))
                .count();
            assert_eq!(over, usize::from(fast == Some(true)), "opened with {fast:?}");
            core.stop();
        }
    }
}
