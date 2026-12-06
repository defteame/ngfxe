// SPDX-License-Identifier: MPL-2.0

//! The FBUS cable as a PC uses it (FBUS Levels 0–1), on every target build: the phone's FBUS UART on a TCP port
//! (`--fbus-tcp`), the Rust peer (`ngfxe_pc_tcp::fbus`) as the PC. Fifteen checks a build:
//!
//! - identify at rest: Gammu's sequence (0xD1 model and firmware, 0x1B PPM / hardware / IMEI, 0x42, product code, the
//!   SIM-lock and UEM requests), then gnokii's (0x1B 07 and 00 41), each naming the build's product and MCU version;
//! - phonebook: gnokii writes one entry to the phone's memory and reads back the same name and number;
//! - sms: the network's text message (`--sms-in`), read as `gnokii --getsms IN` reads it;
//! - Levels 0–1 at rest: every request ACKed within 500 ms of guest time (from the link log); a bad checksum dropped
//!   silently and the retransmission answered; a long answer in frames of at most 120 bytes, frames-to-go counting
//!   down;
//! - refusals, from the firmware, never the emulator: an unknown message id of a served resource gets
//!   `COMMON_MESSAGE 0xF0/0x01` with the id echoed; a resource nobody serves is ACKed, then silent; with an explicit
//!   receiver object it gets `0xF0/0x14` status 0x01.
//!
//! Each build is an ignored trial (the `default` tier); the phone is `ngfxe run` (`src/hostlink.rs`).
//! `NGFXE_LINK_EXE` drives another `ngfxe` binary; `NGFXE_LINK_BUILDS` narrows the builds; `NGFXE_LINK_KEEP` keeps
//! each run's log.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use ngfxe_tests::hostlink;

use std::path::Path;
use std::time::{Duration, Instant};

use hostlink::{Build, Emulator, Exe, repr};
use ngfxe_desc::SwVersion;
use ngfxe_pc_tcp::fbus::seq::{self, GammuIdentity};
use ngfxe_pc_tcp::fbus::{Dialect, Error, Link, Memory, frame::BLOCK_MAX};
use ngfxe_pc_tcp::wire::TcpWire;
use ngfxe_testkit::trial::{self, Failed, Trial, say};

const SMS_FROM: &str = "+15551234";
const SMS_TEXT: &str = "Hello from the network";
/// Steps: after the idle screen on every build.
const SMS_AT: &str = "300M";
/// The runner's line: the phone took the network's message in.
const AT_REST: &str = "NET  sms delivered to the phone";
/// Seconds of guest time.
const LATENCY_MAX: f64 = 0.5;

/// A build's checks and notes.
#[derive(Default)]
struct Report {
    checks: Vec<(String, bool, String)>,
    notes: Vec<String>,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: &str) {
        self.checks.push((String::from(name), ok, String::from(detail)));
    }
}

/// One `dialect` session on a new connection to `addr`, closed after `f`.
fn session<T>(
    addr: &str,
    dialect: Dialect,
    f: impl FnOnce(&mut Link<TcpWire>) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut link = Link::connect(addr, dialect)?;
    f(&mut link)
}

/// Python's `str()` of an optional string: `None`, or its `repr`.
fn py(o: Option<&str>) -> String {
    o.map_or_else(|| String::from("None"), repr)
}

/// Guest seconds from each request frame to the phone's ACK of it (matched on type and sequence & 0x0F), one list per
/// session (a `client … connected` line starts one). Counting starts at the phone's first ACK: a frame sent while the
/// phone boots goes unanswered, as on the cable.
fn ack_latencies(log: &str) -> Vec<Vec<f64>> {
    let mut sessions: Vec<Vec<f64>> = vec![Vec::new()];
    let mut waiting: Vec<((String, u8), f64)> = Vec::new();
    let mut up = false;
    for line in log.lines() {
        if line.starts_with("FBUS client ") && line.contains(" connected ") {
            sessions.push(Vec::new());
            waiting.clear();
            continue;
        }
        let Some(m) = link_line(line) else { continue };
        if line.ends_with("BAD CHECKSUM") {
            continue; // a frame the phone drops is not a request
        }
        let key = (m.typ, m.seq & 0x0F);
        if m.to_phone && !m.ack {
            if !waiting.iter().any(|(k, _)| *k == key) {
                waiting.push((key, m.t));
            }
        } else if !m.to_phone && m.ack {
            if let Some(k) = waiting.iter().position(|(k, _)| *k == key) {
                let (_, t0) = waiting.remove(k);
                if up && let Some(s) = sessions.last_mut() {
                    s.push(m.t - t0);
                }
            }
            up = true;
        }
    }
    sessions.into_iter().filter(|s| !s.is_empty()).collect()
}

