// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge` over real loopback sockets: its refusals (another host name, another origin, anything but a link)
//! and a link relaying a PC tool both ways, but never a browser's connection. `ngfxe-site-policy` tests the header policy.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use ngfxe_hostlink::bridge::{OpenError, Options, PROTOCOL, Server, ask};
use ngfxe_ws as ws;

/// The page previewed on this computer (`npm run preview`): the origin a bridge takes links from.
const PAGE: &str = "http://127.0.0.1:8431";

fn open(ports: &[u16], origins: &[&str]) -> Result<Server, OpenError> {
    Server::open(
        Options {
            ports: ports.to_vec(),
            origins: origins.iter().map(|o| (*o).to_owned()).collect(),
        },
        Arc::new(|_: &str| {}),
    )
}

fn bridge(origins: &[&str]) -> SocketAddr {
    open(&[0], origins).expect("a loopback port").spawn()
}

/// A request's status line and headers, and its body.
fn get(addr: SocketAddr, path: &str, host: &str) -> (String, Vec<String>, Vec<u8>) {
    let mut s = TcpStream::connect(addr).expect("connects");
    write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").expect("sends");
    let mut all = Vec::new();
    s.read_to_end(&mut all).expect("reads");
    let text = String::from_utf8_lossy(&all).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.lines().map(str::to_owned);
    let status = lines.next().unwrap_or_default();
    (status, lines.collect(), body.as_bytes().to_vec())
}

/// A WebSocket client's connection: the handshake's status line, and the stream after it.
///
/// The answer's head is read a byte at a time: a buffered reader could take the server's first frames with it (on
/// Linux the `101` and a `busy` arrive in one read) and lose them.
fn ws_open(addr: SocketAddr, protocol: &str, origin: &str) -> (String, TcpStream) {
    let mut s = TcpStream::connect(addr).expect("connects");
    s.set_read_timeout(Some(Duration::from_secs(10))).expect("a timeout");
    write!(
        s,
        "GET /link HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: {origin}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Protocol: {protocol}\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n",
        addr.port()
    )
    .expect("sends");
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut b).expect("the handshake's answer");
        head.push(b[0]);
    }
    let status = String::from_utf8_lossy(&head)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned();
    (status, s)
}

/// A page's link: the handshake, then its request.
fn link(addr: SocketAddr, name: &str, listen: &str, origin: &str) -> TcpStream {
    let (status, mut page) = ws_open(addr, PROTOCOL, origin);
    assert!(status.contains("101"), "{origin}: {status}");
    page.write_all(&ws::client_frame(
        ws::Opcode::Text,
        ask(name, listen).as_bytes(),
        [1, 2, 3, 4],
    ))
    .expect("the page asks");
    page
}

/// The next frame a server sent: its opcode and payload.
fn ws_read(s: &mut impl Read) -> (u8, Vec<u8>) {
    let mut h = [0u8; 2];
    s.read_exact(&mut h).expect("a frame");
    let len = match h[1] & 0x7F {
        126 => {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).expect("a length");
            usize::from(u16::from_be_bytes(b))
        }
        127 => {
            let mut b = [0u8; 8];
            s.read_exact(&mut b).expect("a length");
            usize::try_from(u64::from_be_bytes(b)).expect("a size")
        }
        n => usize::from(n),
    };
    let mut p = vec![0u8; len];
    s.read_exact(&mut p).expect("a payload");
    (h[0] & 0x0F, p)
}

fn text(s: &mut impl Read) -> String {
    let (op, p) = ws_read(s);
    assert_eq!(op, 1, "a text frame");
    String::from_utf8(p).expect("UTF-8")
}

