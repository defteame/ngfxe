// SPDX-License-Identifier: MPL-2.0

//! When a running phone's log lines reach the page: with its status, together, not each as it comes; at once from a
//! phone that does not run, and before the state it ends in. The folder's file has each at once, and both have the
//! same lines in the same order. On the synthetic test program (no firmware byte in git).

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

/// What the page was told, in its order.
#[derive(Debug, PartialEq, Eq)]
enum Told {
    Lines(usize),
    Status,
    State,
}

/// A host whose clock the test moves.
#[derive(Default)]
struct Window {
    now: u64,
    told: Vec<Told>,
    page: Vec<String>,
    file: Vec<String>,
}

impl Host for Window {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: PageEvent) {
        match e {
            PageEvent::Log { lines } => {
                self.told.push(Told::Lines(lines.len()));
                self.page.extend(lines);
            }
            PageEvent::Status(_) => self.told.push(Told::Status),
            PageEvent::State { .. } => self.told.push(Told::State),
            _ => {}
        }
    }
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

fn started(h: &mut Window) -> Box<Phone<TcpEndpoint>> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    options.board.id = Some(String::from("rm37"));
    let launch = Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        },
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: String::from("phone"),
        keep: None,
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
        fast_start: None,
        ports: Ports::default(),
    });
    match Phone::open(*launch, h) {
        Ok(p) => Box::new(p),
        Err(why) => panic!("the phone did not open: {why:?}"),
    }
}

#[test]
fn a_running_phone_s_lines_reach_the_page_with_its_status() {
    let mut h = Window::default();
    let mut p = started(&mut h);
    assert_eq!(h.page, h.file, "the start's lines, given before its state");
    let threads: Vec<_> = h.page.iter().filter(|l| l.starts_with("threads")).collect();
    assert_eq!(
        threads,
        ["threads   none"],
        "a phone with nothing beside its main thread"
    );
    let _ = p.step(&mut h);

    // three snapshots within a moment, a line or more of each
    h.told.clear();
    let had = h.page.len();
    for _ in 0..3 {
        p.command(PhoneCmd::SaveSnapshot, &mut h);
    }
    assert!(
        h.file.len() >= had + 3,
        "in the folder's file at once: {:?}",
        &h.file[had..]
    );
    assert_eq!(h.told, [], "nothing for the page before a status is due");
    h.now += 250_000;
    let _ = p.step(&mut h);
    let new = h.file.len() - had;
    assert_eq!(h.told, [Told::Lines(new), Told::Status], "all at once, then the status");
    assert_eq!(h.page, h.file, "the same lines, in the same order");

    // a paused phone's at once: no status is to come
    p.command(PhoneCmd::Pause(true), &mut h);
    assert_eq!(h.page, h.file, "the pause's own");
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    assert_eq!(h.page, h.file, "and what is done while it lasts");

    // and what still waits when it ends, before its state
    p.command(PhoneCmd::Pause(false), &mut h);
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    h.told.clear();
    p.command(PhoneCmd::Close, &mut h);
    assert_eq!(h.page, h.file, "nothing lost");
    let state = h.told.iter().position(|t| *t == Told::State);
    let lines = h.told.iter().rposition(|t| matches!(t, Told::Lines(_)));
    assert!(lines.is_some() && lines < state, "{:?}", h.told);
}
