// SPDX-License-Identifier: MPL-2.0

//! The host's ports a run answers: the internet through this computer (`--net internet=host`), the relay (`--net
//! relay=on`), the push-to-talk link (`--poc-link`) and the built-in sounds. The machine asks during a slice (an event)
//! and runs on; each answer is given at a stop as a session command, and its line printed. None of the first three
//! opens in a replay, whose log holds what they gave; a replay's built-in sounds come from its log's records, out of the
//! same folder.
//!
//! - Internet: the network's answers as they come (the machine does not wait), or the canned internet's
//!   (`--internet-from DIR`), made at once and given at the next stop so a test stays deterministic;
//!   `--internet-late STEPS` holds each that many steps.
//! - Relay: this computer's sockets, or with `--internet-from` the canned relay, which echoes.
//! - Push-to-talk: the far side's frames, this side's guest time, and the lockstep that keeps the two within a window
//!   of each other (`ngfxe_hostlink::poc`).
//! - Built-in sounds: the folder's files (`--sounds`), each answered at the stop after it was asked for; a missing one
//!   is reported once and stays silent.

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{NetAnswer, NetRequest, RelayAsk};
use ngfxe_emu_session::Session;
use ngfxe_host::clock::{HostTime, Native as NativeTime};
use ngfxe_host::console::{Console, To};
use ngfxe_host::sounds::{MANIFEST, Sounds};
use ngfxe_host_fetch::relay::Relay;
use ngfxe_hostlink::frontend::{self, guest_of};
use ngfxe_hostlink::poc::PocLink;

use super::Out;
use super::front::Front;
use super::out::{Printer, drain};
use crate::exit;

/// What a run without the built-in sounds says, where `--sounds` was left out and no folder was found.
pub(super) const NO_SOUNDS: &str = "no built-in sounds beside the program: a call's far end, the radio and the \
     microphone are silent, and the run is not the one another computer gives. Name their folder: --sounds DIR \
     (--sounds none for silence)";

/// The run's ports.
pub(super) struct Ports {
    /// The internet through this computer.
    internet: Option<Box<Internet>>,
    /// The relay.
    relay: Option<Box<Relay>>,
    /// The push-to-talk link's host half.
    pub(super) poc: Option<Box<PocLink>>,
    /// The built-in sounds.
    pub(super) sounds: BuiltinSounds,
}

/// The internet port's host side.
struct Internet {
    /// Where the gateway's requests go.
    port: ngfxe_host_fetch::Port,
    /// The port is a canned internet's (`--internet-from`): its answers, made at once, are given at the next stop.
    canned: bool,
    /// `--internet-late`: the steps an answer is held after its request's stop.
    late: u64,
    /// The answers held: (the step each is due at, the answer).
    held: Vec<(u64, NetAnswer)>,
}

/// The built-in sounds the machine asks for.
pub(super) struct BuiltinSounds {
    /// The folder (`--sounds`).
    pub(super) folder: Option<Sounds>,
    /// The machine's wants waiting for the next stop.
    wants: Vec<[u8; 32]>,
    /// The sounds already reported missing (each once).
    said: Vec<[u8; 32]>,
}

impl Ports {
    /// The ports before the session opens, from `ngfxe run`'s flags `front`: only the built-in sounds' folder.
    ///
    /// # Errors
    /// The folder `--sounds` names holds no sounds, in words.
    pub(super) fn new(front: &Front) -> Result<Ports, String> {
        Ok(Ports {
            internet: None,
            relay: None,
            poc: None,
            sounds: BuiltinSounds {
                folder: sounds_folder(front)?,
                wants: Vec::new(),
                said: Vec::new(),
            },
        })
    }

