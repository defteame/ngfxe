// SPDX-License-Identifier: MPL-2.0

//! The requests to the host, each handed over once: the phone's request as the gateway sends it upstream (page
//! parameter off, headers bounded, the jar's `Cookie`), or as the phone made it with the content as served
//! ([`PASSED`]).

use super::*;

/// A phone header's value, trimmed and bounded; `None` when empty.
fn bounded(v: &[u8]) -> Option<Vec<u8>> {
    let v = v.trim_ascii();
    (!v.is_empty()).then(|| v[..v.len().min(PHONE_HEADER_MAX)].to_vec())
}

/// The jar's `Cookie` header, bounded: whole cookies up to [`HEADER_MAX`].
pub(super) fn cookie_header(c: &str) -> Vec<u8> {
    if c.len() <= HEADER_MAX {
        return c.as_bytes().to_vec();
    }
    let cut = c[..HEADER_MAX].rfind("; ").unwrap_or(0);
    c.as_bytes()[..cut].to_vec()
}

/// The phone's header `name` as sent upstream with the content as served: all its values joined as HTTP joins a
/// repeated header (cookies with `; `), up to [`HEADER_MAX`]; `None` when the phone sent none. A value WSP's decoder
/// could not name (`type70`, `mib2027`, `lang33`) is left out, since no site reads it.
fn passed(req: &gate::Req, name: &str) -> Option<Vec<u8>> {
    let cookie = name.eq_ignore_ascii_case("cookie");
    let sep = if cookie { "; " } else { ", " };
    // `wsph`'s prefix, per header, for a number it has no name for
    let numbered = match name {
        "Accept" => "type",
        "Accept-Charset" => "mib",
        "Accept-Language" => "lang",
        _ => "",
    };
    let unnamed = |v: &str| {
        !numbered.is_empty()
            && v.strip_prefix(numbered)
                .map(|d| d.split(';').next().unwrap_or(""))
                .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()))
    };
    let mut o = String::new();
    for (k, v) in &req.headers {
        // WSP's name for UAProf's header is `Profile` (WAP-230 table 39); HTTP's is `x-wap-profile`
        let same = k.eq_ignore_ascii_case(name)
            || (name.eq_ignore_ascii_case("x-wap-profile") && k.eq_ignore_ascii_case("profile"));
        let v = v.trim();
        if !same || v.is_empty() || unnamed(v) || !v.bytes().all(|c| c == b'\t' || (0x20..0x7F).contains(&c)) {
            continue;
        }
        if o.len() + sep.len() + v.len() > HEADER_MAX {
            break;
        }
        if !o.is_empty() {
            o.push_str(sep);
        }
        o.push_str(v);
    }
    (!o.is_empty()).then(|| o.into_bytes())
}

impl Network {
    /// Adds a pending request for `waiter`; `false` when there is no room and the caller must answer at once.
    pub(crate) fn ask(&mut self, now: u64, ask: Ask, waiter: Waiter, page: u16, accept: Vec<u8>) -> bool {
        if self.inet.pending.len() >= PENDING_MAX {
            self.inet.n_busy = self.inet.n_busy.wrapping_add(1);
            return false;
        }
        let id = self.inet.id();
        self.inet.n_asked = self.inet.n_asked.wrapping_add(1);
        match &ask {
            Ask::Fetch { method, url, .. } => {
                self.note(format_args!(
                    "the internet: request {id}: {} {}",
                    method.name(),
                    Text(url)
                ));
                self.line(format_args!("INET ask {id}: {} {}", method.name(), Text(url)));
            }
            Ask::Resolve { name } => {
                self.line(format_args!("INET ask {id}: resolve {}", Text(name)));
            }
            Ask::Lookup { name } => {
                self.line(format_args!("INET ask {id}: the address of {}", Text(name)));
            }
        }
        self.inet.pending.push(Pending {
            id,
            ask,
            waiter,
            asked_at: now,
            page,
            accept,
            announced: false,
        });
        true
    }

    /// Without the relay, a query that waits for a name's address waits for the name, and a CONNECT is answered: nothing
    /// carries it.
    pub(crate) fn lookups_gone(&mut self, now: u64) {
        for mut p in core::mem::take(&mut self.inet.pending) {
            match (&p.ask, &p.waiter) {
                (Ask::Lookup { name }, Waiter::Dns { .. }) => p.ask = Ask::Resolve { name: name.clone() },
                (Ask::Lookup { .. }, _) => {
                    self.inet_none(now, &p);
                    continue;
                }
                _ => {}
            }
            self.inet.pending.push(p);
        }
    }

