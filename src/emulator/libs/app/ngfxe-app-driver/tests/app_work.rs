// SPDX-License-Identifier: MPL-2.0

//! The paced app's work between slices touches nothing of the machine: the frames handed on at the display's rate
//! rather than every slice, the status, the sound's hand-ons, the slices run back to back in one turn while behind
//! real time. However the host's clock makes the slices fall, the machine at a step is the one a bare session comes
//! to there. The driver's phone runs over the RH-20 04.08 die's first guest seconds, the start-up tune among them
//! (HLE mode: the work between slices is the same in either mode), on three hosts (a racing clock with every frame
//! and status due and the pacer far behind; one a little behind real time, a frame held back for the slices after it;
//! one whose clock barely moves, every step a sleep), against the bare session in 4 ms slices with the driver's
//! options. Each machine's snapshot at the same step (the whole machine, its die's written chunks among it) and the
//! sound every run handed on are the same bytes. Skips loudly without the die (RH-20 04.08's newest in the cache of
//! `ngfxe factory`), and fails instead under `NGFXE_REQUIRE_CORPUS`.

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
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions, SnapshotPoint};
use ngfxe_emu_proto::payload::SnapshotCause;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs, snap_path};
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::scratch::TempDir;

/// The slices a run takes at most: 2.4 guest seconds of 4 ms (the boot's first screens and its tune).
const SLICES: usize = 600;
/// Where the machines are compared, guest microseconds: inside what the slowest run covers in [`SLICES`].
const AT_US: u64 = 2_300_000;
/// The snapshot files' name (`--snapshot-out`): the snapshot at the step is `at-<step>.snap`, handed to the host to
/// write (nothing is written).
const AT_FILE: &str = "at.snap";

/// A host whose clock moves `tick` microseconds at every reading; what the driver hands it, kept.
struct Clock {
    now: Cell<u64>,
    tick: u64,
    frames: u64,
    keys_down: Vec<u16>,
    pcm: Vec<i16>,
    /// The last status's `no_sound`, and the phone's log's lines on the sound output.
    no_sound: String,
    sound_said: Vec<String>,
    /// The snapshot at the step: its file's name and its bytes.
    at: Option<(String, Vec<u8>)>,
}

impl Clock {
    fn new(tick: u64) -> Clock {
        Clock {
            now: Cell::new(1_000_000),
            tick,
            frames: 0,
            keys_down: Vec::new(),
            pcm: Vec::new(),
            no_sound: String::new(),
            sound_said: Vec::new(),
            at: None,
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
    fn post(&mut self, e: PageEvent) {
        match e {
            PageEvent::Status(s) => {
                self.keys_down.clone_from(&s.keys_down);
                self.no_sound.clone_from(&s.no_sound);
            }
            PageEvent::Log { lines } => self.sound_said.extend(
                lines
                    .into_iter()
                    .filter(|l| l.starts_with("SOUND     ") && l.contains("sound output")),
            ),
            _ => {}
        }
    }
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {
        self.frames += 1;
    }
    fn pcm(&mut self, _first: u64, samples: &[i16], _side: &[i16]) {
        self.pcm.extend_from_slice(samples);
    }
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        if let Job::Write { path, bytes } = job
            && path.starts_with("at-")
        {
            self.at = Some((path, bytes));
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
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

/// The die's options, with a snapshot at `at` steps when given.
fn options(path: &str, at: Option<u64>) -> SessionOptions {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(path.to_owned())));
    if let Some(at) = at {
        options.snapshots.at = vec![SnapshotPoint { event: None, at }];
        options.snapshots.out = Some(HostPath(String::from(AT_FILE)));
    }
    options
}

/// What a machine came to: its snapshot at the step and the step it was taken at (its file's name), its sound, and the
/// slices it took to get there.
struct End {
    taken: String,
    snapshot: String,
    pcm: Vec<i16>,
    slices: usize,
}

impl End {
    /// The snapshot and its step, the sound's first `heard` samples.
    fn of(&self, heard: usize) -> (&str, &str, String) {
        (&self.taken, &self.snapshot, sound_of(&self.pcm[..heard]))
    }
}

fn sha(b: &[u8]) -> String {
    ngfxe_digest::sha256_hex(b).to_string()
}

fn sound_of(pcm: &[i16]) -> String {
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    format!("{} samples {}", pcm.len(), sha(&bytes))
}

fn launch_for(path: &str, bytes: &[u8], dir: &std::path::Path, at: Option<u64>) -> Box<Launch> {
    Box::new(Launch {
        options: options(path, at),
        inputs: inputs(bytes),
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: dir.display().to_string(),
        keep: None,
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: true,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 20,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports: ngfxe_app_driver::driver::Ports::default(),
    })
}

/// The driver's phone paced on a host whose clock moves `tick` µs per reading, to the snapshot at `at` steps: its end,
/// its options, the frames handed on.
fn driven(path: &str, bytes: &[u8], tick: u64, at: u64) -> (End, SessionOptions, u64) {
    let mut h = Clock::new(tick);
    let dir = TempDir::new(&format!("app-work-{tick}")).expect("a scratch directory");
    let launch = launch_for(path, bytes, dir.path(), Some(at));
    let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).unwrap());
    let mut slices = 0;
    while h.at.is_none() && slices < SLICES {
        // the slices back to back, as the web worker runs them in one turn while behind real time
        if p.step(&mut h) == Next::Yield && p.may_run_on(&h) {
            p.run_on();
        }
        slices += 1;
    }
    let (taken, snapshot) = h.at.take().expect("the snapshot at the step handed to the host");
    let end = End {
        taken,
        snapshot: sha(&snapshot),
        pcm: std::mem::take(&mut h.pcm),
        slices,
    };
    (end, p.session().options().clone(), h.frames)
}

