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
//! The 2300 08.11 answers gnokii's IMEI and version requests one at a time, and its own link layer may stall when they
//! come together as gnokii sends them, so it checks both ways ([`TWO_AT_ONCE_STALL`]). It has no answer longer than one
//! frame, so its Levels 0–1 go without the segmentation check ([`NO_LONG_ANSWER`]), and no SMS folders, so its sms
//! check is that the folder list is ACKed, then left unanswered ([`NO_SMS_FOLDERS`]). Now and then it restarts at
//! Gammu's SIM-lock request, and then the trial asks for the model alone ([`LOCK_READ_RESTART`]). The 1600 07.02 has no
//! answer longer than one frame either, and serves resource 0x14 but refuses its folder list as a message it does not
//! know, so its sms check is that refusal ([`SMS_FOLDER_LIST_REFUSED`]). The 1100 08.11 goes as the 2300 does in the
//! first three: two requests together may stall, no long answer, no SMS folders.
//!
//! The peer waits by the phone's own time, not the PC's (`src/hostlink/phone_time.rs`), so a busy PC gives the phone as
//! long to answer, and to stay silent, as a free one. Only a phone that hangs is ended by the PC's clock ([`STILL_MAX`]).
//!
//! Each build is an ignored trial (the `default` tier); the phone is `ngfxe run` (`src/hostlink.rs`).
//! `NGFXE_LINK_EXE` drives another `ngfxe` binary; `NGFXE_LINK_BUILDS` narrows the builds; `NGFXE_LINK_KEEP` keeps
//! each run's log.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use ngfxe_tests::hostlink;

use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::{Duration, Instant};

use hostlink::phone_time::{PhoneTime, PhoneWire};
use hostlink::{Build, Emulator, Exe, repr};
use ngfxe_desc::SwVersion;
use ngfxe_pc_tcp::fbus::seq::{self, GammuIdentity};
use ngfxe_pc_tcp::fbus::{CONNECT_PATIENCE, Dialect, Error, Link, Memory, frame::BLOCK_MAX};
use ngfxe_pc_tcp::wire::TcpWire;
use ngfxe_testkit::trial::{self, Failed, Trial, say};