#[test]
fn the_bridges_protections() {
    let addr = bridge(&[PAGE]);
    let host = format!("127.0.0.1:{}", addr.port());
    // no files, no page: links only, each answer with the policy
    let (status, headers, _) = get(addr, "/", &host);
    assert!(status.contains("404"), "{status}");
    for h in [
        "Content-Security-Policy: script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; manifest-src 'self'; \
         worker-src 'self'; frame-ancestors 'none'",
        "Cross-Origin-Resource-Policy: same-origin",
        "X-Content-Type-Options: nosniff",
    ] {
        assert!(headers.iter().any(|x| x == h), "{h} in {headers:?}");
    }
    assert!(get(addr, "/index.html", &host).0.contains("404"));
    assert!(get(addr, "/link", &host).0.contains("404"), "a link is a WebSocket");
    // DNS rebinding: another name for this address is not this server
    assert!(
        get(addr, "/", &format!("evil.example:{}", addr.port()))
            .0
            .contains("421")
    );
    assert!(get(addr, "/", &format!("localhost:{}", addr.port())).0.contains("404"));
    // a link from an origin it does not name is refused before the handshake: its own among them
    for origin in ["http://evil.example", &format!("http://127.0.0.1:{}", addr.port())] {
        let (status, _) = ws_open(addr, PROTOCOL, origin);
        assert!(status.contains("403"), "{origin}: {status}");
    }
    // and one that does not speak the bridge's protocol
    let (status, _) = ws_open(addr, "chat", PAGE);
    assert!(status.contains("400"), "{status}");
    // what it is, for a second bridge: nothing about who uses it
    assert_eq!(get(addr, "/about", &host).2, format!("{PROTOCOL}\n").into_bytes());
}

/// The page learns that it has found the bridge from the handshake, before it has said anything about the phone.
#[test]
fn the_bridge_names_its_protocol_before_the_page_asks() {
    let addr = bridge(&[PAGE]);
    let mut s = TcpStream::connect(addr).expect("connects");
    s.set_read_timeout(Some(Duration::from_secs(10))).expect("a timeout");
    write!(
        s,
        "GET /link HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: {PAGE}\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Protocol: other, {PROTOCOL}\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        addr.port()
    )
    .expect("sends");
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut b).expect("the answer");
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head);
    assert!(
        head.contains(&format!("\r\nSec-WebSocket-Protocol: {PROTOCOL}\r\n")),
        "{head}"
    );
}

#[test]
fn a_link_relays_a_pc_tool_both_ways() {
    let addr = bridge(&[PAGE]);
    let mut page = link(addr, "fbus", "127.0.0.1:0", PAGE);
    let listening = text(&mut page);
    let tool_addr = listening.strip_prefix("listening ").expect("the port").to_owned();
    // the tool comes, its bytes go to the page, the page's to it
    let mut tool = TcpStream::connect(&tool_addr).expect("the tool connects");
    tool.set_read_timeout(Some(Duration::from_secs(10))).expect("a timeout");
    assert!(text(&mut page).starts_with("new 127.0.0.1:"));
    tool.write_all(&[0x1E, 0x00, 0x0C, 0xD1]).expect("the tool sends");
    let (op, b) = ws_read(&mut page);
    assert_eq!((op, b.as_slice()), (2, [0x1E, 0x00, 0x0C, 0xD1].as_slice()));
    page.write_all(&ws::client_frame(
        ws::Opcode::Binary,
        &[0x1E, 0x0C, 0x00, 0x7F],
        [3, 1, 4, 1],
    ))
    .expect("the page sends");
    let mut got = [0u8; 4];
    tool.read_exact(&mut got).expect("the tool reads");
    assert_eq!(got, [0x1E, 0x0C, 0x00, 0x7F]);
    // a second tool is turned away while the first is there
    let second = TcpStream::connect(&tool_addr).expect("a second tool");
    assert_eq!(text(&mut page), "refused-client");
    drop(second);
    drop(tool);
    assert_eq!(text(&mut page), "gone");
    // a link that cannot listen where it is asked to says why
    let mut ir = link(addr, "ir", "*:5555", PAGE);
    assert!(text(&mut ir).starts_with("refused a web page's links listen on 127.0.0.1 only"));
}

