// SPDX-License-Identifier: MPL-2.0

//! A session's host links (`--fbus-tcp`, `--ir-tcp`) as a frontend drives them. `ngfxe run`'s loop and the apps'
//! driver (natively, and in the web worker over its own [`Endpoint`]) take the same steps:
//!
//! 1. Before the session opens, `Links::listen` (natively) listens where the options say. The addresses, or why they
//!    could not be bound, are session inputs (`SessionInputs::listening`), so the session prints its `listening`
//!    lines, or refuses, as it opens. Once it has opened, [`Links::with`] makes the links at its machine's rate.
//! 2. After each slice of guest time: [`Links::before_events`], then [`Links::event`] for each of the session's link
//!    events in order, then [`Links::after_events`] and [`Links::pace`]. The pump polls before it writes, so a client
//!    that has gone is reported before the traffic after it, and the phone's bytes after the close are dropped.
//! 3. How long a slice is, and whether one runs at all, is decided here for every frontend: [`Links::plan`] before a
//!    slice, and [`Links::hold`], which waits for a tool's late acknowledgement ([`crate::hold`]). While a tool is
//!    connected the slices are 1 ms of guest time and paced to the wall, at full speed too.
//! 4. At the end (`HostPoint::LinksEnd`), [`Links::end`] gives the report lines ([`Links::reports`]) and closes the
//!    endpoints.
//!
//! The methods that take `out` push the run's lines onto it; the caller prints and flushes each one.

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::LinkId;
#[cfg(not(target_arch = "wasm32"))]
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::{GuestDuration, Session};
use ngfxe_host::pace::LINK_BUDGET_US;

use crate::endpoint::Endpoint;
use crate::link::HostLink;
use crate::log::LogKind;
#[cfg(not(target_arch = "wasm32"))]
use crate::tcp::TcpEndpoint;

/// The two links, FBUS then IrDA.
#[derive(Debug)]
pub struct Links<E: Endpoint> {
    links: [Option<HostLink<E>>; 2],
    /// `--link-log`, `--quiet` and the machine's rate: what a link opened later is made with.
    log: bool,
    quiet: bool,
    hz: u64,
}

impl<E: Endpoint> Default for Links<E> {
    fn default() -> Self {
        Links {
            links: [None, None],
            log: false,
            quiet: true,
            hz: 1,
        }
    }
}

/// What a listen gives the session (`SessionInputs::listening`), FBUS then IrDA: each address bound, or the reason it
/// could not be; `None` for a link the options do not name.
pub type Listening = [Option<Result<String, String>>; 2];

/// A link pump's slice of guest time: the slice a frontend runs while a link is open, or while the PC's side has work
/// or a cable.
pub const PUMP: GuestDuration = GuestDuration::Micros(LINK_BUDGET_US);

/// [`PUMP`] in steps of a machine running `hz` steps a second, as the session converts a budget in microseconds; at
/// least one step.
#[must_use]
pub const fn pump_steps(hz: u64) -> u64 {
    let n = hz / (1_000_000 / LINK_BUDGET_US);
    if n == 0 { 1 } else { n }
}

/// What a frontend asks [`Links::plan`] about.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SliceAsk {
    /// ngfxe's own PC has work the links do not know of yet (an install about to queue its jobs).
    pub pc_work: bool,
    /// The frontend paces nothing by itself (`ngfxe run`): guest time may run far ahead of the wall between two polls, so
    /// an open port is looked at every millisecond of it.
    pub unpaced: bool,
}

/// How a frontend runs its next slice.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SlicePlan {
    /// A link pump's slice ([`PUMP`]); else the frontend's own.
    pub pump: bool,
    /// The slice after it may follow at once, without a turn of the frontend's event loop: nothing a link needs comes
    /// through it. ngfxe's own PC is called between slices; a tool's bytes come through the loop in a browser.
    pub run_on: bool,
}

/// The lines' labels and the log kinds, FBUS then IrDA.
pub(crate) const KINDS: [(&str, LogKind); 2] = [("FBUS", LogKind::Fbus), ("IR", LogKind::Sir)];

/// The native links: TCP ports. The web opens its own endpoints and uses [`Links::with`].
#[cfg(not(target_arch = "wasm32"))]
impl Links<TcpEndpoint> {
    /// Listens where `o` says, FBUS then IrDA. Returns the endpoints and what to give the session as
    /// `SessionInputs::listening`. The links are made from the endpoints once the session knows its machine's rate
    /// ([`Links::with`]).
    #[must_use]
    pub fn listen(o: &SessionOptions) -> ([Option<TcpEndpoint>; 2], Listening) {
        let mut eps = [None, None];
        let mut listening = [None, None];
        for (i, spec) in [&o.links.fbus_tcp, &o.links.ir_tcp].into_iter().enumerate() {
            let Some(spec) = spec else { continue };
            listening[i] = Some(match TcpEndpoint::open(spec) {
                Ok(ep) => {
                    let addr = String::from(ep.addr());
                    eps[i] = Some(ep);
                    Ok(addr)
                }
                Err(no) => Err(no.words),
            });
        }
        (eps, listening)
    }
}

