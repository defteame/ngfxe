// SPDX-License-Identifier: MPL-2.0

//! A snapshot of a network with the internet port, push-to-talk and the relay goes on in one without them, what waited
//! for them answered, and the other way round.

#[path = "support/handset.rs"]
mod handset;

use handset::{HZ, MS, PHONE, ask_proxy, datagrams, dns_query, invoke, read_answer, segments, split, tcp, tcp_to, udp};
use ngfxe_emu_state::{Loader, Visit, Visitor, save};
use ngfxe_ipnet::inet::{self, Ask};
use ngfxe_ipnet::wire::{self, Ends, flag};
use ngfxe_ipnet::{Network, PORT_PROXY, Services, poc, relay};

/// A site's address.
const FAR: [u8; 4] = [93, 184, 215, 14];

/// The services a person turns on and off, all on.
fn all() -> Services {
    Services {
        internet: true,
        poc: true,
        relay: true,
        ..Services::default()
    }
}

/// None of them.
fn none() -> Services {
    Services::default()
}

fn net(has: Services) -> Network {
    let mut n = Network::new(HZ, b"Test Net", has);
    n.set_output(false, true);
    n
}

fn read(name: &str, bytes: &[u8], visit: impl FnOnce(&mut dyn Visitor)) {
    let mut l = Loader::new(name, bytes);
    visit(&mut l);
    let left = l.remaining();
    assert!(l.error().is_none(), "{name}: {:?}", l.error());
    assert_eq!(left, 0, "{name} read to its end");
}

/// `was`, saved, on a network of another name with the services `has`: its sections in a load's order, those the
/// network is without last.
fn goes_on(was: &mut Network, has: Services, now: u64) -> Network {
    let had = was.services();
    let mut n = Network::new(HZ, b"Another", has);
    n.set_output(false, true);
    n.ports_new();
    let whole = save("net.ip", was).unwrap();
    read("net.ip", &whole, |v| n.visit(v));
    if had.internet {
        let b = save(inet::SECTION.name, &mut was.inet).unwrap();
        if has.internet {
            read("net.inet", &b, |v| n.inet.visit(v));
        }
    }
    if had.relay && has.relay {
        let b = save(relay::SECTION.name, was.relay_mut().unwrap()).unwrap();
        read("net.relay", &b, |v| n.relay_mut().unwrap().visit(v));
    }
    if had.internet && !has.internet {
        let b = save(inet::SECTION.name, &mut was.inet).unwrap();
        read("net.inet", &b, |v| n.inet_gone(now, v));
    }
    if had.relay && !has.relay {
        let b = save(relay::SECTION.name, was.relay_mut().unwrap()).unwrap();
        read("net.relay", &b, |v| n.relay_gone(now, v));
    }
    n
}

/// The network's TCP segments to the phone: source, acknowledgement, flags.
fn heads(n: &mut Network) -> Vec<([u8; 4], u32, u8)> {
    let mut v = Vec::new();
    while let Some(p) = n.pop() {
        let ip = wire::parse_ipv4(&p).unwrap();
        let t = wire::parse_tcp(&ip).unwrap();
        v.push((ip.src, t.ack, t.flags));
    }
    v
}

/// A browser that waits for a site gets the gateway's page that this network has no internet, by HTTP, by WSP with and
/// without a session; a name that waits is not found. Nothing is left to wait for.
#[test]
fn what_waits_for_a_site_is_answered_without_the_internet() {
    let get = b"GET http://example.test/ HTTP/1.1\r\nHost: example.test\r\nAccept: text/html\r\n\
Accept-Charset: UTF-8\r\nUser-Agent: Phone/2.0\r\n\r\n";
    let mut was = net(all());
    let next = ask_proxy(&mut was, 1026, get);
    let _ = segments(&mut was);
    assert_eq!(was.take_requests().len(), 1);
    let mut n = goes_on(&mut was, none(), 5 * MS);
    let (head, body) = split(&read_answer(&mut n, 1026, get.len(), next, 5 * MS));
    assert!(head.starts_with("HTTP/1.1 502 Bad Gateway\r\n"), "{head}");
    let page = String::from_utf8_lossy(&body).into_owned();
    assert!(
        page.contains("This network is not connected to the internet."),
        "{page}"
    );
    assert!(n.take_requests().is_empty() && n.inet.next_due(MS).is_none());

    // a WSP session's Get, held on: its Result, a Reply of status 502 (0x62)
    let uri = b"http://example.test/";
    let mut wsp = vec![0x40, uri.len() as u8];
    wsp.extend_from_slice(uri);
    let mut was = net(all());
    was.input(1, &udp(9201, 49154, &invoke(1, &[0x01, 0x10, 0x00, 0x00])));
    let _ = datagrams(&mut was);
    was.input(2, &udp(9201, 49154, &[0x18, 0x00, 0x01]));
    was.input(3, &udp(9201, 49154, &invoke(2, &wsp)));
    assert_eq!(datagrams(&mut was), [vec![0x18, 0x80, 0x02]], "held on");
    let mut n = goes_on(&mut was, none(), 5 * MS);
    let out = datagrams(&mut n);
    assert_eq!((out[0][0] >> 3) & 0x0F, 2, "a Result: {out:02X?}");
    assert_eq!(&out[0][1..5], &[0x80, 0x02, 0x04, 0x62], "{out:02X?}");

    // without a session: a Reply by the transaction octet
    let mut was = net(all());
    was.input(1, &udp(9200, 49153, &[&[0x07][..], &wsp].concat()));
    let mut n = goes_on(&mut was, none(), 5 * MS);
    assert_eq!(&datagrams(&mut n)[0][..3], &[0x07, 0x04, 0x62]);

    let mut was = net(all());
    was.input(1, &udp(53, 1025, &dns_query(9, "example.test")));
    let mut n = goes_on(&mut was, none(), 5 * MS);
    let out = datagrams(&mut n);
    assert_eq!((&out[0][..2], out[0][3] & 0x0F), (&[0, 9][..], 3), "no such name");
}

