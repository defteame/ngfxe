// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge`'s server ([`Server`]); [`super`] says what it serves and refuses. It serves no files: a page has its
//! own static server.

use std::collections::BTreeSet;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ngfxe_site_policy::{CSP, base_headers};
use ngfxe_ws::{self as ws, Kind, Message};

use super::{ABOUT_PATH, LINK_PATH, PROTOCOL, asked, news};
use crate::bind;
use crate::endpoint::STALL;
use crate::guard::{Guard, Taken};

/// The largest request head read.
const HEAD_MAX: usize = 16 * 1024;
/// How long a connection may take to send its head, and a link's page to say what it wants.
const HEAD_TIME: Duration = Duration::from_secs(5);
/// How often a link's reader looks whether its tool still has the link.
const LOOK_TIME: Duration = Duration::from_secs(1);
/// The connections served at once whose page has not asked for a link yet. Any page can open them, so they are few.
const PENDING_MAX: usize = 16;
/// The links open at once, each with its page: more than anyone has phones running.
const LINKS_MAX: usize = 16;
/// How long another program on a port has to say that it is a bridge.
const PROBE_TIME: Duration = Duration::from_millis(700);

/// What a bridge is opened with.
#[derive(Clone, Debug)]
pub struct Options {
    /// The ports on 127.0.0.1 it may take, the first free one first (0: any free one, for tests).
    pub ports: Vec<u16>,
    /// The pages' origins a link's WebSocket is accepted from.
    pub origins: Vec<String>,
}

/// Why a bridge did not open.
#[derive(Debug)]
pub enum OpenError {
    /// A bridge runs already, at this port: one is enough.
    Running(u16),
    /// Other programs have every port it may take.
    Taken(Vec<u16>),
    /// The host's refusal.
    Io(io::Error),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::Running(p) => write!(f, "a bridge runs already, on port {p}"),
            OpenError::Taken(ports) => {
                let ports: Vec<String> = ports.iter().map(ToString::to_string).collect();
                write!(f, "in use by other programs: {}", ports.join(", "))
            }
            OpenError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// A line for the console (the CLI prints them).
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

struct Shared {
    port: u16,
    origins: Vec<String>,
    /// The links open: a name and the port asked for.
    links: Mutex<BTreeSet<(&'static str, u16)>>,
    /// The connections whose page has not asked for a link yet, and the links.
    pending: AtomicUsize,
    open: AtomicUsize,
    say: Say,
}

/// One of a counted few, given back when dropped.
struct Slot<'a>(&'a AtomicUsize);

impl<'a> Slot<'a> {
    /// One of `max`, or `None` when they are all taken.
    fn take(of: &'a AtomicUsize, max: usize) -> Option<Slot<'a>> {
        of.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < max).then_some(n + 1))
            .ok()
            .map(|_| Slot(of))
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A bound bridge.
pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server")
            .field("port", &self.shared.port)
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a bridge answers at `port`.
fn is_bridge(port: u16) -> bool {
    let at = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let ask = || -> io::Result<Vec<u8>> {
        let mut s = TcpStream::connect_timeout(&at, PROBE_TIME)?;
        s.set_write_timeout(Some(PROBE_TIME))?;
        write!(
            s,
            "GET {ABOUT_PATH} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )?;
        let (t0, mut got, mut buf) = (Instant::now(), Vec::new(), [0u8; 1024]);
        while got.len() < HEAD_MAX {
            let left = PROBE_TIME.saturating_sub(t0.elapsed());
            if left.is_zero() {
                break;
            }
            s.set_read_timeout(Some(left))?;
            match s.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => got.extend_from_slice(&buf[..n]),
            }
        }
        Ok(got)
    };
    let Ok(answer) = ask() else { return false };
    // any version: whoever it serves, a second bridge would only get in its way
    let name = PROTOCOL.split('.').next().unwrap_or(PROTOCOL);
    let text = String::from_utf8_lossy(&answer);
    text.split_once("\r\n\r\n")
        .is_some_and(|(_, body)| body.trim().strip_prefix(name).is_some_and(|v| v.starts_with('.')))
}

impl Server {
    /// Binds the first free port of `o.ports` on 127.0.0.1, when none of them has a bridge.
    ///
    /// # Errors
    /// [`OpenError`]: a bridge runs already, other programs have every port, or the host refused.
    pub fn open(o: Options, say: Say) -> Result<Server, OpenError> {
        // every port is tried before one is kept: a bridge may be at a later one, the first having come free since
        let (mut free, mut taken) = (Vec::new(), Vec::new());
        for &port in &o.ports {
            match bind::listen(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)) {
                Ok(l) => free.push(l),
                Err(e) if bind::taken(&e) => taken.push(port),
                Err(e) => return Err(OpenError::Io(e)),
            }
        }
        if let Some(port) = taken.iter().copied().find(|p| is_bridge(*p)) {
            return Err(OpenError::Running(port));
        }
        let Some(listener) = free.into_iter().next() else {
            return Err(OpenError::Taken(taken));
        };
        let port = listener.local_addr().map_err(OpenError::Io)?.port();
        Ok(Server {
            listener,
            shared: Arc::new(Shared {
                port,
                origins: o.origins,
                links: Mutex::new(BTreeSet::new()),
                pending: AtomicUsize::new(0),
                open: AtomicUsize::new(0),
                say,
            }),
        })
    }

