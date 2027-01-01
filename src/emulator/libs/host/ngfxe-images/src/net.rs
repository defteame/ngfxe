// SPDX-License-Identifier: MPL-2.0

//! The registry over HTTP and HTTPS: `ureq`, a small blocking client, set up by `ngfxe-http`. TLS is rustls on ring,
//! with certificates checked against the system's trusted roots (read by `rustls-native-certs`; no bundled list), so a
//! private server with its own CA is trusted where the system trusts it. This is the crate's only network access.
//!
//! - Timeouts: 15 s to connect, 30 s for a response's head, 15 min for a body. Reads block, so a stalled download ends
//!   at the body's timeout and the next attempt resumes it.
//! - Resumable ([`Client::download`]): a partial file asks only for the rest (`Range: bytes=N-`); a server that cannot
//!   resume answers `200` and the file starts again. A transport failure or a `5xx` gets up to three attempts in all,
//!   each resuming. The caller checks the whole file (its SHA-256) before using it.
//! - Bounded: a file is never read past the size its manifest gives; a small file past its limit is refused.
//! - Progress after every read of up to 64 KiB; the cancel flag before every read.
//! - No content coding (`Accept-Encoding: identity`): the member comes down as the manifest describes it.
//!   Proxies come from the environment (`HTTPS_PROXY`, `NO_PROXY` …), never for the loopback.

use std::fmt;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ngfxe_host::files;
pub use ngfxe_http::Trust;

const CONNECT: Duration = Duration::from_secs(15);
const HEAD: Duration = Duration::from_secs(30);
const BODY: Duration = Duration::from_secs(15 * 60);
const CHUNK: usize = 64 * 1024;
const ATTEMPTS: u32 = 3;

/// A download's progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Bytes the partial file holds.
    pub done: u64,
    /// Bytes the file has.
    pub total: u64,
    /// Where this attempt resumed (0: from the start).
    pub resumed: u64,
}

/// Why a transfer failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetError {
    /// The server's status was not the file's (`200`, or `206` when resuming).
    Status {
        /// What was asked for.
        url: String,
        /// The status.
        status: u16,
    },
    /// The connection, TLS, a timeout, a body cut short: why.
    Transport {
        /// What was asked for.
        url: String,
        /// Why.
        why: String,
    },
    /// Nothing answers: the name does not resolve or the connection is refused. Tried once.
    Unreachable {
        /// What was asked for.
        url: String,
        /// Why.
        why: String,
    },
    /// More came than the file may hold.
    TooLarge {
        /// What was asked for.
        url: String,
        /// The limit.
        limit: u64,
    },
    /// Why the partial file could not be written.
    Io(String),
    /// The caller cancelled.
    Cancelled,
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::Status { url, status } => write!(f, "{url}: the server answered {status}"),
            NetError::Transport { url, why } | NetError::Unreachable { url, why } => write!(f, "{url}: {why}"),
            NetError::TooLarge { url, limit } => write!(f, "{url}: more than {limit} bytes"),
            NetError::Io(why) => f.write_str(why),
            NetError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for NetError {}

impl NetError {
    /// Whether another attempt may do better (a transport failure, a server's `5xx`).
    #[must_use]
    pub fn transient(&self) -> bool {
        match self {
            NetError::Transport { .. } => true,
            NetError::Status { status, .. } => *status >= 500,
            _ => false,
        }
    }
}

/// The HTTP client: one agent for remote hosts, one without a proxy for the loopback.
pub struct Client {
    remote: ureq::Agent,
    loopback: ureq::Agent,
    known: ngfxe_http::Known,
}

impl Default for Client {
    fn default() -> Self {
        Client::new()
    }
}

/// An `ngfxe-http` agent over `roots`: the timeouts, no content coding, five redirects, and the environment's proxy
/// or none.
fn agent(roots: &ngfxe_http::Roots, env_proxy: bool) -> ureq::Agent {
    ngfxe_http::agent(
        roots,
        ngfxe_http::AgentSpec {
            connect: CONNECT,
            head: HEAD,
            body: BODY,
            user_agent: concat!("ngfxe/", env!("CARGO_PKG_VERSION")),
            redirects: 5,
            env_proxy,
        },
    )
}

/// An agent for requests to `url`, set up as [`Client`]'s: the platform's roots, the timeouts, no content coding, and
/// the environment's proxy unless `url` is on the loopback.
#[must_use]
pub fn agent_for(url: &str) -> ureq::Agent {
    agent(&ngfxe_http::platform_roots(), !is_loopback(url))
}

/// A URL's host (no port, no user), as its authority names it (`ngfxe_host::url`); empty for none.
#[must_use]
pub fn host_of(url: &str) -> &str {
    let host = ngfxe_host::url::Authority::of(url).host_port;
    if host.starts_with('[') {
        host.split(']').next().map_or(host, |h| h.trim_start_matches('['))
    } else {
        host.split(':').next().unwrap_or(host)
    }
}

