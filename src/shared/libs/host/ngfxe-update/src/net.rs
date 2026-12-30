// SPDX-License-Identifier: MPL-2.0

//! The requests an update makes, and nothing else. A check asks GitHub's REST API for the newest release
//! (`GET /repos/defteame/ngfxe/releases/latest`); when it is newer than the program, it downloads that release's update
//! manifest and the manifest's signature and asks for the program's own release by its tag. On the person's click it
//! downloads the release's file. A program whose file the person's browser downloads asks for the list of the newest
//! releases instead (`GET /repos/defteame/ngfxe/releases`) and for nothing else. Anonymous: no token, no cookie, a User-Agent of the program's name and version alone
//! (`ngfxe/<version>`), nothing of the person or the computer.
//!
//! - TLS by rustls on ring, certificates checked against the roots the platform trusts (`rustls-native-certs`: no
//!   root list bundled), `ngfxe-http`'s setup as the pre-built images' client has it; the environment's proxy
//!   (`HTTPS_PROXY`…), never for the loopback.
//! - Where: GitHub's API (`https://api.github.com`), and a file only from the repository's releases
//!   (`https://github.com/defteame/ngfxe/releases/download/…`, which GitHub redirects to its file host). A test server
//!   on this computer takes GitHub's place where `NGFXE_UPDATE_API` names one (`http://127.0.0.1:PORT`: the loopback
//!   alone, so the program can be pointed nowhere else); its files are then that server's, and the key its update
//!   manifests are signed with may be named beside it (`NGFXE_UPDATE_KEY`), in place of the keys built in.
//! - Bounded: an answer of the API at most 1 MiB, a file never past the size its release gives; 15 s to connect,
//!   30 s for an answer's head, 30 min for a file.
//! - Progress and cancel: after every 64 KiB, the bytes so far; before every read, the cancel flag. The file is
//!   hashed (SHA-256) as it is written: the caller sets the digest beside the release's.

use std::fmt;
use std::fs::File;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ngfxe_digest::hash::Sha256;

/// The repository whose releases the programs follow.
pub const REPOSITORY: &str = "defteame/ngfxe";
/// GitHub's REST API.
pub const GITHUB_API: &str = "https://api.github.com";
/// The environment's test server in GitHub's place.
pub const API_VAR: &str = "NGFXE_UPDATE_API";
/// The test server's signing key, beside it: read only with [`API_VAR`].
pub const KEY_VAR: &str = "NGFXE_UPDATE_KEY";

const CONNECT: Duration = Duration::from_secs(15);
const HEAD: Duration = Duration::from_secs(30);
const BODY: Duration = Duration::from_secs(30 * 60);
const CHUNK: usize = 64 * 1024;
/// An API answer's bound.
const ANSWER_MAX: u64 = 1 << 20;
const ATTEMPTS: u32 = 3;

/// Why a request failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetError {
    /// The server has nothing there (`404`: GitHub's answer for a private repository too).
    NotFound,
    /// Another status.
    Status(u16),
    /// The connection, TLS, a timeout, a body cut short: why.
    Transport(String),
    /// More came than the file has.
    TooLarge(u64),
    /// The file could not be written: why.
    Io(String),
    /// An address the update never asks.
    Refused(String),
    /// Cancelled.
    Cancelled,
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::NotFound => f.write_str("not found (404)"),
            NetError::Status(s) => write!(f, "the server answered {s}"),
            NetError::Transport(why) | NetError::Io(why) => f.write_str(why),
            NetError::TooLarge(n) => write!(f, "the server sent more than the release's {n} bytes"),
            NetError::Refused(url) => write!(f, "{url}: not an address the updater uses"),
            NetError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for NetError {}

impl NetError {
    fn transient(&self) -> bool {
        match self {
            NetError::Transport(_) => true,
            NetError::Status(s) => *s >= 500,
            _ => false,
        }
    }
}

/// Where the requests go: GitHub, or a test server on the loopback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Api {
    base: String,
    /// The test server's origin (`http://127.0.0.1:PORT`), when it takes GitHub's place.
    test: Option<String>,
    /// The keys a release's update manifest must be signed with: ngfxe's, built in.
    keys: Vec<ngfxe_signing::PublicKey>,
}

