// SPDX-License-Identifier: MPL-2.0

//! The relay's WebSocket over loopback, with no internet (the canned relay echoes under the hosted rules and guard):
//! off unless asked, named by the status when on; the checks before the upgrade, in order (method, the app's origin
//! required, the gate, the handshake, the subprotocol, the sockets and the rate); a TCP link and a UDP flow carried and
//! closed, a log line each; the refusals before anything opens (the relay's table; the hosted guard: the server's own
//! address, the metadata service, a block only the guard knows) in words that name no address; the messages it does
//! not take (text `1003`, past 32 KiB `1009`, undecodable `1007`); the links' and flows' bounds (four links, twenty
//! datagrams a second, 1,472 octets a datagram); a client's limits shared with the internet route (its day past:
//! every link failed, then `1013`; its blocked opens pause it and its fetches); an idle socket closed `1000`. Over the
//! network, a local gateway's own far ends on loopback: a link and a flow carried both ways, the far end's close; a
//! link let go when quiet or past its octets; a far end's flood held back while the page does not read, then carried
//! whole and in order.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use ngfxe_digest::sha256;
use ngfxe_emu_proto::payload::{RelayAnswer, RelayAsk, RelayFailure};
use ngfxe_gateway::{API_V1, Config, Gate, RELAY_V1, Source};
use ngfxe_host_fetch::{Canned, Internet};
use ngfxe_ws::Opcode;

mod support;

use support::{APP, COOKIE, Running, wait_for};

/// The server's own address in these tests (public, so only the guard refuses it).
const OWN: [u8; 4] = [8, 8, 4, 4];

impl Running {
    /// The log's lines of relay links.
    fn links(&self) -> Vec<String> {
        self.lines().into_iter().filter(|l| l.contains(" relay=")).collect()
    }
}

/// Prod's configuration on a loopback port, the gate on one code, the relay on over the canned relay.
fn prod() -> Config {
    let mut c = support::prod(Source::Canned("canned".into()));
    c.gate = Gate::Hashes(vec![sha256(b"code-now")]);
    c.own = vec![IpAddr::V4(Ipv4Addr::from(OWN))];
    c.relay = true;
    // the canned far ends' ports added to the default lists, as a deployment's lists would add them
    c.relay_tcp.extend([7000, 7001]);
    c.relay_udp = vec![9000];
    c
}

/// A gateway of `cfg`, its fetches a canned internet's.
fn start(cfg: Config) -> Running {
    let internet: Arc<dyn Internet> = Arc::new(Canned::new().page("http://wap.example/", "text/plain", b"w"));
    support::start(cfg, internet)
}

/// A key of the handshake (RFC 6455 §1.3's).
const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";

/// The headers of a good opening from client `ip`.
fn opening(ip: &str) -> Vec<String> {
    vec![
        format!("Origin: {APP}"),
        format!("Cookie: {COOKIE}=code-now"),
        String::from("Upgrade: websocket"),
        String::from("Connection: keep-alive, Upgrade"),
        String::from("Sec-WebSocket-Version: 13"),
        format!("Sec-WebSocket-Key: {KEY}"),
        String::from("Sec-WebSocket-Protocol: chat, ngfxe-relay.1"),
        format!("CF-Connecting-IP: {ip}"),
    ]
}

/// An answer's status, its headers (names lower case) and its body's words.
type Answer = (u16, Vec<(String, String)>, String);

/// An answer's head: its status and headers (names lower case); the body, by its length, if it has one.
fn head(s: &mut TcpStream) -> Answer {
    let g = support::read_one(s, |_| true);
    let words = g.text();
    (g.status, g.headers, words)
}

/// What a client reads off the socket.
#[derive(Debug, PartialEq)]
enum Got {
    Answer(RelayAnswer),
    Close(u16, String),
}

/// A client's socket, and the pings it has answered (a browser answers them by itself).
struct Ws(TcpStream, usize);

impl Ws {
    fn ask(&mut self, a: &RelayAsk) {
        let b = ngfxe_emu_proto::encode_value(a).unwrap();
        self.0
            .write_all(&ngfxe_ws::client_frame(Opcode::Binary, &b, [9, 7, 5, 3]))
            .unwrap();
    }

    fn raw(&mut self, opcode: Opcode, payload: &[u8]) {
        self.0
            .write_all(&ngfxe_ws::client_frame(opcode, payload, [1, 2, 3, 4]))
            .unwrap();
    }

    fn next(&mut self) -> Got {
        let (mut op, mut body) = ngfxe_ws::read_frame(&mut self.0, 1 << 20).unwrap();
        while op == Opcode::Ping {
            self.1 += 1;
            self.raw(Opcode::Pong, &body);
            (op, body) = ngfxe_ws::read_frame(&mut self.0, 1 << 20).unwrap();
        }
        match op {
            Opcode::Binary => Got::Answer(ngfxe_emu_proto::decode_value(&body).unwrap()),
            Opcode::Close => Got::Close(
                u16::from_be_bytes([body[0], body[1]]),
                String::from_utf8_lossy(&body[2..]).into_owned(),
            ),
            o => panic!("a frame of opcode {o:?}"),
        }
    }

    /// Answers the relay's next ping (what comes before it dropped) as a browser does, and waits until the relay has
    /// taken the answer.
    fn answers_a_ping(&mut self) {
        let read = |ws: &mut Ws, want: Opcode| loop {
            let (op, body) = ngfxe_ws::read_frame(&mut ws.0, 1 << 20).unwrap();
            if op == want {
                return body;
            }
        };
        let ping = read(self, Opcode::Ping);
        self.raw(Opcode::Pong, &ping);
        self.raw(Opcode::Ping, b"up?");
        read(self, Opcode::Pong);
    }

    fn answers(&mut self, n: usize) -> Vec<RelayAnswer> {
        (0..n)
            .map(|_| match self.next() {
                Got::Answer(a) => a,
                c => panic!("{c:?}"),
            })
            .collect()
    }
}

