// SPDX-License-Identifier: MPL-2.0

//! `ngfxe run IMAGE [options]` (options: `ngfxe_args::native`): a headless session run to its end in slices on this
//! thread; what it gives goes out as it comes.
//!
//! - Events: the run's text lines on their streams (with `ngfxe`'s name on a refusal to open), or with `--json` one
//!   JSON object per event on stdout ([`crate::json`]).
//! - Files: the snapshots (`--snapshot-at`, `--snapshot-out`; a replayed `SaveSnapshot` goes beside the latter, named
//!   by its step), the DR4T and LST1 traces, `--nor-out`'s flash image, and the MDI transcript (`ngfxe_mdi::mdit`),
//!   which `--dsp replay:FILE` reads back.
//! - Landmarks: `--signatures FILE` (`ngfxe.signatures/1`), else the built-in set the firmware's pairing chooses
//!   (`SessionInputs::builtin_signatures`; the replay log records its identity); `--no-landmarks` runs with none.
//! - The replay log: `--log LOG` writes it; `--replay LOG` runs the session again ([`replay`]) with its options, its
//!   inputs checked by SHA-256 and its commands at their steps, to `--steps` (the step the session ended at
//!   reproduces its end) or to the last record. Camera frames and microphone sound come from the log's `live/` store.
//!   A replay opens no host link and fetches nothing: the log holds every input.
//! - The host side: `--camera FILE`, `--mic` and `--rtc` are read before the session opens; the host links listen
//!   (`ngfxe_hostlink`) and `--audio-out` opens; between slices go the sound, the screenshots, the rewind ring's
//!   captures, the links' bytes, logs and pacing; at the end the WAV closes, the links report, `--rtc` is saved.
//! - `--install FILE…` ([`install`]): each link's far end is a PC tool's TCP endpoint and the virtual PC, one at a time
//!   (`ngfxe_hostlink::FarEnd`); the virtual PC runs on guest time, in 1 ms slices while it has work.
//! - The internet through this computer (`--net internet=host`): the operator's gateway's requests
//!   (`Event::InternetRequest`) are fetched by `ngfxe-host-fetch`, or answered from `--internet-from DIR`, and given
//!   back as `Command::InternetAnswer` at the top of a slice. The network's answers come late and the machine runs on
//!   meanwhile; a canned answer is given at the next slice's top, so a test stays deterministic. Adapting or serving
//!   the content (`--net content=…`) is the machine's own.
//!
//! The slice, link and snapshot plumbing is `ngfxe_hostlink`'s, shared with the apps' driver. Parts: [`front`] flags,
//! [`open`] inputs, [`out`] outputs, [`ports`] host ports, [`world`] ([`mms`], [`mail`], [`mailbox`], [`sync`], [`ota`], [`plug`]),
//! [`install`], [`replay`], [`speed`].

use std::ffi::OsString;
use std::path::Path;

use ngfxe_app_model::content::ContentFile;
use ngfxe_args::native::{NativeError, parse_run_edge};
use ngfxe_emu_proto::api::{BlobKind, Event};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{ExitKind, OpenStage};
use ngfxe_emu_session::dsp::DspRequest;
use ngfxe_emu_session::open::media;
use ngfxe_emu_session::replay::player;
use ngfxe_emu_session::{GuestDuration, OpenError, RunStop, Session};
use ngfxe_host::clock::{HostTime, Native as NativeTime, Sleep as _};
use ngfxe_host::console::{Console, To};
use ngfxe_host::files::{self, Appender, Native, ReadError};
use ngfxe_host::outputs::AudioOut;
use ngfxe_hostlink::frontend::{self, guest_of};
use ngfxe_hostlink::virtual_pc::Transport;
use ngfxe_hostlink::{FarEnd, Links, SliceAsk, TcpEndpoint};
use serde_json::json;

use crate::exit;
use bluetooth::Air;
use front::Front;
use install::Installing;
use out::{Outputs, Printer, drain, to};
use ports::Ports;
use replay::{Log, LogWriter};
use speed::SpeedMeter;
use world::World;

/// Steps per run slice: the events and the traces are drained between slices.
const SLICE: u64 = 1 << 22;
/// Steps per slice while a trace is written.
const SLICE_TRACED: u64 = 1 << 20;

mod bluetooth;
#[cfg(feature = "tiku")]
pub(crate) mod bringup;
mod due;
pub(crate) mod front;
mod install;
mod mail;
mod mailbox;
mod mms;
pub(crate) mod open;
mod ota;
mod out;
mod parts;
mod pictures;
mod plug;
mod ports;
mod replay;
mod speed;
mod sync;
mod world;

