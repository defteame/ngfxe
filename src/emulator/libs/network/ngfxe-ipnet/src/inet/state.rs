// SPDX-License-Identifier: MPL-2.0

//! The section `net.inet` (`impl Visit for Port`), each buffer and count checked against its bound.

use super::*;

use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_list};

/// The section's leaf (`net.inet` on the UPP node; registered only with `--net internet=host` on a GPRS cell).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.inet", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

fn bad(v: &mut dyn Visitor, what: &str, x: u8) {
    let why = alloc::format!("section {}: {what} {x}", v.section());
    v.fail(ResultCode::ErrFormat, why);
}

fn ask(a: &mut Ask, v: &mut dyn Visitor) {
    let mut tag = match a {
        Ask::Fetch { .. } => 0u8,
        Ask::Resolve { .. } => 1,
        // only with the relay on, so a session without it writes kinds 0 and 1 alone
        Ask::Lookup { .. } => 2,
    };
    v.field("a.kind");
    v.u8(&mut tag);
    if !v.ok() {
        return;
    }
    if v.loading() {
        *a = match tag {
            0 => Ask::Fetch {
                method: Method::Get,
                url: Vec::new(),
                headers: Vec::new(),
                body: Vec::new(),
            },
            1 => Ask::Resolve { name: Vec::new() },
            2 => Ask::Lookup { name: Vec::new() },
            x => return bad(v, "a request's kind", x),
        };
    }
    match a {
        Ask::Fetch {
            method,
            url,
            headers,
            body,
        } => {
            let mut m = *method as u8;
            v.field("a.method");
            v.u8(&mut m);
            if v.loading() && v.ok() {
                match Method::from_u8(m) {
                    Some(x) => *method = x,
                    None => return bad(v, "a request's method", m),
                }
            }
            visit_bytes(v, url, URL_MAX, "a.url", Bound::Octets("a URL"));
            let each = |(name, value): &mut (Vec<u8>, Vec<u8>), v: &mut dyn Visitor| {
                visit_bytes(v, name, HEADER_MAX, "h.name", Bound::Octets("a header's name"));
                visit_bytes(v, value, HEADER_MAX, "h.value", Bound::Octets("a header's value"));
            };
            if !visit_list(
                v,
                headers,
                HEADERS_MAX,
                "a.headers_n",
                Bound::Count("headers"),
                Default::default,
                each,
            ) {
                return;
            }
            visit_bytes(v, body, POST_MAX, "a.body", Bound::Octets("a request's body"));
        }
        Ask::Resolve { name } | Ask::Lookup { name } => {
            visit_bytes(v, name, NAME_MAX, "a.name", Bound::Octets("a name"))
        }
    }
}

fn waiter(w: &mut Waiter, v: &mut dyn Visitor) {
    let mut tag = match w {
        Waiter::Http { old: false, .. } => 0u8,
        Waiter::Wtp { .. } => 1,
        Waiter::WspCl { .. } => 2,
        Waiter::Dns { .. } => 3,
        // a request of HTTP/1.0; its fields are kind 0's
        Waiter::Http { old: true, .. } => 4,
    };
    v.field("w.kind");
    v.u8(&mut tag);
    if !v.ok() {
        return;
    }
    if v.loading() {
        *w = match tag {
            0 | 4 => Waiter::Http {
                conn: 0,
                remote: [0; 4],
                rport: 0,
                lport: 0,
                proxy: false,
                head: false,
                old: tag == 4,
            },
            1 => Waiter::Wtp {
                remote: [0; 4],
                rport: 0,
                tid: 0,
                head: false,
                sar: false,
            },
            2 => Waiter::WspCl {
                remote: [0; 4],
                rport: 0,
                tid: 0,
                head: false,
            },
            3 => Waiter::Dns {
                remote: [0; 4],
                rport: 0,
                query: Vec::new(),
            },
            x => return bad(v, "a waiter's kind", x),
        };
    }
    match w {
        Waiter::Http {
            conn,
            remote,
            rport,
            lport,
            proxy,
            head,
            old: _,
        } => {
            v.field("w.conn");
            v.u8(conn);
            if v.loading() && v.ok() && usize::from(*conn) >= tcp::CONNS {
                return bad(v, "a waiting connection's slot", *conn);
            }
            v.field("w.remote");
            v.bytes(remote);
            v.field("w.rport");
            v.u16(rport);
            v.field("w.lport");
            v.u16(lport);
            v.field("w.proxy");
            v.bool(proxy);
            v.field("w.head");
            v.bool(head);
        }
        Waiter::Wtp {
            remote,
            rport,
            tid,
            head,
            sar,
        } => {
            v.field("w.remote");
            v.bytes(remote);
            v.field("w.rport");
            v.u16(rport);
            v.field("w.tid");
            v.u16(tid);
            v.field("w.head");
            v.bool(head);
            v.field("w.sar");
            v.bool(sar);
        }
        Waiter::WspCl {
            remote,
            rport,
            tid,
            head,
        } => {
            v.field("w.remote");
            v.bytes(remote);
            v.field("w.rport");
            v.u16(rport);
            v.field("w.tid");
            v.u8(tid);
            v.field("w.head");
            v.bool(head);
        }
        Waiter::Dns { remote, rport, query } => {
            v.field("w.remote");
            v.bytes(remote);
            v.field("w.rport");
            v.u16(rport);
            visit_bytes(v, query, QUERY_MAX, "w.query", Bound::Octets("a DNS query"));
        }
    }
}

