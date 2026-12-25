// SPDX-License-Identifier: MPL-2.0

//! A fetch's plan, apart from how its hops are sent: [`Plan::next`] gives the next hop or the answer under the
//! crate's rules (schemes, time, the `https://` try, redirects, cookies, the hosted policy). [`crate::Fetcher`] and
//! `ngfxe-gateway`'s client each send the hops their own way, under the same rules.

use std::sync::Arc;
use std::time::Duration;

use ngfxe_emu_proto::internet::file_max;

use crate::guard::{Hosted, dotted_v4, hosted_sendable};
use crate::{Limits, NetAnswer, NetFailed, NetFailure, NetMethod, NetOutcome, failed};

/// The longest `Set-Cookie` value passed back, octets (RFC 6265 §6.1: the least a user agent must keep) \[S\].
pub const COOKIE_MAX: usize = 4096;
/// The most `Set-Cookie` values passed back per page \[S\].
pub const COOKIES_MAX: usize = 16;

/// A hop to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hop {
    /// Its method.
    pub method: NetMethod,
    /// The URL (`https://` on the upgraded try).
    pub url: String,
    /// The sendable headers: `Cookie` only to the asked site, and only [`hosted_sendable`] ones when hosted.
    pub headers: Vec<(String, String)>,
    /// Its body.
    pub body: Vec<u8>,
    /// The fetch's time left: this hop's bound.
    pub left: Duration,
    /// The longest wait to connect, TLS included (shorter on the upgraded try).
    pub connect: Duration,
    /// The longest body read, octets (past it: [`NetFailure::TooLarge`]).
    pub body_max: u64,
}

/// A hop's response, as its sender read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Got {
    /// Its status.
    pub status: u16,
    /// Its `Location`.
    pub location: Option<String>,
    /// Its `Content-Type` (empty: none).
    pub content_type: String,
    /// Its body (empty for a `HEAD` or a redirect: [`reads_body`]).
    pub body: Vec<u8>,
    /// Its `Set-Cookie` values, as received.
    pub set_cookies: Vec<String>,
}

/// Whether a response's body is read: not for a `HEAD` or a redirect.
#[must_use]
pub fn reads_body(method: NetMethod, status: u16) -> bool {
    method != NetMethod::Head && !(300..400).contains(&status)
}

/// What [`Plan::next`] returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Send this hop, and give its result to the next [`Plan::next`].
    Send(Hop),
    /// The fetch's answer.
    Done(NetAnswer),
}

/// One fetch's plan.
#[derive(Debug)]
pub struct Plan {
    id: u32,
    limits: Limits,
    hosted: Option<Arc<Hosted>>,
    /// The asked site (over TLS, host): the only site the gateway's cookies go to.
    origin: Option<(bool, String)>,
    method: NetMethod,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    redirects: u8,
    /// The `https://` try of an `http://` URL.
    upgrade: bool,
    /// The URL of the hop sent, whose result comes next.
    at: Option<String>,
}

/// A header the request may carry: a token name, a visible value.
fn sendable(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
        && value.bytes().all(|c| c == b'\t' || (0x20..0x7F).contains(&c))
        && !name.eq_ignore_ascii_case("host")
        && !name.eq_ignore_ascii_case("content-length")
        && !name.eq_ignore_ascii_case("accept-encoding")
        && !name.eq_ignore_ascii_case("connection")
}