    /// Opens the ports the options name: the internet through this computer and the relay (none in a replay, whose
    /// log answers). `Err`: the exit of a refusal, already printed.
    pub(super) fn open(
        &mut self,
        con: &mut Console,
        o: &SessionOptions,
        front: &Front,
        replaying: bool,
    ) -> Result<(), u8> {
        self.internet = internet_port(con, o, front, replaying)?;
        // the relay: with the internet through this computer, not in a replay (its log answers)
        if o.net.cell.relay && o.net.cell.internet == ngfxe_emu_proto::options::Internet::Host && !replaying {
            self.relay = Some(Box::new(if front.internet_from.is_some() {
                Relay::echo()
            } else {
                Relay::network()
            }));
        }
        Ok(())
    }

    /// A request from the internet port: fetched, or answered from the canned internet, before the next slice.
    pub(super) fn internet_request(&mut self, con: &mut Console, print: &Printer, r: &NetRequest) {
        let Some(i) = self.internet.as_mut() else {
            return;
        };
        if !print.quiet {
            let what = match &r.ask {
                ngfxe_host_fetch::NetAsk::Fetch { method, url, .. } => format!("{} {url}", method.name()),
                ngfxe_host_fetch::NetAsk::Resolve { name } => format!("resolve {name}"),
                ngfxe_host_fetch::NetAsk::Lookup { name } => format!("the address of {name}"),
            };
            print.say(
                con,
                Stream::Stderr,
                &format!("ngfxe run: internet: request {}: {what}", r.id),
            );
        }
        i.port.ask(r.clone());
    }

    /// A relay ask, to this computer's sockets: answered before the next slice.
    pub(super) fn relay_ask(&mut self, con: &mut Console, print: &Printer, a: &RelayAsk) {
        let Some(r) = self.relay.as_mut() else {
            return;
        };
        if !print.quiet {
            print.say(con, Stream::Stderr, &format!("ngfxe run: relay: {a}"));
        }
        r.ask(a.clone());
    }

    /// A push-to-talk frame, to the link's far side; the link's lines printed.
    pub(super) fn poc_frame(&mut self, con: &mut Console, print: &Printer, f: &[u8]) {
        if let Some(p) = self.poc.as_mut() {
            let mut lines = Vec::new();
            p.send(f, &mut lines);
            if !print.quiet {
                for l in lines {
                    print.say(con, Stream::Stdout, &l);
                }
            }
        }
    }

    /// Whether the push-to-talk link's far side is joined (the run's slices are 1 ms then).
    pub(super) fn poc_joined(&self) -> bool {
        self.poc.as_ref().is_some_and(|p| p.connected())
    }
}

impl BuiltinSounds {
    /// A built-in sound the machine wants, to read and decode before the next slice (once, and only with a folder).
    pub(super) fn want(&mut self, sha256: &[u8; 32]) {
        if self.folder.is_some() && !self.wants.contains(sha256) {
            self.wants.push(*sha256);
        }
    }
}

/// The built-in sounds' folder: `--sounds DIR`, none with `--sounds none`, else the one beside the program or the
/// repository's (`ngfxe_host::sounds::Sounds::find`; `None` where neither holds one: `NO_SOUNDS` is said).
///
/// # Errors
/// The folder named holds no sounds: a run without them is another run (a call's far end is silent), so it is not
/// started in their place.
fn sounds_folder(front: &Front) -> Result<Option<Sounds>, String> {
    match front.sounds.as_deref() {
        Some("none") => Ok(None),
        Some(dir) => match Sounds::find(Some(std::path::Path::new(dir))) {
            Some(s) => Ok(Some(s)),
            None => Err(format!(
                "--sounds {dir}: no {MANIFEST} in that folder. Name the folder of the built-in sounds, or run without \
                 them: --sounds none"
            )),
        },
        None => Ok(Sounds::find(None)),
    }
}

