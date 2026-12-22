// SPDX-License-Identifier: MPL-2.0

//! What a phone asked of the internet and of the relay is answered to that run of it alone. A phone's network numbers
//! its requests and links itself, so an answer that comes late, to a phone that was stopped or that went back to a
//! snapshot, would pass for one the next phone waits for. The session says which answers reached it (nothing waits for
//! them here, so it names each one it drops). And a phone that goes on from a snapshot is told at once that the
//! connections open in it are gone, where it would wait for each until its idle limit.
//!
//! The phone's program does nothing (no firmware byte in git).

#![allow(
    clippy::large_stack_frames,
    reason = "a session's options and inputs on the test thread's stack"
)]

use std::cell::Cell;

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, Internet, SessionOptions};
use ngfxe_emu_proto::payload::{NetAnswer, NetOutcome, RelayAnswer, RelayAsk};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_state::d4sn;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_ipnet::relay::{Ask, Kind, Link, Relay, State};

/// A host with an internet and a relay whose answers are the test's.
#[derive(Default)]
struct Net {
    now: Cell<u64>,
    pages: Vec<NetAnswer>,
    links: Vec<RelayAnswer>,
    /// The links the phone asked to have opened.
    opens: Vec<u32>,
    lines: Vec<String>,
    snapshot: Option<Vec<u8>>,
}

impl Net {
    /// An answer of each comes for whoever asked last.
    fn come(&mut self) {
        self.pages.push(NetAnswer {
            id: 7,
            outcome: NetOutcome::Resolved,
        });
        self.links.push(RelayAnswer::Opened { id: 9 });
    }
}