/// Opens the relay's socket with `headers`: the socket, or the refusal's status, headers and words.
fn open(r: &Running, headers: &[String]) -> Result<Ws, Answer> {
    let mut s = TcpStream::connect(r.api).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut h = format!("GET {RELAY_V1} HTTP/1.1\r\nHost: gw.ngfxe.com\r\n");
    for l in headers {
        h.push_str(l);
        h.push_str("\r\n");
    }
    h.push_str("\r\n");
    s.write_all(h.as_bytes()).unwrap();
    let (status, hs, body) = head(&mut s);
    if status != 101 {
        return Err((status, hs, body));
    }
    let get = |k: &str| hs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(get("sec-websocket-accept"), Some("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
    assert_eq!(get("sec-websocket-protocol"), Some("ngfxe-relay.1"));
    Ok(Ws(s, 0))
}

fn tcp(id: u32, addr: [u8; 4], port: u16) -> RelayAsk {
    RelayAsk::Open { id, addr, port }
}

fn send(id: u32, data: &[u8]) -> RelayAsk {
    RelayAsk::Send {
        id,
        data: data.to_vec(),
    }
}

fn status(r: &Running) -> serde_json::Value {
    status_of(r, "192.0.2.1")
}

/// The status as the client at `ip` has it.
fn status_of(r: &Running, ip: &str) -> serde_json::Value {
    let mut s = TcpStream::connect(r.api).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.write_all(
        format!(
            "GET {API_V1} HTTP/1.1\r\nHost: gw\r\nCF-Connecting-IP: {ip}\r\nCookie: {COOKIE}=code-now\r\nConnection: \
             close\r\n\r\n"
        )
        .as_bytes(),
    )
    .unwrap();
    let (st, _, body) = head(&mut s);
    assert_eq!(st, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[test]
fn the_relay_is_off_unless_asked() {
    let mut cfg = prod();
    cfg.relay = false;
    let r = start(cfg);
    let (st, _, _) = open(&r, &opening("198.51.100.1")).err().unwrap();
    assert_eq!(st, 404, "off, its path is unknown");
    assert!(status(&r).get("relay").is_none(), "the status names no relay");
    let r = start(prod());
    assert_eq!(status(&r)["relay"], serde_json::json!([1]));
}

#[test]
fn the_checks_before_the_upgrade_refuse_in_order() {
    let mut cfg = prod();
    cfg.limits.burst = 3;
    cfg.limits.client_relay_sockets = 2;
    let r = start(cfg);
    let good = opening("198.51.100.2");
    let without = |k: &str| -> Vec<String> {
        good.iter()
            .filter(|l| !l.to_ascii_lowercase().starts_with(k))
            .cloned()
            .collect()
    };
    let with = |k: &str, v: &str| -> Vec<String> {
        let mut h = without(k);
        h.push(v.to_owned());
        h
    };
    for (headers, want, why) in [
        (without("origin"), 403, "no origin: a WebSocket's CSRF guard"),
        (
            with("origin", "Origin: https://evil.example"),
            403,
            "another site's page",
        ),
        (without("cookie"), 403, "no access code"),
        (with("cookie", &format!("Cookie: {COOKIE}=old")), 403, "an old code"),
        (without("upgrade"), 426, "not an upgrade"),
        (
            with("sec-websocket-version", "Sec-WebSocket-Version: 8"),
            426,
            "another version",
        ),
        (with("sec-websocket-key", "Sec-WebSocket-Key: short"), 400, "no key"),
        (
            with("sec-websocket-protocol", "Sec-WebSocket-Protocol: chat"),
            400,
            "not the relay's subprotocol",
        ),
    ] {
        let (st, _, words) = open(&r, &headers).err().unwrap();
        assert_eq!(st, want, "{why}: {words}");
    }
    // the method: a POST's
    let mut s = TcpStream::connect(r.api).unwrap();
    s.write_all(format!("POST {RELAY_V1} HTTP/1.1\r\nHost: gw\r\nContent-Length: 0\r\n\r\n").as_bytes())
        .unwrap();
    let (st, hs, _) = head(&mut s);
    assert_eq!(st, 405);
    assert!(hs.contains(&(String::from("allow"), String::from("GET"))));
    // two sockets a client, then the rate (a burst of three: the two openings and one more)
    let a = open(&r, &good).ok().unwrap();
    let b = open(&r, &good).ok().unwrap();
    let (st, hs, words) = open(&r, &good).err().unwrap();
    assert_eq!(st, 429, "{words}");
    assert!(words.contains("sockets"), "{words}");
    assert!(hs.iter().any(|(k, _)| k == "retry-after"));
    drop((a, b));
    // the rate alone: each socket is closed before the next opening; the gateway may handle the close late (on a
    // loaded machine), and an opening refused for the client's sockets takes nothing of its rate, so it is retried
    // until the close frees its place
    let other = opening("198.51.100.3");
    for _ in 0..3 {
        drop(open_when_closed(&r, &other).ok().unwrap());
    }
    let (st, _, words) = open_when_closed(&r, &other).err().unwrap();
    assert_eq!(st, 429, "the rate: {words}");
    assert!(
        words.contains("too many pages asked"),
        "the rate's refusal, not the sockets': {words}"
    );
}

/// Eight phones behind one address are on the relay at once; the /64s of one line get half its sockets and no more, so
/// a phone elsewhere still has one, the line's IPv4 address full too. A socket closed is a place for its network again.
#[test]
fn a_shared_address_has_eight_sockets_and_a_network_never_all() {
    let r = start(prod());
    let school = opening("198.51.100.40");
    let held: Vec<Ws> = (0..8).map(|_| open(&r, &school).ok().unwrap()).collect();
    let (st, hs, words) = open(&r, &school).err().unwrap();
    assert_eq!(st, 429, "{words}");
    assert!(words.starts_with("Busy: this address has as many"), "{words}");
    assert!(hs.iter().any(|(k, _)| k == "retry-after"));
    // the status says so to that address, and to no other
    let full = |ip: &str| status_of(&r, ip).get("relay_full").cloned();
    assert_eq!(full("198.51.100.40"), Some(serde_json::json!(true)));
    assert_eq!(full("198.51.100.41"), None);
    let line = |n: usize| opening(&format!("2001:db8:1:{n:x}::1"));
    let mut home: Vec<Ws> = (0..16).map(|n| open(&r, &line(n)).ok().unwrap()).collect();
    let (st, hs, words) = open(&r, &line(16)).err().unwrap();
    assert_eq!(st, 429, "{words}");
    assert!(words.starts_with("Busy: this address's network has as many"), "{words}");
    assert!(hs.iter().any(|(k, _)| k == "retry-after"));
    assert!(
        r.gw.render_metrics(true)
            .contains("ngfxe_gw_refusals_total{kind=\"network-sockets\"} 1"),
        "counted by its kind"
    );
    let mut elsewhere = open(&r, &opening("2001:db8:2::1")).ok().unwrap();
    elsewhere.ask(&tcp(1, [1, 2, 3, 4], 7000));
    assert_eq!(elsewhere.answers(1), [RelayAnswer::Opened { id: 1 }]);
    assert_eq!(full("2001:db8:1:10::1"), Some(serde_json::json!(true)), "its network's");
    drop(home.pop());
    assert!(open_when_closed(&r, &line(16)).is_ok(), "the closed socket's place");
    drop((held, home));
}

/// The relay's sockets open, as the metrics say.
fn sockets_open(r: &Running) -> usize {
    r.gw.render_metrics(true)
        .lines()
        .find_map(|l| l.strip_prefix("ngfxe_gw_relay_sockets_open "))
        .and_then(|n| n.parse().ok())
        .unwrap()
}

/// A hundred phones come and go: a page closed as a browser closes it, a connection ended without a close, one reset
/// (its answers unread), one that only stops sending; half of them with a link open. Every place is free at once, by no
/// clock, and thirty-two phones find one.
#[test]
fn a_hundred_connections_dropped_leave_every_place_free() {
    let r = start(prod());
    let mut kept = Vec::new();
    for wave in 0..4 {
        let mut open_now: Vec<Ws> = (0..25)
            .map(|n| open(&r, &opening(&format!("203.0.{}.1", wave * 25 + n))).ok().unwrap())
            .collect();
        assert_eq!(sockets_open(&r), 25);
        for (n, mut ws) in open_now.drain(..).enumerate() {
            ws.answers_a_ping();
            if n % 2 == 0 {
                ws.ask(&tcp(1, [1, 2, 3, 4], 7000));
                if n % 4 != 2 {
                    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 1 }]);
                }
            }
            match n % 4 {
                0 => {
                    ws.raw(Opcode::Close, &1000u16.to_be_bytes());
                    assert!(matches!(ws.next(), Got::Close(1000, _)));
                }
                // the link's answer not read: the connection is reset
                2 => std::thread::sleep(Duration::from_millis(20)),
                3 => {
                    ws.0.shutdown(std::net::Shutdown::Write).unwrap();
                    kept.push(ws);
                }
                _ => {}
            }
        }
        wait_for("every place free", || sockets_open(&r) == 0);
    }
    let all: Vec<Ws> = (0..32)
        .map(|n| open(&r, &opening(&format!("203.0.{n}.1"))).ok().unwrap())
        .collect();
    let (st, _, words) = open(&r, &opening("192.0.2.1")).err().unwrap();
    assert_eq!(
        (st, words.contains("as many phones' own connections")),
        (429, true),
        "{words}"
    );
    drop((all, kept));
}

/// A page that sleeps keeps its place while there is room, and longer. Another phone that finds none has it at once,
/// one of its own network's first; the page hears why when it wakes. A page heard again in time stays, and so does one
/// that never answered a ping.
#[test]
fn a_sleeping_page_makes_room_only_when_a_place_is_wanted() {
    let r = start(prod());
    let mut all: Vec<Ws> = (0..32)
        .map(|n| {
            let ip = if n < 4 {
                format!("2001:db8:1:{n:x}::1")
            } else {
                format!("203.0.{n}.1")
            };
            open(&r, &opening(&ip)).ok().unwrap()
        })
        .collect();
    let (near, far, back, mute) = (2, 10, 20, 30);
    for (n, ws) in all.iter_mut().enumerate() {
        if n != mute {
            ws.answers_a_ping();
        }
    }
    // the next pings: three pages sleep, one never answered any
    r.clock.add(30_000);
    for (n, ws) in all.iter_mut().enumerate() {
        if ![near, far, back, mute].contains(&n) {
            ws.answers_a_ping();
        }
    }
    let asks = |ip: &str| open(&r, &opening(ip));
    let refused = |ip: &str| asks(ip).err().map(|(st, _, _)| st);
    r.clock.add(19_000);
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(refused("192.0.2.1"), Some(429), "19 s: they may answer yet");
    r.clock.add(1_000);
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(sockets_open(&r), 32, "asleep, each has its place");
    all[back].answers_a_ping();
    let _line = asks("2001:db8:1:99::1").ok().unwrap();
    let _other = asks("192.0.2.1").ok().unwrap();
    assert_eq!(refused("192.0.2.2"), Some(429), "none left that sleeps");
    assert_eq!(sockets_open(&r), 32);
    for n in [near, far] {
        match all[n].next() {
            Got::Close(1013, words) => assert!(
                words.ends_with("another phone has its place; try again in 1 s"),
                "{words}"
            ),
            g => panic!("{g:?}"),
        }
    }
    for n in [back, mute, 5] {
        all[n].ask(&tcp(1, [1, 2, 3, 4], 7000));
        assert_eq!(all[n].answers(1), [RelayAnswer::Opened { id: 1 }], "{n} is open");
    }
}

/// The metrics count a blocked opening's refusal (and a limit's, in the limits' tests), never a malformed opening's.
#[test]
fn a_wrong_opening_is_not_counted_among_the_refusals() {
    let r = start(prod());
    let counted = || -> Vec<String> {
        r.gw.render_metrics(true)
            .lines()
            .filter(|l| l.starts_with("ngfxe_gw_refusals_total{") && !l.ends_with(" 0"))
            .map(str::to_owned)
            .collect()
    };
    let good = opening("198.51.100.4");
    for missing in ["origin", "cookie", "upgrade"] {
        let wrong: Vec<String> = good
            .iter()
            .filter(|l| !l.to_ascii_lowercase().starts_with(missing))
            .cloned()
            .collect();
        assert!(open(&r, &wrong).is_err(), "without {missing}");
    }
    let mut s = TcpStream::connect(r.api).unwrap();
    s.write_all(format!("POST {RELAY_V1} HTTP/1.1\r\nHost: gw\r\nContent-Length: 0\r\n\r\n").as_bytes())
        .unwrap();
    assert_eq!(head(&mut s).0, 405);
    assert_eq!(counted(), Vec::<String>::new());
    r.gw.blocks().block(&r.gw.blocks().id("198.51.100.4"), u64::MAX);
    assert!(open(&r, &good).is_err(), "blocked");
    assert_eq!(counted(), ["ngfxe_gw_refusals_total{kind=\"blocked\"} 1"]);
}

/// [`open`], retried while the client's sockets are full (the gateway frees a closed socket's place on the socket's
/// own thread, in its own time).
fn open_when_closed(r: &Running, headers: &[String]) -> Result<Ws, Answer> {
    for _ in 0..400 {
        match open(r, headers) {
            Err((429, _, words)) if words.contains("sockets open as it may") => {
                std::thread::sleep(Duration::from_millis(25));
            }
            other => return other,
        }
    }
    panic!("the client's sockets not freed in time");
}

#[test]
fn a_link_and_a_flow_are_carried_and_closed_a_line_each() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.4")).ok().unwrap();
    ws.ask(&tcp(1, [1, 2, 3, 4], 7000));
    ws.ask(&send(1, b"ngfxe relay\r\n"));
    ws.ask(&RelayAsk::Close { id: 1 });
    assert_eq!(
        ws.answers(3),
        [
            RelayAnswer::Opened { id: 1 },
            RelayAnswer::Data {
                id: 1,
                data: b"ngfxe relay\r\n".to_vec()
            },
            RelayAnswer::Closed { id: 1 },
        ]
    );
    ws.ask(&RelayAsk::Datagram {
        id: 2,
        addr: [1, 2, 3, 4],
        port: 9000,
        data: b"dg".to_vec(),
    });
    assert_eq!(
        ws.answers(1),
        [RelayAnswer::Datagram {
            id: 2,
            data: b"dg".to_vec()
        }]
    );
    ws.ask(&RelayAsk::Close { id: 2 });
    wait_for("the two lines", || r.links().len() == 2);
    let lines = r.links();
    assert!(
        lines[0].contains(" relay=tcp far=1.2.3.4:7000 end=closed up=13 down=13 ms="),
        "{lines:?}"
    );
    assert!(
        lines[1].contains(" relay=udp far=1.2.3.4:9000 end=closed up=2 down=2 ms="),
        "{lines:?}"
    );
    for l in &lines {
        assert!(l.contains("env=prod client=") && !l.contains("198.51.100.4"), "{l}");
        assert!(!l.contains("ngfxe relay"), "never the octets: {l}");
    }
    let m = r.gw.render_metrics(true);
    for line in [
        "ngfxe_gw_relay_links_total{proto=\"tcp\",end=\"closed\"} 1",
        "ngfxe_gw_relay_links_total{proto=\"udp\",end=\"closed\"} 1",
        "ngfxe_gw_relay_bytes_total{way=\"up\"} 15",
        "ngfxe_gw_relay_sockets_open 1",
    ] {
        assert!(m.contains(line), "{line}\n{m}");
    }
}