const SMS_FROM: &str = "+15551234";
const SMS_TEXT: &str = "Hello from the network";
/// Steps: after the idle screen on every build.
const SMS_AT: &str = "300M";
/// The runner's line: the phone took the network's message in.
const AT_REST: &str = "NET  sms delivered to the phone";
/// The machine's steps in a second of the phone's time, on every build here (checked against the link log's stamps).
const HZ: u64 = 26_000_000;
/// The longest the phone's time may stand still by the PC's clock. Every wait is by the phone's time
/// (`hostlink::phone_time`): this ends a phone that hangs, and no phone that is slow.
const STILL_MAX: Duration = Duration::from_secs(5 * 60);
/// Seconds of guest time.
const LATENCY_MAX: f64 = 0.5;
/// The longest the phone may take to see a tool go, by its own time: it looks at its cable many times a second.
const GONE_MAX: Duration = Duration::from_secs(10);
/// How long a session listens before its first request, by the phone's time: more than the half second after which the
/// phone repeats a frame nobody ACKed (`ngfxe_pc::fbus::link`).
const LISTEN: Duration = Duration::from_millis(600);
/// gnokii's IMEI request and its version request (`NK6510_Identify`).
const GNOKII_IMEI: &[u8] = &[0x00, 0x01, 0x00, 0x00, 0x41];
const GNOKII_VERSION: &[u8] = &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00];
/// The SMS folder list, the first request of gnokii's `--getsms`.
const GNOKII_FOLDERS: &[u8] = &[0x00, 0x01, 0x00, 0x12, 0x00, 0x00];
/// The builds whose FBUS link may stall when gnokii's IMEI and version requests come together, as gnokii sends them:
/// the outcome depends on where the pair lands. They are checked one at a time, and the two together either stall or
/// are both answered with the right product and revision ([`TOGETHER`]); a note says which. The 2300 08.11's stall,
/// read from a lockstep trace of the two requests at rest and its link layer's code \[C:run\]; that a real 2300 stalls
/// the same way is inferred, as none was tried:
///
/// 1. the IMEI request's ACK goes out at once (the ACK builder, `0x010EA120`);
/// 2. the IMEI answer joins the link's one list of frames to send; the sender (`0x010E9D74`) sends the list's head,
///    starts the retransmission timer and keeps the frame at the head until it is acknowledged;
/// 3. the version request ends while the answer is still in the TX ring, so its ACK joins the same list, and the
///    link asks to hear when the ring drains;
/// 4. the version's answer joins the list behind that ACK;
/// 5. when the IMEI answer's last word has left, the TX interrupt (`0x01149CB8`) says the ring has drained, and the
///    sender sends the list's head again: the IMEI answer, unacknowledged yet;
/// 6. the PC's ACK takes the IMEI answer off the list, and the sender sends the version request's ACK;
/// 7. that ACK, as the ACK builder marks only an ACK for a repeated frame as needing none, waits at the head for an
///    acknowledgement no PC sends, sent again every 0.48 s; the version's answer never leaves.
///
/// The 3100 answers both. Nothing in the UART decides it: the version request ends about 38,000 steps before the
/// answer's last word is written. The 1100 08.11 answers each alone and stalls on the two together as well \[C:run\];
/// its link layer was not traced.
///
/// Where the pair lands decides it. The two requests reach the phone at one step, which the host's timing sets, and the
/// IMEI request is ACKed 104,000 steps later. Where the IMEI answer goes out 78,000 steps after that, the version
/// request's ACK queues behind it and the link stalls, as above; where the firmware is busy then, it ACKs the version
/// request 26,000 steps after the first ACK and answers both. The 2300 alone, ten rounds of four runs at once, both
/// answered: on its die with Auto-update On, 2 times in 10 with the power key's release event and 2 in 10 without it;
/// on its die from before Auto-update On, 1 in 10 with the event and 2 in 10 without; one run at a time, 1 in 8
/// \[C:run\].
const TWO_AT_ONCE_STALL: &[&str] = &["rm4-v0811", "rh18-v0811"];
/// The check of gnokii's two requests together on a build of [`TWO_AT_ONCE_STALL`]: either outcome passes, both
/// answered only with the build's product and revision.
const TOGETHER: &str = "gnokii identify, both requests together: a stall, or both answered";
/// The builds with no answer longer than one frame, whose Levels 0–1 go without the segmentation probe. The 2300 08.11
/// has no server for resource 0x14 (SMS folders and files): the SMS folder list the probe asks for is ACKed and never
/// answered, as a resource nobody serves is, 18 times over 2,750 s of guest time \[C:run\]. Its product has no files,
/// gnokii lists the 2300 among the phones with no SMS folders (`misc.c`), and its longest answer seen is 92 bytes,
/// to Gammu's `53 00 01 00 12 0E` \[C:run\]. The 1600 07.02 refuses the folder list ([`SMS_FOLDER_LIST_REFUSED`]), and
/// its longest answer seen is 92 bytes too, to the same request of Gammu's, with no answer in more than one frame
/// \[C:run\]. The 1100 08.11 ACKs the folder list and never answers it, as the 2300 does, and sends no answer in more
/// than one frame \[C:run\].
const NO_LONG_ANSWER: &[&str] = &["rm4-v0811", "rh64-v0702", "rh18-v0811"];
/// The builds with no SMS folders, as they have no server for resource 0x14 (the evidence is [`NO_LONG_ANSWER`]'s):
/// the folder list `gnokii --getsms` starts with is ACKed and dropped, as for any resource nobody serves, and the
/// trial checks just that.
const NO_SMS_FOLDERS: &[&str] = &["rm4-v0811", "rh18-v0811"];
/// The builds that serve resource 0x14 but not its SMS folder list: the 1600 07.02 ACKs the list `gnokii --getsms`
/// starts with (`14 00 01 00 12 00 00`) and answers `COMMON_MESSAGE 0xF0/0x01` with the id 0x12 echoed, as for any
/// message of a served resource it does not know: `14 to 0C: 01 00 00 F0 01 12 00 00 00 00` in its link log
/// \[C:run\]. gnokii's `misc.c` names no 1600.
const SMS_FOLDER_LIST_REFUSED: &[&str] = &["rh64-v0702"];
/// The builds whose firmware now and then restarts at Gammu's SIM-lock request (`53 00 01 00 12 0D`, a known
/// limitation). The 2300 08.11, from an LST1 trace of Gammu's identify sent at the steps a TCP session that restarted
/// had reached \[C:run\]:
///
/// 1. the request's handler (`0x010CC1D0`) reads the lock data (`0x01101374`), which comes back empty: length 0, and its
///    data pointer left unset, holding what the block last held;
/// 2. it takes a heap block for its answer, and frees the read's data pointer (`0x010CC25C`): when that stale value is
///    the answer's own block, the answer is then written into freed memory, over the free list's link;
/// 3. the next allocation's list check (`0x010E7114`) finds the bad link: a fatal error (-0x68), then
///    `hw_reset_generate`.
///
/// It depends on the heap the earlier requests leave, so on the socket's timing, and it can come again after the
/// restart. The 3100, 3220 and 6610i answer the request the same way (its fifth byte 2), and none has restarted in any
/// run so far. After such a restart the trial notes it and checks the product and firmware by Gammu's model request
/// alone (0xD1), until answered.
const LOCK_READ_RESTART: &[&str] = &["rm4-v0811"];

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

