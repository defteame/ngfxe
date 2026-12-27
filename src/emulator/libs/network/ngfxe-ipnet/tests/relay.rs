// SPDX-License-Identifier: MPL-2.0

//! The relay (`ngfxe_ipnet::relay`) against a scripted handset.

#[path = "support/handset.rs"]
mod handset;

use handset::{MS, PHONE, dns_query, tcp_to};
use ngfxe_ipnet::relay::{Answer, Ask, Failure, IDLE_MS, Relay, SPARE_MS, State, WAIT_MS};
use ngfxe_ipnet::wire::{self, Ends, flag};
use ngfxe_ipnet::{GATEWAY, Network, Services};

const FAR: [u8; 4] = [93, 184, 215, 14];

fn net(relay: bool) -> Network {
    let mut n = handset::net_with(Services {
        relay,
        ..Services::default()
    });
    n.set_output(false, true);
    n
}

/// A TCP segment the network sent the phone: its source, seq, ack, flags and data.
type Segment = ([u8; 4], u32, u32, u8, Vec<u8>);

/// What the network sent the phone: the TCP segments, and the protocol number of every other packet.
fn out(n: &mut Network) -> (Vec<Segment>, Vec<u8>) {
    let (mut tcp, mut other) = (Vec::new(), Vec::new());
    while let Some(p) = n.pop() {
        let ip = wire::parse_ipv4(&p).unwrap();
        match wire::parse_tcp(&ip).filter(|_| ip.proto == wire::PROTO_TCP) {
            Some(t) => tcp.push((ip.src, t.seq, t.ack, t.flags, t.data.to_vec())),
            None => other.push(ip.proto),
        }
    }
    (tcp, other)
}

#[test]
fn a_tcp_link_opens_carries_and_closes() {
    let mut n = net(true);
    let mut now = MS;
    n.input(now, &tcp_to(FAR, 7000, 1025, 5000, 0, flag::SYN, &[]));
    // asked for and the SYN kept: nothing to the phone
    assert!(n.relay().unwrap().carried().is_empty(), "the ask is not taken yet");
    assert_eq!(
        n.relay_take_asks(),
        [Ask::Open {
            id: 1,
            addr: FAR,
            port: 7000
        }]
    );
    assert!(out(&mut n).0.is_empty());
    // a repeated SYN while the host opens: still nothing
    n.input(now, &tcp_to(FAR, 7000, 1025, 5000, 0, flag::SYN, &[]));
    assert!(out(&mut n).0.is_empty());
    // the host opened it: the SYN-ACK comes from the far address
    now += MS;
    assert!(n.relay_answer(now, &Answer::Opened { id: 1 }));
    n.poll(now);
    let (segs, _) = out(&mut n);
    let synack = segs.iter().find(|s| s.3 & flag::SYN != 0).expect("a SYN-ACK");
    assert_eq!((synack.0, synack.2), (FAR, 5001));
    let iss = synack.1;
    n.input(now, &tcp_to(FAR, 7000, 1025, 5001, iss + 1, flag::ACK, &[]));
    // the phone's octets to the host
    n.input(
        now,
        &tcp_to(
            FAR,
            7000,
            1025,
            5001,
            iss + 1,
            flag::ACK | flag::PSH,
            b"ngfxe probe\r\n",
        ),
    );
    n.poll(now);
    assert_eq!(
        n.relay_take_asks(),
        [Ask::Send {
            id: 1,
            data: b"ngfxe probe\r\n".to_vec()
        }]
    );
    // the far end's octets to the phone, then its close: the data, then a FIN
    now += MS;
    assert!(n.relay_answer(
        now,
        &Answer::Data {
            id: 1,
            data: b"220 hello\r\n".to_vec()
        }
    ));
    assert!(n.relay_answer(now, &Answer::Closed { id: 1 }));
    n.poll(now);
    let (segs, _) = out(&mut n);
    let data: Vec<u8> = segs.iter().flat_map(|s| s.4.clone()).collect();
    assert_eq!(data, b"220 hello\r\n");
    assert!(segs.iter().all(|s| s.0 == FAR));
    let fin = segs.iter().find(|s| s.3 & flag::FIN != 0).expect("the far end's FIN");
    // the phone acknowledges and closes: the host is told and the link ends
    let after = fin.1 + fin.4.len() as u32 + 1;
    n.input(now, &tcp_to(FAR, 7000, 1025, 5014, after, flag::ACK | flag::FIN, &[]));
    n.poll(now);
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 1 }]);
    now += 3000 * MS;
    n.poll(now);
    assert!(n.relay().unwrap().links.is_empty(), "both closed: the link is gone");
    let mut s = String::new();
    n.relay().unwrap().report(&mut s).unwrap();
    assert!(s.contains("links=1 open=1") && s.contains("up=13 down=11"), "{s}");
}

