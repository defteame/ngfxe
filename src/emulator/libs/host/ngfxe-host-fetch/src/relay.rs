// SPDX-License-Identifier: MPL-2.0

//! The relay's host side (native: `ngfxe run`, the desktop app's core). It carries a phone's own TCP connections and
//! UDP flows to the internet over this computer's sockets, answering the gateway's relay asks (the session's
//! `Event::RelayAsk`) with [`RelayAnswer`]s, which the frontend returns as `Command::RelayAnswer` between slices.
//!
//! The gateway's rules (`ngfxe_emu_proto::relay`) apply here again before anything opens: the public internet only and
//! not the mail port ([`refusal`]), at most [`LINKS_MAX`] links at once, [`OCTETS_MAX`] each way, [`CONNECT_S`] to
//! open, [`IDLE_S`] idle, [`LIFE_S`] in all. No proxy from the environment; the far end sees this computer's address.
//!
//! - [`Relay::network`]: each link has a thread that opens it (`TcpStream::connect_timeout`, or a UDP socket connected
//!   to the far address, so only its datagrams come back) and writes the phone's data in order, and a thread that
//!   reads the far end's; both share the socket, never a clone.
//! - [`Relay::echo`]: the canned relay (`ngfxe run --internet-from DIR`, tests): every link opens and echoes what it is
//!   sent, at once and in order, so every run gets the same answers at the same points; a TCP link to port 80 is the
//!   canned echo's web server instead ([`crate::echo::Web`]), which answers one request and closes.
//!
//! A web page's phone uses `ngfxe-gateway`'s relay, under these rules and the hosted guard ([`crate::Guard`]).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

pub use ngfxe_emu_proto::payload::{RelayAnswer, RelayAsk, RelayFailure};
use ngfxe_emu_proto::relay::Proto;

use crate::echo;
pub use ngfxe_emu_proto::relay::{CHUNK_MAX, CONNECT_S, IDLE_S, LIFE_S, LINKS_MAX, OCTETS_MAX, refusal};

/// What a link's writer is told.
enum Cmd {
    /// Octets for the far end (TCP), or a datagram (UDP).
    Send(Vec<u8>),
    /// The phone's side is done.
    Close,
}

/// A link the host holds: its writer's channel (none for the canned relay's).
struct Link {
    to: Option<Sender<Cmd>>,
    udp: bool,
    /// The canned relay's web server, on a TCP link to its port.
    web: Option<echo::Web>,
}

/// The relay's host side: this computer's sockets, or the canned echo.
pub struct Relay {
    echo: bool,
    /// The rules ([`refusal`]) are applied; off only in this module's tests, whose far end is this computer.
    guard: bool,
    links: BTreeMap<u32, Link>,
    tx: Sender<RelayAnswer>,
    rx: Receiver<RelayAnswer>,
}

impl Default for Relay {
    fn default() -> Relay {
        Relay::network()
    }
}

/// A failure's answer.
fn failed(id: u32, why: RelayFailure, detail: impl Into<String>) -> RelayAnswer {
    RelayAnswer::Failed {
        id,
        why,
        detail: detail.into(),
    }
}

impl Relay {
    /// The network's relay: this computer's sockets.
    #[must_use]
    pub fn network() -> Relay {
        let (tx, rx) = channel();
        Relay {
            echo: false,
            guard: true,
            links: BTreeMap::new(),
            tx,
            rx,
        }
    }

    /// The canned relay: every link opens and echoes.
    #[must_use]
    pub fn echo() -> Relay {
        let mut r = Relay::network();
        r.echo = true;
        r
    }