/// Whether `url` is `http(s)://` on this computer's loopback, its origin then (scheme, host and port, no path).
fn loopback_origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        authority.split(']').next()?.trim_start_matches('[')
    } else {
        authority.split(':').next()?
    };
    let ok = host == "127.0.0.1" || host == "::1" || host.eq_ignore_ascii_case("localhost");
    ok.then(|| format!("{scheme}://{authority}"))
}

impl Api {
    /// GitHub's.
    #[must_use]
    pub fn github() -> Api {
        Api {
            base: GITHUB_API.to_owned(),
            test: None,
            keys: ngfxe_signing::built_in(),
        }
    }

    /// A test server's at `origin` (`http://127.0.0.1:PORT`); `None` unless it is on the loopback.
    #[must_use]
    pub fn test(origin: &str) -> Option<Api> {
        let o = loopback_origin(origin)?;
        Some(Api {
            base: o.clone(),
            test: Some(o),
            keys: ngfxe_signing::built_in(),
        })
    }

    /// The same, its update manifests held to `keys` in place of the keys built in (a test server's own).
    #[must_use]
    pub fn with_keys(mut self, keys: Vec<ngfxe_signing::PublicKey>) -> Api {
        self.keys = keys;
        self
    }

    /// The keys a release's update manifest must be signed with.
    #[must_use]
    pub fn keys(&self) -> &[ngfxe_signing::PublicKey] {
        &self.keys
    }

    /// The environment's (`NGFXE_UPDATE_API`, a loopback server), else GitHub's.
    #[must_use]
    pub fn from_env() -> Api {
        match std::env::var(API_VAR).ok().and_then(|v| Api::test(v.trim())) {
            Some(api) => match std::env::var(KEY_VAR)
                .ok()
                .and_then(|k| ngfxe_signing::PublicKey::parse(k.trim()).ok())
            {
                Some(k) => api.with_keys(vec![k]),
                None => api,
            },
            None => Api::github(),
        }
    }

    /// Whether a test server takes GitHub's place.
    #[must_use]
    pub fn is_test(&self) -> bool {
        self.test.is_some()
    }

    /// The newest release's address.
    #[must_use]
    pub fn latest(&self) -> String {
        format!("{}/repos/{REPOSITORY}/releases/latest", self.base)
    }

    /// The list of the newest releases: far below the most an answer may have, and more than half a year of them.
    #[must_use]
    pub fn releases(&self) -> String {
        format!("{}/repos/{REPOSITORY}/releases?per_page=30", self.base)
    }

    /// The release of `tag`'s address.
    #[must_use]
    pub fn tag(&self, tag: &str) -> String {
        format!("{}/repos/{REPOSITORY}/releases/tags/{tag}", self.base)
    }

    /// Whether a release's file may be downloaded from `url`.
    #[must_use]
    pub fn file_ok(&self, url: &str) -> bool {
        match &self.test {
            Some(o) => url.starts_with(&format!("{o}/")),
            None => url.starts_with(&format!("https://github.com/{REPOSITORY}/releases/download/")),
        }
    }

    /// Whether `url` is a release's page, the one address the program opens in the browser.
    #[must_use]
    pub fn page_ok(&self, url: &str) -> bool {
        let ok_chars = !url.contains(['"', '\'', ' ', '<', '>', '\\', '^', '`', '|', '&']);
        ok_chars
            && match &self.test {
                Some(o) => url.starts_with(&format!("{o}/")),
                None => url.starts_with(&format!("https://github.com/{REPOSITORY}/releases/")),
            }
    }
}

/// The HTTP client.
pub struct Client {
    remote: ureq::Agent,
    loopback: ureq::Agent,
    api: Api,
}

/// An agent (`ngfxe-http`'s, over the platform's roots): the timeouts, no content coding, five redirects; the
/// environment's proxy or none.
fn agent(roots: &ngfxe_http::Roots, env_proxy: bool, user_agent: &str) -> ureq::Agent {
    ngfxe_http::agent(
        roots,
        ngfxe_http::AgentSpec {
            connect: CONNECT,
            head: HEAD,
            body: BODY,
            user_agent,
            redirects: 5,
            env_proxy,
        },
    )
}