/// A link to port 80 is the canned echo's web server: a POST whole, its body back in one answer, then the server's
/// close; the phone's close after it ends the link.
#[test]
fn a_link_to_the_web_port_is_answered_and_closed() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.4")).ok().unwrap();
    ws.ask(&tcp(1, [1, 2, 3, 4], 80));
    ws.ask(&send(1, b"POST /post HTTP/1.1\r\nContent-Length: 10\r\n\r\n"));
    ws.ask(&send(1, b"ngfxe post"));
    let got = ws.answers(3);
    assert_eq!(got[0], RelayAnswer::Opened { id: 1 });
    let RelayAnswer::Data { id: 1, data } = &got[1] else {
        panic!("{got:?}")
    };
    assert!(
        data.starts_with(b"HTTP/1.1 200 OK\r\n") && data.ends_with(b"\r\n\r\nngfxe post"),
        "{data:?}"
    );
    assert_eq!(got[2], RelayAnswer::Closed { id: 1 });
    ws.ask(&RelayAsk::Close { id: 1 });
    wait_for("the link's line", || r.links().len() == 1);
    assert!(
        r.links()[0].contains(" relay=tcp far=1.2.3.4:80 end=closed up=53 down="),
        "{:?}",
        r.links()
    );
}

#[test]
fn the_rules_and_the_guard_refuse_before_anything_opens() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.5")).ok().unwrap();
    let asks = [
        (tcp(1, [10, 0, 0, 1], 80), "a private address"),
        (tcp(2, [169, 254, 169, 254], 80), "the metadata service"),
        (tcp(3, [1, 2, 3, 4], 25), "the mail port"),
        (tcp(4, OWN, 443), "the server's own address"),
        (tcp(5, [192, 88, 99, 1], 7000), "a 6to4 relay: the guard's alone"),
    ];
    for (a, _) in &asks {
        ws.ask(a);
    }
    for (a, (_, why)) in ws.answers(asks.len()).iter().zip(&asks) {
        let RelayAnswer::Failed { why: f, detail, .. } = a else {
            panic!("{why}: {a:?}")
        };
        assert_eq!(*f, RelayFailure::Blocked, "{why}: {detail}");
        for never in ["10.0.0.1", "169.254.169.254", "8.8.4.4", "192.88.99.1"] {
            assert!(!detail.contains(never), "{why}: the words name {never}: {detail}");
        }
    }
    wait_for("five lines", || r.links().len() == 5);
    assert!(r.links().iter().all(|l| l.contains(" end=blocked up=0 down=0")));
}

