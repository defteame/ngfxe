// SPDX-License-Identifier: MPL-2.0

//! **The relay** (`--net relay=on`, with the internet through the host): a phone's own connections out of the
//! operator's network, which the host carries to the internet as a transparent relay. A Java app's `socket://` opens
//! one to a far address on every phone here, and its `datagram://` on the 5140 and the 3220; the 6220, 6610i and 7250i
//! (MIDP 1.0) offer no `datagram://`, and the 3220 also reaches `http://` sites itself, from its access point's
//! context \[C:run\].
//!
//! - **TCP**: a SYN to an outside address opens a link if [`refusal`] allows it and fewer than [`LINKS_MAX`] are open
//!   (but see *Room*); otherwise the phone is reset. The gateway keeps the SYN and asks the host to open
//!   ([`Ask::Open`]); on [`Answer::Opened`] the SYN enters the operator's TCP ([`crate::tcp`]), so the phone's SYN-ACK
//!   comes only when the far connection is open. [`Answer::Failed`], or no answer within [`OPEN_WAIT_MS`], resets the
//!   phone. Data goes up in [`Ask::Send`] chunks of at most [`CHUNK_MAX`] and comes down in [`Answer::Data`] as the
//!   send buffer has room; closes cross both ways ([`Ask::Close`]; [`Answer::Closed`], then a FIN).
//! - **UDP**: a datagram to an outside address opens a flow (the phone's port, the far address and port); datagrams go
//!   whole each way ([`Ask::Datagram`], [`Answer::Datagram`]).
//! - **DNS**: the host resolves a name outside the operator's zone ([`crate::inet`]'s `Ask::Lookup`), so the phone
//!   connects to the site itself. A browser that uses the operator's proxy or WAP gateway looks up no name. One whose
//!   access point names neither, or a WAP gateway it does not use, looks the name up and opens the site itself, past
//!   the gateway and its content rules: a WD2 phone's with the OTA settings format's settings, which name no HTTP proxy
//!   \[C:run\].
//! - **A tunnel** ([`tunnel`]): an `https://` site opened through the operator's proxy, a CONNECT there and then the
//!   phone's own TLS, is a link too, bound to the phone's connection to the proxy.
//! - **Room**: a page's pictures ask for more than [`LINKS_MAX`] connections at once, and a server may keep one it has
//!   answered open. HTTP lets either side close such a connection at any time (RFC 9112 §9.5), so whatever finds every
//!   link in use has the web link idle longest closed, one the site answered [`SPARE_MS`] ago or more. Without one, a
//!   connection to a web port ([`WEB_PORTS`]) and a tunnel wait for a link ([`State::Waiting`], [`WAIT_MS`]); any other
//!   is refused.
//! - **Limits**: [`OCTETS_MAX`] each way, [`IDLE_MS`] idle, [`LIFE_MS`] in all; past one the link is reset and closed.
//!   The host applies the same limits and refusals again.
//!
//! **Determinism.** Nothing reads the host: the links, pending asks and kept names are state (`net.relay`,
//! [`SECTION`], registered only with `relay=on`); ids come from a counter; the limits run on guest time; and each
//! answer applies at the step its log record names, so a replay runs the same machine with no network. After a load
//! the host has none of the snapshot's links, answers [`Failure::Gone`], and the link closes.

use alloc::string::String;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

pub use ngfxe_emu_core::relay::{
    Answer, Ask, CHUNK_MAX, Failure, IDLE_MS, LIFE_MS, LINKS_MAX, OCTETS_MAX, OPEN_WAIT_MS, Proto, refusal,
};

use ngfxe_emu_state::{Visit, Visitor};

use crate::wire::{self, Ends};
use crate::{GATEWAY, Network, PORT_PROXY, tcp};

mod state;
pub mod tunnel;

pub use state::{SECTION, STATE_VERSION};