/// A link-log line with a sequence: `FBUS >> @STEP T.TTTTTTs [ack ]TT … seq SS`.
struct LinkLine {
    to_phone: bool,
    t: f64,
    ack: bool,
    typ: String,
    seq: u8,
}

fn link_line(line: &str) -> Option<LinkLine> {
    let rest = line.strip_prefix("FBUS ")?;
    let (way, rest) = rest.split_at_checked(2)?;
    let to_phone = match way {
        ">>" => true,
        "<<" => false,
        _ => return None,
    };
    let rest = rest.strip_prefix(" @")?;
    let (step, rest) = rest.split_once(' ')?;
    if step.is_empty() || !step.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (t, rest) = rest.split_once("s ")?;
    let t: f64 = t.parse().ok().filter(|_| t.contains('.'))?;
    let (ack, rest) = match rest.strip_prefix("ack ") {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let typ = rest.get(..2)?;
    if !typ.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)) {
        return None;
    }
    let after = rest.get(2..)?;
    let k = after.find(" seq ")?;
    let seq = after.get(k + 5..k + 7)?;
    if !seq.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)) {
        return None;
    }
    Some(LinkLine {
        to_phone,
        t,
        ack,
        typ: String::from(typ),
        seq: u8::from_str_radix(seq, 16).ok()?,
    })
}

