// SPDX-License-Identifier: MPL-2.0

//! The operator's push-to-talk service for the 5140's client (Nokia's pre-standard push-to-talk over cellular, 3.17),
//! on the gateway ([`crate::GATEWAY`]): SIP on UDP [`PORT_SIP`], voice and talk control on UDP [`PORT_STP`].
//!
//! **The client** \[C:run, 3.17 on the emulated network\]:
//!
//! - Switched on (*Menu › Push to talk*), it sends `REGISTER sip:<domain>` with a session description named `logon`:
//!   its port for AMR 5.15 kbit/s, 160 ms a packet, and its own talk control (`RTP/POC`, `poc-rtpmode:STP`). It
//!   accepts only an answer with a session description, then subscribes to its registration (`SUBSCRIBE`,
//!   `Event: reg`).
//! - It joins a group it creates (*Add group*) with `INVITE sip:<name>&<creator>@<domain>` and a description named
//!   `group attachment`, and acknowledges the answer.
//! - With its key held, it asks for the floor (`40 00 05`, three times), then talks whether answered or not: a
//!   datagram every 160 ms with a two-octet header (`0x42` for the first five, `0x02` after; a sequence number from 1)
//!   and eight AMR frames, then `00 <seq> 02` three times. It plays bursts sent to it in the same form.
//!
//! **The service** \[S\] answers every request 200 OK, with its description for a registration or a session, and the
//! subscription with a `NOTIFY` of `application/reginfo+xml`. It leaves a talk request unanswered while the floor is
//! free (the client talks optimistically). Two test peers talk as the client does:
//!
//! - **the echo** (in every group, or `echo` one to one) plays each of the phone's bursts back [`ECHO_DELAY_MS`] after
//!   it ends;
//! - **the talker** (in every group, or `talker` one to one) talks [`TALKER_PACKETS`] packets [`TALKER_DELAY_MS`] after
//!   the phone joins or calls it.
//!
//! **Two phones** \[S\]: two sessions, each with its own network and service, joined by a host link (`--poc-link`)
//! that carries [`link`] frames; before the far hello, a service sends and takes nothing. Each service announces its
//! phone's groups (`J`, again at every hello) and leavings (`L`), and in a group with a far user sends the phone's
//! bursts (`S`, a `V` per packet, `E`). A far burst plays like the echo's, from [`FAR_DELAY_MS`] after its start;
//! while it is in the group, the phone's talk request is answered busy ([`FLOOR_BUSY`]) and its voice dropped until it
//! asks with the floor free. A far burst arriving while the phone talks is not played, and the test peers stay quiet
//! in a group with a far user. Groups only: a one-to-one call would need the service to call the phone, which 3.17
//! declines (`603`).
//!
//! **State** is the section `net.poc` ([`SECTION`]), registered only with `--net poc=on`. No host access and no
//! randomness: tags and branches come from a counter.

pub mod link;
pub mod sip;
mod state;

pub use state::{SECTION, STATE_VERSION};

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