/// What a run keeps between its slices.
struct Out {
    /// How it prints.
    print: Printer,
    /// The files it writes.
    files: Outputs,
    /// The host links: each far end a PC tool's TCP endpoint (the options') and the virtual PC.
    links: Links<FarEnd<TcpEndpoint>>,
    /// Lines the links made while an event was handled.
    lines: Vec<String>,
    /// `--install`'s flow.
    install: Option<Box<Installing>>,
    /// `--bluetooth`'s PC.
    air: Option<Box<Air>>,
    /// The host's ports: the internet through this computer, the relay, the push-to-talk link, the built-in sounds.
    ports: Ports,
    /// What the world gives the phone: messages, suites over the air, accessories.
    world: World,
}

/// Why a run stopped early.
enum Halt {
    /// The session ended (its end of run still to do).
    Ended,
    /// A file could not be written: exit with this.
    Failed(u8),
}

/// The host links after a slice, before its events: moves the virtual PC's clock to the session's guest time and
/// reports a client that has gone first (a link is polled before it is written to). Nothing without a link
/// (`Links::before_events`).
fn links_check(con: &mut Console, s: &Session, out: &mut Out) {
    out.links.before_events(s, &mut out.lines);
    out.print.say_lines(con, out.lines.drain(..));
}

/// The host links after a slice: their polls' lines (each flushed), the clients' bytes to the session, the pacing.
/// Nothing without a link (`Links::after_events`, `Links::pace_with`).
fn links_after(con: &mut Console, s: &mut Session, out: &mut Out, clock: &NativeTime) {
    let tick = s.tick();
    out.links.after_events(s, clock.wall_us(), &mut out.lines);
    out.print.say_lines(con, out.lines.drain(..));
    out.links.pace_with(tick, clock);
}

/// `--install` after a slice ([`install`]): the files queued at their step, the virtual PC's updates, its next jobs;
/// the lines are printed even under `--quiet` (they are what was asked for).
fn install_after(con: &mut Console, s: &mut Session, out: &mut Out) {
    let Some(i) = out.install.as_mut() else {
        return;
    };
    let mut lines = Vec::new();
    i.after_slice(s, &mut out.links, &mut lines);
    out.print.say_lines(con, lines);
}

/// `--bluetooth` after a slice ([`bluetooth`]): what is due, what became of the rest; the lines are printed even under
/// `--quiet`.
fn air_after(con: &mut Console, s: &mut Session, out: &mut Out) {
    let Some(a) = out.air.as_mut() else {
        return;
    };
    let mut lines = Vec::new();
    a.after_slice(s, &mut out.links, &mut lines);
    out.print.say_lines(con, lines);
}

