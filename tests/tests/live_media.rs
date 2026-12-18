// SPDX-License-Identifier: MPL-2.0

//! Live sources on a real die: the host's camera and microphone as a frontend pushes them (`Command::CameraFrame`,
//! `Command::MicPcm`), here a synthetic camera (a moving pattern) and a synthetic microphone (a 1 kHz tone).
//!
//! `NGFXE_BUILDS` narrows the builds; `NGFXE_LIVE_KEEP` keeps each build's scratch folder (its log, its synthetic live
//! media, its screens). The default tier of `cargo xtask validate` runs these tests (`--ignored`); a build whose die
//! the cache lacks (`ngfxe_testkit::corpus::die_or_why`) is skipped loudly.

#![allow(clippy::print_stderr)]

use std::collections::BTreeMap;
use std::path::Path;

use ngfxe_emu_proto::api::{Command, Event, ReplayEntry};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::MicOptions;
use ngfxe_emu_proto::payload::{FrameFormat, InputKind, InputSupply, Shot};
use ngfxe_emu_session::replay::{LIVE_DIR, live_bytes, live_file_name};
use ngfxe_emu_session::{GuestDuration, RunStop};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::analysis::goertzel;
use ngfxe_tests::session::{Frontend, in_process};

/// The pattern's size; the session cuts and averages it to the sensor.
const PATTERN: (u16, u16) = (320, 240);
const TONE_HZ: u32 = 1_000;
const HOST_RATE: u32 = 48_000;

/// The moving pattern's frame `k`: the left half red, the right half blue, a green square that moves right 16 pixels a
/// frame across the middle.
fn pattern(k: u64) -> Vec<u8> {
    let (w, h) = (usize::from(PATTERN.0), usize::from(PATTERN.1));
    let sq = 48usize;
    let x0 = (usize::try_from(k).unwrap_or(0) * 16) % (w - sq);
    let y0 = (h - sq) / 2;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let px = if (x0..x0 + sq).contains(&x) && (y0..y0 + sq).contains(&y) {
                [0u8, 255, 0]
            } else if x < w / 2 {
                [255, 0, 0]
            } else {
                [0, 0, 255]
            };
            rgb.extend_from_slice(&px);
        }
    }
    rgb
}

/// The session as a frontend holds it, with the live inputs kept and the camera's asks.
struct Driven {
    f: Frontend,
    kept: BTreeMap<[u8; 32], InputSupply>,
    shots: Vec<Shot>,
    /// The camera asked for the next frame.
    cam_wanted: bool,
    /// Frames pushed.
    frames: u64,
    /// The microphone's tone is pushed.
    tone: bool,
    /// Tone samples pushed so far, at the host's rate.
    tone_at: u64,
    needs: [u32; 2],
    report: Vec<String>,
}

impl std::ops::Deref for Driven {
    type Target = Frontend;

    fn deref(&self) -> &Frontend {
        &self.f
    }
}

impl std::ops::DerefMut for Driven {
    fn deref_mut(&mut self) -> &mut Frontend {
        &mut self.f
    }
}

impl Driven {
    fn open(test: &str, die: &Path, camera: bool, mic: bool) -> Driven {
        Driven::open_as(test, die, camera, mic, ngfxe_emu_proto::options::DspChoice::Hle)
    }

    /// [`Driven::open`] with the DSP `dsp`.
    fn open_as(test: &str, die: &Path, camera: bool, mic: bool, dsp: ngfxe_emu_proto::options::DspChoice) -> Driven {
        let mut f = Frontend::open(test, die, |o, _| {
            o.machine.dsp = dsp;
            if camera {
                o.camera.scene = Some(ngfxe_emu_proto::options::LIVE.to_owned());
            }
            if mic {
                o.mic = Some(MicOptions {
                    wav: HostPath(ngfxe_emu_proto::options::LIVE.to_owned()),
                });
            }
        });
        f.s.keep_live_inputs(true);
        let mut d = Driven {
            f,
            kept: BTreeMap::new(),
            shots: Vec::new(),
            cam_wanted: false,
            frames: 0,
            tone: false,
            tone_at: 0,
            needs: [0; 2],
            report: Vec::new(),
        };
        d.drain();
        d
    }