/// The SIP port (RFC 3261 §19.1.2).
pub const PORT_SIP: u16 = 5060;
/// **\[S\]** The service's port for voice and talk control, named in its session description.
pub const PORT_STP: u16 = 6000;
/// **\[S\]** The service's domain, the operator's name in its zone ([`crate::dns::ZONE`]).
pub const DOMAIN: &str = "operator";
/// **\[S\]** The phone's user name, as the operator provisions it.
pub const USER: &str = "me";
/// The echo's user name.
pub const ECHO: &str = "echo";
/// The talker's user name.
pub const TALKER: &str = "talker";
/// Sessions at most (groups joined and calls to a peer).
pub const SESSIONS: usize = 8;
/// A burst's packets kept, at most (about a minute of talk).
pub const BURST_MAX: usize = 384;
/// A voice packet's octets at most; it also bounds the link's frames.
pub use ngfxe_emu_core::poc::PACKET_MAX;
/// A kept text's octets at most (a URI, a tag, a call id).
pub const TEXT_MAX: usize = 160;
/// Bursts waiting to be played, at most.
pub const PLAYS_MAX: usize = 4;
/// The time between two voice packets: the session's `ptime`.
pub const PTIME_MS: u64 = 160;
/// **\[S\]** The echo's wait after a burst ends.
pub const ECHO_DELAY_MS: u64 = 1000;
/// **\[S\]** The talker's wait after the phone joins a group or calls it.
pub const TALKER_DELAY_MS: u64 = 5000;
/// **\[S\]** The life of a registration or subscription when the phone names none, seconds.
pub const EXPIRES_S: u32 = 60 * 60;
/// **\[S\]** The talker's burst length in packets (3.2 s).
pub const TALKER_PACKETS: usize = 20;
/// The voice header's type for a burst's first [`FIRST_PACKETS`] packets.
pub const VOICE_FIRST: u8 = 0x42;
/// The voice header's type for the rest.
pub const VOICE: u8 = 0x02;
/// The packets a burst begins with [`VOICE_FIRST`].
pub const FIRST_PACKETS: usize = 5;
/// The first octet of a burst's end (`00 <seq> 02`).
pub const END: u8 = 0x00;
/// The third octet of a burst's end.
pub const END_CODE: u8 = 0x02;
/// How many times a burst's end is sent.
pub const END_COPIES: u8 = 3;
/// The talk request's first octet (`40 00 05`).
pub const REQUEST: u8 = 0x40;
/// The control heartbeat's first octet (`08 00 01`).
pub const HEARTBEAT: u8 = 0x08;
/// The talk request's code, the control datagram's third octet.
pub const TALK_CODE: u8 = 0x05;
/// The answer to a talk request while someone else has the floor (`40 <seq> 42`). 3.17's client then shows *Waiting*
/// in place of the talker's name while its key is held, asks again (`48 <seq> 05`) and flags its voice `0x08`
/// \[C:run\]. While a burst plays to it, the client shows *Queuing* at its key and may ask \[U\]; this answers it.
pub const FLOOR_BUSY: u8 = 0x42;
/// Far users kept, at most (group members on the link's far side).
pub const FAR_MAX: usize = 16;
/// Link frames waiting for the host, at most.
pub const LINK_OUT_MAX: usize = 64;
/// A far burst starts playing this long after its start frame: three packets, to absorb the link's jitter.
pub const FAR_DELAY_MS: u64 = 480;
/// A far burst ends when its next packet is this many packet times (8 s) late. Long enough for a far machine that
/// falls behind for a while, short enough that a lost end does not hold the floor.
pub const STALL_MAX: u8 = 50;

/// Who a session is with.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum Peer {
    /// A group: the phone and both test peers.
    #[default]
    Group,
    /// The echo, one to one.
    Echo,
    /// The talker, one to one.
    Talker,
    /// A far user over the link (only in a [`Play`]).
    Far,
}

impl Peer {
    /// Whether the echo plays the phone's bursts back in this session.
    #[must_use]
    pub const fn echoes(self) -> bool {
        matches!(self, Peer::Group | Peer::Echo)
    }
    /// Whether the talker talks in this session.
    #[must_use]
    pub const fn talks(self) -> bool {
        matches!(self, Peer::Group | Peer::Talker)
    }
}

/// The registered phone.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Phone {
    /// Its IP address.
    pub addr: [u8; 4],
    /// Its SIP port.
    pub sip_port: u16,
    /// Its voice port, from its registration's session description.
    pub media_port: u16,
    /// Its user name.
    pub user: Vec<u8>,
}

/// A dialogue: the registration's subscription, or a session.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Session {
    /// Who it is with.
    pub peer: Peer,
    /// The request URI the phone sent.
    pub uri: Vec<u8>,
    /// Its Call-ID.
    pub call_id: Vec<u8>,
    /// The phone's tag.
    pub remote_tag: Vec<u8>,
    /// The service's tag.
    pub local_tag: Vec<u8>,
    /// The phone's voice port in it.
    pub media_port: u16,
}

/// A burst going out to the phone.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Play {
    /// Who talks.
    pub peer: Peer,
    /// Its session's index.
    pub session: u8,
    /// The packets' AMR payloads.
    pub payloads: Vec<Vec<u8>>,
    /// The index of the next packet to send.
    pub next: u16,
    /// End datagrams still to send after the last packet.
    pub ends: u8,
    /// When the next datagram is due, machine ticks.
    pub due: u64,
    /// More packets may come: a far burst whose end has not arrived.
    pub open: bool,
    /// Packet times waited for the next packet.
    pub stall: u8,
}

/// A far user in a group.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Member {
    /// The group's address (`team&me@operator`).
    pub group: Vec<u8>,
    /// The user.
    pub user: Vec<u8>,
}