impl Plan {
    /// The plan for fetch `id`, within `limits`, under a server's `hosted` policy when given.
    #[must_use]
    pub fn new(
        id: u32,
        method: NetMethod,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        mut limits: Limits,
        hosted: Option<Arc<Hosted>>,
    ) -> Plan {
        // the phone by its `User-Agent`: one that takes longer files than every phone does is brought them
        let agent = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("user-agent"));
        if let Some(n) = agent.and_then(|(_, v)| file_max(v.as_bytes())) {
            limits.body = limits.body.max(n as u64);
        }
        Plan {
            id,
            limits,
            hosted,
            origin: site(url),
            method,
            url: url.to_owned(),
            headers: headers.to_vec(),
            body: body.to_vec(),
            redirects: 0,
            upgrade: limits.https_first && upgraded(url).is_some(),
            at: None,
        }
    }

    /// The next step, given the time `elapsed` and the last hop's result (none at the start).
    pub fn next(&mut self, elapsed: Duration, last: Option<Result<Got, NetFailed>>) -> Step {
        if let (Some(result), Some(at)) = (last, self.at.take())
            && let Some(done) = self.took(result, &at)
        {
            return Step::Done(done);
        }
        let id = self.id;
        let lower = self.url.to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return Step::Done(failed(
                id,
                NetFailure::Blocked,
                format!("{}: only http and https are fetched", self.url),
            ));
        }
        let left = self.limits.time.saturating_sub(elapsed);
        if left.is_zero() {
            return Step::Done(failed(
                id,
                NetFailure::Timeout,
                format!("{}: no page in {:?}", self.url, self.limits.time),
            ));
        }
        let at = match upgraded(&self.url) {
            Some(u) if self.upgrade => u,
            _ => self.url.clone(),
        };
        if let Some(h) = &self.hosted
            && let Err(NetFailed { why, detail }) = h.hop(&at)
        {
            return Step::Done(failed(id, why, detail));
        }
        let cookies = match (&self.origin, site(&at)) {
            (Some((tls, host)), Some((hop_tls, hop))) => *host == hop && (hop_tls || !tls),
            _ => false,
        };
        let hosted = self.hosted.is_some();
        let headers = self
            .headers
            .iter()
            .filter(|(k, v)| {
                sendable(k, v) && (cookies || !k.eq_ignore_ascii_case("cookie")) && (!hosted || hosted_sendable(k))
            })
            .cloned()
            .collect();
        let connect = if self.upgrade {
            self.limits.connect.min(Duration::from_secs(4))
        } else {
            self.limits.connect
        };
        self.at = Some(at.clone());
        Step::Send(Hop {
            method: self.method,
            url: at,
            headers,
            body: self.body.clone(),
            left,
            connect: connect.min(left),
            body_max: self.limits.body,
        })
    }

    /// The fetch's answer after the hop to `at`, or none when another hop follows.
    fn took(&mut self, result: Result<Got, NetFailed>, at: &str) -> Option<NetAnswer> {
        let id = self.id;
        let got = match result {
            Ok(g) => g,
            Err(NetFailed { why, detail: words }) => {
                if self.upgrade && why != NetFailure::Blocked && why != NetFailure::NoSuchName {
                    // no TLS (or a broken one): fetch the URL as asked
                    self.upgrade = false;
                    return None;
                }
                if self.hosted.is_some() && matches!(why, NetFailure::Blocked | NetFailure::NoSuchName) {
                    // the guard refuses an address the URL names: say only that (it reveals nothing the URL did
                    // not)
                    if why == NetFailure::Blocked && site(at).is_some_and(|(_, h)| dotted_v4(&h).is_some()) {
                        return Some(failed(
                            id,
                            NetFailure::Blocked,
                            format!("{at}: not an address of the public internet"),
                        ));
                    }
                    // one answer for a name that does not resolve and one the guard refuses, so the gateway
                    // reveals nothing about its own network
                    return Some(no_such_site(id, at));
                }
                return Some(failed(id, why, format!("{at}: {words}")));
            }
        };
        if (300..400).contains(&got.status)
            && got.status != 304
            && let Some(loc) = &got.location
        {
            let next = crate::resolve(at, loc);
            // the upgraded try redirected back to http://: fetch the plain page as asked
            if self.upgrade && next.eq_ignore_ascii_case(&self.url) {
                self.upgrade = false;
                return None;
            }
            self.redirects += 1;
            if self.redirects > self.limits.redirects {
                return Some(failed(
                    id,
                    NetFailure::Redirects,
                    format!("{}: more than {} redirects", self.url, self.limits.redirects),
                ));
            }
            if self.method == NetMethod::Post && matches!(got.status, 301..=303) {
                self.method = NetMethod::Get;
                self.body.clear();
            }
            self.upgrade = self.limits.https_first && upgraded(&next).is_some();
            self.url = next;
            return None;
        }
        Some(NetAnswer {
            id,
            outcome: NetOutcome::Page {
                status: got.status,
                url: at.to_owned(),
                content_type: got.content_type,
                body: got.body,
                set_cookies: got
                    .set_cookies
                    .into_iter()
                    .filter(|v| v.len() <= COOKIE_MAX)
                    .take(COOKIES_MAX)
                    .collect(),
            },
        })
    }
}

