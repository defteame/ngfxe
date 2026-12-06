// SPDX-License-Identifier: MPL-2.0

//! The listeners, on tokio and hyper. The API's port takes at most [`crate::config::Limits::connections`] connections
//! at once; past them a `503` at once (sixteen such answers at a time, the rest dropped). A new connection's first
//! octet, every request's whole head once its first octet has come, and a request's body each come within the
//! request's time; a kept-alive connection idles at most [`crate::config::Limits::idle`] (longer than `cloudflared`'s
//! 90 s, so the tunnel closes first). Each request is checked by [`Gateway::check`] and fetched on the fetches' own
//! runtime ([`Gateway::fetch`]); the relay's WebSocket is upgraded by hyper and served by [`crate::relay`]. The admin
//! port's listener and the metrics port's are served by [`crate::admin`].
//!
//! The stop (SIGTERM, or Ctrl-C): `/readyz` falls at once; no new connection is taken; every connection ends after the
//! request it carries (a kept-alive one at once); the relay's sockets fail their links `Gone` and close `1001`. The
//! process ends once all are done, or after `NGFXE_GW_DRAIN_S` (20 s) whatever is left.

use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};

use crate::admin::Port;
use crate::counts::COUNTS_MAX;
use crate::diag::DIAG_MAX;
use crate::gateway::{Checked, Unread};
use crate::http::{HEAD_MAX, HEADERS_MAX, Head, Response};
use crate::metrics::Metric;
use crate::{BODY_MAX, Gateway, RELAY_V1};

/// Refusals past the connections' bound answered at once at most \[S\].
const REFUSING_MAX: usize = 16;

/// The relay's sockets counted for the stop at most (well past any limit's).
const SOCKETS_COUNTED: usize = 4096;

/// A bound server: the API's listener, the health checks' and the metrics'.
pub struct Server {
    api: std::net::TcpListener,
    admin: std::net::TcpListener,
    metrics: std::net::TcpListener,
    gateway: Arc<Gateway>,
    ready: Arc<AtomicBool>,
}

impl Server {
    /// Binds the gateway's three addresses ([`crate::Config::listen`], [`crate::Config::admin`],
    /// [`crate::Config::metrics`]).
    ///
    /// # Errors
    ///
    /// An address does not bind (in use, not this machine's).
    pub fn bind(gateway: Gateway) -> io::Result<Server> {
        let api = std::net::TcpListener::bind(gateway.config().listen)?;
        let admin = std::net::TcpListener::bind(gateway.config().admin)?;
        let metrics = std::net::TcpListener::bind(gateway.config().metrics)?;
        api.set_nonblocking(true)?;
        admin.set_nonblocking(true)?;
        metrics.set_nonblocking(true)?;
        Ok(Server {
            api,
            admin,
            metrics,
            gateway: Arc::new(gateway),
            ready: Arc::new(AtomicBool::new(false)),
        })
    }

    /// The API's address.
    ///
    /// # Errors
    ///
    /// The system's.
    pub fn api_addr(&self) -> io::Result<SocketAddr> {
        self.api.local_addr()
    }

    /// The health checks' address.
    ///
    /// # Errors
    ///
    /// The system's.
    pub fn admin_addr(&self) -> io::Result<SocketAddr> {
        self.admin.local_addr()
    }

    /// The metrics port's address.
    ///
    /// # Errors
    ///
    /// The system's.
    pub fn metrics_addr(&self) -> io::Result<SocketAddr> {
        self.metrics.local_addr()
    }

    /// The gateway it serves.
    #[must_use]
    pub fn gateway(&self) -> &Arc<Gateway> {
        &self.gateway
    }

    /// Serves until the stop.
    pub fn run(self) {
        self.run_until(stopped());
    }

    /// Serves until `stop` resolves, then stops as at SIGTERM.
    fn run_until(self, stop: impl Future<Output = ()>) {
        let blocking = self.gateway.config().limits.in_flight + 16;
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(self.gateway.config().workers())
            .thread_name("ngfxe-gateway")
            .max_blocking_threads(blocking)
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(self.serve(stop));
        // a fetch still on the blocking pool past the drain is not waited for
        rt.shutdown_timeout(Duration::from_secs(1));
    }