/// The internet through this computer: with `--net internet=host` the network, or `--internet-from`'s canned internet;
/// none in a replay, whose log holds its answers. `Err`: the exit of a refusal.
#[inline(never)]
fn internet_port(
    con: &mut Console,
    o: &SessionOptions,
    front: &Front,
    replaying: bool,
) -> Result<Option<Box<Internet>>, u8> {
    if o.net.cell.internet != ngfxe_emu_proto::options::Internet::Host || replaying {
        if front.internet_from.is_some() && !replaying {
            con.line(To::Err, "ngfxe run: --internet-from needs --net internet=host");
            return Err(exit::USAGE);
        }
        return Ok(None);
    }
    let internet: std::sync::Arc<dyn ngfxe_host_fetch::Internet> = match &front.internet_from {
        Some(dir) => match ngfxe_host_fetch::Canned::from_dir(std::path::Path::new(dir)) {
            Ok(c) => std::sync::Arc::new(c),
            Err(e) => {
                con.line(To::Err, &format!("ngfxe run: --internet-from {dir}: {e}"));
                return Err(exit::REJECTED);
            }
        },
        None => std::sync::Arc::new(ngfxe_host_fetch::Fetcher::new(ngfxe_host_fetch::LIMITS)),
    };
    Ok(Some(Box::new(Internet {
        port: ngfxe_host_fetch::Port::new(internet, 4),
        canned: front.internet_from.is_some(),
        late: front.internet_late.unwrap_or(0),
        held: Vec::new(),
    })))
}

/// The internet port's answers after a slice: the network's that have come (the machine does not wait), or the canned
/// internet's, made at once and waited for (a test stays deterministic). Each is given to the session at this stop
/// (with `--internet-late`, at the first stop that many steps on) and its line printed.
pub(super) fn internet_after(con: &mut Console, s: &mut Session, out: &mut Out, buf: &mut Vec<Event>) {
    let Some(i) = out.ports.internet.as_mut() else { return };
    let now = s.steps();
    if i.port.outstanding() > 0 {
        let got = if i.canned {
            i.port
                .wait_all(ngfxe_host_fetch::LIMITS.time + std::time::Duration::from_secs(2))
        } else {
            i.port.take()
        };
        let late = i.late;
        i.held.extend(got.into_iter().map(|a| (now + late, a)));
    }
    let (due, held): (Vec<_>, Vec<_>) = core::mem::take(&mut i.held).into_iter().partition(|(at, _)| *at <= now);
    i.held = held;
    if due.is_empty() {
        return;
    }
    for (_, a) in due {
        if !out.print.quiet {
            out.print.say(
                con,
                Stream::Stderr,
                &format!(
                    "ngfxe run: internet: request {}: {}",
                    a.id,
                    ngfxe_host_fetch::describe(&a)
                ),
            );
        }
        s.command(Command::InternetAnswer(Box::new(a)));
    }
    drain(con, s, out, buf);
}

/// The built-in sounds the machine asked for during the slice, answered at this stop from the folder's files (at once,
/// so a run is the same each time); a missing one is reported once and stays silent.
pub(super) fn sounds_after(con: &mut Console, s: &mut Session, out: &mut Out, buf: &mut Vec<Event>) {
    let sounds = &mut out.ports.sounds;
    if sounds.wants.is_empty() {
        return;
    }
    let wants = core::mem::take(&mut sounds.wants);
    let Some(folder) = sounds.folder.as_mut() else { return };
    let mut answers = Vec::new();
    let mut said = Vec::new();
    for w in wants {
        match folder.answer(&w) {
            Ok(d) => answers.push(frontend::inputs::sound_answer(w, d)),
            Err(why) => said.push((w, why)),
        }
    }
    for (w, why) in said {
        if !sounds.said.contains(&w) {
            sounds.said.push(w);
            out.print.say(
                con,
                Stream::Stderr,
                &format!("ngfxe run: a built-in sound is silent: {why}"),
            );
        }
    }
    for a in answers {
        s.command(Command::SoundAnswer(Box::new(a)));
    }
    drain(con, s, out, buf);
}

