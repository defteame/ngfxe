// SPDX-License-Identifier: MPL-2.0

//! The push-to-talk link (`ngfxe run --poc-link`): two sessions' push-to-talk services joined over TCP, so two phones,
//! each in its own process, talk in one group. The machine's half is the network's service (`ngfxe-ipnet`'s `poc`),
//! which makes and takes the link's frames (`Event::PocFrame`, `Command::PocFrame`). This is the host's half.
//!
//! - Which end: `PORT` listens on 127.0.0.1, one far side at a time (port 0 takes a free one, which the opening line
//!   gives). `HOST:PORT` (HOST an IPv4 address or `localhost`) connects there, retrying every [`RETRY_US`] of wall time
//!   until the far side listens, and again after it has gone.
//! - The wire: each frame after its length, two octets big-endian (1 to [`FRAME_MAX`]). A length outside that, or a
//!   hello of another version, closes the link with a line.
//! - The hello: on a connection each side sends its own (`H`, version [`VERSION`], no user: the users come with their
//!   groups) and passes the far side's into its machine, where the service sends its groups again. So after a link is
//!   lost and made again, both services know the other's groups.
//! - Time: while connected, guest time follows the wall ([`PaceRule::PEER`]) in the pump's 1 ms slices, so a burst
//!   crosses at the pace it was spoken.
//! - Lockstep: while connected, each side also sends its guest time every [`TIME_STEP_US`] of it (`T`, a host-only
//!   message: eight octets big-endian, microseconds, never passed to the machine), and runs no more than
//!   [`LOCKSTEP_US`] ahead of the far side's last ([`PocLink::may_run`]). So the two machines keep step whatever the
//!   host's load, and a script on each side meets the other's at the guest times it would on an idle host. The side
//!   behind may always run, so neither waits for ever.
//!
//! Nothing here is the machine's: a session replays from the frames its log kept, with no link.

use std::io::{ErrorKind, Read};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::time::Duration;

// the link's wire facts are `ngfxe-net-vocab`'s: the version, the longest frame, the hello, and the type of the
// host-only time message (`TIME`), chosen among the machine's frame types
use ngfxe_emu_proto::poc::{FRAME_MAX, HELLO, HOST_HELLO, TIME, VERSION};
use ngfxe_host::pace::{PaceRule, Pacer};

/// The octets held for a slow far side before frames are dropped.
pub const OUT_CAP: usize = 64 * 1024;
/// How often a connecting end tries again, wall microseconds.
pub const RETRY_US: u64 = 500_000;
/// The refusal for a spec that does not parse.
pub const BAD_SPEC: &str = "want PORT (listen on 127.0.0.1) or HOST:PORT (connect; HOST an IPv4 address or localhost)";
/// The lines' label.
const LABEL: &str = "PTT  link";
/// How often a side sends its guest time, guest microseconds.
pub const TIME_STEP_US: u64 = 1_000;
/// How far a side may run ahead of the far side's guest time, guest microseconds.
pub const LOCKSTEP_US: u64 = 20_000;

/// Which end this is.
#[derive(Debug)]
enum End {
    /// Listening.
    Listen(TcpListener),
    /// Connecting to the far side's address.
    Connect(SocketAddr),
}

/// The counts the report gives.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PocCounts {
    /// Connections made.
    pub links: u64,
    /// Far sides refused (a second while one is connected).
    pub refused: u64,
    /// Frames taken from the far side.
    pub frames_in: u64,
    /// Frames sent to it.
    pub frames_out: u64,
    /// Frames dropped: no far side, or too many held for it.
    pub dropped: u64,
    /// The times a side waited for the far side's guest time (lockstep).
    pub waits: u64,
}

