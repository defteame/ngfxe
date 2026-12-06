// SPDX-License-Identifier: MPL-2.0

//! The relay's far ends: a socket's links as tasks. A TCP link is a connection; a UDP flow is a socket connected to its
//! far address, so only that address's datagrams come back. Each opens under the relay's rules
//! (`ngfxe_emu_proto::relay::refusal`: the public internet only, not port 0, not the mail port) and the hosted guard
//! (`ngfxe-host-fetch`'s: the addresses IANA marks not globally reachable, the server's own), at most [`LINKS_MAX`] at
//! once a socket. A link opens within [`Limits::link_connect`] and ends after [`Limits::link_idle`] with nothing either
//! way, after [`Limits::link_life`] in all, or past [`Limits::link_octets`] either way.
//!
//! Back-pressure: the far ends' octets wait for the page's socket in its [`Backlog`]; a link stops reading its far end
//! while [`BACKLOG_MAX`] octets wait, and reads again as the socket's writer takes them.
//!
//! Canned ([`Far::echo`], `NGFXE_GW_INTERNET=canned:DIR`): every link opens and echoes at once, with no network and the
//! same answers every run; a TCP link to port 80 is the canned echo's web server (`ngfxe_host_fetch::echo::Web`), which
//! answers one request and closes.
//!
//! A link's task ends with its link; dropping the [`Far`] (the socket's end) ends them all.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use ngfxe_emu_proto::relay::{CHUNK_MAX, LINKS_MAX, Proto, refusal};
use ngfxe_host_fetch::relay::{RelayAnswer, RelayAsk, RelayFailure};
use ngfxe_host_fetch::{Guard, echo};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::time::Instant;

use crate::config::Limits;

/// The far ends' octets a socket holds for the page at most \[S\]: what the page's slices take (the machine's 8 KiB feed
/// bounds it), with room for a few chunks in flight.
pub(crate) const BACKLOG_MAX: usize = 64 * 1024;

/// A UDP datagram read from a far end at most, octets (a longer one is cut, as the phone's own socket would).
const DATAGRAM_READ: usize = 2048;

/// Where a link's answers go: the socket's session.
pub(crate) trait Answers: Send + Sync {
    /// A far end's answer, carrying `held` octets of the [`Backlog`] (given back once written, or at once if it cannot
    /// be); false once the socket is over.
    fn answer(&self, a: RelayAnswer, held: usize) -> bool;
}

/// The far ends' octets waiting for the page's socket: room for [`BACKLOG_MAX`].
#[derive(Debug)]
pub(crate) struct Backlog(Semaphore);

impl Default for Backlog {
    fn default() -> Backlog {
        Backlog(Semaphore::new(BACKLOG_MAX))
    }
}

impl Backlog {
    /// Waits for room for `n` more octets; false once the backlog is closed.
    async fn room(&self, n: usize) -> bool {
        let n = u32::try_from(n.min(BACKLOG_MAX)).unwrap_or(u32::MAX);
        match self.0.acquire_many(n).await {
            Ok(p) => {
                p.forget();
                true
            }
            Err(_) => false,
        }
    }

    /// Frees room for `n` octets written to the page's socket (or dropped with it).
    pub(crate) fn taken(&self, n: usize) {
        if n > 0 {
            self.0.add_permits(n.min(BACKLOG_MAX));
        }
    }

    /// Closed: every wait for room ends (the page's socket is gone).
    pub(crate) fn close(&self) {
        self.0.close();
    }
}

/// What a link's task is told.
#[derive(Debug)]
enum Cmd {
    /// Octets for the far end (TCP), or a datagram (UDP).
    Send(Vec<u8>),
    /// The phone's side is done (TCP: its writing side shut).
    Close,
}

/// A link the socket holds: its task's channel (none for the canned relay).
#[derive(Debug)]
struct Link {
    to: Option<mpsc::UnboundedSender<Cmd>>,
    udp: bool,
    /// The canned echo's web server, on a TCP link to its port.
    web: Option<echo::Web>,
}

/// A link's limits.
#[derive(Clone, Copy, Debug)]
struct Lim {
    connect: Duration,
    idle: Duration,
    life: Duration,
    octets: u64,
}