/// Runs the session to the step count `target` (or its end), in slices, its output drained between them; while a host
/// link's client is connected, slices of 1 ms of guest time, paced to the wall.
fn run_to(
    con: &mut Console,
    s: &mut Session,
    out: &mut Out,
    buf: &mut Vec<Event>,
    target: u64,
    replaying: bool,
) -> Result<(), Halt> {
    let slice = if s.options().instruments.trace.is_some() || s.options().instruments.lstrace.is_some() {
        SLICE_TRACED
    } else {
        SLICE
    };
    let link_budget = ngfxe_hostlink::links::pump_steps(s.machine_hz());
    let clock = NativeTime::new();
    while s.steps() < target {
        if out.install.as_ref().is_some_and(|i| i.finished()) {
            break;
        }
        // no slice while a tool's acknowledgement is late: the links are polled until it comes or the hold is over
        while let Some(us) = out
            .links
            .hold(s.steps(), s.tick(), clock.wall_us(), true, &mut out.lines)
        {
            clock.sleep_us(us);
            links_check(con, s, out);
            links_after(con, s, out, &clock);
        }
        out.print.say_lines(con, out.lines.drain(..));
        // a link's socket is polled every 1 ms of guest time, a client connected or not; the virtual PC answers at the
        // same pace while it has work
        let plan = out.links.plan(SliceAsk {
            pc_work: out.install.as_ref().is_some_and(|i| i.busy()),
            unpaced: true,
        });
        // the push-to-talk link's pump: 1 ms slices while the far side is joined, no further ahead of it than the
        // lockstep's window
        ports::poc_gate(con, s, out, &clock);
        let poc = out.ports.poc_joined();
        let budget = if plan.pump || poc { link_budget } else { slice };
        // --mms-in's messages due by now and --mms-echo, --mail-in's mails, --sync-in's entries, --plug's and
        // --unplug's accessories, --ota-offer's suites before the first slice
        out.world.give(s);
        // a slice ends at the next step each queue names: --install-at's (the files are queued there exactly),
        // --bluetooth's, --mms-in's, --mail-in's and --sync-in's (what it gives is given there exactly) and --plug's (the
        // accessory moves there exactly)
        let now = s.steps();
        let ends = [
            out.install.as_ref().and_then(|i| i.due(now)),
            out.air.as_ref().and_then(|a| a.due(now)),
            out.world.next(now),
        ];
        let n = ends
            .into_iter()
            .flatten()
            .fold((target - now).min(budget), |n, at| n.min(at - now));
        let stop = s.run(GuestDuration::Steps(n));
        links_check(con, s, out);
        drain(con, s, out, buf);
        ports::internet_after(con, s, out, buf);
        if !replaying {
            ports::sounds_after(con, s, out, buf);
        }
        ports::relay_after(con, s, out, buf);
        if let Some(code) = out.files.failed {
            return Err(Halt::Failed(code));
        }
        if s.exit() == ExitKind::SnapshotRefused {
            return Err(Halt::Failed(exit::REJECTED));
        }
        match stop {
            RunStop::Budget => {}
            // an interactive session waits for the power key: a replay's next record may be it
            RunStop::Off if replaying => {}
            RunStop::Ended(_) | RunStop::Broken(_) | RunStop::Off | RunStop::Paused | RunStop::Need(_) => {
                return Err(Halt::Ended);
            }
        }
        links_after(con, s, out, &clock);
        ports::poc_after(con, s, out, &clock);
        install_after(con, s, out);
        air_after(con, s, out);
    }
    Ok(())
}

/// Prints a usage refusal.
fn usage(con: &mut Console, e: &NativeError) -> u8 {
    match e {
        NativeError::Clap(c) => crate::clap_exit(con, c),
        other => {
            con.line(To::Err, &other.to_string());
            exit::USAGE
        }
    }
}

/// `ngfxe run`'s arguments: the options, `ngfxe`'s own flags, what `--dsp` asked for (boxed to keep `main`'s frame
/// under the stack bound).
#[inline(never)]
fn parse(args: Vec<OsString>) -> Result<Box<(SessionOptions, Front, DspRequest)>, NativeError> {
    let argv = std::iter::once(OsString::from("ngfxe run")).chain(args);
    parse_run_edge::<Front>(argv).map(Box::new)
}

/// `ngfxe run`: its arguments after `run`; its exit code.
pub(crate) fn main(args: Vec<OsString>, con: &mut Console) -> u8 {
    let mut parsed = match parse(args) {
        Ok(x) => x,
        Err(e) => return usage(con, &e),
    };
    let (cli, front, dsp) = &mut *parsed;
    let log = match &front.replay {
        Some(p) => match replay::read(p) {
            Ok(l) => Some(l),
            Err(why) => {
                con.line(To::Err, &format!("ngfxe run: {why}"));
                return exit::REJECTED;
            }
        },
        None => None,
    };
    let o = match &log {
        // the log's options set the DSP like every other option; a choice per slot would differ from them
        Some(_) if matches!(dsp, DspRequest::PerSlot(_)) => {
            con.line(
                To::Err,
                "ngfxe run: --replay takes the session's DSP from its log; --dsp may not name slots beside it",
            );
            return exit::USAGE;
        }
        Some(l) => match replay::options(&l.header.options, cli) {
            Ok(o) => o,
            Err(why) => {
                con.line(To::Err, &format!("ngfxe run: {why}"));
                return exit::USAGE;
            }
        },
        None => core::mem::take(cli),
    };
    session(con, o, front, log.as_ref(), dsp)
}

/// The run's outputs as the session starts (its own frame, to keep `session`'s under the stack bound).
fn new_out(o: &SessionOptions, front: &Front, quiet: bool) -> Result<Box<Out>, String> {
    Ok(Box::new(Out {
        print: Printer {
            json: front.json,
            quiet,
        },
        files: Outputs::new(o, quiet),
        links: Links::default(),
        lines: Vec::new(),
        install: None,
        air: None,
        ports: Ports::new(front)?,
        world: World::default(),
    }))
}