#[test]
fn the_rules_refuse_before_anything_is_asked() {
    let mut n = net(true);
    for (k, (dst, port)) in [([192, 168, 1, 1], 80), ([10, 200, 0, 1], 80), (FAR, 25), (FAR, 0)]
        .into_iter()
        .enumerate()
    {
        n.input(MS, &tcp_to(dst, port, 1100 + k as u16, 1, 0, flag::SYN, &[]));
        let (segs, _) = out(&mut n);
        assert!(segs[0].3 & flag::RST != 0, "{dst:?}:{port} reset");
    }
    assert!(n.relay_take_asks().is_empty());
    assert_eq!(n.relay().unwrap().n_refused, 4);
    let notes = n.take_notes().join("\n");
    assert!(
        notes.contains("not relayed: a private address") && notes.contains("the mail port"),
        "{notes}"
    );
    // four links at once, a fifth reset
    for p in 0..5u16 {
        n.input(MS, &tcp_to(FAR, 7000, 2000 + p, 1, 0, flag::SYN, &[]));
    }
    assert_eq!(n.relay_take_asks().len(), 4);
    let (segs, _) = out(&mut n);
    assert_eq!(segs.len(), 1, "the fifth reset");
    assert!(segs[0].3 & flag::RST != 0);
}

#[test]
fn the_hosts_failure_resets_the_phone_and_a_late_answer_is_dropped() {
    let mut n = net(true);
    n.input(MS, &tcp_to(FAR, 7000, 1025, 5000, 0, flag::SYN, &[]));
    let _ = n.relay_take_asks();
    assert!(n.relay_answer(
        2 * MS,
        &Answer::Failed {
            id: 1,
            why: Failure::Refused,
            detail: b"connection refused".to_vec()
        }
    ));
    let (segs, _) = out(&mut n);
    assert_eq!(
        (segs[0].3 & flag::RST != 0, segs[0].2),
        (true, 5001),
        "reset, as a refused connection"
    );
    assert!(!n.relay_answer(3 * MS, &Answer::Opened { id: 1 }), "gone: dropped");
    // no answer within 30 s (`OPEN_WAIT_MS`): the gateway resets the phone and tells the host
    n.input(4 * MS, &tcp_to(FAR, 7001, 1026, 6000, 0, flag::SYN, &[]));
    let _ = n.relay_take_asks();
    n.poll(4 * MS + 30_000 * MS);
    let (segs, _) = out(&mut n);
    assert!(segs.iter().any(|s| s.3 & flag::RST != 0));
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 2 }]);
}