/// Asks waiting for the host, at most: room for each link's open, close and a few chunks of data \[S\].
pub const ASKS_MAX: usize = 64;
/// The far end's octets a link queues for the phone, at most \[S\]; past them the link closes.
pub const DOWN_MAX: usize = 4 * CHUNK_MAX;
/// The octets the gateway fills a connection's send buffer up to from the link's queue \[S\].
pub const FEED: usize = 8 * 1024;
/// Names whose address is kept, at most \[S\].
pub const NAMES_MAX: usize = 16;
/// The web's ports: `http://`'s, `https://`'s and the one for either.
pub const WEB_PORTS: [u16; 3] = [80, tunnel::PORT, 8080];
/// How long a web link the site has answered is left idle before another connection may have its place \[S\].
pub const SPARE_MS: u64 = 5_000;
/// Connections waiting for a link, at most \[S\].
pub const WAITING_MAX: usize = 8;
/// How long one waits: past the time a link nobody uses is kept ([`IDLE_MS`]).
pub const WAIT_MS: u64 = IDLE_MS + 5_000;
/// A kept SYN's octets at most (an IPv4 header with options and a TCP header with options).
pub const SYN_MAX: usize = 120;
/// A datagram's octets at most, each way (a 1500-octet MTU less the IPv4 and UDP headers); a longer one is cut.
pub const DATAGRAM_MAX: usize = 1472;

/// What a link carries.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum Kind {
    /// The phone's own TCP connection to the far address.
    #[default]
    Tcp = 0,
    /// A UDP flow.
    Udp = 1,
    /// A tunnel ([`tunnel`]): the phone's TCP connection is to the operator's proxy.
    Tunnel = 2,
}

/// A link's state.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum State {
    /// TCP and a tunnel: the host was asked to open it; the phone's SYN is kept, or its CONNECT unanswered.
    #[default]
    Opening = 0,
    /// TCP and a tunnel: open, its connection in the operator's TCP; UDP: a flow.
    Open = 1,
    /// A tunnel, or TCP to a web port: every link is in use, and the phone's CONNECT or SYN is kept until one ends. The
    /// host doesn't know of it yet.
    Waiting = 2,
}

/// One link: a TCP connection, a UDP flow or a tunnel between the phone and an outside address.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Link {
    /// Its id, which the host's asks and answers carry.
    pub id: u32,
    /// What it carries.
    pub kind: Kind,
    /// Its state.
    pub state: State,
    /// The phone's address.
    pub phone: [u8; 4],
    /// The phone's port.
    pub phone_port: u16,
    /// The far address.
    pub addr: [u8; 4],
    /// The far port.
    pub port: u16,
    /// The connection's slot in the operator's TCP: TCP's when open, a tunnel's from its CONNECT on.
    pub conn: u8,
    /// TCP: the phone's SYN (the IPv4 packet), kept until the host has opened it.
    pub syn: Vec<u8>,
    /// When it was asked for (while it waits: when its wait began), ticks.
    pub since: u64,
    /// When anything last went either way, ticks.
    pub last: u64,
    /// To a web port, the turns taken: 0 while only the phone has spoken, one more at each change of side
    /// ([`TURN_MAX`] at most), so odd when the far end spoke last.
    pub turn: u8,
    /// Octets the phone sent.
    pub up: u64,
    /// Octets the far end sent.
    pub down: u64,
    /// The far end's octets waiting for room in the connection.
    pub down_q: Vec<u8>,
    /// The phone closed its side (asked [`Ask::Close`]).
    pub phone_closed: bool,
    /// The far end closed its side.
    pub far_closed: bool,
}

/// The relay's state (the section `net.relay`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Relay {
    /// The links, oldest first.
    pub links: Vec<Link>,
    /// The asks the host has not taken, oldest first.
    pub asks: Vec<Ask>,
    /// The next id (from 1).
    pub next_id: u32,
    /// Names resolved, oldest first, with their address (`None`: no such name).
    pub names: Vec<crate::dns::Kept<Option<[u8; 4]>>>,
    /// Links asked for.
    pub n_links: u32,
    /// Links opened (TCP) or flowing (UDP).
    pub n_open: u32,
    /// Packets refused ([`refusal`], or no room).
    pub n_refused: u32,
    /// Links the host failed.
    pub n_failed: u32,
    /// Links closed by a limit.
    pub n_limits: u32,
    /// Octets up, all links.
    pub n_up: u64,
    /// Octets down, all links.
    pub n_down: u64,
}

impl Relay {
    fn id(&mut self) -> u32 {
        let id = self.next_id.max(1);
        self.next_id = id.wrapping_add(1).max(1);
        id
    }