    /// Drains the session's events ([`Frontend::drain_with`]), keeping the live inputs, asks, screenshots and reports.
    fn drain(&mut self) {
        self.f.drain_with(|e| match e {
            Event::LiveInput { sha256, input } => {
                self.kept.insert(*sha256, input.clone());
            }
            Event::Need(InputKind::CameraScene) => {
                self.cam_wanted = true;
                self.needs[0] += 1;
            }
            Event::Need(InputKind::Mic) => self.needs[1] += 1,
            Event::Screenshot(shot) => self.shots.push(shot.clone()),
            Event::Report(r) => {
                for sec in &r.sections {
                    self.report.extend(sec.lines.iter().map(|l| l.text.clone()));
                }
            }
            _ => {}
        });
    }

    /// What the host pushes at a slice's top: the next frame when the camera asked, the tone for the guest time that
    /// passed.
    #[allow(
        clippy::disallowed_methods,
        reason = "the host's test tone, synthesised: a test's analysis in floating point, never the machine's"
    )]
    fn feed(&mut self) {
        if self.cam_wanted {
            self.cam_wanted = false;
            self.frames += 1;
            self.f.s.command(Command::CameraFrame {
                width: PATTERN.0,
                height: PATTERN.1,
                format: FrameFormat::Rgb888,
                data: pattern(self.frames),
            });
        }
        if self.tone {
            let us = self.f.s.status().guest_us;
            let due = us * u64::from(HOST_RATE) / 1_000_000;
            if due > self.tone_at {
                let samples: Vec<i16> = (self.tone_at..due)
                    .map(|n| {
                        let t = n as f64 / f64::from(HOST_RATE);
                        (8_000.0 * (2.0 * std::f64::consts::PI * f64::from(TONE_HZ) * t).sin()) as i16
                    })
                    .collect();
                self.tone_at = due;
                self.f.s.command(Command::MicPcm {
                    rate: HOST_RATE,
                    channels: 1,
                    samples,
                });
            }
        }
        self.drain();
    }

    /// Runs to the step count `to`, in slices of 1 M steps (about 38 ms of guest time), fed at each slice's top.
    fn run_to(&mut self, to: u64) {
        while self.f.s.steps() < to {
            self.feed();
            let n = (to - self.f.s.steps()).min(1_000_000);
            let stop = self.f.s.run(GuestDuration::Steps(n));
            self.drain();
            match stop {
                RunStop::Budget | RunStop::Off => {}
                other => panic!("the session stopped at step {}: {other:?}", self.f.s.steps()),
            }
        }
    }

    fn screen(&self) -> Vec<u8> {
        self.f.s.frames().first().map(|f| f.rgb.to_vec()).unwrap_or_default()
    }

    /// Runs until the screen changed from `before` and then held still for 20 M steps, at most `limit` steps.
    fn settle_from(&mut self, before: &[u8], limit: u64) {
        let end = self.f.s.steps() + limit;
        let mut last = self.screen();
        let mut still_since = self.f.s.steps();
        let mut changed = last != before;
        while self.f.s.steps() < end {
            let to = self.f.s.steps() + 5_000_000;
            self.run_to(to);
            let now = self.screen();
            if now != last {
                last = now;
                still_since = self.f.s.steps();
                changed |= last != before;
            } else if changed && self.f.s.steps() - still_since >= 20_000_000 {
                return;
            }
        }
        panic!("the screen did not change and settle within {limit} steps");
    }

    /// A key tapped (down 1 M steps, then up), and the screen let settle.
    fn tap(&mut self, name: &str) {
        let before = self.screen();
        let key = self.key(name);
        self.f.s.command(Command::Key { key, down: true });
        let to = self.f.s.steps() + 1_000_000;
        self.run_to(to);
        self.f.s.command(Command::Key { key, down: false });
        self.drain();
        self.settle_from(&before, 1_500_000_000);
    }

    /// A key tapped without waiting for the screen (a list's cursor that a later key's screen proves).
    fn tap_quick(&mut self, name: &str) {
        let key = self.key(name);
        self.f.s.command(Command::Key { key, down: true });
        let to = self.f.s.steps() + 1_000_000;
        self.run_to(to);
        self.f.s.command(Command::Key { key, down: false });
        let to = self.f.s.steps() + 15_000_000;
        self.run_to(to);
    }

    /// The idle screen: the boot let run and the screen let settle.
    fn run_to_idle(&mut self) {
        self.run_to(400_000_000);
        let before = Vec::new();
        self.settle_from(&before, 1_500_000_000);
    }

    fn shot(&mut self) -> Shot {
        self.f.s.command(Command::Screenshot);
        self.drain();
        self.shots.pop().expect("the screenshot")
    }

    /// The machine at the end: a save, its step and bytes.
    fn save(&mut self) -> (u64, Vec<u8>) {
        self.f.s.command(Command::SaveSnapshot);
        self.drain();
        self.f.saves.last().cloned().expect("the save")
    }
}

