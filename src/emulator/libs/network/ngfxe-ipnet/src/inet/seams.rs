// SPDX-License-Identifier: MPL-2.0

//! Where the gateway asks the host: a request on an HTTP connection, a WSP datagram (a WTP class 2 Invoke, held with
//! WAP-224's Ack, or connectionless), and a name outside the operator's zone.

use super::*;

/// Whether the gateway serves URL `u` itself ([`gate::own_host`]), the web sample included.
fn own_url(u: &str) -> bool {
    let (host, _) = gate::split(u);
    gate::own_host(host.as_bytes())
}

/// The method of a WSP PDU type the host can fetch: Get, Head or Post.
fn wsp_method(ty: u8) -> Option<Method> {
    match ty {
        wsp::GET => Some(Method::Get),
        wsp::HEAD => Some(Method::Head),
        wsp::POST => Some(Method::Post),
        _ => None,
    }
}

impl Network {
    /// Takes the request on HTTP connection `i` when it is for the internet (`true`): asks the host, answers at once
    /// (too large, too long, no room) or waits for the rest of a Post's body. `false` leaves it to the operator's
    /// gateway ([`http::serve`]).
    pub(crate) fn inet_http(&mut self, now: u64, i: usize) -> bool {
        let c = &self.tcp.conns[i];
        if !c.writable() {
            return false;
        }
        let Some(r) = http::parse_request(&c.recv) else {
            return false;
        };
        let proxy = self.svc[i].proxy;
        let http::Route::Internet(host, path) = http::route(&r) else {
            return false;
        };
        let Some(method) = Method::of(&text(r.method)) else {
            return false;
        };
        let hs = http::headers(&c.recv[..r.head_len]);
        // an unreadable length counts as past every bound: such a Post gets 413 rather than going without its body
        let content_length =
            http::header(&hs, "content-length").map_or(0, |v| v.trim().parse::<usize>().unwrap_or(usize::MAX));
        let mut url = Vec::from(&b"http://"[..]);
        if http::split_url(r.target).is_some() {
            url = r.target.to_vec();
        } else {
            url.extend_from_slice(host);
            url.extend_from_slice(path);
        }
        let (remote, rport, lport, old) = (c.remote, c.rport, c.lport, r.old());
        let body_len = if method == Method::Post { content_length } else { 0 };
        let refuse = if body_len > POST_MAX {
            Some((413u16, "Too large", "The form is too large for the gateway."))
        } else if url.len() > URL_MAX {
            Some((414, "Too long", "The address is too long."))
        } else {
            None
        };
        let want = r.head_len.saturating_add(body_len);
        if refuse.is_none() && c.recv.len() < want {
            return true; // the body is still coming
        }
        let taken = want.min(c.recv.len());
        let body = if refuse.is_none() {
            c.recv[r.head_len..taken].to_vec()
        } else {
            Vec::new()
        };
        let content_type = http::header(&hs, "content-type").map(String::from).unwrap_or_default();
        let req = gate::Req {
            method: String::from(method.name()),
            url: text(&url),
            headers: hs,
            content_type,
            body,
        };
        self.tcp.conns[i].recv.drain(..taken);
        self.svc[i].answered = true;
        let waiter = Waiter::Http {
            conn: i as u8,
            remote,
            rport,
            lport,
            proxy,
            head: method == Method::Head,
            old,
        };
        if let Some((status, title, why)) = refuse {
            let p = Profile::of(false, &gate::accept_of(&req));
            let r = resp_of(notice(&p, status, title, &[why], None));
            self.deliver(now, &waiter, method, &req.url, &r);
            return true;
        }
        let app = is_app(&req.headers, None);
        self.fetch_for(now, &req, method, waiter, app);
        true
    }

    /// A WSP datagram to port 9201 (`co`) or 9200: methods for the internet go to the host, the rest to the operator's
    /// gateway ([`wsp::Wap`]), in order, so a Get concatenated behind a Connect is read with its session's headers.
    pub(crate) fn inet_wsp(&mut self, now: u64, e: &Ends, data: &[u8], co: bool) {
        let (remote, rport) = (e.dst, e.dst_port);
        if !co {
            // connectionless: [TID][type][URI length][URI][headers] (a Post: its headers' length, the content type)
            let mine = match (data.first(), data.get(1)) {
                (Some(&tid), Some(&ty)) => wsp_method(ty)
                    .zip(wsp::method_req(ty, &data[2..], &[]))
                    .filter(|(_, (req, _))| !own_url(&req.url))
                    .map(|(m, (req, _))| (tid, m, req)),
                _ => None,
            };
            match mine {
                Some((tid, method, req)) => {
                    let waiter = Waiter::WspCl {
                        remote,
                        rport,
                        tid,
                        head: method == Method::Head,
                    };
                    // a connectionless request names every header itself: only an Accept naming no type marks an app
                    let app = is_app(&req.headers, Some(false));
                    self.fetch_wsp(now, &req, method, waiter, app);
                }
                None => self.wap_run(now, e, data),
            }
            return;
        }
        // a PDU past the datagram's end is dropped unread and, unlike on the gateway's path, not counted
        for pdu in wtp::pdus(data).flatten() {
            if !self.inet_wtp(now, remote, rport, pdu) {
                self.wap_run(now, e, pdu);
            }
        }
    }