    /// The requests not yet handed to the host, oldest first: each once, and after a load every one again. None
    /// without the internet port.
    pub fn take_requests(&mut self) -> Vec<Request> {
        if !self.inet.on {
            return Vec::new();
        }
        self.inet
            .pending
            .iter_mut()
            .filter(|p| !p.announced)
            .map(|p| {
                p.announced = true;
                Request {
                    id: p.id,
                    ask: p.ask.clone(),
                }
            })
            .collect()
    }

    /// Asks the host for `req` on behalf of `waiter`, as the gateway rewrites it (page parameter off, its headers, the
    /// jar's cookies) or, with the content as served, as the phone made it ([`Network::served_request`]). An app's
    /// request (`app`, `ngfxe_transcode::is_app`) keeps [`APP_ACCEPT`] for the content rules, which pass its answer as
    /// served. `false` when there was no room and the gateway answered 503 at once.
    pub(super) fn fetch_for(&mut self, now: u64, req: &gate::Req, method: Method, waiter: Waiter, app: bool) -> bool {
        let accept = if app {
            String::from(APP_ACCEPT)
        } else {
            gate::accept_of(req)
        };
        let (asked, page, hs) = if self.content == Content::Served {
            let (asked, hs) = Self::served_request(req, method, !matches!(waiter, Waiter::Http { .. }));
            if self.log {
                let said: Vec<(String, String)> = hs.iter().map(|(k, v)| (text(k), text(v))).collect();
                self.line(format_args!(
                    "INET as served: the phone's own headers upstream [{}]",
                    crate::wsph::line(&said)
                ));
            }
            (self.inet.upgraded(&asked), 0, hs)
        } else {
            let (asked, page) = url::take_page(&req.url);
            let asked = self.inet.upgraded(&asked);
            let mut hs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
            for name in ["User-Agent", "Accept-Language"] {
                if let Some(v) = req.header(name).and_then(|v| bounded(v.as_bytes())) {
                    hs.push((name.as_bytes().to_vec(), v));
                }
            }
            if method == Method::Post
                && let Some(v) = bounded(req.content_type.as_bytes())
            {
                hs.push((b"Content-Type".to_vec(), v));
            }
            hs.push((b"Accept".to_vec(), UPSTREAM_ACCEPT.as_bytes().to_vec()));
            if let Some(c) = self.jar.header(&asked) {
                let c = cookie_header(&c);
                if !c.is_empty() {
                    hs.push((b"Cookie".to_vec(), c));
                }
            }
            (asked, page, hs)
        };
        let ask = Ask::Fetch {
            method,
            url: asked.as_bytes().to_vec(),
            headers: hs,
            body: req.body[..req.body.len().min(POST_MAX)].to_vec(),
        };
        if self.ask(now, ask, waiter.clone(), page, accept.as_bytes().to_vec()) {
            return true;
        }
        let r = failure_page(&self.profile_of(&waiter, &accept), Failure::Busy, b"", &asked);
        self.deliver(now, &waiter, method, &asked, &r);
        false
    }

    /// The request upstream with the content as served: the phone's URL and headers ([`PASSED`], a Post's
    /// `Content-Type`). For a WSP browser (`wsp`) whose `Accept` names compiled WML but not WML text, the gateway adds
    /// `text/vnd.wap.wml`, since it compiles WML as a WAP gateway did \[S\]: the handsets' WSP `Accept` names
    /// `application/vnd.wap.wmlc` alone \[C\], so a site that honours `Accept` would send them no deck.
    fn served_request(req: &gate::Req, method: Method, wsp: bool) -> (String, Headers) {
        let mut hs: Headers = Vec::new();
        for name in PASSED {
            if let Some(mut v) = passed(req, name) {
                if wsp && name == "Accept" {
                    let a = text(&v);
                    if accepts(&a, "application/vnd.wap.wmlc")
                        && !accepts(&a, "text/vnd.wap.wml")
                        && v.len() + 18 <= HEADER_MAX
                    {
                        v.extend_from_slice(b", text/vnd.wap.wml");
                    }
                }
                hs.push((name.as_bytes().to_vec(), v));
            }
        }
        if method == Method::Post
            && let Some(v) = bounded(req.content_type.as_bytes())
        {
            hs.push((b"Content-Type".to_vec(), v));
        }
        (req.url.clone(), hs)
    }
}
