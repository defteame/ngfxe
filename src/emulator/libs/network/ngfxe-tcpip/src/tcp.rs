// SPDX-License-Identifier: MPL-2.0

//! One host's side of TCP (RFC 9293): the operator's towards a handset, a PC's towards the phone on its line. A
//! connection's state is plain data; the operator's network keeps it in the `net.ip` section, so a snapshot taken
//! mid-transfer resumes exactly (`smoltcp`'s socket state cannot be saved or restored).
//!
//! **Behaviour** (\[S\] where RFC 9293 leaves it to the implementation):
//!
//! - A SYN to a listening port opens a connection. A SYN to any other port, or a segment with no connection, gets a
//!   reset.
//! - [`Tcp4::connect`] opens one from this side. Two hosts that open the same connection to each other at once
//!   (RFC 9293 §3.5, figure 7) do not meet here: a SYN without an ACK to a connection being opened is passed over.
//! - Data is taken in order only: an out-of-order segment is acknowledged and dropped.
//! - The sender keeps at most [`FLIGHT`] segments in flight for each timeslot the handset receives on ([`Tcp4::over`]),
//!   within the handset's window (GPRS is slow, and data queued in SNDCP counts against the timeout). Past the first
//!   [`FLIGHT`] only a full segment goes, or the last of the data: a small rest of the window waits until it has grown
//!   (RFC 9293 §3.8.6.2.1). The timeout follows RFC 6298's estimator with Karn's rule, its first
//!   sample the handshake's (the SYN-ACK to the handset's ACK of it); when it runs out, the sender goes back to the
//!   first unacknowledged octet (go-back-N) and doubles it, and nothing sent again is timed.
//! - Initial sequence numbers come from a counter (determinism). No urgent data, window scaling, timestamps or SACK.
//!
//! **Sequence space**: `[snd_una, snd_una + send.len())` is unacknowledged application data; a FIN queued by
//! [`Conn::close`] takes the next number. `snd_nxt` is how far data has been sent.

use alloc::vec::Vec;

use crate::wire::{self, Ends, Ipv4, Tcp, flag};

/// Connections at once \[S\].
pub const CONNS: usize = 8;
/// The MSS this side announces \[S\]: Ethernet-sized; SNDCP segments it.
pub const MSS_IN: u16 = 1460;
/// The largest segment this side sends \[S\].
pub const SEG_MAX: usize = 1400;
/// Segments in flight at most for each timeslot \[S\]. A handset's acknowledgement comes some 0.2 s after a segment: at
/// CS-4 one timeslot takes longer than that for the next segment (0.6 s), four are through with it before (0.15 s).
pub const FLIGHT: usize = 2;
/// The window this side announces \[S\].
pub const WINDOW: u16 = 8192;
/// Most a connection holds unread \[S\]: a request head plus the largest body the operator's gateway takes, such as a
/// multimedia message sent through the proxy (6220: 8.6 KB, 3220: 30.6 KB \[C:run\]). The announced window stays
/// [`WINDOW`].
pub const RECV_MAX: usize = 300 * 1024;
/// Initial retransmission timeout \[S\]; RFC 6298 §2.1 says 1 s, but a queued GPRS round trip is longer: the 6220
/// 04.08 in LLE mode acknowledges a page's first segment 3.06 to 3.29 s after it went, its handshakes coming back in
/// 0.5 to 1.0 s \[C:run\]. Kept only while no round trip has been timed: the handshake's sets it (§2.2).
pub const RTO_INIT_MS: u64 = 4_000;
/// Minimum retransmission timeout \[S\]: the initial one, so that a round trip timed short (a handshake's few octets)
/// never sets a timeout below a page's first ACK (RFC 6298 §2.4 asks 1 s at least).
pub const RTO_MIN_MS: u64 = RTO_INIT_MS;
/// Maximum retransmission timeout (RFC 6298 §2.5 allows 60 s).
pub const RTO_MAX_MS: u64 = 60_000;
/// Timeouts in a row before the connection is reset \[S\].
pub const RETRIES: u8 = 8;
/// TIME-WAIT's length: 2 MSL with a short MSL, as nothing else lives in this network \[S\].
pub const TIME_WAIT_MS: u64 = 2_000;

/// A connection's state (RFC 9293 §3.3.2; LISTEN is the port table, CLOSED a free slot).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum State {
    /// A free slot.
    #[default]
    Closed = 0,
    /// SYN-RECEIVED: the SYN-ACK sent.
    SynRcvd = 1,
    /// ESTABLISHED.
    Established = 2,
    /// CLOSE-WAIT: the handset closed; this side still sends.
    CloseWait = 3,
    /// LAST-ACK: both closed, this side's FIN unacknowledged.
    LastAck = 4,
    /// FIN-WAIT-1: this side closed first, its FIN unacknowledged.
    FinWait1 = 5,
    /// FIN-WAIT-2: its FIN acknowledged, the handset's to come.
    FinWait2 = 6,
    /// CLOSING: both FINs crossed.
    Closing = 7,
    /// TIME-WAIT.
    TimeWait = 8,
    /// SYN-SENT: this side opened, its SYN unanswered.
    SynSent = 9,
}

impl State {
    /// The state a saved value names.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<State> {
        Some(match v {
            0 => State::Closed,
            1 => State::SynRcvd,
            2 => State::Established,
            3 => State::CloseWait,
            4 => State::LastAck,
            5 => State::FinWait1,
            6 => State::FinWait2,
            7 => State::Closing,
            8 => State::TimeWait,
            9 => State::SynSent,
            _ => return None,
        })
    }

    /// Whether data from the handset is still taken.
    const fn receives(self) -> bool {
        matches!(self, State::Established | State::FinWait1 | State::FinWait2)
    }
}