/// Without the relay a connection to a site is reset, opened or not yet, and a CONNECT is answered; what waits for a
/// name's address asks for the name alone. The host is asked nothing of the links.
#[test]
fn the_links_end_without_the_relay() {
    let no_relay = Services { relay: false, ..all() };
    let mut was = net(all());
    was.input(MS, &tcp_to(FAR, 7000, 1025, 5000, 0, flag::SYN, &[]));
    was.input(MS, &tcp_to(FAR, 7001, 1026, 6000, 0, flag::SYN, &[]));
    let e = Ends {
        src: PHONE,
        dst: FAR,
        src_port: 9000,
        dst_port: 9001,
    };
    was.input(MS, &wire::udp_packet(&e, 1, b"ping"));
    assert_eq!(was.relay_take_asks().len(), 3);
    assert!(was.relay_answer(2 * MS, &relay::Answer::Opened { id: 1 }));
    was.poll(2 * MS);
    let iss = wire::parse_tcp(&wire::parse_ipv4(&was.pop().unwrap()).unwrap())
        .unwrap()
        .seq;
    was.input(3 * MS, &tcp_to(FAR, 7000, 1025, 5001, iss + 1, flag::ACK, &[]));
    let _ = heads(&mut was);
    for has in [no_relay, none()] {
        let mut n = goes_on(&mut was, has, 4 * MS);
        let out = heads(&mut n);
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(out.iter().all(|s| s.0 == FAR && s.2 & flag::RST != 0), "{out:?}");
        assert!(n.relay().is_none() && n.relay_take_asks().is_empty());
        // the phone's next segment on it finds nobody
        n.input(
            5 * MS,
            &tcp_to(FAR, 7000, 1025, 5001, iss + 1, flag::ACK | flag::PSH, b"x"),
        );
        while let Some(p) = n.pop() {
            assert_eq!(wire::parse_ipv4(&p).unwrap().proto, wire::PROTO_ICMP);
        }
    }

    // a CONNECT, before its name is found and once its link opens
    let ask = b"CONNECT site.example:443 HTTP/1.1\r\nHost: site.example:443\r\n\r\n";
    for found in [false, true] {
        let mut was = net(all());
        let next = ask_proxy(&mut was, 1200, ask);
        let _ = segments(&mut was);
        let r = was.take_requests();
        assert!(matches!(r[0].ask, Ask::Lookup { .. }));
        if found {
            let a = inet::Answer {
                id: r[0].id,
                outcome: inet::Outcome::Address { addr: FAR },
            };
            assert!(was.internet_answer(2 * MS, &a));
            assert_eq!(was.relay_take_asks().len(), 1);
        }
        for has in [no_relay, none()] {
            let mut n = goes_on(&mut was, has, 4 * MS);
            assert!(n.take_requests().is_empty(), "{found} {has:?}");
            let (head, _) = split(&read_answer(&mut n, 1200, ask.len(), next, 4 * MS));
            assert!(head.starts_with("HTTP/1.1 502"), "{found} {has:?}: {head}");
        }
    }

    // a name's address, asked for with the relay: the name alone without it
    let mut was = net(all());
    was.input(1, &udp(53, 1025, &dns_query(9, "example.test")));
    let mut n = goes_on(&mut was, no_relay, 4 * MS);
    let r = n.take_requests();
    assert_eq!(
        r[0].ask,
        Ask::Resolve {
            name: b"example.test".to_vec()
        }
    );
}

/// A network with the services goes on from a snapshot of one without them, as a new one has them, and its name is its
/// own: kept again, it is the network that never had another.
#[test]
fn what_a_network_got_later_starts_new() {
    let mut n = goes_on(&mut net(none()), all(), MS);
    let mut new = Network::new(HZ, b"Another", all());
    assert_eq!(save("net.ip", &mut n).unwrap(), save("net.ip", &mut new).unwrap());
    assert_eq!(
        save("net.inet", &mut n.inet).unwrap(),
        save("net.inet", &mut new.inet).unwrap()
    );
    assert!(n.services().internet);
    n.input(MS, &tcp(PORT_PROXY, 1026, 1000, 0, flag::SYN, &[]));
    assert!(segments(&mut n).iter().any(|s| s.2 & flag::SYN != 0));
    n.input(MS, &tcp_to(FAR, 7000, 1025, 5000, 0, flag::SYN, &[]));
    assert_eq!(n.relay_take_asks().len(), 1);

    // the same machine's earlier state: what waited then waits no more
    let quiet = save("net.ip", &mut net(none())).unwrap();
    n.input(MS, &udp(53, 1025, &dns_query(9, "example.test")));
    n.ports_new();
    read("net.ip", &quiet, |v| n.visit(v));
    assert!(n.take_requests().is_empty() && n.relay().unwrap().links.is_empty());
}

/// Push-to-talk's state is read to its end and let go.
#[test]
fn push_to_talk_is_let_go() {
    let mut was = net(all());
    let b = save(poc::SECTION.name, was.poc_mut().unwrap()).unwrap();
    read("net.poc", &b, |v| poc::Service::default().visit(v));
    assert!(goes_on(&mut was, none(), MS).poc_mut().is_none());
}