/// The SIM card's file `at` beside the die `--nor-out` wrote, made the card the phone was left with (`card`), or none
/// where that is a new one: a file of another run there would be laid with this die. A file that holds no card is moved
/// aside, never lost; the line that says so is returned.
///
/// # Errors
/// Why it was not, in words: one that is there and does not read is left as it is.
fn put_card(at: &str, card: Option<&[u8]>) -> Result<Option<String>, String> {
    let mut said = None;
    match files::read_again(at, None) {
        Err(ReadError::Missing) => {}
        Ok(b) if media::card(&b).is_ok() => {}
        Ok(_) => {
            let to = files::set_aside(Path::new(at))
                .map_err(|e| format!("{at} holds no SIM card and cannot be moved aside: {e}"))?;
            said = Some(format!("{at} held no SIM card; it is kept as {}", to.display()));
        }
        Err(_) => {
            return Err(format!(
                "{at} cannot be read, so it was left as it is (the die is written)"
            ));
        }
    }
    let r = match card {
        Some(c) => {
            let at = Path::new(at);
            files::write_atomic(at, &files::process_tmp(at), c).map_err(|e| e.error)
        }
        None => match std::fs::remove_file(at) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        },
    };
    r.map(|()| said).map_err(|_| format!("cannot write {at}"))
}

/// The memory card the phone was left with, as its file `at` beside the die `--nor-out` wrote; with none in, no file is left
/// there. A card that lies there already is somebody's: unless it is the one this run had in (`own`), it is moved aside, and the
/// line that says so is returned.
///
/// # Errors
/// Why it was not, in words: what lay there is still there.
fn put_memory_card(at: &str, card: Option<&[u8]>, own: bool) -> Result<Option<String>, String> {
    let path = Path::new(at);
    let mut said = None;
    if !own && path.symlink_metadata().is_ok() {
        let to = files::set_aside(path)
            .map_err(|e| format!("another memory card lies at {at} and cannot be moved aside: {e}"))?;
        said = Some(format!(
            "another memory card lay at {at}; it is kept as {}",
            to.display()
        ));
    }
    if let Some(c) = card {
        files::write_atomic(path, &files::process_tmp(path), c).map_err(|_| format!("cannot write {at}"))?;
    }
    Ok(said)
}