    /// Whether every link the host carries at once is in use.
    fn full(&self) -> bool {
        self.links.iter().filter(|l| l.state != State::Waiting).count() >= LINKS_MAX
    }

    /// Whether no other connection may wait.
    fn crowded(&self) -> bool {
        self.links.iter().filter(|l| l.state == State::Waiting).count() >= WAITING_MAX
    }

    /// The web link idle longest that another connection may have the place of from the tick given on ([`SPARE_MS`]).
    fn spare(&self, tcp: &tcp::Tcp4, ms: u64) -> Option<(u32, u64)> {
        self.links
            .iter()
            .filter(|l| l.answered() && tcp.conns.get(usize::from(l.conn)).is_none_or(|c| c.send.is_empty()))
            .map(|l| (l.id, l.last + SPARE_MS * ms))
            .min_by_key(|&(_, at)| at)
    }

    fn ask(&mut self, a: Ask) {
        if self.asks.len() >= ASKS_MAX {
            // the host has not taken its asks for long (a host takes them at every stop): drop the oldest data, and
            // that link's octets stop adding up
            if let Some(k) = self
                .asks
                .iter()
                .position(|x| matches!(x, Ask::Send { .. } | Ask::Datagram { .. }))
            {
                self.asks.remove(k);
            } else {
                self.asks.remove(0);
            }
        }
        self.asks.push(a);
    }

    /// The kept address of `name` at `now`; `Some(None)`: no such name.
    #[must_use]
    pub fn named(&self, name: &[u8], now: u64) -> Option<Option<[u8; 4]>> {
        crate::dns::kept(&self.names, name, now)
    }

    /// Keeps `name`'s address until `until` ([`NAMES_MAX`] names at most).
    pub fn keep(&mut self, name: &[u8], addr: Option<[u8; 4]>, until: u64) {
        crate::dns::keep(&mut self.names, name, addr, until, NAMES_MAX);
    }

    /// The links the host carries, by id: open, or asked for. One that waits, or whose ask the host has not taken, is
    /// none of them. After a load the host has none of these ([`Failure::Gone`]).
    #[must_use]
    pub fn carried(&self) -> Vec<u32> {
        let untaken = |id| {
            let mut asks = self.asks.iter().filter(|a| a.id() == id);
            asks.any(|a| matches!(a, Ask::Open { .. } | Ask::Datagram { .. }))
        };
        let links = self.links.iter().filter(|l| l.state != State::Waiting);
        links.map(|l| l.id).filter(|&id| !untaken(id)).collect()
    }

    /// Writes the relay's line of the report.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "relay: links={} open={} (now {}) refused={} failed={} limits={}  octets up={} down={}",
            self.n_links,
            self.n_open,
            self.links.len(),
            self.n_refused,
            self.n_failed,
            self.n_limits,
            self.n_up,
            self.n_down
        )
    }
}

/// [`Link::turn`]'s most: from there it goes back by a pair.
pub const TURN_MAX: u8 = 7;

impl Link {
    /// Octets went, from the far end or from the phone: a web link counts the turns.
    fn spoke(&mut self, far: bool) {
        if WEB_PORTS.contains(&self.port) && (self.turn % 2 == 1) != far {
            self.turn = if self.turn == TURN_MAX {
                TURN_MAX - 1
            } else {
                self.turn + 1
            };
        }
    }

    /// Whether it is a web link whose site has answered the phone, and nothing went since. On `https://`'s port the far
    /// end's first two turns are the TLS handshake's (RFC 2246 §7.3), its third the answer: a phone computes for many
    /// seconds between them. A resumed session's shorter handshake counts as unanswered.
    fn answered(&self) -> bool {
        let turns = if self.port == tunnel::PORT { 5 } else { 1 };
        self.kind != Kind::Udp
            && self.state == State::Open
            && WEB_PORTS.contains(&self.port)
            && self.turn % 2 == 1
            && self.turn >= turns
            && self.down_q.is_empty()
    }

    /// Its connection's ends in the operator's TCP: the phone's address and port, then the far ones, or the proxy's
    /// for a tunnel.
    fn ends(&self) -> LinkEnds {
        let (addr, port) = match self.kind {
            Kind::Tunnel => (GATEWAY, PORT_PROXY),
            Kind::Tcp | Kind::Udp => (self.addr, self.port),
        };
        (self.phone, self.phone_port, addr, port)
    }
}

