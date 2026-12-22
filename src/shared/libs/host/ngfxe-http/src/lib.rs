// SPDX-License-Identifier: MPL-2.0

//! The HTTPS clients' common setup: the platform's roots, rustls on ring, an agent of the caller's settings and a
//! retry.
//!
//! The client is `ureq`, a small blocking one.
//!
//! - The roots ([`Trust`]): the system's store as `rustls-native-certs` reads it ([`native_roots`],
//!   [`platform_roots`]), or the list a host hands over where the system gives its certificates another way. No root
//!   list is bundled, so a private server with its own CA is trusted where the system trusts it. With no roots an HTTPS
//!   server is refused, never trusted blindly, and [`Known::said`] gives the reason beside the refusal.
//! - The TLS ([`tls_config`]): rustls on ring, over the roots given and no others.
//! - An agent ([`agent`]): the TLS over the roots, and a caller's [`AgentSpec`] (its timeouts, User-Agent, redirects
//!   and proxy rule); a status is an answer, never an error; no content coding (`Accept-Encoding: identity`).
//! - A body ([`read_whole`]): read whole, at most so many bytes of it.
//! - A retry ([`retry`]): an attempt made again while its caller calls its error transient.
//!
//! Each caller keeps its own settings, errors, loopback hosts, the places it may ask and how much of a body it reads.

use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::CertificateDer;

/// The roots as `ureq` takes them.
pub type Roots = Arc<Vec<ureq::tls::Certificate<'static>>>;

/// The certificates the platform's store trusts, DER, as a rustls root store takes them: none where the store does not
/// read.
#[must_use]
pub fn native_roots() -> Vec<CertificateDer<'static>> {
    rustls_native_certs::load_native_certs().certs
}

/// The roots the platform trusts ([`native_roots`]), as `ureq` takes them.
#[must_use]
pub fn platform_roots() -> Roots {
    Trust::System.known().roots
}

/// Whose certificates an HTTPS client trusts as its roots.
#[derive(Clone, Debug, Default)]
pub enum Trust {
    /// The system's store ([`native_roots`]).
    #[default]
    System,
    /// A list the host asked its system for, each certificate DER, or why it has none: for a system whose store no
    /// program reads by itself.
    Given(Result<Arc<Vec<Vec<u8>>>, String>),
}

/// The roots of a [`Trust`], and why there are none.
#[derive(Clone, Debug)]
pub struct Known {
    /// The roots.
    pub roots: Roots,
    /// Why an HTTPS server cannot be trusted here, when there are none.
    pub lacking: Option<String>,
}

impl Trust {
    /// The roots as they are now.
    #[must_use]
    pub fn known(&self) -> Known {
        let (list, why) = match self {
            Trust::System => {
                let found = rustls_native_certs::load_native_certs();
                let list: Vec<_> = found.certs.iter().map(|c| root(c.as_ref())).collect();
                (list, found.errors.first().map(ToString::to_string))
            }
            Trust::Given(Ok(list)) => (list.iter().map(|c| root(c)).collect(), None),
            Trust::Given(Err(why)) => (Vec::new(), Some(why.clone())),
        };
        let lacking = list.is_empty().then(|| match why {
            Some(why) => format!("this system's certificates do not read: {why}"),
            None => String::from("this system names no certificate it trusts"),
        });
        Known {
            roots: Arc::new(list),
            lacking,
        }
    }
}

impl Known {
    /// `e` in words, with what lacks here where that is why the server's certificate was refused.
    #[must_use]
    pub fn said(&self, e: &ureq::Error) -> String {
        let tls = match e {
            ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) | ureq::Error::TlsRequired => true,
            // rustls' own errors as its stream hands them on
            ureq::Error::Io(io) => io.kind() == std::io::ErrorKind::InvalidData,
            _ => false,
        };
        match &self.lacking {
            Some(why) if tls => format!("{e} ({why})"),
            _ => e.to_string(),
        }
    }
}

/// A certificate as `ureq` takes a root.
fn root(der: &[u8]) -> ureq::tls::Certificate<'static> {
    ureq::tls::Certificate::from_der(der).to_owned()
}

/// `ureq`'s TLS: rustls on ring, over `roots` and no others.
#[must_use]
pub fn tls_config(roots: Roots) -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::Specific(roots))
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build()
}

/// An agent's settings: its caller's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentSpec<'a> {
    /// To connect.
    pub connect: Duration,
    /// To send a request, and to receive a response's head.
    pub head: Duration,
    /// To receive a body.
    pub body: Duration,
    /// The `User-Agent` (a program's name and version alone: nothing of the person or the computer).
    pub user_agent: &'a str,
    /// Redirects followed at most.
    pub redirects: u32,
    /// The environment's proxy (`HTTPS_PROXY`, `NO_PROXY` …), or none.
    pub env_proxy: bool,
}

/// An agent: the TLS over `roots`, `spec`'s settings.
#[must_use]
pub fn agent(roots: &Roots, spec: AgentSpec<'_>) -> ureq::Agent {
    let mut b = ureq::Agent::config_builder()
        .timeout_connect(Some(spec.connect))
        .timeout_send_request(Some(spec.head))
        .timeout_recv_response(Some(spec.head))
        .timeout_recv_body(Some(spec.body))
        .http_status_as_error(false)
        .accept_encoding("identity")
        .user_agent(spec.user_agent)
        .max_redirects(spec.redirects)
        .tls_config(tls_config(Arc::clone(roots)));
    if !spec.env_proxy {
        b = b.proxy(None);
    }
    ureq::Agent::new_with_config(b.build())
}

