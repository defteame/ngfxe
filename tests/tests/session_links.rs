// SPDX-License-Identifier: MPL-2.0

//! The host links' machine half under the machine's audit, and a live FBUS client through `ngfxe run` in process.
//!
//! The audit runs on the tested `upp` builds on their recorded DSP; each client trial on the die its steps and counts
//! were measured on ([`CABLE`], [`PUMP`]). Firmware trials (`--ignored`, the default tier's `gate` profile); a trial
//! without its die is skipped, or fails when run anyway. `NGFXE_BUILDS` narrows the builds.

#![allow(clippy::print_stderr)]

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use ngfxe_emu_machine::{Audit, Sampling};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::SnapshotCause;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::{Buf, in_thread};
use ngfxe_tests::{die, fail, hostlink};

/// The die `a client on the cable` was measured on: its steps (the phone's first frame at 14.27 M) and the report's
/// counts.
const CABLE: &str = "rh20-0634";
/// The die `a client is seen at the next pump` was measured on: a 1 ms pump is 26,000 steps on its board.
const PUMP: &str = "rh20-0408";

/// An FBUS frame as a PC sends it: the cable's sync, phone 0x00 from PC 0x0C, the type, the block with frames-to-go and
/// the sequence, the pad to even, the two XOR sums.
fn fbus_frame(ty: u8, block: &[u8], seq: u8) -> Vec<u8> {
    let mut b = block.to_vec();
    b.extend_from_slice(&[0x01, seq]);
    let mut f = vec![0x1E, 0x00, 0x0C, ty, 0x00, b.len() as u8];
    f.extend_from_slice(&b);
    if b.len() % 2 == 1 {
        f.push(0);
    }
    let e = f.iter().step_by(2).fold(0u8, |a, &x| a ^ x);
    let o = f.iter().skip(1).step_by(2).fold(0u8, |a, &x| a ^ x);
    f.extend_from_slice(&[e, o]);
    f
}

/// The HW/SW version request Gammu opens with (`0xD1 00 01 00 03 00`).
fn version_request(seq: u8) -> Vec<u8> {
    fbus_frame(0xD1, &[0x00, 0x01, 0x00, 0x03, 0x00], seq)
}

/// `ngfxe run`'s options for `--flash <die>` and `rest`.
fn options(die: &str, rest: &[&str]) -> SessionOptions {
    let args: Vec<OsString> = ["ngfxe run", "--flash", die]
        .into_iter()
        .chain(rest.iter().copied())
        .map(OsString::from)
        .collect();
    ngfxe_args::native::parse_run(args).unwrap_or_else(|e| panic!("the options: {e}"))
}

/// The node's sampling as the `default` tier runs it (`audit_boots.rs`).
const SAMPLING: Sampling = Sampling {
    exclude: ngfxe_node_upp::AUDIT_UNTICKED,
    ..Sampling::DEFAULT
};

/// What a links audit takes of its build: whether it was recorded on the DSP's own code, and whether its board has the
/// IrDA link.
#[derive(Clone, Copy)]
struct Links {
    own_code: bool,
    infrared: bool,
}

/// Runs `steps` in 250 k-step slices, giving each link the same bytes at each slice's start: the lines printed, the
/// end snapshot and how the run stopped.
fn run_links(image: &[u8], die: &str, l: Links, audit: Audit, steps: u64) -> (Vec<String>, Vec<u8>, RunStop) {
    let mut rest = vec!["--fbus-tcp", "127.0.0.1:0", "--link-log"];
    if l.infrared {
        rest.extend(["--ir-tcp", "127.0.0.1:0"]);
    }
    // not `ngfxe_tests::recorded_dsp`, which leaves out a build's default: options parsed here without `--dsp` carry
    // the stand-in (`ngfxe_args::native::parse_run_edge`), so a build recorded on its own code names it
    if l.own_code {
        rest.extend(["--dsp", "lle"]);
    }
    let o = options(die, &rest);
    let ins = SessionInputs {
        image: Some(Ok(image.to_vec())),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, ins).expect("the session opens");
    s.audit_mode(audit);
    let mut lines = Vec::new();
    let mut ev = Vec::new();
    let mut stop = RunStop::Budget;
    let mut k = 0u8;
    while s.steps() < steps {
        s.command(Command::LinkBytes {
            link: LinkId::FBUS,
            bytes: version_request(0x40 | (k & 7)),
        });
        if l.infrared {
            s.command(Command::LinkBytes {
                link: LinkId::IR,
                bytes: vec![0xFF, 0xFF, 0xC0, 0xFF, 0x3F, 0x01, 0x02, 0xC1],
            });
        }
        k = k.wrapping_add(1);
        let n = (steps - s.steps()).min(250_000);
        stop = s.run(GuestDuration::Steps(n));
        ev.clear();
        s.drain_events(&mut ev);
        for e in &ev {
            match e {
                Event::LinkBytes {
                    link,
                    to_phone,
                    step,
                    bytes,
                    ..
                } => lines.push(format!(
                    "link{} {} @{step} {bytes:02X?}",
                    link.0,
                    if *to_phone { ">>" } else { "<<" }
                )),
                _ => lines.extend(e.lines().iter().map(|l| l.text.clone())),
            }
        }
        if stop != RunStop::Budget {
            break;
        }
    }
    s.command(Command::SaveSnapshot);
    ev.clear();
    s.drain_events(&mut ev);
    let snap = ev
        .iter()
        .find_map(|e| match e {
            Event::Snapshot(t) if t.cause == SnapshotCause::Command => Some(t.bytes.clone()),
            _ => None,
        })
        .expect("the end snapshot");
    (lines, snap, stop)
}