#[test]
fn a_udp_flow_both_ways_and_its_idle_limit() {
    let mut n = net(true);
    let e = Ends {
        src: PHONE,
        dst: FAR,
        src_port: 9000,
        dst_port: 9001,
    };
    n.input(MS, &wire::udp_packet(&e, 1, b"ping"));
    assert_eq!(
        n.relay_take_asks(),
        [Ask::Datagram {
            id: 1,
            addr: FAR,
            port: 9001,
            data: b"ping".to_vec()
        }]
    );
    assert!(n.relay_answer(
        2 * MS,
        &Answer::Datagram {
            id: 1,
            data: b"pong".to_vec()
        }
    ));
    let p = n.pop().expect("the far end's datagram");
    let ip = wire::parse_ipv4(&p).unwrap();
    let u = wire::parse_udp(&ip).unwrap();
    assert_eq!(
        (ip.src, ip.dst, u.src_port, u.dst_port, u.data),
        (FAR, PHONE, 9001, 9000, &b"pong"[..])
    );
    // a documentation address: refused with ICMP, nothing asked
    let bad = Ends {
        dst: [192, 0, 2, 1],
        ..e
    };
    n.input(3 * MS, &wire::udp_packet(&bad, 2, b"x"));
    assert!(n.relay_take_asks().is_empty());
    assert_eq!(out(&mut n).1, [1], "ICMP");
    // idle: closed, and the host told
    n.poll(2 * MS + IDLE_MS * MS);
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 1 }]);
    assert!(n.relay().unwrap().links.is_empty());
}

#[test]
fn without_the_relay_nothing_of_it() {
    let mut n = net(false);
    n.input(MS, &tcp_to(FAR, 7000, 1025, 5000, 0, flag::SYN, &[]));
    assert!(n.relay_take_asks().is_empty());
    let (segs, other) = out(&mut n);
    assert!(segs.is_empty());
    assert_eq!(other, [1], "ICMP network unreachable");
}

#[test]
fn the_section_saves_and_loads() {
    let mut n = net(true);
    n.input(MS, &tcp_to(FAR, 7000, 1025, 5000, 0, flag::SYN, &[]));
    let r = n.relay_mut().unwrap();
    r.keep(b"Echo.Example", Some(FAR), 99);
    let a = ngfxe_emu_state::save(ngfxe_ipnet::relay::SECTION.name, r).unwrap();
    let mut t = Relay::default();
    ngfxe_emu_state::load(ngfxe_ipnet::relay::SECTION.name, &mut t, &a).unwrap_or_else(|e| panic!("{}", e.why));
    assert_eq!(&t, n.relay().unwrap());
    assert_eq!(t.named(b"echo.example", 0), Some(Some(FAR)));
    assert_eq!(
        ngfxe_emu_state::save(ngfxe_ipnet::relay::SECTION.name, &mut t).unwrap(),
        a
    );
    // a links count past its bound is refused
    let mut bad = a.clone();
    bad[0..4].copy_from_slice(&5u32.to_le_bytes());
    assert!(ngfxe_emu_state::load(ngfxe_ipnet::relay::SECTION.name, &mut Relay::default(), &bad).is_err());
    let _ = GATEWAY;
}

/// With the relay, a name outside the zone resolves to its own address (the host's `Lookup`), which is kept.
#[test]
fn a_name_is_answered_with_its_own_address() {
    use ngfxe_ipnet::inet::{Answer as NetAnswer, Ask as NetAsk, Outcome};
    let mut n = net(true);
    let e = Ends {
        src: PHONE,
        dst: GATEWAY,
        src_port: 1025,
        dst_port: 53,
    };
    n.input(MS, &wire::udp_packet(&e, 1, &dns_query(7, "echo.example")));
    let r = n.take_requests();
    assert_eq!(
        r[0].ask,
        NetAsk::Lookup {
            name: b"echo.example".to_vec()
        }
    );
    assert!(n.internet_answer(
        2 * MS,
        &NetAnswer {
            id: r[0].id,
            outcome: Outcome::Address { addr: FAR },
        }
    ));
    let p = n.pop().expect("the DNS answer");
    let ip = wire::parse_ipv4(&p).unwrap();
    let u = wire::parse_udp(&ip).unwrap();
    assert_eq!(&u.data[u.data.len() - 4..], &FAR, "the site's own address");
    // kept: answered at once, nothing asked
    n.input(3 * MS, &wire::udp_packet(&e, 2, &dns_query(8, "ECHO.example")));
    assert!(n.take_requests().is_empty());
    let p = n.pop().expect("the kept answer");
    let ip = wire::parse_ipv4(&p).unwrap();
    assert_eq!(&wire::parse_udp(&ip).unwrap().data[..2], &[0, 8]);
}