/// The section `net.inet`, in order: the requests waiting, the id counter, the names kept, the sites asked over
/// `https://` and the counters. Not saved: whether the port is on (an option) and [`Pending::announced`] (the host's).
/// The cookies are in `net.ip` (the gateway's jar).
impl Visit for Port {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let fill = || Pending {
            id: 0,
            ask: Ask::Resolve { name: Vec::new() },
            waiter: Waiter::Dns {
                remote: [0; 4],
                rport: 0,
                query: Vec::new(),
            },
            asked_at: 0,
            page: 0,
            accept: Vec::new(),
            announced: false,
        };
        let each = |p: &mut Pending, v: &mut dyn Visitor| {
            v.field("p.id");
            v.u32(&mut p.id);
            ask(&mut p.ask, v);
            waiter(&mut p.waiter, v);
            v.field("p.asked_at");
            v.u64(&mut p.asked_at);
            v.field("p.page");
            v.u16(&mut p.page);
            visit_bytes(
                v,
                &mut p.accept,
                HEADER_MAX,
                "p.accept",
                Bound::Octets("an Accept header"),
            );
            v.skip(Skip::Transient); // announced: the host's
        };
        if !visit_list(
            v,
            &mut self.pending,
            PENDING_MAX,
            "pending_n",
            Bound::Count("requests waiting"),
            fill,
            each,
        ) {
            return;
        }
        v.field("next_id");
        v.u32(&mut self.next_id);
        let each = |c: &mut dns::Kept<bool>, v: &mut dyn Visitor| {
            visit_bytes(v, &mut c.name, NAME_MAX, "c.name", Bound::Octets("a name"));
            v.field("c.found");
            v.bool(&mut c.value);
            v.field("c.until");
            v.u64(&mut c.until);
        };
        if !visit_list(
            v,
            &mut self.cache,
            CACHE_MAX,
            "cache_n",
            Bound::Count("names kept"),
            dns::Kept::default,
            each,
        ) {
            return;
        }
        let each = |s: &mut Vec<u8>, v: &mut dyn Visitor| {
            visit_bytes(v, s, NAME_MAX, "s.name", Bound::Octets("a site's name"));
        };
        let words = Bound::Count("sites asked over https");
        if !visit_list(v, &mut self.secure, CACHE_MAX, "secure_n", words, Vec::new, each) {
            return;
        }
        for (name, x) in [
            ("n_asked", &mut self.n_asked),
            ("n_pages", &mut self.n_pages),
            ("n_failed", &mut self.n_failed),
            ("n_timeouts", &mut self.n_timeouts),
            ("n_late", &mut self.n_late),
            ("n_busy", &mut self.n_busy),
        ] {
            v.field(name);
            v.u32(x);
        }
        v.field("n_octets");
        v.u64(&mut self.n_octets);
        v.skip(Skip::Wiring); // on
    }
}
