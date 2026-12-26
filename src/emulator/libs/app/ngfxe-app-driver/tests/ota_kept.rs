// SPDX-License-Identifier: MPL-2.0

//! A Java app offered over the air stays offered when the phone opens again (a reload, a restart, a restore: each opens
//! a new session, whose operator's server starts empty). The driver's phone over the RH-20 04.08 die, on a GPRS cell
//! with the operator's internet: the person's suite, once the server takes it, is kept in the folder's `ota/` and the
//! answer names the way to the home page; a phone opened with the kept files offers it again without a word, the
//! session's line saying where; a phone whose network has no internet keeps it and says so in the log.
//!
//! What a phone keeps says whether the operator's settings have yet to reach it: that goes with the clock and the SIM card
//! into every write of its state.
//!
//! Skips loudly without the die (`support::die_or_skip`).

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

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, KeptSuite, Launch, PageEvent, Persist, Phone};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_app_shell::kept;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, Internet, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::scratch::TempDir;

/// The suite: a descriptor and the smallest archive the operator's server takes (a ZIP file's mark, its size named).
const JAD: &[u8] =
    b"MIDlet-Name: Hello\r\nMIDlet-Version: 1.0\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Jar-URL: hello.jar\r\n\
                     MIDlet-Jar-Size: 4\r\nMIDlet-1: Hello, , Hello\r\n";
const JAR: &[u8] = b"PK\x03\x04";

/// What the driver handed its host: the folder's files written, the notices, the log's lines. Its clock moves a
/// millisecond at every reading, so the phone is never ahead of it.
#[derive(Default)]
struct Kept {
    now: Cell<u64>,
    written: Vec<(String, Vec<u8>)>,
    notices: Vec<String>,
    lines: Vec<String>,
}

impl Host for Kept {
    fn wall_us(&self) -> u64 {
        let t = self.now.get() + 1_000;
        self.now.set(t);
        t
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: PageEvent) {
        match e {
            PageEvent::Notice(n) => self.notices.push(n.text),
            PageEvent::Log { lines } => self.lines.extend(lines),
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
        if let Job::Write { path, bytes } = job {
            self.written.push((path, bytes));
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// The phone opened over the die at `path`, its folder `dir`, the suites `ota` kept; its network a GPRS cell with the
/// operator's internet (`internet`) or none.
fn open(path: &str, bytes: &[u8], dir: &str, ota: Vec<KeptSuite>, internet: bool, h: &mut Kept) -> Phone<TcpEndpoint> {
    let launch = launch(path, bytes, dir, ota, internet);
    Phone::<TcpEndpoint>::open(*launch, h).expect("the phone opens")
}

/// The start [`open`] makes.
fn launch(path: &str, bytes: &[u8], dir: &str, ota: Vec<KeptSuite>, internet: bool) -> Box<Launch> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(path.to_owned())));
    options.net.cell.gprs = true;
    options.net.cell.internet = if internet { Internet::Operator } else { Internet::Off };
    let face = Face {
        browser_home: Some(String::from("Services › Home")),
        broadcast_menu: None,
        special_texts: None,
        ..Face::default()
    };
    Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes.to_vec())),
            builtin_signatures: true,
            ..SessionInputs::default()
        },
        face,
        map: KeyMap::builtin(),
        dir: dir.to_owned(),
        keep: None,
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        takes: Vec::new(),
        sounds_kept: 20,
        buzzer: BuzzerChoice::default(),
        ota,
        ports: ngfxe_app_driver::driver::Ports::default(),
    })
}

/// A few slices: the commands given and their answers handled.
fn run(p: &mut Phone<TcpEndpoint>, h: &mut Kept) {
    for _ in 0..8 {
        let _ = p.step(h);
    }
}