/// One connection.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Conn {
    /// Its state.
    pub state: State,
    /// This side's address.
    pub local: [u8; 4],
    /// This side's port.
    pub lport: u16,
    /// The handset's address.
    pub remote: [u8; 4],
    /// The handset's port.
    pub rport: u16,
    /// This side's initial sequence number.
    pub iss: u32,
    /// The first unacknowledged sequence number.
    pub snd_una: u32,
    /// The next sequence number to send.
    pub snd_nxt: u32,
    /// The handset's window.
    pub snd_wnd: u16,
    /// The handset's MSS (536 if it sent none, RFC 9293 §3.7.1).
    pub mss: u16,
    /// The next sequence number expected from the handset.
    pub rcv_nxt: u32,
    /// Data from `snd_una` on, unacknowledged or unsent.
    pub send: Vec<u8>,
    /// The application closed: a FIN follows `send`.
    pub fin_queued: bool,
    /// An acknowledgement is owed.
    pub ack_due: bool,
    /// The retransmission timer's expiry, ticks (0: stopped).
    pub rto_at: u64,
    /// The retransmission timeout, ticks.
    pub rto: u64,
    /// Timeouts in a row.
    pub retries: u8,
    /// The sequence number whose acknowledgement ends the round trip being timed …
    pub rtt_seq: u32,
    /// … sent at this tick (0: none timed; `rtt_seq` is then where timing may start again, past all sent before a
    /// timeout).
    pub rtt_at: u64,
    /// The smoothed round-trip time, ticks (0: no sample).
    pub srtt: u64,
    /// Its variation, ticks.
    pub rttvar: u64,
    /// Data from the handset the application has not read.
    pub recv: Vec<u8>,
    /// The handset closed its side.
    pub peer_fin: bool,
    /// When TIME-WAIT ends, ticks.
    pub until: u64,
}

impl Conn {
    /// Queues this side's FIN after what the application wrote.
    pub fn close(&mut self) {
        self.fin_queued = true;
    }

    /// Whether the application can still write.
    #[must_use]
    pub fn writable(&self) -> bool {
        !self.fin_queued && matches!(self.state, State::Established | State::CloseWait)
    }

    fn ends(&self) -> Ends {
        Ends {
            src: self.local,
            dst: self.remote,
            src_port: self.lport,
            dst_port: self.rport,
        }
    }

    /// The FIN's sequence number.
    fn fin_seq(&self) -> u32 {
        self.snd_una.wrapping_add(self.send.len() as u32)
    }

    /// Data octets sent and not acknowledged.
    fn in_flight(&self) -> usize {
        (self.snd_nxt.wrapping_sub(self.snd_una) as usize).min(self.send.len())
    }

    /// Data octets not sent yet.
    fn unsent(&self) -> usize {
        self.send.len() - self.in_flight()
    }

    /// Whether the FIN has been sent (and not rewound by a timeout).
    fn fin_sent(&self) -> bool {
        self.fin_queued && self.snd_nxt == self.fin_seq().wrapping_add(1)
    }

    /// Goes back to the first unacknowledged octet to send it again. Nothing sent so far is timed again (Karn's rule,
    /// RFC 6298 §3): timing starts again past the furthest sequence number sent.
    fn rewind(&mut self) {
        if self.snd_nxt.wrapping_sub(self.rtt_seq) < 0x8000_0000 {
            self.rtt_seq = self.snd_nxt;
        }
        self.rtt_at = 0;
        self.snd_nxt = self.snd_una;
        self.rto_at = 0;
    }

    /// Times the segment about to go from `snd_nxt` up to `end`, if no round trip is being timed and it was never sent
    /// before.
    fn time(&mut self, end: u32, now: u64) {
        if self.rtt_at == 0 && self.snd_nxt.wrapping_sub(self.rtt_seq) < 0x8000_0000 {
            self.rtt_seq = end;
            self.rtt_at = now;
        }
    }

    /// Takes the round trip that `ack` ends, if one is being timed: the first sample is the handshake's (RFC 6298 §2.2,
    /// then §2.3; never of a segment sent again, §3). The timeout stays within `min` and `max`.
    fn timed(&mut self, ack: u32, now: u64, min: u64, max: u64) {
        if self.rtt_at == 0 || ack.wrapping_sub(self.rtt_seq) >= 0x8000_0000 {
            return;
        }
        let r = now.saturating_sub(self.rtt_at).max(1);
        if self.srtt == 0 {
            self.srtt = r;
            self.rttvar = r / 2;
        } else {
            let d = self.srtt.abs_diff(r);
            self.rttvar = (3 * self.rttvar + d) / 4;
            self.srtt = (7 * self.srtt + r) / 8;
        }
        self.rto = (self.srtt + 4 * self.rttvar).clamp(min, max);
        self.rtt_at = 0;
    }

    /// The far end's answer to our SYN (RFC 9293 §3.10.7.3), its acknowledgement already found right.
    fn answered(&mut self, t: &Tcp<'_>, now: u64, min: u64, max: u64) {
        self.state = State::Established;
        self.snd_una = t.ack;
        self.snd_wnd = t.window;
        self.mss = t.mss.unwrap_or(536).max(64);
        self.rcv_nxt = t.seq.wrapping_add(1);
        self.timed(t.ack, now, min, max);
        self.retries = 0;
        self.rto_at = 0;
        self.ack_due = true;
    }