/// Whether `said`, the phone's answer to gnokii, names `product`: as the designator is written (`RH-20`), or as the 6230 has
/// it, by its software's own name (`RH12_28_-`).
fn names(said: &str, product: &str) -> bool {
    said == product
        || said
            .split_once('_')
            .is_some_and(|(of, _)| of == product.replace('-', ""))
}

/// The phone's port, the time its answers are waited for by, and its output.
struct Cable<'a> {
    addr: &'a str,
    time: &'a PhoneTime,
    log: &'a Path,
}

impl Cable<'_> {
    /// How many tools the phone has seen go.
    fn gone(&self) -> usize {
        let log = std::fs::read(self.log).unwrap_or_default();
        String::from_utf8_lossy(&log)
            .lines()
            .filter(|l| l.starts_with("FBUS client gone"))
            .count()
    }

    /// Waits until the phone has seen more than `before` tools go, for [`GONE_MAX`].
    fn left(&self, before: usize) -> Result<(), Error> {
        let to = self.time.now() + GONE_MAX;
        while self.gone() <= before {
            if self.time.now() >= to {
                return Err(Error::Io(io::Error::new(
                    ErrorKind::TimedOut,
                    "the connection is closed, and the phone does not see the tool go",
                )));
            }
            self.time.in_time()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}

/// One `dialect` session on a new connection to the phone, closed after `f`; it ends when the phone has seen the tool
/// go. On Unix a program holds a copy of every connection of the one that starts it until it begins to run: a phone
/// that another trial starts as this connection closes keeps it open for a moment, and the next session would be a
/// second tool on the cable, which the phone refuses.
///
/// Before `f` it listens for [`LISTEN`] and ACKs what comes. A frame of the phone's own that falls between two tools
/// has nobody to ACK it, and until its repeat is ACKed the phone sends nothing else: a request made at once would have
/// its ACK half a second late.
fn session<'a, T>(
    cable: &Cable<'a>,
    dialect: Dialect,
    f: impl FnOnce(&mut Link<PhoneWire<'a>>) -> Result<T, Error>,
) -> Result<T, Error> {
    let before = cable.gone();
    let wire = PhoneWire::new(TcpWire::connect(cable.addr, CONNECT_PATIENCE)?, cable.time);
    let r = {
        let mut link = Link::new(wire, dialect);
        let to = link.now() + LISTEN;
        while link.now() < to && link.pump(to.saturating_sub(link.now()))? {}
        f(&mut link)
    };
    if !matches!(r, Err(Error::Io(_))) {
        cable.left(before)?;
    }
    r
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
    step: u64,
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
    let step = step.parse().ok()?;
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
        step,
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
        .chain(PhoneTime::ARGS.map(String::from))
        .chain(ngfxe_tests::recorded_dsp(&b.name))
        .collect::<Vec<_>>(),
    )?;
    let time = PhoneTime::new(&emu.log, HZ, STILL_MAX);
    let Some(port) = emu.wait_for(STILL_MAX.as_secs_f64(), Duration::from_millis(200), |t| {
        hostlink::listening(t, "fbus-tcp")
    }) else {
        res.check("listen", false, "ngfxe run printed no fbus-tcp address");
        return Ok(res);
    };
    let output = emu.log.clone();
    let cable = Cable {
        addr: &port,
        time: &time,
        log: &output,
    };
    let run = (|| -> Result<(), Error> {
        // Plug the PC in once the phone is at rest. During start-up Gammu's identify can reach a server that is not
        // up: the phone ACKs and never answers, and Gammu 1.42 asks once.
        let at_rest = emu
            .wait_in(&time, Duration::from_secs(60), |t| t.contains(AT_REST).then_some(()))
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
        match session(&cable, Dialect::Gammu, |l| {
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
            Err(Error::NoAnswer(e))
                if LOCK_READ_RESTART.contains(&b.name.as_str()) && lock_read_restarts(&emu.text()) > 0 =>
            {
                res.notes
                    .push(format!("gammu: the phone restarted at the SIM-lock request ({e})"));
                gammu_model_alone(&cable, &mut res, product, mcu, &shown)?;
            }
            Err(Error::NoAnswer(e)) => res.check("gammu identify", false, &e),
            Err(e) => return Err(e),
        }
        if TWO_AT_ONCE_STALL.contains(&b.name.as_str()) {
            gnokii_one_at_a_time(&cable, &mut res, product, mcu, &shown)?;
        }
        match session(&cable, Dialect::Gnokii, |l| {
            seq::gnokii_identify(l, Duration::from_secs(120))
        }) {
            Ok(n) if TWO_AT_ONCE_STALL.contains(&b.name.as_str()) => {
                res.check(
                    TOGETHER,
                    names(&n.product, product) && hostlink::version_of(&n.revision) == Some(mcu),
                    &format!("both answered: {} {} (want {product} {shown})", n.product, n.revision),
                );
                res.notes.push(String::from("gnokii_together: both answered"));
            }
            Err(Error::NoAnswer(e)) if TWO_AT_ONCE_STALL.contains(&b.name.as_str()) => {
                res.check(TOGETHER, true, &e);
                res.notes.push(String::from("gnokii_together: the link stalled"));
            }
            Ok(n) => {
                res.check(
                    "gnokii identify: product",
                    names(&n.product, product),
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
            let deadline = time.now() + Duration::from_secs(120);
            let w = loop {
                let w = session(&cable, Dialect::Gnokii, |l| {
                    seq::write_phonebook(l, Memory::Phone, 1, "Alice", "+15550001")
                })?;
                if w.ok || time.now() > deadline {
                    break w;
                }
                let cause = w
                    .answer
                    .split(' ')
                    .nth(10)
                    .ok_or_else(|| Error::Malformed(format!("a refusal with no cause: {}", w.answer)))?;
                errors.push(String::from(cause));
                time.pass(Duration::from_secs(5))?;
            };
            res.notes.push(format!("phonebook_errors_first: {errors:?}"));
            res.check("phonebook write", w.ok, &w.answer);
            let r = session(&cable, Dialect::Gnokii, |l| seq::read_phonebook(l, Memory::Phone, 1, 1))?;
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
        if NO_SMS_FOLDERS.contains(&b.name.as_str()) {
            folder_list_dropped(&cable, &mut res)?;
        } else if SMS_FOLDER_LIST_REFUSED.contains(&b.name.as_str()) {
            folder_list_refused(&cable, &mut res)?;
        } else {
            let (mut got, mut last) = (None, String::new());
            let deadline = time.now() + Duration::from_secs(300);
            while time.now() < deadline {
                match session(&cable, Dialect::Gnokii, seq::read_sms) {
                    Ok(s) => {
                        got = s.messages.into_iter().find(|m| m.sender.as_deref() == Some(SMS_FROM));
                        if got.is_some() {
                            break;
                        }
                    }
                    Err(Error::NoAnswer(e)) => last = e,
                    Err(e) => return Err(e),
                }
                time.pass(Duration::from_secs(5))?;
            }
            let detail = got
                .as_ref()
                .map_or_else(|| last.clone(), |m| serde_json::to_string(m).unwrap_or_default());
            res.check(
                "sms read",
                got.as_ref().is_some_and(|m| m.text.as_deref() == Some(SMS_TEXT)),
                &detail,
            );
        }
        // Levels 0-1
        let long = (!NO_LONG_ANSWER.contains(&b.name.as_str())).then_some(seq::SMS_FOLDER_LIST);
        match session(&cable, Dialect::Gnokii, |l| seq::conformance(l, long)) {
            Ok(c) => {
                res.check("request ACKed", c.ack.wall_ms.is_some(), &j(&c.ack));
                res.check(
                    "bad checksum dropped silently",
                    c.bad_checksum.silent,
                    &j(&c.bad_checksum),
                );
                res.check("retransmission answered", c.bad_checksum.retransmission_answered, "");
                if let Some(sg) = &c.segmentation {
                    let down: Vec<u8> = (1..=sg.frames as u8).rev().collect();
                    res.check(
                        "segmentation <= 120 bytes, frames-to-go counting down",
                        sg.frames > 1 && sg.largest_block <= BLOCK_MAX && sg.ftg == down && sg.first_seq_has_0x40,
                        &j(sg),
                    );
                } else {
                    res.notes
                        .push(String::from("segmentation: no segmented answer, none asked for"));
                }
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
    let log = emu.text();
    if let Some(m) = log.lines().find_map(link_line)
        && (m.step as f64 / HZ as f64 - m.t).abs() > 0.001
    {
        return Err(format!(
            "the phone's time isn't {HZ} steps a second: {:.6} s at step {}",
            m.t, m.step
        ));
    }
    let sessions = ack_latencies(&log);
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

/// The times the phone restarted right after a 0x53 request from the PC: the link log's last frame of type 0x53 before a
/// `reset` line is the PC's request, not the phone's answer.
fn lock_read_restarts(log: &str) -> usize {
    let (mut asked, mut n) = (false, 0);
    for line in log.lines() {
        if let Some(m) = link_line(line) {
            if !m.ack && m.typ == "53" {
                asked = m.to_phone;
            } else if m.to_phone && !m.ack {
                asked = false;
            }
        } else if line.starts_with("reset ") && asked {
            n += 1;
            asked = false;
        }
    }
    n
}

/// Gammu's model request alone (`0xD1 03`), until the phone is up again (120 s at most): the product and firmware
/// checks of Gammu's identify.
fn gammu_model_alone(
    cable: &Cable<'_>,
    res: &mut Report,
    product: &str,
    mcu: SwVersion,
    shown: &str,
) -> Result<(), Error> {
    let deadline = cable.time.now() + Duration::from_secs(120);
    let m = loop {
        match session(cable, Dialect::Gammu, |l| {
            l.request(0xD1, &[0x00, 0x01, 0x00, 0x03, 0x00], Some(0xD2), None)
        }) {
            Ok(m) => break m,
            Err(Error::NoAnswer(_)) if cable.time.now() < deadline => cable.time.pass(Duration::from_secs(3))?,
            Err(Error::NoAnswer(e)) => {
                res.check("gammu identify", false, &format!("the model request alone: {e}"));
                return Ok(());
            }
            Err(e) => return Err(e),
        }
    };
    let text = String::from_utf8_lossy(m.payload.get(4..).unwrap_or_default());
    let lines: Vec<&str> = text.trim_end_matches('\0').split('\n').collect();
    let line = |k: usize| lines.get(k).copied().unwrap_or_default();
    let firmware = line(0).strip_prefix("V ").unwrap_or(line(0));
    res.check(
        "gammu identify: product",
        line(2) == product,
        &format!("{} (want {product})", line(2)),
    );
    res.check(
        "gammu identify: firmware",
        hostlink::version_of(firmware) == Some(mcu),
        &format!("{firmware} (want {shown})"),
    );
    Ok(())
}

/// gnokii's identify with its two requests one at a time: the version until the phone is up (gnokii's GetModel, 120 s
/// at most), then the IMEI, then the version again, each answered.
fn gnokii_one_at_a_time(
    cable: &Cable<'_>,
    res: &mut Report,
    product: &str,
    mcu: SwVersion,
    shown: &str,
) -> Result<(), Error> {
    let deadline = cable.time.now() + Duration::from_secs(120);
    let up = loop {
        match session(cable, Dialect::Gnokii, |l| seq::exchange(l, 0x1B, GNOKII_VERSION)) {
            Ok(_) => break true,
            Err(Error::NoAnswer(_)) if cable.time.now() < deadline => cable.time.pass(Duration::from_secs(3))?,
            Err(Error::NoAnswer(_)) => break false,
            Err(e) => return Err(e),
        }
    };
    if !up {
        res.check(
            "gnokii, one request at a time",
            false,
            "the version went unanswered for 120 s",
        );
        return Ok(());
    }
    let both = session(cable, Dialect::Gnokii, |l| {
        Ok((
            seq::exchange(l, 0x1B, GNOKII_IMEI)?,
            seq::exchange(l, 0x1B, GNOKII_VERSION)?,
        ))
    });
    match both {
        Ok((imei, version)) => {
            res.check(
                "gnokii's IMEI request alone: answered",
                imei.payload.get(3) == Some(&0x01),
                &format!("{imei:?}"),
            );
            let n = usize::from(version.payload.get(9).copied().unwrap_or(0));
            let text = version.payload.get(10..10 + n).unwrap_or_default();
            let text = String::from_utf8_lossy(text);
            let lines: Vec<&str> = text.split('\n').collect();
            let line = |k: usize| lines.get(k).copied().unwrap_or_default();
            res.check(
                "gnokii's version request alone: product",
                line(2) == product,
                &format!("{} (want {product})", line(2)),
            );
            res.check(
                "gnokii's version request alone: revision",
                hostlink::version_of(line(0)) == Some(mcu),
                &format!("{} (want {shown})", line(0)),
            );
        }
        Err(Error::NoAnswer(e)) => res.check("gnokii, one request at a time", false, &e),
        Err(e) => return Err(e),
    }
    Ok(())
}

/// `gnokii --getsms` on a build that refuses the SMS folder list: its first request, ACKed, then answered by
/// `COMMON_MESSAGE 0xF0/0x01` with the list's id echoed.
fn folder_list_refused(cable: &Cable<'_>, res: &mut Report) -> Result<(), Error> {
    let (answer, acked) = session(cable, Dialect::Gnokii, |l| {
        let a = l.request(0x14, GNOKII_FOLDERS, None, Some(&[0x13, 0xF0]));
        Ok((a, l.acks.iter().any(|k| k.typ == 0x14)))
    })?;
    let name = "sms read: the folder list refused, COMMON_MESSAGE 0xF0 sub 0x01, 0x12 echoed";
    match answer {
        Ok(m) => res.check(
            name,
            acked && m.payload.get(3..6) == Some(&[0xF0, 0x01, 0x12][..]),
            &format!("{m:?}"),
        ),
        Err(Error::NoAnswer(e)) => res.check(name, false, &e),
        Err(e) => return Err(e),
    }
    Ok(())
}

/// `gnokii --getsms` on a build with no SMS folders: its first request, the folder list, ACKed and never answered.
fn folder_list_dropped(cable: &Cable<'_>, res: &mut Report) -> Result<(), Error> {
    let (answer, acked) = session(cable, Dialect::Gnokii, |l| {
        let a = l.request(0x14, GNOKII_FOLDERS, None, Some(&[0x13]));
        Ok((a, l.acks.iter().any(|k| k.typ == 0x14)))
    })?;
    let name = "sms read: no SMS folders, the folder list ACKed, then silent";
    match answer {
        Ok(m) => res.check(name, false, &format!("answered in {} frame(s)", m.frames.len())),
        Err(Error::NoAnswer(e)) => res.check(name, acked, &if acked { e } else { format!("not ACKed: {e}") }),
        Err(e) => return Err(e),
    }
    Ok(())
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
    let name = format!("hostlink_fbus: {} on {} (FBUS Levels 0-1)", b.name, exe.label());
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
        hostlink::shown(SwVersion::Dotted {
            major: 4,
            build: 421,
            patch: 4,
            china: false,
        }),
    ];
    if forms != ["4.08", "3.10", "4.0421.4"] {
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
    // a restart after the PC's 0x53 request counts; one after the phone's answer to it does not
    let restarted = "FBUS >> @100 1.000000s ack 1B seq 00\r\n\
                     FBUS >> @100 1.000000s 53 from 0C ftg 01 seq 40: 00 01 00 12 0D\r\n\
                     OSMO ts=180 port=0xEF ch=(unbound)(0) text \"hw_reset_generate\"\r\n\
                     reset     step 185: CTSIARR=4 at pc 0x010E2020 -- the UPP resets\r\n";
    let answered = "FBUS >> @100 1.000000s 53 from 0C ftg 01 seq 40: 00 01 00 12 0D\r\n\
                    FBUS << @150 1.002000s 53 to 0C ftg 01 seq 41: 01 00 00 13 02\r\n\
                    reset     step 185: CTSIARR=4 at pc 0x010E2020 -- the UPP resets\r\n";
    let counts = [lock_read_restarts(restarted), lock_read_restarts(answered)];
    if counts != [1, 0] {
        return Err(Failed::from(format!("lock_read_restarts: {counts:?}")));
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