/// The push-to-talk service.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Service {
    /// The phone, when registered.
    pub phone: Option<Phone>,
    /// The registration's subscription.
    pub sub: Option<Session>,
    /// The CSeq of the last NOTIFY sent.
    pub notify_cseq: u32,
    /// The sessions.
    pub sessions: Vec<Session>,
    /// The session the phone talks in: the last it set up.
    pub current: Option<u8>,
    /// The phone's burst in progress, its packets as received.
    pub heard: Vec<Vec<u8>>,
    /// The bursts going out, the first playing.
    pub plays: VecDeque<Play>,
    /// The counter that numbers tags and branches.
    pub counter: u32,
    /// SIP datagrams received.
    pub n_sip: u32,
    /// SIP datagrams that did not parse.
    pub n_sip_bad: u32,
    /// Bursts heard from the phone.
    pub n_bursts: u32,
    /// Voice packets received.
    pub n_voice_in: u32,
    /// Voice packets sent.
    pub n_voice_out: u32,
    /// Talk requests received.
    pub n_requests: u32,
    /// Heartbeats received.
    pub n_heartbeats: u32,
    /// The far side's user, set by its hello; `Some` while the link is up.
    pub far_user: Option<Vec<u8>>,
    /// The far users in groups.
    pub far: Vec<Member>,
    /// The link's frames for the host, oldest first.
    pub link_out: VecDeque<Vec<u8>>,
    /// The phone's floor was refused: its voice is dropped until it asks again.
    pub denied: bool,
    /// The phone's current burst goes over the link.
    pub relaying: bool,
    /// Link frames received.
    pub n_frames_in: u32,
    /// Link frames sent.
    pub n_frames_out: u32,
    /// Talk requests refused.
    pub n_denied: u32,
}

/// A datagram from the service to the phone.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Out {
    /// The phone's address.
    pub dst: [u8; 4],
    /// The service's port.
    pub src_port: u16,
    /// The phone's port.
    pub dst_port: u16,
    /// The payload.
    pub data: Vec<u8>,
}

/// What a call into the service produced.
#[derive(Default, Debug)]
pub struct Done {
    /// Datagrams to send, in order.
    pub out: Vec<Out>,
    /// Notes for the host.
    pub notes: Vec<String>,
    /// Lines for the trace.
    pub lines: Vec<String>,
}

fn text(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    Vec::from(&b[..b.len().min(TEXT_MAX)])
}

fn show(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("?")
}

/// A group's address on the link: the session URI without `sip:` (`team&me@operator`).
fn group_of(uri: &[u8]) -> &[u8] {
    match uri.get(..4) {
        Some(s) if s.eq_ignore_ascii_case(b"sip:") => &uri[4..],
        _ => uri,
    }
}

/// The talker's test programme, one packet's payload: one AMR 5.15 kbit/s frame eight times, in the
/// bandwidth-efficient form the client sends (RFC 4867 §4.3: mode request 1, eight table-of-contents entries of mode 1,
/// eight 103-bit frames, zero-padded to 110 octets). The frame's bits come from a fixed-seed linear congruential
/// generator \[S\]: a steady sound, not a recording.
#[must_use]
pub fn programme() -> Vec<u8> {
    let mut frame = [false; 103];
    let mut x: u32 = 0x1234_5678;
    for b in &mut frame {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        *b = (x >> 16) & 1 == 1;
    }
    let mut bits: Vec<bool> = Vec::with_capacity(880);
    let put = |v: u32, n: u32, bits: &mut Vec<bool>| {
        for i in (0..n).rev() {
            bits.push((v >> i) & 1 == 1);
        }
    };
    put(1, 4, &mut bits); // CMR: mode 1
    for k in 0..8 {
        put(u32::from(k != 7), 1, &mut bits); // F: another frame follows
        put(1, 4, &mut bits); // FT: 5.15 kbit/s
        put(1, 1, &mut bits); // Q: good
    }
    for _ in 0..8 {
        bits.extend_from_slice(&frame);
    }
    let mut out = alloc::vec![0u8; bits.len().div_ceil(8)];
    for (i, b) in bits.iter().enumerate() {
        if *b {
            out[i / 8] |= 0x80 >> (i % 8);
        }
    }
    out
}

impl Service {
    fn tag(&mut self) -> String {
        self.counter = self.counter.wrapping_add(1);
        alloc::format!("poc{:x}", self.counter)
    }