    /// A segment header without options, at `snd_nxt`, acknowledging `rcv_nxt`.
    fn seg(&self, flags: u8, window: u16) -> wire::SegHead {
        wire::SegHead {
            seq: self.snd_nxt,
            ack: self.rcv_nxt,
            flags,
            window,
            mss: None,
        }
    }

    /// The reset that ends the connection (RST with ACK, window 0) as packet `id`.
    fn rst(&self, id: u16) -> Vec<u8> {
        wire::tcp_packet(&self.ends(), id, self.seg(flag::RST | flag::ACK, 0), &[])
    }

    /// A bare ACK of what has come, as packet `id`.
    fn ack(&self, id: u16) -> Vec<u8> {
        wire::tcp_packet(&self.ends(), id, self.seg(flag::ACK, WINDOW), &[])
    }
}

/// The network's TCP side.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tcp4 {
    /// The connections.
    pub conns: [Conn; CONNS],
    /// The next initial sequence number.
    pub iss_next: u32,
    /// The machine's ticks per millisecond (a build fact).
    pub ticks_ms: u64,
    /// The timeslots the handset receives on now ([`Tcp4::over`]). Not saved: the caller names them before each call.
    slots: u8,
    /// Segments received.
    pub n_in: u32,
    /// Segments sent.
    pub n_out: u32,
    /// Resets sent.
    pub n_rst: u32,
    /// Retransmission timeouts.
    pub n_rto: u32,
    /// Connections opened.
    pub n_open: u32,
}

impl Tcp4 {
    /// A TCP side for a machine of `hz`.
    #[must_use]
    pub fn new(hz: u64) -> Tcp4 {
        Tcp4 {
            conns: Default::default(),
            iss_next: 0x0001_0000,
            ticks_ms: (hz / 1000).max(1),
            slots: 1,
            n_in: 0,
            n_out: 0,
            n_rst: 0,
            n_rto: 0,
            n_open: 0,
        }
    }

    const fn ms(&self, ms: u64) -> u64 {
        ms * self.ticks_ms
    }

    /// The handset receives on `slots` timeslots from now on (one where nothing is said): what is sent next keeps to
    /// [`FLIGHT`] segments in flight for each.
    pub fn over(&mut self, slots: u8) {
        self.slots = slots.max(1);
    }

    /// The octets its connections have for the handsets and have not sent yet.
    #[must_use]
    pub fn unsent(&self) -> usize {
        self.conns.iter().map(Conn::unsent).sum()
    }

    /// Whether one of the handsets' connections has brought more than `octets` and none brings any more: on each this
    /// side has sent all its data and its FIN. One both sides have closed counts for as long as it is kept
    /// ([`TIME_WAIT_MS`]): a handset often sends its last acknowledgement and its own FIN in one transfer.
    #[must_use]
    pub fn all_brought(&self, octets: u32) -> bool {
        let up = || self.conns.iter().filter(|c| c.state != State::Closed);
        let closed = |c: &Conn| c.fin_sent() || matches!(c.state, State::FinWait2 | State::TimeWait);
        up().all(closed) && up().any(|c| c.snd_nxt.wrapping_sub(c.iss) > octets)
    }

    /// The connection matching a segment's addresses and ports.
    fn find(&self, ip: &Ipv4<'_>, t: &Tcp<'_>) -> Option<usize> {
        self.conns.iter().position(|c| {
            c.state != State::Closed
                && c.remote == ip.src
                && c.rport == t.src_port
                && c.local == ip.dst
                && c.lport == t.dst_port
        })
    }

    /// Sends a reset for the handset's segment `t` when no connection takes it (RFC 9293 §3.10.7.1); none for a RST.
    pub fn reset(&mut self, ip: &Ipv4<'_>, t: &Tcp<'_>, id: &mut u16, out: &mut Vec<Vec<u8>>) {
        if t.flags & flag::RST != 0 {
            return;
        }
        let e = Ends {
            src: ip.dst,
            dst: ip.src,
            src_port: t.dst_port,
            dst_port: t.src_port,
        };
        *id = id.wrapping_add(1);
        let p = if t.flags & flag::ACK != 0 {
            wire::tcp_packet(
                &e,
                *id,
                wire::SegHead {
                    seq: t.ack,
                    ack: 0,
                    flags: flag::RST,
                    window: 0,
                    mss: None,
                },
                &[],
            )
        } else {
            let len = t.data.len() as u32 + u32::from(t.flags & flag::SYN != 0) + u32::from(t.flags & flag::FIN != 0);
            wire::tcp_packet(
                &e,
                *id,
                wire::SegHead {
                    seq: 0,
                    ack: t.seq.wrapping_add(len),
                    flags: flag::RST | flag::ACK,
                    window: 0,
                    mss: None,
                },
                &[],
            )
        };
        self.n_rst = self.n_rst.wrapping_add(1);
        out.push(p);
    }

    /// Aborts connection `i` (the relay's far end failed, or a limit was hit): RST with ACK at the next sequence
    /// number, and the slot freed.
    pub fn abort(&mut self, i: usize, id: &mut u16, out: &mut Vec<Vec<u8>>) {
        let Some(c) = self.conns.get_mut(i) else {
            return;
        };
        if c.state == State::Closed {
            return;
        }
        if !matches!(c.state, State::TimeWait | State::SynSent) {
            *id = id.wrapping_add(1);
            out.push(c.rst(*id));
            self.n_rst = self.n_rst.wrapping_add(1);
        }
        *c = Conn::default();
    }

