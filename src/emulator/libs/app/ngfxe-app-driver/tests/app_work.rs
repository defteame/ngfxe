// SPDX-License-Identifier: MPL-2.0

//! The paced app's work between slices touches nothing of the machine: the frames handed on at the display's rate
//! rather than every slice, the status, the sound's hand-ons, the slices run back to back in one turn while behind real
//! time. However the host's clock makes them fall, the machine runs as a bare session runs the same slices. The
//! driver's phone runs over the RH-20 04.08 die's first guest seconds, the start-up tune among them (HLE mode: the work
//! between slices is the same in either mode), on three hosts (a racing clock with every frame and status due and the
//! pacer far behind; one a little behind real time, a frame held back for the slices after it; one whose clock barely
//! moves, every step a sleep), against the bare session in 4 ms slices with the driver's options. Each machine's final
//! snapshot, die and sound are the same bytes. Skips loudly without the die (RH-20 04.08's newest in `ngfxe factory`'s
//! cache), and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    reason = "a trial: its files, its words; a session's options and inputs on the test thread's stack"
)]

mod support;

use std::cell::Cell;

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone, SLICE_US};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::SnapshotCause;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::scratch::TempDir;

/// The slices each run takes: 2.4 guest seconds of 4 ms (the boot's first screens and its tune).
const SLICES: usize = 600;

/// A host whose clock moves `tick` microseconds at every reading; what the driver hands it, kept.
struct Clock {
    now: Cell<u64>,
    tick: u64,
    frames: u64,
    pcm: Vec<i16>,
    snapshot: Option<Vec<u8>>,
}

impl Clock {
    fn new(tick: u64) -> Clock {
        Clock {
            now: Cell::new(1_000_000),
            tick,
            frames: 0,
            pcm: Vec::new(),
            snapshot: None,
        }
    }
}

impl Host for Clock {
    fn wall_us(&self) -> u64 {
        let t = self.now.get() + self.tick;
        self.now.set(t);
        t
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _e: PageEvent) {}
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {
        self.frames += 1;
    }
    fn pcm(&mut self, _first: u64, samples: &[i16]) {
        self.pcm.extend_from_slice(samples);
    }
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, _job: Job) {}
    fn download(&mut self, name: &str, bytes: Vec<u8>) {
        if name.ends_with(".snap") {
            self.snapshot = Some(bytes);
        }
    }
    fn storage_waits(&self) -> bool {
        false
    }
}

fn die() -> Option<(String, Vec<u8>)> {
    let die = support::die_or_skip("the app's work between slices")?;
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    Some((die.display().to_string(), bytes))
}

fn inputs(bytes: &[u8]) -> SessionInputs {
    SessionInputs {
        image: Some(Ok(bytes.to_vec())),
        builtin_signatures: true,
        ..SessionInputs::default()
    }
}

/// What a machine came to: its snapshot at the end, its die, its sound, its steps.
#[derive(PartialEq, Eq)]
struct End {
    snapshot: String,
    die: String,
    sound: String,
    steps: u64,
    /// The sound's samples handed on (not compared: the bare session's are read to the same length).
    heard: usize,
}

impl std::fmt::Debug for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "step {} snapshot {} die {} sound {}",
            self.steps, self.snapshot, self.die, self.sound
        )
    }
}

fn sha(b: &[u8]) -> String {
    ngfxe_digest::sha256_hex(b).to_string()
}

fn sound_of(pcm: &[i16]) -> String {
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    format!("{} samples {}", pcm.len(), sha(&bytes))
}

/// The driver's phone paced on a host whose clock moves `tick` µs per reading: its end, its options, the frames handed
/// on.
fn driven(path: &str, bytes: &[u8], tick: u64) -> (End, SessionOptions, u64) {
    let mut h = Clock::new(tick);
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(path.to_owned())));
    let dir = TempDir::new(&format!("app-work-{tick}")).expect("a scratch directory");
    let launch = Box::new(Launch {
        options,
        inputs: inputs(bytes),
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: dir.path().display().to_string(),
        keep: None,
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: true,
        keep_live: false,
        xlat_profiles: Vec::new(),
        plugs: Vec::new(),
        sensors: Vec::new(),
        takes: Vec::new(),
        sounds_kept: 20,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        ports: ngfxe_app_driver::driver::Ports::default(),
    });
    let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).unwrap());
    for _ in 0..SLICES {
        // the slices back to back, as the web worker runs them in one turn while behind real time
        if p.step(&mut h) == Next::Yield && p.may_run_on(&h) {
            p.run_on();
        }
    }
    p.command(PhoneCmd::Pause(true), &mut h);
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    let snapshot = h.snapshot.take().expect("the snapshot handed to the person");
    let end = End {
        snapshot: sha(&snapshot),
        die: sha(&ngfxe_app_driver::kept::medium(p.session())),
        sound: sound_of(&h.pcm),
        steps: p.session().steps(),
        heard: h.pcm.len(),
    };
    (end, p.session().options().clone(), h.frames)
}

/// The bare session over the same slices with the driver's options, handing no frame, status or sound anywhere; its
/// sound read as far as the driver handed it on (`heard` samples: the driver keeps the last chunk until it is whole).
fn bare(options: SessionOptions, bytes: &[u8], heard: usize) -> End {
    let mut s = Box::new(Session::open(options, inputs(bytes)).unwrap());
    let mut pcm = Vec::new();
    for _ in 0..SLICES {
        let _ = s.run(GuestDuration::Micros(SLICE_US));
        s.drain_audio(&mut pcm);
    }
    s.command(ngfxe_emu_proto::api::Command::Pause);
    s.command(ngfxe_emu_proto::api::Command::SaveSnapshot);
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let snapshot = events
        .iter()
        .find_map(|e| match e {
            Event::Snapshot(t) if t.cause == SnapshotCause::Command => Some(t.bytes.clone()),
            _ => None,
        })
        .expect("the bare session's snapshot");
    End {
        snapshot: sha(&snapshot),
        die: sha(&ngfxe_app_driver::kept::medium(&s)),
        sound: sound_of(&pcm[..heard.min(pcm.len())]),
        steps: s.steps(),
        heard,
    }
}

#[test]
fn the_app_s_work_between_slices_leaves_the_machine_as_a_bare_session_runs_it() {
    let Some((path, bytes)) = die() else { return };
    // a clock that races: every frame due at once, every status due, the pacer far behind
    let (racing, options, sent_racing) = driven(&path, &bytes, 20_000);
    // a slice of ~5 ms: the pacer behind, a frame held back two slices in three
    let (behind, _, sent_behind) = driven(&path, &bytes, 400);
    // a clock that barely moves: the pacer ahead, every step a sleep, the status read rarely
    let (ahead, _, sent_ahead) = driven(&path, &bytes, 1);
    let alone = bare(options, &bytes, racing.heard);
    eprintln!("frames handed on: {sent_racing} (a racing clock), {sent_behind} (behind), {sent_ahead} (ahead)");
    assert!(racing.heard > 0, "the boot's tune handed on");
    assert_eq!(racing, behind, "the host's clock moved the machine");
    assert_eq!(racing, ahead, "the host's clock moved the machine");
    assert_eq!(racing, alone, "the driver's work moved the machine");
}