/// The host's half of the push-to-talk link.
#[derive(Debug)]
pub struct PocLink {
    end: End,
    addr: String,
    stream: Option<TcpStream>,
    peer: String,
    inb: Vec<u8>,
    out: Vec<u8>,
    pacer: Pacer,
    next_try_us: u64,
    n: PocCounts,
    /// The far side's guest time as last received (lockstep); `None` before the first.
    far_us: Option<u64>,
    /// This side's guest time as last sent.
    told_us: Option<u64>,
}

/// `spec` read: `Ok(port)` to listen on, `Err(address)` to connect to; `None` for anything else.
fn parse(spec: &str) -> Option<Result<u16, SocketAddrV4>> {
    if !spec.is_empty() && spec.bytes().all(|b| b.is_ascii_digit()) {
        return spec.parse().ok().map(Ok);
    }
    let (host, port) = spec.rsplit_once(':')?;
    let port: u16 = port.parse().ok().filter(|&p| p != 0)?;
    let ip = if host.eq_ignore_ascii_case("localhost") {
        Ipv4Addr::LOCALHOST
    } else {
        host.parse().ok()?
    };
    Some(Err(SocketAddrV4::new(ip, port)))
}

/// A frame with its length before it, as the wire carries it.
#[must_use]
fn wire(frame: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(frame.len() + 2);
    v.extend_from_slice(&(frame.len() as u16).to_be_bytes());
    v.extend_from_slice(frame);
    v
}

/// This side's hello: `H`, the version, no user.
#[must_use]
fn hello() -> Vec<u8> {
    Vec::from(HOST_HELLO)
}

impl PocLink {
    /// The link `spec` names, for a machine of `hz` guest ticks a second: listening at once, or connecting at the
    /// first poll.
    ///
    /// # Errors
    ///
    /// The reason: [`BAD_SPEC`], or the host's refusal to bind.
    pub fn open(spec: &str, hz: u64) -> Result<PocLink, String> {
        let end = match parse(spec).ok_or_else(|| String::from(BAD_SPEC))? {
            Ok(port) => {
                let sa = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
                let l = TcpListener::bind(sa).map_err(|e| format!("cannot bind {sa} (in use?): {e}"))?;
                l.set_nonblocking(true)
                    .map_err(|e| format!("cannot listen on {sa}: {e}"))?;
                End::Listen(l)
            }
            Err(sa) => End::Connect(SocketAddr::V4(sa)),
        };
        let addr = match &end {
            End::Listen(l) => l.local_addr().map_or_else(|_| String::from(spec), |a| a.to_string()),
            End::Connect(a) => a.to_string(),
        };
        Ok(PocLink {
            end,
            addr,
            stream: None,
            peer: String::new(),
            inb: Vec::new(),
            out: Vec::new(),
            pacer: Pacer::new(PaceRule::PEER, hz),
            next_try_us: 0,
            n: PocCounts::default(),
            far_us: None,
            told_us: None,
        })
    }

    /// The line the run prints as it starts.
    #[must_use]
    pub fn opening_line(&self) -> String {
        match self.end {
            End::Listen(_) => format!("{LABEL}: listening on {}", self.addr),
            End::Connect(_) => format!("{LABEL}: connecting to {}", self.addr),
        }
    }

    /// Where it listens, or the far side's address it connects to.
    #[must_use]
    pub fn addr(&self) -> &str {
        &self.addr
    }

    /// Whether a far side is connected (the slices are then the pump's, paced).
    #[must_use]
    pub const fn connected(&self) -> bool {
        self.stream.is_some()
    }

    /// The counts so far.
    #[must_use]
    pub const fn counts(&self) -> PocCounts {
        self.n
    }

    fn close(&mut self, why: &str, lines: &mut Vec<String>) {
        if self.stream.take().is_some() {
            lines.push(format!("{LABEL}: {} {why}", self.peer));
        }
        self.peer.clear();
        self.inb.clear();
        self.out.clear();
        self.pacer.stop();
        self.far_us = None;
        self.told_us = None;
    }

