// SPDX-License-Identifier: MPL-2.0

//! A phone that stood still while the computer's clock went on: its network has the computer's clock again as the phone
//! runs on, once. On the synthetic test program (no firmware byte in git).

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
use ngfxe_emu_testkit::synthetic;
use ngfxe_hostlink::TcpEndpoint;

/// The computer's clock as the phone starts, seconds since 1970.
const START: i64 = 1_790_000_000;

/// A host whose clocks the test moves, and the lines of its log.
struct Window {
    now: u64,
    unix: i64,
    file: Vec<String>,
}

impl Host for Window {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        self.unix
    }
    fn zone(&self) -> (i32, i32) {
        (120, 0)
    }
    fn post(&mut self, _e: PageEvent) {}
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
    fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        if let Job::Log { lines, .. } = job {
            self.file.extend(lines);
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// `lead`: a phone started again while its clock was that many seconds ahead, from a fast start.
fn started(h: &mut Window, tells: bool, lead: Option<u64>) -> Box<Phone<TcpEndpoint>> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    options.board.id = Some(String::from("rm37"));
    options.net.cell.clock_again = tells;
    let launch = Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        },
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: String::from("phone"),
        keep: Some((String::from("phone/upp.nor"), String::from("phone/rtc.txt"))),
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: lead,
        ports: Ports::default(),
    });
    match Phone::open(*launch, h) {
        Ok(p) => Box::new(p),
        Err(why) => panic!("the phone did not open: {why:?}"),
    }
}

/// The times the network's clock was set anew in what the phone ran since `had` lines of its log.
fn set_anew(h: &Window, had: usize) -> usize {
    h.file[had..]
        .iter()
        .filter(|l| l.contains("the network's clock is set anew"))
        .count()
}

/// Two hundred slices, four milliseconds each by both clocks.
fn runs(p: &mut Phone<TcpEndpoint>, h: &mut Window) {
    for _ in 0..200 {
        h.now += 4_000;
        let _ = p.step(h);
    }
}

fn stands_still(tells: bool) -> [usize; 4] {
    let mut h = Window {
        now: 0,
        unix: START,
        file: Vec::new(),
    };
    let mut p = started(&mut h, tells, None);
    runs(&mut p, &mut h);
    let start = set_anew(&h, 0);
    // the computer slept for three hours: no clock of the page's moved, only the time of day
    h.unix += 3 * 3_600;
    let had = h.file.len();
    runs(&mut p, &mut h);
    let slept = set_anew(&h, had);
    // a short pause, and a long one
    let mut pause = |s: i64| {
        p.command(PhoneCmd::Pause(true), &mut h);
        let _ = p.step(&mut h);
        h.unix += s;
        let had = h.file.len();
        p.command(PhoneCmd::Pause(false), &mut h);
        runs(&mut p, &mut h);
        set_anew(&h, had)
    };
    [start, slept, pause(20), pause(600)]
}

#[test]
fn the_network_has_the_computer_s_clock_again_once() {
    assert_eq!(stands_still(true), [0, 1, 0, 1]);
    assert_eq!(stands_still(false), [0; 4], "a session that may not log it");
}

/// How many seconds past the computer's clock the phone's is kept as of.
fn kept_ahead(p: &Phone<TcpEndpoint>, h: &Window) -> u64 {
    let kept = p.kept_with(h.unix);
    let (_, clock) = kept
        .iter()
        .find(|(p, _)| p.ends_with("rtc.txt"))
        .expect("its clock's file");
    ngfxe_host::rtc::ahead(&ngfxe_host::rtc::parse(clock).expect("the clock reads"), h.unix)
}

#[test]
fn a_fast_start_s_lead_is_over_once_the_phone_stood_still() {
    for tells in [true, false] {
        let mut h = Window {
            now: 0,
            unix: START,
            file: Vec::new(),
        };
        let mut p = started(&mut h, tells, Some(40));
        runs(&mut p, &mut h);
        let lead = kept_ahead(&p, &h);
        assert!(lead >= 40, "{lead} s: the start before was ahead by as much");
        h.unix += 59;
        runs(&mut p, &mut h);
        assert_eq!(kept_ahead(&p, &h), lead, "it stood still for less than a minute");
        h.unix += 60;
        runs(&mut p, &mut h);
        assert_eq!(kept_ahead(&p, &h), 0, "it stood still for a minute");
    }
}
