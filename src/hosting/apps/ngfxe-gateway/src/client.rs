// SPDX-License-Identifier: MPL-2.0

//! The hosted fetches on their own runtime ([`HostedClient`]): a page's hops sent by hyper's HTTP/1.1 client on a small
//! tokio runtime the client keeps ([`FETCH_WORKERS`] threads), apart from the front's, so a flood of requests refused
//! on the front's runtime never queues in front of a fetch's hops. The rules are the desktop's blocking fetcher's, one
//! plan for both ([`ngfxe_host_fetch::plan`]): the schemes, the whole time, the redirects, every hop's hosted rules,
//! the gateway's `Cookie` for the asked site only, and one *no such site* for a name that does not resolve or resolves
//! only where the guard refuses. The front awaits what it hands the client's runtime ([`HostedClient::apart`]): the
//! wait for a place at the site, the fetch, and freeing the place when the answer comes ([`crate::Gateway::fetch`]).
//!
//! A connection goes only to the addresses the guard allows; every address of a name is checked on every connection,
//! so a name rebound after its answer was kept reaches nothing more. Within the hop's connect time; TLS on the
//! platform's roots (rustls on ring, no bundled root list); HTTP/1.1, no proxy, no compression. Idle connections are
//! kept for the next hop to the same site (at most [`IDLE_A_SITE`] a site and [`IDLE_MAX`] in all, each at most
//! [`IDLE_FOR`]); a `GET` or `HEAD` is sent again once on a fresh connection when a kept one fails before its answer.
//!
//! Names: the hosted resolver's cached answers ([`Lookup::kept`]) are used at once; a name not cached is asked on the
//! blocking pool, once a minute per name, not once per fetch.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1::SendRequest;
use hyper_util::rt::TokioIo;
use ngfxe_host_fetch::plan::{Got, Hop, Plan, Step, reads_body};
use ngfxe_host_fetch::{
    Cached, Hosted, Limits, Lookup, NetAnswer, NetAsk, NetFailed, NetFailure, NetMethod, NetOutcome, NetRequest,
};
use tokio::net::TcpStream;

/// Idle connections kept, all sites \[S\] (the blocking fetcher's pool: a server's fetches come from many phones).
pub(crate) const IDLE_MAX: usize = 64;

/// … of one site \[S\].
pub(crate) const IDLE_A_SITE: usize = 8;

/// How long an idle connection is kept at most \[S\] (under the minute most servers keep one).
pub(crate) const IDLE_FOR: Duration = Duration::from_secs(30);

/// A site: over TLS, its host, its port.
type Site = (bool, String, u16);

/// A kept connection: its sender, and since when it is idle.
struct Idle {
    send: SendRequest<Full<Bytes>>,
    since: Instant,
}

/// The hosted fetches' runtime's worker threads \[S\]: two. On two cores (a CPX22), small pages a second at 32
/// connections: 16,050 with two, 13,617 with one, no more with 8.
pub(crate) const FETCH_WORKERS: usize = 2;

/// Names asked at once on the fetches' runtime's blocking pool, at most \[S\] (an uncached name is asked once a minute;
/// the fetches in flight are fewer).
const LOOKUPS_AT_ONCE: usize = 64;

/// The client: what its fetches share, and the runtime they run on.
pub struct HostedClient {
    inner: Arc<Inner>,
    fetches: Fetches,
}

impl std::fmt::Debug for HostedClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostedClient")
            .field("limits", &self.inner.limits)
            .finish_non_exhaustive()
    }
}

/// What a client's fetches share: their limits, the hosted rules, the resolver, TLS, the kept connections.
struct Inner {
    limits: Limits,
    hosted: Arc<Hosted>,
    lookup: Arc<dyn Lookup>,
    /// TLS on the platform's roots (none: a provider that could not be set up, every HTTPS hop failing `Tls`).
    tls: Option<tokio_rustls::TlsConnector>,
    idle: Mutex<BTreeMap<Site, Vec<Idle>>>,
}