/// A hosted fetch's answer for a name that does not resolve or resolves only where the guard refuses.
fn no_such_site(id: u32, url: &str) -> NetAnswer {
    let host = site(url).map_or_else(String::new, |(_, h)| h);
    failed(id, NetFailure::NoSuchName, format!("{host}: no such site"))
}

/// An `http://` URL as `https://`, when it names no port or port 80.
fn upgraded(url: &str) -> Option<String> {
    if url.len() <= 7 || !url[..7].eq_ignore_ascii_case("http://") {
        return None;
    }
    let rest = &url[7..];
    let k = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (auth, tail) = rest.split_at(k);
    let (host, port) = match auth.rfind(']') {
        Some(end) => (&auth[..=end], auth[end + 1..].strip_prefix(':')),
        None => match auth.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (auth, None),
        },
    };
    match port {
        None | Some("" | "80") => Some(format!("https://{host}{tail}")),
        Some(_) => None,
    }
}

/// A URL's site: over TLS, and its host (lower case, no user or port).
fn site(url: &str) -> Option<(bool, String)> {
    let a = ngfxe_host::url::Authority::of(url);
    let scheme = a.scheme?;
    let host = match a.host_port.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => a.host_port.split(':').next()?,
    };
    Some((scheme.eq_ignore_ascii_case("https"), host.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(status: u16, location: Option<&str>) -> Got {
        Got {
            status,
            location: location.map(str::to_owned),
            content_type: String::from("text/plain"),
            body: b"x".to_vec(),
            set_cookies: Vec::new(),
        }
    }

    fn send(s: Step) -> Hop {
        match s {
            Step::Send(h) => h,
            Step::Done(a) => panic!("{a:?}"),
        }
    }

    #[test]
    fn a_plan_sends_hops_follows_redirects_and_answers() {
        let headers = vec![
            (String::from("Cookie"), String::from("a=1")),
            (String::from("Host"), String::from("evil")),
            (String::from("Accept"), String::from("*/*")),
        ];
        let mut p = Plan::new(
            7,
            NetMethod::Post,
            "http://a.example/x",
            &headers,
            b"b",
            crate::LIMITS,
            None,
        );
        let h = send(p.next(Duration::ZERO, None));
        assert_eq!(
            (h.method, h.url.as_str(), h.body.as_slice()),
            (NetMethod::Post, "http://a.example/x", &b"b"[..])
        );
        assert_eq!(
            h.headers,
            [
                (String::from("Cookie"), String::from("a=1")),
                (String::from("Accept"), String::from("*/*"))
            ],
            "Host never sent"
        );
        // a 303 to another site: GET, no body, no cookie
        let h = send(p.next(Duration::from_secs(1), Some(Ok(page(303, Some("http://b.example/y"))))));
        assert_eq!(
            (h.method, h.url.as_str(), h.body.len()),
            (NetMethod::Get, "http://b.example/y", 0)
        );
        assert!(
            h.headers.iter().all(|(k, _)| k != "Cookie"),
            "the cookie stays with its site"
        );
        assert_eq!(h.left, crate::LIMITS.time - Duration::from_secs(1));
        match p.next(Duration::from_secs(2), Some(Ok(page(200, None)))) {
            Step::Done(NetAnswer {
                id: 7,
                outcome: NetOutcome::Page { status: 200, url, .. },
            }) => assert_eq!(url, "http://b.example/y"),
            s => panic!("{s:?}"),
        }
        // out of time: a timeout; then a scheme not fetched
        let mut p = Plan::new(1, NetMethod::Get, "http://a.example/", &[], b"", crate::LIMITS, None);
        assert!(matches!(
            p.next(crate::LIMITS.time, None),
            Step::Done(NetAnswer {
                outcome: NetOutcome::Failed {
                    why: NetFailure::Timeout,
                    ..
                },
                ..
            })
        ));
        let mut p = Plan::new(1, NetMethod::Get, "ftp://a.example/", &[], b"", crate::LIMITS, None);
        assert!(matches!(p.next(Duration::ZERO, None), Step::Done(_)));
    }

    /// A Symbian phone, told by its `User-Agent`, is brought the longer files it takes; every other keeps the limit.
    #[test]
    fn a_symbian_phone_is_brought_longer_files() {
        use ngfxe_emu_proto::internet::{PAGE_MAX, SYMBIAN_FILE_MAX};
        let of = |agent: &str| {
            let headers = [(String::from("User-Agent"), String::from(agent))];
            let mut p = Plan::new(
                1,
                NetMethod::Get,
                "http://a.example/x.sis",
                &headers,
                b"",
                crate::LIMITS,
                None,
            );
            send(p.next(Duration::ZERO, None)).body_max
        };
        assert_eq!(
            of("Phone/1.0 SymbianOS/7.0s Series60/2.0 Profile/MIDP-2.0 Configuration/CLDC-1.0"),
            SYMBIAN_FILE_MAX as u64
        );
        for agent in ["Phone/2.0 Profile/MIDP-2.0 Configuration/CLDC-1.1", ""] {
            assert_eq!(of(agent), PAGE_MAX as u64, "{agent}");
        }
    }

    #[test]
    fn the_upgraded_try_falls_back_to_the_asked_url() {
        let limits = Limits {
            https_first: true,
            ..crate::LIMITS
        };
        let mut p = Plan::new(1, NetMethod::Get, "http://a.example/", &[], b"", limits, None);
        let h = send(p.next(Duration::ZERO, None));
        assert_eq!(h.url, "https://a.example/");
        assert!(h.connect <= Duration::from_secs(4), "the upgraded try gives up sooner");
        let h = send(p.next(Duration::ZERO, Some(Err(NetFailed::new(NetFailure::Tls, "no TLS")))));
        assert_eq!(h.url, "http://a.example/");
        // one redirect too many
        let mut p = Plan::new(1, NetMethod::Get, "http://a.example/0", &[], b"", crate::LIMITS, None);
        let _ = send(p.next(Duration::ZERO, None));
        for k in 1..=5 {
            let _ = send(p.next(Duration::ZERO, Some(Ok(page(302, Some(&format!("/{k}")))))));
        }
        assert!(matches!(
            p.next(Duration::ZERO, Some(Ok(page(302, Some("/6"))))),
            Step::Done(NetAnswer {
                outcome: NetOutcome::Failed {
                    why: NetFailure::Redirects,
                    ..
                },
                ..
            })
        ));
    }

    #[test]
    fn a_pages_cookies_are_bounded() {
        let mut p = Plan::new(1, NetMethod::Get, "http://a.example/", &[], b"", crate::LIMITS, None);
        let _ = send(p.next(Duration::ZERO, None));
        let mut g = page(200, None);
        g.set_cookies = (0..20).map(|k| format!("c{k}=1")).collect();
        g.set_cookies.insert(0, "x".repeat(COOKIE_MAX + 1));
        match p.next(Duration::ZERO, Some(Ok(g))) {
            Step::Done(NetAnswer {
                outcome: NetOutcome::Page { set_cookies, .. },
                ..
            }) => assert_eq!(set_cookies.len(), COOKIES_MAX),
            s => panic!("{s:?}"),
        }
    }
}
