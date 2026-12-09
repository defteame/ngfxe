// SPDX-License-Identifier: MPL-2.0

//! A host link's frontend half: the far end's poll and the run's lines about it, the link log, the pacing and the
//! end-of-run report.
//!
//! The machine's half is the session's (`ngfxe-emu-session`): at every 1 ms pump it drains the phone's UART into
//! `Event::LinkBytes`, feeds the UART the client's bytes (`Command::LinkBytes`) and reports each batch it takes, which
//! is logged `>>`. The frontend's steps around a slice are listed in [`crate::links`]. The link is transparent:
//! nothing here reads, answers, filters or reorders a byte.

use ngfxe_host::pace::{PaceRule, Pacer};

use crate::endpoint::{Counts, Endpoint, IN_CAP};
use crate::hold::{Held, Hold};
use crate::log::{LinkLog, LogKind, Show};
use crate::state::LinkState;

/// A host link's frontend half.
#[derive(Debug)]
pub struct HostLink<E: Endpoint> {
    name: &'static str,
    ep: E,
    log: Option<LinkLog>,
    quiet: bool,
    pacer: Pacer,
    /// Bytes given to the session and not yet taken into the phone's hold.
    queued: usize,
    /// The browser's connections closed so far that have their line.
    not_tools: u64,
    /// The tools let go so far because they stopped reading.
    stalled: u64,
    /// The last one left so, and none has come since.
    stopped: bool,
    /// The cable watched for a tool's late ACKs (FBUS alone).
    hold: Option<Hold>,
    /// The counts when the client connected.
    since: Counts,
    /// The last client was ngfxe's own PC: its frames are logged without their payload.
    own: bool,
    /// Of [`HostLink::queued`], the bytes ngfxe's own PC wrote before a tool took the cable.
    own_queued: usize,
}

impl<E: Endpoint> HostLink<E> {
    /// A link named `name` (`FBUS`, `IR`: the label of its lines) over the open endpoint `ep`, logging frames of kind
    /// `log` (`--link-log`), its lines silenced by `quiet` (`--quiet`), paced for `hz` guest ticks a second.
    #[must_use]
    pub fn new(name: &'static str, ep: E, log: Option<LogKind>, quiet: bool, hz: u64) -> HostLink<E> {
        HostLink {
            name,
            ep,
            log: log.map(|k| LinkLog::new(name, k, hz)),
            quiet,
            pacer: Pacer::new(PaceRule::LINK, hz),
            queued: 0,
            not_tools: 0,
            stalled: 0,
            stopped: false,
            hold: (name == crate::links::KINDS[0].0).then(|| Hold::new(hz)),
            since: Counts::default(),
            own: false,
            own_queued: 0,
        }
    }

    /// The link's label.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The endpoint.
    #[must_use]
    pub const fn endpoint(&self) -> &E {
        &self.ep
    }

    /// The endpoint, to change (the virtual PC's queue).
    pub const fn endpoint_mut(&mut self) -> &mut E {
        &mut self.ep
    }

    /// The session's guest time, for a far end that runs on it ([`Endpoint::tick`]), before the slice's events.
    pub fn tick(&mut self, guest: core::time::Duration) {
        self.ep.tick(guest);
    }

    /// Polls the far end at a slice's end (step `steps`, guest tick `tick`, wall `wall_us`). A client gone stops the
    /// pacing; a new one resets the log and, if paced ([`Endpoint::paced`]), anchors the pacing here. The lines go
    /// onto `out`, and the caller flushes each one.
    pub fn poll(&mut self, steps: u64, tick: u64, wall_us: u64, out: &mut Vec<String>) {
        let before = self.ep.counts();
        let ev = self.ep.poll();
        if ev.gone {
            self.gone(steps, out);
        }
        self.refused(steps, out);
        if ev.new {
            if let Some(h) = self.hold.as_mut() {
                h.reset();
            }
            self.since = before; // what the poll read of it already is its own
            self.stopped = false;
            let tool = self.ep.paced();
            if tool {
                self.pacer.anchor(tick, wall_us); // guest time follows the wall from here
            }
            if self.own {
                self.own_queued = self.queued;
            }
            self.own = !tool;
            if let Some(l) = self.log.as_mut() {
                l.reset();
            }
            if !self.quiet {
                out.push(format!(
                    "{:<4} client {} connected at step {steps}",
                    self.name,
                    self.ep.peer()
                ));
            }
        }
    }

    /// Before a slice's events, at step `steps`: reports a client that has gone ([`Endpoint::check`]), so its line
    /// comes before the slice's traffic.
    pub fn check(&mut self, steps: u64, out: &mut Vec<String>) {
        if self.ep.check() {
            self.gone(steps, out);
        }
        self.refused(steps, out);
    }