/// The fetches' runtime, shut down without waiting when the client is dropped (so it may be dropped on any runtime's
/// thread; a fetch still running is cancelled).
struct Fetches {
    rt: Option<tokio::runtime::Runtime>,
    handle: tokio::runtime::Handle,
}

impl Drop for Fetches {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

/// A task on the client's runtime ([`HostedClient::apart`]): its result, or none if it panicked. Dropping it before the
/// end cancels the task.
#[derive(Debug)]
pub struct Apart<T>(tokio::task::JoinHandle<T>);

impl<T> Future for Apart<T> {
    type Output = Result<T, tokio::task::JoinError>;

    fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Self::Output> {
        std::pin::Pin::new(&mut self.0).poll(cx)
    }
}

impl<T> Drop for Apart<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What a task on the client's runtime fetches with ([`HostedClient::fetcher`]): the client's shared part, never its
/// runtime, so no task keeps its own runtime alive.
#[derive(Clone)]
pub struct ClientFetcher(Arc<Inner>);

impl std::fmt::Debug for ClientFetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientFetcher").finish_non_exhaustive()
    }
}

impl ClientFetcher {
    /// The answer to `r`: a page, or whether a name resolves, or its first IPv4 address (the relay's).
    pub async fn answer(&self, r: &NetRequest) -> NetAnswer {
        Box::pin(self.0.answer(r)).await
    }
}

/// A connection, plain or over TLS.
enum Stream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl tokio::io::AsyncRead for Stream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl tokio::io::AsyncWrite for Stream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => std::pin::Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// HTTP/1.1 over `stream`: its sender; the connection is driven by its own task until it closes.
async fn handshake(stream: Stream) -> Result<SendRequest<Full<Bytes>>, NetFailed> {
    let (send, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|e| NetFailed::new(NetFailure::Other, e.to_string()))?;
    tokio::spawn(conn);
    Ok(send)
}

/// A URL's site and its origin-form target (path and query).
fn parts(url: &str) -> Option<(Site, String, String)> {
    let uri: hyper::Uri = url.parse().ok()?;
    let tls = match uri.scheme_str()? {
        s if s.eq_ignore_ascii_case("https") => true,
        s if s.eq_ignore_ascii_case("http") => false,
        _ => return None,
    };
    let host = uri
        .host()?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });
    let authority = match uri.port_u16() {
        Some(p) if p != (if tls { 443 } else { 80 }) => format!("{host}:{p}"),
        _ => host.clone(),
    };
    let target = uri
        .path_and_query()
        .map_or_else(|| String::from("/"), |p| p.as_str().to_owned());
    Some(((tls, host, port), authority, target))
}

/// The platform's roots (`ngfxe-http`'s, as the desktop fetcher uses), on ring. A store that does not read gives none,
/// so every HTTPS site is refused, never trusted blindly.
fn tls_config() -> Option<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    for c in ngfxe_http::native_roots() {
        let _ = roots.add(c);
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()
        .map(|b| b.with_root_certificates(roots).with_no_client_auth())
}

impl HostedClient {
    /// A client with `limits` under `hosted` (its resolver, or the system's behind a minute's cache), its fetches on its
    /// own runtime of `FETCH_WORKERS` threads.
    ///
    /// # Errors
    ///
    /// The runtime could not be made (its threads, its driver).
    pub fn new(limits: Limits, mut hosted: Hosted) -> std::io::Result<HostedClient> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(FETCH_WORKERS)
            .thread_name("ngfxe-gateway-fetch")
            .max_blocking_threads(LOOKUPS_AT_ONCE)
            .enable_all()
            .build()?;
        let lookup: Arc<dyn Lookup> = hosted.lookup.clone().unwrap_or_else(|| Arc::new(Cached::system()));
        hosted.lookup = Some(Arc::clone(&lookup));
        Ok(HostedClient {
            inner: Arc::new(Inner {
                limits,
                hosted: Arc::new(hosted),
                lookup,
                tls: tls_config().map(|c| tokio_rustls::TlsConnector::from(Arc::new(c))),
                idle: Mutex::new(BTreeMap::new()),
            }),
            fetches: Fetches {
                handle: rt.handle().clone(),
                rt: Some(rt),
            },
        })
    }

    /// Runs `task` on the client's own runtime: however busy the front's runtime is, it neither slows the task nor
    /// holds what the task releases.
    pub fn apart<T: Send + 'static>(&self, task: impl Future<Output = T> + Send + 'static) -> Apart<T> {
        Apart(self.fetches.handle.spawn(task))
    }

    /// What a task on the client's runtime fetches with.
    #[must_use]
    pub fn fetcher(&self) -> ClientFetcher {
        ClientFetcher(Arc::clone(&self.inner))
    }
}

