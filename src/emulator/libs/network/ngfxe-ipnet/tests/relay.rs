// SPDX-License-Identifier: MPL-2.0

//! The relay (`ngfxe_ipnet::relay`) against a scripted handset.

#[path = "support/handset.rs"]
mod handset;

use handset::{MS, PHONE, dns_query, tcp_to};
use ngfxe_ipnet::relay::{Answer, Ask, Failure, IDLE_MS, Relay};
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