/// A browser's request to a tool's port is closed at the bridge: the page is told, and given none of its bytes. The
/// next tool is served.
#[test]
fn a_web_request_to_a_tools_port_never_reaches_the_page() {
    let addr = bridge(&[PAGE]);
    let mut page = link(addr, "fbus", "127.0.0.1:0", PAGE);
    let listening = text(&mut page);
    let tool_addr = listening.strip_prefix("listening ").expect("the port").to_owned();
    let mut browser = TcpStream::connect(&tool_addr).expect("the browser connects");
    browser
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    browser
        .write_all(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 4\r\n\r\n\x1E\x00\x0C\xD1")
        .expect("sends");
    assert!(text(&mut page).starts_with("new 127.0.0.1:"));
    assert_eq!(text(&mut page), "not-a-tool", "no bytes before it");
    assert_eq!(text(&mut page), "gone");
    assert!(
        matches!(browser.read(&mut [0u8; 8]), Ok(0) | Err(_)),
        "the connection was closed"
    );
    let mut tool = TcpStream::connect(&tool_addr).expect("the tool connects");
    assert!(text(&mut page).starts_with("new 127.0.0.1:"));
    tool.write_all(&[0x55, 0x1E, 0x00, 0x0C]).expect("the tool sends");
    assert_eq!(ws_read(&mut page), (2, vec![0x55, 0x1E, 0x00, 0x0C]));
}

/// A page's WebRTC connection is closed at the bridge as a request is.
#[test]
fn a_webrtc_connection_to_a_tools_port_never_reaches_the_page() {
    let addr = bridge(&[PAGE]);
    let mut page = link(addr, "fbus", "127.0.0.1:0", PAGE);
    let listening = text(&mut page);
    let tool_addr = listening.strip_prefix("listening ").expect("the port").to_owned();
    for first in [
        &[0x00, 0x03, 0x00, 0x08, 0x21, 0x12, 0xA4, 0x42, 0x2F, 0x67][..],
        &[0x00, 0x64, 0x00, 0x01, 0x00, 0x50, 0x21, 0x12, 0xA4, 0x42, 0x4D, 0x56][..],
        &[0x80, 0x46, 0x01, 0x03, 0x01, 0x00, 0x2D][..],
    ] {
        let mut browser = TcpStream::connect(&tool_addr).expect("the browser connects");
        for b in first {
            let _ = browser.write_all(&[*b]);
        }
        assert!(text(&mut page).starts_with("new 127.0.0.1:"));
        assert_eq!(text(&mut page), "not-a-tool", "{first:02X?}: no bytes before it");
        assert_eq!(text(&mut page), "gone");
    }
}

/// A tool that takes nothing any more is let go: the page is told, its own close is heard, and the link is free for the
/// next tool and the next page.
#[test]
fn a_tool_that_stops_reading_does_not_keep_the_link() {
    let addr = bridge(&[PAGE]);
    let port = free_port();
    let mut page = link(addr, "fbus", &port.to_string(), PAGE);
    assert_eq!(text(&mut page), format!("listening 127.0.0.1:{port}"));
    let stopped = TcpStream::connect(("127.0.0.1", port)).expect("the tool connects");
    assert!(text(&mut page).starts_with("new 127.0.0.1:"));
    // the phone talks on from a thread of its own: the page's socket fills while the bridge waits for the tool
    page.set_write_timeout(Some(Duration::from_secs(15)))
        .expect("a timeout");
    let page = Arc::new(page);
    let phone = Arc::clone(&page);
    let talk = std::thread::spawn(move || {
        let frame = ws::client_frame(ws::Opcode::Binary, &vec![0x55; 60_000], [1, 2, 3, 4]);
        (0..400).all(|_| (&*phone).write_all(&frame).is_ok())
    });
    page.set_read_timeout(Some(Duration::from_secs(20))).expect("a timeout");
    assert_eq!(text(&mut &*page), "stalled");
    assert_eq!(text(&mut &*page), "gone");
    assert!(
        talk.join().expect("the phone's thread"),
        "the bridge reads the page again"
    );
    drop(stopped);
    let mut tool = TcpStream::connect(("127.0.0.1", port)).expect("the next tool connects");
    assert!(text(&mut &*page).starts_with("new 127.0.0.1:"));
    tool.write_all(&[0x55, 0x1E]).expect("the tool sends");
    assert_eq!(ws_read(&mut &*page), (2, vec![0x55, 0x1E]));
}

#[test]
fn the_bridge_serves_the_origins_it_names() {
    let addr = bridge(&["https://page.example", PAGE]);
    let (status, _) = ws_open(addr, PROTOCOL, "http://127.0.0.1:1");
    assert!(status.contains("403"), "{status}");
    for (origin, name) in [("https://page.example", "fbus"), (PAGE, "ir")] {
        let mut page = link(addr, name, "127.0.0.1:0", origin);
        assert!(text(&mut page).starts_with("listening 127.0.0.1:"));
    }
}

/// A port no one listens on, as free as a moment ago.
fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("a port");
    l.local_addr().expect("its address").port()
}

