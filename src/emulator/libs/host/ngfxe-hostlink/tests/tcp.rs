// SPDX-License-Identifier: MPL-2.0

//! The TCP endpoint over a real loopback socket: one client at a time, bytes both ways untouched, a close or a reset
//! reported once, and the listen spec's refusals. The session tests the UART's side.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use ngfxe_hostlink::tcp::BAD_SPEC;
use ngfxe_hostlink::{Endpoint, TcpEndpoint};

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
    d.write_all(b"NEXT").expect("the next client's bytes");
    std::thread::sleep(Duration::from_millis(50));
    let mut got = Vec::new();
    assert!(poll_until(&mut ep, |ep| {
        let mut b = [0u8; 64];
        let n = ep.read(&mut b);
        got.extend_from_slice(&b[..n]);
        got.len() >= 8
    }));
    assert_eq!(got, b"LASTNEXT");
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

#[test]
fn listen_specs_and_their_refusals() {
    assert_eq!(TcpEndpoint::open("not-a-port").map(|_| ()), Err(String::from(BAD_SPEC)));
    assert_eq!(TcpEndpoint::open("1.2.3:5").map(|_| ()), Err(String::from(BAD_SPEC)));
    let ep = TcpEndpoint::open("localhost:0").expect("localhost is 127.0.0.1");
    assert!(ep.addr().starts_with("127.0.0.1:"), "{}", ep.addr());
    // a port in use: the bind's words and the host's number
    let busy = TcpEndpoint::open(ep.addr()).map(|_| ()).unwrap_err();
    assert!(busy.starts_with("cannot bind the address (in use?)"), "{busy}");
}
