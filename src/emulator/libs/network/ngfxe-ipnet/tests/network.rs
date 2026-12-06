// SPDX-License-Identifier: MPL-2.0

//! The operator's network against a scripted handset. A network saved and loaded mid-transfer must go on byte for
//! byte.

#[path = "support/handset.rs"]
mod handset;

use handset::{HZ, MS, PHONE, tcp, udp};
use ngfxe_ipnet::wire::{self, Ends, flag};
use ngfxe_ipnet::{GATEWAY, Network, Services};

/// Every segment the network has for the handset: (seq, ack, flags, data).
fn drain(n: &mut Network) -> Vec<(u32, u32, u8, Vec<u8>)> {
    let mut v = Vec::new();
    while let Some(p) = n.pop() {
        let ip = wire::parse_ipv4(&p).expect("the network writes IPv4");
        assert_eq!((ip.src, ip.dst), (GATEWAY, PHONE));
        let t = wire::parse_tcp(&ip).expect("… and TCP it can read back");
        v.push((t.seq, t.ack, t.flags, t.data.to_vec()));
    }
    v
}

fn roundtrip(n: &mut Network) -> Network {
    let a = ngfxe_emu_state::save("net.ip", n).unwrap();
    let mut twin = Network::new(HZ, b"Test Net", Services::default());
    ngfxe_emu_state::load("net.ip", &mut twin, &a).unwrap_or_else(|e| panic!("load: {}", e.why));
    let b = ngfxe_emu_state::save("net.ip", &mut twin).unwrap();
    assert_eq!(a, b, "the twin saves the same section");
    twin
}

/// A handset opens a connection, asks for the page, reads it and closes after the network's FIN.
fn fetch(n: &mut Network, port: u16, request: &[u8], now: &mut u64) -> Vec<u8> {
    n.input(*now, &tcp(port, 1026, 1000, 0, flag::SYN, &[]));
    let s = drain(n);
    assert_eq!(s.len(), 1, "{s:?}");
    let (iss, ack, fl, _) = s[0].clone();
    assert_eq!((ack, fl), (1001, flag::SYN | flag::ACK));
    *now += 100 * MS;
    n.input(*now, &tcp(port, 1026, 1001, iss + 1, flag::ACK | flag::PSH, request));
    let mut body = Vec::new();
    let mut next = iss + 1;
    let mut fin = false;
    for _ in 0..50 {
        let got = drain(n);
        if got.is_empty() {
            *now += 10 * MS;
            n.poll(*now);
            continue;
        }
        for (seq, _, fl, data) in got {
            if seq == next {
                body.extend_from_slice(&data);
                next = next.wrapping_add(data.len() as u32);
                if fl & flag::FIN != 0 {
                    next = next.wrapping_add(1);
                    fin = true;
                }
            }
        }
        *now += 100 * MS;
        let f = if fin { flag::ACK | flag::FIN } else { flag::ACK };
        n.input(*now, &tcp(port, 1026, 1001 + request.len() as u32, next, f, &[]));
        if fin {
            break;
        }
    }
    assert!(fin, "the network closed after its answer");
    let last = drain(n);
    assert_eq!(last.len(), 1, "the ACK of the handset's FIN");
    assert_eq!(last[0].2, flag::ACK);
    body
}

#[test]
fn a_name_is_resolved() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let mut q = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    q.extend_from_slice(b"\x04home\x08operator\x00\x00\x01\x00\x01");
    n.input(0, &udp(53, 1025, &q));
    let p = n.pop().unwrap();
    let ip = wire::parse_ipv4(&p).unwrap();
    let u = wire::parse_udp(&ip).unwrap();
    assert_eq!((u.src_port, u.dst_port), (53, 1025));
    assert_eq!(&u.data[u.data.len() - 4..], &GATEWAY);
    assert_eq!(n.n_dns, 1);
}