/// A body read whole, at most `max` bytes ([`NetError::TooLarge`] past them).
fn read_limited(body: ureq::Body, max: u64) -> Result<Vec<u8>, NetError> {
    match ngfxe_http::read_whole(body, max) {
        Ok(b) => Ok(b),
        Err(ureq::Error::BodyExceedsLimit(_)) => Err(NetError::TooLarge(max)),
        Err(e) => Err(transport(&e)),
    }
}

fn transport(e: &ureq::Error) -> NetError {
    NetError::Transport(e.to_string())
}

impl Client {
    /// A client for `api`, its User-Agent `ngfxe/<version>`, over the roots the platform trusts.
    #[must_use]
    pub fn new(api: Api, version: &str) -> Client {
        Client::trusting(api, version, &ngfxe_http::Trust::System)
    }

    /// The same over the roots of `trust`.
    #[must_use]
    pub fn trusting(api: Api, version: &str, trust: &ngfxe_http::Trust) -> Client {
        let roots = trust.known().roots;
        let ua = format!("ngfxe/{version}");
        Client {
            remote: agent(&roots, true, &ua),
            loopback: agent(&roots, false, &ua),
            api,
        }
    }

    fn agent(&self) -> &ureq::Agent {
        if self.api.is_test() {
            &self.loopback
        } else {
            &self.remote
        }
    }

    /// A GET of `url` with `headers`, its status held to 200 (`404` [`NetError::NotFound`], another its own
    /// [`NetError::Status`]): the answer's body.
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<ureq::Body, NetError> {
        let mut req = self.agent().get(url);
        for (name, value) in headers {
            req = req.header(*name, *value);
        }
        let resp = req.call().map_err(|e| transport(&e))?;
        match resp.status().as_u16() {
            200 => Ok(resp.into_body()),
            404 => Err(NetError::NotFound),
            s => Err(NetError::Status(s)),
        }
    }

    /// The API's answer at `url` (one of [`Api`]'s), whole.
    ///
    /// # Errors
    /// [`NetError`].
    pub fn answer(&self, url: &str) -> Result<Vec<u8>, NetError> {
        let body = self.get(
            url,
            &[
                ("Accept", "application/vnd.github+json"),
                ("X-GitHub-Api-Version", "2022-11-28"),
            ],
        )?;
        read_limited(body, ANSWER_MAX)
    }

    /// A small file of a release at `url` ([`Api::file_ok`]: its update manifest, its signature), whole, at most `max`
    /// bytes.
    ///
    /// # Errors
    /// [`NetError`].
    pub fn small(&self, url: &str, max: u64) -> Result<Vec<u8>, NetError> {
        if !self.api.file_ok(url) {
            return Err(NetError::Refused(url.to_owned()));
        }
        read_limited(self.get(url, &[])?, max)
    }

    /// The file at `url` (a release's: [`Api::file_ok`]) of `size` bytes into `to`, from its start; `progress` with
    /// the bytes so far after every chunk, `cancel` before every read. Its SHA-256.
    ///
    /// # Errors
    /// [`NetError`]: the last attempt's (a transport failure or a server's `5xx` is tried again, three times in all).
    pub fn download(
        &self,
        url: &str,
        to: &Path,
        size: u64,
        progress: &mut dyn FnMut(u64),
        cancel: &AtomicBool,
    ) -> Result<[u8; 32], NetError> {
        if !self.api.file_ok(url) {
            return Err(NetError::Refused(url.to_owned()));
        }
        ngfxe_http::retry(ATTEMPTS, NetError::transient, || {
            self.download_once(url, to, size, progress, cancel)
        })
    }