/// Whether a URL's host is this machine's loopback.
fn is_loopback(url: &str) -> bool {
    let host = host_of(url);
    host.eq_ignore_ascii_case("localhost") || host == "::1" || host.starts_with("127.")
}

/// The start of a `Content-Range: bytes START-END/TOTAL`.
fn range_start(v: &str) -> Option<u64> {
    let r = v.trim().strip_prefix("bytes ")?;
    r.split('-').next()?.trim().parse().ok()
}

fn transport(url: &str, e: &ureq::Error, known: &ngfxe_http::Known) -> NetError {
    let (url, why) = (url.to_owned(), known.said(e));
    match e {
        ureq::Error::HostNotFound => NetError::Unreachable { url, why },
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused => NetError::Unreachable { url, why },
        _ => NetError::Transport { url, why },
    }
}

impl Client {
    /// A client, with the platform's roots read once.
    #[must_use]
    pub fn new() -> Client {
        Client::trusting(&Trust::System)
    }

    /// The same, trusting `trust`'s roots.
    #[must_use]
    pub fn trusting(trust: &Trust) -> Client {
        let known = trust.known();
        Client {
            remote: agent(&known.roots, true),
            loopback: agent(&known.roots, false),
            known,
        }
    }

    fn agent(&self, url: &str) -> &ureq::Agent {
        if is_loopback(url) { &self.loopback } else { &self.remote }
    }

    /// A request for `url`.
    fn request(&self, url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        self.agent(url).get(url)
    }

    /// A small file whole (a manifest, a stamp): at most `max` bytes.
    ///
    /// # Errors
    /// [`NetError`].
    pub fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, NetError> {
        ngfxe_http::retry(ATTEMPTS, NetError::transient, || self.get_once(url, max))
    }

    fn get_once(&self, url: &str, max: u64) -> Result<Vec<u8>, NetError> {
        let resp = self.request(url).call().map_err(|e| transport(url, &e, &self.known))?;
        let status = resp.status().as_u16();
        if status != 200 {
            return Err(NetError::Status {
                url: url.to_owned(),
                status,
            });
        }
        match ngfxe_http::read_whole(resp.into_body(), max) {
            Ok(b) => Ok(b),
            Err(ureq::Error::BodyExceedsLimit(_)) => Err(NetError::TooLarge {
                url: url.to_owned(),
                limit: max,
            }),
            Err(e) => Err(transport(url, &e, &self.known)),
        }
    }

    /// Downloads a file of `size` bytes into `part`, resuming what it holds; `progress` after every chunk, `cancel`
    /// before every read. The file is whole when this returns; the caller checks it.
    ///
    /// # Errors
    /// [`NetError`]: the last attempt's.
    pub fn download(
        &self,
        url: &str,
        part: &Path,
        size: u64,
        progress: &mut dyn FnMut(Progress),
        cancel: &AtomicBool,
    ) -> Result<(), NetError> {
        ngfxe_http::retry(ATTEMPTS, NetError::transient, || {
            self.download_once(url, part, size, progress, cancel)
        })
    }