#[test]
fn the_home_page_through_the_site_and_the_proxy() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let mut now = 1;
    let body = fetch(&mut n, 80, b"GET / HTTP/1.1\r\nHost: home.operator\r\n\r\n", &mut now);
    let s = String::from_utf8_lossy(&body);
    assert!(s.starts_with("HTTP/1.1 200 OK\r\n"), "{s}");
    assert!(s.contains("<title>Test Net</title>"));
    let body = fetch(
        &mut n,
        8080,
        b"GET http://example.org/ HTTP/1.1\r\nHost: example.org\r\n\r\n",
        &mut now,
    );
    assert!(String::from_utf8_lossy(&body).starts_with("HTTP/1.1 502 Bad Gateway\r\n"));
    assert_eq!(n.n_http, 2);
    // TIME-WAIT ends
    now += 3_000 * MS;
    n.poll(now);
    assert!(n.tcp.conns.iter().all(|c| c.state == ngfxe_ipnet::tcp::State::Closed));
}

#[test]
fn a_lost_ack_is_sent_again_and_a_snapshot_goes_on() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    n.input(0, &tcp(80, 2000, 5000, 0, flag::SYN, &[]));
    let iss = drain(&mut n)[0].0;
    n.input(
        MS,
        &tcp(80, 2000, 5001, iss + 1, flag::ACK, b"GET /about HTTP/1.0\r\n\r\n"),
    );
    let first = drain(&mut n);
    assert!(!first.is_empty() && first[0].3.starts_with(b"HTTP/1.1 200 OK"));
    // the handset acknowledges nothing: the timeout sends the first segment again
    let mut twin = roundtrip(&mut n);
    let due = n.next_due().expect("a retransmission timer runs");
    assert_eq!(due, twin.next_due().unwrap());
    n.poll(due);
    twin.poll(due);
    let again = drain(&mut n);
    assert_eq!(
        again,
        drain(&mut twin),
        "the restored network sends what the original sends"
    );
    assert_eq!(again[0].0, first[0].0, "from the first unacknowledged octet");
    assert_eq!(n.tcp.n_rto, 1);
}

/// What a scripted fetch saw: each segment as (seq, octets counting a FIN, tick it went), and the ticks the handset's
/// ACKs went.
struct Seen {
    segs: Vec<(u32, u32, u64)>,
    acks: Vec<u64>,
    fin: bool,
}

/// Fetches a page of 4,000 octets (three segments) from the site on `sport` at `at`, in 10 ms steps up to `until`: the
/// handset answers the SYN-ACK `handshake` later with the request, then acknowledges in order what has come `rtt`
/// after each segment. The first segment `lose` picks (by its flags) is lost on its way.
fn slow_fetch(
    n: &mut Network,
    sport: u16,
    (at, until): (u64, u64),
    (handshake, rtt): (u64, u64),
    lose: impl Fn(u8) -> bool,
) -> Seen {
    let request = b"GET /t/s/4000 HTTP/1.0\r\n\r\n";
    n.input(at, &tcp(80, sport, 7000, 0, flag::SYN, &[]));
    let s = drain(n);
    assert_eq!(s.len(), 1, "{s:?}");
    assert_eq!(s[0].2, flag::SYN | flag::ACK);
    let mut next = s[0].0 + 1;
    let mut now = at + handshake;
    n.input(now, &tcp(80, sport, 7001, next, flag::ACK | flag::PSH, request));
    let mut seen = Seen {
        segs: Vec::new(),
        acks: Vec::new(),
        fin: false,
    };
    let mut lost = false;
    let mut due: Vec<(u64, u32)> = Vec::new();
    while now < until {
        for (seq, _, fl, data) in drain(n) {
            let len = data.len() as u32 + u32::from(fl & flag::FIN != 0);
            seen.segs.push((seq, len, now));
            if !lost && lose(fl) {
                lost = true;
                continue;
            }
            if seq == next {
                next = next.wrapping_add(len);
                seen.fin |= fl & flag::FIN != 0;
            }
            due.push((now + rtt, next));
        }
        now += 10 * MS;
        while let Some(&(t, ack)) = due.first()
            && t <= now
        {
            due.remove(0);
            seen.acks.push(now);
            let ack_seg = tcp(80, sport, 7001 + request.len() as u32, ack, flag::ACK, &[]);
            n.input(now, &ack_seg);
        }
        n.poll(now);
    }
    seen
}