/// Opens the session and runs it (a plain run or a replay), then its end.
fn session(con: &mut Console, mut o: SessionOptions, front: &Front, log: Option<&Log>, dsp: &DspRequest) -> u8 {
    // a replay gives the session what the logged one had: the built-in set only when its header holds a landmark set
    // that no file of its options names (the blob is then the set's identity, which the header check compares)
    // `--no-landmarks`: none at all
    let builtin =
        !front.no_landmarks && log.is_none_or(|l| l.header.blobs.iter().any(|(k, _)| *k == BlobKind::Signatures));
    let clock = NativeTime::new();
    let placement = match front.placement() {
        Ok(p) => p,
        Err(why) => {
            con.line(To::Err, &format!("ngfxe run: {why}"));
            return exit::USAGE;
        }
    };
    let mut ins = open::inputs(&o, builtin, clock.unix_seconds(), placement);
    // a replay's RTC: the state its log's header pins, the one the logged machine started with (its options name no
    // `--rtc` file: `replay::options`); none where the logged session had none
    if let Some(rtc) = log.and_then(|l| l.header.rtc) {
        ins.rtc = Some(Ok(Some(rtc)));
    }
    // an image of a family being brought up: each option its node does not take is refused by name before anything
    // runs (run::bringup)
    #[cfg(feature = "tiku")]
    if let Some(code) = bringup::refuse(con, &o, front, dsp, &ins) {
        return code;
    }
    let quiet = o.outputs.quiet;
    let mut out = match new_out(&o, front, quiet) {
        Ok(out) => out,
        Err(why) => {
            con.line(To::Err, &format!("ngfxe run: {why}"));
            return exit::USAGE;
        }
    };
    if out.ports.sounds.folder.is_none() && front.sounds.is_none() && log.is_none() && !quiet {
        out.print
            .say(con, Stream::Stderr, &format!("ngfxe run: {}", ports::NO_SOUNDS));
    }
    // the built-in sounds come from this computer's folder; a replay takes them from its log's records, from the same
    // folder (its header names the set)
    ins.sounds = out.ports.sounds.folder.is_some()
        && log.is_none_or(|l| l.header.blobs.iter().any(|(k, _)| *k == BlobKind::Sounds));
    // the DSP the image's build names, where the command line left it out or named slots (a replay's is its log's)
    if log.is_none() {
        match open::dsp_at_the_edge(&mut o, &mut ins, dsp) {
            Ok(Some(note)) if !quiet => out.print.say(con, Stream::Stderr, &format!("ngfxe run: {note}")),
            Ok(_) => {}
            Err(why) => {
                con.line(To::Err, &format!("ngfxe run: {why}"));
                return exit::USAGE;
            }
        }
    }
    // the internet through this computer and the relay: not in a replay (its log answers)
    if let Err(code) = out.ports.open(con, &o, front, log.is_some()) {
        return code;
    }
    if let Some(why) = ports::poc_link_refused(&o, front, log.is_some()) {
        con.line(To::Err, &format!("ngfxe run: {why}"));
        return exit::USAGE;
    }
    // --mms-in's pictures, --mail-in's and --sync-in's files, --ota-offer's suites and --plug's accessories, read
    // before anything runs
    match World::read(&o, front) {
        Ok(w) => out.world = w,
        Err(why) => {
            con.line(To::Err, &format!("ngfxe run: {why}"));
            return exit::REJECTED;
        }
    }
    // --bluetooth's files, read before anything runs
    match bluetooth::parse(&front.bluetooth, front.bluetooth_out.as_deref()) {
        Ok(a) => out.air = a,
        Err(why) => {
            con.line(To::Err, &format!("ngfxe run: {why}"));
            return exit::REJECTED;
        }
    }
    // the session tells each change of a mailbox that is kept
    if front.mailbox.is_some() {
        o.net.cell.mailbox = true;
    }
    // --install's files, read before anything runs (a file that does not read is refused by its name)
    let mut files = Vec::new();
    for path in &front.install {
        match files::read(path, Some(install::READ_MAX)) {
            Ok(bytes) => files.push(ContentFile::new(path, bytes)),
            Err(e) => {
                let why = match e {
                    ReadError::Unread(n) => format!("larger than the {n} bytes any phone here takes"),
                    ReadError::Missing | ReadError::CannotOpen => String::from("cannot open"),
                };
                con.line(To::Err, &format!("ngfxe run: --install {path}: {why}"));
                return exit::REJECTED;
            }
        }
    }
    // --cover-suite's JAD and JAR, read before anything runs
    if let Some(path) = &front.cover_suite {
        match open::cover_suite_files(path) {
            Ok(f) => ins.cover_suite = Some(f),
            Err(why) => {
                con.line(To::Err, &format!("ngfxe run: --cover-suite {path}: {why}"));
                return exit::REJECTED;
            }
        }
    }
    if let Some(t) = &o.instruments.trace {
        match Appender::create(t.as_str()) {
            Ok(a) => out.files.trace = Some(a),
            Err(_) => ins.trace_refused = true,
        }
    }
    if let Some(p) = &front.mdi_transcript {
        match Appender::create(p) {
            Ok(a) => out.files.mdit = Some(a),
            Err(_) => {
                con.line(To::Err, &format!("ngfxe run: cannot write --mdi-transcript {p}"));
                return exit::REJECTED;
            }
        }
    }
    // the host links listen (a replay's peers are its log) and the sound's file is opened before the build
    let endpoints = if log.is_none() {
        let (endpoints, listening) = Links::listen(&o);
        ins.listening = listening;
        endpoints
    } else {
        [None, None]
    };
    if let Some(p) = &o.outputs.audio_out {
        match AudioOut::create(&Native, p.as_str(), ngfxe_emu_session::AUDIO_RATE) {
            Ok(a) => out.files.audio = Some(a),
            Err(_) => ins.audio_out_refused = true,
        }
    }
    let mut s = match Session::open(o.clone(), ins) {
        Ok(s) => s,
        Err(e) => return refused(con, &mut out, &o, &e),
    };
    // the MDI transcript from the open on, before the first run: the file covers the whole run
    if out.files.mdit.is_some() {
        s.record_mdi_transcript();
    }
    far_ends(&mut out, endpoints, &s);
    if let Err(code) = ports::poc_open(con, &mut out, front, &s) {
        return code;
    }
    if !files.is_empty()
        && let Err(code) = installing(con, &mut out, &s, files, front, o.run.steps == 0)
    {
        return code;
    }
    opened(con, s, &o, front, log, out, &clock)
}

