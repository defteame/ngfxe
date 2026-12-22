// SPDX-License-Identifier: MPL-2.0

//! *Buzzer sound* (`PhoneOptions::buzzer`) from the app to the phone, through the driver, on the synthetic test
//! program (no firmware byte in git): a phone with a buzzer starts with its options' choice, also from a snapshot, and
//! takes another while it runs, heard at once, not after the sound the host has queued; a snapshot loaded into it
//! changes nothing of it. A phone without a buzzer has none to set.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::large_stack_frames,
    reason = "a session's options and inputs on the test thread's stack"
)]

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::surface::BuzzerTone;
use ngfxe_emu_testkit::synthetic;
use ngfxe_hostlink::TcpEndpoint;

/// A board with a buzzer.
const WITH: &str = "nhm7-0801";
/// One without.
const WITHOUT: &str = "rm37";

/// A host that keeps the last snapshot handed to the person, and counts how often its queued sound was cut short.
#[derive(Default)]
struct Window {
    now: u64,
    snapshot: Option<Vec<u8>>,
    cuts: u32,
}

impl Host for Window {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _e: PageEvent) {}
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
    fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn audio_key(&mut self) {
        self.cuts += 1;
    }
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

/// A phone on `board` started with its options' `buzzer`, from `snapshot` where one is given.
fn started(board: &str, buzzer: BuzzerChoice, snapshot: Option<Vec<u8>>, h: &mut Window) -> Box<Phone<TcpEndpoint>> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    options.board.id = Some(board.to_owned());
    options.outputs.quiet = true;
    options.snapshots.restore = snapshot.is_some().then(|| HostPath(String::from("a.snap")));
    let launch = Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            restore: snapshot.map(Ok),
            ..SessionInputs::default()
        },
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: String::from("phone"),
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
        sounds_kept: 0,
        buzzer,
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports: Ports::default(),
    });
    match Phone::open(*launch, h) {
        Ok(p) => Box::new(p),
        Err(why) => panic!("the phone did not open: {why:?}"),
    }
}

#[test]
fn a_buzzer_sounds_as_the_phone_s_options_say_from_its_start_and_while_it_runs() {
    let mut h = Window::default();
    let mut p = started(WITH, BuzzerChoice::default(), None, &mut h);
    assert_eq!(p.session().buzzer_tone(), Some(BuzzerTone::Bright), "a new phone's");
    for _ in 0..4 {
        h.now += 4_000;
        let _ = p.step(&mut h);
    }
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    let snapshot = h.snapshot.take().expect("the snapshot handed to the person");
    assert_eq!(h.cuts, 0, "the sound queued so far, left alone");
    // the other while it runs and back, each heard at once, each with that snapshot loaded into the phone, and each
    // kept and the phone started again, anew and from the snapshot: always the person's
    for (cuts, choice, tone) in [
        (1, BuzzerChoice::Softer, BuzzerTone::Soft),
        (2, BuzzerChoice::Brighter, BuzzerTone::Bright),
    ] {
        p.command(PhoneCmd::Buzzer(choice), &mut h);
        assert_eq!(p.session().buzzer_tone(), Some(tone), "changed while it runs");
        assert_eq!(h.cuts, cuts, "what was queued with the other one, cut short");
        assert_eq!(p.load("a.snap", snapshot.clone(), &mut h), None);
        assert_eq!(p.session().buzzer_tone(), Some(tone), "after a load");
        for from in [None, Some(snapshot.clone())] {
            let what = if from.is_some() { "from a snapshot" } else { "anew" };
            let again = started(WITH, choice, from, &mut h);
            assert_eq!(again.session().buzzer_tone(), Some(tone), "started {what}");
        }
    }
}

#[test]
fn a_phone_without_a_buzzer_has_none_to_set() {
    let mut h = Window::default();
    let mut p = started(WITHOUT, BuzzerChoice::Brighter, None, &mut h);
    assert_eq!(p.session().buzzer_tone(), None);
    p.command(PhoneCmd::Buzzer(BuzzerChoice::Softer), &mut h);
    assert_eq!(p.session().buzzer_tone(), None);
    assert_eq!(h.cuts, 0, "its queued sound left alone");
}