/// The relay's answers after a slice: those that have come (the machine does not wait for this computer's sockets; the
/// canned relay answers at once), each given to the session at this stop and its line printed.
pub(super) fn relay_after(con: &mut Console, s: &mut Session, out: &mut Out, buf: &mut Vec<Event>) {
    let Some(r) = out.ports.relay.as_mut() else { return };
    let got = r.take();
    if got.is_empty() {
        return;
    }
    for a in got {
        if !out.print.quiet {
            out.print.say(con, Stream::Stderr, &format!("ngfxe run: relay: {a}"));
        }
        s.command(Command::RelayAnswer(Box::new(a)));
    }
    drain(con, s, out, buf);
}

/// Why `--poc-link` is refused, if it is: in a replay (it runs from the frames its log kept), or without the
/// push-to-talk service (`--net poc=on`, which needs the operator's internet).
pub(super) fn poc_link_refused(o: &SessionOptions, front: &Front, replaying: bool) -> Option<&'static str> {
    front.poc_link.as_ref()?;
    if replaying {
        return Some("--poc-link is not for a replay: it runs from the push-to-talk frames its log kept, with no link");
    }
    let c = &o.net.cell;
    if !c.poc || c.internet == ngfxe_emu_proto::options::Internet::Off {
        return Some("--poc-link needs the push-to-talk service: --net poc=on, with the operator's internet");
    }
    None
}

/// Opens `--poc-link`'s link, listening or ready to connect, and prints its line. `Err`: the exit of a refusal (the
/// address does not parse, or cannot be bound).
#[inline(never)]
pub(super) fn poc_open(con: &mut Console, out: &mut Out, front: &Front, s: &Session) -> Result<(), u8> {
    let Some(spec) = &front.poc_link else {
        return Ok(());
    };
    match PocLink::open(spec, s.machine_hz()) {
        Ok(l) => {
            if !out.print.quiet {
                out.print.say(con, Stream::Stdout, &l.opening_line());
            }
            out.ports.poc = Some(Box::new(l));
            Ok(())
        }
        Err(why) => {
            con.line(To::Err, &format!("ngfxe run: --poc-link {spec}: {why}"));
            Err(exit::REJECTED)
        }
    }
}

/// The push-to-talk link after a slice: its lines, the far side's frames to the session (taken at this stop, logged
/// there), this side's guest time told (the lockstep), the pacing while the two are joined.
pub(super) fn poc_after(con: &mut Console, s: &mut Session, out: &mut Out, clock: &NativeTime) {
    let Some(p) = out.ports.poc.as_mut() else { return };
    let tick = s.tick();
    let (mut frames, mut lines) = (Vec::new(), Vec::new());
    p.poll(tick, clock.wall_us(), &mut frames, &mut lines);
    p.tell_time(guest_us(s), &mut lines);
    let pause = p.pace(tick, clock.wall_us());
    for f in frames {
        s.command(Command::PocFrame(f));
    }
    if !out.print.quiet {
        out.print.say_lines(con, lines);
    }
    if let Some(d) = pause {
        ngfxe_host::clock::Sleep::sleep_us(clock, d);
    }
}

/// The session's guest time in microseconds, as the push-to-talk link's lockstep tells it.
fn guest_us(s: &Session) -> u64 {
    u64::try_from(guest_of(s).as_micros()).unwrap_or(u64::MAX)
}

/// The push-to-talk link's lockstep before a slice (`ngfxe_hostlink::poc`): while this side is a window ahead of the far
/// side's guest time it waits, polling and taking the far side's frames, until the far side catches up or goes.
pub(super) fn poc_gate(con: &mut Console, s: &mut Session, out: &mut Out, clock: &NativeTime) {
    loop {
        let now = guest_us(s);
        let Some(p) = out.ports.poc.as_mut() else { return };
        if p.may_run(now) {
            return;
        }
        ngfxe_host::clock::Sleep::sleep_us(clock, 1_000);
        let (mut frames, mut lines) = (Vec::new(), Vec::new());
        p.poll(s.tick(), clock.wall_us(), &mut frames, &mut lines);
        for f in frames {
            s.command(Command::PocFrame(f));
        }
        if !out.print.quiet {
            out.print.say_lines(con, lines);
        }
    }
}