/// Says why the session was not opened; the exit code. Apart from [`session`], whose frame would grow past clippy's stack
/// threshold.
#[inline(never)]
fn refused(con: &mut Console, out: &mut Out, o: &SessionOptions, e: &OpenError) -> u8 {
    if let (Some(p), true) = (&o.outputs.audio_out, e.stage < OpenStage::AudioOut) {
        drop(out.files.audio.take());
        let _ = files::create(p.as_str());
    }
    let code = crate::code_of(e.exit);
    if out.print.json {
        let printed: Vec<_> = e.printed.iter().map(|l| (format!("{:?}", l.stream), &l.text)).collect();
        crate::json::line(
            con,
            &json!({"Refused": {"stage": format!("{:?}", e.stage), "printed": printed, "lines": e.lines, "exit": code}}),
        );
    } else {
        for l in &e.printed {
            con.line(to(l.stream), &l.text);
        }
        con.flush(); // stdout waits in a buffer and stderr does not: the refusal comes last
        for (k, l) in e.lines.iter().enumerate() {
            if k == 0 {
                con.line(To::Err, &format!("ngfxe run: {l}"));
            } else {
                con.line(To::Err, l);
            }
        }
    }
    code
}

/// The --install files queued on the open session, into --install-into's folder where one is named (a folder it can't
/// take refused in words: [`exit::USAGE`]). Apart from [`session`], whose frame would grow past clippy's stack threshold.
#[inline(never)]
fn installing(
    con: &mut Console,
    out: &mut Out,
    s: &Session,
    files: Vec<ContentFile>,
    front: &Front,
    until_done: bool,
) -> Result<(), u8> {
    let into = match front.install_into.as_deref().map(install::folder).transpose() {
        Ok(into) => into,
        Err(why) => {
            con.line(To::Err, &format!("ngfxe run: {why}"));
            return Err(exit::USAGE);
        }
    };
    out.install = Some(Box::new(Installing::new(
        s,
        files,
        front.install_at,
        front.install_over,
        into,
        until_done,
    )));
    Ok(())
}

/// The run's links: each link's far end the PC tool's endpoint the options named, and the virtual PC.
#[inline(never)]
fn far_ends(out: &mut Out, endpoints: [Option<TcpEndpoint>; 2], s: &Session) {
    let now = guest_of(s);
    let [f, i] = endpoints;
    let far = [
        f.map(|e| FarEnd::new(Some(e), Transport::Fbus, now)),
        i.map(|e| FarEnd::new(Some(e), Transport::Irda, now)),
    ];
    let o = s.options();
    out.links = Links::with(far, o.links.link_log, o.outputs.quiet, s.machine_hz());
}

/// The run of an opened session: its log, the run (or the replay), its end.
#[inline(never)]
fn opened(
    con: &mut Console,
    mut s: Session,
    o: &SessionOptions,
    front: &Front,
    log: Option<&Log>,
    mut out: Box<Out>,
    clock: &NativeTime,
) -> u8 {
    if let Some(l) = log {
        let now = s.replay_header();
        if let Some(why) = player::header_difference(&l.header, &now) {
            out.print
                .say(con, Stream::Stderr, &format!("ngfxe run: --replay: {why}"));
            return exit::REJECTED;
        }
        if let Some(warning) = player::behaviour_unchecked(&l.header, &now) {
            out.print
                .say(con, Stream::Stderr, &format!("ngfxe run: --replay: {warning}"));
        }
    }
    if let Some(p) = &front.log {
        match LogWriter::create(p, &s.replay_header()) {
            Ok(w) => {
                out.files.log = Some(w);
                // a log asked for keeps the live inputs its records name (a replayed live session's)
                s.keep_live_inputs(true);
            }
            Err(why) => {
                out.print.say(con, Stream::Stderr, &format!("ngfxe run: {why}"));
                return exit::REJECTED;
            }
        }
    }
    if o.instruments.speed_every != 0 {
        out.files.meter = Some(SpeedMeter::new(s.steps()));
    }
    let mut buf = Vec::new();
    drain(con, &mut s, &mut out, &mut buf);
    // the built-in sounds a restored machine calls for, answered before its first step (a replay's come from its log)
    if log.is_none() {
        ports::sounds_after(con, &mut s, &mut out, &mut buf);
    }
    let ran = match log {
        Some(l) => replay::play(con, &mut s, &mut out, &mut buf, l, &front.snapshots),
        None => {
            // with a host link and no --steps, until stopped; with --install and none, until the queue is done
            let steps = if o.run.steps == 0 && (out.links.any() || out.install.is_some()) {
                0x7FFF_FFFF_FFFF_FFFF
            } else {
                o.run.steps
            };
            let target = s.steps().saturating_add(steps);
            run_to(con, &mut s, &mut out, &mut buf, target, false).or_else(|h| match h {
                Halt::Ended => Ok(()),
                Halt::Failed(c) => Err(c),
            })
        }
    };
    if let Err(code) = ran {
        if let Some(l) = out.files.log.as_mut() {
            l.flush();
        }
        return code;
    }
    finish(con, s, o, &mut out, &mut buf, clock)
}