/// One socket's far ends.
pub(crate) struct Far {
    echo: bool,
    guard: Guard,
    lim: Lim,
    backlog: Arc<Backlog>,
    links: BTreeMap<u32, Link>,
    /// Where the links' answers go.
    to: Weak<dyn Answers>,
    /// Dropped with the [`Far`]: every link's task ends.
    _ended: watch::Sender<()>,
    ended: watch::Receiver<()>,
}

impl std::fmt::Debug for Far {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Far")
            .field("echo", &self.echo)
            .field("links", &self.links)
            .finish_non_exhaustive()
    }
}

/// A failure's answer.
fn failed(id: u32, why: RelayFailure, detail: impl Into<String>) -> RelayAnswer {
    RelayAnswer::Failed {
        id,
        why,
        detail: detail.into(),
    }
}

impl Far {
    /// The network's far ends under `guard`, within `limits`, answering `to`. With the guard's `loopback` (a local
    /// gateway measured against its own far ends) the relay's rules are skipped for loopback only.
    #[must_use]
    pub(crate) fn network(guard: Guard, limits: &Limits, to: Weak<dyn Answers>) -> Far {
        let (tx, rx) = watch::channel(());
        Far {
            echo: false,
            guard,
            lim: Lim {
                connect: limits.link_connect,
                idle: limits.link_idle,
                life: limits.link_life,
                octets: limits.link_octets,
            },
            backlog: Arc::new(Backlog::default()),
            links: BTreeMap::new(),
            to,
            _ended: tx,
            ended: rx,
        }
    }

    /// The canned far ends: every link opens and echoes, under the same rules and guard.
    #[must_use]
    pub(crate) fn echo(guard: Guard, limits: &Limits, to: Weak<dyn Answers>) -> Far {
        Far {
            echo: true,
            ..Far::network(guard, limits, to)
        }
    }

    /// Its backlog, for the socket's writer.
    #[must_use]
    pub(crate) fn backlog(&self) -> Arc<Backlog> {
        Arc::clone(&self.backlog)
    }

    /// Forgets the link a `Failed` answer ended.
    pub(crate) fn settle(&mut self, a: &RelayAnswer) {
        if matches!(a, RelayAnswer::Failed { .. }) {
            self.links.remove(&a.id());
        }
    }

    /// The page's ask `a`: a link opened, octets or a datagram sent, a close. An immediate answer (a refusal, the canned
    /// relay's echo) is returned for the session to take after its lock; the links' tasks answer the rest.
    pub(crate) fn ask(&mut self, a: RelayAsk) -> Vec<RelayAnswer> {
        if self.echo {
            return self.echo_ask(a);
        }
        let mut now = Vec::new();
        match a {
            RelayAsk::Open { id, addr, port } => self.open_link(id, addr, port, None, &mut now),
            RelayAsk::Datagram { id, addr, port, data } => match self.links.get(&id) {
                Some(l) => {
                    if l.udp
                        && let Some(to) = &l.to
                    {
                        let _ = to.send(Cmd::Send(data));
                    }
                }
                None => self.open_link(id, addr, port, Some(data), &mut now),
            },
            RelayAsk::Send { id, data } => match self.links.get(&id).filter(|l| !l.udp).and_then(|l| l.to.as_ref()) {
                Some(to) => {
                    if to.send(Cmd::Send(data)).is_err() {
                        self.links.remove(&id);
                    }
                }
                None => now.push(failed(id, RelayFailure::Gone, "the relay has no such link")),
            },
            RelayAsk::Close { id } => {
                if let Some(to) = self.links.remove(&id).and_then(|l| l.to) {
                    let _ = to.send(Cmd::Close);
                }
            }
        }
        now
    }