    /// Queues a frame for the far side; before the far hello (no link) it is dropped.
    fn frame_out(&mut self, b: Vec<u8>, d: &mut Done) {
        if self.far_user.is_none() {
            return;
        }
        if self.link_out.len() >= LINK_OUT_MAX {
            d.lines
                .push(String::from("PoC  a link frame dropped: too many waiting"));
            return;
        }
        self.n_frames_out = self.n_frames_out.wrapping_add(1);
        self.link_out.push_back(b);
    }

    /// The phone's user name, for the link.
    fn user(&self) -> Vec<u8> {
        self.phone.as_ref().map(|p| p.user.clone()).unwrap_or_default()
    }

    /// Tells the far side that the phone joined (`J`) or left (`L`) session `i`, if it is a group.
    fn tell(&mut self, i: usize, joined: bool, d: &mut Done) {
        let Some(s) = self.sessions.get(i).filter(|s| s.peer == Peer::Group) else {
            return;
        };
        let g = Vec::from(group_of(&s.uri));
        let user = self.user();
        let f = if joined {
            link::Frame::Join { group: &g, user: &user }
        } else {
            link::Frame::Leave { group: &g, user: &user }
        };
        self.frame_out(f.encode(), d);
    }

    fn join(&mut self, i: usize, d: &mut Done) {
        self.tell(i, true, d);
    }

    fn leave(&mut self, i: usize, d: &mut Done) {
        self.tell(i, false, d);
    }

    /// Whether a far user is in the group of session `i`.
    fn far_session(&self, i: u8) -> bool {
        self.sessions.get(usize::from(i)).is_some_and(|s| {
            let g = group_of(&s.uri);
            s.peer == Peer::Group && self.far.iter().any(|m| m.group.eq_ignore_ascii_case(g))
        })
    }

    /// Takes the link's frames for the host, oldest first.
    pub fn take_frames(&mut self) -> Vec<Vec<u8>> {
        self.link_out.drain(..).collect()
    }

    /// Handles a [`link`] frame from the far side at tick `now`: its hello, its users' groups, its bursts.
    pub fn frame_in(&mut self, now: u64, ticks_ms: u64, frame: &[u8]) -> Done {
        let mut d = Done::default();
        self.n_frames_in = self.n_frames_in.wrapping_add(1);
        let Some(f) = link::Frame::decode(frame) else {
            d.lines
                .push(alloc::format!("PoC  a link frame of {} octets not read", frame.len()));
            return d;
        };
        match f {
            link::Frame::Hello { version, user } => {
                if version != link::VERSION {
                    d.lines.push(alloc::format!(
                        "PoC  the link's hello of version {version}: not read (this service's is {})",
                        link::VERSION
                    ));
                    return d;
                }
                self.far_user = Some(Vec::from(user));
                self.far.clear();
                d.notes.push(if user.is_empty() {
                    String::from("PoC: linked to a far service")
                } else {
                    alloc::format!("PoC: linked to {}'s service", show(user))
                });
                for i in 0..self.sessions.len() {
                    self.join(i, &mut d);
                }
            }
            link::Frame::Join { group, user } => {
                if self
                    .far
                    .iter()
                    .any(|m| m.group.eq_ignore_ascii_case(group) && m.user == user)
                {
                    return d;
                }
                if self.far.len() >= FAR_MAX {
                    d.lines.push(String::from("PoC  a far user's group dropped: too many"));
                    return d;
                }
                self.far.push(Member {
                    group: Vec::from(group),
                    user: Vec::from(user),
                });
                d.notes.push(alloc::format!(
                    "PoC: {} joined {} over the link",
                    show(user),
                    show(group)
                ));
            }
            link::Frame::Leave { group, user } => {
                let n = self.far.len();
                self.far
                    .retain(|m| !(m.group.eq_ignore_ascii_case(group) && m.user == user));
                if self.far.len() != n {
                    d.notes
                        .push(alloc::format!("PoC: {} left {} over the link", show(user), show(group)));
                }
            }
            link::Frame::Start { to, talker } => {
                let at = self
                    .sessions
                    .iter()
                    .position(|s| s.peer == Peer::Group && group_of(&s.uri).eq_ignore_ascii_case(to));
                let Some(i) = at else {
                    d.lines.push(alloc::format!(
                        "PoC  {} talks in {}, a group the phone is not in",
                        show(talker),
                        show(to)
                    ));
                    return d;
                };
                if self.relaying || !self.heard.is_empty() {
                    d.notes.push(alloc::format!(
                        "PoC: a burst from {} in {} came while the phone talked: not played",
                        show(talker),
                        show(to)
                    ));
                    return d;
                }
                d.notes.push(alloc::format!(
                    "PoC: {} talks in {} over the link",
                    show(talker),
                    show(to)
                ));
                self.queue(
                    Play {
                        peer: Peer::Far,
                        session: i as u8,
                        payloads: Vec::new(),
                        next: 0,
                        ends: END_COPIES,
                        due: now + FAR_DELAY_MS * ticks_ms,
                        open: true,
                        stall: 0,
                    },
                    ticks_ms,
                    &mut d,
                );
            }
            link::Frame::Voice { payload, .. } => {
                if let Some(p) = self.plays.back_mut()
                    && p.peer == Peer::Far
                    && p.open
                    && p.payloads.len() < BURST_MAX
                {
                    p.payloads.push(Vec::from(payload));
                }
            }
            link::Frame::End => {
                if let Some(p) = self.plays.back_mut()
                    && p.peer == Peer::Far
                {
                    p.open = false;
                }
            }
        }
        d
    }