#[test]
fn messages_the_relay_does_not_take_close_the_socket() {
    let r = start(prod());
    for (op, payload, code) in [
        (Opcode::Text, b"hello".to_vec(), 1003u16),
        (Opcode::Binary, vec![0u8; 40 * 1024], 1009),
        (Opcode::Binary, vec![0xFF, 0xFE, 0xFD], 1007),
    ] {
        // three clients (`code - 900` is a valid last octet; the code itself is none, and all three would be the peer)
        let mut ws = open(&r, &opening(&format!("198.51.100.{}", code - 900))).ok().unwrap();
        ws.raw(op, &payload);
        match ws.next() {
            Got::Close(c, _) => assert_eq!(c, code),
            g => panic!("{g:?}"),
        }
    }
}

/// A page that talks on after the relay's close is let go once the grace is over, as a silent one is.
#[test]
fn a_page_that_talks_on_past_the_relays_close_is_let_go() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.32")).ok().unwrap();
    ws.raw(Opcode::Binary, &vec![0; 40 * 1024]);
    assert!(matches!(ws.next(), Got::Close(1009, _)));
    let t0 = std::time::Instant::now();
    while sockets_open(&r) > 0 {
        assert!(t0.elapsed() < Duration::from_secs(60), "its place is still held");
        let _ = ws.0.write_all(&[0; 64]);
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_links_and_the_flows_are_bounded() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.6")).ok().unwrap();
    for id in 1..=5 {
        ws.ask(&tcp(id, [1, 2, 3, 4], 7000));
    }
    let got = ws.answers(5);
    assert!(
        got[..4].iter().all(|a| matches!(a, RelayAnswer::Opened { .. })),
        "{got:?}"
    );
    assert!(
        matches!(
            &got[4],
            RelayAnswer::Failed {
                id: 5,
                why: RelayFailure::Limit,
                ..
            }
        ),
        "four links at once: {got:?}"
    );
    for id in 1..=4 {
        ws.ask(&RelayAsk::Close { id });
    }
    assert_eq!(ws.answers(4).len(), 4);
    // a flow: twenty datagrams a second (the clock held), 1,472 octets each at most
    let dg = |data: Vec<u8>| RelayAsk::Datagram {
        id: 9,
        addr: [1, 2, 3, 4],
        port: 9000,
        data,
    };
    ws.ask(&dg(vec![1u8; 1473]));
    for _ in 0..25 {
        ws.ask(&dg(vec![2u8; 100]));
    }
    // a link's opening after them: its answer comes once the relay has read them all
    ws.ask(&tcp(20, [1, 2, 3, 4], 7000));
    let got = ws.answers(21);
    assert!(
        got[..20]
            .iter()
            .all(|a| matches!(a, RelayAnswer::Datagram { data, .. } if data.len() == 100)),
        "{got:?}"
    );
    assert_eq!(got[20], RelayAnswer::Opened { id: 20 });
    // the next second: one more
    r.clock.add(1000);
    ws.ask(&dg(vec![3u8; 1472]));
    assert!(matches!(&ws.answers(1)[0], RelayAnswer::Datagram { data, .. } if data.len() == 1472));
    ws.ask(&RelayAsk::Close { id: 9 });
    wait_for("the flow's line", || r.links().iter().any(|l| l.contains("relay=udp")));
    let line = r.links().into_iter().find(|l| l.contains("relay=udp")).unwrap();
    assert!(line.contains(" up=3472 down=3472 dropped=6 "), "{line}");
}