    /// The canned relay's answers to `a`, at once: a link opens, what it is sent comes back, a close is answered.
    fn echo_ask(&mut self, a: RelayAsk) -> Vec<RelayAnswer> {
        let mut now = Vec::new();
        match a {
            RelayAsk::Open { id, addr, port } => match self.admit(id, addr, port, false) {
                Ok(()) => now.push(RelayAnswer::Opened { id }),
                Err(f) => now.push(f),
            },
            RelayAsk::Datagram { id, addr, port, data } => {
                let open = if self.links.contains_key(&id) {
                    Ok(())
                } else {
                    self.admit(id, addr, port, true)
                };
                match open {
                    Ok(()) => now.push(RelayAnswer::Datagram { id, data }),
                    Err(f) => now.push(f),
                }
            }
            RelayAsk::Send { id, data } => match self.links.get_mut(&id).filter(|l| !l.udp) {
                // the web server: its answer once the request is whole, then its close
                Some(Link { web: Some(w), .. }) => {
                    if let Some(a) = w.take(&data) {
                        now.push(RelayAnswer::Data { id, data: a });
                        now.push(RelayAnswer::Closed { id });
                    }
                }
                Some(_) => now.push(RelayAnswer::Data { id, data }),
                None => now.push(failed(id, RelayFailure::Gone, "the relay has no such link")),
            },
            RelayAsk::Close { id } => {
                // the web server closed its side when it answered
                if self
                    .links
                    .remove(&id)
                    .is_some_and(|l| !l.udp && !l.web.is_some_and(|w| w.answered()))
                {
                    now.push(RelayAnswer::Closed { id });
                }
            }
        }
        now
    }

    /// Whether link `id` to `addr`:`port` may open (the rules, the guard, the room): kept (no task yet), or refused with
    /// its answer.
    fn admit(&mut self, id: u32, addr: [u8; 4], port: u16, udp: bool) -> Result<(), RelayAnswer> {
        let ip = Ipv4Addr::from(addr);
        // a local gateway's own far ends on loopback: the guard decides alone
        let local = self.guard.loopback && ip.is_loopback();
        let why = refusal(addr, port, if udp { Proto::Udp } else { Proto::Tcp })
            .filter(|_| !local)
            .or_else(|| self.guard.allows_address(IpAddr::V4(ip)).err())
            .map(|w| (RelayFailure::Blocked, w))
            .or_else(|| {
                (self.links.len() >= LINKS_MAX)
                    .then_some((RelayFailure::Limit, "the relay carries no more links at once"))
            });
        if let Some((f, w)) = why {
            return Err(failed(id, f, w));
        }
        let web = (self.echo && !udp && port == echo::WEB_PORT).then(echo::Web::default);
        self.links.insert(id, Link { to: None, udp, web });
        Ok(())
    }

    /// A new link: TCP (`first` none) or a UDP flow with its first datagram; its task started.
    fn open_link(&mut self, id: u32, addr: [u8; 4], port: u16, first: Option<Vec<u8>>, now: &mut Vec<RelayAnswer>) {
        let udp = first.is_some();
        if let Err(f) = self.admit(id, addr, port, udp) {
            now.push(f);
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        if let Some(d) = first {
            let _ = tx.send(Cmd::Send(d));
        }
        if let Some(l) = self.links.get_mut(&id) {
            l.to = Some(tx);
        }
        let ctx = Ctx {
            id,
            far: SocketAddr::new(IpAddr::V4(Ipv4Addr::from(addr)), port),
            to: Weak::clone(&self.to),
            backlog: Arc::clone(&self.backlog),
            ended: self.ended.clone(),
            lim: self.lim,
        };
        if udp {
            tokio::spawn(udp_link(ctx, rx));
        } else {
            tokio::spawn(tcp_link(ctx, rx));
        }
    }
}

/// What a link's task holds.
struct Ctx {
    id: u32,
    far: SocketAddr,
    to: Weak<dyn Answers>,
    backlog: Arc<Backlog>,
    /// Changes (its sender gone) when the socket ends.
    ended: watch::Receiver<()>,
    lim: Lim,
}

impl Ctx {
    /// Answers `a` carrying `held` octets; false once the socket is over (its octets given back).
    fn answer(&self, a: RelayAnswer, held: usize) -> bool {
        match self.to.upgrade() {
            Some(s) => s.answer(a, held),
            None => {
                self.backlog.taken(held);
                false
            }
        }
    }