/// A screen's pixels of each pure colour: (count, mean x) of red, green and blue.
fn colours(shot: &Shot) -> [(u64, f64); 3] {
    let w = usize::from(shot.width);
    let mut out = [(0u64, 0f64); 3];
    for (i, p) in shot.rgb.chunks_exact(3).enumerate() {
        let x = (i % w) as f64;
        let (r, g, b) = (p[0], p[1], p[2]);
        let k = if r > 160 && g < 80 && b < 80 {
            0
        } else if g > 160 && r < 80 && b < 80 {
            1
        } else if b > 160 && r < 80 && g < 80 {
            2
        } else {
            continue;
        };
        out[k].0 += 1;
        out[k].1 += x;
    }
    for o in &mut out {
        if o.0 != 0 {
            o.1 /= o.0 as f64;
        }
    }
    out
}

/// The log, and the live inputs it names, written as a frontend writes them: `dir/session.ngrl`, `dir/live/`.
fn write_log(d: &Driven, dir: &Path) {
    std::fs::write(dir.join("session.ngrl"), &d.log).expect("the log written");
    let live = dir.join(LIVE_DIR);
    std::fs::create_dir_all(&live).expect("the live folder");
    for (sha, input) in &d.kept {
        std::fs::write(live.join(live_file_name(sha)), live_bytes(input)).expect("a live input kept");
    }
}

/// `ngfxe run --replay` in process: its exit code, stdout and stderr.
fn replay(die: &Path, dir: &Path, end_at: u64) -> (u8, String, String) {
    in_process(&[
        "run",
        "--flash",
        &die.display().to_string(),
        "--replay",
        &dir.join("session.ngrl").display().to_string(),
        "--steps",
        &end_at.to_string(),
        "--snapshot-out",
        &dir.join("replay.snap").display().to_string(),
        "--quiet",
    ])
}

/// A session's log, with its live inputs (`live/`), replays by `ngfxe run --replay` to the same machine (its D4SN
/// snapshot byte for byte); without them it is refused, the missing input named.
fn replay_holds(test: &str, die: &Path, dir: &Path, end: &(u64, Vec<u8>)) {
    let (code, so, se) = replay(die, dir, end.0);
    assert_eq!(code, 0, "{test}: ngfxe run --replay exited {code}:\n{so}\n{se}");
    let got = std::fs::read(dir.join("replay.snap")).expect("the replay's end snapshot");
    assert!(
        got == end.1,
        "{test}: the replay's machine at step {} is not the session's",
        end.0
    );
    std::fs::rename(dir.join(LIVE_DIR), dir.join("live-away")).expect("the live inputs moved away");
    let (code, so, se) = replay(die, dir, end.0);
    assert_ne!(code, 0, "{test}: a log without its live inputs replayed:\n{so}");
    assert!(
        se.contains("the logged session took in at step") && se.contains("is not in"),
        "{test}: the refusal does not name the missing input:\n{se}"
    );
    std::fs::rename(dir.join("live-away"), dir.join(LIVE_DIR)).expect("the live inputs back");
}

