// SPDX-License-Identifier: MPL-2.0

//! A run that ends by itself, through the driver, on the synthetic test program (no firmware byte in git): the last
//! status the page hears is of the run's end, however short after the one before, and no status's clock goes back.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::large_stack_frames,
    reason = "a session's options and inputs on the test thread's stack"
)]

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::PhoneState;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_testkit::synthetic;
use ngfxe_hostlink::TcpEndpoint;

/// The run: about 115 ms of the phone's time, less than lies between two statuses with nothing new, and its end.
const SCRIPT: &str = "wait 3M\nend\n";
/// The wall time between two steps, microseconds: a slice's.
const STEP_US: u64 = 4_000;

/// A page that keeps the clock of each status it hears, and whether the run has ended.
#[derive(Default)]
struct Page {
    now: u64,
    clocks: Vec<u64>,
    ended: bool,
}

impl Host for Page {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: PageEvent) {
        match e {
            PageEvent::Status(s) => self.clocks.push(s.guest_ms),
            PageEvent::State {
                state: PhoneState::Ended(_),
            } => self.ended = true,
            _ => {}
        }
    }
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
    fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, _job: Job) {}
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

fn opened(h: &mut Page) -> Box<Phone<TcpEndpoint>> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    options.board.id = Some(String::from("rm37"));
    options.outputs.quiet = true;
    options.scripts.scenario = Some(HostPath(String::from("end.scn")));
    let launch = Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            scenario: Some(Ok(String::from(SCRIPT))),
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
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports: Ports::default(),
        left: None,
    });
    match Phone::open(*launch, h) {
        Ok(p) => Box::new(p),
        Err(why) => panic!("the phone did not open: {why:?}"),
    }
}

#[test]
fn the_last_status_is_of_the_run_s_end() {
    let mut h = Page::default();
    let mut p = opened(&mut h);
    while !h.ended {
        assert!(h.now < 2_000_000, "no end after two seconds");
        h.now += STEP_US;
        let _ = p.step(&mut h);
    }
    let end = p.session().status().guest_us / 1_000;
    assert!(end > 50, "the run ended at {end} ms, too near its start to tell");
    assert_eq!(h.clocks.last(), Some(&end), "{:?}", h.clocks);
    // the page takes a clock that goes back for a snapshot loaded
    assert!(h.clocks.is_sorted(), "{:?}", h.clocks);
}
