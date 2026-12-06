// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge`'s server ([`Server`]); [`super`] says what it serves and refuses. It serves no files: a page has its
//! own static server.

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ngfxe_site_policy::{CSP, base_headers};
use ngfxe_ws::{self as ws, Kind, Message};

use super::{LINK_PATH, NAMES, news, query, unescape};

/// The largest request head read.
const HEAD_MAX: usize = 16 * 1024;

/// What a bridge is bound with.
#[derive(Clone, Debug)]
pub struct Options {
    /// The port on 127.0.0.1 (0: any free one, for tests).
    pub port: u16,
    /// The pages' origins a link's WebSocket is accepted from (`bridge --allow-origin`).
    pub origins: Vec<String>,
}

/// A line for the console (the CLI prints them).
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

struct Shared {
    port: u16,
    origins: Vec<String>,
    links: Mutex<BTreeSet<String>>,
    say: Say,
}

/// A bound bridge.
pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    /// Binds 127.0.0.1:`o.port`.
    ///
    /// # Errors
    /// The host's refusal to bind (the port in use).
    pub fn bind(o: Options, say: Say) -> io::Result<Server> {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, o.port))?;
        let port = listener.local_addr()?.port();
        Ok(Server {
            listener,
            shared: Arc::new(Shared {
                port,
                origins: o.origins,
                links: Mutex::new(BTreeSet::new()),
                say,
            }),
        })
    }

    /// The address bound.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.shared.port))
    }

    /// Serves until the process ends: a thread per connection.
    pub fn run(self) {
        for s in self.listener.incoming() {
            let Ok(s) = s else { continue };
            let sh = Arc::clone(&self.shared);
            let _ = std::thread::Builder::new()
                .name("ngfxe-bridge".to_owned())
                .spawn(move || {
                    let _ = connection(&sh, s);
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
    while !buf.ends_with(b"\r\n\r\n") {
        if buf.len() >= HEAD_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a request head past 16 KiB"));
        }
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

/// Sends a plain-text refusal with the site's headers.
fn refuse(s: &mut TcpStream, status: &str, why: &str) {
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

fn connection(sh: &Arc<Shared>, mut s: TcpStream) -> io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    let head = read_head(&mut s)?;
    let host = head.header("Host").unwrap_or_default().to_owned();
    if !host_ok(&host, sh.port) {
        (sh.say)(&format!("refused a request for host `{host}` (DNS rebinding?)"));
        refuse(&mut s, "421 Misdirected Request", "not this server's host name");
        return Ok(());
    }
    let (path, q) = head.target.split_once('?').unwrap_or((&head.target, ""));
    let upgrade = head
        .header("Upgrade")
        .is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
    if head.method == "GET" && path == LINK_PATH && upgrade {
        return link(sh, s, &head, q);
    }
    refuse(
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

fn link(sh: &Arc<Shared>, mut s: TcpStream, head: &Head, q: &str) -> io::Result<()> {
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
        refuse(&mut s, "403 Forbidden", "not an allowed origin");
        return Ok(());
    }
    let (Some(key), Some(name)) = (head.header("Sec-WebSocket-Key"), query(q, "name")) else {
        refuse(&mut s, "400 Bad Request", "a WebSocket with a name");
        return Ok(());
    };
    let Some(name) = NAMES.iter().copied().find(|n| *n == name) else {
        refuse(&mut s, "400 Bad Request", "name is fbus or ir");
        return Ok(());
    };
    let spec = query(q, "listen").and_then(unescape).unwrap_or_default();
    s.write_all(
        format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            ws::accept_key(key)
        )
        .as_bytes(),
    )?;
    s.set_read_timeout(None)?;
    let s: Socket = Arc::new(s);
    let writer: Writer = Arc::new(Mutex::new(Arc::clone(&s)));
    let close = |w: &Writer| {
        let w = lock(w);
        let _ = (&**w).write_all(&ws::close_frame(ws::close::NORMAL, ""));
        let _ = (&**w).flush();
    };
    if !lock(&sh.links).insert(name.to_owned()) {
        (sh.say)(&format!("link {name}: refused a second page (one page per link)"));
        let _ = say_news(&writer, news::BUSY);
        close(&writer);
        let _ = s.shutdown(Shutdown::Both);
        return Ok(());
    }
    let listener = loopback(&spec)
        .and_then(|a| TcpListener::bind(a).map_err(|e| crate::tcp::say("cannot bind the address (in use?)", &e)));
    let listener = match listener {
        Ok(l) => l,
        Err(why) => {
            (sh.say)(&format!("link {name}: refused {spec}: {why}"));
            let _ = say_news(&writer, &news::say(news::REFUSED, &why));
            close(&writer);
            lock(&sh.links).remove(name);
            let _ = s.shutdown(Shutdown::Both);
            return Ok(());
        }
    };
    let addr = listener.local_addr().map_or_else(|_| spec.clone(), |a| a.to_string());
    listener.set_nonblocking(true)?;
    (sh.say)(&format!("link {name}: listening on {addr} for a PC tool"));
    say_news(&writer, &news::say(news::LISTENING, &addr))?;
    let stop = Arc::new(AtomicBool::new(false));
    let client: Arc<Mutex<Option<Socket>>> = Arc::new(Mutex::new(None));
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
                                        let mut buf = [0u8; 4096];
                                        loop {
                                            match (&*rd).read(&mut buf) {
                                                Ok(0) | Err(_) => break,
                                                Ok(n) => {
                                                    if ws::send(&mut &**lock(&writer), Kind::Binary, &buf[..n]).is_err()
                                                    {
                                                        break;
                                                    }
                                                }
                                            }
                                        }
                                        *lock(&client) = None;
                                        say(&format!("link {name}: the PC tool left"));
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
                if let Some(c) = lock(&client).as_ref() {
                    let _ = (&**c).write_all(&b);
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
    lock(&sh.links).remove(name);
    (sh.say)(&format!("link {name}: the page closed it"));
    let _ = s.shutdown(Shutdown::Both);
    Ok(())
}

/// What `ngfxe bridge` prints before it serves: the browsers' limits on a hosted page reaching a loopback bridge.
pub const BRIDGE_LIMITS: &str = "\
A page hosted elsewhere reaches this bridge over ws://127.0.0.1, and the browser stands in between:
  - Chrome 142 and later ask the person first (Local Network Access: a public page reaching the loopback or the
    local network, WebSockets included from Chrome 147); Firefox does the same from 147 (WebSockets from 154).
    Allow it when the page asks, or the links stay closed.
  - Safari blocks it outright: an https page may not open ws:// to the loopback (mixed content), and there is no
    prompt. Use the page previewed on this computer there (`npm run preview`, http://127.0.0.1:8431/app/).
  - The page's own Content-Security-Policy must allow ws://127.0.0.1 (connect-src): the local preview's allows
    this bridge's port; a hosted site's does not, so the links stay off.
Only the origins given with --allow-origin may open a link; the tools connect to 127.0.0.1 only.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_origins_and_queries() {
        assert!(host_ok("127.0.0.1:8432", 8432));
        assert!(host_ok("LOCALHOST:8432", 8432));
        assert!(!host_ok("evil.example:8432", 8432));
        assert!(!host_ok("127.0.0.1:8431", 8432));
        let sh = Shared {
            port: 8432,
            origins: vec!["https://page.example/".into(), "http://127.0.0.1:8431".into()],
            links: Mutex::new(BTreeSet::new()),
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
        assert_eq!(query("name=fbus&listen=5555", "listen"), Some("5555"));
        assert_eq!(unescape("127.0.0.1%3A5555").as_deref(), Some("127.0.0.1:5555"));
        assert_eq!(unescape("%zz"), None);
        assert_eq!(unescape("127.0.0.1%+A5555"), None, "an escape's digits take no sign");
        assert!(loopback("5555").is_ok());
        assert!(loopback("*:5555").is_err());
        assert!(loopback("nonsense").is_err());
    }
}