/// The camera on one build (`--camera live`): in the viewfinder, each frame pushed when the session asks
/// (`Event::Need`), the pattern shows (red left of blue, the green square moving), the frames read are logged as
/// sensor-sized supplies, and the log replays ([`replay_holds`]).
fn camera(test: &str, die: &Path, dir: &Path) {
    let mut d = Driven::open(test, die, true, false);
    d.run_to_idle();
    // Menu > Media > Camera: the viewfinder (the scenario `camera`'s path), which never holds still
    d.tap("lsk");
    for _ in 0..5 {
        d.tap_quick("down");
    }
    d.tap("lsk");
    d.tap("lsk");
    d.tap_quick("lsk");
    let to = d.s.steps() + 150_000_000;
    d.run_to(to);
    let a = d.shot();
    let to = d.s.steps() + 26_000_000;
    d.run_to(to);
    let b = d.shot();
    let [ra, ga, ba] = colours(&a);
    let [_, gb, _] = colours(&b);
    std::fs::write(dir.join("viewfinder.rgb"), &a.rgb).ok();
    say(&format!(
        "{test}: {} frame(s) pushed on {} ask(s); the viewfinder at step {}: red {} px at x {:.1}, blue {} px at x {:.1}, \
         green {} px at x {:.1} (then {} px at x {:.1}); screen SHA-256 {}",
        d.frames,
        d.needs[0],
        a.step,
        ra.0,
        ra.1,
        ba.0,
        ba.1,
        ga.0,
        ga.1,
        gb.0,
        gb.1,
        ngfxe_emu_session::replay::sha256(&a.rgb)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    ));
    assert!(
        d.frames >= 10,
        "{test}: the camera asked for {} frame(s) only",
        d.frames
    );
    assert!(
        ra.0 > 400 && ba.0 > 400,
        "{test}: the viewfinder does not show the pattern's halves (red {}, blue {})",
        ra.0,
        ba.0
    );
    assert!(ra.1 < ba.1, "{test}: the red half is not left of the blue");
    assert!(ga.0 > 20 && gb.0 > 20, "{test}: the green square is not seen");
    assert!(
        (ga.1 - gb.1).abs() > 2.0,
        "{test}: the green square did not move between the two screens"
    );
    let supplies = d
        .records
        .iter()
        .filter(|r| {
            matches!(
                r.entry,
                ReplayEntry::Supply {
                    kind: InputKind::CameraScene,
                    ..
                }
            )
        })
        .count();
    assert!(supplies >= 10, "{test}: {supplies} camera frame(s) logged");
    assert_eq!(d.kept.len(), d.kept.len().min(supplies), "{test}: kept inputs");
    let end = d.save();
    write_log(&d, dir);
    replay_holds(test, die, dir, &end);
    say(&format!(
        "{test}: {supplies} frame(s) logged of {} pushed; the log replays to the same machine at step {}, and is \
         refused without its live inputs",
        d.frames, end.0
    ));
}