/// The phone's port on the proxy in the tunnel tests.
const TUNNEL: u16 = 1200;

/// A CONNECT to `to`, as the phones send it.
fn connect(to: &str) -> Vec<u8> {
    format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\nProxy-Connection: Keep-Alive\r\n\r\n").into_bytes()
}

/// The host's answer to lookup `id`.
fn looked_up(id: u32, addr: Option<[u8; 4]>) -> ngfxe_ipnet::inet::Answer {
    use ngfxe_ipnet::inet::{Failure as NetFailure, Outcome};
    let outcome = match addr {
        Some(addr) => Outcome::Address { addr },
        None => Outcome::Failed {
            why: NetFailure::NoSuchName,
            detail: Vec::new(),
        },
    };
    ngfxe_ipnet::inet::Answer { id, outcome }
}

/// The status line of the gateway's answer on the proxy connection from `sport`, after `request` octets.
fn status(n: &mut Network, sport: u16, request: usize, next: u32, now: u64) -> String {
    let answer = handset::read_answer(n, sport, request, next, now);
    let (head, _) = handset::split(&answer);
    head.lines().next().unwrap_or_default().to_string()
}

/// A CONNECT to a site's port 443: its address is asked for, then a link to it; the proxy says 200 once the far end is
/// open, and the octets go both ways unread until both sides close.
#[test]
fn a_connect_opens_a_tunnel() {
    let mut n = net(true);
    let req = connect("Site.Example:443");
    let next = handset::ask_proxy(&mut n, TUNNEL, &req);
    let asked = n.take_requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].ask,
        ngfxe_ipnet::inet::Ask::Lookup {
            name: b"Site.Example".to_vec()
        }
    );
    assert!(n.relay_take_asks().is_empty(), "no address yet");
    assert!(n.internet_answer(2 * MS, &looked_up(asked[0].id, Some(FAR))));
    assert_eq!(
        n.relay_take_asks(),
        [Ask::Open {
            id: 1,
            addr: FAR,
            port: 443
        }]
    );
    let said = |n: &mut Network| -> Vec<u8> { handset::segments(n).into_iter().flat_map(|s| s.3).collect() };
    assert!(said(&mut n).is_empty(), "the phone waits");
    assert!(n.relay_answer(3 * MS, &Answer::Opened { id: 1 }));
    assert_eq!(said(&mut n), ngfxe_ipnet::relay::tunnel::ESTABLISHED);
    // the phone's octets go as they came, and the site's come back so
    let (mut seq, mut ack) = (
        1001 + req.len() as u32,
        next + ngfxe_ipnet::relay::tunnel::ESTABLISHED.len() as u32,
    );
    let hello = [0x16u8, 3, 1, 0, 0x35, 1, 0, 0, 0x31];
    n.input(
        4 * MS,
        &handset::tcp(8080, TUNNEL, seq, ack, flag::ACK | flag::PSH, &hello),
    );
    seq += hello.len() as u32;
    assert_eq!(
        n.relay_take_asks(),
        [Ask::Send {
            id: 1,
            data: hello.to_vec()
        }]
    );
    let _ = handset::segments(&mut n);
    let alert = [0x15u8, 3, 1, 0, 2, 2, 70];
    assert!(n.relay_answer(
        5 * MS,
        &Answer::Data {
            id: 1,
            data: alert.to_vec()
        }
    ));
    assert_eq!(said(&mut n), alert);
    ack += alert.len() as u32;
    // the site closes, then the phone: the link ends
    assert!(n.relay_answer(6 * MS, &Answer::Closed { id: 1 }));
    n.input(7 * MS, &handset::tcp(8080, TUNNEL, seq, ack, flag::ACK, &[]));
    assert!(n.relay().unwrap().links[0].far_closed);
    n.input(
        8 * MS,
        &handset::tcp(8080, TUNNEL, seq, ack + 1, flag::ACK | flag::FIN, &[]),
    );
    n.poll(9 * MS);
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 1 }]);
    assert!(n.relay().unwrap().links.is_empty());
    // the address is kept: the next CONNECT opens its link at once, and an address needs no lookup
    for (id, sport, to) in [
        (2, TUNNEL + 1, "site.example:443"),
        (3, TUNNEL + 2, "93.184.215.14:443"),
    ] {
        let _ = handset::ask_proxy(&mut n, sport, &connect(to));
        assert!(n.take_requests().is_empty());
        assert_eq!(
            n.relay_take_asks(),
            [Ask::Open {
                id,
                addr: FAR,
                port: 443
            }]
        );
    }
}

