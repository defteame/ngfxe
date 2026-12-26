// SPDX-License-Identifier: MPL-2.0

//! The GGSN (3GPP TS 29.061 §11, the Gi reference point), between the handsets' PDP contexts and the operator's IP
//! network ([`ngfxe_ipnet::Network`]). An uplink N-PDU is an IPv4 packet; one whose source is not its context's address
//! is dropped (29.061 §11.2.1.1's anti-spoofing; \[S\] that the network checks). Downlink packets go through SNDCP to
//! the context whose address is their destination.
//!
//! **Time.** The operator's network runs on [`Vnet::now`]; its timers run from the network pump ([`Vnet::pump`], every
//! 4,096 steps) and after every packet it takes.

use crate::{Effects, Vnet, inc, vlog, vout};

impl Vnet {
    /// The operator's IP network, told first how many timeslots the handset's downlink has now, for calls that may send
    /// on a connection.
    pub(crate) fn ip_out(&mut self) -> &mut ngfxe_ipnet::Network {
        let slots = self.dl_slots();
        let ip = &mut self.user_plane.ip;
        ip.tcp.over(slots);
        ip
    }

    /// An N-PDU (an IPv4 packet) from the handset's context on `nsapi`.
    pub(crate) fn ggsn_ul(&mut self, fx: &mut Effects, nsapi: u8, p: &[u8]) {
        let Some(ctx) = self.user_plane.sm.active(nsapi) else {
            return;
        };
        let addr = ctx.addr;
        if p.len() < 20 || p[12..16] != addr {
            inc(&mut self.user_plane.n_spoofed);
            vlog!(
                self,
                fx,
                "VNET ggsn: nsapi {nsapi}: a packet not from its address: dropped"
            );
            return;
        }
        inc(&mut self.user_plane.n_ul);
        let (ip, now) = self.ip_now();
        ip.input(now, p);
        self.ggsn_dl(fx);
    }

    /// Delivers the operator's network's packets to their contexts and prints its notes and trace.
    pub(crate) fn ggsn_dl(&mut self, fx: &mut Effects) {
        for n in self.user_plane.ip.take_notes() {
            vout!(self, fx, "NET  {n}");
        }
        if self.log {
            for l in self.user_plane.ip.take_lines() {
                vlog!(self, fx, "VNET ip: {l}");
            }
        }
        while let Some(p) = self.user_plane.ip.pop() {
            let dst = [p[16], p[17], p[18], p[19]];
            match self.user_plane.sm.nsapi_of(dst) {
                Some(nsapi) => {
                    inc(&mut self.user_plane.n_dl);
                    self.sndcp_dl(nsapi, p);
                }
                None => inc(&mut self.user_plane.n_no_context),
            }
        }
        self.sndcp_pump(fx);
        self.establish_dl(fx);
    }

    /// Runs the operator's network's due timers and the downlink TBF watch.
    pub(crate) fn ggsn_poll(&mut self, fx: &mut Effects) {
        if !self.cell.gprs {
            return;
        }
        let now = self.now;
        if self.user_plane.ip.next_due().is_some_and(|t| now >= t) {
            self.ip_out().poll(now);
        }
        self.gprs_dl_watchdog(fx);
        self.ggsn_dl(fx);
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_ipnet::wire::{self, flag};

    use crate::{DlState, Internet, NetConfig, Vnet, VnetCell};

    /// The handset's TCP segment to the operator's site.
    fn from_the_handset(ack: u32, flags: u8) -> alloc::vec::Vec<u8> {
        let e = wire::Ends {
            src: [10, 64, 1, 5],
            dst: [10, 64, 0, 1],
            src_port: 1026,
            dst_port: 80,
        };
        let h = wire::SegHead {
            seq: if flags & flag::SYN != 0 { 7 } else { 8 },
            ack,
            flags,
            window: 20_400,
            mss: Some(1360),
        };
        wire::tcp_packet(&e, 1, h, &[])
    }

    /// What a connection has under way follows the timeslots its downlink has at that moment: two segments for each, two
    /// without a downlink TBF and in a cell with one timeslot.
    #[test]
    fn a_connection_has_two_segments_for_each_timeslot_of_the_downlink() {
        for (n, slots, state, segments) in [
            (1, 0, DlState::Data, 2),
            (4, 0b0000_1000, DlState::Data, 2),
            (4, 0b0001_1000, DlState::Data, 4),
            (4, 0b0011_1000, DlState::Data, 6),
            (4, 0b0111_1000, DlState::Data, 8),
            (4, 0b0111_1000, DlState::None, 2),
        ] {
            let cell = VnetCell {
                gprs: true,
                internet: Internet::Operator,
                ..VnetCell::default()
            };
            let mut net = Vnet::new(&NetConfig::new(cell.with_pdchs(n), 26_000_000));
            net.ip_out().input(1, &from_the_handset(0, flag::SYN));
            let answer = net.user_plane.ip.pop().expect("a SYN-ACK");
            let ip = wire::parse_ipv4(&answer).expect("a packet");
            let seq = wire::parse_tcp(&ip).expect("a segment").seq;
            net.ip_out().input(1, &from_the_handset(seq.wrapping_add(1), flag::ACK));
            assert!(net.user_plane.ip.pop().is_none());

            net.gprs.dl.state = state;
            if let Some(m) = &mut net.user_plane.multi {
                m.slots = slots;
            }
            net.user_plane.ip.tcp.conns[0].send.resize(20_000, 0);
            net.ip_out().poll(1);
            let sent = core::iter::from_fn(|| net.user_plane.ip.pop()).count();
            assert_eq!(
                sent, segments,
                "{n} timeslots in the cell, {slots:#010b} given, {state:?}"
            );
        }
    }
}