impl<E: Endpoint> Links<E> {
    /// Links over endpoints the caller opened (`[FBUS, IrDA]`), logging their frames when `log` (`--link-log`), their
    /// lines silenced by `quiet`, paced for `hz` guest ticks a second.
    #[must_use]
    pub fn with(endpoints: [Option<E>; 2], log: bool, quiet: bool, hz: u64) -> Links<E> {
        let [f, i] = endpoints;
        let mk = |ep: Option<E>, k: usize| {
            ep.map(|ep| {
                let (name, kind) = KINDS[k];
                HostLink::new(name, ep, log.then_some(kind), quiet, hz)
            })
        };
        Links {
            links: [mk(f, 0), mk(i, 1)],
            log,
            quiet,
            hz,
        }
    }

    /// Logs the links' frames from now on, those of a link opened later too, or no more.
    pub fn set_log(&mut self, on: bool) {
        self.log = on;
        let hz = self.hz;
        for (l, (_, kind)) in self.links.iter_mut().zip(KINDS) {
            if let Some(l) = l {
                l.set_log(on.then_some(kind), hz);
            }
        }
    }

    /// Whether any link is open.
    #[must_use]
    pub fn any(&self) -> bool {
        self.links.iter().any(Option::is_some)
    }

    /// Whether guest time follows the wall: a client is connected to a link.
    #[must_use]
    pub fn pacing(&self) -> bool {
        self.links.iter().flatten().any(HostLink::pacing)
    }

    /// Whether a client (a tool or the virtual PC) is connected to a link; the slices are then a link pump's.
    #[must_use]
    pub fn active(&self) -> bool {
        self.links.iter().flatten().any(HostLink::connected)
    }

    /// The link `LinkId` names.
    pub fn link(&mut self, id: LinkId) -> Option<&mut HostLink<E>> {
        let i = usize::from(id != LinkId::FBUS);
        if id.0 > 1 {
            return None;
        }
        self.links[i].as_mut()
    }

    /// The link `LinkId` names, to look at.
    #[must_use]
    pub fn link_ref(&self, id: LinkId) -> Option<&HostLink<E>> {
        let i = usize::from(id != LinkId::FBUS);
        if id.0 > 1 {
            return None;
        }
        self.links[i].as_ref()
    }

    /// Puts `l` on the link `id` names, which had none (a link opened while the session runs); false, and nothing
    /// changed, when it has one.
    pub fn install(&mut self, id: LinkId, l: HostLink<E>) -> bool {
        let i = usize::from(id != LinkId::FBUS);
        if id.0 > 1 || self.links[i].is_some() {
            return false;
        }
        self.links[i] = Some(l);
        true
    }

    /// What the links were made with: `--link-log`, `--quiet`, the machine's rate.
    #[must_use]
    pub const fn settings(&self) -> (bool, bool, u64) {
        (self.log, self.quiet, self.hz)
    }

    /// Gives the session's guest time to a far end in process (the virtual PC), before a slice's events and its poll.
    pub fn tick(&mut self, guest: core::time::Duration) {
        for l in self.links.iter_mut().flatten() {
            l.tick(guest);
        }
    }

    /// Takes a link event: bytes (the phone's go to the client; both ways are logged) or a restore (the cables
    /// re-plugged, the logs started over). Returns true for link bytes only.
    pub fn event(&mut self, e: &Event, out: &mut Vec<String>) -> bool {
        match e {
            Event::LinkBytes {
                link,
                to_phone,
                step,
                tick,
                bytes,
            } => {
                if let Some(l) = self.link(*link) {
                    if *to_phone {
                        l.to_phone(bytes, *step, *tick, out);
                    } else {
                        l.from_phone(bytes, *step, *tick, out);
                    }
                }
                true
            }
            Event::Restored { .. } => {
                for l in self.links.iter_mut().flatten() {
                    l.replug();
                }
                false
            }
            _ => false,
        }
    }

    /// After a slice that left the machine at `steps`, before its events: checks each connected client
    /// ([`HostLink::check`]).
    pub fn check(&mut self, steps: u64, out: &mut Vec<String>) {
        for l in self.links.iter_mut().flatten() {
            l.check(steps, out);
        }
    }

    /// After a slice of `s`, before its events: moves a far end in process to the session's guest time
    /// ([`Links::tick`]), then checks each client ([`Links::check`]). Does nothing without a link.
    pub fn before_events(&mut self, s: &Session, out: &mut Vec<String>) {
        if !self.any() {
            return;
        }
        self.tick(crate::frontend::guest_of(s));
        self.check(s.steps(), out);
    }