/// The microphone on one build (`--mic live`): the voice recorder records while the tone is pushed in guest time; the
/// samples the DSP's speech port read are not silent and peak at the tone (Goertzel), the DSP model reports one
/// recording, and the log replays. The sound is judged at the DSP because the HLE recorder hands the phone AMR silence
/// whatever it hears.
fn microphone(test: &str, die: &Path, dir: &Path) {
    let mut d = Driven::open(test, die, false, true);
    d.run_to_idle();
    d.tone = true;
    // Menu > Media > Voice recorder > Record (the scenario `voice-recorder`'s path), five seconds, Stop
    d.tap("lsk");
    for _ in 0..5 {
        d.tap_quick("down");
    }
    d.tap("lsk");
    d.tap_quick("down");
    d.tap_quick("down");
    let before = d.screen();
    d.tap("lsk");
    assert_ne!(before, d.screen(), "{test}: the recorder did not open");
    d.tap("lsk");
    let to = d.s.steps() + 130_000_000;
    d.run_to(to);
    let st = d.s.live_status();
    d.tap("rsk");
    let to = d.s.steps() + 26_000_000;
    d.run_to(to);
    let taken: Vec<i16> = d
        .records
        .iter()
        .filter_map(|r| match &r.entry {
            ReplayEntry::Supply {
                kind: InputKind::Mic,
                sha256,
            } => match d.kept.get(sha256) {
                Some(InputSupply::Mic(p)) => Some(p.samples.clone()),
                _ => None,
            },
            _ => None,
        })
        .flatten()
        .collect();
    let rms = (taken.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / taken.len().max(1) as f64).sqrt();
    let at = goertzel(&taken, f64::from(TONE_HZ));
    let others = [500.0, 700.0, 1_300.0, 2_000.0, 3_000.0].map(|f| goertzel(&taken, f));
    let best_other = others.iter().copied().fold(0.0f64, f64::max);
    let end = d.save();
    d.s.end();
    d.drain();
    let speech = d
        .report
        .iter()
        .find(|l| l.starts_with("dsp-l1: speech:"))
        .cloned()
        .unwrap_or_default();
    say(&format!(
        "{test}: the phone took in {} samples at 8 kHz while its DSP listened ({:.1} s; RMS {rms:.0}); Goertzel at {TONE_HZ} \
         Hz {:.3e}, the best of 500/700/1300/2000/3000 Hz {:.3e} ({:.0} x); steering {} ppm, queue {} samples, \
         {} underrun(s), {} trimmed; {speech}",
        taken.len(),
        taken.len() as f64 / 8_000.0,
        at,
        best_other,
        at / best_other.max(1.0),
        st.mic_steer_ppm,
        st.mic_ahead,
        st.mic_underruns,
        st.mic_trimmed
    ));
    assert!(
        st.mic_listening,
        "{test}: the phone was not listening while it recorded"
    );
    assert!(taken.len() > 8_000 * 3, "{test}: only {} samples taken in", taken.len());
    assert!(rms > 3_000.0, "{test}: what the phone heard is silent (RMS {rms:.0})");
    assert!(at > 100.0 * best_other, "{test}: the tone is not what the phone heard");
    assert!(
        speech.contains("records=1 (frames ") && !speech.contains("(frames 0 "),
        "{test}: the DSP model did not record: {speech}"
    );
    write_log(&d, dir);
    replay_holds(test, die, dir, &end);
    say(&format!(
        "{test}: the log replays to the same machine at step {}, and is refused without its live inputs",
        end.0
    ));
}

/// The camera and the microphone on one build, each in its own scratch folder.
fn trial(build: &str, die: &Path) {
    let test = format!("live_media::{build}");
    let dir = TempDir::new(&format!("live-media-{build}"))
        .expect("a scratch directory")
        .keep_if("NGFXE_LIVE_KEEP");
    for (part, f) in [("camera", camera as fn(&str, &Path, &Path)), ("microphone", microphone)] {
        let sub = dir.path().join(part);
        std::fs::create_dir_all(sub.join("snapshots")).expect("a scratch directory");
        f(&format!("{test}::{part}"), die, &sub);
    }
}

/// The camera and the microphone on the tested builds with the 6220's menus and a camera (RH-20: 04.08 and 06.34).
#[test]
#[ignore = "the default tier's live-media trial: cargo xtask validate --tier default (gate profile)"]
fn live_camera_and_microphone_on_a_real_die() {
    let mut ran = 0;
    for build in ngfxe_tests::builds().trialled().menus("rh20").camera().selected().ids() {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("live_media::{build}"), build) else {
            continue;
        };
        trial(build, &die);
        ran += 1;
    }
    eprintln!("live_media: {ran} build(s)");
}

// --- the camera and the microphone in use: what a page that asks for them on demand is told ----------------------

