// SPDX-License-Identifier: MPL-2.0

//! The PC tools' links of a running phone, on the RH-20 04.08 die: a link that cannot open never holds the phone up, a
//! link moves and closes while the phone runs, a tool is answered through it, a web request is not, and the replay log
//! opens a link only where the run did. Skips loudly without the die (`support::die_or_skip`).

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    reason = "a trial: its sockets, its words; a session's options and inputs on the test thread's stack"
)]

mod support;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::{PhoneCmd, PhoneState};
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::links::{LinkStatus, LinksView};
use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::common::{HostPath, LinkId};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;

/// A version request, as `ngfxe fbus identify` and gnokii send it.
const IDENTIFY: [u8; 16] = [
    0x1E, 0x00, 0x0C, 0x1B, 0x00, 0x08, 0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60, 0x12, 0x75,
];

/// The host: the wall's own clock, the links' last status, the replay log's bytes.
struct Window {
    t0: Instant,
    links: LinksView,
    lines: Vec<String>,
    replay: Vec<u8>,
    state: Option<PhoneState>,
    /// The phone's own time, as its last status said.
    guest_ms: u64,
    notices: Vec<String>,
}

impl Window {
    fn new() -> Window {
        Window {
            t0: Instant::now(),
            links: LinksView::default(),
            lines: Vec::new(),
            replay: Vec::new(),
            state: None,
            guest_ms: 0,
            notices: Vec::new(),
        }
    }
}

impl Host for Window {
    fn wall_us(&self) -> u64 {
        u64::try_from(self.t0.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: PageEvent) {
        match e {
            PageEvent::Status(s) => {
                self.links = s.links.clone();
                self.guest_ms = s.guest_ms;
            }
            PageEvent::Log { lines } => self.lines.extend(lines),
            PageEvent::State { state } => self.state = Some(state),
            PageEvent::Notice(n) => self.notices.push(n.text),
            _ => {}
        }
    }
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
    fn pcm(&mut self, _first: u64, _samples: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        match job {
            Job::ReplayOpen { header, .. } => self.replay = header,
            Job::Replay(b) => self.replay.extend(b),
            _ => {}
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

fn open(path: &str, bytes: &[u8], fbus: &str, dsp: DspChoice, h: &mut Window) -> Phone<TcpEndpoint> {
    let mut options = SessionOptions::default();
    options.machine.dsp = dsp;
    options.media.image = Some(ImageSource::Flash(HostPath(path.to_owned())));
    options.links.fbus_tcp = (!fbus.is_empty()).then(|| fbus.to_owned());
    let ports = Ports::take(&mut options, Vec::new());
    let launch = Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes.to_vec())),
            builtin_signatures: true,
            ..SessionInputs::default()
        },
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: String::from("phone"),
        keep: None,
        as_kept: true,
        replay: Some(String::from("phone/replay")),
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        plugs: Vec::new(),
        sensors: Vec::new(),
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        ports,
    });
    Phone::<TcpEndpoint>::open(*launch, h).expect("the phone opens, whatever its links do")
}

/// Steps the phone until `done` or `limit` of wall; whether it came to be.
fn until(p: &mut Phone<TcpEndpoint>, h: &mut Window, limit: Duration, mut done: impl FnMut(&Window) -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < limit {
        let _ = p.step(h);
        if done(h) {
            return true;
        }
    }
    false
}

/// What the phone sent a client that asks `request` while the phone runs, until it has said its version or `limit` has
/// gone.
fn ask(
    p: &mut Phone<TcpEndpoint>,
    h: &mut Window,
    addr: &str,
    request: &[u8],
    want: &[u8; 5],
    limit: Duration,
) -> Vec<u8> {
    let mut tool = TcpStream::connect(addr).expect("connects");
    tool.set_nonblocking(true).expect("non-blocking");
    tool.write_all(request).expect("sends");
    let mut got = Vec::new();
    let mut asked = Instant::now();
    let _ = until(p, h, limit, |_| {
        let mut b = [0u8; 512];
        while let Ok(n @ 1..) = tool.read(&mut b) {
            got.extend_from_slice(&b[..n]);
        }
        if asked.elapsed() > Duration::from_secs(3) {
            let _ = tool.write_all(request); // the phone is still starting: again, as gnokii does
            asked = Instant::now();
        }
        got.windows(5).any(|w| w == want)
    });
    got
}