/// The end of the run and the files after it (the run's tail lines); the exit code.
fn finish(
    con: &mut Console,
    mut s: Session,
    o: &SessionOptions,
    out: &mut Out,
    buf: &mut Vec<Event>,
    clock: &NativeTime,
) -> u8 {
    s.end();
    drain(con, &mut s, out, buf);
    // the push-to-talk link's counts, after the session's own end
    if let Some(p) = out.ports.poc.take()
        && !o.outputs.quiet
    {
        out.print.say(con, Stream::Stdout, &p.report());
    }
    if let Some(code) = out.files.failed {
        return code;
    }
    let quiet = o.outputs.quiet;
    let end_step = s.end_snapshot_step();
    let end_error = s.end_snapshot_error().map(String::from);
    let lst1 = s.lst1_counts();
    let rewind_line = s.rewind_report(out.files.rewind.n_written);
    let f = s.finish();
    let mut code = crate::code_of(f.exit);
    if let (Some(p), Some(r)) = (&o.rtc.file, &f.rtc) {
        let cell = frontend::inputs::backup_cell(r);
        if ngfxe_host::rtc::save(&Native, p.as_str(), &cell, clock.unix_seconds()).is_err() {
            out.print.say(
                con,
                Stream::Stderr,
                &format!("ngfxe run: cannot write --rtc {}", p.as_str()),
            );
            return exit::REJECTED;
        }
    }
    if let Some(base) = &o.snapshots.out {
        let failed = match (&out.files.end_snapshot, end_error) {
            (_, Some(why)) => Some(why),
            (Some(Err(why)), None) => Some(why.clone()),
            _ => None,
        };
        if let Some(why) = failed {
            out.print.say(
                con,
                Stream::Stderr,
                &format!("ngfxe run: cannot write snapshot {}: {why}", base.as_str()),
            );
            return exit::REJECTED;
        }
        if !quiet {
            out.print.say(
                con,
                Stream::Stdout,
                &format!(
                    "snapshot  step {} -> {} (end of run)",
                    end_step.unwrap_or(0),
                    base.as_str()
                ),
            );
        }
    }
    if let (Some(l), false) = (rewind_line, quiet) {
        out.print.say(con, Stream::Stdout, &l);
    }
    if let Some(p) = &o.media.nor_out {
        // the die the session left, read through its handle (held whole: its slice)
        let die = f
            .media
            .first()
            .and_then(|(_, m)| ngfxe_emu_session::surface::read_whole(&**m).ok())
            .unwrap_or_default();
        let die = &*die;
        if files::write(p.as_str(), die).is_err() {
            out.print
                .say(con, Stream::Stderr, &format!("ngfxe run: cannot write {}", p.as_str()));
            return exit::REJECTED;
        }
        out.print.wrote(con, "nor", p.as_str(), die.len());
        if !quiet {
            out.print.say(
                con,
                Stream::Stdout,
                &ngfxe_fw_write::lay::nor_out_line(p.as_str(), die.len()),
            );
        }
        // the phone's other memories (the 6230's NAND) beside the die, as a run from that die reads them; a memory card
        // is the person's, written below as its file
        for (slot, m) in f.media.iter().skip(1) {
            let own = slot.0.rsplit_once('.').map_or(slot.0.as_str(), |(_, own)| own);
            if own == media::MMC {
                continue;
            }
            let at = media::beside(p.as_str(), own);
            let bytes = ngfxe_emu_session::surface::read_whole(&**m);
            let Some(len) = bytes.ok().and_then(|b| files::write(&at, &b).ok().map(|()| b.len())) else {
                out.print
                    .say(con, Stream::Stderr, &format!("ngfxe run: cannot write {at}"));
                return exit::REJECTED;
            };
            out.print.wrote(con, own, &at, len);
            if !quiet {
                let line = format!("{:<9} {at} ({len} bytes)", format!("{own}-out"));
                out.print.say(con, Stream::Stdout, &line);
            }
        }
        // what was put on the SIM card, beside the die: a run from that die lays it back
        let at = media::beside(p.as_str(), media::SIM);
        let place = |p: &str| std::fs::canonicalize(p).ok();
        let same = o
            .media
            .image
            .as_ref()
            .is_some_and(|i| place(i.path().as_str()) == place(p.as_str()));
        let empty = matches!(
            ngfxe_emu_session::spec::sim(&o.sim.spec),
            Ok(ngfxe_emu_session::spec::SimCard::None)
        );
        // the die's own card, out of the phone for this run, stays with it
        if f.broken.is_none() && !(same && empty) {
            match put_card(&at, f.sim.as_deref()) {
                Ok(aside) => {
                    if let Some(a) = aside {
                        out.print.say(con, Stream::Stderr, &format!("ngfxe run: {a}"));
                    }
                }
                Err(why) => {
                    out.print.say(con, Stream::Stderr, &format!("ngfxe run: {why}"));
                    return exit::REJECTED;
                }
            }
        }
        // the memory card, beside the die too; one that lies beside the die this run started from is the run's own
        let mmc = media::beside(p.as_str(), media::MMC);
        if f.broken.is_none() && (f.card.is_some() || !same) {
            match put_memory_card(&mmc, f.card.as_deref(), same) {
                Ok(aside) => {
                    if let Some(a) = aside {
                        out.print.say(con, Stream::Stderr, &format!("ngfxe run: {a}"));
                    }
                }
                Err(why) => {
                    out.print.say(con, Stream::Stderr, &format!("ngfxe run: {why}"));
                    return exit::REJECTED;
                }
            }
        }
        if let Some(card) = &f.card {
            out.print.wrote(con, "card", &mmc, card.len());
            if !quiet {
                let line = format!("card-out  {mmc} ({} bytes)", card.len());
                out.print.say(con, Stream::Stdout, &line);
            }
        }
        if let Some(card) = &f.sim {
            out.print.wrote(con, "sim", &at, card.len());
            if !quiet {
                let line = format!("sim-out   {at} ({} bytes)", card.len());
                out.print.say(con, Stream::Stdout, &line);
            }
        }
    }
    out.files.flush();
    if let (Some(p), false) = (&o.instruments.lstrace, quiet) {
        let ([st, data, events], from) = lst1.unwrap_or(([0; 3], 0));
        out.print.say(
            con,
            Stream::Stdout,
            &format!(
                "lstrace   {}: {st} step(s), {data} data record(s), {events} event(s) from step {from}",
                p.as_str()
            ),
        );
    }
    if f.broken.is_some() {
        code = exit::FAILURE;
    }
    // --install: what became of the files; a refusal fails the run, items not done make it partial
    if let Some(i) = &out.install {
        let (line, c) = i.summary();
        out.print.say(con, Stream::Stdout, &line);
        if code == exit::OK {
            code = c;
        }
    }
    // --bluetooth: the same
    if let Some(a) = &out.air {
        let (line, c) = a.summary();
        out.print.say(con, Stream::Stdout, &line);
        if code == exit::OK {
            code = c;
        }
    }
    if out.print.json {
        crate::json::line(
            con,
            &json!({"Exit": {"code": code, "kind": format!("{:?}", f.exit), "broken": f.broken}}),
        );
    }
    code
}