    /// The earliest tick a burst has a packet due.
    #[must_use]
    pub fn next_due(&self) -> Option<u64> {
        self.plays.front().map(|p| p.due)
    }

    /// Handles a datagram from the phone at `src:sport` to the service's port `dport`, at tick `now` (`ticks_ms`
    /// ticks a millisecond).
    pub fn input(&mut self, now: u64, ticks_ms: u64, src: [u8; 4], sport: u16, dport: u16, data: &[u8]) -> Done {
        let mut d = Done::default();
        match dport {
            PORT_SIP => self.sip_in(now, ticks_ms, src, sport, data, &mut d),
            PORT_STP => self.stp_in(now, ticks_ms, (src, sport), data, &mut d),
            _ => {}
        }
        d
    }

    fn sip_in(&mut self, now: u64, ticks_ms: u64, src: [u8; 4], sport: u16, data: &[u8], d: &mut Done) {
        self.n_sip = self.n_sip.wrapping_add(1);
        let Some(m) = sip::parse(data) else {
            self.n_sip_bad = self.n_sip_bad.wrapping_add(1);
            d.lines
                .push(String::from("PoC  a datagram on the SIP port that is not SIP"));
            return;
        };
        if m.status != 0 {
            let (n, method) = m.cseq().unwrap_or((0, "?"));
            d.lines.push(alloc::format!("PoC  <- {} to {method} {n}", m.status));
            return;
        }
        d.lines.push(alloc::format!("PoC  <- {} {}", m.method, m.uri));
        let gw = crate::GATEWAY_TEXT;
        let tag = self.tag();
        let reply = |code: u16, reason: &str, extra: &str, body: &str| Out {
            dst: src,
            src_port: PORT_SIP,
            dst_port: sport,
            data: sip::response(&m, code, reason, &tag, extra, body),
        };
        match m.method {
            "REGISTER" => {
                let expires = m
                    .header("Contact")
                    .and_then(|c| sip::param(c, "expires"))
                    .or_else(|| m.header("Expires"))
                    .and_then(|e| e.parse::<u32>().ok())
                    .unwrap_or(EXPIRES_S);
                let user = m.header("From").and_then(sip::user_of).unwrap_or("?");
                if expires == 0 {
                    d.notes.push(alloc::format!("PoC: {user}@{DOMAIN} switched off"));
                    for i in 0..self.sessions.len() {
                        self.leave(i, d);
                    }
                    self.phone = None;
                    self.sub = None;
                    self.sessions.clear();
                    self.current = None;
                    self.plays.clear();
                    d.out.push(reply(200, "OK", "Expires: 0\r\n", ""));
                    return;
                }
                let media = sip::sdp_port(m.body).unwrap_or(0);
                self.phone = Some(Phone {
                    addr: src,
                    sip_port: sport,
                    media_port: media,
                    user: text(user),
                });
                let [a, b, c, e] = src;
                d.notes
                    .push(alloc::format!("PoC: {user}@{DOMAIN} registered from {a}.{b}.{c}.{e}"));
                let contact = m.header("Contact").unwrap_or("");
                let extra = alloc::format!("Contact: {contact};expires={expires}\r\nExpires: {expires}\r\n");
                let body = sip::sdp_answer(gw, PORT_STP, sip::sdp_name(m.body));
                d.out.push(reply(200, "OK", &extra, &body));
            }
            "SUBSCRIBE" => {
                let event = m.header("Event").unwrap_or("");
                let expires = m
                    .header("Expires")
                    .map_or_else(|| alloc::format!("{EXPIRES_S}"), String::from);
                let extra = alloc::format!("Contact: <sip:poc@{gw}>\r\nExpires: {expires}\r\n");
                d.out.push(reply(200, "OK", &extra, ""));
                if event.trim().eq_ignore_ascii_case("reg") {
                    let s = Session {
                        peer: Peer::Group,
                        uri: text(m.uri),
                        call_id: text(m.header("Call-ID").unwrap_or("")),
                        remote_tag: text(m.header("From").and_then(sip::tag_of).unwrap_or("")),
                        local_tag: text(&tag),
                        media_port: 0,
                    };
                    self.sub = Some(s);
                    self.notify(src, sport, d);
                }
            }
            "INVITE" => {
                let user = sip::user_of(m.uri).unwrap_or("");
                let peer = match user {
                    ECHO => Peer::Echo,
                    TALKER => Peer::Talker,
                    _ => Peer::Group,
                };
                let call_id = m.header("Call-ID").unwrap_or("");
                let media = sip::sdp_port(m.body).unwrap_or(0);
                let at = self.sessions.iter().position(|s| s.call_id == call_id.as_bytes());
                let i = match at {
                    Some(i) => i,
                    None if self.sessions.len() < SESSIONS => {
                        self.sessions.push(Session {
                            peer,
                            uri: text(m.uri),
                            call_id: text(call_id),
                            remote_tag: text(m.header("From").and_then(sip::tag_of).unwrap_or("")),
                            local_tag: text(&tag),
                            media_port: media,
                        });
                        let what = match peer {
                            Peer::Group | Peer::Far => "joined the group",
                            Peer::Echo => "called the echo,",
                            Peer::Talker => "called the talker,",
                        };
                        d.notes.push(alloc::format!("PoC: {what} {}", show(&text(m.uri))));
                        if peer.talks() {
                            self.talk(now, ticks_ms, self.sessions.len() - 1, d);
                        }
                        if peer == Peer::Group {
                            self.join(self.sessions.len() - 1, d);
                        }
                        self.sessions.len() - 1
                    }
                    None => {
                        d.out.push(reply(486, "Busy Here", "", ""));
                        return;
                    }
                };
                self.current = Some(i as u8);
                let local = String::from(show(&self.sessions[i].local_tag));
                let extra = alloc::format!("Contact: <sip:poc@{gw}>\r\n");
                let body = sip::sdp_answer(gw, PORT_STP, sip::sdp_name(m.body));
                d.out.push(Out {
                    dst: src,
                    src_port: PORT_SIP,
                    dst_port: sport,
                    data: sip::response(&m, 200, "OK", &local, &extra, &body),
                });
            }
            "ACK" => {}
            "BYE" => {
                let call_id = m.header("Call-ID").unwrap_or("").as_bytes();
                if let Some(i) = self.sessions.iter().position(|s| s.call_id == call_id) {
                    d.notes
                        .push(alloc::format!("PoC: left {}", show(&self.sessions[i].uri)));
                    self.leave(i, d);
                    self.sessions.remove(i);
                    self.plays.retain(|p| usize::from(p.session) != i);
                    for p in &mut self.plays {
                        if usize::from(p.session) > i {
                            p.session -= 1;
                        }
                    }
                    self.current = None;
                }
                d.out.push(reply(200, "OK", "", ""));
            }
            _ => d.out.push(reply(200, "OK", "", "")),
        }
    }

