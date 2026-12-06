// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge` over real loopback sockets: its refusals (another host name, another origin, anything but a link)
//! and a link relaying a PC tool both ways. `ngfxe-site-policy` tests the header policy.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use ngfxe_hostlink::bridge::{Options, Server};
use ngfxe_ws as ws;

/// The page previewed on this computer (`npm run preview`): the origin a bridge takes links from.
const PAGE: &str = "http://127.0.0.1:8431";

fn bridge(origins: &[&str]) -> SocketAddr {
    let s = Server::bind(
        Options {
            port: 0,
            origins: origins.iter().map(|o| (*o).to_owned()).collect(),
        },
        Arc::new(|_: &str| {}),
    )
    .expect("a loopback port");
    s.spawn()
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
fn ws_open(addr: SocketAddr, path: &str, origin: &str) -> (String, TcpStream) {
    let mut s = TcpStream::connect(addr).expect("connects");
    s.set_read_timeout(Some(Duration::from_secs(10))).expect("a timeout");
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: {origin}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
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

/// The next frame a server sent: its opcode and payload.
fn ws_read(s: &mut TcpStream) -> (u8, Vec<u8>) {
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

fn text(s: &mut TcpStream) -> String {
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
        let (status, _) = ws_open(addr, "/link?name=fbus&listen=0", origin);
        assert!(status.contains("403"), "{origin}: {status}");
    }
}

#[test]
fn a_link_relays_a_pc_tool_both_ways() {
    let addr = bridge(&[PAGE]);
    let origin = PAGE;
    let (status, mut page) = ws_open(addr, "/link?name=fbus&listen=127.0.0.1%3A0", origin);
    assert!(status.contains("101"), "{status}");
    let listening = text(&mut page);
    let tool_addr = listening.strip_prefix("listening ").expect("the port").to_owned();
    // a second page for the same link: busy
    let (status, mut other) = ws_open(addr, "/link?name=fbus&listen=127.0.0.1%3A0", origin);
    assert!(status.contains("101"));
    assert_eq!(text(&mut other), "busy");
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
    let (_, mut ir) = ws_open(addr, "/link?name=ir&listen=*%3A5555", origin);
    assert!(text(&mut ir).starts_with("refused a web page's links listen on 127.0.0.1 only"));
}

#[test]
fn the_bridge_serves_the_origins_it_names() {
    let addr = bridge(&["https://page.example", PAGE]);
    let (status, _) = ws_open(addr, "/link?name=fbus&listen=0", "http://127.0.0.1:1");
    assert!(status.contains("403"), "{status}");
    for (origin, name) in [("https://page.example", "fbus"), (PAGE, "ir")] {
        let (status, mut page) = ws_open(addr, &format!("/link?name={name}&listen=127.0.0.1%3A0"), origin);
        assert!(status.contains("101"), "{origin}: {status}");
        assert!(text(&mut page).starts_with("listening 127.0.0.1:"));
    }
}
