// SPDX-License-Identifier: MPL-2.0

//! The network's part of the `net.ip` section, after `ngfxe-vnet`'s PDP contexts and SNDCP. Every field in order; each
//! buffer as a length and its octets, the length checked against its bound on load before anything is read. Trace
//! lines, notes and their switches are not state.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_len, visit_list};
use ngfxe_emu_state::{Skip, Visit, Visitor};

use crate::cookie::{COOKIE_MAX, Cookie, JAR_MAX, Jar};
use crate::inet::SYMBIAN_FILE_MAX;
use crate::tcp::{Conn, RECV_MAX, State, Tcp4};
use crate::{Network, OUT_MAX};

/// The longest packet the queue to the handsets holds: an IPv4 packet's largest total length.
const PACKET_MAX: usize = 65_535;
/// Most a service may have written to a connection but not had acknowledged \[S\]: the largest file sent to a phone
/// ([`SYMBIAN_FILE_MAX`]) plus its head.
const SEND_MAX: usize = SYMBIAN_FILE_MAX + 16 * 1024;
const _: () = assert!(crate::mms::MESSAGE_MAX <= RECV_MAX);

fn conn(c: &mut Conn, v: &mut dyn Visitor) {
    let mut st = c.state as u8;
    v.field("c.state");
    v.u8(&mut st);
    if v.ok() && v.loading() {
        // the operator opens no connection itself
        match State::from_u8(st).filter(|s| *s != State::SynSent) {
            Some(s) => c.state = s,
            None => {
                let why = format!("section {}: a TCP connection's state {st}", v.section());
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
        }
    }
    v.field("c.local");
    v.bytes(&mut c.local);
    v.field("c.lport");
    v.u16(&mut c.lport);
    v.field("c.remote");
    v.bytes(&mut c.remote);
    v.field("c.rport");
    v.u16(&mut c.rport);
    for (name, x) in [
        ("c.iss", &mut c.iss),
        ("c.snd_una", &mut c.snd_una),
        ("c.snd_nxt", &mut c.snd_nxt),
        ("c.rcv_nxt", &mut c.rcv_nxt),
        ("c.rtt_seq", &mut c.rtt_seq),
    ] {
        v.field(name);
        v.u32(x);
    }
    v.field("c.snd_wnd");
    v.u16(&mut c.snd_wnd);
    v.field("c.mss");
    v.u16(&mut c.mss);
    visit_bytes(
        v,
        &mut c.send,
        SEND_MAX,
        "c.send",
        Bound::Octets("a connection's send buffer"),
    );
    for (name, x) in [
        ("c.fin_queued", &mut c.fin_queued),
        ("c.ack_due", &mut c.ack_due),
        ("c.peer_fin", &mut c.peer_fin),
    ] {
        v.field(name);
        v.bool(x);
    }
    for (name, x) in [
        ("c.rto_at", &mut c.rto_at),
        ("c.rto", &mut c.rto),
        ("c.rtt_at", &mut c.rtt_at),
        ("c.srtt", &mut c.srtt),
        ("c.rttvar", &mut c.rttvar),
        ("c.until", &mut c.until),
    ] {
        v.field(name);
        v.u64(x);
    }
    v.field("c.retries");
    v.u8(&mut c.retries);
    visit_bytes(
        v,
        &mut c.recv,
        RECV_MAX,
        "c.recv",
        Bound::Octets("a connection's receive buffer"),
    );
}

fn wap(w: &mut crate::wsp::Wap, v: &mut dyn Visitor) {
    for t in &mut w.trans {
        v.field("t.active");
        v.bool(&mut t.active);
        v.field("t.remote");
        v.bytes(&mut t.remote);
        v.field("t.rport");
        v.u16(&mut t.rport);
        v.field("t.tid");
        v.u16(&mut t.tid);
        visit_bytes(
            v,
            &mut t.result,
            crate::wtp::RESULT_MAX,
            "t.result",
            Bound::Octets("a WTP result"),
        );
        v.field("t.sent_at");
        v.u64(&mut t.sent_at);
        v.field("t.tries");
        v.u8(&mut t.tries);
        // a segmented Result: its packet count and the group in flight
        v.field("t.segs");
        v.u8(&mut t.segs);
        v.field("t.next");
        v.u8(&mut t.next);
        v.field("t.last");
        v.u8(&mut t.last);
        if !v.ok() {
            return;
        }
    }
    for s in &mut w.sessions {
        v.field("s.active");
        v.bool(&mut s.active);
        v.field("s.remote");
        v.bytes(&mut s.remote);
        v.field("s.rport");
        v.u16(&mut s.rport);
        v.field("s.id");
        v.u32(&mut s.id);
        v.field("s.client_sdu");
        v.u32(&mut s.client_sdu);
        visit_bytes(
            v,
            &mut s.headers,
            crate::wsp::SESSION_HEADERS_MAX,
            "s.headers",
            Bound::Octets("a session's headers"),
        );
        if !v.ok() {
            return;
        }
    }
    for (name, x) in [
        ("w.next_session", &mut w.next_session),
        ("w.n_methods", &mut w.n_methods),
        ("w.n_connects", &mut w.n_connects),
        ("w.n_again", &mut w.n_again),
        ("w.n_bad", &mut w.n_bad),
    ] {
        v.field(name);
        v.u32(x);
    }
}

/// The gateway's cookie jar: the count, then each cookie's strings and flags.
fn jar(j: &mut Jar, v: &mut dyn Visitor) {
    visit_list(
        v,
        &mut j.cookies,
        JAR_MAX,
        "j.n",
        Bound::Count("cookies"),
        Cookie::default,
        |c, v| {
            for (s, what, field) in [
                (&mut c.name, "a cookie's name", "k.name"),
                (&mut c.value, "a cookie's value", "k.value"),
                (&mut c.domain, "a cookie's domain", "k.domain"),
                (&mut c.path, "a cookie's path", "k.path"),
            ] {
                // a text that is not UTF-8 loads empty
                let mut b = core::mem::take(s).into_bytes();
                visit_bytes(v, &mut b, COOKIE_MAX, field, Bound::Octets(what));
                *s = String::from_utf8(b).unwrap_or_default();
                if !v.ok() {
                    return;
                }
            }
            v.field("k.host_only");
            v.bool(&mut c.host_only);
            v.field("k.secure");
            v.bool(&mut c.secure);
        },
    );
}

fn tcp(t: &mut Tcp4, v: &mut dyn Visitor) {
    v.field("t.ticks_ms");
    v.fact(t.ticks_ms, "the machine's ticks in a millisecond");
    for c in &mut t.conns {
        conn(c, v);
        if !v.ok() {
            return;
        }
    }
    for (name, x) in [
        ("t.iss_next", &mut t.iss_next),
        ("t.n_in", &mut t.n_in),
        ("t.n_out", &mut t.n_out),
        ("t.n_rst", &mut t.n_rst),
        ("t.n_rto", &mut t.n_rto),
        ("t.n_open", &mut t.n_open),
    ] {
        v.field(name);
        v.u32(x);
    }
}

impl Visit for Network {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("n.name");
        // the pages' name is this network's, whatever the snapshot's had
        v.fact_bytes_own(
            &self.name[..usize::from(self.name_len)],
            "the network's name (the cell's)",
        );
        tcp(&mut self.tcp, v);
        for s in &mut self.svc {
            v.field("s.proxy");
            v.bool(&mut s.proxy);
            v.field("s.answered");
            v.bool(&mut s.answered);
        }
        wap(&mut self.wap, v);
        if !v.ok() {
            return;
        }
        jar(&mut self.jar, v);
        if !v.ok() {
            return;
        }
        let Some(n) = visit_len(v, self.out.len(), OUT_MAX, "out_n", Bound::Count("packets queued")) else {
            return;
        };
        if v.loading() {
            self.out.clear();
            self.out.resize(n, Vec::new());
        }
        for p in &mut self.out {
            visit_bytes(v, p, PACKET_MAX, "packet", Bound::Octets("a packet for the handset"));
        }
        v.field("n.ip_id");
        v.u16(&mut self.ip_id);
        for (name, x) in [
            ("n.n_in", &mut self.n_in),
            ("n.n_bad", &mut self.n_bad),
            ("n.n_unreach", &mut self.n_unreach),
            ("n.n_dns", &mut self.n_dns),
            ("n.n_nxdomain", &mut self.n_nxdomain),
            ("n.n_http", &mut self.n_http),
            ("n.n_ping", &mut self.n_ping),
            ("n.n_drop", &mut self.n_drop),
        ] {
            v.field(name);
            v.u32(x);
        }
        v.skip(Skip::Transient); // lines
        v.skip(Skip::Wiring); // log
        v.skip(Skip::Transient); // notes
        v.skip(Skip::Wiring); // say
    }
}