/// One build: its checks, or why it could not be run to its end.
fn run_build(b: &Build, exe: &Exe, die: &Path, work: &Path) -> Result<Report, String> {
    let mut res = Report::default();
    let (product, mcu, shown) = (b.product.as_str(), b.mcu, hostlink::shown(b.mcu));
    let mut emu = Emulator::start(
        exe,
        work,
        &[
            String::from("--flash"),
            die.display().to_string(),
            String::from("--fbus-tcp"),
            String::from("127.0.0.1:0"),
            String::from("--link-log"),
            String::from("--sms-in"),
            format!("{SMS_AT}:{SMS_FROM}:{SMS_TEXT}"),
        ]
        .into_iter()
        .chain(ngfxe_tests::recorded_dsp(&b.name))
        .collect::<Vec<_>>(),
    )?;
    let Some(port) = emu.wait_for(60.0, Duration::from_millis(200), |t| hostlink::listening(t, "fbus-tcp")) else {
        res.check("listen", false, "ngfxe run printed no fbus-tcp address");
        return Ok(res);
    };
    let run = (|| -> Result<(), Error> {
        // Plug the PC in once the phone is at rest. During start-up Gammu's identify can reach a server that is not
        // up: the phone ACKs and never answers, and Gammu 1.42 asks once.
        let at_rest = emu
            .wait_for(900.0, Duration::from_secs(1), |t| t.contains(AT_REST).then_some(()))
            .is_some();
        res.notes.push(format!(
            "plugged_in: {}",
            if at_rest {
                "at rest"
            } else {
                "the network's message never arrived"
            }
        ));
        // identify: Gammu first (it does not reset the phone's sequence), then gnokii
        match session(&port, Dialect::Gammu, |l| {
            seq::gammu_identify(l, Duration::from_secs(600))
        }) {
            Ok(g) => {
                res.check(
                    "gammu identify: product",
                    g.model == product,
                    &format!("{} (want {product})", g.model),
                );
                res.check(
                    "gammu identify: firmware",
                    hostlink::version_of(&g.firmware) == Some(mcu),
                    &format!("{} (want {shown})", g.firmware),
                );
                res.notes.push(gammu_note(&g));
            }
            Err(Error::NoAnswer(e)) => res.check("gammu identify", false, &e),
            Err(e) => return Err(e),
        }
        match session(&port, Dialect::Gnokii, |l| {
            seq::gnokii_identify(l, Duration::from_secs(120))
        }) {
            Ok(n) => {
                res.check(
                    "gnokii identify: product",
                    n.product == product,
                    &format!("{} (want {product})", n.product),
                );
                res.check(
                    "gnokii identify: revision",
                    hostlink::version_of(&n.revision) == Some(mcu),
                    &format!("{} (want {shown})", n.revision),
                );
            }
            Err(Error::NoAnswer(e)) => res.check("gnokii identify", false, &e),
            Err(e) => return Err(e),
        }
        // the phonebook: write, read back, asking again while the phone answers "not ready" (0x0F with a cause)
        let pb = (|| -> Result<(), Error> {
            let mut errors = Vec::new();
            let deadline = Instant::now() + Duration::from_secs(120);
            let w = loop {
                let w = session(&port, Dialect::Gnokii, |l| {
                    seq::write_phonebook(l, Memory::Phone, 1, "Alice", "+15550001")
                })?;
                if w.ok || Instant::now() > deadline {
                    break w;
                }
                let cause = w
                    .answer
                    .split(' ')
                    .nth(10)
                    .ok_or_else(|| Error::Malformed(format!("a refusal with no cause: {}", w.answer)))?;
                errors.push(String::from(cause));
                std::thread::sleep(Duration::from_secs(5));
            };
            res.notes.push(format!("phonebook_errors_first: {errors:?}"));
            res.check("phonebook write", w.ok, &w.answer);
            let r = session(&port, Dialect::Gnokii, |l| seq::read_phonebook(l, Memory::Phone, 1, 1))?;
            let r = r.into_iter().next().unwrap_or_default();
            let ok = r.name.as_deref() == Some("Alice")
                && r.numbers.as_ref().is_some_and(|n| n.iter().any(|x| x == "+15550001"));
            res.check(
                "phonebook read back",
                ok,
                &serde_json::to_string(&r).unwrap_or_default(),
            );
            Ok(())
        })();
        match pb {
            Ok(()) => {}
            Err(Error::NoAnswer(e)) => res.check("phonebook", false, &e),
            Err(e) => return Err(e),
        }
        // the network's message (it may still be on its way; the phone does not answer the folder list while it
        // takes one in)
        let (mut got, mut last) = (None, String::new());
        let deadline = Instant::now() + Duration::from_secs(300);
        while Instant::now() < deadline {
            match session(&port, Dialect::Gnokii, seq::read_sms) {
                Ok(s) => {
                    got = s.messages.into_iter().find(|m| m.sender.as_deref() == Some(SMS_FROM));
                    if got.is_some() {
                        break;
                    }
                }
                Err(Error::NoAnswer(e)) => last = e,
                Err(e) => return Err(e),
            }
            std::thread::sleep(Duration::from_secs(5));
        }
        let detail = got
            .as_ref()
            .map_or_else(|| last.clone(), |m| serde_json::to_string(m).unwrap_or_default());
        res.check(
            "sms read",
            got.as_ref().is_some_and(|m| m.text.as_deref() == Some(SMS_TEXT)),
            &detail,
        );
        // Levels 0-1
        match session(&port, Dialect::Gnokii, seq::conformance) {
            Ok(c) => {
                res.check("request ACKed", c.ack.wall_ms.is_some(), &j(&c.ack));
                res.check(
                    "bad checksum dropped silently",
                    c.bad_checksum.silent,
                    &j(&c.bad_checksum),
                );
                res.check("retransmission answered", c.bad_checksum.retransmission_answered, "");
                let sg = &c.segmentation;
                let down: Vec<u8> = (1..=sg.frames as u8).rev().collect();
                res.check(
                    "segmentation <= 120 bytes, frames-to-go counting down",
                    sg.frames > 1 && sg.largest_block <= BLOCK_MAX && sg.ftg == down && sg.first_seq_has_0x40,
                    &j(sg),
                );
                let um = &c.unknown_msgid;
                res.check(
                    "unknown message id: COMMON_MESSAGE 0xF0 sub 0x01, the id echoed",
                    um.common_message
                        && um.sub.as_deref() == Some("01")
                        && um.answer.as_deref().and_then(|a| a.split(' ').nth(6)) == Some("7e"),
                    &j(um),
                );
                // The firmware's router ACKs a frame for a resource nobody serves and frees it silently;
                // COMMON_MESSAGE 0xF0/0x14 comes only for an explicit object with no task (status 1) or a server
                // registered but not up yet (status 0).
                let ur = &c.unknown_resource;
                res.check(
                    "unknown resource: ACKed, then silent (the phone's router)",
                    ur.ack.is_some() && ur.answer.is_none(),
                    &j(ur),
                );
                let ob = &c.object_with_no_task;
                res.check(
                    "an explicit object with no task: COMMON_MESSAGE 0xF0 sub 0x14 status 0x01",
                    ob.ack.is_some() && ob.sub.as_deref() == Some("14") && ob.status.as_deref() == Some("01"),
                    &j(ob),
                );
                for (k, v) in [
                    ("unknown_resource", ur),
                    ("object_with_no_task", ob),
                    ("unknown_msgid", um),
                ] {
                    res.notes.push(format!(
                        "{k}: sent {}; ACK {}; the phone answered {}",
                        v.sent,
                        v.ack.as_deref().unwrap_or("None"),
                        v.answer.as_deref().unwrap_or("nothing")
                    ));
                }
            }
            Err(Error::NoAnswer(e)) => res.check("level 0-1", false, &e),
            Err(e) => return Err(e),
        }
        Ok(())
    })();
    emu.kill();
    run.map_err(|e| e.to_string())?;
    // Judged on the last session, the Level 0-1 probes with the phone at rest. Sessions of a booting phone are noted,
    // not judged: 04.08 can leave a request made 4 s into its boot, before its idle screen, unanswered.
    let sessions = ack_latencies(&emu.text());
    let every: Vec<f64> = sessions.iter().flatten().copied().collect();
    let last = sessions.last().cloned().unwrap_or_default();
    let worst = |v: &[f64]| {
        v.iter()
            .copied()
            .fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.max(x))))
    };
    let round4 = |x: f64| (x * 10_000.0).round() / 10_000.0;
    res.notes.push(format!(
        "latency: {{'acked': {}, 'worst_s': {}, 'at_rest_worst_s': {}}}",
        every.len(),
        worst(&every).map_or_else(|| String::from("None"), |x| round4(x).to_string()),
        worst(&last).map_or_else(|| String::from("None"), |x| round4(x).to_string())
    ));
    res.check(
        &format!(
            "every request at rest ACKed within {:.0} ms of guest time",
            LATENCY_MAX * 1000.0
        ),
        worst(&last).is_some_and(|w| w <= LATENCY_MAX),
        &format!("{} request(s), worst {:.4} s", last.len(), worst(&last).unwrap_or(0.0)),
    );
    Ok(res)
}