    /// After a slice's events, at wall `wall_us`: polls each endpoint ([`Links::after_slice`]) and gives the clients'
    /// bytes to `s` for its next pump. Does nothing without a link.
    pub fn after_events(&mut self, s: &mut Session, wall_us: u64, out: &mut Vec<String>) {
        if !self.any() {
            return;
        }
        let (steps, tick) = (s.steps(), s.tick());
        for c in self.after_slice(steps, tick, wall_us, out) {
            s.command(c);
        }
    }

    /// The end of the run (`HostPoint::LinksEnd`): returns the report lines (none when `quiet`) and closes the
    /// endpoints.
    pub fn end(&mut self, quiet: bool) -> Vec<String> {
        let lines = if quiet { Vec::new() } else { self.reports() };
        self.close();
        lines
    }

    /// After a slice that left the machine at `steps`, guest tick `tick`, wall `wall_us`: polls each endpoint and
    /// returns the clients' bytes as commands for the session's next pump.
    pub fn after_slice(&mut self, steps: u64, tick: u64, wall_us: u64, out: &mut Vec<String>) -> Vec<Command> {
        let mut cmds = Vec::new();
        for (i, l) in self.links.iter_mut().enumerate() {
            let Some(l) = l else { continue };
            l.poll(steps, tick, wall_us, out);
            let bytes = l.client_bytes();
            if !bytes.is_empty() {
                cmds.push(Command::LinkBytes {
                    link: if i == 0 { LinkId::FBUS } else { LinkId::IR },
                    bytes,
                });
            }
        }
        cmds
    }

    /// Whether the next slice waits for a tool's late acknowledgement ([`HostLink::hold`]): how long until the frontend
    /// looks again, polling the links meanwhile and running no slice.
    pub fn hold(&mut self, steps: u64, tick: u64, wall_us: u64, allowed: bool, out: &mut Vec<String>) -> Option<u64> {
        self.links
            .iter_mut()
            .flatten()
            .filter_map(|l| l.hold(steps, tick, wall_us, allowed, out))
            .max()
    }

    /// The sleep the first link that asks for one needs at guest tick `tick`, wall `wall_us` (FBUS first), or `None`.
    pub fn pace(&mut self, tick: u64, wall_us: u64) -> Option<u64> {
        for l in self.links.iter_mut().flatten() {
            if let Some(d) = l.pace(tick, wall_us) {
                return Some(d);
            }
        }
        None
    }

    /// Paces each link in turn with a native clock, after each pump: sleeps as each asks.
    pub fn pace_with<C: ngfxe_host::clock::HostTime + ngfxe_host::clock::Sleep>(&mut self, tick: u64, clock: &C) {
        for l in self.links.iter_mut().flatten() {
            if let Some(d) = l.pace(tick, clock.wall_us()) {
                clock.sleep_us(d);
            }
        }
    }

    /// The end-of-run lines, FBUS then IrDA.
    #[must_use]
    pub fn reports(&self) -> Vec<String> {
        self.links.iter().flatten().map(HostLink::report).collect()
    }

    /// Closes the endpoints.
    pub fn close(&mut self) {
        self.links = [None, None];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pump's slice in steps equals the session's conversion of its microseconds (`us × hz / 1 000 000`), at every
    /// machine rate and at one slower than the pump.
    #[test]
    fn a_pumps_slice_in_steps_is_what_the_session_makes_of_its_microseconds() {
        let GuestDuration::Micros(us) = PUMP else {
            panic!("the pump's slice is guest time");
        };
        for hz in [1_000, 13_000_000, 26_000_000, 39_000_000, 52_000_000, 104_000_000] {
            let session = u64::try_from(u128::from(us) * u128::from(hz) / 1_000_000).unwrap_or(u64::MAX);
            assert_eq!(pump_steps(hz), session, "{hz} Hz");
        }
        assert_eq!(pump_steps(26_000_000), 26_000);
        assert_eq!(pump_steps(1), 1, "never none");
    }

    #[test]
    fn the_end_reports_unless_quiet_and_closes() {
        let mut none: Links<TcpEndpoint> = Links::default();
        assert!(none.end(false).is_empty() && !none.any());
        let ep = TcpEndpoint::open("127.0.0.1:0").expect("a loopback port");
        let mut one = Links::with([Some(ep), None], false, false, 26_000_000);
        let lines = one.end(false);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(!one.any(), "closed");
        let ep = TcpEndpoint::open("127.0.0.1:0").expect("a loopback port");
        let mut quiet = Links::with([Some(ep), None], false, true, 26_000_000);
        assert!(quiet.end(true).is_empty() && !quiet.any());
    }
}