/// A session whose camera and microphone are asked for on demand (the options' `ask`: no `--camera` or `--mic`), its
/// use of each read after every slice as the driver reads it ([`ngfxe_app_driver::driver::Uses`]), each change kept
/// with its phase and guest time.
struct InUse {
    d: Driven,
    menus: &'static str,
    /// The idle screen's moving screen saver is on after the walk's 20 s at rest (the 6020's 03.52 \[C:run\]): the
    /// first key only wakes it, so End goes first.
    wake: bool,
    phase: &'static str,
    uses: ngfxe_app_driver::driver::Uses,
    now: (bool, bool),
    /// (phase, guest ms, camera, microphone) at each change.
    edges: Vec<(&'static str, u64, bool, bool)>,
    /// Each phase's last word: (phase, camera, microphone) as it ended.
    ends: Vec<(&'static str, bool, bool)>,
}

impl InUse {
    fn open(test: &str, die: &Path, menus: &'static str, wake: bool) -> InUse {
        // the apps' own DSP: the phone's own code
        let mut d = Driven::open_as(test, die, false, false, ngfxe_emu_proto::options::DspChoice::Lle);
        d.s.keep_live_inputs(false);
        InUse {
            d,
            menus,
            wake,
            phase: "boot",
            uses: ngfxe_app_driver::driver::Uses::new(),
            now: (false, false),
            edges: Vec::new(),
            ends: Vec::new(),
        }
    }

    /// The next phase: the last one's end noted.
    fn set_phase(&mut self, phase: &'static str) {
        self.ends.push((self.phase, self.now.0, self.now.1));
        self.phase = phase;
    }

    /// (camera, microphone) as `phase` ended.
    fn at_end(&self, phase: &str) -> (bool, bool) {
        self.ends
            .iter()
            .find(|e| e.0 == phase)
            .map_or((true, true), |e| (e.1, e.2))
    }

    /// Runs `steps` in 1 M-step slices (about 38 ms) as the app does, looking at the use after each.
    fn run_for(&mut self, steps: u64) {
        let to = self.d.s.steps() + steps;
        while self.d.s.steps() < to {
            let n = (to - self.d.s.steps()).min(1_000_000);
            let stop = self.d.s.run(GuestDuration::Steps(n));
            self.d.drain();
            let live = self.d.s.live_status();
            let us = self.d.s.status().guest_us;
            let now = self.uses.look(us, live.camera_reads, live.mic_listening);
            if now != self.now {
                self.now = now;
                self.edges.push((self.phase, us / 1_000, now.0, now.1));
            }
            match stop {
                RunStop::Budget | RunStop::Off => {}
                other => panic!("the session stopped at step {}: {other:?}", self.d.s.steps()),
            }
        }
    }

    fn key(&mut self, name: &str) {
        let key = self.d.key(name);
        self.d.s.command(Command::Key { key, down: true });
        self.run_for(1_000_000);
        self.d.s.command(Command::Key { key, down: false });
        self.run_for(30_000_000);
    }

    /// After a rest: End where the idle screen's screen saver has come on ([`InUse::wake`]), else nothing.
    fn woken(&mut self) {
        if self.wake {
            self.key("end");
        }
    }

    /// The menu set's select key: the 3220's, the 6020's and the 5140's centre key, the left soft key elsewhere.
    fn ok(&self) -> &'static str {
        if matches!(self.menus, "rh37" | "rm30" | "npl5") {
            "select"
        } else {
            "lsk"
        }
    }

    /// Whether the phone used each in a phase: (camera, microphone) at any edge in it, or as the phase began.
    fn in_phase(&self, phase: &str) -> (bool, bool) {
        let before = self.edges.iter().rev().find(|e| self.order(e.0) < self.order(phase));
        let mut any = before.map_or((false, false), |e| (e.2, e.3));
        for e in self.edges.iter().filter(|e| e.0 == phase) {
            any = (any.0 || e.2, any.1 || e.3);
        }
        any
    }

    /// Where a phase falls in the run.
    fn order(&self, phase: &str) -> usize {
        PHASES.iter().position(|p| *p == phase).unwrap_or(usize::MAX)
    }

    /// The run the rule was measured on (`ngfxe_app_driver::driver::Uses`): power-up to idle, idle 20 s, the camera's
    /// viewfinder 8 s, a photo, End; the voice recorder 5 s where the menu set has it under Media; a call to the echo
    /// test 10 s, End.
    fn walk(&mut self) {
        self.run_for(700_000_000);
        self.set_phase("idle");
        self.run_for(520_000_000);
        self.set_phase("camera");
        let ok = self.ok();
        self.woken();
        self.key(ok);
        for _ in 0..if self.menus == "rm37" { 6 } else { 5 } {
            self.key("down");
        }
        self.key(ok);
        if self.menus != "rm37" {
            self.key(ok);
        }
        if !matches!(self.menus, "rh37" | "rm30") {
            self.key(ok);
        }
        self.run_for(210_000_000);
        self.set_phase("photo");
        self.key(ok);
        self.run_for(104_000_000);
        self.set_phase("after-camera");
        self.key("end");
        self.run_for(260_000_000);
        if self.menus != "rm37" {
            self.set_phase("recorder");
            self.woken();
            self.key(ok);
            for _ in 0..5 {
                self.key("down");
            }
            self.key(ok);
            for _ in 0..if matches!(self.menus, "rh37" | "rm30") { 1 } else { 2 } {
                self.key("down");
            }
            self.key(ok);
            self.key(ok);
            self.run_for(130_000_000);
            self.key("rsk");
            self.set_phase("after-recorder");
            self.key("end");
            self.run_for(260_000_000);
        }
        self.set_phase("call");
        self.woken();
        for k in ["5", "5", "5", "0", "1", "0", "0"] {
            self.key(k);
        }
        self.key("send");
        self.run_for(260_000_000);
        self.set_phase("after-call");
        self.key("end");
        self.run_for(260_000_000);
        self.set_phase("end");
    }
}

/// The phases of [`InUse::walk`], in order.
const PHASES: [&str; 10] = [
    "boot",
    "idle",
    "camera",
    "photo",
    "after-camera",
    "recorder",
    "after-recorder",
    "call",
    "after-call",
    "end",
];

/// In use on one build: nothing at power-up or idle; the camera in its viewfinder only, let go after; the microphone in
/// the recorder and the call only, let go after each.
fn in_use(build: &str, die: &Path, menus: &'static str) {
    let test = format!("live_media::in_use::{build}");
    let mut u = InUse::open(&test, die, menus, build == "rm30-v0352");
    u.walk();
    let said: Vec<String> = u
        .edges
        .iter()
        .map(|(p, ms, c, m)| format!("{p} @{ms} ms: camera {c}, microphone {m}"))
        .collect();
    say(&format!("{test}: {}", said.join("; ")));
    assert_eq!(
        u.in_phase("boot"),
        (false, false),
        "{test}: in use at power-up: {said:?}"
    );
    assert_eq!(u.in_phase("idle"), (false, false), "{test}: in use at idle: {said:?}");
    assert_eq!(u.in_phase("camera"), (true, false), "{test}: the viewfinder: {said:?}");
    assert_eq!(
        u.at_end("after-camera"),
        (false, false),
        "{test}: the camera kept after End: {said:?}"
    );
    if menus != "rm37" {
        assert_eq!(u.in_phase("recorder"), (false, true), "{test}: the recorder: {said:?}");
        assert_eq!(
            u.at_end("after-recorder"),
            (false, false),
            "{test}: the recorder kept: {said:?}"
        );
    }
    assert_eq!(u.in_phase("call"), (false, true), "{test}: the call: {said:?}");
    assert_eq!(
        u.at_end("after-call"),
        (false, false),
        "{test}: the call kept: {said:?}"
    );
}

/// A page that asks for the camera and microphone on demand (the options' `ask`) is told they are in use only when a
/// person would expect it ([`in_use`]): one tested build of each product with a camera, its own DSP code running,
/// walked through [`InUse::walk`].
#[test]
#[ignore = "the default tier's live-media trial: cargo xtask validate --tier default (gate profile)"]
fn the_phone_uses_its_camera_and_microphone_only_when_a_person_would() {
    let mut ran = 0;
    // one build of each product with a camera, through its menu set; the 6230's node models no camera or microphone
    let mut products = Vec::new();
    for menus in ["rh20", "rm37", "rh37", "npl5", "rm30"] {
        for b in ngfxe_tests::builds().trialled().camera().menus(menus).selected().ids() {
            let product = b.split('-').next().unwrap_or(b);
            if products.contains(&product) {
                continue;
            }
            let Some(die) = ngfxe_tests::die_or_skip(&format!("live_media::in_use::{b}"), b) else {
                continue;
            };
            products.push(product);
            in_use(b, &die, menus);
            ran += 1;
        }
    }
    eprintln!("live_media::in_use: {ran} build(s)");
}