    /// Serves on its own threads (tests, a local stack started in process) until the process ends or
    /// [`Spawned::stop`].
    pub fn spawn(self) -> Spawned {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        // dropping the handle does not stop the server
        let stop = async move {
            if rx.await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        let thread = std::thread::Builder::new()
            .name(String::from("ngfxe-gateway"))
            .spawn(move || self.run_until(stop))
            .ok();
        Spawned { stop: tx, thread }
    }

    /// Serves until `stop` resolves, then stops.
    async fn serve(self, stop: impl Future<Output = ()>) {
        let gw = self.gateway;
        let (Ok(api), Ok(admin), Ok(metrics)) = (
            TcpListener::from_std(self.api),
            TcpListener::from_std(self.admin),
            TcpListener::from_std(self.metrics),
        ) else {
            return;
        };
        let limits = gw.config().limits.clone();
        let (stop_tx, stop_rx) = watch::channel(false);
        tokio::spawn(crate::admin::serve(
            admin,
            Arc::clone(&self.ready),
            Arc::clone(&gw),
            Port::Admin,
        ));
        tokio::spawn(crate::admin::serve(
            metrics,
            Arc::clone(&self.ready),
            Arc::clone(&gw),
            Port::Metrics,
        ));
        // the log's counted refusals written as their minutes end
        let flusher = Arc::clone(&gw);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(10));
            loop {
                every.tick().await;
                flusher.log().flush(flusher.clock().now_ms());
            }
        });
        self.ready.store(true, Ordering::SeqCst);
        let connections = Arc::new(Semaphore::new(limits.connections));
        let sockets = Arc::new(Semaphore::new(SOCKETS_COUNTED));
        let refusing = Arc::new(Semaphore::new(REFUSING_MAX));
        tokio::pin!(stop);
        loop {
            let (stream, peer) = tokio::select! {
                a = api.accept() => match a {
                    Ok(x) => x,
                    Err(_) => {
                        // out of descriptors and the like: pause a moment, never spin
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    }
                },
                () = &mut stop => break,
            };
            let _ = stream.set_nodelay(true);
            match Arc::clone(&connections).try_acquire_owned() {
                Ok(permit) => {
                    let ctx = Ctx {
                        gw: Arc::clone(&gw),
                        peer: peer.ip(),
                        stop: stop_rx.clone(),
                        sockets: Arc::clone(&sockets),
                    };
                    tokio::spawn(async move {
                        let _permit = permit;
                        connection(ctx, stream).await;
                    });
                }
                Err(_) => {
                    gw.metrics().inc(Metric::ConnectionsRefused, &[]);
                    // a few refusals at a time read the request before answering (closing with it unread would reset
                    // the connection and lose the answer); past them, the connection is dropped
                    if let Ok(p) = Arc::clone(&refusing).try_acquire_owned() {
                        let gw = Arc::clone(&gw);
                        tokio::spawn(async move {
                            let _p = p;
                            refuse(gw, stream).await;
                        });
                    }
                }
            }
        }
        // the stop: unready, no new connection, every connection and socket told, all awaited until the drain ends
        self.ready.store(false, Ordering::SeqCst);
        drop(api);
        let _ = stop_tx.send(true);
        let drain = gw.config().drain;
        let all = |s: &Arc<Semaphore>, n: usize| {
            let s = Arc::clone(s);
            async move {
                let _ = s.acquire_many(u32::try_from(n).unwrap_or(u32::MAX)).await;
            }
        };
        let _ = tokio::time::timeout(drain, async {
            tokio::join!(all(&connections, limits.connections), all(&sockets, SOCKETS_COUNTED));
        })
        .await;
    }
}