/// `links audit <build>`: `--fbus-tcp` and, where the board has it, `--ir-tcp` (no endpoint; the pumps run all the
/// same), an FBUS request and SIR bytes every 250 k steps. The sampled audit (without `AUDIT_UNTICKED`) over 6 M steps
/// and `Audit::Full` over the first 600 k find nothing and leave the run's lines and end state unchanged. Batches and
/// sleep skips stop at every 1 ms pump (the link countdown is an entry of the single horizon).
fn audit_with_links(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = ngfxe_tests::read_image(build)?;
    let die = die(build)
        .ok_or_else(|| fail("the die vanished"))?
        .display()
        .to_string();
    let table = ngfxe_tests::builds().get(build).ok_or_else(|| fail("no such build"))?;
    let l = Links {
        own_code: table.recorded_on_own_code(),
        infrared: table.infrared(),
    };
    let t0 = Instant::now();
    for (what, audit, steps) in [
        ("sampled", Audit::Sampled(SAMPLING), 6_000_000u64),
        ("full", Audit::Full, 600_000),
    ] {
        let (plain_lines, plain_snap, plain_stop) = run_links(&image, &die, l, Audit::Off, steps);
        let (lines, snap, stop) = run_links(&image, &die, l, audit, steps);
        c.eq(&format!("the {what} audit stopped the run"), stop, plain_stop)?;
        c.ok(
            "the pump took a byte to the phone",
            lines.iter().any(|l| l.starts_with("link0 >>")),
        )?;
        c.eq(&format!("what the {what} audit's run printed"), lines, plain_lines)?;
        c.ok(
            &format!("the {what} audit changed nothing of the machine"),
            snap == plain_snap,
        )?;
    }
    say(&format!(
        "links audit {build}: the sampled audit over 6 M steps and the full one over 600 k, bytes on each link every \
         250 k: no finding, the runs' lines and states the unaudited runs' ({:.1} s)",
        t0.elapsed().as_secs_f64()
    ));
    Ok(())
}