    fn download_once(
        &self,
        url: &str,
        part: &Path,
        size: u64,
        progress: &mut dyn FnMut(Progress),
        cancel: &AtomicBool,
    ) -> Result<(), NetError> {
        let io = |e: std::io::Error| NetError::Io(files::refused(&e, || format!("{}: {e}", part.display())));
        if let Some(dir) = part.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let mut have = std::fs::metadata(part).map_or(0, |m| m.len());
        if have > size {
            have = 0; // another file's: start again
        }
        if have == size {
            progress(Progress {
                done: size,
                total: size,
                resumed: size,
            });
            return Ok(());
        }
        let mut req = self.request(url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let resp = req.call().map_err(|e| transport(url, &e, &self.known))?;
        let status = resp.status().as_u16();
        let start = match status {
            206 if have > 0 => {
                let from = resp
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(range_start);
                if from != Some(have) {
                    let _ = std::fs::remove_file(part);
                    return Err(NetError::Transport {
                        url: url.to_owned(),
                        why: format!("the server resumed at {from:?}, not at byte {have}: starting again"),
                    });
                }
                have
            }
            200 => 0,
            416 if have > 0 => {
                let _ = std::fs::remove_file(part);
                return Err(NetError::Transport {
                    url: url.to_owned(),
                    why: "the server could not resume the partial file: starting again".to_owned(),
                });
            }
            _ => {
                return Err(NetError::Status {
                    url: url.to_owned(),
                    status,
                });
            }
        };
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(start > 0)
            .truncate(start == 0)
            .open(part)
            .map_err(io)?;
        let mut reader = resp.into_body().into_reader();
        let mut done = start;
        progress(Progress {
            done,
            total: size,
            resumed: start,
        });
        let mut buf = vec![0u8; CHUNK];
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = file.flush();
                return Err(NetError::Cancelled);
            }
            let n = match reader.read(&mut buf) {
                Ok(n) => n,
                Err(e) => {
                    let _ = file.flush();
                    return Err(NetError::Transport {
                        url: url.to_owned(),
                        why: format!("the transfer broke at byte {done}: {e}"),
                    });
                }
            };
            if n == 0 {
                break;
            }
            if done + n as u64 > size {
                drop(file);
                let _ = std::fs::remove_file(part);
                return Err(NetError::TooLarge {
                    url: url.to_owned(),
                    limit: size,
                });
            }
            file.write_all(buf.get(..n).unwrap_or_default()).map_err(io)?;
            done += n as u64;
            progress(Progress {
                done,
                total: size,
                resumed: start,
            });
        }
        file.sync_all().map_err(io)?;
        if done != size {
            return Err(NetError::Transport {
                url: url.to_owned(),
                why: format!("the connection closed at byte {done} of {size}"),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_urls_host_is_its_authoritys() {
        assert_eq!(host_of("https://files.ngfxe.com/manifest.json"), "files.ngfxe.com");
        assert_eq!(host_of("https://files.ngfxe.com:443/x"), "files.ngfxe.com");
        assert_eq!(host_of("https://user@files.ngfxe.com/x"), "files.ngfxe.com");
        assert_eq!(host_of("http://[::1]:80/x"), "::1");
        assert_eq!(
            host_of("https://files.ngfxe.com.example.org/x"),
            "files.ngfxe.com.example.org"
        );
        assert_eq!(host_of("https://example.org/files.ngfxe.com/x"), "example.org");
    }

    #[test]
    fn loopback_hosts_and_ranges() {
        assert!(is_loopback("http://127.0.0.1:8431/images/manifest.json"));
        assert!(is_loopback("http://localhost/x"));
        assert!(is_loopback("http://[::1]:80/x"));
        assert!(!is_loopback("https://objects.example/127.0.0.1/x"));
        assert!(!is_loopback("https://user@host.example/x"));
        assert_eq!(range_start("bytes 100-199/200"), Some(100));
        assert_eq!(range_start("bytes */200"), None);
        assert!(
            NetError::Status {
                url: String::new(),
                status: 503
            }
            .transient()
        );
        assert!(
            !NetError::Status {
                url: String::new(),
                status: 404
            }
            .transient()
        );
        assert!(!NetError::Cancelled.transient());
    }

    /// The two agents' settings, pinned: the timeouts, a status not an error, no content coding, the User-Agent, five
    /// redirects, rustls over the platform's roots read once, and no proxy on the loopback.
    #[test]
    fn the_agents_settings_are_the_clients() {
        use std::sync::Arc;
        use ureq::config::AutoHeaderValue;
        use ureq::tls::{RootCerts, TlsProvider};
        assert_eq!(
            [CONNECT, HEAD, BODY],
            [
                Duration::from_secs(15),
                Duration::from_secs(30),
                Duration::from_secs(15 * 60)
            ]
        );
        let client = Client::new();
        let roots = |c: &ureq::config::Config| match c.tls_config().root_certs() {
            RootCerts::Specific(r) => Arc::clone(r),
            _ => panic!("the platform's roots, given"),
        };
        let (remote, loopback) = (client.remote.config(), client.loopback.config());
        assert!(Arc::ptr_eq(&roots(remote), &roots(loopback)), "the roots read once");
        assert_eq!(roots(remote).len(), ngfxe_http::platform_roots().len());
        for c in [remote, loopback] {
            let t = c.timeouts();
            assert_eq!(
                [t.connect, t.send_request, t.recv_response, t.recv_body],
                [Some(CONNECT), Some(HEAD), Some(HEAD), Some(BODY)]
            );
            assert!(!c.http_status_as_error());
            assert!(matches!(c.accept_encoding(), AutoHeaderValue::Provided(v) if v.as_str() == "identity"));
            assert!(
                matches!(c.user_agent(), AutoHeaderValue::Provided(v) if v.as_str() == concat!("ngfxe/", env!("CARGO_PKG_VERSION")))
            );
            assert_eq!(c.max_redirects(), 5);
            assert_eq!(c.tls_config().provider(), TlsProvider::Rustls);
            assert!(c.tls_config().unversioned_rustls_crypto_provider().is_some());
        }
        assert!(loopback.proxy().is_none());
    }

    /// TLS is wired (a provider, the roots): a server that does not speak TLS is a transport error, not a panic.
    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "a loopback server on a thread of the test's own"
    )]
    fn https_to_a_server_without_tls_fails_cleanly() {
        use std::io::Write as _;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            for s in l.incoming().take(ATTEMPTS as usize) {
                let Ok(mut s) = s else { continue };
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nno");
            }
        });
        let e = Client::new()
            .get(&format!("https://127.0.0.1:{port}/manifest.json"), 1024)
            .unwrap_err();
        assert!(matches!(e, NetError::Transport { .. }), "{e}");
        let _ = t.join();
    }
}