/// A link's ends ([`Link::ends`]).
type LinkEnds = ([u8; 4], u16, [u8; 4], u16);

/// Whether slot `i` of the operator's TCP still holds the connection between `ends`.
fn conn_is(tcp: &tcp::Tcp4, i: usize, (phone, phone_port, addr, port): LinkEnds) -> bool {
    tcp.conns.get(i).is_some_and(|c| {
        c.state != tcp::State::Closed
            && c.remote == phone
            && c.rport == phone_port
            && c.local == addr
            && c.lport == port
    })
}

/// What the note of a link asked for ends with when it waits.
const WAITS: &str = "; it waits, every link is in use";

// The notes below write these limits as "10 minutes" and "60 s".
const _: () = assert!(LIFE_MS == 10 * 60_000 && IDLE_MS == 60_000);

/// How a link ends.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum End {
    /// The host failed it: reset the phone, or answer its CONNECT (the host already knows).
    Failed(Failure),
    /// A gateway limit: reset the phone, or answer its CONNECT, and ask the host to close.
    Limit(&'static str),
    /// Another connection has its place ([`Relay::spare`]): reset the phone, and ask the host to close.
    Spare,
    /// The connection ended (the phone reset it, retransmission gave up, or both sides closed): ask the host to close
    /// unless both sides did.
    Gone,
}

impl Network {
    /// A TCP segment for an outside address, with the relay on.
    pub(crate) fn relay_tcp(&mut self, now: u64, p: &[u8], ip: &wire::Ipv4<'_>) {
        let Some(t) = wire::parse_tcp(ip) else {
            self.n_bad = self.n_bad.wrapping_add(1);
            return;
        };
        let Some(r) = self.relay.as_deref_mut() else {
            return;
        };
        let at = r.links.iter().position(|l| {
            l.kind == Kind::Tcp
                && l.phone == ip.src
                && l.phone_port == t.src_port
                && l.addr == ip.dst
                && l.port == t.dst_port
        });
        let syn = t.flags & (wire::flag::SYN | wire::flag::ACK | wire::flag::RST) == wire::flag::SYN;
        if at.is_none() && syn && refusal(ip.dst, t.dst_port, Proto::Tcp).is_none() {
            self.relay_room(now);
        }
        let Some(r) = self.relay.as_deref_mut() else {
            return;
        };
        let mut out = Vec::new();
        let mut id = self.ip_id;
        let mut say: Option<String> = None;
        match at {
            // a repeated SYN while the host opens, or before it is asked: wait
            Some(k) if r.links[k].state != State::Open => {}
            Some(k) => {
                if self.tcp.input(now, ip, &t, |_| false, &mut id, &mut out).is_some() && !t.data.is_empty() {
                    r.links[k].last = now;
                }
            }
            None => {
                let full = r.full();
                if !syn {
                    // no link (closed, or from before a load): reset, as the operator's TCP does
                    self.tcp.reset(ip, &t, &mut id, &mut out);
                } else if let Some(why) = refusal(ip.dst, t.dst_port, Proto::Tcp).or_else(|| {
                    (full && (r.crowded() || !WEB_PORTS.contains(&t.dst_port)))
                        .then_some("the relay's links are all in use")
                }) {
                    r.n_refused = r.n_refused.wrapping_add(1);
                    self.tcp.reset(ip, &t, &mut id, &mut out);
                    say = Some(alloc::format!(
                        "the relay: TCP to {}:{} not relayed: {why}",
                        Ipv4Addr::from(ip.dst),
                        t.dst_port
                    ));
                } else {
                    let lid = r.id();
                    r.n_links = r.n_links.wrapping_add(1);
                    r.links.push(Link {
                        id: lid,
                        kind: Kind::Tcp,
                        state: State::Waiting,
                        phone: ip.src,
                        phone_port: t.src_port,
                        addr: ip.dst,
                        port: t.dst_port,
                        syn: p[..p.len().min(SYN_MAX)].to_vec(),
                        since: now,
                        last: now,
                        ..Link::default()
                    });
                    say = Some(alloc::format!(
                        "the relay: TCP link {lid} to {}:{} asked for (the phone's port {}){}",
                        Ipv4Addr::from(ip.dst),
                        t.dst_port,
                        t.src_port,
                        if full { WAITS } else { "" }
                    ));
                }
            }
        }
        self.ip_id = id;
        if let Some(s) = say {
            self.note(format_args!("{s}"));
        }
        self.emit_all(out);
        self.links_start(now);
        self.poll(now);
    }

