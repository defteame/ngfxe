// SPDX-License-Identifier: MPL-2.0

//! The TCP endpoint over a real loopback socket: one client at a time, bytes both ways untouched, a close or a reset
//! reported once, a browser's connection closed before the phone hears it, and the listen spec's refusals. The session tests the
//! UART's side.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use ngfxe_hostlink::link::HostLink;
use ngfxe_hostlink::tcp::BAD_SPEC;
use ngfxe_hostlink::{Endpoint, LinkState, Links, TcpEndpoint};

fn client(addr: &str) -> TcpStream {
    let s = TcpStream::connect(addr).expect("a client connects");
    s.set_nonblocking(true).expect("non-blocking");
    s
}

/// Polls until `cond` holds or a wall second has gone.
fn poll_until(ep: &mut TcpEndpoint, mut cond: impl FnMut(&mut TcpEndpoint) -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(1) {
        let _ = ep.poll();
        if cond(ep) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

/// What a non-blocking client has received so far; `None` once the server closed it.
fn recv(s: &mut TcpStream, out: &mut Vec<u8>) -> Option<()> {
    let mut b = [0u8; 256];
    match s.read(&mut b) {
        Ok(0) => None,
        Ok(k) => {
            out.extend_from_slice(&b[..k]);
            Some(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Some(()),
        Err(_) => None,
    }
}

#[test]
fn one_far_end_bytes_both_ways_and_two_sessions_in_one_poll() {
    let mut ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    assert!(addr.starts_with("127.0.0.1:") && !addr.ends_with(":0"), "{addr}");

    // the phone talks to an open cable: lost, counted, nothing blocks
    assert_eq!(ep.write(b"hello"), 0);
    assert_eq!(ep.counts().dropped, 5);

    // a client: 200 bytes in, in order, untouched
    let mut a = client(&addr);
    let big: Vec<u8> = (0..200u8).collect();
    a.write_all(&big).expect("the client sends");
    let mut got = Vec::new();
    assert!(poll_until(&mut ep, |ep| {
        let mut b = [0u8; 64];
        let n = ep.read(&mut b);
        got.extend_from_slice(&b[..n]);
        got.len() >= 200
    }));
    assert!(ep.connected());
    assert_eq!(got, big);
    assert_eq!(ep.peer(), a.local_addr().unwrap().to_string());

    // the phone answers: the client gets it
    assert_eq!(ep.write(&[0x1E, 0x0C, 0x00, 0x7F]), 4);
    let mut back = Vec::new();
    let t0 = Instant::now();
    while back.len() < 4 && t0.elapsed() < Duration::from_secs(1) {
        let _ = ep.poll();
        let _ = recv(&mut a, &mut back);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(back, [0x1E, 0x0C, 0x00, 0x7F]);

    // a second far end while the first is there: refused
    let mut b = client(&addr);
    let mut gone = false;
    let t0 = Instant::now();
    while !gone && t0.elapsed() < Duration::from_secs(1) {
        let _ = ep.poll();
        gone = recv(&mut b, &mut Vec::new()).is_none();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(gone, "the second client was closed");
    assert_eq!(ep.counts().refused, 1);
    drop(b);

    // the first sends its last bytes and closes, the next connects before the next poll: two clients, not one plus a
    // refusal, the first one's bytes first
    a.write_all(b"LAST").expect("the last bytes");
    drop(a);
    std::thread::sleep(Duration::from_millis(50));
    let mut d = client(&addr);
    d.write_all(&[0x55, 0x55, 0x1E, 0x00]).expect("the next client's bytes");
    std::thread::sleep(Duration::from_millis(50));
    let mut got = Vec::new();
    assert!(poll_until(&mut ep, |ep| {
        let mut b = [0u8; 64];
        let n = ep.read(&mut b);
        got.extend_from_slice(&b[..n]);
        got.len() >= 8
    }));
    assert_eq!(got, b"LAST\x55\x55\x1E\x00");
    assert!(ep.connected());
    assert_eq!(ep.counts().clients, 2);
    assert_eq!(ep.counts().refused, 1, "not refused");
    drop(d);
}

/// The poll reports the first client gone and the next one new at once when both happen between two polls.
#[test]
fn a_close_and_a_connect_between_polls_are_gone_and_new() {
    let mut ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let a = client(&addr);
    assert!(poll_until(&mut ep, |ep| ep.connected()));
    drop(a);
    std::thread::sleep(Duration::from_millis(50));
    let _d = client(&addr);
    std::thread::sleep(Duration::from_millis(50));
    let mut seen = ngfxe_hostlink::Polled::default();
    let t0 = Instant::now();
    while !(seen.gone && seen.new) && t0.elapsed() < Duration::from_secs(1) {
        let p = ep.poll();
        seen.gone |= p.gone;
        seen.new |= p.new;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(seen.gone && seen.new, "{seen:?}");
    assert_eq!(ep.counts().clients, 2);
}

/// A tool that came and went before a poll saw it doesn't keep out the one that waits behind it.
#[test]
fn a_tool_gone_before_its_first_poll_leaves_the_next_its_place() {
    let mut ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    drop(client(&addr));
    std::thread::sleep(Duration::from_millis(50));
    let next = client(&addr);
    let peer = next.local_addr().unwrap().to_string();
    assert!(
        poll_until(&mut ep, |ep| ep.peer() == peer),
        "refused: {:?}",
        ep.counts()
    );
    assert_eq!((ep.counts().clients, ep.counts().refused), (2, 0));
}

/// A client that closes with bytes it never read resets the connection. The check a frontend makes before it writes a
/// slice's bytes (the pump polls first) sees it, once; the poll after it does not report it again.
#[test]
fn a_reset_is_seen_by_the_check_before_a_write() {
    let mut ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let a = client(&addr);
    assert!(poll_until(&mut ep, |ep| ep.connected()));
    assert!(!ep.check(), "connected");
    assert_eq!(ep.write(b"never read"), 10);
    std::thread::sleep(Duration::from_millis(50));
    drop(a);
    std::thread::sleep(Duration::from_millis(50));
    assert!(ep.check(), "the check sees the client gone");
    assert!(!ep.connected());
    assert!(!ep.check(), "once");
    assert!(!ep.poll().gone, "and the poll does not report it again");
    assert_eq!(ep.write(b"after"), 0, "the phone's bytes after the close: dropped");
    assert_eq!(ep.counts().dropped, 5);
}

/// A read that finds the connection closed drops the client; the next check reports it, so the `client gone` line is
/// printed even when a tool closes as soon as it has its answer.
#[test]
fn a_close_a_read_finds_is_reported_by_the_next_check() {
    let mut ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let a = client(&addr);
    assert!(poll_until(&mut ep, |ep| ep.connected()));
    drop(a);
    std::thread::sleep(Duration::from_millis(50));
    let mut b = [0u8; 16];
    assert_eq!(ep.read(&mut b), 0);
    assert!(!ep.connected(), "the read dropped it");
    assert!(ep.check(), "the check reports it");
    assert!(!ep.check(), "once");
    assert!(!ep.poll().gone);
    assert_eq!(ep.counts().clients, 1);
}

/// A version request, as `ngfxe fbus identify` and gnokii send it.
const IDENTIFY: [u8; 16] = [
    0x1E, 0x00, 0x0C, 0x1B, 0x00, 0x08, 0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60, 0x13, 0x75,
];

/// Drives a link as a frontend does, 1 ms a slice, for `ms` of wall: the bytes it would give the phone, and its lines.
fn drive(links: &mut Links<TcpEndpoint>, ms: u64) -> (Vec<u8>, Vec<String>) {
    let (mut bytes, mut lines) = (Vec::new(), Vec::new());
    for i in 1..=ms {
        links.check(i, &mut lines);
        for c in links.after_slice(i, i, 0, &mut lines) {
            match c {
                ngfxe_emu_proto::api::Command::LinkBytes { bytes: b, .. } => bytes.extend(b),
                c => panic!("a link gives the phone bytes alone: {c:?}"),
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    (bytes, lines)
}

/// A WebRTC connection of a page's is closed as a request is, and the port's one seat is free for a tool.
#[test]
fn a_pages_webrtc_connection_does_not_take_the_tools_place() {
    let ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let mut links = Links::with([Some(ep), None], false, false, 1_000);
    for first in [
        &[0x00, 0x03, 0x00, 0x08, 0x21, 0x12, 0xA4, 0x42, 0x2F, 0x67][..],
        &[0x00, 0x64, 0x00, 0x01, 0x00, 0x50, 0x21, 0x12, 0xA4, 0x42, 0x4D, 0x56][..],
        &[0x80, 0x46, 0x01, 0x03, 0x01, 0x00, 0x2D][..],
    ] {
        let mut page = client(&addr);
        page.write_all(first).expect("the browser sends");
        let (bytes, lines) = drive(&mut links, 60);
        assert!(bytes.is_empty(), "{bytes:02X?}");
        assert!(
            lines.iter().any(|l| l.contains("not a PC tool")),
            "{first:02X?}: {lines:?}"
        );
        assert!(!links.active(), "the cable is free again");
    }
}

/// A tool that takes nothing any more (stopped in a debugger, its machine suspended) is let go after a while, in words, and
/// the next one is served. One that only says nothing stays.
#[test]
fn a_tool_that_stops_reading_is_let_go() {
    let ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let mut link = HostLink::new("FBUS", ep, None, false, 1_000);
    let mut lines = Vec::new();
    let turn = |link: &mut HostLink<TcpEndpoint>, lines: &mut Vec<String>| {
        link.check(1, lines);
        link.poll(1, 1, 0, lines);
        std::thread::sleep(Duration::from_millis(5));
    };
    let stopped = client(&addr);
    while !link.connected() {
        turn(&mut link, &mut lines);
    }
    let t0 = Instant::now();
    let much = vec![0x55; 60_000];
    while link.connected() && t0.elapsed() < Duration::from_secs(20) {
        // the phone talks on: more than the computer holds for a tool that does not read
        link.from_phone(&much, 1, 1, &mut lines);
        turn(&mut link, &mut lines);
    }
    assert!(!link.connected(), "the cable is free again");
    assert!(link.tool_stopped());
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[1], "FBUS client let go at step 1: it stopped answering");
    drop(stopped);
    let _next = client(&addr);
    while !link.connected() {
        turn(&mut link, &mut lines);
    }
    assert!(!link.tool_stopped(), "another came");
}

/// What a browser sends when a page asks it to reach the port: closed, with its line and its count, and the phone is
/// given nothing, whether the request comes whole or in parts. The next tool is served.
#[test]
fn a_web_request_is_closed_and_the_phone_hears_nothing() {
    let ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let mut links = Links::with([Some(ep), None], false, false, 1_000);
    let mut request = format!(
        "POST / HTTP/1.1\r\nHost: {addr}\r\nOrigin: https://page.example\r\nContent-Type: text/plain\r\n\
         Content-Length: {}\r\n\r\n",
        IDENTIFY.len()
    )
    .into_bytes();
    request.extend(IDENTIFY);

    for (n, cut) in [(1, request.len()), (2, 3)] {
        let mut page = client(&addr);
        page.write_all(&request[..cut]).expect("the browser sends");
        let (mut bytes, mut lines) = drive(&mut links, 30);
        let _ = page.write_all(&request[cut..]); // closed already, or its rest
        let (more, after) = drive(&mut links, 50);
        bytes.extend(more);
        lines.extend(after);
        assert!(bytes.is_empty(), "cut at {cut}: {bytes:02X?}");
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.ends_with(": not a PC tool (a browser's connection)"))
                .count(),
            1,
            "{lines:?}"
        );
        assert!(!links.active(), "the cable is free again");
        assert!(recv(&mut page, &mut Vec::new()).is_none(), "the connection was closed");
        let report = links.reports().remove(0);
        assert!(report.contains(&format!(", {n} closed as a browser's;")), "{report}");
        assert!(report.contains("; 0 byte(s) in,"), "{report}");
    }

    let mut tool = client(&addr);
    tool.write_all(&IDENTIFY).expect("the tool sends");
    let (bytes, lines) = drive(&mut links, 50);
    assert_eq!(bytes, IDENTIFY);
    assert!(lines.iter().any(|l| l.contains("connected at step")), "{lines:?}");
}

/// The guard judges bytes, never silence: a client that says nothing stays, hears the phone, and is served when it
/// speaks.
#[test]
fn a_silent_client_stays_connected() {
    let ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let mut links = Links::with([Some(ep), None], false, false, 1_000);
    let mut tool = client(&addr);
    let (bytes, _) = drive(&mut links, 300);
    assert!(bytes.is_empty() && links.active());
    let link = links.link(ngfxe_emu_proto::common::LinkId::FBUS).expect("the cable");
    link.from_phone(&[0x1E, 0xFF], 1, 1, &mut Vec::new());
    let mut heard = Vec::new();
    std::thread::sleep(Duration::from_millis(50));
    assert!(recv(&mut tool, &mut heard).is_some());
    assert_eq!(heard, [0x1E, 0xFF]);
    tool.write_all(&IDENTIFY).expect("the tool sends");
    assert_eq!(drive(&mut links, 50).0, IDENTIFY);
}

/// What the link is doing, as a person is told it: waiting, a tool connected with its own bytes counted, waiting again.
#[test]
fn a_links_state_follows_the_tool() {
    let ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let waiting = LinkState::Listening { addr: addr.clone() };
    let mut links = Links::with([Some(ep), None], false, true, 1_000);
    let state = |l: &mut Links<TcpEndpoint>| {
        l.link(ngfxe_emu_proto::common::LinkId::FBUS)
            .expect("the cable")
            .state()
    };
    assert_eq!(state(&mut links), waiting);
    for _ in 0..2 {
        let mut tool = client(&addr);
        let peer = tool.local_addr().expect("its address").to_string();
        tool.write_all(&IDENTIFY).expect("the tool sends");
        let _ = drive(&mut links, 50);
        assert_eq!(
            state(&mut links),
            LinkState::Connected {
                peer,
                bytes_in: 16,
                bytes_out: 0
            },
            "counted from its own start"
        );
        drop(tool);
        let _ = drive(&mut links, 50);
        assert_eq!(state(&mut links), waiting);
    }
}

#[test]
fn listen_specs_and_their_refusals() {
    for bad in ["not-a-port", "1.2.3:5"] {
        assert_eq!(TcpEndpoint::open(bad).expect_err("refused").words, BAD_SPEC, "{bad}");
    }
    let ep = TcpEndpoint::open("localhost:0").expect("localhost is 127.0.0.1");
    assert!(ep.addr().starts_with("127.0.0.1:"), "{}", ep.addr());
    // a port in use: the bind's words and the host's number
    let busy = TcpEndpoint::open(ep.addr()).expect_err("in use");
    assert!(busy.words.starts_with("cannot bind the address (in use?)"), "{busy}");
    let port = ep
        .addr()
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .expect("its port");
    assert_eq!(busy.state, LinkState::PortTaken { port });
}