#[test]
fn past_a_clients_day_every_link_fails_and_the_socket_closes_1013() {
    let mut cfg = prod();
    cfg.limits.client_day = 100;
    let r = start(cfg);
    let mut ws = open(&r, &opening("198.51.100.7")).ok().unwrap();
    ws.ask(&tcp(1, [1, 2, 3, 4], 7000));
    ws.ask(&tcp(2, [1, 2, 3, 4], 7001));
    assert_eq!(ws.answers(2).len(), 2);
    // 60 up and 60 down: 120 octets of the client's 100
    ws.ask(&send(1, &[b'x'; 60]));
    let mut failed = Vec::new();
    let code = loop {
        match ws.next() {
            Got::Answer(RelayAnswer::Failed { id, why, .. }) => {
                assert_eq!(why, RelayFailure::Limit);
                failed.push(id);
            }
            Got::Answer(_) => {}
            Got::Close(c, words) => break (c, words),
        }
    };
    failed.sort_unstable();
    assert_eq!(failed, [1, 2], "every open link failed");
    assert_eq!(code.0, 1013, "{}", code.1);
    assert!(code.1.contains("Busy until 00:00 UTC"), "{}", code.1);
    // the wait in seconds, for the page to read: to 00:00 UTC from the hand clock's noon
    assert!(code.1.ends_with("; try again in 43200 s"), "{}", code.1);
    assert!(
        r.gw.render_metrics(true)
            .contains("ngfxe_gw_relay_closes_total{code=\"1013\"} 1"),
        "the close counted"
    );
    wait_for("two lines", || r.links().len() == 2);
    assert!(r.links().iter().all(|l| l.contains(" end=limit ")), "{:?}", r.links());
    // the day is the client's on the internet route too
    let mut s = TcpStream::connect(r.api).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.write_all(
        format!(
            "POST {API_V1} HTTP/1.1\r\nHost: gw\r\nOrigin: {APP}\r\nCookie: {COOKIE}=code-now\r\nCF-Connecting-IP: \
             198.51.100.7\r\nContent-Type: application/octet-stream\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .unwrap();
    let (st, _, words) = head(&mut s);
    assert_eq!(st, 429, "{words}");
}

/// The gateway's stop: every open link fails `Gone`, the socket closes `1001`, and the server ends with it.
#[test]
fn at_the_stop_every_link_fails_gone_and_the_socket_closes_1001() {
    let r = Arc::new(start(prod()));
    let mut ws = open(&r, &opening("198.51.100.8")).ok().unwrap();
    ws.ask(&tcp(1, [1, 2, 3, 4], 7000));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 1 }]);
    let stopping = {
        let r = Arc::clone(&r);
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            r.stop();
            t0.elapsed()
        })
    };
    match ws.next() {
        Got::Answer(RelayAnswer::Failed { id, why, .. }) => assert_eq!((id, why), (1, RelayFailure::Gone)),
        g => panic!("{g:?}"),
    }
    match ws.next() {
        Got::Close(code, words) => assert_eq!(code, 1001, "{words}"),
        g => panic!("{g:?}"),
    }
    // the page's close answered: the server ends at once
    ws.raw(Opcode::Close, &1001u16.to_be_bytes());
    let took = stopping.join().unwrap();
    assert!(took < Duration::from_secs(10), "{took:?}");
    wait_for("the link's line", || r.links().iter().any(|l| l.contains(" end=gone ")));
}

