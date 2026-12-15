// SPDX-License-Identifier: MPL-2.0

//! A scripted handset at [`PHONE`] for the network tests: what it sends, and readers for what comes back.

#![allow(dead_code)]

use ngfxe_ipnet::inet::{Answer, Outcome};
use ngfxe_ipnet::wire::{self, Ends, SegHead, flag};
use ngfxe_ipnet::{GATEWAY, Network, PORT_PROXY, Services};

/// The network's clock rate, Hz.
pub(crate) const HZ: u64 = 26_000_000;
/// Clock ticks per millisecond.
pub(crate) const MS: u64 = HZ / 1000;
/// The handset's address.
pub(crate) const PHONE: [u8; 4] = [10, 64, 1, 5];

/// A canned WML deck, its link on `https://`.
pub(crate) const DECK: &[u8] = b"<?xml version=\"1.0\"?>\n<!DOCTYPE wml PUBLIC \"-//WAPFORUM//DTD WML 1.1//EN\" \
\"http://www.wapforum.org/DTD/wml_1.1.xml\">\n<wml><card id=\"c\" title=\"Canned\"><p>A canned deck. \
<a href=\"https://example.test/next\">Next</a></p></card></wml>\n";

/// The operator's network with its internet port on.
pub(crate) fn net() -> Network {
    net_with(Services::default())
}

/// The operator's network with its internet port on, plus the services in `more`.
pub(crate) fn net_with(more: Services) -> Network {
    Network::new(HZ, b"Test Net", Services { internet: true, ..more })
}

/// A TCP segment from the handset to `dst`'s `port`, the SYN with an MSS of 1,460.
pub(crate) fn tcp_to(dst: [u8; 4], port: u16, sport: u16, seq: u32, ack: u32, flags: u8, data: &[u8]) -> Vec<u8> {
    let e = Ends {
        src: PHONE,
        dst,
        src_port: sport,
        dst_port: port,
    };
    let h = SegHead {
        seq,
        ack,
        flags,
        window: 8192,
        mss: (flags & flag::SYN != 0).then_some(1460),
    };
    wire::tcp_packet(&e, 1, h, data)
}

/// A TCP segment from the handset to the gateway's `port`.
pub(crate) fn tcp(port: u16, sport: u16, seq: u32, ack: u32, flags: u8, data: &[u8]) -> Vec<u8> {
    tcp_to(GATEWAY, port, sport, seq, ack, flags, data)
}

/// A datagram from the handset to the gateway's `port`.
pub(crate) fn udp(port: u16, sport: u16, data: &[u8]) -> Vec<u8> {
    let e = Ends {
        src: PHONE,
        dst: GATEWAY,
        src_port: sport,
        dst_port: port,
    };
    wire::udp_packet(&e, 1, data)
}

/// Every segment the network has for the handset: (seq, ack, flags, data).
pub(crate) fn segments(n: &mut Network) -> Vec<(u32, u32, u8, Vec<u8>)> {
    let mut v = Vec::new();
    while let Some(p) = n.pop() {
        let ip = wire::parse_ipv4(&p).unwrap();
        let t = wire::parse_tcp(&ip).unwrap();
        v.push((t.seq, t.ack, t.flags, t.data.to_vec()));
    }
    v
}

/// Every datagram's payload for the handset, its fragments joined; no packet is over the network's MTU.
pub(crate) fn datagrams(n: &mut Network) -> Vec<Vec<u8>> {
    let mut v = Vec::new();
    let mut whole: Vec<u8> = Vec::new();
    while let Some(p) = n.pop() {
        assert!(p.len() <= wire::MTU, "a packet of {} octets", p.len());
        let field = u16::from_be_bytes([p[6], p[7]]);
        assert_eq!(usize::from(field & 0x1FFF) * 8, whole.len(), "the fragments in order");
        whole.extend_from_slice(&p[wire::IPV4_HDR..]);
        if field & 0x2000 != 0 {
            continue;
        }
        let payload = std::mem::take(&mut whole);
        let mut joined = vec![0u8; wire::IPV4_HDR + payload.len()];
        wire::write_ipv4(&mut joined, GATEWAY, PHONE, p[9], 1, payload.len());
        joined[wire::IPV4_HDR..].copy_from_slice(&payload);
        let ip = wire::parse_ipv4(&joined).unwrap();
        v.push(wire::parse_udp(&ip).unwrap().data.to_vec());
    }
    v
}

/// Opens a proxy connection and sends `request`; returns the gateway's ISS + 1.
pub(crate) fn ask_proxy(n: &mut Network, sport: u16, request: &[u8]) -> u32 {
    n.input(1, &tcp(PORT_PROXY, sport, 1000, 0, flag::SYN, &[]));
    let s = segments(n);
    let iss = s.iter().find(|x| x.2 & flag::SYN != 0).expect("a SYN-ACK").0;
    n.input(
        2,
        &tcp(PORT_PROXY, sport, 1001, iss + 1, flag::ACK | flag::PSH, request),
    );
    iss + 1
}

/// What the gateway writes on the proxy connection from `next` up to its FIN; the handset acknowledges every 50 ms.
pub(crate) fn read_answer(n: &mut Network, sport: u16, request_len: usize, mut next: u32, mut now: u64) -> Vec<u8> {
    let mut got = Vec::new();
    for _ in 0..4_000 {
        for (seq, _, fl, d) in segments(n) {
            if seq == next {
                got.extend_from_slice(&d);
                next = next.wrapping_add(d.len() as u32);
                if fl & flag::FIN != 0 {
                    return got;
                }
            }
        }
        now += 50 * MS;
        n.input(
            now,
            &tcp(PORT_PROXY, sport, 1001 + request_len as u32, next, flag::ACK, &[]),
        );
        n.poll(now);
    }
    let head = String::from_utf8_lossy(&got[..got.len().min(256)]);
    panic!("no FIN; got {} octets: {head:?}", got.len())
}

/// The answer's head as text and its body.
pub(crate) fn split(answer: &[u8]) -> (String, Vec<u8>) {
    let k = answer.windows(4).position(|w| w == b"\r\n\r\n").expect("a head") + 4;
    (String::from_utf8_lossy(&answer[..k]).into_owned(), answer[k..].to_vec())
}

/// The internet's answer to request `id`: a page of `ct` from `url`, status 200, no cookie.
pub(crate) fn page(id: u32, url: &str, ct: &str, body: &[u8]) -> Answer {
    Answer {
        id,
        outcome: Outcome::Page {
            status: 200,
            url: url.as_bytes().to_vec(),
            content_type: ct.as_bytes().to_vec(),
            body: body.to_vec(),
            set_cookies: Vec::new(),
        },
    }
}

/// A class 2 Invoke (TID `tid`) carrying `wsp`, by an initiator that re-assembles (the handsets' `0x0A`).
pub(crate) fn invoke(tid: u16, wsp: &[u8]) -> Vec<u8> {
    let mut v = vec![0x0A, (tid >> 8) as u8, tid as u8, 0x12];
    v.extend_from_slice(wsp);
    v
}

/// A DNS query (recursion desired) for `name`'s address, its id `id`.
pub(crate) fn dns_query(id: u16, name: &str) -> Vec<u8> {
    let mut q = vec![(id >> 8) as u8, id as u8, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for l in name.split('.') {
        q.push(l.len() as u8);
        q.extend_from_slice(l.as_bytes());
    }
    q.extend_from_slice(&[0, 0, 1, 0, 1]);
    q
}