/// A page whose every segment is acknowledged 3.2 s after it went, after a handshake of 1.2 s (a 6220 in LLE mode on
/// a page as served: a segment queued in SNDCP behind another, its ACK waiting for an uplink TBF \[C:run\]). The
/// handshake's round trip (RFC 6298 §2.2: 1.2 s + 4 × 0.6 s = 3.6 s) or the floor sets the first timeout, so nothing
/// goes twice; a fixed initial 3 s timed out before the first ACK and sent the page's start again.
#[test]
fn a_page_over_a_slow_round_trip_goes_once() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let seen = slow_fetch(
        &mut n,
        2001,
        (1_000 * MS, 30_000 * MS),
        (1_200 * MS, 3_200 * MS),
        |_| false,
    );
    assert!(seen.fin, "the page came whole: {:?}", seen.segs);
    assert_eq!(seen.segs.len(), 3, "{:?}", seen.segs);
    let mut seqs: Vec<u32> = seen.segs.iter().map(|s| s.0).collect();
    seqs.sort_unstable();
    seqs.dedup();
    assert_eq!(seqs.len(), seen.segs.len(), "a segment went twice: {:?}", seen.segs);
    assert_eq!(n.tcp.n_rto, 0);
}

/// The 6220 04.08 in LLE mode as measured: its handshakes come back in 0.5 to 1.0 s and the first data segment's ACK
/// 3.06 to 3.29 s after it went \[C:run\]. A handshake of 0.5 s and every segment acknowledged 3.3 s after it went: the
/// first timeout is the initial 4 s, so nothing goes twice; a floor of 3 s sent the page's start again just before
/// its ACK.
#[test]
fn a_page_acknowledged_after_3_3_s_goes_once() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let seen = slow_fetch(&mut n, 2005, (1_000 * MS, 30_000 * MS), (500 * MS, 3_300 * MS), |_| {
        false
    });
    assert!(seen.fin, "the page came whole: {:?}", seen.segs);
    let mut seqs: Vec<u32> = seen.segs.iter().map(|s| s.0).collect();
    seqs.sort_unstable();
    seqs.dedup();
    assert_eq!(seqs.len(), seen.segs.len(), "a segment went twice: {:?}", seen.segs);
    assert_eq!(n.tcp.n_rto, 0);
}

/// A short handshake (0.3 s) does not shorten the first timeout below the initial value, the timeout's floor, so a
/// page whose segments are acknowledged 2.5 s after they went still goes once. The handshake's 0.9 s, raised to a
/// floor of 2 s, sent the page's start again on the 6220 04.08 with the stand-in, which a fixed initial 3 s never did
/// \[C:run\].
#[test]
fn a_short_handshake_keeps_the_initial_timeout() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let seen = slow_fetch(&mut n, 2004, (1_000 * MS, 30_000 * MS), (300 * MS, 2_500 * MS), |_| {
        false
    });
    assert!(seen.fin, "the page came whole: {:?}", seen.segs);
    let mut seqs: Vec<u32> = seen.segs.iter().map(|s| s.0).collect();
    seqs.sort_unstable();
    seqs.dedup();
    assert_eq!(seqs.len(), seen.segs.len(), "a segment went twice: {:?}", seen.segs);
    assert_eq!(n.tcp.n_rto, 0);
}

/// A segment sent again after a timeout is not timed (Karn's rule, RFC 6298 §3): the original's ACK coming just after
/// the second copy went leaves the handshake's round trip (1 s) the estimate, not the 20 ms between them.
#[test]
fn a_segment_sent_again_is_not_timed() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    n.input(1_000 * MS, &tcp(80, 2002, 7000, 0, flag::SYN, &[]));
    let iss = drain(&mut n)[0].0;
    n.input(
        2_000 * MS,
        &tcp(
            80,
            2002,
            7001,
            iss + 1,
            flag::ACK | flag::PSH,
            b"GET /about HTTP/1.0\r\n\r\n",
        ),
    );
    let first = drain(&mut n);
    let c = n.tcp.conns.iter().find(|c| c.rport == 2002).unwrap();
    assert_eq!(
        (c.srtt, c.rttvar, c.rto),
        (1_000 * MS, 500 * MS, 4_000 * MS),
        "the handshake's sample, its 3 s raised to the floor"
    );
    let due = n.next_due().unwrap();
    n.poll(due);
    let again = drain(&mut n);
    assert_eq!(again[0].0, first[0].0, "the timeout sends the first segment again");
    let end = first[0].0 + first[0].3.len() as u32;
    n.input(due + 20 * MS, &tcp(80, 2002, 7024, end, flag::ACK, &[]));
    let c = n.tcp.conns.iter().find(|c| c.rport == 2002).unwrap();
    assert_eq!(c.srtt, 1_000 * MS, "no sample of the segment sent twice");
}