/// The bare session in 4 ms slices with the driver's options to its snapshot at the step, handing no frame, status or
/// sound anywhere.
fn bare(options: SessionOptions, bytes: &[u8]) -> End {
    let mut s = Box::new(Session::open(options, inputs(bytes)).unwrap());
    let mut pcm = Vec::new();
    let mut events = Vec::new();
    for slices in 1..=SLICES {
        let _ = s.run(GuestDuration::Micros(SLICE_US));
        s.drain_audio(&mut pcm);
        s.drain_events(&mut events);
        let at = events.iter().find_map(|e| match e {
            Event::Snapshot(t) if matches!(t.cause, SnapshotCause::Point(_)) => Some((t.step, sha(&t.bytes))),
            _ => None,
        });
        if let Some((step, snapshot)) = at {
            return End {
                taken: snap_path(AT_FILE, step),
                snapshot,
                pcm,
                slices,
            };
        }
        events.clear();
    }
    panic!("the bare session's snapshot at the step");
}

#[test]
fn the_app_s_work_between_slices_leaves_the_machine_as_a_bare_session_runs_it() {
    let Some((path, bytes)) = die() else { return };
    let hz = Session::open(options(&path, None), inputs(&bytes))
        .unwrap()
        .machine_hz();
    let at = AT_US * hz / 1_000_000;
    // a clock that races: every frame due at once, every status due, the pacer far behind
    let (racing, options, sent_racing) = driven(&path, &bytes, 20_000, at);
    // a slice of ~5 ms: the pacer behind, a frame held back two slices in three
    let (behind, _, sent_behind) = driven(&path, &bytes, 400, at);
    // a clock that barely moves: the pacer ahead, every step a sleep, the status read rarely
    let (ahead, _, sent_ahead) = driven(&path, &bytes, 1, at);
    let alone = bare(options, &bytes);
    eprintln!(
        "slices to the step: {} (a racing clock), {} (behind), {} (ahead), {} (the bare session); frames handed on: \
         {sent_racing}, {sent_behind}, {sent_ahead}",
        racing.slices, behind.slices, ahead.slices, alone.slices
    );
    // the sound as far as every run handed it on (the driver keeps the last chunk until it is whole)
    let heard = [&racing, &behind, &ahead, &alone]
        .iter()
        .map(|e| e.pcm.len())
        .min()
        .unwrap_or(0);
    assert!(heard > 0, "the boot's tune handed on");
    assert_eq!(racing.of(heard), behind.of(heard), "the host's clock moved the machine");
    assert_eq!(racing.of(heard), ahead.of(heard), "the host's clock moved the machine");
    assert_eq!(racing.of(heard), alone.of(heard), "the driver's work moved the machine");
}

