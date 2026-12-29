// SPDX-License-Identifier: MPL-2.0

//! The host's answers delivered to their waiters, the retry over `https://` with the content as served, and the
//! gateway's 504 when a wait runs out.

use super::*;

/// `u`, an `http://` URL on port 80 with no user info, as `https://`; `None` for any other URL.
fn over_https(u: &[u8]) -> Option<Vec<u8>> {
    if u.len() <= 7 || !u[..7].eq_ignore_ascii_case(b"http://") {
        return None;
    }
    let rest = &u[7..];
    let end = rest
        .iter()
        .position(|&c| matches!(c, b'/' | b'?' | b'#'))
        .unwrap_or(rest.len());
    let auth = &rest[..end];
    let port = auth.iter().rposition(|&c| c == b':').map(|k| &auth[k + 1..]);
    if auth.is_empty() || auth.contains(&b'@') || !matches!(port, None | Some(b"" | b"80")) {
        return None;
    }
    let host = port.map_or(auth, |p| &auth[..auth.len() - p.len() - 1]);
    let mut o = Vec::from(&b"https://"[..]);
    o.extend_from_slice(host);
    o.extend_from_slice(&rest[end..]);
    Some(o)
}

/// The type of the file at `url`, whose site served `body` as `ct`: what its name's extension stands for \[S\], where
/// the site says nothing of it (no type, `application/octet-stream`). A kind the site does give is kept, whatever the
/// name says; but a server of the time served all it did not know as `text/plain`, so that one gives way where the name
/// and the content agree ([`holds`]). The phone chooses its program, its folder and the file's own name by the type
/// \[C:run: the 6230 05.50 keeps a tone served as `application/octet-stream` as `tune.EXT` and cannot play it\].
fn told_type<'a>(url: &str, ct: &'a str, body: &[u8]) -> &'a str {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let named = type_of_name(path.rsplit('/').next().unwrap_or_default());
    let said = ct.split(';').next().unwrap_or_default().trim();
    match (said.to_ascii_lowercase().as_str(), named) {
        ("" | "application/octet-stream" | "binary/octet-stream" | "application/x-unknown", Some(t)) => t,
        ("text/plain", Some(t)) if holds(body, t) => t,
        _ => ct,
    }
}

/// Whether `body`, served as plain text, is a file of type `t` all the same: a Java app's descriptor, a contact card
/// or a calendar entry by its own words, and any type that isn't text by a control character no text has.
fn holds(body: &[u8], t: &str) -> bool {
    let head = &body[..body.len().min(1024)];
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head).trim_ascii_start();
    let line = |of: &[u8]| head.split(|&c| matches!(c, b'\r' | b'\n')).any(|l| l.starts_with(of));
    match t {
        "text/vnd.sun.j2me.app-descriptor" => line(b"MIDlet-Name:") || line(b"MIDlet-Jar-URL:"),
        "text/x-vcard" => head.starts_with(b"BEGIN:VCARD"),
        "text/x-vcalendar" | "text/calendar" => head.starts_with(b"BEGIN:VCALENDAR"),
        _ if t.starts_with("text/") => false,
        _ => head
            .iter()
            .any(|&c| c < 0x20 && !matches!(c, b'\t' | b'\n' | b'\r' | 0x0C | 0x1B)),
    }
}

/// Whether `a` and `b` name the same resource, ignoring `http`/`https`, the host's case, default ports and an empty
/// path's `/`.
pub(super) fn same_resource(a: &[u8], b: &[u8]) -> bool {
    fn norm(u: &[u8]) -> Vec<u8> {
        let rest = if u.len() >= 8 && u[..8].eq_ignore_ascii_case(b"https://") {
            &u[8..]
        } else if u.len() >= 7 && u[..7].eq_ignore_ascii_case(b"http://") {
            &u[7..]
        } else {
            u
        };
        let slash = rest.iter().position(|&c| c == b'/').unwrap_or(rest.len());
        let mut o = rest[..slash].to_ascii_lowercase();
        for p in [&b":80"[..], b":443"] {
            if o.ends_with(p) {
                o.truncate(o.len() - p.len());
            }
        }
        if slash == rest.len() {
            o.push(b'/');
        } else {
            o.extend_from_slice(&rest[slash..]);
        }
        o
    }
    norm(a) == norm(b)
}