    /// Adds a line for each connection closed as a browser's since the last call.
    fn refused(&mut self, steps: u64, out: &mut Vec<String>) {
        let n = self.ep.counts().not_tools;
        for _ in self.not_tools..n {
            if !self.quiet {
                out.push(format!(
                    "{:<4} client refused at step {steps}: not a PC tool (a browser's connection)",
                    self.name
                ));
            }
        }
        self.not_tools = n;
    }

    /// The client left at step `steps`: stops the pacing and adds the line.
    fn gone(&mut self, steps: u64, out: &mut Vec<String>) {
        self.pacer.stop(); // what it sent before it closed still goes in
        if let Some(h) = self.hold.as_mut() {
            h.reset();
        }
        let n = self.ep.counts().stalled;
        self.stopped = n > self.stalled;
        self.stalled = n;
        if !self.quiet {
            out.push(if self.stopped {
                format!("{:<4} client let go at step {steps}: it stopped answering", self.name)
            } else {
                format!("{:<4} client gone at step {steps}", self.name)
            });
        }
    }

    /// What the client sent that the session may take now (a `Command::LinkBytes`): at most [`IN_CAP`] bytes wait
    /// between here and the phone.
    pub fn client_bytes(&mut self) -> Vec<u8> {
        let room = IN_CAP.saturating_sub(self.queued);
        let mut buf = vec![0u8; room];
        let n = self.ep.read(&mut buf);
        buf.truncate(n);
        self.queued += n;
        if self.pacer.pacing()
            && let Some(h) = self.hold.as_mut()
        {
            h.from_tool(&buf);
        }
        buf
    }

    /// Bytes the phone sent at step `steps`, tick `tick` (`Event::LinkBytes` from the phone): logged `<<`, then to
    /// the client (dropped and counted without one).
    pub fn from_phone(&mut self, bytes: &[u8], steps: u64, tick: u64, out: &mut Vec<String>) {
        if let Some(l) = self.log.as_mut() {
            l.feed(bytes, false, show(self.own), steps, tick, out);
        }
        if self.pacer.pacing()
            && let Some(h) = self.hold.as_mut()
        {
            h.from_phone(bytes, tick);
        }
        let _ = self.ep.write(bytes);
    }

    /// Whether the next slice waits for a tool's late ACK ([`crate::hold`]), the machine at step `steps`, tick `tick`:
    /// look again after this many wall microseconds. `allowed`: the phone may stop for it. A hold that ends starts the
    /// pacing over, so no race follows it, and adds its line.
    pub fn hold(&mut self, steps: u64, tick: u64, wall_us: u64, allowed: bool, out: &mut Vec<String>) -> Option<u64> {
        if !self.pacer.pacing() {
            return None;
        }
        match self.hold.as_mut()?.look(tick, wall_us, allowed) {
            Held::No => None,
            Held::Wait(us) => Some(us),
            Held::Over(us) => {
                self.pacer.anchor(tick, wall_us);
                if !self.quiet {
                    out.push(format!(
                        "{:<4} waited {:.3} s at step {steps} for the client's acknowledgement",
                        self.name,
                        us as f64 / 1e6
                    ));
                }
                None
            }
        }
    }

    /// Bytes the session took into the phone's hold at step `steps`, tick `tick`: logged `>>`.
    pub fn to_phone(&mut self, bytes: &[u8], steps: u64, tick: u64, out: &mut Vec<String>) {
        self.queued = self.queued.saturating_sub(bytes.len());
        // what the PC wrote before a tool came is the PC's still
        let (mine, rest) = bytes.split_at(self.own_queued.min(bytes.len()));
        self.own_queued -= mine.len();
        if let Some(l) = self.log.as_mut() {
            l.feed(mine, true, Show::Outline, steps, tick, out);
            l.feed(rest, true, show(self.own), steps, tick, out);
        }
    }

    /// The cable plugged back in after a restore: the log starts over, and a far end in process is told
    /// ([`Endpoint::replug`]).
    pub fn replug(&mut self) {
        if let Some(l) = self.log.as_mut() {
            l.reset();
        }
        self.ep.replug();
    }

    /// The link's frames logged from now on, or not.
    pub fn set_log(&mut self, log: Option<LogKind>, hz: u64) {
        if log.is_none() || self.log.is_none() {
            self.log = log.map(|k| LinkLog::new(self.name, k, hz));
        }
    }

    /// What the link is doing, for the person.
    #[must_use]
    pub fn state(&self) -> LinkState {
        self.ep.state(self.since)
    }

    /// Whether the last tool was let go because it stopped answering, and none has come since.
    #[must_use]
    pub const fn tool_stopped(&self) -> bool {
        self.stopped
    }

    /// Whether a client is connected (a tool, or the virtual PC).
    #[must_use]
    pub fn connected(&self) -> bool {
        self.ep.connected()
    }