/// What the phone sent behind its CONNECT, before it had an answer, reaches the site too.
#[test]
fn octets_behind_a_connect_wait_for_the_tunnel() {
    let mut n = net(true);
    let mut req = connect("93.184.215.14:443");
    req.extend_from_slice(b"early");
    let _ = handset::ask_proxy(&mut n, TUNNEL, &req);
    assert_eq!(n.relay_take_asks().len(), 1, "the link asked for, nothing sent");
    assert!(n.relay_answer(3 * MS, &Answer::Opened { id: 1 }));
    assert_eq!(
        n.relay_take_asks(),
        [Ask::Send {
            id: 1,
            data: b"early".to_vec()
        }]
    );
}

/// No tunnel: another port, the operator's own hosts and a network without the relay get the gateway's refusal, and
/// nobody is asked.
#[test]
fn a_connect_the_relay_may_not_carry_is_refused() {
    for (relay, to) in [
        (true, "site.example:8443"),
        (true, "site.example:25"),
        (true, "home.operator:443"),
        (true, "10.64.0.1:443"),
        (false, "site.example:443"),
        (false, "93.184.215.14:443"),
    ] {
        let mut n = net(relay);
        let req = connect(to);
        let next = handset::ask_proxy(&mut n, TUNNEL, &req);
        assert!(n.take_requests().is_empty() && n.relay_take_asks().is_empty(), "{to}");
        assert_eq!(
            status(&mut n, TUNNEL, req.len(), next, 3 * MS),
            "HTTP/1.1 502 Bad Gateway",
            "{to}, relay {relay}"
        );
    }
}

/// A site there is no tunnel to is answered, never left waiting: no such name, an address not relayed, a connection
/// refused, and one never opened.
#[test]
fn a_tunnel_that_does_not_open_is_answered() {
    let req = connect("site.example:443");
    let asked = |n: &mut Network| {
        let next = handset::ask_proxy(n, TUNNEL, &req);
        (next, n.take_requests()[0].id)
    };
    for (addr, want) in [
        (None, "HTTP/1.1 502 Bad Gateway"),
        (Some([192, 168, 1, 1]), "HTTP/1.1 403 Forbidden"),
    ] {
        let mut n = net(true);
        let (next, id) = asked(&mut n);
        assert!(n.internet_answer(2 * MS, &looked_up(id, addr)));
        assert!(n.relay_take_asks().is_empty(), "{addr:?} is not asked for");
        assert_eq!(status(&mut n, TUNNEL, req.len(), next, 3 * MS), want);
    }
    // the host's refusal
    let mut n = net(true);
    let (next, id) = asked(&mut n);
    assert!(n.internet_answer(2 * MS, &looked_up(id, Some(FAR))));
    let _ = n.relay_take_asks();
    assert!(n.relay_answer(
        3 * MS,
        &Answer::Failed {
            id: 1,
            why: Failure::Refused,
            detail: b"connection refused".to_vec()
        }
    ));
    assert_eq!(
        status(&mut n, TUNNEL, req.len(), next, 4 * MS),
        "HTTP/1.1 502 Bad Gateway"
    );
    assert!(n.relay().unwrap().links.is_empty());
    // no answer from the host in 30 s: the phone is told, and the host too
    let mut n = net(true);
    let (next, id) = asked(&mut n);
    assert!(n.internet_answer(2 * MS, &looked_up(id, Some(FAR))));
    let _ = n.relay_take_asks();
    n.poll(3 * MS + 30_000 * MS);
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 1 }]);
    let line = status(&mut n, TUNNEL, req.len(), next, 4 * MS + 30_000 * MS);
    assert!(line.starts_with("HTTP/1.1 504 "), "{line}");
}