impl Network {
    /// Applies the host's answer at `now` to its waiter; `false` when nothing waits (too late, not this network's
    /// request, or no internet port), and the caller does not log it.
    pub fn internet_answer(&mut self, now: u64, a: &Answer) -> bool {
        if !self.inet.on {
            return false;
        }
        let Some(k) = self.inet.pending.iter().position(|p| p.id == a.id) else {
            self.inet.n_late = self.inet.n_late.wrapping_add(1);
            return false;
        };
        let p = self.inet.pending.remove(k);
        if let Some(p) = self.ask_over_https(p, &a.outcome) {
            self.settle(now, p, &a.outcome);
            self.poll_tcp(now);
        }
        true
    }

    /// With the content as served, asks `p` again over `https://` under a new id when `o` says its plain `http://`
    /// fetch found nobody (refused, or a GET or HEAD timed out; a timed-out Post may have been taken). The waiter and
    /// start time stay, so [`WAIT_MS`] bounds both tries. `Some(p)` for any other request.
    fn ask_over_https(&mut self, mut p: Pending, o: &Outcome) -> Option<Pending> {
        if self.content != Content::Served {
            return Some(p);
        }
        let nobody = match (o, &p.ask) {
            (
                Outcome::Failed {
                    why: Failure::Refused, ..
                },
                Ask::Fetch { .. },
            ) => true,
            (
                Outcome::Failed {
                    why: Failure::Timeout, ..
                },
                Ask::Fetch { method, .. },
            ) => *method != Method::Post,
            _ => false,
        };
        let Ask::Fetch { url, method, .. } = &mut p.ask else {
            return Some(p);
        };
        let Some(secure) = over_https(url).filter(|u| nobody && u.len() <= URL_MAX) else {
            return Some(p);
        };
        let (was, method) = (p.id, *method);
        *url = secure;
        let id = self.inet.id();
        self.inet.n_asked = self.inet.n_asked.wrapping_add(1);
        self.inet.n_failed = self.inet.n_failed.wrapping_add(1);
        if let Ask::Fetch { url, .. } = &p.ask {
            self.note(format_args!(
                "the internet: request {id}: {} {} (request {was} found nobody over http)",
                method.name(),
                Text(url)
            ));
            self.line(format_args!(
                "INET ask {id}: {} {} (request {was} found nobody over http)",
                method.name(),
                Text(url)
            ));
        }
        p.id = id;
        p.announced = false;
        self.inet.pending.push(p);
        None
    }

    /// Reads the requests of a snapshot whose network had the internet port, on a network without it, and answers those
    /// that wait as the operator's gateway answers for other sites: its page for one, no such name for the other.
    pub fn inet_gone(&mut self, now: u64, v: &mut dyn Visitor) {
        let mut was = Port::default();
        was.visit(v);
        if !v.ok() {
            return;
        }
        for p in was.pending {
            self.inet_none(now, &p);
        }
    }

    /// Answers `p` at `now` without the internet.
    pub(crate) fn inet_none(&mut self, now: u64, p: &Pending) {
        if let Waiter::Dns { remote, rport, query } = &p.waiter {
            self.dns_reply(*remote, *rport, query, Some(dns::Lookup::NoSuchName));
            return;
        }
        let (url, method) = match &p.ask {
            Ask::Fetch { url, method, .. } => (text(url), *method),
            Ask::Resolve { name } | Ask::Lookup { name } => (text(name), Method::Get),
        };
        let lines = ["This network is not connected to the internet."];
        let profile = self.profile_of(&p.waiter, &text(&p.accept));
        let mut r = resp_of(notice(&profile, 502, "No internet", &lines, Some(&url)));
        r.what = String::from(Failure::Off.name());
        self.deliver(now, &p.waiter, method, &url, &r);
    }

    /// Answers the requests whose wait ran out by `now` with the gateway's 504.
    pub(crate) fn inet_poll(&mut self, now: u64) {
        let wait = WAIT_MS * self.ticks_ms();
        while let Some(k) = self.inet.pending.iter().position(|p| now >= p.asked_at + wait) {
            let p = self.inet.pending.remove(k);
            self.inet.n_timeouts = self.inet.n_timeouts.wrapping_add(1);
            let detail = alloc::format!("No answer from the internet in {} s.", WAIT_MS / 1000).into_bytes();
            self.settle(
                now,
                p,
                &Outcome::Failed {
                    why: Failure::Timeout,
                    detail,
                },
            );
        }
    }