    /// Opens a connection from `local`:`lport` to `remote`:`rport`; the SYN goes at the next [`Tcp4::poll`]. Its slot, or
    /// `None` when none is free. The connection is up once its state is [`State::Established`]; a slot that is
    /// [`State::Closed`] again was refused, or got no answer.
    pub fn connect(&mut self, local: [u8; 4], lport: u16, remote: [u8; 4], rport: u16) -> Option<usize> {
        let i = self.conns.iter().position(|c| c.state == State::Closed)?;
        let iss = self.iss_next;
        self.iss_next = self.iss_next.wrapping_add(0x0001_0000);
        self.conns[i] = Conn {
            state: State::SynSent,
            local,
            lport,
            remote,
            rport,
            iss,
            snd_una: iss,
            snd_nxt: iss,
            mss: 536,
            rto: self.ms(RTO_INIT_MS),
            rtt_seq: iss,
            ..Conn::default()
        };
        self.n_open = self.n_open.wrapping_add(1);
        Some(i)
    }

    /// Takes a segment from the handset (`listening(port)`: whether the operator serves the port). Returns its
    /// connection if it still exists, a new one included, so the network can attach its service.
    pub fn input(
        &mut self,
        now: u64,
        ip: &Ipv4<'_>,
        t: &Tcp<'_>,
        listening: impl Fn(u16) -> bool,
        id: &mut u16,
        out: &mut Vec<Vec<u8>>,
    ) -> Option<usize> {
        self.n_in = self.n_in.wrapping_add(1);
        let mut found = self.find(ip, t);
        if let Some(i) = found
            && self.conns[i].state == State::TimeWait
            && t.flags & (flag::SYN | flag::ACK) == flag::SYN
        {
            // a new SYN on the same ports in TIME-WAIT (RFC 9293 §3.10.7.4 allows it)
            self.conns[i] = Conn::default();
            found = None;
        }
        let Some(i) = found else {
            if t.flags & (flag::SYN | flag::ACK | flag::RST) == flag::SYN && listening(t.dst_port) {
                return self.open(ip, t, id, out);
            }
            self.reset(ip, t, id, out);
            return None;
        };
        let (rto_min, rto_max, tw) = (self.ms(RTO_MIN_MS), self.ms(RTO_MAX_MS), self.ms(TIME_WAIT_MS));
        if self.conns[i].state == State::SynSent {
            // RFC 9293 §3.10.7.3: only what acknowledges our SYN speaks of this connection
            let ours = t.flags & flag::ACK != 0 && t.ack == self.conns[i].iss.wrapping_add(1);
            if t.flags & flag::ACK != 0 && !ours {
                self.reset(ip, t, id, out);
            } else if ours && t.flags & flag::RST != 0 {
                self.conns[i] = Conn::default();
                return None;
            } else if ours && t.flags & flag::SYN != 0 {
                self.conns[i].answered(t, now, rto_min, rto_max);
            }
            return Some(i);
        }
        let c = &mut self.conns[i];
        if t.flags & flag::RST != 0 {
            *c = Conn::default();
            return None;
        }
        if t.flags & flag::SYN != 0 {
            // the handset's SYN again: the SYN-ACK was lost
            if c.state == State::SynRcvd {
                c.rewind();
            } else {
                c.ack_due = true;
            }
            return Some(i);
        }
        if t.flags & flag::ACK != 0 {
            let acked = t.ack.wrapping_sub(c.snd_una);
            let sent = c.snd_nxt.wrapping_sub(c.snd_una);
            if acked != 0 && acked <= sent {
                if c.state == State::SynRcvd {
                    c.state = State::Established;
                    c.snd_una = c.snd_una.wrapping_add(1);
                } else {
                    let fin_acked = c.fin_sent() && t.ack == c.snd_nxt;
                    let data = (acked as usize).min(c.send.len());
                    c.send.drain(..data);
                    c.snd_una = c.snd_una.wrapping_add(data as u32);
                    if fin_acked {
                        c.snd_una = c.snd_nxt;
                        c.fin_queued = false; // nothing more to send
                        c.state = match c.state {
                            State::FinWait1 => State::FinWait2,
                            State::Closing => {
                                c.until = now + tw;
                                State::TimeWait
                            }
                            State::LastAck => State::Closed,
                            s => s,
                        };
                    }
                }
                c.timed(t.ack, now, rto_min, rto_max);
                c.retries = 0;
                // all acknowledged, the timer stops (RFC 6298 §5.2); else it starts again at the timeout (§5.3)
                c.rto_at = if c.snd_nxt == c.snd_una { 0 } else { now + c.rto };
                if c.state == State::Closed {
                    *c = Conn::default();
                    return None;
                }
            }
            c.snd_wnd = t.window;
        }
        if c.state.receives() && (!t.data.is_empty() || t.flags & flag::FIN != 0) {
            if t.seq == c.rcv_nxt {
                let room = RECV_MAX.saturating_sub(c.recv.len());
                let take = t.data.len().min(room);
                c.recv.extend_from_slice(&t.data[..take]);
                c.rcv_nxt = c.rcv_nxt.wrapping_add(take as u32);
                if take == t.data.len() && t.flags & flag::FIN != 0 {
                    c.rcv_nxt = c.rcv_nxt.wrapping_add(1);
                    c.peer_fin = true;
                    c.state = match c.state {
                        State::Established => State::CloseWait,
                        State::FinWait1 => State::Closing,
                        State::FinWait2 => {
                            c.until = now + tw;
                            State::TimeWait
                        }
                        s => s,
                    };
                }
            }
            c.ack_due = true;
        } else if t.flags & flag::FIN != 0 {
            c.ack_due = true; // a repeated FIN: our ACK was lost
        }
        Some(i)
    }