#[test]
fn an_offered_app_is_kept_and_offered_again_when_the_phone_opens() {
    let Some(die) = support::die_or_skip("an app offered over the air, kept") else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let path = die.display().to_string();
    let scratch = TempDir::new("app-ota-kept").expect("a scratch directory");
    let dir = scratch.path().display().to_string();

    // the person offers the suite: the server takes it, the answer names the way, the files are kept
    let mut h = Kept::default();
    let mut p = open(&path, &bytes, &dir, Vec::new(), true, &mut h);
    p.command(
        PhoneCmd::OtaOffer {
            jad: JAD.to_vec(),
            jar: JAR.to_vec(),
        },
        &mut h,
    );
    run(&mut p, &mut h);
    let said: Vec<&String> = h.notices.iter().filter(|n| n.starts_with("Offered at ")).collect();
    assert_eq!(said.len(), 1, "the person's offer answered once: {:?}", h.notices);
    assert!(
        said[0].starts_with("Offered at http://apps.operator/Hello.jad: ") && said[0].contains("open Services › Home"),
        "{}",
        said[0]
    );
    let kept = |ext: &str| {
        h.written
            .iter()
            .find(|(f, _)| *f == format!("{dir}/ota/Hello.{ext}"))
            .map(|(_, b)| b.clone())
    };
    assert_eq!(
        (kept("jad").as_deref(), kept("jar").as_deref()),
        (Some(JAD), Some(JAR)),
        "the suite kept in the folder as given: {:?}",
        h.written.iter().map(|(f, _)| f).collect::<Vec<_>>()
    );
    let order: Vec<&str> = h
        .written
        .iter()
        .map(|(f, _)| f.as_str())
        .filter(|f| f.contains("/ota/"))
        .collect();
    assert_eq!(
        order,
        [format!("{dir}/ota/Hello.jar"), format!("{dir}/ota/Hello.jad")],
        "the archive first"
    );
    drop(p);

    // the phone opens again (a reload, a restart): the kept suite is offered before the first slice, without a word
    let suite = KeptSuite::read("Hello", kept("jad"), kept("jar")).expect("both files kept");
    let mut again = Kept::default();
    let mut p = open(&path, &bytes, &dir, vec![suite.clone()], true, &mut again);
    run(&mut p, &mut again);
    assert!(
        again
            .lines
            .iter()
            .any(|l| l == "session: a suite offered over the air at http://apps.operator/Hello.jad"),
        "the operator's server holds it again: {:?}",
        again.lines
    );
    assert!(
        again
            .lines
            .contains(&format!("ota       Hello kept in {dir}/ota, offered again")),
        "{:?}",
        again.lines
    );
    assert!(
        !again.notices.iter().any(|n| n.contains("Offered at")),
        "a kept suite is offered without a word: {:?}",
        again.notices
    );
    assert!(
        !again.written.iter().any(|(f, _)| f.contains("/ota/")),
        "and not written again"
    );
    drop(p);

    // without the operator's internet it is kept, not offered
    let mut off = Kept::default();
    let mut p = open(&path, &bytes, &dir, vec![suite], false, &mut off);
    run(&mut p, &mut off);
    assert!(
        off.lines.contains(&format!(
            "ota       Hello kept in {dir}/ota, not offered: the phone's network has no internet for them"
        )),
        "{:?}",
        off.lines
    );
    assert!(!off.lines.iter().any(|l| l.contains("a suite offered over the air")));
}

#[test]
fn what_a_phone_keeps_says_whether_the_operator_s_settings_have_yet_to_reach_it() {
    let Some(die) = support::die_or_skip("the operator's settings, in what is kept") else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let path = die.display().to_string();
    let scratch = TempDir::new("app-settings-kept").expect("a scratch directory");
    let dir = scratch.path().display().to_string();
    let record = format!("{dir}/{}", kept::FILE);
    // the start's option, the internet
    for (settings, internet) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut l = launch(&path, &bytes, &dir, Vec::new(), internet);
        l.options.net.cell.settings = settings;
        l.keep = Some((format!("{dir}/media/upp.nor"), format!("{dir}/rtc.txt")));
        let mut h = Kept::default();
        let mut p = Phone::<TcpEndpoint>::open(*l, &mut h).expect("the phone opens");
        run(&mut p, &mut h);
        let with = p.kept_with(0);
        let kept: Vec<&[u8]> = with
            .iter()
            .filter(|(at, _)| *at == record)
            .map(|(_, b)| b.as_slice())
            .collect();
        assert_eq!(kept, [p.kept_record().as_bytes()], "in one with the clock: {with:?}");
        let text = std::str::from_utf8(kept[0]).expect("text");
        assert!(kept::parse(text).is_some(), "the machine behaviour: {text}");
        assert_eq!(
            kept::settings_due(Some(text)),
            settings,
            "a phone the network had no time to reach, the internet {internet}: {text}"
        );
    }
}