    /// Handles the gateway's ask `a` (open, send, datagram, close); its answers come through [`Relay::take`]. A send on
    /// a UDP flow, or on no link, is answered [`RelayFailure::Gone`].
    pub fn ask(&mut self, a: RelayAsk) {
        if self.echo {
            return self.echo_ask(a);
        }
        match a {
            RelayAsk::Open { id, addr, port } => self.open(id, addr, port, None),
            RelayAsk::Datagram { id, addr, port, data } => {
                if let Some(l) = self.links.get(&id) {
                    if l.udp
                        && let Some(to) = &l.to
                    {
                        let _ = to.send(Cmd::Send(data));
                    }
                } else {
                    self.open(id, addr, port, Some(data));
                }
            }
            RelayAsk::Send { id, data } => match self.links.get(&id).filter(|l| !l.udp).and_then(|l| l.to.as_ref()) {
                Some(to) => {
                    if to.send(Cmd::Send(data)).is_err() {
                        self.links.remove(&id);
                    }
                }
                None => {
                    let _ = self
                        .tx
                        .send(failed(id, RelayFailure::Gone, "this computer has no such link"));
                }
            },
            RelayAsk::Close { id } => {
                if let Some(to) = self.links.remove(&id).and_then(|l| l.to) {
                    let _ = to.send(Cmd::Close);
                }
            }
        }
    }

    /// The canned relay's answer to `a`, at once: a link opens, data sent comes back, a close is answered.
    fn echo_ask(&mut self, a: RelayAsk) {
        match a {
            RelayAsk::Open { id, addr, port } => {
                if self.admit(id, addr, port, false) {
                    let _ = self.tx.send(RelayAnswer::Opened { id });
                }
            }
            RelayAsk::Datagram { id, addr, port, data } => {
                if self.links.contains_key(&id) || self.admit(id, addr, port, true) {
                    let _ = self.tx.send(RelayAnswer::Datagram { id, data });
                }
            }
            RelayAsk::Send { id, data } => match self.links.get_mut(&id).filter(|l| !l.udp) {
                // the web server: its answer once the request is whole, then its close
                Some(Link { web: Some(w), .. }) => {
                    if let Some(a) = w.take(&data) {
                        let _ = self.tx.send(RelayAnswer::Data { id, data: a });
                        let _ = self.tx.send(RelayAnswer::Closed { id });
                    }
                }
                Some(_) => {
                    let _ = self.tx.send(RelayAnswer::Data { id, data });
                }
                None => {
                    let _ = self
                        .tx
                        .send(failed(id, RelayFailure::Gone, "this computer has no such link"));
                }
            },
            RelayAsk::Close { id } => {
                // the web server closed its side when it answered
                if let Some(l) = self.links.remove(&id)
                    && !l.udp
                    && !l.web.is_some_and(|w| w.answered())
                {
                    let _ = self.tx.send(RelayAnswer::Closed { id });
                }
            }
        }
    }

    /// Whether link `id` to `addr`:`port` may open under the rules and [`LINKS_MAX`]: kept without a writer, or refused
    /// with its answer sent.
    fn admit(&mut self, id: u32, addr: [u8; 4], port: u16, udp: bool) -> bool {
        let why = refusal(addr, port, if udp { Proto::Udp } else { Proto::Tcp })
            .filter(|_| self.guard)
            .map(|w| (RelayFailure::Blocked, w))
            .or_else(|| {
                (self.links.len() >= LINKS_MAX)
                    .then_some((RelayFailure::Limit, "this computer carries no more links at once"))
            });
        if let Some((f, w)) = why {
            let _ = self.tx.send(failed(id, f, w));
            return false;
        }
        let web = (self.echo && !udp && port == echo::WEB_PORT).then(echo::Web::default);
        self.links.insert(id, Link { to: None, udp, web });
        true
    }

    /// A new link: TCP (`first` `None`) or a UDP flow with its first datagram.
    fn open(&mut self, id: u32, addr: [u8; 4], port: u16, first: Option<Vec<u8>>) {
        let udp = first.is_some();
        if !self.admit(id, addr, port, udp) {
            return;
        }
        let (to, from) = channel();
        if let Some(d) = first {
            let _ = to.send(Cmd::Send(d));
        }
        if let Some(l) = self.links.get_mut(&id) {
            l.to = Some(to);
        }
        let to = self.tx.clone();
        let far = SocketAddr::new(IpAddr::V4(Ipv4Addr::from(addr)), port);
        let spawned = std::thread::Builder::new().name(format!("relay-{id}")).spawn(move || {
            if udp {
                udp_link(id, far, &from, &to);
            } else {
                tcp_link(id, far, &from, &to);
            }
        });
        if spawned.is_err() {
            self.links.remove(&id);
            let _ = self.tx.send(failed(
                id,
                RelayFailure::Other,
                "this computer could not start the link",
            ));
        }
    }