    /// Answers the query in `w` for `name` from outcome `o`, keeping a name found or missing.
    fn settle_name(&mut self, now: u64, id: u32, name: &[u8], w: &Waiter, o: &Outcome) {
        let Waiter::Dns { remote, rport, query } = w else {
            return;
        };
        let found = match o {
            Outcome::Resolved | Outcome::Address { .. } | Outcome::Page { .. } => Some(true),
            Outcome::Failed {
                why: Failure::NoSuchName,
                ..
            } => Some(false),
            Outcome::Failed { .. } => None,
        };
        if let Some(f) = found {
            self.inet.keep(name, f, dns::until(now, self.ticks_ms()));
        } else {
            self.inet.n_failed = self.inet.n_failed.wrapping_add(1);
        }
        self.line(format_args!(
            "INET answer {id}: {} -> {}",
            Text(name),
            match found {
                Some(true) => "exists: the operator's gateway",
                Some(false) => "no such name",
                None => "failed: server failure",
            }
        ));
        let a = found.map(|f| {
            if f {
                dns::Lookup::Found(GATEWAY)
            } else {
                dns::Lookup::NoSuchName
            }
        });
        self.dns_reply(*remote, *rport, query, a);
    }

    /// Answers the query in `w` for `name` from address outcome `o` (the relay's `Ask::Lookup`): the address or "no
    /// such name" (both kept), or a server failure.
    fn settle_address(&mut self, now: u64, id: u32, name: &[u8], w: &Waiter, o: &Outcome) {
        let Waiter::Dns { remote, rport, query } = w else {
            return;
        };
        let found = match o {
            Outcome::Address { addr } => Some(Some(*addr)),
            Outcome::Failed {
                why: Failure::NoSuchName,
                ..
            } => Some(None),
            _ => None,
        };
        match found {
            Some(a) => self.relay_keep(now, name, a),
            None => self.inet.n_failed = self.inet.n_failed.wrapping_add(1),
        }
        self.line(format_args!(
            "INET answer {id}: {} -> {}",
            Text(name),
            match found {
                Some(Some(a)) => alloc::format!("{}", core::net::Ipv4Addr::from(a)),
                Some(None) => String::from("no such name"),
                None => String::from("failed: server failure"),
            }
        ));
        let a = found.map(|a| a.map_or(dns::Lookup::NoSuchName, dns::Lookup::Found));
        self.dns_reply(*remote, *rport, query, a);
    }

    /// Sends the DNS answer `a` (an address, "no such name", counted, or `None` for a server failure) to the resolver
    /// at `remote:rport` for `query`; nothing for a query that does not parse.
    fn dns_reply(&mut self, remote: [u8; 4], rport: u16, query: &[u8], a: Option<dns::Lookup>) {
        let mut nb = [0u8; NAME_MAX + 1];
        let Some(Ok(q)) = dns::parse_query(query, &mut nb) else {
            return;
        };
        let ans = match a {
            Some(dns::Lookup::NoSuchName) => {
                self.n_nxdomain = self.n_nxdomain.wrapping_add(1);
                dns::answer(&q, dns::Lookup::NoSuchName)
            }
            Some(found) => dns::answer(&q, found),
            None => dns::server_failure(&q),
        };
        let e = Ends {
            src: GATEWAY,
            dst: remote,
            src_port: crate::PORT_DNS,
            dst_port: rport,
        };
        self.send_udp(&e, &ans);
    }

    /// The profile of the browser that waits as `w` and sent `accept`: over WSP, kept to what its session takes.
    pub(super) fn profile_of(&self, w: &Waiter, accept: &str) -> Profile {
        match *w {
            Waiter::Wtp { remote, rport, sar, .. } => {
                Profile::of(true, accept).within(self.wap.room(remote, rport, sar))
            }
            Waiter::WspCl { .. } => Profile::of(true, accept).within(wsp::ROOM_CL),
            Waiter::Http { .. } | Waiter::Dns { .. } => Profile::of(false, accept),
        }
    }