    /// Sends the registration's state to its subscription (RFC 3680): the phone's single contact, active.
    fn notify(&mut self, dst: [u8; 4], port: u16, d: &mut Done) {
        let (Some(s), Some(p)) = (&self.sub, &self.phone) else {
            return;
        };
        self.notify_cseq = self.notify_cseq.wrapping_add(1);
        let user = show(&p.user);
        let [a, b, c, e] = p.addr;
        let gw = crate::GATEWAY_TEXT;
        let body = alloc::format!(
            "<?xml version=\"1.0\"?>\r\n<reginfo xmlns=\"urn:ietf:params:xml:ns:reginfo\" version=\"{}\" state=\"full\">\r\n\
             <registration aor=\"sip:{user}@{DOMAIN}\" id=\"r1\" state=\"active\">\r\n\
             <contact id=\"c1\" state=\"active\" event=\"registered\">sip:{user}@{a}.{b}.{c}.{e}</contact>\r\n\
             </registration>\r\n</reginfo>\r\n",
            self.notify_cseq - 1
        );
        let mut o = alloc::format!(
            "NOTIFY sip:{user}@{a}.{b}.{c}.{e} SIP/2.0\r\nVia: SIP/2.0/UDP {gw}:{PORT_SIP};branch=z9hG4bKpoc{:x}\r\n\
             Max-Forwards: 70\r\nFrom: <sip:{user}@{DOMAIN}>;tag={}\r\nTo: <sip:{user}@{DOMAIN}>;tag={}\r\n\
             Call-ID: {}\r\nCSeq: {} NOTIFY\r\nContact: <sip:poc@{gw}>\r\nEvent: reg\r\n\
             Subscription-State: active;expires={EXPIRES_S}\r\nContent-Type: application/reginfo+xml\r\n",
            self.counter,
            show(&s.local_tag),
            show(&s.remote_tag),
            show(&s.call_id),
            self.notify_cseq
        );
        o.push_str(&alloc::format!("Content-Length: {}\r\n\r\n{body}", body.len()));
        d.out.push(Out {
            dst,
            src_port: PORT_SIP,
            dst_port: port,
            data: o.into_bytes(),
        });
    }