impl Host for Net {
    fn wall_us(&self) -> u64 {
        self.now.set(self.now.get() + 1_000);
        self.now.get()
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: PageEvent) {
        if let PageEvent::Log { lines } = e {
            self.lines.extend(lines);
        }
    }
    fn frame(&mut self, _: &FrameHeader, _: &[u8]) {}
    fn pcm(&mut self, _: u64, _: &[i16], _: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        if let Job::Snapshot { bytes, .. } = job {
            self.snapshot = Some(bytes);
        }
    }
    fn download(&mut self, _: &str, _: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
    fn internet_answers(&mut self, out: &mut Vec<NetAnswer>) {
        out.append(&mut self.pages);
    }
    fn relay(&mut self, a: RelayAsk) -> Result<(), String> {
        if let RelayAsk::Open { id, .. } = a {
            self.opens.push(id);
        }
        Ok(())
    }
    fn relay_answers(&mut self, out: &mut Vec<RelayAnswer>) {
        out.append(&mut self.links);
    }
    fn network_flush(&mut self) {
        self.pages.clear();
        self.links.clear();
    }
}

/// A phone that has the internet and the relay through the host, its program one branch to itself; started, or going on
/// from the snapshot `from`.
fn opened(h: &mut Net, from: Option<Vec<u8>>) -> Box<Phone<TcpEndpoint>> {
    let mut program = vec![0xFF; 0x300];
    program[0x100..0x104].copy_from_slice(&0xEAFF_FFFE_u32.to_be_bytes());
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    options.board.id = Some(String::from("rm37"));
    options.net.cell.gprs = true;
    options.net.cell.internet = Internet::Host;
    options.net.cell.relay = true;
    options.snapshots.restore = from.is_some().then(|| HostPath(String::from("phone.snap")));
    let launch = Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(program)),
            restore: from.map(Ok),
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

/// The phone's next slices, and the status after them: the lines they logged go to the page with it.
fn slices(p: &mut Phone<TcpEndpoint>, h: &mut Net) {
    for _ in 0..4 {
        let _ = p.step(h);
    }
    h.now.set(h.now.get() + 1_000_000);
    let _ = p.step(h);
}

/// The internet's and the relay's answers that reached the phone in its next slices.
fn reached(p: &mut Phone<TcpEndpoint>, h: &mut Net) -> [usize; 2] {
    h.lines.clear();
    slices(p, h);
    ["internet's answer to request 7 ", "the host opened link 9 "]
        .map(|what| h.lines.iter().filter(|l| l.contains(what)).count())
}

#[test]
fn a_late_answer_reaches_no_other_run_of_a_phone_and_its_own_always() {
    let mut h = Net::default();
    // what a phone before this one had asked for
    h.come();
    let mut p = opened(&mut h, None);
    assert_eq!(reached(&mut p, &mut h), [0, 0], "asked by the phone before");

    h.come();
    assert_eq!(reached(&mut p, &mut h), [1, 1], "the running phone's own");
    h.come();
    p.command(PhoneCmd::Pause(true), &mut h);
    let _ = p.step(&mut h);
    p.command(PhoneCmd::Pause(false), &mut h);
    assert_eq!(reached(&mut p, &mut h), [1, 1], "after a pause");
    h.come();
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    assert_eq!(reached(&mut p, &mut h), [1, 1], "with a snapshot saved meanwhile");
    let snapshot = h.snapshot.take().expect("the snapshot, handed to the host");
    h.come();
    assert!(p.load("no.snap", vec![0; 64], &mut h).is_some(), "no snapshot");
    assert_eq!(reached(&mut p, &mut h), [1, 1], "after a load that was refused");

    h.come();
    assert!(p.load("phone.snap", snapshot, &mut h).is_none(), "loaded");
    assert_eq!(
        reached(&mut p, &mut h),
        [0, 0],
        "asked before the phone went back to the snapshot"
    );
    h.come();
    assert_eq!(reached(&mut p, &mut h), [1, 1], "its own again");

    // a phone that stops ends its connections then, not when the next one starts
    h.come();
    p.close(&mut h);
    assert!(h.pages.is_empty() && h.links.is_empty());
}

/// The relay's section in a snapshot.
const RELAY: &str = "net.relay";

/// `file` with connections of the phone's in it: a flow (1) and a connection it waits for (2), which the host carries,
/// and one it has yet to ask the host for (3).
fn with_links(file: &[u8]) -> Vec<u8> {
    let f = d4sn::File::parse(file, "the snapshot").unwrap();
    let link = |id, kind, state| Link {
        id,
        kind,
        state,
        phone: [10, 0, 0, 2],
        phone_port: 5000 + id as u16,
        addr: [198, 51, 100, 1],
        port: 7000,
        since: f.info.tick,
        last: f.info.tick,
        ..Link::default()
    };
    let mut relay = Relay {
        links: vec![
            link(1, Kind::Udp, State::Open),
            link(2, Kind::Tcp, State::Opening),
            link(3, Kind::Tcp, State::Opening),
        ],
        asks: vec![Ask::Open {
            id: 3,
            addr: [198, 51, 100, 1],
            port: 7000,
        }],
        next_id: 4,
        ..Relay::default()
    };
    let octets = ngfxe_emu_state::save(RELAY, &mut relay).unwrap();
    // the section's octets in place of the ones there, after their length
    let old = f.section(RELAY).expect("the relay's section");
    let (from, to) = (old.start as usize, (old.start + old.length) as usize);
    let mut payload = file[d4sn::HEADER_BYTES..from - 8].to_vec();
    payload.extend((octets.len() as u64).to_le_bytes());
    payload.extend(octets);
    payload.extend(&file[to..]);
    d4sn::write_v(d4sn::version_of(file).unwrap(), &f.info, &payload)
}

/// The connections the phone is told are gone in its next slices, and the ones it asks the host for.
fn told_and_asked(p: &mut Phone<TcpEndpoint>, h: &mut Net) -> (Vec<u32>, Vec<u32>) {
    slices(p, h);
    let told = |l: &String| {
        let (_, rest) = l.split_once("the relay: link ")?;
        rest.split_once(" gone: ")?.0.parse().ok()
    };
    let gone = h.lines.iter().filter_map(told).collect();
    h.lines.clear();
    (gone, core::mem::take(&mut h.opens))
}

#[test]
fn a_phone_from_a_snapshot_is_told_that_its_connections_are_gone() {
    let mut h = Net::default();
    let mut p = opened(&mut h, None);
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    assert_eq!(told_and_asked(&mut p, &mut h), (vec![], vec![]), "it has none");
    let snapshot = with_links(&h.snapshot.take().expect("the snapshot, handed to the host"));

    assert!(p.load("phone.snap", snapshot.clone(), &mut h).is_none(), "loaded");
    assert_eq!(
        told_and_asked(&mut p, &mut h),
        (vec![1, 2], vec![3]),
        "the running phone, gone back"
    );
    p.close(&mut h);
    let mut p = opened(&mut h, Some(snapshot));
    assert_eq!(
        told_and_asked(&mut p, &mut h),
        (vec![1, 2], vec![3]),
        "a phone started from it"
    );
}