    fn open(&mut self, ip: &Ipv4<'_>, t: &Tcp<'_>, id: &mut u16, out: &mut Vec<Vec<u8>>) -> Option<usize> {
        let Some(i) = self.conns.iter().position(|c| c.state == State::Closed) else {
            self.reset(ip, t, id, out);
            return None;
        };
        let iss = self.iss_next;
        self.iss_next = self.iss_next.wrapping_add(0x0001_0000);
        self.conns[i] = Conn {
            state: State::SynRcvd,
            local: ip.dst,
            lport: t.dst_port,
            remote: ip.src,
            rport: t.src_port,
            iss,
            snd_una: iss,
            snd_nxt: iss,
            snd_wnd: t.window,
            mss: t.mss.unwrap_or(536).max(64),
            rcv_nxt: t.seq.wrapping_add(1),
            rto: self.ms(RTO_INIT_MS),
            rtt_seq: iss,
            ..Conn::default()
        };
        self.n_open = self.n_open.wrapping_add(1);
        Some(i)
    }

    /// Runs the timers at `now` and sends what each connection may.
    pub fn poll(&mut self, now: u64, id: &mut u16, out: &mut Vec<Vec<u8>>) {
        let rto_max = self.ms(RTO_MAX_MS);
        let most = FLIGHT * usize::from(self.slots);
        for i in 0..CONNS {
            let c = &mut self.conns[i];
            match c.state {
                State::Closed => continue,
                State::TimeWait if now >= c.until => {
                    *c = Conn::default();
                    continue;
                }
                _ => {}
            }
            if c.rto_at != 0 && now >= c.rto_at {
                c.retries = c.retries.saturating_add(1);
                self.n_rto = self.n_rto.wrapping_add(1);
                if c.retries > RETRIES {
                    if c.state != State::SynSent {
                        *id = id.wrapping_add(1);
                        out.push(c.rst(*id));
                        self.n_rst = self.n_rst.wrapping_add(1);
                    }
                    *c = Conn::default();
                    continue;
                }
                c.rewind(); // go back
                c.rto = (c.rto * 2).min(rto_max);
            }
            let n = Self::send_conn(c, most, now, id, out);
            self.n_out = self.n_out.wrapping_add(n);
        }
    }

    /// Sends what one connection may now (SYN, SYN-ACK, data within the windows and `most` segments in flight, FIN, or an
    /// owed ACK); returns the count.
    fn send_conn(c: &mut Conn, most: usize, now: u64, id: &mut u16, out: &mut Vec<Vec<u8>>) -> u32 {
        let e = c.ends();
        let mut n = 0u32;
        let mut push = |id: &mut u16, p: Vec<u8>| {
            *id = id.wrapping_add(1);
            out.push(p);
            n += 1;
        };
        if matches!(c.state, State::SynRcvd | State::SynSent) {
            if c.snd_nxt == c.snd_una {
                let answer = if c.state == State::SynRcvd { flag::ACK } else { 0 };
                let p = wire::tcp_packet(
                    &e,
                    id.wrapping_add(1),
                    wire::SegHead {
                        seq: c.iss,
                        ack: c.rcv_nxt,
                        flags: flag::SYN | answer,
                        window: WINDOW,
                        mss: Some(MSS_IN),
                    },
                    &[],
                );
                push(id, p);
                c.time(c.iss.wrapping_add(1), now);
                c.snd_nxt = c.iss.wrapping_add(1);
                c.rto_at = now + c.rto;
            }
            c.ack_due = false;
            return n;
        }
        if c.state == State::TimeWait {
            if c.ack_due {
                let p = c.ack(id.wrapping_add(1));
                push(id, p);
                c.ack_due = false;
            }
            return n;
        }
        let seg = usize::from(c.mss).clamp(1, SEG_MAX);
        let fin_seq = c.fin_seq();
        loop {
            let flight = c.in_flight();
            let unsent = c.unsent();
            let wnd = usize::from(c.snd_wnd).saturating_sub(flight);
            let fin_now = c.fin_queued && c.snd_nxt == fin_seq;
            let len = unsent.min(seg).min(wnd);
            let flown = flight.div_ceil(seg);
            let small = len < seg && len < unsent;
            let blocked = len == 0 || flown >= most || (flown >= FLIGHT && small);
            if blocked && !fin_now {
                break;
            }
            let len = if blocked { 0 } else { len }; // the FIN alone
            let fin = c.fin_queued && c.snd_nxt.wrapping_add(len as u32) == fin_seq;
            let mut fl = flag::ACK;
            if len != 0 && flight + len == c.send.len() {
                fl |= flag::PSH;
            }
            if fin {
                fl |= flag::FIN;
            }
            let data = &c.send[flight..flight + len];
            let p = wire::tcp_packet(&e, id.wrapping_add(1), c.seg(fl, WINDOW), data);
            push(id, p);
            c.time(c.snd_nxt.wrapping_add(len as u32 + u32::from(fin)), now);
            c.snd_nxt = c.snd_nxt.wrapping_add(len as u32 + u32::from(fin));
            if fin {
                c.state = match c.state {
                    State::Established => State::FinWait1,
                    State::CloseWait => State::LastAck,
                    s => s,
                };
            }
            if c.rto_at == 0 {
                c.rto_at = now + c.rto;
            }
            c.ack_due = false;
            if fin {
                break;
            }
        }
        if c.ack_due {
            let p = c.ack(id.wrapping_add(1));
            push(id, p);
            c.ack_due = false;
        }
        n
    }