#[test]
fn blocked_opens_pause_the_client_and_its_fetches() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.8")).ok().unwrap();
    for id in 1..=21 {
        ws.ask(&tcp(id, [10, 0, 0, 1], 80));
    }
    assert_eq!(ws.answers(21).len(), 21);
    ws.ask(&tcp(22, [1, 2, 3, 4], 7000));
    match ws.next() {
        Got::Close(c, words) => assert_eq!((c, words.contains("too many sites failed")), (1013, true), "{words}"),
        g => panic!("{g:?}"),
    }
}

#[test]
fn an_idle_socket_closes() {
    let mut cfg = prod();
    cfg.limits.idle = Duration::from_secs(5);
    let r = start(cfg);
    let mut ws = open(&r, &opening("198.51.100.9")).ok().unwrap();
    ws.ask(&tcp(1, [1, 2, 3, 4], 7000));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 1 }]);
    // a link open: the socket stays, however long, and the relay pings the page (the edge's idle close never takes it)
    r.clock.add(60_000);
    std::thread::sleep(Duration::from_millis(1500));
    ws.ask(&RelayAsk::Close { id: 1 });
    assert_eq!(ws.answers(1), [RelayAnswer::Closed { id: 1 }]);
    assert_eq!(ws.1, 2, "a ping as it opened and one since, answered");
    // nothing open and nothing said for the idle time: closed 1000
    r.clock.add(6_000);
    match ws.next() {
        Got::Close(c, words) => assert_eq!((c, words.as_str()), (1000, "idle")),
        g => panic!("{g:?}"),
    }
}

/// A page that never answers the relay's close is let go after the grace: its connection, its thread and its place among
/// the client's sockets are freed.
#[test]
fn a_page_that_ignores_the_relays_close_is_let_go() {
    let mut cfg = prod();
    cfg.limits.idle = Duration::from_secs(5);
    cfg.limits.client_relay_sockets = 2;
    let r = start(cfg);
    let ip = "198.51.100.31";
    let mut busy = open(&r, &opening(ip)).ok().unwrap();
    busy.ask(&tcp(1, [1, 2, 3, 4], 7000));
    assert_eq!(busy.answers(1), [RelayAnswer::Opened { id: 1 }]);
    let mut silent = open(&r, &opening(ip)).ok().unwrap();
    // its session running (a ping is nothing said) before the hand clock moves past the idle time
    silent.answers_a_ping();
    // nothing open and nothing said past the idle time: the relay closes the silent socket, which never answers
    r.clock.add(6_000);
    // its place comes back once the grace is over, though the page sent nothing: the idle close within a second, then
    // the 5 s grace (waited for far longer here, as a loaded machine's threads may be slow)
    let mut third = None;
    for _ in 0..240 {
        match open(&r, &opening(ip)) {
            Err((429, _, words)) if words.contains("sockets open as it may") => {
                std::thread::sleep(Duration::from_millis(250));
            }
            other => {
                third = Some(other);
                break;
            }
        }
    }
    assert!(
        matches!(third, Some(Ok(_))),
        "the silent socket's place never came back: {:?}",
        third.map(|t| t.err())
    );
    drop(silent);
}

/// A flood of pings: a few answered per second of the gateway's clock, the rest not; a ping past 125 octets breaks the
/// protocol (1002).
#[test]
fn a_flood_of_pings_is_answered_a_few_a_second() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.32")).ok().unwrap();
    for _ in 0..50 {
        ws.raw(Opcode::Ping, b"p");
    }
    ws.ask(&tcp(1, [1, 2, 3, 4], 7000));
    let mut pongs = 0;
    loop {
        let (op, body) = ngfxe_ws::read_frame(&mut ws.0, 1 << 20).unwrap();
        match op {
            Opcode::Pong => pongs += 1,
            Opcode::Ping => {}
            Opcode::Binary => {
                let a: RelayAnswer = ngfxe_emu_proto::decode_value(&body).unwrap();
                assert_eq!(a, RelayAnswer::Opened { id: 1 });
                break;
            }
            o => panic!("a frame of opcode {o:?}"),
        }
    }
    // the hand clock stands still: one second's four
    assert_eq!(pongs, 4, "{pongs} pongs for 50 pings");
    ws.raw(Opcode::Ping, &[0u8; 126]);
    loop {
        match ws.next() {
            Got::Close(c, _) => {
                assert_eq!(c, 1002);
                break;
            }
            Got::Answer(a) => assert!(matches!(a, RelayAnswer::Failed { .. }), "{a:?}"),
        }
    }
}