/// Four tunnels are open and a fifth is asked for, as for a page's pictures.
fn five_tunnels() -> (Network, Vec<u8>, u32) {
    let (mut n, req) = (net(true), connect("93.184.215.14:443"));
    for k in 0..4 {
        let _ = handset::ask_proxy(&mut n, TUNNEL + k, &req);
        assert!(n.relay_answer(3 * MS, &Answer::Opened { id: u32::from(k) + 1 }));
    }
    assert_eq!(n.relay_take_asks().len(), 4);
    let next = handset::ask_proxy(&mut n, TUNNEL + 4, &req);
    assert!(n.relay_take_asks().is_empty(), "the host has no link free");
    assert_eq!(n.relay().unwrap().links[4].state, State::Waiting);
    assert_eq!(
        n.relay().unwrap().carried(),
        [1, 2, 3, 4],
        "the host has not heard of the fifth"
    );
    (n, req, next)
}

/// A tunnel that finds every link in use waits, and opens as soon as one ends.
#[test]
fn a_fifth_tunnel_waits_for_a_link() {
    let (mut n, req, next) = five_tunnels();
    // a TCP connection of the phone's own is still refused at once
    n.input(4 * MS, &tcp_to(FAR, 7000, 2000, 1, 0, flag::SYN, &[]));
    assert!(n.relay_take_asks().is_empty());
    assert!(
        !n.relay_answer(4 * MS, &Answer::Opened { id: 5 }),
        "the host was not asked"
    );
    n.poll(20_000 * MS);
    assert!(n.relay_take_asks().is_empty());
    n.input(
        20_001 * MS,
        &handset::tcp(8080, TUNNEL, 1001 + req.len() as u32, next, flag::ACK | flag::RST, &[]),
    );
    n.poll(20_002 * MS);
    let open = Ask::Open {
        id: 5,
        addr: FAR,
        port: 443,
    };
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 1 }, open]);
    let _ = handset::segments(&mut n);
    assert!(n.relay_answer(20_003 * MS, &Answer::Opened { id: 5 }));
    let said: Vec<u8> = handset::segments(&mut n).into_iter().flat_map(|s| s.3).collect();
    assert_eq!(said, ngfxe_ipnet::relay::tunnel::ESTABLISHED);
}

/// The phone and the site take `rounds` turns each on tunnel `k`, asked for with `req` and next in sequence at `next`;
/// the phone has everything at `now`.
fn talk(n: &mut Network, now: u64, k: u16, (req, next): (usize, u32), rounds: u32) {
    let (seq, ack) = (
        1001 + req as u32,
        next + ngfxe_ipnet::relay::tunnel::ESTABLISHED.len() as u32,
    );
    for i in 0..rounds {
        let up = handset::tcp(8080, TUNNEL + k, seq + i, ack + i, flag::ACK | flag::PSH, b"x");
        n.input(now, &up);
        let (id, data) = (u32::from(k) + 1, b"y".to_vec());
        assert!(n.relay_answer(now, &Answer::Data { id, data }));
    }
    n.input(
        now,
        &handset::tcp(8080, TUNNEL + k, seq + rounds, ack + rounds, flag::ACK, &[]),
    );
}