    /// Queues the talker's burst in session `i`, [`TALKER_DELAY_MS`] from `now`.
    fn talk(&mut self, now: u64, ticks_ms: u64, i: usize, d: &mut Done) {
        let p = programme();
        self.queue(
            Play {
                peer: Peer::Talker,
                session: i as u8,
                payloads: alloc::vec![p; TALKER_PACKETS],
                next: 0,
                ends: END_COPIES,
                due: now + TALKER_DELAY_MS * ticks_ms,
                open: false,
                stall: 0,
            },
            ticks_ms,
            d,
        );
    }

    fn queue(&mut self, p: Play, ticks_ms: u64, d: &mut Done) {
        if self.plays.len() >= PLAYS_MAX {
            d.lines.push(String::from("PoC  a burst dropped: too many waiting"));
            return;
        }
        // bursts play in turn: each waits for the one before to end
        let after = self.plays.back().map_or(p.due, |b| {
            let left = (b.payloads.len() as u64 - u64::from(b.next)) + u64::from(b.ends);
            b.due + left * PTIME_MS * ticks_ms
        });
        let mut p = p;
        p.due = p.due.max(after);
        self.plays.push_back(p);
    }

    fn stp_in(&mut self, now: u64, ticks_ms: u64, (src, sport): ([u8; 4], u16), data: &[u8], d: &mut Done) {
        match data {
            // a talk request, first (`40`) or again while waiting (`48`)
            &[flags, seq, TALK_CODE] if flags & REQUEST != 0 => {
                self.n_requests = self.n_requests.wrapping_add(1);
                // the floor: busy while a far burst is in the phone's group, else not answered
                let far = self
                    .plays
                    .iter()
                    .find(|p| p.peer == Peer::Far && Some(p.session) == self.current);
                if let Some(p) = far {
                    if !self.denied {
                        let uri = self
                            .sessions
                            .get(usize::from(p.session))
                            .map(|s| String::from(show(&s.uri)))
                            .unwrap_or_default();
                        d.notes
                            .push(alloc::format!("PoC: the floor is busy in {uri}: the phone waits"));
                    }
                    self.denied = true;
                    self.n_denied = self.n_denied.wrapping_add(1);
                    d.out.push(Out {
                        dst: src,
                        src_port: PORT_STP,
                        dst_port: sport,
                        data: alloc::vec![REQUEST, seq, FLOOR_BUSY],
                    });
                } else {
                    self.denied = false;
                }
            }
            [REQUEST, ..] if data.len() == 3 => self.n_requests = self.n_requests.wrapping_add(1),
            [HEARTBEAT, ..] if data.len() == 3 => self.n_heartbeats = self.n_heartbeats.wrapping_add(1),
            [END, ..] if data.len() == 3 => {
                if self.relaying {
                    self.relaying = false;
                    self.frame_out(link::Frame::End.encode(), d);
                }
                if self.heard.is_empty() {
                    return; // a repeated end
                }
                self.n_bursts = self.n_bursts.wrapping_add(1);
                let heard = core::mem::take(&mut self.heard);
                let uri = self
                    .current
                    .and_then(|i| self.sessions.get(usize::from(i)))
                    .map(|s| String::from(show(&s.uri)))
                    .unwrap_or_default();
                d.notes.push(alloc::format!(
                    "PoC: a burst from the phone in {uri}: {} packets",
                    heard.len()
                ));
                let Some(i) = self.current else {
                    return;
                };
                if !self.sessions.get(usize::from(i)).is_some_and(|s| s.peer.echoes()) || self.far_session(i) {
                    return;
                }
                let payloads = heard.into_iter().map(|p| Vec::from(&p[2..])).collect();
                self.queue(
                    Play {
                        peer: Peer::Echo,
                        session: i,
                        payloads,
                        next: 0,
                        ends: END_COPIES,
                        due: now + ECHO_DELAY_MS * ticks_ms,
                        open: false,
                        stall: 0,
                    },
                    ticks_ms,
                    d,
                );
            }
            _ if data.len() > 3 => {
                self.n_voice_in = self.n_voice_in.wrapping_add(1);
                if self.denied {
                    return;
                }
                if self.heard.len() < BURST_MAX && data.len() <= PACKET_MAX {
                    self.heard.push(Vec::from(data));
                }
                if let Some(i) = self.current.filter(|&i| self.far_session(i)) {
                    if !self.relaying {
                        self.relaying = true;
                        let g = self
                            .sessions
                            .get(usize::from(i))
                            .map(|s| Vec::from(group_of(&s.uri)))
                            .unwrap_or_default();
                        let user = self.user();
                        let b = link::Frame::Start { to: &g, talker: &user }.encode();
                        self.frame_out(b, d);
                    }
                    let b = link::Frame::Voice {
                        seq: data[1],
                        payload: &data[2..],
                    }
                    .encode();
                    self.frame_out(b, d);
                }
            }
            _ => d.lines.push(alloc::format!(
                "PoC  a control datagram of {} octets not read",
                data.len()
            )),
        }
    }