    /// Answers request `p` with outcome `o`.
    fn settle(&mut self, now: u64, p: Pending, o: &Outcome) {
        let id = p.id;
        let (asked, method) = match &p.ask {
            Ask::Resolve { name } => return self.settle_name(now, id, name, &p.waiter, o),
            Ask::Lookup { name } if matches!(p.waiter, Waiter::Http { .. }) => {
                let found = match o {
                    Outcome::Address { addr } => Ok(*addr),
                    Outcome::Failed { why, .. } => Err(*why),
                    _ => Err(Failure::Other),
                };
                return self.tunnel_found(now, id, name, &p.waiter, found);
            }
            Ask::Lookup { name } => return self.settle_address(now, id, name, &p.waiter, o),
            Ask::Fetch { url, method, .. } => (text(url), *method),
        };
        // the phone by its `User-Agent`, which every request carries upstream: the longest file it is given
        let long = match &p.ask {
            Ask::Fetch { headers, .. } => headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(b"user-agent"))
                .and_then(|(_, v)| file_max(v)),
            _ => None,
        };
        let mut profile = self.profile_of(&p.waiter, &text(&p.accept));
        if let Some(n) = long {
            profile = profile.taking(n);
        }
        let r = match o {
            Outcome::Page {
                status,
                url: at,
                content_type,
                body,
                set_cookies,
            } if self.content == Content::Served => {
                self.inet.n_octets = self.inet.n_octets.wrapping_add(body.len() as u64);
                let at = if at.is_empty() { asked.clone() } else { text(at) };
                let ct = text(content_type);
                if !same_resource(asked.as_bytes(), at.as_bytes()) {
                    // the host followed redirects to another resource (the logged answer has no `Location`): the phone
                    // gets the gateway's 302 (`https://` written `http://`) and asks again. A site that moved it to
                    // `https://` by the way is asked there then: over `http://` it would move it once more, without end
                    // where the new address differs each time
                    self.inet.learn(asked.as_bytes(), at.as_bytes());
                    let up = Upstream {
                        url: &asked,
                        status: 302,
                        content_type: "",
                        encoding: "",
                        location: &at,
                        body: &[],
                    };
                    resp_of(for_phone(&up, 0, &profile))
                } else if body.len() > long.unwrap_or(PAGE_MAX) {
                    self.inet.n_failed = self.inet.n_failed.wrapping_add(1);
                    failure_page(&profile, Failure::TooLarge, b"", &asked)
                } else {
                    self.inet.n_pages = self.inet.n_pages.wrapping_add(1);
                    let up = Upstream {
                        url: &at,
                        status: *status,
                        content_type: &ct,
                        encoding: "",
                        location: "",
                        body,
                    };
                    let mut a = as_served(&up, &profile);
                    // the phone keeps the site's cookies; the jar is not used
                    for c in set_cookies.iter().take(SET_COOKIES_MAX) {
                        a.headers.push((String::from("Set-Cookie"), text(c)));
                    }
                    // the page came over `https://` from the address the phone asked over `http://`
                    if at.len() > 8
                        && at.as_bytes()[..8].eq_ignore_ascii_case(b"https://")
                        && (over_https(asked.as_bytes()).is_some() || self.inet.moved(asked.as_bytes()))
                    {
                        a.what.push_str(", over the site's https");
                    }
                    resp_of(a)
                }
            }
            Outcome::Page {
                status,
                url: at,
                content_type,
                body,
                set_cookies,
            } => {
                self.inet.n_octets = self.inet.n_octets.wrapping_add(body.len() as u64);
                let at = if at.is_empty() { asked.clone() } else { text(at) };
                // the gateway's jar keeps the site's cookies; the phone never sees them
                for c in set_cookies.iter().take(SET_COOKIES_MAX) {
                    self.jar.set(&at, &text(c));
                }
                self.inet.learn(asked.as_bytes(), at.as_bytes());
                let ct = text(content_type);
                let ct = if profile.is_app() {
                    &ct
                } else {
                    told_type(&at, &ct, body)
                };
                let up = if same_resource(asked.as_bytes(), at.as_bytes()) {
                    self.inet.n_pages = self.inet.n_pages.wrapping_add(1);
                    Upstream {
                        url: &at,
                        status: *status,
                        content_type: ct,
                        encoding: "",
                        location: "",
                        body,
                    }
                } else {
                    // the host followed redirects to another resource: the phone follows too, so relative links resolve
                    Upstream {
                        url: &asked,
                        status: 302,
                        content_type: "",
                        encoding: "",
                        location: &at,
                        body: &[],
                    }
                };
                resp_of(for_phone(&up, p.page, &profile))
            }
            Outcome::Resolved | Outcome::Address { .. } => {
                failure_page(&profile, Failure::Other, b"The host sent an unexpected answer.", &asked)
            }
            Outcome::Failed { why, detail } => {
                self.inet.n_failed = self.inet.n_failed.wrapping_add(1);
                failure_page(&profile, *why, detail, &asked)
            }
        };
        let r = r.to(&profile, matches!(p.waiter, Waiter::Http { old: true, .. }));
        self.line(format_args!(
            "INET answer {id}: {asked} -> {} {}, {} octets ({})",
            r.status,
            r.content_type,
            r.body.len(),
            r.what
        ));
        self.deliver(now, &p.waiter, method, &asked, &r);
    }
}