#[test]
fn a_link_never_holds_the_phone_up_and_changes_while_it_runs() {
    let Some(die) = support::die_or_skip("the PC tools' links of a running phone") else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let path = die.display().to_string();
    let mut h = Window::new();

    // the port is another program's: the phone starts and runs without the link, and says why
    let other = TcpListener::bind("127.0.0.1:0").expect("another program");
    let port = other.local_addr().expect("its address").port();
    let mut p = open(&path, &bytes, &port.to_string(), DspChoice::default(), &mut h);
    assert_eq!(h.links.fbus.state, LinkStatus::PortTaken { port });
    assert!(
        until(&mut p, &mut h, Duration::from_secs(5), |h| h.t0.elapsed()
            > Duration::from_millis(200)),
        "it runs"
    );
    let (header, _) = ngfxe_emu_proto::decode_replay(&h.replay).expect("its replay log so far");
    assert!(
        header.options.links.fbus_tcp.is_none(),
        "the session was opened without the link"
    );

    // a free port instead, while it runs: the link joins the session and a tool is answered
    p.command(
        PhoneCmd::Links {
            listen: [String::from("127.0.0.1:0"), String::new()],
            log: false,
        },
        &mut h,
    );
    let LinkStatus::Listening { addr } = h.links.fbus.state.clone() else {
        panic!("listening: {:?}", h.links);
    };
    let got = ask(&mut p, &mut h, &addr, &IDENTIFY, b"RH-20", Duration::from_secs(120));
    assert!(
        got.windows(5).any(|w| w == b"RH-20"),
        "the phone's version: {} byte(s)",
        got.len()
    );

    // a web request at the same port: nothing comes back, and it is counted
    let mut request = format!("POST / HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 16\r\n\r\n").into_bytes();
    request.extend(IDENTIFY);
    assert!(ask(&mut p, &mut h, &addr, &request, b"RH-20", Duration::from_millis(1_500)).is_empty());
    assert_eq!(h.links.fbus.web_requests, 1);

    // turned off with a tool on it: the tool is let go and the port is free
    let tool = TcpStream::connect(&addr).expect("connects");
    assert!(until(&mut p, &mut h, Duration::from_secs(5), |h| matches!(
        h.links.fbus.state,
        LinkStatus::Connected { .. }
    )));
    p.command(
        PhoneCmd::Links {
            listen: [String::new(), String::new()],
            log: false,
        },
        &mut h,
    );
    assert_eq!(h.links.fbus.state, LinkStatus::Off);
    assert!(TcpListener::bind(&addr).is_ok(), "the port is free");
    drop(tool);
    assert!(until(&mut p, &mut h, Duration::from_secs(5), |h| h
        .lines
        .iter()
        .any(|l| l.starts_with("FBUS client gone"))));

    // the replay log opens the cable once, where the run did: the link that could not open is not in it
    let (_, log) = ngfxe_emu_proto::decode_replay(&h.replay).expect("its replay log");
    let opened = log
        .iter()
        .filter(|r| matches!(&r.entry, ReplayEntry::Command(Command::OpenLink { link: LinkId::FBUS })))
        .count();
    assert_eq!(opened, 1);
}

/// gnokii 0.6.31's request for a profile: it announces twelve blocks and ends inside the last, and the firmware answers
/// it by resetting the phone. FBUS type 0x39, after the frame header.
const PROFILE: [u8; 52] = [
    0x00, 0x01, 0x00, 0x01, 0x01, 0x0C, 0x01, 0x04, 0x00, 0x00, 0x01, 0x04, 0x00, 0x01, 0x01, 0x04, 0x00, 0x02, 0x01,
    0x04, 0x00, 0x03, 0x01, 0x04, 0x00, 0x04, 0x01, 0x04, 0x00, 0x05, 0x01, 0x04, 0x00, 0x06, 0x01, 0x04, 0x00, 0x07,
    0x01, 0x04, 0x00, 0x08, 0x01, 0x04, 0x00, 0x09, 0x01, 0x04, 0x00, 0x0C, 0x01, 0x04,
];