/// Four open tunnels on which `rounds` turns each were taken by 1 s, tunnel `k` at `k` ms before it.
fn four_that_talked(rounds: u32) -> Network {
    let (mut n, req) = (net(true), connect("93.184.215.14:443"));
    for k in 0..4 {
        let next = handset::ask_proxy(&mut n, TUNNEL + k, &req);
        assert!(n.relay_answer(3 * MS, &Answer::Opened { id: u32::from(k) + 1 }));
        talk(&mut n, (1_000 - u64::from(k)) * MS, k, (req.len(), next), rounds);
    }
    let _ = n.relay_take_asks();
    let _ = handset::segments(&mut n);
    n
}

/// A link kept open after its answer has to go when another needs the place, the one idle longest first and none before
/// [`SPARE_MS`]; the page it is for does not wait for the idle limit.
#[test]
fn an_answered_link_makes_room() {
    let open = |id, port| Ask::Open { id, addr: FAR, port };
    // a page over plain HTTP past the proxy, while four secure ones are kept: it goes out at once
    let mut n = four_that_talked(3);
    n.input(7_000 * MS, &tcp_to(FAR, 80, 2000, 1, 0, flag::SYN, &[]));
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 4 }, open(5, 80)]);
    let (segs, _) = out(&mut n);
    assert_eq!(segs.iter().filter(|s| s.3 & flag::RST != 0).count(), 1);
    assert_eq!(n.relay().unwrap().links.len(), 4);
    // a second one too, and an app's own connection
    n.input(7_001 * MS, &tcp_to(FAR, 80, 2001, 1, 0, flag::SYN, &[]));
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 3 }, open(6, 80)]);
    n.input(7_002 * MS, &tcp_to(FAR, 7000, 2002, 1, 0, flag::SYN, &[]));
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 2 }, open(7, 7000)]);

    // sooner than that a page waits, no longer than until then
    let mut n = four_that_talked(3);
    n.input(2_000 * MS, &tcp_to(FAR, 80, 2000, 1, 0, flag::SYN, &[]));
    assert!(n.relay_take_asks().is_empty());
    assert!(out(&mut n).0.is_empty(), "not refused");
    let due = n.relay_next_due().unwrap();
    assert_eq!(due, (997 + SPARE_MS) * MS);
    n.poll(due - 1);
    assert!(n.relay_take_asks().is_empty());
    n.poll(due);
    assert_eq!(n.relay_take_asks(), [Ask::Close { id: 4 }, open(5, 80)]);

    // the phone is still at its handshake: nothing is closed for another
    let mut n = four_that_talked(2);
    n.input(50_000 * MS, &tcp_to(FAR, 80, 2000, 1, 0, flag::SYN, &[]));
    assert!(n.relay_take_asks().is_empty());
    assert_eq!(n.relay().unwrap().links.len(), 5);
}

/// A waiting tunnel ends unheard by the host: its phone leaves, or no link comes free in time.
#[test]
fn a_waiting_tunnel_ends() {
    let (mut n, req, next) = five_tunnels();
    let gone = handset::tcp(
        8080,
        TUNNEL + 4,
        1001 + req.len() as u32,
        next,
        flag::ACK | flag::RST,
        &[],
    );
    n.input(5 * MS, &gone);
    n.poll(6 * MS);
    assert_eq!(n.relay().unwrap().links.len(), 4);
    assert!(n.relay_take_asks().is_empty());

    let (mut n, req, next) = five_tunnels();
    for id in 1..=4 {
        let data = b"busy".to_vec();
        assert!(n.relay_answer(30_000 * MS, &Answer::Data { id, data }));
    }
    let _ = handset::segments(&mut n);
    assert_eq!(n.relay().unwrap().links.len(), 5);
    let line = status(&mut n, TUNNEL + 4, req.len(), next, (WAIT_MS + 1_000) * MS);
    assert!(line.starts_with("HTTP/1.1 503 "), "{line}");
    assert_eq!(n.relay().unwrap().links.len(), 4);
    assert!(n.relay_take_asks().is_empty());
}