    /// A UDP datagram for an outside address, with the relay on.
    pub(crate) fn relay_udp(&mut self, now: u64, p: &[u8], ip: &wire::Ipv4<'_>) {
        let Some(u) = wire::parse_udp(ip) else {
            self.n_bad = self.n_bad.wrapping_add(1);
            return;
        };
        let Some(r) = self.relay.as_deref_mut() else {
            return;
        };
        let at = r.links.iter().position(|l| {
            l.kind == Kind::Udp
                && l.phone == ip.src
                && l.phone_port == u.src_port
                && l.addr == ip.dst
                && l.port == u.dst_port
        });
        if at.is_none() && refusal(ip.dst, u.dst_port, Proto::Udp).is_none() {
            self.relay_room(now);
        }
        let Some(r) = self.relay.as_deref_mut() else {
            return;
        };
        let k = match at {
            Some(k) => k,
            None => {
                if let Some(why) = refusal(ip.dst, u.dst_port, Proto::Udp)
                    .or_else(|| r.full().then_some("the relay's links are all in use"))
                {
                    r.n_refused = r.n_refused.wrapping_add(1);
                    self.note(format_args!(
                        "the relay: UDP to {}:{} not relayed: {why}",
                        Ipv4Addr::from(ip.dst),
                        u.dst_port
                    ));
                    // communication administratively prohibited (RFC 1812 §5.2.7.1)
                    self.unreachable(p, ip, 13);
                    return;
                }
                let lid = r.id();
                r.n_links = r.n_links.wrapping_add(1);
                r.n_open = r.n_open.wrapping_add(1);
                r.links.push(Link {
                    id: lid,
                    kind: Kind::Udp,
                    state: State::Open,
                    phone: ip.src,
                    phone_port: u.src_port,
                    addr: ip.dst,
                    port: u.dst_port,
                    since: now,
                    last: now,
                    ..Link::default()
                });
                let k = r.links.len() - 1;
                self.note(format_args!(
                    "the relay: UDP flow {lid} to {}:{} (the phone's port {})",
                    Ipv4Addr::from(ip.dst),
                    u.dst_port,
                    u.src_port
                ));
                k
            }
        };
        let Some(r) = self.relay.as_deref_mut() else {
            return;
        };
        let n = u.data.len().min(DATAGRAM_MAX);
        let l = &mut r.links[k];
        if l.up + n as u64 > OCTETS_MAX {
            let lid = l.id;
            self.relay_end(lid, End::Limit("past its octets"));
            return;
        }
        l.up += n as u64;
        l.last = now;
        let a = Ask::Datagram {
            id: l.id,
            addr: l.addr,
            port: l.port,
            data: u.data[..n].to_vec(),
        };
        r.n_up = r.n_up.wrapping_add(n as u64);
        r.ask(a);
    }

