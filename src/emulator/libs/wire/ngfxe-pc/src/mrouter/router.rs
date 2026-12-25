// SPDX-License-Identifier: MPL-2.0

//! The PC as the one host on the phone's line: its address, its name server, the port the phone logs in at, and
//! connections to the phone's own ports.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_bytes::endian::le_u32;
use ngfxe_bytes::hex::HexSpaced;
use ngfxe_tcpip::dns::{self, Lookup};
use ngfxe_tcpip::tcp::{Conn, State, Tcp4};
use ngfxe_tcpip::wire::{self, Ends, PROTO_ICMP, PROTO_TCP, PROTO_UDP};

use super::{Details, HOST, LOGIN_PORT, Service, text};
use crate::ppp::{Config, Event, Ppp};

/// This end's address \[S\]: beside the operator's network inside a phone (10.64.0.0/16), so that a phone on the net
/// and on this line at once can tell the two apart.
const OURS: [u8; 4] = [10, 65, 0, 1];
/// The phone's.
const THEIRS: [u8; 4] = [10, 65, 0, 2];
/// The name server's port.
const DNS_PORT: u16 = 53;
/// The first port our own connections come from (RFC 6335 §6).
const FIRST_PORT: u16 = 49_152;
/// The octets a phone opens the login with, and as many are answered.
const HELLO: usize = 4;
/// The longest list of details taken, octets \[S\]; a 6600's is some hundred.
const DETAILS_MAX: usize = 16 * 1024;

/// A connection to a port of the phone's.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Socket {
    slot: usize,
    port: u16,
}

/// How far the login is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Login {
    /// Nobody is at the port.
    Waiting,
    /// Connected; four octets are to come.
    Hello(usize),
    /// Answered; the details so far.
    Telling(usize, Vec<u8>),
    /// Logged in.
    In(usize, Details),
}

/// The PC on the phone's line.
#[derive(Clone, Debug)]
pub struct Router {
    ppp: Ppp,
    tcp: Tcp4,
    /// The latest IPv4 identification.
    id: u16,
    next_port: u16,
    login: Login,
    /// The link was up, and the name was asked for: for [`Router::stage`].
    was_up: bool,
    asked: bool,
    notes: Vec<String>,
}

/// TCP's clock: milliseconds, never 0, which stands for "no time" there.
fn ticks(t: Duration) -> u64 {
    t.as_millis() as u64 + 1
}

impl Router {
    /// The PC on a line that is open now. `seed` tells its PPP packets from their echo.
    #[must_use]
    pub fn new(seed: u32, now: Duration) -> Router {
        Router {
            ppp: Ppp::new(
                Config {
                    ours: OURS,
                    theirs: THEIRS,
                    magic: seed.max(1),
                },
                now,
            ),
            tcp: Tcp4::new(1_000),
            id: 0,
            next_port: FIRST_PORT,
            login: Login::Waiting,
            was_up: false,
            asked: false,
            notes: Vec::new(),
        }
    }

    // --- the line ---------------------------------------------------------------------------------------------------

    /// Bytes the phone sent, heard at `now` (none: the time alone).
    pub fn input(&mut self, now: Duration, bytes: &[u8]) {
        self.ppp.input(now, bytes);
        self.ppp.advance(now);
        self.notes.extend(self.ppp.notes());
        while let Some(e) = self.ppp.event() {
            match e {
                Event::Up => {
                    self.was_up = true;
                    self.notes.push(String::from("PPP: the link is up"));
                }
                Event::Packet(p) => self.packet(now, &p),
                Event::Down(why) => {
                    self.notes.push(format!("PPP: {why}"));
                    self.tcp = Tcp4::new(1_000);
                    self.login = Login::Waiting;
                }
            }
        }
        self.serve();
        let mut out = Vec::new();
        self.tcp.poll(ticks(now), &mut self.id, &mut out);
        self.go(out);
    }

    /// Bytes to send.
    #[must_use]
    pub fn output(&mut self) -> Vec<u8> {
        self.ppp.output()
    }