    /// The earliest tick a timer runs out (`None`: none runs).
    #[must_use]
    pub fn next_due(&self) -> Option<u64> {
        self.conns
            .iter()
            .filter_map(|c| match c.state {
                State::Closed => None,
                State::TimeWait => Some(c.until),
                _ => (c.rto_at != 0).then_some(c.rto_at),
            })
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{parse_ipv4, parse_tcp};

    const A: [u8; 4] = [10, 65, 0, 1];
    const B: [u8; 4] = [10, 65, 0, 2];

    /// Two hosts on a line, each with its TCP and its packets' identification.
    struct Line {
        ends: [(Tcp4, u16); 2],
        now: u64,
        /// The port the second host serves.
        serves: u16,
    }

    impl Line {
        fn new(serves: u16) -> Line {
            Line {
                ends: [(Tcp4::new(1000), 0), (Tcp4::new(1000), 0)],
                now: 1,
                serves,
            }
        }

        /// Host `k`'s packets now.
        fn poll(&mut self, k: usize) -> Vec<Vec<u8>> {
            let mut out = Vec::new();
            let (tcp, id) = &mut self.ends[k];
            tcp.poll(self.now, id, &mut out);
            out
        }

        /// Hands `packets` to host `k`; what it answers at once.
        fn hand(&mut self, k: usize, packets: &[Vec<u8>]) -> Vec<Vec<u8>> {
            let mut out = Vec::new();
            let serves = self.serves;
            let (tcp, id) = &mut self.ends[k];
            for p in packets {
                let ip = parse_ipv4(p).expect("a packet");
                let t = parse_tcp(&ip).expect("a segment");
                tcp.input(self.now, &ip, &t, |port| k == 1 && port == serves, id, &mut out);
            }
            out
        }

        /// Runs both until neither has anything to say.
        fn settle(&mut self) {
            for _ in 0..100 {
                self.now += 10;
                let mut quiet = true;
                for k in 0..2 {
                    let said = self.poll(k);
                    quiet &= said.is_empty();
                    let back = self.hand(1 - k, &said);
                    self.hand(k, &back);
                }
                if quiet {
                    return;
                }
            }
            panic!("the two never fall silent");
        }
    }

    #[test]
    fn a_connection_opened_from_this_side_carries_data_both_ways_and_closes() {
        let mut l = Line::new(3000);
        let i = l.ends[0].0.connect(A, 49_152, B, 3000).expect("a free slot");
        assert_eq!(l.ends[0].0.conns[i].state, State::SynSent);
        l.settle();
        assert_eq!(l.ends[0].0.conns[i].state, State::Established);
        assert_eq!(l.ends[0].0.conns[i].mss, MSS_IN);
        assert_eq!(l.ends[1].0.conns[0].state, State::Established);
        let long: Vec<u8> = (0..10_000u32).map(|k| k as u8).collect();
        l.ends[0].0.conns[i].send.extend_from_slice(&long);
        l.ends[1].0.conns[0].send.extend_from_slice(b"hello");
        l.settle();
        assert_eq!(l.ends[1].0.conns[0].recv, long);
        assert_eq!(l.ends[0].0.conns[i].recv, b"hello");
        l.ends[0].0.conns[i].close();
        l.settle();
        assert!(l.ends[1].0.conns[0].peer_fin);
        l.ends[1].0.conns[0].close();
        l.settle();
        assert_eq!(l.ends[1].0.conns[0].state, State::Closed);
        assert_eq!(l.ends[0].0.conns[i].state, State::TimeWait);
    }

    #[test]
    fn all_is_brought_once_every_connection_is_closed_from_this_side() {
        let mut l = Line::new(3000);
        let brought = |l: &Line| l.ends[0].0.all_brought(5_000);
        assert!(!brought(&l), "no connection");
        let i = l.ends[0].0.connect(A, 49_152, B, 3000).expect("a free slot");
        l.ends[0].0.conns[i].send.resize(5_000, 7);
        l.settle();
        assert!(!brought(&l), "more may come");
        l.ends[0].0.conns[i].close();
        assert!(!brought(&l), "the FIN waits");
        let fin = l.poll(0);
        assert!(brought(&l), "the FIN is under way");
        l.hand(1, &fin);
        l.settle();
        assert_eq!(l.ends[0].0.conns[i].state, State::FinWait2);
        assert!(brought(&l) && !l.ends[0].0.all_brought(6_000));
        let j = l.ends[0].0.connect(A, 49_153, B, 3000).expect("a free slot");
        l.settle();
        assert!(!brought(&l), "another connection may bring more");
        l.ends[0].0.conns[j].close();
        l.settle();
        assert!(brought(&l));
        l.ends[1].0.conns.iter_mut().for_each(Conn::close);
        l.settle();
        assert_eq!(l.ends[0].0.conns[i].state, State::TimeWait);
        assert!(brought(&l), "both sides have closed them");
        l.now += l.ends[0].0.ms(TIME_WAIT_MS);
        l.poll(0);
        assert!(!brought(&l), "none is kept");
    }

    #[test]
    fn a_port_nobody_serves_refuses_the_connection() {
        let mut l = Line::new(3000);
        let i = l.ends[0].0.connect(A, 49_152, B, 3001).expect("a free slot");
        l.settle();
        assert_eq!(l.ends[0].0.conns[i].state, State::Closed);
        assert_eq!(l.ends[1].0.n_rst, 1);
    }

    #[test]
    fn a_lost_syn_goes_again_and_no_answer_frees_the_slot_without_a_word() {
        let mut l = Line::new(3000);
        let i = l.ends[0].0.connect(A, 49_152, B, 3000).expect("a free slot");
        assert_eq!(l.poll(0).len(), 1, "the SYN, lost");
        assert!(l.poll(0).is_empty());
        l.now = l.ends[0].0.next_due().expect("the timer runs");
        let again = l.poll(0);
        assert_eq!(again.len(), 1);
        let back = l.hand(1, &again);
        assert!(back.is_empty());
        l.settle();
        assert_eq!(l.ends[0].0.conns[i].state, State::Established);

        let mut l = Line::new(3000);
        let i = l.ends[0].0.connect(A, 49_152, B, 3000).expect("a free slot");
        let mut syns = l.poll(0).len();
        while let Some(t) = l.ends[0].0.next_due() {
            l.now = t;
            syns += l.poll(0).len();
        }
        assert_eq!(l.ends[0].0.conns[i].state, State::Closed);
        assert_eq!((syns, l.ends[0].0.n_rst), (1 + usize::from(RETRIES), 0));
    }

    #[test]
    fn what_does_not_answer_our_syn_opens_nothing() {
        let mut l = Line::new(3000);
        let i = l.ends[0].0.connect(A, 49_152, B, 3000).expect("a free slot");
        let syn = l.poll(0);
        let iss = l.ends[0].0.conns[i].iss;
        let e = Ends {
            src: B,
            dst: A,
            src_port: 3000,
            dst_port: 49_152,
        };
        let mut from_b = |ack: u32, flags: u8| {
            let h = wire::SegHead {
                seq: 5,
                ack,
                flags,
                window: 1000,
                mss: None,
            };
            l.hand(0, &[wire::tcp_packet(&e, 1, h, &[])])
        };
        // an answer to another SYN is reset, a reset of another passes by, and so does a bare SYN
        assert_eq!(from_b(iss, flag::SYN | flag::ACK).len(), 1);
        assert!(from_b(iss, flag::RST | flag::ACK).is_empty());
        assert!(from_b(0, flag::RST).is_empty());
        assert!(from_b(0, flag::SYN).is_empty());
        assert_eq!(l.ends[0].0.conns[i].state, State::SynSent);
        l.hand(1, &syn);
        l.settle();
        assert_eq!(l.ends[0].0.conns[i].state, State::Established);
    }

    /// A handset as the network's TCP sees it, a window at a time: it takes what comes in order and says what it likes.
    struct Phone {
        tcp: Tcp4,
        id: u16,
        now: u64,
        /// The next sequence number it expects.
        next: u32,
        /// What it has taken.
        got: Vec<u8>,
        /// The furthest octet it has said it takes.
        edge: u32,
        /// Segments that came again or out of turn.
        again: u32,
    }

    /// The handset's MSS.
    const SEG: u16 = 1360;

    impl Phone {
        /// Connected to the network's port 80 with a window of `window`, over `slots` timeslots; `data` waits for it.
        fn new(slots: u8, window: u16, data: &[u8]) -> Phone {
            let mut p = Phone {
                tcp: Tcp4::new(1000),
                id: 0,
                now: 1,
                next: 0,
                got: Vec::new(),
                edge: 0,
                again: 0,
            };
            p.tcp.over(slots);
            p.say(0, flag::SYN, window, Some(SEG));
            let syn = p.sent();
            assert_eq!(syn.len(), 1);
            p.next = syn[0].0.wrapping_add(1);
            p.say(p.next, flag::ACK, window, None);
            assert!(p.sent().is_empty());
            p.tcp.conns[0].send.extend_from_slice(data);
            p
        }

        /// The handset's segment: `ack`, `flags` and `window`.
        fn say(&mut self, ack: u32, flags: u8, window: u16, mss: Option<u16>) {
            let e = Ends {
                src: B,
                dst: A,
                src_port: 3000,
                dst_port: 80,
            };
            let seq = if flags & flag::SYN != 0 { 99 } else { 100 };
            let h = wire::SegHead {
                seq,
                ack,
                flags,
                window,
                mss,
            };
            let raw = wire::tcp_packet(&e, 1, h, &[]);
            let ip = parse_ipv4(&raw).expect("a packet");
            let t = parse_tcp(&ip).expect("a segment");
            let mut out = Vec::new();
            self.tcp.input(self.now, &ip, &t, |p| p == 80, &mut self.id, &mut out);
            assert!(out.is_empty(), "nothing goes before the poll");
            self.edge = ack.wrapping_add(u32::from(window));
        }

        /// What the network sends now: each segment's sequence number and data, none past the edge of the window.
        fn sent(&mut self) -> Vec<(u32, Vec<u8>)> {
            let mut out = Vec::new();
            self.tcp.poll(self.now, &mut self.id, &mut out);
            let mut segs = Vec::new();
            for raw in &out {
                let ip = parse_ipv4(raw).expect("a packet");
                let t = parse_tcp(&ip).expect("a segment");
                if !t.data.is_empty() {
                    let end = t.seq.wrapping_add(t.data.len() as u32);
                    assert!(self.edge.wrapping_sub(end) < 0x8000_0000, "past the window");
                }
                segs.push((t.seq, t.data.to_vec()));
            }
            segs
        }

        /// Takes the segments in order; one out of turn is passed over.
        fn take(&mut self, segs: &[(u32, Vec<u8>)]) {
            for (seq, d) in segs {
                if *seq == self.next {
                    self.got.extend_from_slice(d);
                    self.next = self.next.wrapping_add(d.len() as u32);
                } else {
                    self.again += 1;
                }
            }
        }

        /// Takes and acknowledges all that comes, `window` free, until nothing more is waiting.
        fn finish(&mut self, window: u16) {
            for _ in 0..1000 {
                let s = self.sent();
                if s.is_empty() {
                    if self.tcp.conns[0].send.is_empty() {
                        return;
                    }
                    self.now = self.tcp.next_due().expect("data waits, so a timer runs");
                    continue;
                }
                self.take(&s);
                self.now += 10;
                self.say(self.next, flag::ACK, window, None);
            }
            panic!("the data never ends");
        }
    }

    fn page(n: u32) -> Vec<u8> {
        (0..n).map(|k| ((k * 7) >> 3) as u8).collect()
    }

    /// Two segments go for each timeslot the handset receives on, and what is in flight when it gets fewer is waited for.
    #[test]
    fn each_timeslot_has_two_segments_in_flight() {
        let data = page(40_000);
        for (slots, n) in [(0, 2), (1, 2), (2, 4), (3, 6), (4, 8)] {
            let mut p = Phone::new(slots, 20_400, &data);
            let s = p.sent();
            assert_eq!(s.len(), n, "{slots} timeslots");
            assert!(s.iter().all(|x| x.1.len() == usize::from(SEG)));
            assert!(p.sent().is_empty(), "no more until it answers");
            // one acknowledged, one more
            p.take(&s[..1]);
            p.say(p.next, flag::ACK, 20_400, None);
            assert_eq!(p.sent().len(), 1, "{slots} timeslots");
        }
        let mut p = Phone::new(4, 20_400, &data);
        let s = p.sent();
        p.tcp.over(1);
        for k in 1..=8 {
            p.take(&s[k - 1..k]);
            p.say(p.next, flag::ACK, 20_400, None);
            // eight less the acknowledged are in flight: from the seventh on there is room for a second
            assert_eq!(p.sent().len(), usize::from(k >= 7), "after {k}");
        }
    }

    /// Never more than the handset's window, whatever the timeslots; past the second segment no small rest of it goes.
    #[test]
    fn the_handsets_window_bounds_what_is_in_flight() {
        let data = page(40_000);
        for slots in 1..=4 {
            for window in (0..=20_400).step_by(170) {
                let mut p = Phone::new(slots, window, &data);
                let s = p.sent(); // each segment is checked against the window's edge
                let all: usize = s.iter().map(|x| x.1.len()).sum();
                assert!(all <= usize::from(window), "{slots} timeslots, a window of {window}");
                assert!(s.len() <= FLIGHT * usize::from(slots));
                assert!(
                    s.iter().skip(FLIGHT).all(|x| x.1.len() == usize::from(SEG)),
                    "{slots} timeslots, a window of {window}"
                );
                if window >= SEG {
                    p.take(&s);
                    p.say(p.next, flag::ACK, window, None);
                    p.finish(window);
                    assert_eq!(p.got, data, "{slots} timeslots, a window of {window}");
                }
            }
        }
    }

    /// The last of the data goes at once, small as it is, with the end after it.
    #[test]
    fn a_small_last_segment_does_not_wait() {
        let data = page(3 * u32::from(SEG) + 20);
        let mut p = Phone::new(4, 20_400, &data);
        p.tcp.conns[0].close();
        let s = p.sent();
        let sizes: Vec<usize> = s.iter().map(|x| x.1.len()).collect();
        assert_eq!(sizes, [1360, 1360, 1360, 20]);
        assert_eq!(p.tcp.conns[0].state, State::FinWait1);
    }

    /// A lost segment: all after it are passed over by a handset that keeps none, the timeout sends them again, and the
    /// data comes whole.
    #[test]
    fn a_lost_segment_is_sent_again_on_every_number_of_timeslots() {
        let data = page(60_000);
        for slots in 1..=4u8 {
            let most = FLIGHT * usize::from(slots);
            for lost in 0..most {
                let mut p = Phone::new(slots, 20_400, &data);
                let s = p.sent();
                assert_eq!(s.len(), most);
                p.take(&s[..lost]);
                p.take(&s[lost + 1..]);
                assert_eq!(p.again as usize, most - lost - 1);
                p.say(p.next, flag::ACK, 20_400, None);
                p.finish(20_400);
                assert_eq!(p.got, data, "{slots} timeslots, segment {lost} lost");
                assert_eq!(p.tcp.n_rto, 1);
                assert!(p.again as usize <= 2 * most, "{} came again", p.again);
            }
        }
    }

    /// A handset that stops reading: nothing goes past what it said it takes, nothing goes while its window is shut, and
    /// the rest comes when it opens.
    #[test]
    fn a_handset_that_stops_reading_gets_nothing_until_it_reads_on() {
        let data = page(60_000);
        for slots in 1..=4 {
            let window = 8 * SEG;
            let mut p = Phone::new(slots, window, &data);
            // it takes what comes and reads none of it: the window shrinks by as much
            for _ in 0..100 {
                let s = p.sent();
                if s.is_empty() {
                    break;
                }
                p.take(&s);
                p.now += 10;
                let free = window - p.got.len() as u16;
                p.say(p.next, flag::ACK, free, None);
            }
            assert_eq!(
                p.got.len(),
                usize::from(window),
                "{slots} timeslots: all it had room for"
            );
            let n = p.tcp.n_out;
            for _ in 0..50 {
                p.now += 5_000;
                assert!(p.sent().is_empty(), "{slots} timeslots: its window is shut");
            }
            assert_eq!((p.tcp.n_out, p.tcp.conns[0].state), (n, State::Established));
            p.say(p.next, flag::ACK, window, None);
            p.finish(window);
            assert_eq!(p.got, data, "{slots} timeslots");
            assert_eq!((p.again, p.tcp.n_rto), (0, 0));
        }
    }
}