    /// The answers that have come, oldest first.
    pub fn take(&mut self) -> Vec<RelayAnswer> {
        let mut out = Vec::new();
        while let Ok(a) = self.rx.try_recv() {
            // drop a link the far end or a limit ended
            if matches!(a, RelayAnswer::Failed { .. }) {
                self.links.remove(&a.id());
            }
            out.push(a);
        }
        out
    }
}

/// A TCP link: opened within [`CONNECT_S`], the phone's octets written in order, the far end's read and answered,
/// within the limits.
fn tcp_link(id: u32, far: SocketAddr, from: &Receiver<Cmd>, tx: &Sender<RelayAnswer>) {
    let s = match TcpStream::connect_timeout(&far, Duration::from_secs(CONNECT_S)) {
        Ok(s) => s,
        Err(e) => {
            let why = if e.kind() == std::io::ErrorKind::TimedOut {
                RelayFailure::Timeout
            } else {
                RelayFailure::Refused
            };
            let _ = tx.send(failed(id, why, format!("{far}: {e}")));
            return;
        }
    };
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(Duration::from_secs(IDLE_S)));
    let _ = tx.send(RelayAnswer::Opened { id });
    let started = Instant::now();
    // one socket for both threads, never a clone: on Windows a clone is an inheritable handle, which a child process
    // the app starts would keep open
    let s = Arc::new(s);
    // the reader: the far end's octets, its close, the idle limit
    {
        let r = Arc::clone(&s);
        let tx = tx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("relay-{id}-in"))
            .spawn(move || {
                let mut buf = vec![0u8; CHUNK_MAX];
                let mut down: u64 = 0;
                loop {
                    match (&*r).read(&mut buf) {
                        Ok(0) => {
                            let _ = tx.send(RelayAnswer::Closed { id });
                            break;
                        }
                        Ok(n) => {
                            down += n as u64;
                            if down > OCTETS_MAX || started.elapsed() > Duration::from_secs(LIFE_S) {
                                let _ = tx.send(failed(id, RelayFailure::Limit, "past this computer's limit"));
                                let _ = r.shutdown(Shutdown::Both);
                                break;
                            }
                            if tx
                                .send(RelayAnswer::Data {
                                    id,
                                    data: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            let why =
                                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
                                    RelayFailure::Timeout
                                } else {
                                    RelayFailure::Other
                                };
                            let _ = tx.send(failed(id, why, format!("{e}")));
                            let _ = r.shutdown(Shutdown::Both);
                            break;
                        }
                    }
                }
            });
    }
    // the writer: the phone's octets, in order
    let w = s;
    let mut up: u64 = 0;
    loop {
        let left = Duration::from_secs(LIFE_S).saturating_sub(started.elapsed());
        match from.recv_timeout(left.max(Duration::from_millis(1))) {
            Ok(Cmd::Send(d)) => {
                up += d.len() as u64;
                if up > OCTETS_MAX || (&*w).write_all(&d).is_err() {
                    let _ = w.shutdown(Shutdown::Both);
                    break;
                }
            }
            Ok(Cmd::Close) => {
                let _ = w.shutdown(Shutdown::Write);
                break;
            }
            Err(_) => {
                // the relay dropped the link, or its life is over
                let _ = w.shutdown(Shutdown::Both);
                break;
            }
        }
    }
}