#[cfg(test)]
mod card_tests {
    use super::*;

    /// The card beside a die that was written: the one the phone was left with, or none where that is a new one, so a card
    /// of an earlier run is never laid with this die; what holds no card is moved aside, and what does not read is left.
    #[test]
    fn the_card_beside_a_written_die_is_that_die_s() {
        let d = ngfxe_testkit::scratch::TempDir::new("cli-card").unwrap();
        let path = d.path().join("x.sim");
        let at = path.display().to_string();
        let (one, two) = (&b"NGSC\x01"[..], &b"NGSC\x01\x7F\x10\x6F\x3A\0\0\x1C"[..]);
        assert_eq!(put_card(&at, None), Ok(None));
        assert_eq!(put_card(&at, Some(one)), Ok(None));
        assert_eq!(put_card(&at, Some(two)), Ok(None));
        assert_eq!(std::fs::read(&path).unwrap(), two);
        // a run that left a new card: the one of the run before goes
        assert_eq!(put_card(&at, None), Ok(None));
        assert!(!path.exists());
        files::write(&at, b"contacts of a later ngfxe").unwrap();
        let said = put_card(&at, Some(one)).unwrap().expect("said");
        assert!(said.contains("x.sim.bad"), "{said}");
        assert_eq!(std::fs::read(&path).unwrap(), one);
        assert_eq!(
            std::fs::read(d.path().join("x.sim.bad")).unwrap(),
            b"contacts of a later ngfxe"
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(put_card(&at, None).unwrap_err().contains("left as it is"));
        assert!(path.is_dir());
    }
}