    /// Fails the link: `why`, in `words`.
    fn fail(&self, why: RelayFailure, words: impl Into<String>) {
        let _ = self.answer(failed(self.id, why, words), 0);
    }
}

/// Resolves once the socket ends (the [`Far`] dropped).
async fn socket_over(ended: &mut watch::Receiver<()>) {
    while ended.changed().await.is_ok() {}
}

/// Resolves once `done` turns true (one half of a link has ended it) or its sender is gone.
async fn link_over(done: &mut watch::Receiver<bool>) {
    while !*done.borrow_and_update() {
        if done.changed().await.is_err() {
            return;
        }
    }
}

/// When a link last carried anything, ms since it opened: its idle limit counts both ways.
struct Quiet {
    t0: Instant,
    last: AtomicU64,
}

impl Quiet {
    fn new() -> Quiet {
        Quiet {
            t0: Instant::now(),
            last: AtomicU64::new(0),
        }
    }

    fn touch(&self) {
        self.last.store(crate::ms(self.t0.elapsed()), Ordering::Relaxed);
    }

    /// When the link is idle, given `idle`.
    fn idle_at(&self, idle: Duration) -> Instant {
        self.t0 + Duration::from_millis(self.last.load(Ordering::Relaxed)) + idle
    }
}

/// A TCP link: opened within its time, the phone's octets written in order, the far end's read and answered, both
/// halves in this one task; the limits kept.
async fn tcp_link(ctx: Ctx, rx: mpsc::UnboundedReceiver<Cmd>) {
    let mut ended = ctx.ended.clone();
    let opening = tokio::select! {
        c = tokio::time::timeout(ctx.lim.connect, tokio::net::TcpStream::connect(ctx.far)) => c,
        () = socket_over(&mut ended) => return,
    };
    let stream = match opening {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return ctx.fail(RelayFailure::Refused, format!("{}: {e}", ctx.far)),
        Err(_) => {
            let words = format!("{}: no answer in {} s", ctx.far, ctx.lim.connect.as_secs());
            return ctx.fail(RelayFailure::Timeout, words);
        }
    };
    let _ = stream.set_nodelay(true);
    if !ctx.answer(RelayAnswer::Opened { id: ctx.id }, 0) {
        return;
    }
    let (rd, wr) = stream.into_split();
    carry(&ctx, rd, wr, rx, false).await;
}

/// A UDP flow: a socket connected to the far address, the phone's datagrams sent, the far end's answered.
async fn udp_link(ctx: Ctx, rx: mpsc::UnboundedReceiver<Cmd>) {
    let bound = async {
        let s = tokio::net::UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).await?;
        s.connect(ctx.far).await?;
        Ok::<_, std::io::Error>(s)
    };
    let sock = match bound.await {
        Ok(s) => Arc::new(s),
        Err(e) => return ctx.fail(RelayFailure::Other, format!("{}: {e}", ctx.far)),
    };
    carry(&ctx, Datagrams(Arc::clone(&sock)), Datagrams(sock), rx, true).await;
}

/// A UDP socket as a stream of datagrams: each read one datagram, each write one.
struct Datagrams(Arc<tokio::net::UdpSocket>);

impl AsyncRead for Datagrams {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.0.poll_recv(cx, buf)
    }
}

impl AsyncWrite for Datagrams {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        self.0.poll_send(cx, buf)
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
}

/// An open link, both ways, until it ends: the far end's octets are read, held in the backlog and answered; the
/// phone's are written in order. A failure of either half ends both; the far end's close (TCP) ends only the reading
/// half, the phone's only the writing half; the socket's end ends both.
async fn carry<R, W>(ctx: &Ctx, rd: R, wr: W, rx: mpsc::UnboundedReceiver<Cmd>, udp: bool)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let deadline = Instant::now() + ctx.lim.life;
    let quiet = Quiet::new();
    let (done, _) = watch::channel(false);
    tokio::join!(
        read_far(ctx, rd, udp, deadline, &quiet, &done),
        write_far(ctx, wr, rx, udp, deadline, &quiet, &done),
    );
}