/// A UDP flow: a socket connected to the far address, the phone's datagrams sent, the far end's answered; idle after
/// [`IDLE_S`].
fn udp_link(id: u32, far: SocketAddr, from: &Receiver<Cmd>, tx: &Sender<RelayAnswer>) {
    let sock = match UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).and_then(|s| {
        s.connect(far)?;
        Ok(s)
    }) {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(failed(id, RelayFailure::Other, format!("{far}: {e}")));
            return;
        }
    };
    let _ = sock.set_read_timeout(Some(Duration::from_secs(IDLE_S)));
    let started = Instant::now();
    // one socket for both threads, never a clone (as `tcp_link`'s)
    let sock = Arc::new(sock);
    {
        let r = Arc::clone(&sock);
        let tx = tx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("relay-{id}-in"))
            .spawn(move || {
                let mut buf = vec![0u8; 2048];
                let mut down: u64 = 0;
                loop {
                    match r.recv(&mut buf) {
                        Ok(n) => {
                            down += n as u64;
                            if down > OCTETS_MAX || started.elapsed() > Duration::from_secs(LIFE_S) {
                                let _ = tx.send(failed(id, RelayFailure::Limit, "past this computer's limit"));
                                break;
                            }
                            if tx
                                .send(RelayAnswer::Datagram {
                                    id,
                                    data: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            let why =
                                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
                                    RelayFailure::Timeout
                                } else {
                                    RelayFailure::Other
                                };
                            let _ = tx.send(failed(id, why, format!("{e}")));
                            break;
                        }
                    }
                }
            });
    }
    let mut up: u64 = 0;
    loop {
        let left = Duration::from_secs(LIFE_S).saturating_sub(started.elapsed());
        match from.recv_timeout(left.max(Duration::from_millis(1))) {
            Ok(Cmd::Send(d)) => {
                up += d.len() as u64;
                if up > OCTETS_MAX || sock.send(&d).is_err() {
                    break;
                }
            }
            Ok(Cmd::Close) | Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answers until `n` have come (at most 10 s).
    fn wait(r: &mut Relay, n: usize) -> Vec<RelayAnswer> {
        let mut got = Vec::new();
        let t0 = Instant::now();
        while got.len() < n && t0.elapsed() < Duration::from_secs(10) {
            got.extend(r.take());
            std::thread::sleep(Duration::from_millis(5));
        }
        got
    }

    /// The network relay over loopback (its rules off): a TCP link opens, carries and closes both ways; a UDP flow
    /// carries both ways; a port nobody listens on is refused.
    #[test]
    fn the_network_relay_carries_both_ways() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 64];
            let n = s.read(&mut b).unwrap();
            s.write_all(&b[..n]).unwrap();
            // the phone's close, then this side's
            let _ = s.read(&mut b);
        });
        let mut r = Relay::network();
        r.guard = false;
        r.ask(RelayAsk::Open {
            id: 1,
            addr: [127, 0, 0, 1],
            port,
        });
        r.ask(RelayAsk::Send {
            id: 1,
            data: b"hello".to_vec(),
        });
        let got = wait(&mut r, 2);
        assert_eq!(got[0], RelayAnswer::Opened { id: 1 });
        assert_eq!(
            got[1],
            RelayAnswer::Data {
                id: 1,
                data: b"hello".to_vec()
            }
        );
        r.ask(RelayAsk::Close { id: 1 });
        assert_eq!(wait(&mut r, 1), [RelayAnswer::Closed { id: 1 }]);
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        let uport = u.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut b = [0u8; 64];
            let (n, from) = u.recv_from(&mut b).unwrap();
            u.send_to(&b[..n], from).unwrap();
        });
        r.ask(RelayAsk::Datagram {
            id: 2,
            addr: [127, 0, 0, 1],
            port: uport,
            data: b"dg".to_vec(),
        });
        assert_eq!(
            wait(&mut r, 1),
            [RelayAnswer::Datagram {
                id: 2,
                data: b"dg".to_vec()
            }]
        );
        // a port nobody listens on: refused by this computer
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead = gone.local_addr().unwrap().port();
        drop(gone);
        r.ask(RelayAsk::Open {
            id: 3,
            addr: [127, 0, 0, 1],
            port: dead,
        });
        assert!(matches!(&wait(&mut r, 1)[..], [RelayAnswer::Failed { id: 3, .. }]));
        // with the rules on, loopback is refused before anything opens
        let mut g = Relay::network();
        g.ask(RelayAsk::Open {
            id: 1,
            addr: [127, 0, 0, 1],
            port,
        });
        assert!(matches!(
            &g.take()[..],
            [RelayAnswer::Failed {
                id: 1,
                why: RelayFailure::Blocked,
                ..
            }]
        ));
    }

    /// A send on a UDP flow is answered gone, as by the canned and hosted relays.
    #[test]
    fn a_send_on_a_udp_flow_is_gone() {
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut r = Relay::network();
        r.guard = false;
        r.ask(RelayAsk::Datagram {
            id: 1,
            addr: [127, 0, 0, 1],
            port: u.local_addr().unwrap().port(),
            data: b"dg".to_vec(),
        });
        r.ask(RelayAsk::Send {
            id: 1,
            data: b"x".to_vec(),
        });
        assert!(matches!(
            &wait(&mut r, 1)[..],
            [RelayAnswer::Failed {
                id: 1,
                why: RelayFailure::Gone,
                ..
            }]
        ));
    }

    /// The canned relay's link to port 80 is the echo's web server: a GET whole, one answer and the server's close; the
    /// phone's close after it is not answered again.
    #[test]
    fn the_canned_relays_web_port_answers_and_closes() {
        let mut r = Relay::echo();
        r.ask(RelayAsk::Open {
            id: 1,
            addr: [1, 2, 3, 4],
            port: echo::WEB_PORT,
        });
        r.ask(RelayAsk::Send {
            id: 1,
            data: b"GET /get HTTP/1.1\r\nHost: echo.relay.test\r\n".to_vec(),
        });
        r.ask(RelayAsk::Send {
            id: 1,
            data: b"\r\n".to_vec(),
        });
        r.ask(RelayAsk::Close { id: 1 });
        let got = r.take();
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(got[0], RelayAnswer::Opened { id: 1 });
        let RelayAnswer::Data { id: 1, data } = &got[1] else {
            panic!("{got:?}")
        };
        assert!(
            data.starts_with(b"HTTP/1.1 200 OK\r\n") && data.ends_with(echo::GET_TEXT),
            "{data:?}"
        );
        assert_eq!(got[2], RelayAnswer::Closed { id: 1 });
    }

    /// The canned relay: a TCP link opens and echoes, a flow echoes, a close is answered; the rules still refuse.
    #[test]
    fn the_canned_relay_echoes_and_refuses() {
        let mut r = Relay::echo();
        r.ask(RelayAsk::Open {
            id: 1,
            addr: [1, 2, 3, 4],
            port: 7000,
        });
        r.ask(RelayAsk::Send {
            id: 1,
            data: b"hi".to_vec(),
        });
        r.ask(RelayAsk::Close { id: 1 });
        r.ask(RelayAsk::Datagram {
            id: 2,
            addr: [1, 2, 3, 4],
            port: 9000,
            data: b"dg".to_vec(),
        });
        r.ask(RelayAsk::Open {
            id: 3,
            addr: [192, 168, 1, 1],
            port: 80,
        });
        r.ask(RelayAsk::Open {
            id: 4,
            addr: [1, 2, 3, 4],
            port: 25,
        });
        r.ask(RelayAsk::Send {
            id: 9,
            data: b"x".to_vec(),
        });
        let got = r.take();
        assert_eq!(got[0], RelayAnswer::Opened { id: 1 });
        assert_eq!(
            got[1],
            RelayAnswer::Data {
                id: 1,
                data: b"hi".to_vec()
            }
        );
        assert_eq!(got[2], RelayAnswer::Closed { id: 1 });
        assert_eq!(
            got[3],
            RelayAnswer::Datagram {
                id: 2,
                data: b"dg".to_vec()
            }
        );
        assert!(matches!(
            &got[4],
            RelayAnswer::Failed {
                id: 3,
                why: RelayFailure::Blocked,
                ..
            }
        ));
        assert!(
            matches!(&got[5], RelayAnswer::Failed { id: 4, why: RelayFailure::Blocked, detail } if detail.contains("25"))
        );
        assert!(matches!(
            &got[6],
            RelayAnswer::Failed {
                id: 9,
                why: RelayFailure::Gone,
                ..
            }
        ));
        assert_eq!(got.len(), 7);
    }
}
