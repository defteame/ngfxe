// SPDX-License-Identifier: MPL-2.0

//! The network client, [`Fetcher`].

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use ngfxe_http::{Known, Roots, Trust};

use crate::plan::{Got, Hop, Plan, Step, reads_body};
use crate::{Internet, Limits, NetAnswer, NetAsk, NetFailed, NetFailure, NetMethod, NetOutcome, NetRequest, failed};

/// The HTTP client. Its agent follows no redirect: the fetch's plan does, to upgrade and count them.
pub struct Fetcher {
    agent: ureq::Agent,
    limits: Limits,
    known: Known,
}

/// A ureq error as a failure, in words that say so where this host has no certificates to trust.
fn failure(e: &ureq::Error, known: &Known) -> NetFailed {
    let words = known.said(e);
    let why = match e {
        ureq::Error::HostNotFound => NetFailure::NoSuchName,
        ureq::Error::Timeout(_) => NetFailure::Timeout,
        ureq::Error::Io(io) => match io.kind() {
            std::io::ErrorKind::TimedOut => NetFailure::Timeout,
            _ => NetFailure::Refused,
        },
        ureq::Error::ConnectionFailed => NetFailure::Refused,
        ureq::Error::BodyExceedsLimit(_) => NetFailure::TooLarge,
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => NetFailure::Redirects,
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) | ureq::Error::TlsRequired => {
            NetFailure::Tls
        }
        _ => NetFailure::Other,
    };
    NetFailed::new(why, words)
}

impl Fetcher {
    /// A fetcher within `limits`, with no guard, trusting what the system does.
    #[must_use]
    pub fn new(limits: Limits) -> Fetcher {
        Fetcher::trusting(limits, &Trust::System)
    }

    /// The same, trusting `trust`'s roots.
    #[must_use]
    pub fn trusting(limits: Limits, trust: &Trust) -> Fetcher {
        let known = trust.known();
        let agent = ureq::Agent::new_with_config(Fetcher::config(limits, &known.roots));
        Fetcher { agent, limits, known }
    }

    /// The agent's configuration: rustls on ring over `roots` (`ngfxe-http`'s). With none, every HTTPS site is refused,
    /// never trusted blindly.
    fn config(limits: Limits, roots: &Roots) -> ureq::config::Config {
        let tls = ngfxe_http::tls_config(Arc::clone(roots));
        ureq::Agent::config_builder()
            .timeout_connect(Some(limits.connect))
            .timeout_global(Some(limits.time))
            .http_status_as_error(false)
            .accept_encoding("identity")
            .user_agent(concat!("ngfxe-gateway/", env!("CARGO_PKG_VERSION")))
            .max_redirects(0)
            .save_redirect_history(false)
            .proxy(None)
            .tls_config(tls)
            .build()
    }

    /// Sends one hop of the plan ([`crate::plan`]), following no redirect.
    fn once(&self, hop: &Hop) -> Result<Got, ureq::Error> {
        let resp = match hop.method {
            NetMethod::Get | NetMethod::Head => {
                let mut r = if hop.method == NetMethod::Get {
                    self.agent.get(&hop.url)
                } else {
                    self.agent.head(&hop.url)
                };
                for (k, v) in &hop.headers {
                    r = r.header(k.as_str(), v.as_str());
                }
                r.config()
                    .timeout_global(Some(hop.left))
                    .timeout_connect(Some(hop.connect))
                    .build()
                    .call()?
            }
            NetMethod::Post => {
                let mut r = self.agent.post(&hop.url);
                for (k, v) in &hop.headers {
                    r = r.header(k.as_str(), v.as_str());
                }
                r.config()
                    .timeout_global(Some(hop.left))
                    .timeout_connect(Some(hop.connect))
                    .build()
                    .send(&hop.body[..])?
            }
        };
        let status = resp.status().as_u16();
        let h = |n: &str| resp.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let location = h("location");
        let content_type = h("content-type").unwrap_or_default();
        let set_cookies = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .map(str::to_owned)
            .collect();
        let body = if reads_body(hop.method, status) {
            ngfxe_http::read_whole(resp.into_body(), hop.body_max)?
        } else {
            Vec::new()
        };
        Ok(Got {
            status,
            location,
            content_type,
            body,
            set_cookies,
        })
    }

