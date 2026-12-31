// SPDX-License-Identifier: MPL-2.0

//! The PC tools' links of a running phone, on the RH-20 04.08 die: a link that cannot open never holds the phone up, a
//! link moves and closes while the phone runs, a tool is answered through it, a web request is not, and the replay log
//! opens a link only where the run did. Skips loudly without the die (`support::die_or_skip`). A reset the firmware
//! makes at a tool's request, or at a service code typed on the phone, is a restart from the kept memory; a phone whose
//! software stops itself at a failed assertion restarts by its own reset.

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
use ngfxe_app_model::input::KeyKind;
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
    /// The captures from before a failure that were kept.
    captures: usize,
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
            captures: 0,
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
    fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        match job {
            Job::ReplayOpen { header, .. } => self.replay = header,
            Job::Replay(b) => self.replay.extend(b),
            Job::Capture { .. } => self.captures += 1,
            _ => {}
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

fn open(path: &str, bytes: &[u8], fbus: &str, dsp: DspChoice, h: &mut Window) -> Phone<TcpEndpoint> {
    open_as(path, bytes, fbus, dsp, Face::default(), h)
}

/// [`open`] with the page's face: the keys a window presses.
fn open_as(path: &str, bytes: &[u8], fbus: &str, dsp: DspChoice, face: Face, h: &mut Window) -> Phone<TcpEndpoint> {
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
        face,
        map: KeyMap::builtin(),
        dir: String::from("phone"),
        keep: None,
        as_kept: true,
        replay: Some(String::from("phone/replay")),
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

/// How long a phone's link is left quiet after its version answer before a tool asks it more, milliseconds of its own
/// time: the answers to the version request's repeats go out meanwhile.
const QUIET_MS: u64 = 3_000;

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
        ("rm30-v0522", b"RM-30", lle()),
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
        // its link quiet first: `ask` sends the version request again every 3 s of the wall, so a phone that a busy
        // computer runs late has more of them to answer, and a request that comes in while it still sends is not taken
        // (the 3220 06.22 answers it with a resync and a frame of type 0x15 naming it, and runs on; a tool sends it again)
        let quiet = h.guest_ms + QUIET_MS;
        let _ = until(&mut p, &mut h, Duration::from_secs(120), |h| h.guest_ms >= quiet);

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

/// The page's face of the die's board: its keys' names and kinds in the board's order, their session ids, as the
/// shell gives them.
fn face_of(path: &str, bytes: &[u8], dsp: DspChoice) -> Face {
    let mut h = Window::new();
    let p = open(path, bytes, "", dsp, &mut h);
    let keys = p.session().keypad().expect("the board's keypad").keys;
    Face {
        names: keys.iter().map(|k| k.name.to_owned()).collect(),
        kinds: keys
            .iter()
            .map(|k| if k.is_plug() { KeyKind::Plug } else { KeyKind::Press })
            .collect(),
        ..Face::default()
    }
}

/// A service code that makes the firmware reset the phone, typed as soon as the phone shows its idle screen: `*#7230#`,
/// which turns its PCCCH support off on the 6610i, the 7250i and the 3100, and `*3370#` answered OK on the 3100's
/// 03.10, which changes its speech codec. A phone that resets in its first half minute with nobody asking has failed to
/// start; a key pressed is someone asking, so the phone stops with its memory kept and asks to be started again, as
/// after any reset the firmware makes by itself, and started from that memory it runs on [C:run].
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_code_that_resets_the_phone_restarts_it_even_as_it_starts() {
    let mut tried = 0;
    let pccch: &[&str] = &["*", "#", "7", "2", "3", "0", "#"];
    // the question comes at the last `#`: its OK a second later
    let codec: &[&str] = &["*", "3", "3", "7", "0", "#", "", "", "", "lsk"];
    for (build, dsp, code) in [
        ("rm37-0310", DspChoice::default(), pccch),
        ("nhl4jx-v0541", DspChoice::Lle, pccch),
        ("rh19-v0631", DspChoice::Lle, pccch),
        ("rh19-v0310", DspChoice::Lle, codec),
    ] {
        let Ok(die) = ngfxe_testkit::corpus::die_or_why(build) else {
            ngfxe_testkit::trial::say(&format!("SKIP a code's reset on {build}: no die"));
            continue;
        };
        tried += 1;
        let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
        let path = die.display().to_string();
        let face = face_of(&path, &bytes, dsp.clone());
        let key = |name: &str| {
            face.names
                .iter()
                .position(|n| n == name)
                .unwrap_or_else(|| panic!("{build}: no key {name}"))
        };
        let mut h = Window::new();
        let mut p = open_as(&path, &bytes, "", dsp.clone(), face.clone(), &mut h);
        // its own time to the millisecond (the page's status comes a few times a wall second)
        let guest = |p: &Phone<TcpEndpoint>| p.session().status().guest_us / 1_000;
        let run_to = |p: &mut Phone<TcpEndpoint>, h: &mut Window, ms: u64, what: &str| {
            let t0 = Instant::now();
            let stopped = |h: &Window| {
                h.state
                    .as_ref()
                    .is_some_and(|s| s.failed() || matches!(s, PhoneState::Reset { .. }))
            };
            while guest(p) < ms && !stopped(h) {
                let _ = p.step(h);
                assert!(t0.elapsed() < Duration::from_secs(300), "{build}: {what}");
            }
        };
        // each shows its idle screen by 11 s of its own time [C:run]; the code typed at real time, as a person types it
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        run_to(&mut p, &mut h, 12_000, "12 s of its own time");
        p.command(PhoneCmd::FullSpeed(false), &mut h);
        for &k in code {
            if !k.is_empty() {
                p.command(PhoneCmd::Hold { key: key(k), ms: 100 }, &mut h);
            }
            let next = guest(&p) + 300;
            run_to(&mut p, &mut h, next, "a key");
        }
        let typed = guest(&p);
        let t0 = Instant::now();
        while !matches!(h.state, Some(PhoneState::Reset { .. } | PhoneState::Ended(_))) && guest(&p) < typed + 10_000 {
            let _ = p.step(&mut h);
            assert!(t0.elapsed() < Duration::from_secs(300), "{build}: 10 s after the code");
        }
        let at = guest(&p);
        let said: Vec<&String> = h
            .lines
            .iter()
            .filter(|l| l.contains("RESET") || l.starts_with("reset "))
            .collect();
        assert_eq!(
            h.state,
            Some(PhoneState::Reset { tool: false }),
            "{build}: the code typed by {typed} ms, then at {at} ms: {said:?}"
        );
        assert!(
            at < 30_000,
            "{build}: in its first half minute: typed by {typed} ms, reset at {at} ms"
        );
        assert!(
            !h.notices.iter().any(|n| n.contains("failed")),
            "{build}: no failure and no capture: {:?}",
            h.notices
        );
        ngfxe_testkit::trial::say(&format!(
            "{build}: the code typed by {typed} ms, the phone reset at {at} ms"
        ));

        // started again from its memory, as the page does: it runs on past the half minute
        let kept = p.kept_medium().into_owned();
        drop(p);
        let mut h = Window::new();
        let mut p = open_as(&path, &kept, "", dsp, face.clone(), &mut h);
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        let _ = until(&mut p, &mut h, Duration::from_secs(400), |h| {
            h.guest_ms >= 40_000 || h.state.as_ref().is_some_and(PhoneState::failed)
        });
        assert_eq!(
            h.state,
            Some(PhoneState::Running),
            "{build}: it runs on, at {} ms",
            h.guest_ms
        );
        assert!(h.guest_ms >= 40_000, "{build}: 40 s of its time");
    }
    assert!(
        tried > 0 || !ngfxe_testkit::trial::require_inputs(),
        "no die of any build"
    );
}

/// The 7250i's software made to stop itself at every start: `cm_commgr.c`'s table of six states taken as empty
/// (`cmp r2,#6`'s immediate at flash `0x013FB3E6`), so its assertion fails at the first of them.
const STATES: usize = 0x003F_B3E7;

/// A phone whose software stops itself as it starts restarts by its own reset, as a real one does, and says so once each
/// time, in the log and on the page, with one capture kept. One that does so every time ends as failed at the fourth: the
/// software itself switches the phone off after four such resets \[C:run\]. The log says that the phone restarts, so its
/// replay does; the same phone unharmed restarts never.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_that_stops_itself_at_every_start_restarts_three_times_and_ends() {
    let build = "nhl4jx-v0541";
    let Ok(die) = ngfxe_testkit::corpus::die_or_why(build) else {
        ngfxe_testkit::trial::say(&format!("SKIP a failed assertion on {build}: no die"));
        assert!(!ngfxe_testkit::trial::require_inputs(), "no die of {build}");
        return;
    };
    let whole = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    assert_eq!(whole[STATES - 1..=STATES], [0x2A, 0x06], "{build}: the comparison");
    let mut harmed = whole.clone();
    harmed[STATES] = 0;
    let path = die.display().to_string();
    for (bytes, restarts) in [(harmed, 3), (whole, 0)] {
        let mut h = Window::new();
        let mut p = open(&path, &bytes, "", DspChoice::Lle, &mut h);
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        let _ = until(&mut p, &mut h, Duration::from_secs(400), |h| {
            h.guest_ms >= 20_000 || h.state.as_ref().is_some_and(PhoneState::failed)
        });
        let said = |what: &str| h.lines.iter().filter(|l| l.contains(what)).count();
        assert_eq!(said("the phone restarts by its own reset"), restarts, "{:?}", h.lines);
        assert_eq!(said(" -- the UPP resets"), restarts, "each by its own reset");
        let told = h
            .notices
            .iter()
            .filter(|n| *n == "The phone restarted after a reset.")
            .count();
        assert_eq!((told, h.captures), (restarts, restarts.min(1)), "{:?}", h.notices);
        assert_eq!(
            h.state.as_ref().is_some_and(PhoneState::failed),
            restarts > 0,
            "{:?}",
            h.state
        );
        assert!(restarts > 0 || h.guest_ms >= 20_000, "20 s of its time");
        let (header, _) = ngfxe_emu_proto::decode_replay(&h.replay).expect("its replay log");
        assert!(header.options.run.restarts);
    }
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