/// A phone that leaves before the far end is open: the host closes the link, and a late answer opens nothing.
#[test]
fn a_phone_that_leaves_its_connect_ends_the_tunnel() {
    for flags in [flag::ACK | flag::FIN, flag::ACK | flag::RST] {
        let mut n = net(true);
        let req = connect("93.184.215.14:443");
        let next = handset::ask_proxy(&mut n, TUNNEL, &req);
        assert_eq!(n.relay_take_asks().len(), 1);
        n.input(
            3 * MS,
            &handset::tcp(8080, TUNNEL, 1001 + req.len() as u32, next, flags, &[]),
        );
        n.poll(4 * MS);
        assert_eq!(n.relay_take_asks(), [Ask::Close { id: 1 }]);
        assert!(n.relay().unwrap().links.is_empty());
        assert!(!n.relay_answer(5 * MS, &Answer::Opened { id: 1 }));
    }
}

/// A DNS query for a name a CONNECT waits for is asked for itself: neither takes the other's answer.
#[test]
fn a_connect_and_a_dns_query_for_one_name() {
    let mut n = net(true);
    let _ = handset::ask_proxy(&mut n, TUNNEL, &connect("site.example:443"));
    n.input(3 * MS, &handset::udp(53, 1025, &dns_query(7, "site.example")));
    let asked = n.take_requests();
    assert_eq!(asked.len(), 2);
    for a in &asked {
        assert!(n.internet_answer(4 * MS, &looked_up(a.id, Some(FAR))));
    }
    assert_eq!(n.relay_take_asks().len(), 1, "the tunnel's link");
    let mut answered = false;
    while let Some(p) = n.pop() {
        let ip = wire::parse_ipv4(&p).unwrap();
        answered |= ip.proto == wire::PROTO_UDP;
    }
    assert!(answered, "the DNS answer");
}

/// A tunnel saved while it opens, one saved open and one saved waiting load as they were; a link of a kind nobody knows
/// is refused.
#[test]
fn a_tunnel_saves_and_loads() {
    let mut n = net(true);
    let _ = handset::ask_proxy(&mut n, TUNNEL, &connect("93.184.215.14:443"));
    for open in [false, true] {
        if open {
            assert!(n.relay_answer(3 * MS, &Answer::Opened { id: 1 }));
        }
        let r = n.relay_mut().unwrap();
        let a = ngfxe_emu_state::save(ngfxe_ipnet::relay::SECTION.name, r).unwrap();
        let mut t = Relay::default();
        ngfxe_emu_state::load(ngfxe_ipnet::relay::SECTION.name, &mut t, &a).unwrap_or_else(|e| panic!("{}", e.why));
        assert_eq!(&t, r);
        assert_eq!(t.links[0].kind, ngfxe_ipnet::relay::Kind::Tunnel);
        // the links' count, the first link's id, then its kind
        assert_eq!(a[8], 2);
        let mut bad = a.clone();
        bad[8] = 3;
        assert!(ngfxe_emu_state::load(ngfxe_ipnet::relay::SECTION.name, &mut Relay::default(), &bad).is_err());
    }
    let (n, ..) = &mut five_tunnels();
    let r = n.relay_mut().unwrap();
    let a = ngfxe_emu_state::save(ngfxe_ipnet::relay::SECTION.name, r).unwrap();
    let mut t = Relay::default();
    ngfxe_emu_state::load(ngfxe_ipnet::relay::SECTION.name, &mut t, &a).unwrap_or_else(|e| panic!("{}", e.why));
    assert_eq!(&t, r);
}