impl Inner {
    /// The answer to `r`: a page, or whether a name resolves, or its first IPv4 address (the relay's).
    async fn answer(&self, r: &NetRequest) -> NetAnswer {
        match &r.ask {
            NetAsk::Fetch {
                method,
                url,
                headers,
                body,
            } => self.fetch(r.id, *method, url, headers, body).await,
            NetAsk::Resolve { name } => self.resolve_ask(r.id, name, false).await,
            NetAsk::Lookup { name } => self.resolve_ask(r.id, name, true).await,
        }
    }

    /// A page: the plan's hops sent in turn.
    async fn fetch(
        &self,
        id: u32,
        method: NetMethod,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> NetAnswer {
        let start = Instant::now();
        let mut plan = Plan::new(
            id,
            method,
            url,
            headers,
            body,
            self.limits,
            Some(Arc::clone(&self.hosted)),
        );
        let mut last = None;
        loop {
            match plan.next(start.elapsed(), last.take()) {
                Step::Done(a) => return a,
                Step::Send(hop) => {
                    let left = hop.left;
                    let sent = tokio::time::timeout(left, Box::pin(self.hop(&hop))).await;
                    last = Some(sent.unwrap_or_else(|_| {
                        Err(NetFailed::new(NetFailure::Timeout, format!("no answer in {left:?}")))
                    }));
                }
            }
        }
    }

    /// A host's addresses: an address the URL names (four decimal numbers, the only literal the hosted rules take) as
    /// is, with no resolver; a name's from the resolver's cache, or asked on the blocking pool.
    async fn addresses(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        if let Some(a) = ngfxe_host_fetch::dotted_v4(host) {
            return Ok(vec![IpAddr::V4(a)]);
        }
        if let Some(a) = self.lookup.kept(host) {
            return a;
        }
        let (lookup, host) = (Arc::clone(&self.lookup), host.to_owned());
        tokio::task::spawn_blocking(move || lookup.lookup(&host))
            .await
            .unwrap_or_else(|_| Err(std::io::Error::other("the lookup failed")))
    }

    /// `Resolve` (whether a name resolves to an address the guard allows) and `Lookup` (its first such IPv4 address):
    /// the rules' refusals and every failure one *no such site*.
    async fn resolve_ask(&self, id: u32, name: &str, address: bool) -> NetAnswer {
        let host = name.trim_end_matches('.').to_ascii_lowercase();
        let no = || ngfxe_host_fetch::failed(id, NetFailure::NoSuchName, format!("{host}: no such site"));
        if host.is_empty() || ngfxe_host_fetch::is_literal(&host) || self.hosted.is_refused(&host) {
            return no();
        }
        let Ok(ips) = self.addresses(&host).await else {
            return no();
        };
        let allowed = |ip: &IpAddr| self.hosted.guard.allows(*ip, 80).is_ok();
        if address {
            match ips.iter().find_map(|ip| match ip {
                IpAddr::V4(v4) if allowed(ip) => Some(v4.octets()),
                _ => None,
            }) {
                Some(addr) => NetAnswer {
                    id,
                    outcome: NetOutcome::Address { addr },
                },
                None => no(),
            }
        } else if ips.iter().any(allowed) {
            NetAnswer {
                id,
                outcome: NetOutcome::Resolved,
            }
        } else {
            no()
        }
    }

    /// A kept connection to `site`, ready, if one is.
    fn kept(&self, site: &Site) -> Option<SendRequest<Full<Bytes>>> {
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        let list = idle.get_mut(site)?;
        while let Some(i) = list.pop() {
            if i.since.elapsed() < IDLE_FOR && !i.send.is_closed() && i.send.is_ready() {
                return Some(i.send);
            }
        }
        None
    }

    /// Keeps `send`, a connection to `site` whose answer was read whole, for the next hop there (within the bounds).
    fn keep(&self, site: Site, send: SendRequest<Full<Bytes>>) {
        if send.is_closed() {
            return;
        }
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        let total: usize = idle.values().map(Vec::len).sum();
        if total >= IDLE_MAX {
            // the stale ones out first; past the bound still, this one is not kept
            for list in idle.values_mut() {
                list.retain(|i| i.since.elapsed() < IDLE_FOR && !i.send.is_closed());
            }
            idle.retain(|_, l| !l.is_empty());
            if idle.values().map(Vec::len).sum::<usize>() >= IDLE_MAX {
                return;
            }
        }
        let list = idle.entry(site).or_default();
        if list.len() < IDLE_A_SITE {
            list.push(Idle {
                send,
                since: Instant::now(),
            });
        }
    }

    /// A new connection to `site`: its name's addresses the guard allows, tried in turn within `connect`; TLS when
    /// asked.
    async fn connect(&self, site: &Site, connect: Duration) -> Result<SendRequest<Full<Bytes>>, NetFailed> {
        let (tls, host, port) = site;
        let ips = self
            .addresses(host)
            .await
            .map_err(|_| NetFailed::new(NetFailure::NoSuchName, "no such name"))?;
        let mut why = "no address";
        let allowed: Vec<SocketAddr> = ips
            .into_iter()
            .filter_map(|ip| match self.hosted.guard.allows(ip, *port) {
                Ok(()) => Some(SocketAddr::new(ip, *port)),
                Err(w) => {
                    why = w;
                    None
                }
            })
            .collect();
        if allowed.is_empty() {
            return Err(NetFailed::new(NetFailure::Blocked, format!("{host}: {why}")));
        }
        let deadline = tokio::time::Instant::now() + connect;
        let mut last = NetFailed::new(NetFailure::Refused, "no connection");
        for a in allowed {
            let tcp = match tokio::time::timeout_at(deadline, TcpStream::connect(a)).await {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    last = NetFailed::new(NetFailure::Refused, format!("{a}: {e}"));
                    continue;
                }
                Err(_) => {
                    return Err(NetFailed::new(
                        NetFailure::Timeout,
                        format!("no connection in {connect:?}"),
                    ));
                }
            };
            let _ = tcp.set_nodelay(true);
            let stream = if *tls {
                Box::pin(self.tls(host, tcp, deadline, connect)).await?
            } else {
                Stream::Plain(tcp)
            };
            return Box::pin(handshake(stream)).await;
        }
        Err(last)
    }