    fn opened(&mut self, s: TcpStream, peer: String, tick: u64, wall_us: u64, lines: &mut Vec<String>) {
        let _ = s.set_nonblocking(true);
        let _ = s.set_nodelay(true);
        self.stream = Some(s);
        self.n.links += 1;
        lines.push(format!("{LABEL}: {peer} connected"));
        self.peer = peer;
        self.inb.clear();
        self.out = wire(&hello());
        self.pacer.anchor(tick, wall_us);
    }

    /// Sends what is held; false if the far side has gone.
    fn flush(&mut self) -> bool {
        let Some(s) = self.stream.as_mut() else { return true };
        crate::tcp::write_held(s, &mut self.out).1
    }

    /// After a slice, at guest tick `tick` and wall `wall_us`: accepts or connects to a far side, notices one gone, and
    /// reads what it sent. Each whole frame goes onto `frames` (for the session's `Command::PocFrame`), oldest first.
    pub fn poll(&mut self, tick: u64, wall_us: u64, frames: &mut Vec<Vec<u8>>, lines: &mut Vec<String>) {
        let mut new = Vec::new();
        match &self.end {
            End::Listen(l) => {
                while let Ok((s, peer)) = l.accept() {
                    if self.stream.is_some() || !new.is_empty() {
                        drop(s); // one far side at a time
                        self.n.refused += 1;
                        continue;
                    }
                    new.push((s, peer.to_string()));
                }
            }
            End::Connect(a) => {
                if self.stream.is_none() && wall_us >= self.next_try_us {
                    self.next_try_us = wall_us + RETRY_US;
                    if let Ok(s) = TcpStream::connect_timeout(a, Duration::from_millis(100)) {
                        new.push((s, a.to_string()));
                    }
                }
            }
        }
        for (s, peer) in new {
            self.opened(s, peer, tick, wall_us, lines);
        }
        if self.stream.is_none() {
            return;
        }
        if !self.flush() {
            self.close("gone", lines);
            return;
        }
        let mut buf = [0u8; 4096];
        let mut gone = false;
        if let Some(s) = self.stream.as_mut() {
            loop {
                match s.read(&mut buf) {
                    Ok(0) => {
                        gone = true;
                        break;
                    }
                    Ok(k) => self.inb.extend_from_slice(&buf[..k]),
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        // the whole frames read, even those that came just before a close
        let mut at = 0;
        while let Some(h) = self.inb.get(at..at + 2) {
            let len = usize::from(u16::from_be_bytes([h[0], h[1]]));
            if len == 0 || len > FRAME_MAX {
                self.close(&format!("sent a frame of {len} octets, out of range; closed"), lines);
                return;
            }
            let Some(f) = self.inb.get(at + 2..at + 2 + len) else {
                break;
            };
            if f[0] == HELLO && f.get(1) != Some(&VERSION) {
                let v = f.get(1).copied().unwrap_or(0);
                self.close(&format!("uses link version {v}, not {VERSION}; closed"), lines);
                return;
            }
            at += 2 + len;
            // the far side's guest time: the host's own, not the machine's
            if f[0] == TIME {
                if let Ok(t) = <[u8; 8]>::try_from(&f[1..]) {
                    let t = u64::from_be_bytes(t);
                    self.far_us = Some(self.far_us.map_or(t, |f| f.max(t)));
                }
                continue;
            }
            frames.push(f.to_vec());
            self.n.frames_in += 1;
        }
        self.inb.drain(..at);
        if gone {
            self.close("gone", lines);
        }
    }

    /// Sends a session frame (`Event::PocFrame`) to the far side; dropped and counted with none connected or with
    /// [`OUT_CAP`] octets already held.
    pub fn send(&mut self, frame: &[u8], lines: &mut Vec<String>) {
        if self.stream.is_none() || frame.is_empty() || frame.len() > FRAME_MAX || self.out.len() >= OUT_CAP {
            self.n.dropped += 1;
            return;
        }
        self.out.extend_from_slice(&wire(frame));
        self.n.frames_out += 1;
        if !self.flush() {
            self.close("gone", lines);
        }
    }

    /// Sends this side's guest time `now_us` to the far side (lockstep) when it has moved [`TIME_STEP_US`] since it
    /// was last sent, or was never sent; nothing with no far side.
    pub fn tell_time(&mut self, now_us: u64, lines: &mut Vec<String>) {
        if self.stream.is_none() || self.told_us.is_some_and(|t| now_us < t + TIME_STEP_US) {
            return;
        }
        self.told_us = Some(now_us);
        let mut f = vec![TIME];
        f.extend_from_slice(&now_us.to_be_bytes());
        self.out.extend_from_slice(&wire(&f));
        if !self.flush() {
            self.close("gone", lines);
        }
    }

    /// Whether this side, at guest time `now_us`, may run its next slice: no far side, or none of its time yet, or not
    /// [`LOCKSTEP_US`] ahead of it. A `false` is counted as a wait; the frontend polls until it may.
    pub fn may_run(&mut self, now_us: u64) -> bool {
        let ok = self.stream.is_none() || self.far_us.is_none_or(|f| now_us < f + LOCKSTEP_US);
        if !ok {
            self.n.waits += 1;
        }
        ok
    }

    /// Guest tick `tick` against wall `wall_us` while connected: the sleep that keeps guest time from running ahead of
    /// the wall, if any.
    pub fn pace(&mut self, tick: u64, wall_us: u64) -> Option<u64> {
        self.pacer.pace(tick, wall_us)
    }

    /// The end-of-run line.
    #[must_use]
    pub fn report(&self) -> String {
        let (n, us) = self.pacer.sleeps();
        format!(
            "{LABEL} {}: {} connection(s), {} refused; {} frame(s) in, {} out, {} dropped; paced {n} time(s), {:.2} s \
             asleep; waited for the far side {} time(s)",
            self.addr,
            self.n.links,
            self.n.refused,
            self.n.frames_in,
            self.n.frames_out,
            self.n.dropped,
            us as f64 / 1e6,
            self.n.waits
        )
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn a_spec_is_a_port_to_listen_on_or_an_address_to_connect_to() {
        assert_eq!(parse("8745"), Some(Ok(8745)));
        assert_eq!(parse("0"), Some(Ok(0)));
        assert_eq!(
            parse("localhost:8745"),
            Some(Err(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 8745)))
        );
        assert_eq!(
            parse("10.0.0.2:9"),
            Some(Err(SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 2), 9)))
        );
        for bad in ["", "x", "host:1", ":1", "1.2.3.4:", "1.2.3.4:0", "70000"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_frame_goes_after_its_length() {
        assert_eq!(wire(b"E"), [0, 1, b'E']);
        assert_eq!(hello(), [b'H', VERSION, 0]);
    }

    /// Polls `ends` until `done` holds (or a second has gone), at increasing walls.
    fn until(
        ends: &mut [(&mut PocLink, &mut Vec<Vec<u8>>)],
        lines: &mut Vec<String>,
        done: impl Fn(&[Vec<Vec<u8>>]) -> bool,
    ) {
        for k in 0..400u64 {
            for (l, f) in ends.iter_mut() {
                l.poll(0, k * 10_000, f, lines);
            }
            let got: Vec<Vec<Vec<u8>>> = ends.iter().map(|(_, f)| (*f).clone()).collect();
            if done(&got) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Two ends in lockstep: before the far side's first time, either runs; then neither runs `LOCKSTEP_US` or more
    /// ahead of the other's last time, and the side behind always may. The times reach no machine.
    #[test]
    fn two_ends_keep_step() {
        let mut a = PocLink::open("0", 1_000_000).unwrap();
        let port = String::from(a.addr().rsplit_once(':').unwrap().1);
        let mut b = PocLink::open(&format!("localhost:{port}"), 1_000_000).unwrap();
        let (mut fa, mut fb, mut lines) = (Vec::new(), Vec::new(), Vec::new());
        until(&mut [(&mut b, &mut fb), (&mut a, &mut fa)], &mut lines, |f| {
            !f[0].is_empty() && !f[1].is_empty()
        });
        assert!(a.may_run(1_000_000), "no time from the far side yet");
        b.tell_time(0, &mut lines);
        b.tell_time(500, &mut lines); // within the step: not told again
        fa.clear();
        for k in 0..400 {
            a.poll(0, k * 10_000, &mut fa, &mut lines);
            if a.far_us.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(a.far_us, Some(0));
        assert!(fa.is_empty(), "the time is the host's, not a frame for the machine");
        assert!(a.may_run(LOCKSTEP_US - 1));
        assert!(!a.may_run(LOCKSTEP_US), "a whole window ahead: it waits");
        assert_eq!(a.counts().waits, 1);
        // the far side moves on; the waiting side may run again
        b.tell_time(TIME_STEP_US * 5, &mut lines);
        for k in 0..400 {
            a.poll(0, k * 10_000, &mut fa, &mut lines);
            if a.far_us == Some(TIME_STEP_US * 5) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(a.may_run(LOCKSTEP_US));
        // the far side gone: alone again
        drop(b);
        until(&mut [(&mut a, &mut fa)], &mut lines, |_| false);
        assert!(!a.connected() && a.may_run(u64::MAX / 2));
    }

    /// Two ends on a loopback port: each sends its hello on connecting, and the frames cross in order. When the far
    /// side has gone, the connecting end prints a line; a length outside the link's range closes it.
    #[test]
    fn two_ends_exchange_hellos_and_frames() {
        let mut a = PocLink::open("0", 1_000_000).unwrap();
        assert!(a.opening_line().starts_with("PTT  link: listening on 127.0.0.1:"));
        let port = String::from(a.addr().rsplit_once(':').unwrap().1);
        let mut b = PocLink::open(&format!("localhost:{port}"), 1_000_000).unwrap();
        let (mut fa, mut fb, mut lines) = (Vec::new(), Vec::new(), Vec::new());
        until(&mut [(&mut b, &mut fb), (&mut a, &mut fa)], &mut lines, |f| {
            !f[0].is_empty() && !f[1].is_empty()
        });
        assert_eq!((fa.as_slice(), fb.as_slice()), (&[hello()][..], &[hello()][..]));
        assert!(a.connected() && b.connected());
        a.send(b"E", &mut lines);
        a.send(b"V\x01\x02", &mut lines);
        fb.clear();
        until(&mut [(&mut b, &mut fb)], &mut lines, |f| f[0].len() == 2);
        assert_eq!(fb, [b"E".to_vec(), b"V\x01\x02".to_vec()]);
        assert_eq!((a.counts().frames_out, b.counts().frames_in), (2, 3));
        // a's side gone: b prints a line, and drops what it is given until a is back
        drop(a);
        until(&mut [(&mut b, &mut fb)], &mut lines, |_| false);
        assert!(!b.connected());
        assert!(lines.iter().any(|l| l.ends_with(" gone")), "{lines:?}");
        b.send(b"E", &mut lines);
        assert_eq!(b.counts().dropped, 1);
        // a length the link does not have: closed
        let mut c = PocLink::open("0", 1_000_000).unwrap();
        let mut raw = TcpStream::connect(c.addr()).unwrap();
        raw.write_all(&[0, 0]).unwrap();
        let (mut fc, mut lc) = (Vec::new(), Vec::new());
        until(&mut [(&mut c, &mut fc)], &mut lc, |_| false);
        assert!(
            lc.iter()
                .any(|l| l.ends_with("sent a frame of 0 octets, out of range; closed")),
            "{lc:?}"
        );
        assert!(!c.connected());
    }
}