/// A body read whole, at most `max` bytes: one of exactly `max` is read.
///
/// # Errors
/// [`ureq::Error::BodyExceedsLimit`] of `max` where more came; the transfer's.
pub fn read_whole(body: ureq::Body, max: u64) -> Result<Vec<u8>, ureq::Error> {
    // `ureq` refuses a body once its limit is spent, before it has seen the end: it gets one byte more
    let limit = max.saturating_add(1);
    body.into_with_config().limit(limit).read_to_vec().map_err(|e| match e {
        ureq::Error::BodyExceedsLimit(_) => ureq::Error::BodyExceedsLimit(max),
        e => e,
    })
}

/// `once` made up to `attempts` times, once at least, while its error is `transient`: its first success, its first
/// error that is not transient, or its last attempt's error.
///
/// # Errors
/// `once`'s, as above.
pub fn retry<T, E>(
    attempts: u32,
    transient: impl Fn(&E) -> bool,
    mut once: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let mut left = attempts.max(1);
    loop {
        left -= 1;
        match once() {
            Err(e) if left > 0 && transient(&e) => {}
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ureq::config::AutoHeaderValue;
    use ureq::tls::{RootCerts, TlsProvider};

    /// Attempts made, and what `retry` gave, for answers `Ok(n)` or `Err(transient?)` in turn.
    fn tried(attempts: u32, answers: &[Result<u32, bool>]) -> (usize, Result<u32, bool>) {
        let mut n = 0;
        let got = retry(
            attempts,
            |&t: &bool| t,
            || {
                let a = answers.get(n).copied().unwrap_or(Ok(0));
                n += 1;
                a
            },
        );
        (n, got)
    }

    #[test]
    fn a_transient_error_is_tried_again_up_to_the_attempts() {
        assert_eq!(tried(3, &[Ok(7)]), (1, Ok(7)));
        assert_eq!(tried(3, &[Err(true), Ok(7)]), (2, Ok(7)));
        assert_eq!(tried(3, &[Err(true), Err(true), Err(true), Ok(7)]), (3, Err(true)));
        assert_eq!(tried(3, &[Err(true), Err(false), Ok(7)]), (2, Err(false)));
        assert_eq!(tried(3, &[Err(false), Ok(7)]), (1, Err(false)));
        assert_eq!(tried(1, &[Err(true), Ok(7)]), (1, Err(true)));
        assert_eq!(tried(0, &[Err(true), Ok(7)]), (1, Err(true)), "once at least");
    }

    #[test]
    fn a_body_of_exactly_the_most_allowed_is_read() {
        let read = |len: usize, max: u64| match read_whole(ureq::Body::builder().data(vec![7u8; len]), max) {
            Ok(b) => Ok(b.len()),
            Err(ureq::Error::BodyExceedsLimit(at)) => Err(at),
            Err(e) => panic!("{e}"),
        };
        assert_eq!(
            [read(0, 0), read(0, 5), read(4, 5), read(5, 5)],
            [Ok(0), Ok(0), Ok(4), Ok(5)]
        );
        assert_eq!([read(1, 0), read(6, 5), read(70_000, 5)], [Err(0), Err(5), Err(5)]);
        assert_eq!(read(70_000, u64::MAX), Ok(70_000));
    }

    #[test]
    fn roots_a_host_hands_over_are_the_ones_and_their_lack_is_said() {
        let given = |list| Trust::Given(list).known();
        let two = given(Ok(Arc::new(vec![vec![1, 2, 3], vec![4]])));
        assert_eq!(
            two.roots.iter().map(|c| c.der()).collect::<Vec<_>>(),
            [&[1, 2, 3][..], &[4]]
        );
        assert_eq!(two.lacking, None);

        let refused = ureq::Error::Tls("UnknownIssuer");
        assert_eq!(
            two.said(&refused),
            refused.to_string(),
            "a server refused for its own certificate"
        );
        let none = given(Ok(Arc::default()));
        assert!(none.roots.is_empty());
        assert!(
            none.said(&refused)
                .ends_with("(this system names no certificate it trusts)")
        );
        let why = given(Err("no trust manager".to_owned()));
        assert!(
            why.said(&refused)
                .ends_with("(this system's certificates do not read: no trust manager)")
        );
        assert_eq!(
            why.said(&ureq::Error::HostNotFound),
            ureq::Error::HostNotFound.to_string(),
            "nothing to do with certificates"
        );
    }

    #[test]
    fn an_agent_is_its_specs_over_the_roots() {
        let roots = platform_roots();
        assert_eq!(roots.len(), native_roots().len());
        for env_proxy in [true, false] {
            let spec = AgentSpec {
                connect: Duration::from_secs(1),
                head: Duration::from_secs(2),
                body: Duration::from_secs(3),
                user_agent: "ngfxe/0.0.1",
                redirects: 4,
                env_proxy,
            };
            let a = agent(&roots, spec);
            let c = a.config();
            let t = c.timeouts();
            assert_eq!(
                [t.connect, t.send_request, t.recv_response, t.recv_body],
                [spec.connect, spec.head, spec.head, spec.body].map(Some)
            );
            assert!(!c.http_status_as_error());
            assert!(matches!(c.accept_encoding(), AutoHeaderValue::Provided(v) if v.as_str() == "identity"));
            assert!(matches!(c.user_agent(), AutoHeaderValue::Provided(v) if v.as_str() == "ngfxe/0.0.1"));
            assert_eq!(c.max_redirects(), 4);
            assert_eq!(c.tls_config().provider(), TlsProvider::Rustls);
            assert!(matches!(c.tls_config().root_certs(), RootCerts::Specific(r) if Arc::ptr_eq(r, &roots)));
            assert!(c.tls_config().unversioned_rustls_crypto_provider().is_some());
            if !env_proxy {
                assert!(c.proxy().is_none());
            }
        }
    }
}