/// Polls `f` over the program's stdout for up to `secs` of wall time.
fn wait_for<T>(out: &Buf, secs: u64, f: impl Fn(&str) -> Option<T>) -> Option<T> {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(secs) {
        if let Some(x) = f(&out.text()) {
            return Some(x);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// `ngfxe run --no-landmarks --flash <die> rest…` in a thread ([`in_thread`]) on the DSP `build` was recorded on: the
/// program's thread, its stdout, its stderr.
fn ngfxe_run(build: &str, die: &std::path::Path, rest: &[&str]) -> (std::thread::JoinHandle<u8>, Buf, Buf) {
    let mut args: Vec<OsString> = ["run", "--no-landmarks", "--flash"]
        .iter()
        .map(OsString::from)
        .collect();
    args.push(die.as_os_str().to_owned());
    args.extend(rest.iter().map(OsString::from));
    args.extend(ngfxe_tests::recorded_dsp(build).into_iter().map(OsString::from));
    in_thread(&args)
}

/// The address on the program's `fbus-tcp  listening on ADDR` line, waited for.
fn listening(out: &Buf) -> Result<String, Failed> {
    wait_for(out, 120, |t| hostlink::listening(t, "fbus-tcp")).ok_or_else(|| fail("no listening line"))
}

/// `a client on the cable <build>`: `ngfxe run --fbus-tcp 127.0.0.1:0 --link-log` with a TCP client connected from
/// the start. Its request, sent once the phone's FBUS driver is up, is ACKed by the phone's link layer; both ways are
/// logged, the client's session opens and closes in the event lines, and the report counts it.
fn a_client_on_the_cable(c: &mut Checks) -> Result<(), Failed> {
    let die = die(CABLE).ok_or_else(|| fail("the die vanished"))?;
    let (prog, out, err) = ngfxe_run(
        CABLE,
        &die,
        &["--fbus-tcp", "127.0.0.1:0", "--link-log", "--steps", "40M"],
    );
    let addr = listening(&out)?;
    // Connected from the start, the run is paced (at most 4 ms of guest time ahead of the wall): the 25.7 M steps after
    // the phone's first frame give this thread over a second to send, read the ACK and leave. A client connecting later
    // would meet a run going flat out.
    let mut client = TcpStream::connect(&addr).map_err(fail)?;
    client
        .set_read_timeout(Some(Duration::from_millis(200)))
        .map_err(fail)?;
    // the phone's FBUS driver is up once it sends its first frame (at 14.27 M steps on this die)
    wait_for(&out, 600, |t| t.contains("FBUS << @").then_some(())).ok_or_else(|| fail("no first FBUS frame"))?;
    client.write_all(&version_request(0x40)).map_err(fail)?;
    let mut got = Vec::new();
    let t0 = Instant::now();
    let ack = loop {
        let mut b = [0u8; 256];
        match client.read(&mut b) {
            Ok(n) if n > 0 => got.extend_from_slice(&b[..n]),
            _ => {}
        }
        if let Some(i) = got
            .windows(7)
            .position(|w| w[0] == 0x1E && w[3] == 0x7F && w[6] == 0xD1)
        {
            break Some(i);
        }
        if t0.elapsed() > Duration::from_secs(120) {
            break None;
        }
    };
    drop(client);
    let code = prog.join().map_err(|_| fail("the program panicked"))?;
    let text = out.text();
    c.ok(
        &format!("an ACK of the request came back ({} bytes): {got:02X?}", got.len()),
        ack.is_some(),
    )?;
    c.eq(&format!("the exit; stderr {}", err.text()), code, 0)?;
    for want in [
        "FBUS client 127.0.0.1:",
        "FBUS >> @",
        " D1 from 0C ftg 01 seq 40: 00 01 00 03 00",
        " ack D1 seq 00",
        "FBUS client gone at step ",
        "FBUS tcp 127.0.0.1:",
        "1 client(s), 0 refused; 16 byte(s) in",
    ] {
        c.ok(
            &format!(
                "{want:?} in what the run printed; its link lines:\n{}",
                text.lines()
                    .filter(|l| l.starts_with("FBUS"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            text.contains(want),
        )?;
    }
    let step_of = |what: &str| {
        text.lines()
            .find_map(|l| l.split_once(what))
            .and_then(|(_, r)| r.split_whitespace().next())
            .unwrap_or("?")
            .to_owned()
    };
    say(&format!(
        "a client on the cable {CABLE}: the phone ACKed the client's request over TCP (connected at step {}, gone at \
         step {}); the session's lines and the report are the recorded forms",
        step_of(" connected at step "),
        step_of(" gone at step ")
    ));
    Ok(())
}

/// `a client is seen at the next pump <build>`: a client that connects while the run goes flat out is seen at a 1 ms
/// pump (a multiple of 26,000 steps on the 26 MHz boards): the link pump polls the socket every 1 ms, client or not.
/// Seen only at a 4 M-step slice's end, a request could wait up to 428 ms of guest time for the phone's ACK.
fn a_client_is_seen_at_the_next_pump(c: &mut Checks) -> Result<(), Failed> {
    let die = die(PUMP).ok_or_else(|| fail("the die vanished"))?;
    let (prog, out, err) = ngfxe_run(PUMP, &die, &["--fbus-tcp", "127.0.0.1:0", "--steps", "40M"]);
    let addr = listening(&out)?;
    // the run goes flat out until the client is seen; then it is paced, and 40 M steps are 1.5 s of wall time
    let client = TcpStream::connect(&addr).map_err(fail)?;
    let code = prog.join().map_err(|_| fail("the program panicked"))?;
    drop(client);
    c.eq(&format!("the exit; stderr {}", err.text()), code, 0)?;
    let text = out.text();
    let at: u64 = text
        .lines()
        .find_map(|l| {
            l.strip_prefix("FBUS client ")
                .and_then(|r| r.split_once(" connected at step "))
        })
        .and_then(|(_, n)| n.trim().parse().ok())
        .ok_or_else(|| fail("no client line in what the run printed"))?;
    c.eq(
        &format!("the client seen at step {at} is at a 1 ms pump (not a slice's end)"),
        at % 26_000,
        0,
    )?;
    c.ok(&format!("seen before the run's end, at {at}"), at < 40_000_000)?;
    say(&format!(
        "a client is seen at the next pump {PUMP}: the client was seen at step {at}, a 1 ms pump"
    ));
    Ok(())
}

fn main() {
    let builds = ngfxe_tests::builds().trialled().family("upp").selected();
    let mut trials: Vec<_> = builds
        .ids()
        .into_iter()
        .map(|build| {
            trial::on_die(&format!("links audit {build}"), build, true, move |c| {
                audit_with_links(build, c)
            })
        })
        .collect();
    if builds.has(CABLE) {
        let name = format!("a client on the cable {CABLE}");
        trials.push(trial::on_die(&name, CABLE, true, a_client_on_the_cable));
    }
    if builds.has(PUMP) {
        let name = format!("a client is seen at the next pump {PUMP}");
        trials.push(trial::on_die(&name, PUMP, true, a_client_is_seen_at_the_next_pump));
    }
    trial::run_within_jobs(trials);
}