/// The default lists: the web and mail reading over TCP, no UDP. A remote shell, a desktop, a file share, mail sending
/// and any datagram are refused before anything opens, in words that name only the port; refused opens pause a
/// scanner as blocked ones do; past 32 far addresses in the window a link is refused and the socket stays.
#[test]
fn the_relay_reaches_the_web_and_mail_read_alone() {
    let mut cfg = prod();
    cfg.relay_tcp = ngfxe_gateway::RELAY_TCP.to_vec();
    cfg.relay_udp = Vec::new();
    cfg.limits.burst = 1000;
    let r = start(cfg);
    let mut ws = open(&r, &opening("198.51.100.40")).ok().unwrap();
    let refused = [22u16, 23, 25, 445, 465, 587, 3389, 5900, 6667];
    for (k, port) in refused.iter().enumerate() {
        ws.ask(&tcp(k as u32 + 1, [1, 2, 3, 4], *port));
    }
    for (a, port) in ws.answers(refused.len()).iter().zip(refused) {
        let RelayAnswer::Failed { why, detail, .. } = a else {
            panic!("{port}: {a:?}")
        };
        assert_eq!(*why, RelayFailure::Blocked, "{port}: {detail}");
        assert!(
            detail.contains(&format!("port {port}")) && !detail.contains("1.2.3.4"),
            "{detail}"
        );
    }
    ws.ask(&RelayAsk::Datagram {
        id: 50,
        addr: [1, 2, 3, 4],
        port: 53,
        data: b"q".to_vec(),
    });
    assert!(matches!(
        &ws.answers(1)[0],
        RelayAnswer::Failed { why: RelayFailure::Blocked, detail, .. } if detail == "the relay carries no UDP"
    ));
    for port in [80u16, 110, 143, 443, 993, 995, 8080] {
        ws.ask(&tcp(100 + u32::from(port), [1, 2, 3, 4], port));
        assert_eq!(
            ws.answers(1),
            [RelayAnswer::Opened {
                id: 100 + u32::from(port)
            }],
            "{port}"
        );
        ws.ask(&RelayAsk::Close {
            id: 100 + u32::from(port),
        });
        assert_eq!(
            ws.answers(1),
            [RelayAnswer::Closed {
                id: 100 + u32::from(port)
            }]
        );
    }
    // ten blocked opens, a line each (and each counted toward the scan pause, as the guard's refusals are)
    wait_for("the blocked lines", || {
        r.links().iter().filter(|l| l.contains("end=blocked")).count() == 10
    });
    let r = start({
        let mut c = prod();
        c.relay_tcp = ngfxe_gateway::RELAY_TCP.to_vec();
        c.limits.burst = 1000;
        c
    });
    let mut ws = open(&r, &opening("198.51.100.41")).ok().unwrap();
    for k in 0..32u8 {
        ws.ask(&tcp(u32::from(k) + 1, [1, 2, 3, k + 1], 443));
        assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: u32::from(k) + 1 }]);
        ws.ask(&RelayAsk::Close { id: u32::from(k) + 1 });
        assert_eq!(ws.answers(1), [RelayAnswer::Closed { id: u32::from(k) + 1 }]);
    }
    // a 33rd far address: refused, the socket open; one reached before: still opened
    ws.ask(&tcp(40, [1, 2, 4, 1], 443));
    assert!(matches!(
        &ws.answers(1)[0],
        RelayAnswer::Failed { why: RelayFailure::Limit, detail, .. } if detail.contains("too many sites")
    ));
    ws.ask(&tcp(41, [1, 2, 3, 1], 443));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 41 }]);
}

/// A local gateway's origin (loopback: its own far ends may be reached, `NGFXE_GW_ALLOW_LOOPBACK`).
const LOCAL: &str = "http://127.0.0.1:47399";

/// Loopback, as the phone names it.
const LOOP: [u8; 4] = [127, 0, 0, 1];

/// A local gateway relaying over the network, loopback allowed, to the TCP ports `tcp` and the UDP ports `udp`.
fn local(tcp: &[u16], udp: &[u16]) -> Config {
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let mut c = Config::local(LOCAL, any, any, Source::Network);
    c.allow_loopback = true;
    c.relay = true;
    c.relay_tcp.extend(tcp);
    c.relay_udp = udp.to_vec();
    c
}

/// A good opening from the local page.
fn local_opening() -> Vec<String> {
    let mut h = opening("198.51.100.9");
    h[0] = format!("Origin: {LOCAL}");
    h
}

/// A TCP far end on loopback: each connection's octets echoed until the other side's close, then its own.
fn tcp_echo() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            std::thread::spawn(move || {
                let mut b = [0u8; 4096];
                while let Ok(n) = s.read(&mut b) {
                    if n == 0 || s.write_all(&b[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    port
}

/// A TCP far end on loopback that sends `n` octets (`i % 251`) at once on each connection, then closes.
fn tcp_source(n: usize) -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            std::thread::spawn(move || {
                let data: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
                let _ = s.write_all(&data);
            });
        }
    });
    port
}

/// A UDP far end on loopback: each datagram echoed to its sender.
fn udp_echo() -> u16 {
    let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = s.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut b = [0u8; 2048];
        while let Ok((n, from)) = s.recv_from(&mut b) {
            let _ = s.send_to(&b[..n], from);
        }
    });
    port
}