    /// The address bound.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.shared.port))
    }

    /// Serves until the process ends: a thread per connection, as many as the caps allow.
    pub fn run(self) {
        for s in self.listener.incoming() {
            let Ok(s) = s else { continue };
            let sh = Arc::clone(&self.shared);
            let _ = std::thread::Builder::new()
                .name("ngfxe-bridge".to_owned())
                .spawn(move || {
                    let Some(slot) = Slot::take(&sh.pending, PENDING_MAX) else {
                        return; // closed: too many at once
                    };
                    let _ = connection(&sh, s, slot);
                });
        }
    }

    /// Serves on its own thread (tests) and returns the address.
    #[must_use]
    pub fn spawn(self) -> SocketAddr {
        let addr = self.addr();
        let _ = std::thread::Builder::new()
            .name("ngfxe-bridge-accept".to_owned())
            .spawn(move || self.run());
        addr
    }
}

/// A request's head.
#[derive(Debug, Default)]
struct Head {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn read_head(s: &mut TcpStream) -> io::Result<Head> {
    let mut buf = Vec::with_capacity(1024);
    let mut b = [0u8; 1];
    let t0 = Instant::now();
    while !buf.ends_with(b"\r\n\r\n") {
        if buf.len() >= HEAD_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a request head past 16 KiB"));
        }
        let left = HEAD_TIME.saturating_sub(t0.elapsed());
        if left.is_zero() {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        s.set_read_timeout(Some(left))?;
        s.read_exact(&mut b)?;
        buf.push(b[0]);
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split(' ');
    let mut h = Head {
        method: parts.next().unwrap_or_default().to_owned(),
        target: parts.next().unwrap_or_default().to_owned(),
        headers: Vec::new(),
    };
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            h.headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    Ok(h)
}

/// Sends a plain-text answer with the site's headers.
fn answer(s: &mut TcpStream, status: &str, why: &str) {
    let body = format!("{why}\n");
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: \
         no-cache\r\n",
        body.len()
    );
    for (k, v) in base_headers(CSP) {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("Connection: close\r\n\r\n");
    let _ = s.write_all(out.as_bytes());
    let _ = s.write_all(body.as_bytes());
    let _ = s.flush();
}

/// The host names this server answers to: its loopback names with its port.
fn host_ok(host: &str, port: u16) -> bool {
    [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ]
    .iter()
    .any(|h| h.eq_ignore_ascii_case(host))
}

/// The origins a link may come from: those the bridge was given.
fn origin_ok(origin: Option<&str>, sh: &Shared) -> bool {
    let Some(o) = origin else { return false };
    sh.origins
        .iter()
        .any(|x| x.trim_end_matches('/').eq_ignore_ascii_case(o))
}

fn connection(sh: &Arc<Shared>, mut s: TcpStream, slot: Slot<'_>) -> io::Result<()> {
    let head = read_head(&mut s)?;
    let host = head.header("Host").unwrap_or_default().to_owned();
    if !host_ok(&host, sh.port) {
        (sh.say)(&format!("refused a request for host `{host}` (DNS rebinding?)"));
        answer(&mut s, "421 Misdirected Request", "not this server's host name");
        return Ok(());
    }
    let path = head.target.split_once('?').map_or(head.target.as_str(), |(p, _)| p);
    let upgrade = head
        .header("Upgrade")
        .is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
    if head.method == "GET" && path == LINK_PATH && upgrade {
        return link(sh, s, &head, slot);
    }
    if head.method == "GET" && path == ABOUT_PATH {
        answer(&mut s, "200 OK", PROTOCOL);
        return Ok(());
    }
    answer(
        &mut s,
        "404 Not Found",
        "the bridge serves links only (a WebSocket at /link)",
    );
    Ok(())
}

/// A link's socket, shared by reference between its threads and never cloned (clippy forbids `try_clone`): on Windows
/// a clone is an inheritable handle, which a child process would keep open.
type Socket = Arc<TcpStream>;

/// The page's socket for whole frames, one writer at a time.
type Writer = Arc<Mutex<Socket>>;

/// Writes text news to the worker.
fn say_news(w: &Writer, text: &str) -> io::Result<()> {
    ws::send(&mut &**lock(w), Kind::Text, text.as_bytes())
}

/// The far end of a link: the one tool that has it.
type Seat = Arc<Mutex<Option<Socket>>>;

/// Takes `tool` off `seat`; false when it has left it already.
fn leave(seat: &Seat, tool: &Socket) -> bool {
    let mut s = lock(seat);
    let here = s.as_ref().is_some_and(|c| Arc::ptr_eq(c, tool));
    if here {
        *s = None;
    }
    here
}

/// Relays a tool's bytes to the page until either closes or the tool has lost its `seat`; false when the connection is a
/// browser's, none of which was relayed.
fn tool_to_page(tool: &Socket, seat: &Seat, page: &Writer) -> bool {
    let mut guard = Guard::default();
    let mut buf = [0u8; 4096];
    loop {
        let n = match (&**tool).read(&mut buf) {
            Ok(n) if n > 0 => n,
            // nothing for a while: closing the socket elsewhere does not end a read that waits on Windows
            Err(e) if waited(&e) && lock(seat).as_ref().is_some_and(|c| Arc::ptr_eq(c, tool)) => continue,
            _ => return true,
        };
        match guard.take(&buf[..n]) {
            Taken::Held => {}
            Taken::Pass(b) => {
                if ws::send(&mut &**lock(page), Kind::Binary, &b).is_err() {
                    return true;
                }
            }
            Taken::Refused => return false,
        }
    }
}

/// Whether a read or a write ended because its time was up.
fn waited(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
}

/// Where a link may listen: its address on the loopback interface, or why not.
fn loopback(spec: &str) -> Result<SocketAddrV4, String> {
    let a = ngfxe_emu_session::spec::parse_listen(spec).ok_or_else(|| String::from(crate::tcp::BAD_SPEC))?;
    if a.ip != [127, 0, 0, 1] {
        return Err(String::from(
            "a web page's links listen on 127.0.0.1 only (ADDR * would open the phone to the network)",
        ));
    }
    Ok(SocketAddrV4::new(Ipv4Addr::LOCALHOST, a.port))
}

fn link(sh: &Arc<Shared>, mut s: TcpStream, head: &Head, pending: Slot<'_>) -> io::Result<()> {
    let origin = head.header("Origin");
    if !origin_ok(origin, sh) {
        (sh.say)(&format!(
            "refused a link from origin `{}` (not this server's page{})",
            origin.unwrap_or("(none)"),
            if sh.origins.is_empty() {
                ""
            } else {
                " nor an allowed one"
            }
        ));
        answer(&mut s, "403 Forbidden", "not an allowed origin");
        return Ok(());
    }
    let speaks = head
        .header("Sec-WebSocket-Protocol")
        .is_some_and(|p| p.split(',').any(|p| p.trim() == PROTOCOL));
    let (Some(key), true) = (head.header("Sec-WebSocket-Key"), speaks) else {
        answer(&mut s, "400 Bad Request", "a WebSocket that speaks ngfxe-bridge.1");
        return Ok(());
    };
    s.write_all(
        format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Protocol: {PROTOCOL}\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            ws::accept_key(key)
        )
        .as_bytes(),
    )?;
    // the page knows who it talks to now, and says which link it wants
    s.set_read_timeout(Some(HEAD_TIME))?;
    let wanted = match ws::recv(&mut &s, &mut &s) {
        Ok(Message::Data(Kind::Text, t)) => t,
        _ => return Ok(()),
    };
    let wanted = String::from_utf8_lossy(&wanted).into_owned();
    let Some((name, spec)) = asked(&wanted) else {
        let _ = s.write_all(&ws::close_frame(ws::close::PROTOCOL, "listen fbus|ir PORT"));
        return Ok(());
    };
    let spec = spec.to_owned();
    drop(pending);
    s.set_read_timeout(None)?;
    let s: Socket = Arc::new(s);
    let writer: Writer = Arc::new(Mutex::new(Arc::clone(&s)));
    let close = |w: &Writer| {
        let w = lock(w);
        let _ = (&**w).write_all(&ws::close_frame(ws::close::NORMAL, ""));
        let _ = (&**w).flush();
    };
    // why there is no link, to the page and the console
    let no = |word: &str, why: &str| {
        (sh.say)(&format!("link {name}: refused {spec}: {why}"));
        let _ = say_news(
            &writer,
            &if word == news::BUSY {
                word.to_owned()
            } else {
                news::say(word, why)
            },
        );
        close(&writer);
        let _ = s.shutdown(Shutdown::Both);
    };
    let Some(_open) = Slot::take(&sh.open, LINKS_MAX) else {
        no(news::REFUSED, "too many links are open");
        return Ok(());
    };
    let at = match loopback(&spec) {
        Ok(at) => at,
        Err(why) => {
            no(news::REFUSED, &why);
            return Ok(());
        }
    };
    // held while the link is open; two that ask for any free port (0) are never in each other's way
    let held = (name, at.port());
    if at.port() != 0 && !lock(&sh.links).insert(held) {
        no(news::BUSY, "another page has this link on this port");
        return Ok(());
    }
    let free = || {
        lock(&sh.links).remove(&held);
    };
    let listener = match bind::listen(at) {
        Ok(l) => l,
        Err(e) => {
            let word = if bind::taken(&e) { news::TAKEN } else { news::REFUSED };
            no(word, &crate::tcp::say("cannot bind the address (in use?)", &e));
            free();
            return Ok(());
        }
    };
    let addr = listener.local_addr().map_or_else(|_| spec.clone(), |a| a.to_string());
    listener.set_nonblocking(true)?;
    (sh.say)(&format!("link {name}: listening on {addr} for a PC tool"));
    say_news(&writer, &news::say(news::LISTENING, &addr))?;
    let stop = Arc::new(AtomicBool::new(false));
    let client: Seat = Arc::new(Mutex::new(None));
    // the far end: one tool at a time, its bytes to the page
    let accept = {
        let (stop, client, writer, say) = (
            Arc::clone(&stop),
            Arc::clone(&client),
            Arc::clone(&writer),
            Arc::clone(&sh.say),
        );
        std::thread::Builder::new()
            .name(format!("ngfxe-link-{name}"))
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((c, peer)) => {
                            if lock(&client).is_some() {
                                drop(c);
                                let _ = say_news(&writer, news::REFUSED_CLIENT);
                                continue;
                            }
                            // on Windows an accepted socket takes its listener's non-blocking mode: the reads below
                            // must block, or the first empty read would end the tool's connection
                            let _ = c.set_nonblocking(false);
                            let _ = c.set_nodelay(true);
                            let _ = c.set_write_timeout(Some(STALL));
                            let _ = c.set_read_timeout(Some(LOOK_TIME));
                            let c: Socket = Arc::new(c);
                            let rd = Arc::clone(&c);
                            *lock(&client) = Some(c);
                            say(&format!("link {name}: a PC tool connected from {peer}"));
                            let _ = say_news(&writer, &news::say(news::NEW, &peer.to_string()));
                            let (client, writer, say) = (Arc::clone(&client), Arc::clone(&writer), Arc::clone(&say));
                            let _ =
                                std::thread::Builder::new()
                                    .name(format!("ngfxe-link-{name}-in"))
                                    .spawn(move || {
                                        let tool = tool_to_page(&rd, &client, &writer);
                                        if !leave(&client, &rd) {
                                            return; // let go already, and said so
                                        }
                                        if tool {
                                            say(&format!("link {name}: the PC tool left"));
                                        } else {
                                            let _ = rd.shutdown(Shutdown::Both);
                                            say(&format!(
                                                "link {name}: closed {peer}: not a PC tool (a browser's connection)"
                                            ));
                                            let _ = say_news(&writer, news::NOT_A_TOOL);
                                        }
                                        let _ = say_news(&writer, news::GONE);
                                    });
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(10)),
                    }
                }
            })
    };
    // the page: its bytes to the tool
    let (mut rd, mut wr) = (&*s, &*s);
    loop {
        match ws::recv(&mut rd, &mut wr) {
            Ok(Message::Data(Kind::Binary, b)) => {
                // not under the lock: the wait for a tool that does not read is not the others'
                let tool = lock(&client).clone();
                if let Some(c) = tool
                    && let Err(e) = (&*c).write_all(&b)
                    && waited(&e)
                    && leave(&client, &c)
                {
                    (sh.say)(&format!("link {name}: let the PC tool go: it stopped answering"));
                    let _ = say_news(&writer, news::STALLED);
                    let _ = say_news(&writer, news::GONE);
                    let _ = c.shutdown(Shutdown::Both);
                }
            }
            Ok(Message::Data(Kind::Text, _)) => {}
            Ok(Message::Closed) | Err(_) => break,
        }
    }
    stop.store(true, Ordering::Relaxed);
    if let Some(c) = lock(&client).take() {
        let _ = c.shutdown(Shutdown::Both);
    }
    if let Ok(t) = accept {
        let _ = t.join();
    }
    free();
    (sh.say)(&format!("link {name}: the page closed it"));
    let _ = s.shutdown(Shutdown::Both);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_origins_and_addresses() {
        assert!(host_ok("127.0.0.1:8432", 8432));
        assert!(host_ok("LOCALHOST:8432", 8432));
        assert!(!host_ok("evil.example:8432", 8432));
        assert!(!host_ok("127.0.0.1:8431", 8432));
        let sh = Shared {
            port: 8432,
            origins: vec!["https://page.example/".into(), "http://127.0.0.1:8431".into()],
            links: Mutex::new(BTreeSet::new()),
            pending: AtomicUsize::new(0),
            open: AtomicUsize::new(0),
            say: Arc::new(|_: &str| {}),
        };
        assert!(origin_ok(Some("http://127.0.0.1:8431"), &sh));
        assert!(origin_ok(Some("https://page.example"), &sh));
        assert!(
            !origin_ok(Some("http://127.0.0.1:8432"), &sh),
            "the bridge's own origin serves no page"
        );
        assert!(!origin_ok(Some("http://evil.example"), &sh));
        assert!(!origin_ok(None, &sh));
        assert!(loopback("5555").is_ok());
        assert!(loopback("*:5555").is_err());
        assert!(loopback("nonsense").is_err());
    }
}