fn gammu_note(g: &GammuIdentity) -> String {
    format!(
        "gammu: {} {} ({}) PPM {}, hardware {}, product code {}, UEM answer {}",
        g.model,
        g.firmware,
        g.date,
        g.ppm,
        py(g.hardware.as_deref()),
        py(g.product_code.as_deref()),
        g.uem
    )
}

fn j<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn trial(b: Build, exe: Exe) -> Trial {
    let name = format!(
        "hostlink_fbus: {} on {} (FBUS Levels 0-1, 15 checks)",
        b.name,
        exe.label()
    );
    let Some(die) = ngfxe_tests::die(&b.name) else {
        return trial::absent(
            &name,
            &format!(
                "no die for {} in the ngfxe factory's cache (ngfxe factory build)",
                b.name
            ),
        );
    };
    Trial::test(name, move || {
        let dir = hostlink::work_dir(&exe, &b.name).map_err(Failed::from)?;
        let work = dir.path();
        let t0 = Instant::now();
        let r = run_build(&b, &exe, &die, work).map_err(|e| Failed::from(format!("{}: ERROR {e}", b.name)))?;
        let bad = r.checks.iter().filter(|c| !c.1).count();
        let mut out = vec![format!(
            "{}: {} ({}/{})  log {}  ({:.0} s)",
            b.name,
            if bad == 0 { "PASS" } else { "FAIL" },
            r.checks.len() - bad,
            r.checks.len(),
            work.join(hostlink::LOG).display(),
            t0.elapsed().as_secs_f64()
        )];
        for (n, ok, detail) in &r.checks {
            out.push(if *ok {
                format!("    ok   {n}")
            } else if detail.is_empty() {
                format!("    FAIL {n}")
            } else {
                format!("    FAIL {n}: {detail}")
            });
        }
        out.extend(r.notes.iter().map(|n| format!("    note {n}")));
        say(&out.join("\n"));
        if bad == 0 {
            Ok(())
        } else {
            Err(Failed::from(format!(
                "{}: {bad} of {} check(s) failed",
                b.name,
                r.checks.len()
            )))
        }
    })
    .with_ignored_flag(true)
}