/// A phone far behind real time runs its slices as short as one on time: a picture, a key and a block made on a second
/// worker are handed over between slices, so longer ones showed a late phone's pictures seldom and took its keys late.
#[test]
fn a_phone_behind_real_time_runs_slices_as_short_as_ever() {
    let Some((path, bytes)) = die() else {
        return;
    };
    // a clock that races: the pacer far behind from the first slice on
    let mut h = Clock::new(20_000);
    let dir = TempDir::new("app-late-slices").unwrap();
    let launch = launch_for(&path, &bytes, dir.path(), None);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).unwrap());
    let mut longest = 0;
    for _ in 0..200 {
        let from = p.session().status().guest_us;
        assert_eq!(p.step(&mut h), Next::Yield, "behind real time: no sleep");
        longest = longest.max(p.session().status().guest_us - from);
    }
    // the instruction a slice ends in may run a little past it
    assert!(
        (SLICE_US..SLICE_US + 500).contains(&longest),
        "the longest slice behind real time: {longest} us of guest time"
    );
}

/// A phone that falls behind before its tune begins doesn't make the lost time up under it: the tune, queued as a sound
/// after a silence is, is heard no further behind the picture than the queue's length, as where the phone kept up.
#[test]
fn time_lost_before_a_sound_is_not_made_up_under_it() {
    const QUEUE_US: u64 = 400_000;
    let Some((path, bytes)) = die() else {
        return;
    };
    // when the tune begins, and how far behind the picture it is heard at most: a machine faster than real time (a 4 ms
    // slice in about 2.5 ms), the clock ahead by 350 ms once at `stall` of the phone's time
    let played = |stall: Option<u64>| {
        let mut h = Clock::new(200);
        let dir = TempDir::new("app-late-sound").unwrap();
        let launch = launch_for(&path, &bytes, dir.path(), None);
        let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).unwrap());
        p.audio_queue(400);
        let (mut stall, mut begins, mut behind) = (stall, None, 0);
        while p.session().status().guest_us < 4_000_000 {
            let guest = p.session().status().guest_us;
            if stall.take_if(|at| guest >= *at).is_some() {
                h.now.set(h.now.get() + 350_000);
            }
            if let Next::Sleep(us) = p.step(&mut h) {
                h.now.set(h.now.get() + us);
            }
            if begins.is_none() && h.pcm.iter().any(|v| v.unsigned_abs() >= 256) {
                begins = Some(guest);
            }
            behind = behind.max(p.sound_lag_us(&h).unwrap_or(0));
        }
        (begins.expect("the tune"), behind)
    };
    let (begins, kept_up) = played(None);
    assert!(
        (QUEUE_US - 30_000..=QUEUE_US + 40_000).contains(&kept_up),
        "the tune queued: {kept_up} us behind"
    );
    let (_, late) = played(Some(begins - 100_000));
    eprintln!("the tune begins at {begins} us; heard {kept_up} us behind the picture, {late} us after a stall");
    assert!(
        late <= QUEUE_US + 40_000,
        "the lost time made up under the tune: {late} us behind"
    );
}

/// A computer without a sound output: the phone runs on, every status says why it is not heard, and the phone's log has
/// one line when the output went and one when it was back.
#[test]
fn a_computer_without_a_sound_output_is_said_and_the_phone_runs_on() {
    let Some((path, bytes)) = die() else {
        return;
    };
    let mut h = Clock::new(400);
    let dir = TempDir::new("app-no-output").unwrap();
    let launch = launch_for(&path, &bytes, dir.path(), None);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).unwrap());
    let gone = "no default output device";
    for why in ["", gone, gone, ""] {
        let from = p.session().status().guest_us;
        p.sound_unheard(&mut h, why);
        assert_eq!(h.no_sound, why, "said at once");
        for _ in 0..50 {
            let _ = p.step(&mut h);
        }
        assert_eq!(h.no_sound, why, "in the statuses after it too");
        assert!(p.session().status().guest_us > from, "the phone runs on");
    }
    assert_eq!(
        h.sound_said,
        [
            "SOUND     no sound output on this computer: no default output device",
            "SOUND     the computer's sound output is back",
        ]
    );
}