    /// When [`Router::input`] is due again though nothing came.
    #[must_use]
    pub fn next_due(&self) -> Option<Duration> {
        let tcp = self.tcp.next_due().map(|t| Duration::from_millis(t.saturating_sub(1)));
        self.ppp.next_due().into_iter().chain(tcp).min()
    }

    /// What happened, a line each, since the last call.
    #[must_use]
    pub fn notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// What the phone said as it logged in; `None` while it is not logged in.
    #[must_use]
    pub fn details(&self) -> Option<&Details> {
        match &self.login {
            Login::In(_, d) => Some(d),
            _ => None,
        }
    }

    /// How far a phone came that did not log in.
    #[must_use]
    pub fn stage(&self) -> &'static str {
        match self.login {
            Login::In(..) => "the phone logged in",
            Login::Telling(..) => "the phone began to log in and did not finish",
            Login::Hello(_) => "the phone connected to the login port and said nothing",
            Login::Waiting if self.asked => "the phone asked for the PC's address and did not connect to it",
            Login::Waiting if self.was_up => "the phone's PPP link came up and it asked for nothing",
            Login::Waiting => "the phone did not start PPP",
        }
    }

    /// Ends the login and the link.
    pub fn close(&mut self) {
        let mut out = Vec::new();
        for i in 0..self.tcp.conns.len() {
            self.tcp.abort(i, &mut self.id, &mut out);
        }
        self.go(out);
        self.login = Login::Waiting;
        self.ppp.close();
    }

    // --- the phone's ports ------------------------------------------------------------------------------------------

    /// Connects to `port` of the phone; `None` when too many connections are open.
    pub fn connect(&mut self, port: u16) -> Option<Socket> {
        let from = self.next_port;
        self.next_port = from.checked_add(1).unwrap_or(FIRST_PORT);
        let slot = self.tcp.connect(OURS, from, THEIRS, port)?;
        Some(Socket { slot, port: from })
    }

    /// The connection of `s`, while there is one.
    #[must_use]
    pub fn socket(&mut self, s: Socket) -> Option<&mut Conn> {
        self.tcp
            .conns
            .get_mut(s.slot)
            .filter(|c| c.state != State::Closed && c.lport == s.port)
    }

    // --- packets ----------------------------------------------------------------------------------------------------

    /// Hands packets to PPP, cut to what the phone takes.
    fn go(&mut self, packets: Vec<Vec<u8>>) {
        for p in packets {
            for f in wire::fragments(p, self.ppp.mru()) {
                self.ppp.packet(&f);
            }
        }
    }

    fn packet(&mut self, now: Duration, p: &[u8]) {
        let ip = match wire::parse_ipv4(p) {
            Ok(ip) => ip,
            Err(e) => {
                self.notes.push(format!("a packet of the phone's was not taken: {e:?}"));
                return;
            }
        };
        if ip.dst != OURS {
            self.notes.push(format!("a packet for {:?} went nowhere", ip.dst));
            return;
        }
        let mut out = Vec::new();
        match ip.proto {
            PROTO_TCP => {
                if let Some(t) = wire::parse_tcp(&ip) {
                    for (bit, how) in [(wire::flag::RST, "resets"), (wire::flag::FIN, "ends")] {
                        if t.flags & bit != 0 {
                            self.notes
                                .push(format!("the phone {how} the connection to its port {}", t.src_port));
                        }
                    }
                    let i = self
                        .tcp
                        .input(ticks(now), &ip, &t, |port| port == LOGIN_PORT, &mut self.id, &mut out);
                    if let Some(i) = i
                        && t.flags & (wire::flag::SYN | wire::flag::ACK) == wire::flag::SYN
                        && t.dst_port == LOGIN_PORT
                        && !matches!(self.login, Login::Hello(at) if at == i)
                    {
                        self.notes.push(String::from("the phone connects to log in"));
                        self.login = Login::Hello(i);
                    }
                }
            }
            PROTO_UDP => {
                if let Some(u) = wire::parse_udp(&ip).filter(|u| u.dst_port == DNS_PORT)
                    && let Some(a) = self.name(u.data)
                {
                    self.id = self.id.wrapping_add(1);
                    let e = Ends {
                        src: ip.dst,
                        dst: ip.src,
                        src_port: DNS_PORT,
                        dst_port: u.src_port,
                    };
                    out.push(wire::udp_packet(&e, self.id, &a));
                }
            }
            PROTO_ICMP => {
                self.id = self.id.wrapping_add(1);
                out.extend(wire::icmp_echo_reply(&ip, self.id));
            }
            _ => {}
        }
        self.go(out);
    }

    /// The name server's answer: this PC has one name, and there is no other.
    fn name(&mut self, query: &[u8]) -> Option<Vec<u8>> {
        let mut name = [0u8; dns::NAME_MAX + 1];
        Some(match dns::parse_query(query, &mut name)? {
            Err((id, bad)) => dns::error(id, bad).to_vec(),
            Ok(q) => {
                let n = name.get(..q.name_len)?;
                let ours = n.eq_ignore_ascii_case(HOST.as_bytes());
                self.asked |= ours;
                self.notes.push(format!(
                    "the phone asks for the address of {}: {}",
                    n.escape_ascii(),
                    if ours { "this PC" } else { "no such name" }
                ));
                dns::answer(&q, if ours { Lookup::Found(OURS) } else { Lookup::NoSuchName })
            }
        })
    }

    // --- the login --------------------------------------------------------------------------------------------------

    fn serve(&mut self) {
        let at = match self.login {
            Login::Waiting => return,
            Login::Hello(i) | Login::Telling(i, _) | Login::In(i, _) => i,
        };
        let Some(c) = self.tcp.conns.get_mut(at).filter(|c| c.state != State::Closed) else {
            self.notes.push(String::from("the phone's login connection is gone"));
            self.login = Login::Waiting;
            return;
        };
        if let Login::Hello(_) = self.login
            && c.recv.len() >= HELLO
        {
            let hello: Vec<u8> = c.recv.drain(..HELLO).collect();
            self.notes.push(format!("the phone logs in with {}", HexSpaced(&hello)));
            // the phone waits for as many octets and looks at none of them [C:fw]
            c.send.extend_from_slice(&hello);
            self.login = Login::Telling(at, Vec::new());
        }
        let got = core::mem::take(&mut c.recv);
        let over = c.peer_fin;
        if let Login::Telling(_, so_far) = &mut self.login {
            so_far.extend_from_slice(&got);
            match details(so_far) {
                Ok(None) if so_far.len() <= DETAILS_MAX => {}
                Ok(Some(d)) => {
                    self.notes.push(format!(
                        "the phone is logged in: {} ({}), over {}, {} service(s)",
                        d.name,
                        d.system,
                        d.line,
                        d.services.len()
                    ));
                    self.login = Login::In(at, d);
                }
                _ => {
                    self.notes.push(String::from("the phone's details do not read"));
                    c.close();
                    self.login = Login::Waiting;
                    return;
                }
            }
        }
        if over {
            c.close();
            self.notes.push(String::from("the phone logged out"));
            self.login = Login::Waiting;
        }
    }
}

/// The details in `b`: `None` while their end is not there, an error when an item cannot be one.
fn details(b: &[u8]) -> Result<Option<Details>, ()> {
    let mut d = Details::default();
    let mut at = 0;
    loop {
        let (Some(tag), Some(len)) = (le_u32(b, at), le_u32(b, at + 4)) else {
            return Ok(None);
        };
        let len = len as usize;
        if len > DETAILS_MAX || !len.is_multiple_of(2) {
            return Err(());
        }
        let Some(value) = b.get(at + 8..at + 8 + len) else {
            return Ok(None);
        };
        at += 8 + len;
        let text = || text(value);
        match tag {
            0 => return Ok(Some(d)),
            3 => d.maker = text(),
            4 => d.model = text(),
            0x10 => d.line = text(),
            0x11 => d.name = text(),
            0x21 => d.system = text(),
            0x22 => {
                let t = text();
                let (name, port) = t.rsplit_once(':').ok_or(())?;
                d.services.push(Service {
                    name: String::from(name),
                    port: port.parse().map_err(|_| ())?,
                });
            }
            _ => {}
        }
    }
}