    /// Fetches a page, sending the plan's hops with this agent.
    fn fetch(&self, id: u32, method: NetMethod, url: &str, headers: &[(String, String)], body: &[u8]) -> NetAnswer {
        let start = Instant::now();
        let mut plan = Plan::new(id, method, url, headers, body, self.limits, None);
        let mut last = None;
        loop {
            match plan.next(start.elapsed(), last.take()) {
                Step::Done(a) => return a,
                Step::Send(hop) => last = Some(self.once(&hop).map_err(|e| failure(&e, &self.known))),
            }
        }
    }

    /// A name: whether it resolves.
    fn lookup(&self, id: u32, name: &str) -> NetAnswer {
        use std::net::ToSocketAddrs;
        let name = name.trim_end_matches('.');
        match (name, 80).to_socket_addrs() {
            Ok(it) => {
                let addrs: Vec<SocketAddr> = it.collect();
                if addrs.is_empty() {
                    failed(id, NetFailure::NoSuchName, format!("{name}: no address"))
                } else {
                    NetAnswer {
                        id,
                        outcome: NetOutcome::Resolved,
                    }
                }
            }
            Err(e) => failed(id, NetFailure::NoSuchName, format!("{name}: {e}")),
        }
    }

    /// A name's first IPv4 address, for the relay (the phone connects to it itself).
    fn address(&self, id: u32, name: &str) -> NetAnswer {
        use std::net::ToSocketAddrs;
        let name = name.trim_end_matches('.');
        match (name, 80).to_socket_addrs() {
            Ok(it) => match it
                .filter_map(|a| match a {
                    SocketAddr::V4(v4) => Some(v4.ip().octets()),
                    SocketAddr::V6(_) => None,
                })
                .next()
            {
                Some(addr) => NetAnswer {
                    id,
                    outcome: NetOutcome::Address { addr },
                },
                None => failed(id, NetFailure::NoSuchName, format!("{name}: no IPv4 address")),
            },
            Err(e) => failed(id, NetFailure::NoSuchName, format!("{name}: {e}")),
        }
    }
}

impl Internet for Fetcher {
    fn answer(&self, r: &NetRequest) -> NetAnswer {
        match &r.ask {
            NetAsk::Fetch {
                method,
                url,
                headers,
                body,
            } => self.fetch(r.id, *method, url, headers, body),
            NetAsk::Resolve { name } => self.lookup(r.id, name),
            NetAsk::Lookup { name } => self.address(r.id, name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins the agent's settings: an error status is an answer, no content coding, no redirect or proxy, rustls over
    /// the platform's roots.
    #[test]
    fn the_agents_settings_are_the_fetchers() {
        use ureq::config::AutoHeaderValue;
        use ureq::tls::{RootCerts, TlsProvider};
        let roots = ngfxe_http::platform_roots();
        let c = Fetcher::config(crate::LIMITS, &roots);
        let t = c.timeouts();
        assert_eq!(
            [t.connect, t.global],
            [Some(crate::LIMITS.connect), Some(crate::LIMITS.time)]
        );
        assert!(!c.http_status_as_error());
        assert!(matches!(c.accept_encoding(), AutoHeaderValue::Provided(v) if v.as_str() == "identity"));
        assert!(
            matches!(c.user_agent(), AutoHeaderValue::Provided(v) if v.as_str() == concat!("ngfxe-gateway/", env!("CARGO_PKG_VERSION")))
        );
        assert_eq!(c.max_redirects(), 0);
        assert!(!c.save_redirect_history());
        assert!(c.proxy().is_none());
        assert_eq!(c.tls_config().provider(), TlsProvider::Rustls);
        assert!(matches!(c.tls_config().root_certs(), RootCerts::Specific(r) if Arc::ptr_eq(r, &roots)));
        assert!(c.tls_config().unversioned_rustls_crypto_provider().is_some());
    }
}
