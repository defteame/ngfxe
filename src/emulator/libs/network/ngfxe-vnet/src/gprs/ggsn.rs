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
            self.user_plane.ip.poll(now);
        }
        self.gprs_dl_watchdog(fx);
        self.ggsn_dl(fx);
    }
}