    /// TLS over `tcp` to `host`, by `deadline`.
    async fn tls(
        &self,
        host: &str,
        tcp: TcpStream,
        deadline: tokio::time::Instant,
        connect: Duration,
    ) -> Result<Stream, NetFailed> {
        let name = rustls::pki_types::ServerName::try_from(host.to_owned())
            .map_err(|_| NetFailed::new(NetFailure::Tls, format!("{host}: not a TLS name")))?;
        let Some(tls) = &self.tls else {
            return Err(NetFailed::new(NetFailure::Tls, "no TLS provider"));
        };
        match tokio::time::timeout_at(deadline, tls.connect(name, tcp)).await {
            Ok(Ok(s)) => Ok(Stream::Tls(Box::new(s))),
            Ok(Err(e)) => Err(NetFailed::new(NetFailure::Tls, e.to_string())),
            Err(_) => Err(NetFailed::new(NetFailure::Timeout, format!("no TLS in {connect:?}"))),
        }
    }

    /// One hop of the plan: sent on a kept connection to its site or a new one, its answer read (the body at most the
    /// hop's bound).
    async fn hop(&self, hop: &Hop) -> Result<Got, NetFailed> {
        let Some((site, authority, target)) = parts(&hop.url) else {
            return Err(NetFailed::new(NetFailure::Blocked, "not an http or https URL"));
        };
        let request = || {
            let mut b = hyper::Request::builder()
                .method(match hop.method {
                    NetMethod::Get => hyper::Method::GET,
                    NetMethod::Head => hyper::Method::HEAD,
                    NetMethod::Post => hyper::Method::POST,
                })
                .uri(target.as_str())
                .header(hyper::header::HOST, authority.as_str())
                .header(hyper::header::ACCEPT_ENCODING, "identity");
            if !hop.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("user-agent")) {
                b = b.header(
                    hyper::header::USER_AGENT,
                    concat!("ngfxe-gateway/", env!("CARGO_PKG_VERSION")),
                );
            }
            for (k, v) in &hop.headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.body(Full::new(Bytes::from(hop.body.clone())))
                .map_err(|e| NetFailed::new(NetFailure::Other, e.to_string()))
        };
        // a kept connection for a GET or HEAD (if it fails before its answer, sent again once on a new one)
        let idempotent = hop.method != NetMethod::Post;
        let mut send = match self.kept(&site).filter(|_| idempotent) {
            Some(s) => s,
            None => Box::pin(self.connect(&site, hop.connect)).await?,
        };
        let resp = match send.send_request(request()?).await {
            Ok(r) => r,
            Err(e) if idempotent && (e.is_canceled() || e.is_closed() || e.is_incomplete_message()) => {
                send = Box::pin(self.connect(&site, hop.connect)).await?;
                send.send_request(request()?)
                    .await
                    .map_err(|e| NetFailed::new(NetFailure::Refused, e.to_string()))?
            }
            Err(e) => return Err(NetFailed::new(NetFailure::Refused, e.to_string())),
        };
        let status = resp.status().as_u16();
        let header = |n: &str| resp.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let location = header("location");
        let content_type = header("content-type").unwrap_or_default();
        let set_cookies = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .map(str::to_owned)
            .collect();
        let body = if reads_body(hop.method, status) {
            let limited =
                http_body_util::Limited::new(resp.into_body(), usize::try_from(hop.body_max).unwrap_or(usize::MAX));
            match limited.collect().await {
                Ok(b) => {
                    self.keep(site, send);
                    b.to_bytes().to_vec()
                }
                Err(e) if e.downcast_ref::<http_body_util::LengthLimitError>().is_some() => {
                    return Err(NetFailed::new(
                        NetFailure::TooLarge,
                        format!("a page past {} octets", hop.body_max),
                    ));
                }
                Err(e) => return Err(NetFailed::new(NetFailure::Other, e.to_string())),
            }
        } else {
            // a redirect's body is not read, so its connection is dropped (a HEAD's has none: kept)
            if hop.method == NetMethod::Head {
                self.keep(site, send);
            }
            drop(resp);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_urls_site_and_target() {
        let ((tls, host, port), authority, target) = parts("http://WAP.example/a/b?c=1").unwrap();
        assert_eq!(
            (tls, host.as_str(), port, authority.as_str(), target.as_str()),
            (false, "wap.example", 80, "wap.example", "/a/b?c=1")
        );
        let ((tls, _, port), authority, target) = parts("https://a.example:8443").unwrap();
        assert_eq!(
            (tls, port, authority.as_str(), target.as_str()),
            (true, 8443, "a.example:8443", "/")
        );
        assert!(parts("ftp://a.example/").is_none());
    }
}