    /// Applies the host's relay answer `a` at `now`; false when it fits no link (none has its id, as after a close or
    /// a load, or that link's kind or state does not take it).
    pub fn relay_answer(&mut self, now: u64, a: &Answer) -> bool {
        let Some(r) = self.relay.as_deref_mut() else {
            return false;
        };
        let Some(k) = r.links.iter().position(|l| l.id == a.id()) else {
            return false;
        };
        let lid = r.links[k].id;
        let mut out = Vec::new();
        let mut id = self.ip_id;
        let mut say: Option<String> = None;
        let mut end: Option<End> = None;
        if r.links[k].state == State::Waiting {
            return false;
        }
        match a {
            Answer::Opened { .. } => {
                let l = &mut r.links[k];
                if l.state != State::Opening || l.kind == Kind::Udp {
                    return false;
                }
                let tunnel = l.kind == Kind::Tunnel;
                let syn = core::mem::take(&mut l.syn);
                let opened = if tunnel {
                    let i = usize::from(l.conn);
                    let still = conn_is(&self.tcp, i, l.ends()) && self.tcp.conns[i].writable();
                    still.then(|| {
                        self.tcp.conns[i].send.extend_from_slice(tunnel::ESTABLISHED);
                        i
                    })
                } else {
                    match wire::parse_ipv4(&syn) {
                        Ok(ip) => match wire::parse_tcp(&ip) {
                            Some(t) => self.tcp.input(now, &ip, &t, |_| true, &mut id, &mut out),
                            None => None,
                        },
                        Err(_) => None,
                    }
                };
                match opened {
                    Some(i) => {
                        l.state = State::Open;
                        l.conn = i as u8;
                        l.last = now;
                        r.n_open = r.n_open.wrapping_add(1);
                        say = Some(alloc::format!(
                            "the relay: link {lid} open{}",
                            if tunnel { ", the CONNECT answered 200" } else { "" }
                        ));
                    }
                    None => {
                        // the phone left its CONNECT, or the operator's TCP is full and `input` reset the phone; tell
                        // the host
                        r.links.remove(k);
                        r.n_failed = r.n_failed.wrapping_add(1);
                        r.ask(Ask::Close { id: lid });
                        say = Some(alloc::format!(
                            "the relay: link {lid} {}",
                            if tunnel {
                                "closed: the phone had gone"
                            } else {
                                "reset: the operator's TCP is full"
                            }
                        ));
                    }
                }
            }
            Answer::Failed { why, detail, .. } => {
                r.n_failed = r.n_failed.wrapping_add(1);
                let detail = String::from_utf8_lossy(&detail[..detail.len().min(200)]).into_owned();
                say = Some(alloc::format!("the relay: link {lid} {}: {detail}", why.name()));
                end = Some(End::Failed(*why));
            }
            Answer::Data { data, .. } => {
                let l = &mut r.links[k];
                if l.kind == Kind::Udp || l.state != State::Open || l.far_closed {
                    return false;
                }
                if l.down + data.len() as u64 > OCTETS_MAX || l.down_q.len() + data.len() > DOWN_MAX {
                    end = Some(End::Limit("past its octets"));
                } else {
                    l.down += data.len() as u64;
                    l.last = now;
                    l.spoke(true);
                    l.down_q.extend_from_slice(data);
                    r.n_down = r.n_down.wrapping_add(data.len() as u64);
                }
            }
            Answer::Closed { .. } => {
                let l = &mut r.links[k];
                l.far_closed = true;
                l.last = now;
            }
            Answer::Datagram { data, .. } => {
                let l = &mut r.links[k];
                if l.kind != Kind::Udp {
                    return false;
                }
                let n = data.len().min(DATAGRAM_MAX);
                if l.down + n as u64 > OCTETS_MAX {
                    end = Some(End::Limit("past its octets"));
                } else {
                    l.down += n as u64;
                    l.last = now;
                    r.n_down = r.n_down.wrapping_add(n as u64);
                    let e = Ends {
                        src: l.addr,
                        dst: l.phone,
                        src_port: l.port,
                        dst_port: l.phone_port,
                    };
                    id = id.wrapping_add(1);
                    out.push(wire::udp_packet(&e, id, &data[..n]));
                }
            }
        }
        self.ip_id = id;
        if let Some(s) = say {
            self.note(format_args!("{s}"));
        }
        self.emit_all(out);
        if let Some(e) = end {
            self.relay_end(lid, e);
        }
        // feed the connections and send what TCP has, an opened link's SYN-ACK included
        self.poll(now);
        true
    }