/// A server serving on its own threads ([`Server::spawn`]); dropping it leaves it serving until the process ends.
pub struct Spawned {
    stop: tokio::sync::oneshot::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Spawned {
    /// Stops the server as SIGTERM does, and waits for its end.
    pub fn stop(self) {
        let _ = self.stop.send(());
        if let Some(t) = self.thread {
            let _ = t.join();
        }
    }
}

/// Resolves at the process's stop: SIGTERM (Kubernetes', Docker's), or Ctrl-C.
async fn stopped() {
    #[cfg(unix)]
    {
        if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// What every request of a connection needs.
#[derive(Clone)]
struct Ctx {
    gw: Arc<Gateway>,
    peer: IpAddr,
    stop: watch::Receiver<bool>,
    /// The relay's sockets, counted for the stop.
    sockets: Arc<Semaphore>,
}

/// One connection's requests, until it closes, idles out, the stop comes, or it becomes the relay's socket.
async fn connection(ctx: Ctx, stream: TcpStream) {
    let gw = Arc::clone(&ctx.gw);
    let _open = gw.metrics().open();
    let limits = ctx.gw.config().limits.clone();
    let requests = Arc::new(Requests::default());
    let io = TokioIo::new(Heads::new(stream, limits.request_time, Arc::clone(&requests)));
    let mut stop = ctx.stop.clone();
    let svc = service_fn(move |req| {
        let ctx = ctx.clone();
        let requests = Arc::clone(&requests);
        async move {
            requests.begun.fetch_add(1, Ordering::SeqCst);
            requests.serving.store(true, Ordering::SeqCst);
            let r = answer(ctx, req).await;
            // the relay's socket: its frames are never a head's
            if r.status() != hyper::StatusCode::SWITCHING_PROTOCOLS {
                requests.serving.store(false, Ordering::SeqCst);
            }
            Ok::<_, Infallible>(r)
        }
    });
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        // a kept-alive connection idles longer than cloudflared keeps one (90 s), so the tunnel closes first
        .header_read_timeout(limits.idle)
        .max_buf_size(HEAD_MAX)
        .max_headers(HEADERS_MAX)
        .keep_alive(true);
    let conn = builder.serve_connection(io, svc).with_upgrades();
    tokio::pin!(conn);
    tokio::select! {
        _ = conn.as_mut() => {}
        () = until_stop(&mut stop) => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
        }
    }
}

/// Resolves once the stop is sent (never when its sender is gone without one).
async fn until_stop(stop: &mut watch::Receiver<bool>) {
    while !*stop.borrow() {
        if stop.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// A request's answer: the relay's upgrade, or the checks, the body and the fetch.
async fn answer(ctx: Ctx, mut req: hyper::Request<Incoming>) -> hyper::Response<Full<Bytes>> {
    let Ctx {
        gw,
        peer,
        stop,
        sockets,
    } = ctx;
    let head = Head::of(&req);
    // the relay's WebSocket: once upgraded, the connection belongs to its socket until it closes
    if head.path() == RELAY_V1 {
        return match crate::relay::upgrade(&gw, &head, peer) {
            Err(r) => r.into_http(true),
            Ok(up) => {
                let accept = up.accept.clone();
                let upgrading = hyper::upgrade::on(&mut req);
                let gw = Arc::clone(&gw);
                tokio::spawn(async move {
                    let Ok(counted) = sockets.acquire_owned().await else {
                        return;
                    };
                    if let Ok(io) = upgrading.await {
                        crate::relay::serve(gw, TokioIo::new(io), up, stop).await;
                    }
                    drop(counted);
                });
                crate::relay::switching(&accept)
            }
        };
    }
    let time = gw.config().limits.request_time;
    match gw.check(&head, peer) {
        Checked::Answer(r) => {
            // its body read and dropped, so the connection stays usable and the answer is never lost to a reset; a body
            // that says it is past the bound is never read: answered at once, the connection closed
            let read = head.length().is_none_or(|n| n <= BODY_MAX) && drain(req.into_body(), time).await;
            r.into_http(!read)
        }
        Checked::Counts(c) => {
            let body = match tokio::time::timeout(time, Limited::new(req.into_body(), COUNTS_MAX).collect()).await {
                Ok(Ok(b)) => b.to_bytes(),
                Ok(Err(e)) => {
                    let why = if e.downcast_ref::<http_body_util::LengthLimitError>().is_some() {
                        Unread::TooLarge
                    } else {
                        Unread::Broken
                    };
                    return crate::counts::unread(&gw, c, why).into_http(true);
                }
                Err(_) => return crate::counts::unread(&gw, c, Unread::Late).into_http(true),
            };
            crate::counts::report(&gw, c, &body).into_http(false)
        }
        Checked::Diag(d) => {
            let body = match tokio::time::timeout(time, Limited::new(req.into_body(), DIAG_MAX).collect()).await {
                Ok(Ok(b)) => b.to_bytes(),
                Ok(Err(e)) => {
                    let why = if e.downcast_ref::<http_body_util::LengthLimitError>().is_some() {
                        Unread::TooLarge
                    } else {
                        Unread::Broken
                    };
                    return crate::diag::unread(&gw, d, why).into_http(true);
                }
                Err(_) => return crate::diag::unread(&gw, d, Unread::Late).into_http(true),
            };
            crate::diag::batch(&gw, d, &body).into_http(false)
        }
        Checked::Fetch(a) => {
            let body = match tokio::time::timeout(time, Limited::new(req.into_body(), BODY_MAX).collect()).await {
                Ok(Ok(b)) => b.to_bytes(),
                Ok(Err(e)) => {
                    let why = if e.downcast_ref::<http_body_util::LengthLimitError>().is_some() {
                        Unread::TooLarge
                    } else {
                        Unread::Broken
                    };
                    return gw.unread(a, why).into_http(true);
                }
                Err(_) => return gw.unread(a, Unread::Late).into_http(true),
            };
            // the hosted client on its own runtime; a blocking internet on the blocking pool (Gateway::fetch)
            Box::pin(gw.fetch(a, &body)).await.into_http(false)
        }
    }
}

/// A body read and dropped, at most [`BODY_MAX`] octets within `time`: whether it was read whole.
async fn drain(body: Incoming, time: Duration) -> bool {
    matches!(
        tokio::time::timeout(time, Limited::new(body, BODY_MAX).collect()).await,
        Ok(Ok(_))
    )
}

/// Past the connections' bound: a `503` and the connection closed, with the CORS headers when the request is the app's,
/// so the page reads its `Retry-After` instead of a network failure.
async fn refuse(gw: Arc<Gateway>, stream: TcpStream) {
    let svc = service_fn(move |req: hyper::Request<Incoming>| {
        let gw = Arc::clone(&gw);
        async move {
            let cors = gw.is_app(&Head::of(&req));
            let _ = drain(req.into_body(), Duration::from_secs(1)).await;
            let r = Response::plain(503, "the gateway is busy").with("Retry-After", "1");
            Ok::<_, Infallible>(gw.finish(r, cors).into_http(true))
        }
    });
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(1))
        .keep_alive(false);
    let _ = tokio::time::timeout(
        Duration::from_secs(3),
        builder.serve_connection(TokioIo::new(stream), svc),
    )
    .await;
}

/// A connection's requests as its stream sees them: how many the service began, and whether one is in progress (for
/// good once it is the relay's socket).
#[derive(Debug, Default)]
struct Requests {
    begun: AtomicU64,
    serving: AtomicBool,
}

/// A connection's stream: a new connection's first octet, and every request's whole head once its first octet has come,
/// within the request's time. Between requests the keep-alive idle is hyper's, and a request's body the service's.
/// Without this limit a connection silent from its start, or a head dripped an octet at a time, would hold its
/// connection for the whole idle (`cloudflared` sends at once and whole).
struct Heads {
    inner: TcpStream,
    limit: Duration,
    requests: Arc<Requests>,
    /// The deadline of the head (or the first octet) that is coming, and the requests begun when it was set.
    deadline: Option<(Pin<Box<tokio::time::Sleep>>, u64)>,
}

impl Heads {
    fn new(inner: TcpStream, limit: Duration, requests: Arc<Requests>) -> Heads {
        Heads {
            inner,
            limit,
            requests,
            deadline: Some((Box::pin(tokio::time::sleep(limit)), 0)),
        }
    }
}

impl AsyncRead for Heads {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.inner).poll_read(cx, buf);
        let begun = self.requests.begun.load(Ordering::SeqCst);
        // a deadline whose head has come whole (a request begun since) is done
        if self.deadline.as_ref().is_some_and(|(_, at)| *at != begun) {
            self.deadline = None;
        }
        if self.requests.serving.load(Ordering::SeqCst) {
            return r;
        }
        match r {
            Poll::Ready(Ok(())) if buf.filled().len() > before => {
                // a head begun: whole within the limit from its first octet
                if self.deadline.is_none() {
                    let limit = self.limit;
                    self.deadline = Some((Box::pin(tokio::time::sleep(limit)), begun));
                }
                r
            }
            Poll::Ready(_) => r,
            Poll::Pending => {
                let late = self
                    .deadline
                    .as_mut()
                    .is_some_and(|(d, _)| d.as_mut().poll(cx).is_ready());
                if late {
                    Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "no whole request head in the request's time",
                    )))
                } else {
                    Poll::Pending
                }
            }
        }
    }
}

impl AsyncWrite for Heads {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}