/// Two phones in two pages each have their cable, on a port of their own; the same port twice is busy, and a port
/// another program has is taken.
#[test]
fn each_page_has_its_own_link_by_port() {
    let addr = bridge(&[PAGE]);
    let (a, b) = (free_port(), free_port());
    let mut first = link(addr, "fbus", &a.to_string(), PAGE);
    assert_eq!(text(&mut first), format!("listening 127.0.0.1:{a}"));
    let mut second = link(addr, "fbus", &b.to_string(), PAGE);
    assert_eq!(text(&mut second), format!("listening 127.0.0.1:{b}"));
    let mut same = link(addr, "fbus", &a.to_string(), PAGE);
    assert_eq!(text(&mut same), "busy");
    let other = TcpListener::bind("127.0.0.1:0").expect("another program");
    let port = other.local_addr().expect("its address").port();
    let mut taken = link(addr, "fbus", &port.to_string(), PAGE);
    assert!(text(&mut taken).starts_with("taken cannot bind the address (in use?)"));
    // a page that leaves gives its port back
    drop(first);
    let t0 = std::time::Instant::now();
    loop {
        let mut again = link(addr, "fbus", &a.to_string(), PAGE);
        if text(&mut again).starts_with("listening") {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(5), "the port comes free");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The bridge takes the first port that is free, past another program and past a web server that answers everything.
#[test]
fn the_bridge_takes_the_first_free_port() {
    let silent = TcpListener::bind("127.0.0.1:0").expect("another program");
    let web = TcpListener::bind("127.0.0.1:0").expect("a web server");
    let (a, b) = (
        silent.local_addr().expect("its address").port(),
        web.local_addr().expect("its address").port(),
    );
    std::thread::spawn(move || {
        for s in web.incoming() {
            let Ok(mut s) = s else { return };
            let _ = s.read(&mut [0u8; 1024]);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nhello\n");
        }
    });
    let c = free_port();
    let first = open(&[a, b, c], &[PAGE]).expect("the third is free");
    assert_eq!(first.addr().port(), c);
    let first = first.spawn();
    // every port taken: named, the bridge's own aside
    match open(&[a, b], &[PAGE]).expect_err("both are other programs'") {
        OpenError::Taken(ports) => assert_eq!(ports, [a, b]),
        e => panic!("{e}"),
    }
    // a second bridge says where the first is, even with an earlier port free since
    let early = free_port();
    match open(&[early, a, first.port()], &[PAGE]).expect_err("one is enough") {
        OpenError::Running(port) => assert_eq!(port, c),
        e => panic!("{e}"),
    }
    assert!(TcpListener::bind(("127.0.0.1", early)).is_ok(), "and it holds no port");
}

/// Connections that never ask for anything are few, and do not last: a page cannot use the bridge up.
#[test]
fn connections_that_ask_for_nothing_are_few_and_short() {
    let addr = bridge(&[PAGE]);
    let idle: Vec<TcpStream> = (0..24).map(|_| TcpStream::connect(addr).expect("connects")).collect();
    let closed = || {
        idle.iter()
            .filter(|s| {
                s.set_nonblocking(true).expect("non-blocking");
                let mut s: &TcpStream = s;
                !matches!(s.read(&mut [0u8; 8]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
            })
            .count()
    };
    // a busy machine lets the bridge run late: until eight are closed, then a moment in which no ninth may be
    let t0 = std::time::Instant::now();
    while closed() < 8 && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(closed(), 8, "sixteen are heard at once");
    drop(idle);
    let t0 = std::time::Instant::now();
    while !matches!(std::panic::catch_unwind(|| get(addr, "/", &format!("127.0.0.1:{}", addr.port())).0), Ok(s) if s.contains("404"))
    {
        assert!(t0.elapsed() < Duration::from_secs(8), "the bridge serves again");
        std::thread::sleep(Duration::from_millis(50));
    }
}