/// The first input after a load can arrive before the next slice. Give the key a full minimum
/// starting from the restored clock and check the release against the host's status.
#[test]
fn a_key_before_the_first_slice_after_a_restore_uses_the_restored_clock() {
    use ngfxe_app_model::command::PhoneCmd;
    use ngfxe_app_model::input::MIN_HOLD_MS;
    use ngfxe_app_model::keycode::{Code, Mods};
    use ngfxe_app_shell::image::{PhoneImage, identify_file};

    let Some((path, bytes)) = die() else {
        return;
    };
    let mut h = Clock::new(400);
    let dir = TempDir::new("app-key-time").unwrap();
    let mut launch = launch_for(&path, &bytes, dir.path(), None);
    let hz = Session::open(launch.options.clone(), inputs(&bytes))
        .unwrap()
        .machine_hz();
    launch.options.snapshots.at = vec![SnapshotPoint {
        event: None,
        at: hz / 10,
    }];
    launch.options.snapshots.out = Some(HostPath(String::from(AT_FILE)));
    let mut image = PhoneImage::at(std::path::Path::new(&path));
    identify_file(&mut image, &bytes);
    launch.face = image.machine.unwrap().face;
    let key = launch.face.key("5").unwrap();
    let face = launch.face.clone();
    let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).unwrap());
    for _ in 0..SLICES {
        if p.session().status().guest_us >= 350_000 {
            break;
        }
        let _ = p.step(&mut h);
    }
    assert!(p.session().status().guest_us >= 350_000);
    let (name, snapshot) = h.at.take().unwrap();
    let tap = |p: &mut Phone<TcpEndpoint>, h: &mut Clock| {
        for down in [true, false] {
            p.command(
                PhoneCmd::Key {
                    code: Code::Digit5,
                    mods: Mods::NONE,
                    typed: None,
                    down,
                    repeat: false,
                },
                h,
            );
        }
    };
    // Both an emitted press and a queued tap must disappear on a successful restore.
    tap(&mut p, &mut h);
    tap(&mut p, &mut h);
    let before = p.session().status().epoch;
    assert_eq!(p.load(&name, snapshot.clone(), &mut h), None);
    assert_ne!(p.session().status().epoch, before);
    let check = |p: &mut Phone<TcpEndpoint>, h: &mut Clock| {
        let origin = p.session().status().guest_us / 1_000;
        assert_eq!(origin, 100);
        assert!(h.keys_down.is_empty());
        tap(p, h);
        // A refused load must leave the pending release alone.
        let epoch = p.session().status().epoch;
        assert!(p.load("invalid.snap", vec![0], h).is_some());
        assert_eq!(p.session().status().epoch, epoch);
        for _ in 0..SLICES {
            let _ = p.step(h);
            let elapsed = p.session().status().guest_us / 1_000 - origin;
            let held = h.keys_down.iter().any(|k| usize::from(*k) == key);
            assert_eq!(held, elapsed < MIN_HOLD_MS, "key on the restored clock at {elapsed} ms");
            if elapsed >= 2 * MIN_HOLD_MS {
                return;
            }
        }
        panic!("the phone did not reach the key's release");
    };
    check(&mut p, &mut h);
    drop(p);

    // A new window opening the same state also begins at the saved time.
    let mut launch = launch_for(&path, &bytes, dir.path(), None);
    launch.options.snapshots.restore = Some(HostPath(name));
    launch.inputs.restore = Some(Ok(snapshot));
    launch.face = face;
    let mut h = Clock::new(400);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(*launch, &mut h).unwrap());
    check(&mut p, &mut h);
}