/// A request that makes the firmware reset the phone: the app's phone stops with its memory kept and asks to be started
/// again, with no failure and no capture; started from that memory it answers, and goes on past the time at which a
/// machine started warm resets again (about 100 s on the 3220, and on the 6220 with the stand-in). On every build there
/// is a die of but the 8310's: it runs on through this request [C:run].
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_firmware_reset_is_a_restart_from_the_kept_memory() {
    let mut tried = 0;
    let hle = DspChoice::default;
    let lle = || DspChoice::Lle;
    for (build, product, dsp) in [
        ("rh20-0634", b"RH-20", hle()),
        ("rm37-0440", b"RM-37", hle()),
        ("nhl4jx-v0541", b"NHL-4", lle()),
        ("npl5-v0317", b"NPL-5", lle()),
        ("rh37-v0622", b"RH-37", lle()),
        ("rh19-v0631", b"RH-19", lle()),
    ] {
        let Ok(die) = ngfxe_testkit::corpus::die_or_why(build) else {
            ngfxe_testkit::trial::say(&format!("SKIP a firmware reset on {build}: no die"));
            continue;
        };
        tried += 1;
        let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
        let path = die.display().to_string();
        let mut h = Window::new();
        let mut p = open(&path, &bytes, "127.0.0.1:0", dsp.clone(), &mut h);
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        let LinkStatus::Listening { addr } = h.links.fbus.state.clone() else {
            panic!("{build}: listening: {:?}", h.links);
        };
        let got = ask(&mut p, &mut h, &addr, &IDENTIFY, product, Duration::from_secs(120));
        assert!(got.windows(5).any(|w| w == product), "{build}: it is up");
        // in its first two seconds the 3220 answers the request below and runs on [C:run], and on a busy computer it is
        // up that early
        let started = |h: &Window| h.guest_ms >= 5_000;
        assert!(
            until(&mut p, &mut h, Duration::from_secs(120), started),
            "{build}: five seconds of its own time"
        );

        let mut tool = TcpStream::connect(&addr).expect("connects");
        let mut block = PROFILE.to_vec();
        block.extend([0x01, 0x60]);
        let frame = pc_frame(0x39, &block);
        tool.write_all(&frame).expect("sends");
        // half a minute of its own time, however slowly a busy computer runs it
        let end = h.guest_ms + 30_000;
        let _ = until(&mut p, &mut h, Duration::from_secs(400), |h| {
            matches!(h.state, Some(PhoneState::Reset { .. })) || h.guest_ms > end
        });
        assert_eq!(
            h.state,
            Some(PhoneState::Reset { tool: true }),
            "{build}: a tool had just asked"
        );
        assert!(
            !h.notices.iter().any(|n| n.contains("failed")),
            "{build}: no failure and no capture: {:?}",
            h.notices
        );

        // started again from its memory, as the page does
        let kept = p.kept_medium().into_owned();
        drop(p);
        let mut h = Window::new();
        let mut p = open(&path, &kept, "127.0.0.1:0", dsp, &mut h);
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        let LinkStatus::Listening { addr } = h.links.fbus.state.clone() else {
            panic!("{build}: listening: {:?}", h.links);
        };
        let got = ask(&mut p, &mut h, &addr, &IDENTIFY, product, Duration::from_secs(120));
        assert!(got.windows(5).any(|w| w == product), "{build}: it answers again");
        let t0 = Instant::now();
        let end = h.guest_ms + 150_000;
        while h.guest_ms < end {
            let _ = p.step(&mut h);
            assert_eq!(h.state, Some(PhoneState::Running), "{build}: it stays up");
            assert!(t0.elapsed() < Duration::from_secs(400), "{build}: 150 s of its time");
        }
        assert!(
            !h.lines.iter().any(|l| l.starts_with("reset ")),
            "{build}: no other reset"
        );
    }
    assert!(
        tried > 0 || !ngfxe_testkit::trial::require_inputs(),
        "no die of any build"
    );
}

/// A frame from the PC to the phone.
fn pc_frame(typ: u8, block: &[u8]) -> Vec<u8> {
    let mut f = vec![
        0x1E,
        0x00,
        0x0C,
        typ,
        0x00,
        u8::try_from(block.len()).expect("one frame"),
    ];
    f.extend_from_slice(block);
    if block.len() % 2 == 1 {
        f.push(0);
    }
    let sum = |from: usize| f.iter().skip(from).step_by(2).fold(0u8, |a, b| a ^ b);
    let sums = [sum(0), sum(1)];
    f.extend(sums);
    f
}