/// The synthetic trial: the parsers the build trials judge by, on the phone's answers and a run's printed lines.
fn parsers() -> Result<(), Failed> {
    let v = |major, minor| Some(SwVersion::MajorMinor { major, minor });
    let checks = [
        (hostlink::version_of("a4.08"), v(4, 8)),
        (hostlink::version_of("V 6.34"), v(6, 34)),
        (hostlink::version_of("3.10 C"), v(3, 10)),
        (hostlink::version_of("3.1"), v(3, 1)),
        (hostlink::version_of("123456.7, V 6.34"), v(6, 34)),
        (hostlink::version_of("none"), None),
    ];
    if checks.iter().any(|(a, b)| a != b) {
        return Err(Failed::from(format!("version_of: {checks:?}")));
    }
    let forms = [
        hostlink::shown(SwVersion::MajorMinor { major: 4, minor: 8 }),
        hostlink::shown(SwVersion::MajorMinor { major: 3, minor: 10 }),
    ];
    if forms != ["4.08", "3.10"] {
        return Err(Failed::from(format!("shown: {forms:?}")));
    }
    if hostlink::listening("x\nfbus-tcp  listening on 127.0.0.1:5 (the cable)\n", "fbus-tcp").as_deref()
        != Some("127.0.0.1:5")
    {
        return Err(Failed::from("the listening line"));
    }
    // two sessions: a request of the first left unanswered, the second's answered in 4 ms; the phone's first ACK
    // (of the booting phone) is not judged; a bad checksum is not a request
    let log = "FBUS >> @100 1.000000s 1B from 0C ftg 01 seq 60: 00 01 00 07 01 00\r\n\
               FBUS << @110 1.500000s ack 1B seq 00\r\n\
               FBUS >> @120 2.000000s D1 from 0C ftg 01 seq 41: 00 01 00 03 00\r\n\
               FBUS client 127.0.0.1:5 connected at step 130\r\n\
               FBUS >> @140 3.000000s 1B from 0C ftg 01 seq 42: 00 01 00 07 01 00\r\n\
               FBUS >> @141 3.001000s 1B from 0C ftg 01 seq 43: 00 01 00 07 01 00  BAD CHECKSUM\r\n\
               FBUS << @150 3.004000s ack 1B seq 02\r\n\
               FBUS << @151 3.005000s 1B to 0C ftg 01 seq 44: 01 39 00 08\r\n";
    let s = ack_latencies(log);
    if s.len() != 1 || s[0].len() != 1 || (s[0][0] - 0.004).abs() > 1e-9 {
        return Err(Failed::from(format!("ack_latencies: {s:?}")));
    }
    Ok(())
}

fn main() {
    ngfxe_tests::cli_runs::serve();
    let mut trials = vec![Trial::test(
        "hostlink_fbus: the phone's versions, the listening line and the link log parse",
        parsers,
    )];
    match Exe::choose() {
        Ok(exe) => trials.extend(hostlink::builds().into_iter().map(|b| trial(b, exe.clone()))),
        Err(e) => trials.push(Trial::test("hostlink_fbus: the emulator", move || {
            Err(Failed::from(e.clone()))
        })),
    }
    trial::run_within_jobs(trials);
}