    /// Asks the host for a WSP method's request (an app's: `app`), or answers 414 for a URL past [`URL_MAX`]; `false`
    /// when answered at once.
    fn fetch_wsp(&mut self, now: u64, req: &gate::Req, method: Method, waiter: Waiter, app: bool) -> bool {
        if req.url.len() > URL_MAX {
            let p = Profile::of(true, &gate::accept_of(req));
            let r = resp_of(notice(&p, 414, "Too long", &["The address is too long."], None));
            self.deliver(now, &waiter, method, &req.url, &r);
            return false;
        }
        self.fetch_for(now, req, method, waiter, app)
    }

    /// Takes a WTP PDU from `remote:rport` (`true`) that is a class 2 Invoke of a WSP method for the internet, read
    /// with its session's headers, or that Invoke again while its request waits (the hold-on Ack again). Anything else
    /// is the gateway's.
    fn inet_wtp(&mut self, now: u64, remote: [u8; 4], rport: u16, pdu: &[u8]) -> bool {
        let (Some(p), Some(&opt)) = (wtp::read(pdu), pdu.get(3)) else {
            return false;
        };
        if p.ty != wtp::INVOKE || wtp::class(opt) != 2 {
            return false;
        }
        let (h, tid) = (p.h, p.tid);
        let e = Ends {
            src: GATEWAY,
            dst: remote,
            src_port: wsp::PORT_CO,
            dst_port: rport,
        };
        let waiting = self.inet.pending.iter().any(|p| {
            matches!(p.waiter, Waiter::Wtp { remote: r, rport: rp, tid: t, .. } if r == remote && rp == rport && t == tid)
        });
        if waiting {
            self.hold_on(&e, tid);
            return true;
        }
        // the gateway holds this transaction's Result and sends it again
        if self
            .wap
            .trans
            .iter()
            .any(|t| t.active && t.remote == remote && t.rport == rport && t.tid == tid)
        {
            return false;
        }
        // the WSP body, only past a whole header and TPIs
        let Some(body) = p.whole.then_some(p.body) else {
            return false;
        };
        let Some(&ty) = body.first() else { return false };
        let Some(method) = wsp_method(ty) else {
            return false;
        };
        let session = self
            .wap
            .sessions
            .iter()
            .find(|s| s.active && s.remote == remote && s.rport == rport)
            .map(|s| s.headers.clone())
            .unwrap_or_default();
        let Some((req, _)) = wsp::method_req(ty, &body[1..], &session) else {
            return false;
        };
        if own_url(&req.url) {
            return false;
        }
        let waiter = Waiter::Wtp {
            remote,
            rport,
            tid,
            head: method == Method::Head,
            sar: wtp::sar(h),
        };
        // whether the method names its own Accept: the browsers take theirs from the session
        let own_accept = wsp::method_req(ty, &body[1..], &[])
            .is_some_and(|(own, _)| own.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("accept")));
        let app = is_app(&req.headers, Some(own_accept));
        if self.fetch_wsp(now, &req, method, waiter, app) {
            self.hold_on(&e, tid);
        }
        true
    }

    /// Sends WAP-224's hold-on Ack for the initiator's Invoke `tid`, so the phone stops resending it while the Result
    /// waits.
    fn hold_on(&mut self, e: &Ends, tid: u16) {
        self.send_udp(e, &wtp::ack(tid));
    }

    /// The answer to DNS `query` from `e`'s far end for a name outside the zone: a kept resolution, or a server failure
    /// when no request fits; `None` when the host is asked.
    pub(crate) fn inet_dns(
        &mut self,
        now: u64,
        e: &Ends,
        query: &[u8],
        q: &dns::Query<'_>,
        name: &[u8],
    ) -> Option<Vec<u8>> {
        self.n_dns = self.n_dns.wrapping_add(1);
        // with the relay, the name's real address from the host: the phone connects to the site itself
        let relay = self.relay.is_some();
        if let Some(a) = self.relay.as_deref().and_then(|r| r.named(name, now)) {
            if a.is_none() {
                self.n_nxdomain = self.n_nxdomain.wrapping_add(1);
            }
            return Some(dns::answer(
                q,
                match a {
                    Some(a) => dns::Lookup::Found(a),
                    None => dns::Lookup::NoSuchName,
                },
            ));
        }
        if let Some(found) = self.inet.cached(name, now).filter(|_| !relay) {
            if !found {
                self.n_nxdomain = self.n_nxdomain.wrapping_add(1);
            }
            self.line(format_args!(
                "DNS  {} type {} -> {} (kept)",
                Text(name),
                q.qtype,
                if found {
                    "the operator's gateway"
                } else {
                    "no such name"
                }
            ));
            return Some(dns::answer(
                q,
                if found {
                    dns::Lookup::Found(GATEWAY)
                } else {
                    dns::Lookup::NoSuchName
                },
            ));
        }
        let query = query[..query.len().min(QUERY_MAX)].to_vec();
        let waiter = Waiter::Dns {
            remote: e.dst,
            rport: e.dst_port,
            query,
        };
        // a query for a name already asked: the newest query waits in its place
        let same = |p: &Pending| match &p.ask {
            Ask::Resolve { name: n } | Ask::Lookup { name: n } => {
                matches!(p.waiter, Waiter::Dns { .. }) && n.eq_ignore_ascii_case(name)
            }
            Ask::Fetch { .. } => false,
        };
        if let Some(p) = self.inet.pending.iter_mut().find(|p| same(p)) {
            p.waiter = waiter;
            return None;
        }
        let name = name[..name.len().min(NAME_MAX)].to_vec();
        let ask = if relay {
            Ask::Lookup { name }
        } else {
            Ask::Resolve { name }
        };
        if self.ask(now, ask, waiter, 0, Vec::new()) {
            None
        } else {
            Some(dns::server_failure(q))
        }
    }
}