/// The reading half: the far end's octets (TCP) or datagrams (UDP), each waiting for room in the backlog.
async fn read_far<R: AsyncRead + Unpin>(
    ctx: &Ctx,
    mut rd: R,
    udp: bool,
    deadline: Instant,
    quiet: &Quiet,
    done: &watch::Sender<bool>,
) {
    let mut ended = ctx.ended.clone();
    let mut stop = done.subscribe();
    let mut buf = vec![0u8; if udp { DATAGRAM_READ } else { CHUNK_MAX }];
    let mut down: u64 = 0;
    let end = |why: RelayFailure, words: String| {
        done.send_replace(true);
        ctx.fail(why, words);
    };
    loop {
        let got = tokio::select! {
            r = rd.read(&mut buf) => r,
            () = tokio::time::sleep_until(quiet.idle_at(ctx.lim.idle)) => {
                // the writing half may have carried something meanwhile
                if Instant::now() < quiet.idle_at(ctx.lim.idle) {
                    continue;
                }
                return end(RelayFailure::Timeout, format!("nothing either way in {} s", ctx.lim.idle.as_secs()));
            }
            () = tokio::time::sleep_until(deadline) => {
                return end(RelayFailure::Limit, format!("a link lasts {} s at most", ctx.lim.life.as_secs()));
            }
            () = link_over(&mut stop) => return,
            () = socket_over(&mut ended) => return,
        };
        let n = match got {
            Ok(0) if !udp => {
                // the far end's close: the phone's side may still send
                let _ = ctx.answer(RelayAnswer::Closed { id: ctx.id }, 0);
                return;
            }
            Ok(n) => n,
            Err(e) => return end(RelayFailure::Other, e.to_string()),
        };
        quiet.touch();
        down += n as u64;
        if down > ctx.lim.octets {
            return end(
                RelayFailure::Limit,
                format!("a link carries {} octets at most", ctx.lim.octets),
            );
        }
        // wait for room: the far end is not read meanwhile
        let room = tokio::select! {
            r = ctx.backlog.room(n) => r,
            () = link_over(&mut stop) => false,
            () = socket_over(&mut ended) => false,
        };
        if !room {
            return;
        }
        let data = buf[..n].to_vec();
        let a = if udp {
            RelayAnswer::Datagram { id: ctx.id, data }
        } else {
            RelayAnswer::Data { id: ctx.id, data }
        };
        if !ctx.answer(a, n) {
            done.send_replace(true);
            return;
        }
    }
}

/// The writing half: the phone's octets or datagrams, in order; the phone's close shuts the far end's writing side (a
/// flow's ends it).
async fn write_far<W: AsyncWrite + Unpin>(
    ctx: &Ctx,
    mut wr: W,
    mut rx: mpsc::UnboundedReceiver<Cmd>,
    udp: bool,
    deadline: Instant,
    quiet: &Quiet,
    done: &watch::Sender<bool>,
) {
    let mut ended = ctx.ended.clone();
    let mut stop = done.subscribe();
    let mut up: u64 = 0;
    loop {
        let cmd = tokio::select! {
            c = rx.recv() => c,
            () = tokio::time::sleep_until(deadline) => None,
            () = link_over(&mut stop) => None,
            () = socket_over(&mut ended) => None,
        };
        let Some(Cmd::Send(d)) = cmd else { break };
        up += d.len() as u64;
        if up > ctx.lim.octets {
            done.send_replace(true);
            ctx.fail(
                RelayFailure::Limit,
                format!("a link carries {} octets at most", ctx.lim.octets),
            );
            break;
        }
        let written = tokio::select! {
            r = wr.write_all(&d) => r.is_ok(),
            () = tokio::time::sleep_until(deadline) => false,
            () = link_over(&mut stop) => false,
            () = socket_over(&mut ended) => false,
        };
        if !written {
            break;
        }
        quiet.touch();
    }
    // a flow has no half-close: its end is both halves'
    if udp {
        done.send_replace(true);
    }
    let _ = wr.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_backlog_holds_its_bound_and_gives_room_back() {
        let b = Backlog::default();
        assert!(b.room(BACKLOG_MAX).await);
        assert_eq!(b.0.available_permits(), 0, "the bound all waiting");
        // full: wait until the writer takes some
        let waiting = tokio::time::timeout(Duration::from_millis(50), b.room(1)).await;
        assert!(waiting.is_err(), "no room while full");
        b.taken(1000);
        assert!(b.room(1000).await);
        b.close();
        assert!(!b.room(1).await, "closed: no wait");
    }
}