/// The octets of link `id`'s `Data` answers until `n` have come.
fn data(ws: &mut Ws, id: u32, n: usize) -> Vec<u8> {
    let mut got = Vec::new();
    while got.len() < n {
        match ws.next() {
            Got::Answer(RelayAnswer::Data { id: i, data }) if i == id => got.extend(data),
            g => panic!("{} octets in: {g:?}", got.len()),
        }
    }
    got
}

#[test]
fn a_link_and_a_flow_reach_their_far_ends_over_the_network() {
    let (tp, up) = (tcp_echo(), udp_echo());
    let r = start(local(&[tp], &[up]));
    let mut ws = open(&r, &local_opening()).ok().unwrap();
    ws.ask(&tcp(1, LOOP, tp));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 1 }]);
    ws.ask(&send(1, b"over the network"));
    assert_eq!(data(&mut ws, 1, 16), b"over the network");
    // the phone's close, then the far end's
    ws.ask(&RelayAsk::Close { id: 1 });
    assert_eq!(ws.answers(1), [RelayAnswer::Closed { id: 1 }]);
    ws.ask(&RelayAsk::Datagram {
        id: 2,
        addr: LOOP,
        port: up,
        data: b"dg".to_vec(),
    });
    assert_eq!(
        ws.answers(1),
        [RelayAnswer::Datagram {
            id: 2,
            data: b"dg".to_vec()
        }]
    );
    ws.ask(&RelayAsk::Close { id: 2 });
    // loopback is allowed for this gateway's own measurement; a private address is still refused
    ws.ask(&tcp(3, [10, 0, 0, 1], tp));
    assert!(matches!(
        &ws.answers(1)[0],
        RelayAnswer::Failed {
            why: RelayFailure::Blocked,
            ..
        }
    ));
    wait_for("three lines", || r.links().len() == 3);
    let lines = r.links();
    assert!(
        lines
            .iter()
            .any(|l| l.contains(&format!(" relay=tcp far=127.0.0.1:{tp} end=closed up=16 down=16 "))),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains(&format!(" relay=udp far=127.0.0.1:{up} end=closed up=2 down=2 "))),
        "{lines:?}"
    );
}

#[test]
fn a_link_is_let_go_when_quiet_or_past_its_octets() {
    let tp = tcp_echo();
    let mut c = local(&[tp], &[]);
    c.limits.link_idle = Duration::from_millis(500);
    c.limits.link_octets = 1000;
    let r = start(c);
    let mut ws = open(&r, &local_opening()).ok().unwrap();
    ws.ask(&tcp(1, LOOP, tp));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 1 }]);
    // nothing either way
    let t0 = std::time::Instant::now();
    match ws.next() {
        Got::Answer(RelayAnswer::Failed {
            id: 1,
            why: RelayFailure::Timeout,
            ..
        }) => {}
        g => panic!("{g:?}"),
    }
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    // past its octets, the phone's way: failed before they are sent
    ws.ask(&tcp(2, LOOP, tp));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 2 }]);
    ws.ask(&send(2, &[b'x'; 1200]));
    match ws.next() {
        Got::Answer(RelayAnswer::Failed {
            id: 2,
            why: RelayFailure::Limit,
            detail,
        }) => assert!(detail.contains("1000 octets"), "{detail}"),
        g => panic!("{g:?}"),
    }
    wait_for("two lines", || r.links().len() == 2);
    let lines = r.links();
    assert!(lines.iter().any(|l| l.contains(" end=timeout ")), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains(" end=limit ")), "{lines:?}");
}

/// A far end's flood while the page reads nothing: held back (the backlog's 64 KiB), then carried whole and in order
/// as the page reads.
#[test]
fn a_far_ends_flood_waits_for_the_page_and_arrives_whole() {
    const N: usize = 512 * 1024;
    let tp = tcp_source(N);
    let r = start(local(&[tp], &[]));
    let mut ws = open(&r, &local_opening()).ok().unwrap();
    ws.ask(&tcp(1, LOOP, tp));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 1 }]);
    std::thread::sleep(Duration::from_millis(1500));
    let got = data(&mut ws, 1, N);
    assert_eq!(got.len(), N);
    assert!(got.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8), "in order");
    assert_eq!(ws.answers(1), [RelayAnswer::Closed { id: 1 }]);
}

/// The operator's block: a blocked client's open socket closed `1008` at its next link, its links failed `Blocked`; a new
/// socket of its refused `403` at the upgrade; another client's served.
#[test]
fn a_blocked_client_is_refused_its_socket_and_an_open_one_closed_1008() {
    let r = start(prod());
    let mut ws = open(&r, &opening("198.51.100.90")).ok().unwrap();
    ws.ask(&tcp(1, [1, 2, 3, 4], 7000));
    assert_eq!(ws.answers(1), [RelayAnswer::Opened { id: 1 }]);
    let id = r.gw.blocks().id("198.51.100.90");
    r.gw.blocks().block(&id, u64::MAX);
    ws.ask(&tcp(2, [1, 2, 3, 4], 7001));
    match ws.next() {
        Got::Answer(RelayAnswer::Failed {
            id: 1,
            why: RelayFailure::Blocked,
            ..
        }) => {}
        g => panic!("{g:?}"),
    }
    match ws.next() {
        Got::Close(1008, words) => assert!(words.contains("blocked"), "{words}"),
        g => panic!("{g:?}"),
    }
    let (status, _, words) = open(&r, &opening("198.51.100.90")).err().unwrap();
    assert_eq!(status, 403, "{words}");
    assert!(open(&r, &opening("198.51.100.91")).is_ok(), "others served");
    wait_for("the link's line", || {
        r.links().iter().any(|l| l.contains(" end=blocked "))
    });
}