    /// Ends link `lid` the way `how` ([`End`]) says.
    fn relay_end(&mut self, lid: u32, how: End) {
        let Some(r) = self.relay.as_deref_mut() else {
            return;
        };
        let Some(k) = r.links.iter().position(|l| l.id == lid) else {
            return;
        };
        let l = r.links.remove(k);
        // the host knows nothing of a tunnel that waited
        let known = l.state != State::Waiting;
        match how {
            End::Failed(_) => {}
            End::Limit(_) => {
                r.n_limits = r.n_limits.wrapping_add(1);
                if known {
                    r.ask(Ask::Close { id: lid });
                }
            }
            End::Spare => r.ask(Ask::Close { id: lid }),
            End::Gone => {
                if known && !(l.phone_closed && l.far_closed) {
                    r.ask(Ask::Close { id: lid });
                }
            }
        }
        let mut out = Vec::new();
        let mut id = self.ip_id;
        let i = usize::from(l.conn);
        if l.kind == Kind::Tunnel && l.state != State::Open {
            match how {
                End::Failed(why) => self.tunnel_refused(&l, tunnel::status_of(why)),
                End::Limit(_) => {
                    let why = if known { Failure::Timeout } else { Failure::Limit };
                    self.tunnel_refused(&l, tunnel::status_of(why));
                }
                End::Gone | End::Spare => {
                    if conn_is(&self.tcp, i, l.ends()) {
                        self.tcp.conns[i].close();
                    }
                }
            }
        } else if l.kind != Kind::Udp && how != End::Gone {
            match l.state {
                State::Opening | State::Waiting => {
                    if let Ok(ip) = wire::parse_ipv4(&l.syn)
                        && let Some(t) = wire::parse_tcp(&ip)
                    {
                        self.tcp.reset(&ip, &t, &mut id, &mut out);
                    }
                }
                State::Open => {
                    if conn_is(&self.tcp, i, l.ends()) {
                        self.tcp.abort(i, &mut id, &mut out);
                    }
                }
            }
        }
        self.ip_id = id;
        match how {
            End::Limit(what) => self.note(format_args!(
                "the relay: link {lid} closed: {what} ({} octets up, {} down)",
                l.up, l.down
            )),
            End::Spare => self.note(format_args!(
                "the relay: link {lid} closed for another: idle since its answer ({} octets up, {} down)",
                l.up, l.down
            )),
            End::Gone => self.note(format_args!(
                "the relay: link {lid} closed ({} octets up, {} down)",
                l.up, l.down
            )),
            End::Failed(_) => {}
        }
        self.emit_all(out);
    }

    /// Reads the links of a snapshot whose network had the relay, on a network without it, and ends each as one the host
    /// has lost: its connection is reset, its CONNECT answered. What waits for a name's address asks for the name alone.
    pub fn relay_gone(&mut self, now: u64, v: &mut dyn Visitor) {
        let mut was = alloc::boxed::Box::<Relay>::default();
        was.visit(v);
        if !v.ok() {
            return;
        }
        let links: Vec<u32> = was.links.iter().map(|l| l.id).collect();
        self.relay = Some(was);
        for id in links {
            self.relay_end(id, End::Failed(Failure::Gone));
        }
        self.relay = None;
        self.lookups_gone(now);
        self.poll_tcp(now);
    }

    /// Runs the relay at `now`: the limits, the data both ways and the closes.
    pub(crate) fn relay_poll(&mut self, now: u64) {
        let ms = self.ticks_ms();
        let Some(n) = self.relay.as_ref().map(|r| r.links.len()) else {
            return;
        };
        let mut ends: Vec<(u32, End)> = Vec::new();
        for k in 0..n {
            let Some(r) = self.relay.as_deref_mut() else {
                return;
            };
            // copied out: the link changes below
            let Link {
                id: lid,
                kind,
                state,
                conn,
                since,
                last,
                up,
                phone_closed,
                ..
            } = r.links[k];
            let link_ends = r.links[k].ends();
            let i = usize::from(conn);
            if state != State::Open {
                // the phone left its CONNECT before the far end was open
                if kind == Kind::Tunnel && (!conn_is(&self.tcp, i, link_ends) || self.tcp.conns[i].peer_fin) {
                    ends.push((lid, End::Gone));
                    continue;
                }
                let (wait, what) = match state {
                    State::Waiting => (WAIT_MS, "no link came free in time"),
                    _ => (OPEN_WAIT_MS, "the host did not open it in time"),
                };
                if now.saturating_sub(since) >= wait * ms {
                    ends.push((lid, End::Limit(what)));
                }
                continue;
            }
            if now.saturating_sub(since) >= LIFE_MS * ms {
                ends.push((lid, End::Limit("its life is over (10 minutes)")));
                continue;
            }
            if now.saturating_sub(last) >= IDLE_MS * ms {
                ends.push((lid, End::Limit("idle (60 s)")));
                continue;
            }
            if kind == Kind::Udp {
                continue;
            }
            // gone, or both sides closed: the link ends now and the operator's TCP finishes the rest (the last ACK,
            // TIME-WAIT), which a phone that drops its context at once never answers
            if !conn_is(&self.tcp, i, link_ends)
                || matches!(
                    self.tcp.conns[i].state,
                    tcp::State::TimeWait | tcp::State::LastAck | tcp::State::Closing
                )
            {
                ends.push((lid, End::Gone));
                continue;
            }
            // the phone's octets to the host, its close after them
            let c = &mut self.tcp.conns[i];
            let recv = core::mem::take(&mut c.recv);
            let peer_fin = c.peer_fin;
            if !recv.is_empty() {
                if up + recv.len() as u64 > OCTETS_MAX {
                    ends.push((lid, End::Limit("past its octets")));
                    continue;
                }
                let lk = &mut r.links[k];
                lk.up += recv.len() as u64;
                lk.last = now;
                lk.spoke(false);
                r.n_up = r.n_up.wrapping_add(recv.len() as u64);
                for chunk in recv.chunks(CHUNK_MAX) {
                    r.ask(Ask::Send {
                        id: lid,
                        data: chunk.to_vec(),
                    });
                }
            }
            if peer_fin && !phone_closed {
                r.links[k].phone_closed = true;
                r.ask(Ask::Close { id: lid });
            }
            // the far end's octets into the connection as it has room, its close after them
            let c = &mut self.tcp.conns[i];
            let take = if c.writable() {
                FEED.saturating_sub(c.send.len()).min(r.links[k].down_q.len())
            } else {
                0
            };
            c.send.extend(r.links[k].down_q.drain(..take));
            if take > 0 {
                r.links[k].last = now;
            }
            if r.links[k].far_closed && r.links[k].down_q.is_empty() && c.writable() {
                c.close();
            }
        }
        for (lid, how) in ends {
            self.relay_end(lid, how);
        }
        self.links_start(now);
    }