    /// Sends what is due at `now`.
    pub fn poll(&mut self, now: u64, ticks_ms: u64) -> Done {
        let mut d = Done::default();
        while let Some(p) = self.plays.front() {
            if p.due > now {
                break;
            }
            // test peers stay quiet in a group with a far user
            if p.next == 0 && p.peer != Peer::Far && self.far_session(p.session) {
                self.plays.pop_front();
                d.lines.push(String::from(
                    "PoC  a test peer's burst not played: a far user is in the group",
                ));
                continue;
            }
            let Some(p) = self.plays.front_mut() else {
                break;
            };
            let Some(phone) = &self.phone else {
                self.plays.clear();
                break;
            };
            let Some(s) = self.sessions.get(usize::from(p.session)) else {
                self.plays.pop_front();
                continue;
            };
            let dst = phone.addr;
            let port = if s.media_port != 0 {
                s.media_port
            } else {
                phone.media_port
            };
            let n = usize::from(p.next);
            let seq = (n as u8).wrapping_add(1);
            // a far burst's next packet is late: wait a packet time, up to `STALL_MAX` times
            if n >= p.payloads.len() && p.open {
                if p.stall < STALL_MAX {
                    p.stall += 1;
                    p.due += PTIME_MS * ticks_ms;
                    break;
                }
                p.open = false;
                d.lines
                    .push(String::from("PoC  a far burst ended: its packets stopped coming"));
            }
            let data = if n < p.payloads.len() {
                let mut v = alloc::vec![if n < FIRST_PACKETS { VOICE_FIRST } else { VOICE }, seq];
                v.extend_from_slice(&p.payloads[n]);
                p.next += 1;
                p.stall = 0;
                self.n_voice_out = self.n_voice_out.wrapping_add(1);
                if n == 0 {
                    match p.peer {
                        Peer::Far => d
                            .notes
                            .push(alloc::format!("PoC: the far burst plays in {}", show(&s.uri))),
                        peer => {
                            let who = if peer == Peer::Echo {
                                "the echo plays"
                            } else {
                                "the talker talks"
                            };
                            d.notes.push(alloc::format!(
                                "PoC: {who} in {}: {} packets",
                                show(&s.uri),
                                p.payloads.len()
                            ));
                        }
                    }
                }
                v
            } else {
                p.ends -= 1;
                alloc::vec![END, seq, END_CODE]
            };
            d.out.push(Out {
                dst,
                src_port: PORT_STP,
                dst_port: port,
                data,
            });
            if p.next as usize >= p.payloads.len() && p.ends == 0 && !p.open {
                if p.peer == Peer::Far {
                    self.denied = false;
                }
                self.plays.pop_front();
            } else {
                p.due += PTIME_MS * ticks_ms;
            }
        }
        d
    }
}

#[cfg(test)]
mod tests;