/// A page's last segment lost after the ACK of those before it: that ACK leaves data outstanding and nothing new to
/// send, and restarts the retransmission timer (RFC 6298 §5.3), so the segment goes again one timeout later. The timer
/// stopped at any ACK, and the page waited for the handset.
#[test]
fn a_segment_lost_after_a_partial_ack_goes_again_in_time() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let seen = slow_fetch(&mut n, 2003, (1_000 * MS, 20_000 * MS), (100 * MS, 100 * MS), |fl| {
        fl & flag::FIN != 0
    });
    assert!(seen.fin, "the page came whole: {:?}", seen.segs);
    let again = *seen.segs.last().unwrap();
    let first = seen.segs.iter().find(|s| s.0 == again.0).unwrap();
    assert!(first.2 < again.2, "the lost segment went twice: {:?}", seen.segs);
    let partial = seen.acks.iter().copied().filter(|&a| a < again.2).max().unwrap();
    assert_eq!(
        again.2 - partial,
        ngfxe_ipnet::tcp::RTO_MIN_MS * MS,
        "one timeout after the partial ACK"
    );
    assert_eq!(n.tcp.n_rto, 1);
}

#[test]
fn what_nobody_serves_is_refused() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    n.input(0, &tcp(23, 3000, 1, 0, flag::SYN, &[]));
    let r = drain(&mut n);
    assert_eq!(
        (r[0].1, r[0].2),
        (2, flag::RST | flag::ACK),
        "a reset for a port nobody listens on"
    );
    // a packet for the internet: ICMP network unreachable
    let e = Ends {
        src: PHONE,
        dst: [192, 0, 2, 1],
        src_port: 1025,
        dst_port: 53,
    };
    n.input(0, &wire::udp_packet(&e, 1, b"x"));
    let p = n.pop().unwrap();
    let ip = wire::parse_ipv4(&p).unwrap();
    assert_eq!((ip.proto, ip.payload[0], ip.payload[1]), (wire::PROTO_ICMP, 3, 0));
    assert_eq!(n.n_unreach, 1);
    // a segment of no connection
    n.input(0, &tcp(80, 4000, 9, 77, flag::ACK, b"late"));
    let r = drain(&mut n);
    assert_eq!((r[0].0, r[0].2), (77, flag::RST));
}

/// The gateway's state in `net.ip` (a WSP session's headers, a segmented Result in flight, the cookie jar) saved and
/// loaded: the twin goes on the same.
#[test]
fn the_gateways_state_is_saved_and_loaded() {
    use ngfxe_ipnet::wire::udp_packet;
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let e = Ends {
        src: PHONE,
        dst: GATEWAY,
        src_port: 49152,
        dst_port: 9201,
    };
    // Connect (Client-SDU-Size 3000, an Accept header), then a Get of a page long enough to be segmented
    let connect = [
        0x0Au8, 0x00, 0x01, 0x12, 0x01, 0x10, 0x04, 0x02, 0x03, 0x80, 0x97, 0x38, 0x80, 0x94,
    ];
    n.input(0, &udp_packet(&e, 1, &connect));
    let uri = b"http://home.operator/t/s/4321";
    let mut get = vec![0x0A, 0x00, 0x02, 0x12, 0x40, uri.len() as u8];
    get.extend_from_slice(uri);
    n.input(10 * MS, &udp_packet(&e, 2, &get));
    // the sample's story sets a cookie in the jar
    let story = b"http://sample.operator/story";
    let mut get2 = vec![0x0A, 0x00, 0x03, 0x12, 0x40, story.len() as u8];
    get2.extend_from_slice(story);
    n.input(20 * MS, &udp_packet(&e, 3, &get2));
    assert_eq!(n.jar.cookies.len(), 1);
    assert!(n.wap.trans.iter().any(|t| t.segs > 1), "a segmented Result on its way");
    assert!(
        n.wap
            .sessions
            .iter()
            .any(|s| s.active && s.client_sdu == 3000 && !s.headers.is_empty())
    );
    let mut twin = roundtrip(&mut n);
    assert_eq!(twin, n);
    // both go on the same: the timers send the group's last packet again
    let due = n.next_due().unwrap();
    n.poll(due);
    twin.poll(due);
    assert_eq!(twin, n);
}