    fn download_once(
        &self,
        url: &str,
        to: &Path,
        size: u64,
        progress: &mut dyn FnMut(u64),
        cancel: &AtomicBool,
    ) -> Result<[u8; 32], NetError> {
        let io = |e: std::io::Error| NetError::Io(format!("{}: {e}", to.display()));
        let body = self.get(url, &[])?;
        let mut file = File::create(to).map_err(io)?;
        let mut reader = body.into_reader();
        let mut sha = Sha256::new();
        let mut done = 0u64;
        progress(0);
        let mut buf = vec![0u8; CHUNK];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(NetError::Cancelled);
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| NetError::Transport(format!("the transfer broke at byte {done}: {e}")))?;
            if n == 0 {
                break;
            }
            if done + n as u64 > size {
                return Err(NetError::TooLarge(size));
            }
            let got = buf.get(..n).unwrap_or_default();
            file.write_all(got).map_err(io)?;
            sha.update(got);
            done += n as u64;
            progress(done);
        }
        file.sync_all().map_err(io)?;
        if done != size {
            return Err(NetError::Transport(format!(
                "the connection closed at byte {done} of {size}"
            )));
        }
        Ok(sha.finalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_github_or_a_loopback_server_is_asked() {
        let gh = Api::github();
        assert!(!gh.is_test());
        assert_eq!(
            gh.latest(),
            "https://api.github.com/repos/defteame/ngfxe/releases/latest"
        );
        assert_eq!(
            gh.tag("v0.1.2"),
            "https://api.github.com/repos/defteame/ngfxe/releases/tags/v0.1.2"
        );
        assert_eq!(
            gh.releases(),
            "https://api.github.com/repos/defteame/ngfxe/releases?per_page=30"
        );
        assert!(
            gh.file_ok("https://github.com/defteame/ngfxe/releases/download/v0.1.3/ngfxe-windows-x64-portable.zip")
        );
        assert!(!gh.file_ok("https://github.com/someone/else/releases/download/v1/x.zip"));
        assert!(!gh.file_ok("http://github.com/defteame/ngfxe/releases/download/v0.1.3/x.zip"));
        assert!(!gh.file_ok("https://example.com/defteame/ngfxe/releases/download/v0.1.3/x.zip"));
        assert!(gh.page_ok("https://github.com/defteame/ngfxe/releases/tag/v0.1.3"));
        assert!(!gh.page_ok("https://github.com/defteame/ngfxe/releases/tag/v0.1.3\" & calc"));
        assert!(!gh.page_ok("file:///C:/Windows/System32/calc.exe"));

        let t = Api::test("http://127.0.0.1:8765").unwrap();
        assert!(t.is_test());
        assert_eq!(t.latest(), "http://127.0.0.1:8765/repos/defteame/ngfxe/releases/latest");
        assert!(t.file_ok("http://127.0.0.1:8765/files/ngfxe-windows-x64-portable.zip"));
        assert!(!t.file_ok("http://127.0.0.1:9999/files/x.zip"));
        assert!(!t.file_ok("https://github.com/defteame/ngfxe/releases/download/v0.1.3/x.zip"));
        assert!(Api::test("http://localhost:1/").is_some());
        assert!(Api::test("http://[::1]:80").is_some());
        for far in [
            "https://example.com",
            "http://10.0.0.1:80",
            "http://127.0.0.1.example.com",
            "ftp://127.0.0.1",
        ] {
            assert_eq!(Api::test(far), None, "{far}");
        }
        assert_eq!(Api::test("http://user@127.0.0.1:1"), None);
    }

    /// The two agents' settings, pinned: the timeouts, a status an answer, no content coding, the
    /// User-Agent of the program's name and version alone, five redirects, TLS by rustls on a provider over the
    /// platform's roots read once; the loopback's agent without a proxy.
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
                Duration::from_secs(30 * 60)
            ]
        );
        let client = Client::new(Api::github(), "0.1.3");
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
            assert!(matches!(c.user_agent(), AutoHeaderValue::Provided(v) if v.as_str() == "ngfxe/0.1.3"));
            assert_eq!(c.max_redirects(), 5);
            assert_eq!(c.tls_config().provider(), TlsProvider::Rustls);
            assert!(c.tls_config().unversioned_rustls_crypto_provider().is_some());
        }
        assert!(loopback.proxy().is_none());
    }
}