    /// Guest tick `tick` against wall `wall_us` while a client is connected: the sleep that keeps guest time from
    /// running ahead ([`PaceRule::LINK`]), or `None`.
    pub fn pace(&mut self, tick: u64, wall_us: u64) -> Option<u64> {
        self.pacer.pace(tick, wall_us)
    }

    /// Whether guest time follows the wall (a client is connected).
    #[must_use]
    pub const fn pacing(&self) -> bool {
        self.pacer.pacing()
    }

    /// The end-of-run line.
    #[must_use]
    pub fn report(&self) -> String {
        let c = self.ep.counts();
        let (n, us) = self.pacer.sleeps();
        let web = match c.not_tools {
            0 => String::new(),
            w => format!(", {w} closed as a browser's"),
        };
        format!(
            "{:<4} {}: {} client(s), {} refused{web}; {} byte(s) in, {} out, {} dropped; paced {n} time(s), {:.2} s \
             asleep",
            self.name,
            self.ep.describe(),
            c.clients,
            c.refused,
            c.bytes_in,
            c.bytes_out,
            c.dropped,
            us as f64 / 1e6
        )
    }
}

/// How much of a frame the log shows, the client being ngfxe's own PC (`own`) or a tool.
const fn show(own: bool) -> Show {
    if own { Show::Outline } else { Show::Whole }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::endpoint::Polled;

    /// An endpoint scripted by the test.
    #[derive(Default)]
    struct Fake {
        polls: Vec<Polled>,
        inbox: Vec<u8>,
        sent: Vec<u8>,
        connected: bool,
        /// The client has closed: the next check sees it.
        closed: bool,
        /// The client is ngfxe's own PC, which is never paced.
        own: bool,
        n: Counts,
    }

    impl Endpoint for Fake {
        fn check(&mut self) -> bool {
            let gone = self.connected && self.closed;
            if gone {
                self.connected = false;
            }
            gone
        }
        fn poll(&mut self) -> Polled {
            let p = if self.polls.is_empty() {
                Polled::default()
            } else {
                self.polls.remove(0)
            };
            if p.gone {
                self.connected = false;
            }
            if p.new {
                self.connected = true;
                self.n.clients += 1;
            }
            p
        }
        fn connected(&self) -> bool {
            self.connected
        }
        fn read(&mut self, buf: &mut [u8]) -> usize {
            let k = self.inbox.len().min(buf.len());
            buf[..k].copy_from_slice(&self.inbox[..k]);
            self.inbox.drain(..k);
            k
        }
        fn write(&mut self, b: &[u8]) -> usize {
            if !self.connected {
                self.n.dropped += b.len() as u64;
                return 0;
            }
            self.sent.extend_from_slice(b);
            self.n.bytes_out += b.len() as u64;
            b.len()
        }
        fn addr(&self) -> &str {
            "127.0.0.1:5555"
        }
        fn peer(&self) -> &str {
            "127.0.0.1:61234"
        }
        fn counts(&self) -> Counts {
            self.n
        }
        fn paced(&self) -> bool {
            !self.own
        }
    }

    #[test]
    fn a_client_comes_and_goes_with_its_lines_and_pacing() {
        let ep = Fake {
            polls: vec![
                Polled { gone: false, new: true },
                Polled::default(),
                Polled { gone: true, new: false },
            ],
            ..Fake::default()
        };
        let mut l = HostLink::new("IR", ep, Some(LogKind::Sir), false, 1_000_000);
        let mut out = Vec::new();
        assert_eq!(l.pace(50_000, 0), None, "no client: free running");
        l.poll(100, 99, 10_000, &mut out);
        assert_eq!(out, ["IR   client 127.0.0.1:61234 connected at step 100"]);
        assert!(l.pacing());
        assert_eq!(
            l.pace(99 + 20_000, 10_000),
            Some(20_000),
            "20 ms ahead of the wall: slept off"
        );
        out.clear();
        l.poll(200, 199, 30_000, &mut out);
        assert!(out.is_empty());
        l.poll(300, 299, 40_000, &mut out);
        assert_eq!(out, ["IR   client gone at step 300"]);
        assert!(!l.pacing());
        assert_eq!(
            l.report(),
            "IR   tcp 127.0.0.1:5555: 1 client(s), 0 refused; 0 byte(s) in, 0 out, 0 dropped; paced 1 time(s), 0.02 s \
             asleep"
        );
    }

    /// The pump polls before it writes: a client that closed during a slice is reported before the slice's traffic,
    /// and the phone's bytes after the close are dropped (counted).
    #[test]
    fn a_close_is_reported_before_the_traffic_after_it() {
        let ep = Fake {
            polls: vec![Polled { gone: false, new: true }],
            ..Fake::default()
        };
        let mut l = HostLink::new("FBUS", ep, Some(LogKind::Fbus), false, 26_000_000);
        let mut out = Vec::new();
        l.check(10, &mut out);
        assert!(out.is_empty(), "no client yet: nothing to check");
        l.poll(10, 9, 0, &mut out);
        assert!(l.pacing());
        out.clear();
        l.check(20, &mut out);
        assert!(out.is_empty(), "still there");
        l.ep.closed = true;
        l.check(30, &mut out);
        assert_eq!(out, ["FBUS client gone at step 30"]);
        assert!(!l.pacing());
        let ack = [0x1E, 0x0C, 0x00, 0x7F, 0x00, 0x02, 0x1B, 0x00, 0x05, 0x71];
        l.from_phone(&ack, 26_000, 25_999, &mut out);
        assert_eq!(out.len(), 2, "the traffic is still logged: {out:?}");
        assert!(l.endpoint().sent.is_empty());
        assert_eq!(l.endpoint().counts().dropped, 10);
        out.clear();
        l.poll(40, 39, 0, &mut out);
        assert!(out.is_empty(), "reported once: {out:?}");
    }

    /// The PC's frames are logged without their payload, those still on their way when a tool takes the cable among
    /// them; the tool's are whole.
    #[test]
    fn the_pc_s_bytes_stay_private_when_a_tool_takes_the_cable() {
        let came = Polled { gone: false, new: true };
        let ep = Fake {
            polls: vec![came, Polled { gone: true, new: true }],
            own: true,
            ..Fake::default()
        };
        let mut l = HostLink::new("FBUS", ep, Some(LogKind::Fbus), true, 1);
        let mut out = Vec::new();
        l.poll(1, 1, 0, &mut out);
        let frame = pc_frame(&[0x41, 0x42, 0x43]);
        l.ep.inbox = frame.clone();
        assert_eq!(l.client_bytes(), frame);
        // the tool comes before the phone has taken the PC's last frame, and sends the same
        l.ep.own = false;
        l.poll(2, 2, 0, &mut out);
        l.ep.inbox = frame.clone();
        assert_eq!(l.client_bytes(), frame);
        l.to_phone(&[frame.clone(), frame].concat(), 3, 3, &mut out);
        assert_eq!(
            out,
            [
                "FBUS >> @3 3.000000s 03 from 0C ftg 01 seq 40 (3 bytes)",
                "FBUS >> @3 3.000000s 03 from 0C ftg 01 seq 40: 41 42 43"
            ]
        );
    }

    /// A frame of type 3 from the PC with `payload`.
    fn pc_frame(payload: &[u8]) -> Vec<u8> {
        let block = [payload, &[0x01, 0x40]].concat();
        let mut f = vec![0u8; 64];
        let n = ngfxe_phonet::fbus::encode_frame(&mut f, ngfxe_phonet::fbus::FRAME_ID, 0x00, 0x0C, 0x03, &block);
        f.truncate(n as usize);
        f
    }

    #[test]
    fn at_most_in_cap_waits_between_the_client_and_the_phone() {
        let ep = Fake {
            inbox: vec![7u8; IN_CAP + 100],
            ..Fake::default()
        };
        let mut l = HostLink::new("FBUS", ep, None, true, 26_000_000);
        assert_eq!(l.client_bytes().len(), IN_CAP);
        assert!(l.client_bytes().is_empty(), "full until the phone takes some");
        let mut out = Vec::new();
        l.to_phone(&[7; 64], 1, 0, &mut out);
        assert_eq!(l.client_bytes().len(), 64);
        assert_eq!(l.client_bytes().len(), 0);
    }

    #[test]
    fn the_phones_bytes_go_to_the_client_and_both_ways_are_logged() {
        let ep = Fake {
            polls: vec![Polled { gone: false, new: true }],
            ..Fake::default()
        };
        let mut l = HostLink::new("FBUS", ep, Some(LogKind::Fbus), true, 26_000_000);
        let mut out = Vec::new();
        l.from_phone(&[0x55, 0x1E], 10, 9, &mut out);
        assert_eq!(l.endpoint().counts().dropped, 2, "no client: an open cable");
        l.poll(20, 19, 0, &mut out);
        assert!(out.is_empty(), "quiet: no connected line");
        let ack = [0x1E, 0x0C, 0x00, 0x7F, 0x00, 0x02, 0x1B, 0x00, 0x05, 0x71];
        l.from_phone(&ack, 26_000, 25_999, &mut out);
        assert_eq!(l.endpoint().sent, ack);
        assert_eq!(out.len(), 1);
        assert!(
            out[0].starts_with("FBUS << @26000 0.001000s ack 1B seq 00"),
            "{}",
            out[0]
        );
    }
}