    /// Closes a spare link when every link is in use, for a connection about to be asked for.
    fn relay_room(&mut self, now: u64) {
        let ms = self.ticks_ms();
        if let Some(r) = self.relay.as_deref()
            && r.full()
            && let Some((id, at)) = r.spare(&self.tcp, ms)
            && now >= at
        {
            self.relay_end(id, End::Spare);
        }
    }

    /// Asks the host to open the waiting links, oldest first, while it has one free or one can be spared.
    fn links_start(&mut self, now: u64) {
        while self
            .relay
            .as_deref()
            .is_some_and(|r| r.links.iter().any(|l| l.state == State::Waiting))
        {
            self.relay_room(now);
            let Some(r) = self.relay.as_deref_mut().filter(|r| !r.full()) else {
                return;
            };
            let Some(l) = r.links.iter_mut().find(|l| l.state == State::Waiting) else {
                return;
            };
            l.state = State::Opening;
            l.since = now;
            l.last = now;
            let (id, addr, port) = (l.id, l.addr, l.port);
            r.ask(Ask::Open { id, addr, port });
        }
    }

    /// Takes the relay's pending asks, oldest first.
    pub fn relay_take_asks(&mut self) -> Vec<Ask> {
        self.relay
            .as_deref_mut()
            .map(|r| core::mem::take(&mut r.asks))
            .unwrap_or_default()
    }

    /// The earliest tick a link's limit runs out.
    #[must_use]
    pub fn relay_next_due(&self) -> Option<u64> {
        let r = self.relay.as_deref()?;
        let ms = self.ticks_ms();
        let waits = r.links.iter().any(|l| l.state == State::Waiting);
        let spare = r.spare(&self.tcp, ms).filter(|_| waits).map(|(_, at)| at);
        r.links
            .iter()
            .map(|l| match l.state {
                State::Opening => l.since + OPEN_WAIT_MS * ms,
                State::Waiting => l.since + WAIT_MS * ms,
                State::Open => (l.last + IDLE_MS * ms).min(l.since + LIFE_MS * ms),
            })
            .chain(spare)
            .min()
    }

    /// Keeps a name's address from the host ([`crate::inet`]'s `Ask::Lookup`; `None`: no such name) for the DNS time
    /// to live.
    pub(crate) fn relay_keep(&mut self, now: u64, name: &[u8], addr: Option<[u8; 4]>) {
        let until = crate::dns::until(now, self.ticks_ms());
        if let Some(r) = self.relay.as_deref_mut() {
            r.keep(name, addr, until);
        }
    }
}
