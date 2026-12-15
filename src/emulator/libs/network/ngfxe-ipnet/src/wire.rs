// SPDX-License-Identifier: MPL-2.0

//! Wire formats of the operator's network: IPv4 (RFC 791), ICMP echo (RFC 792), UDP (RFC 768) and TCP (RFC 9293),
//! with the internet checksum (RFC 1071). Stateless.
//!
//! IPv4 options are skipped. A packet over [`MTU`] goes to a handset in fragments ([`fragments`]); a handset's own
//! fragments are refused, as the network does not join them (the handsets send 20-octet headers, DF clear, no fragments
//! \[C\]).

use alloc::vec::Vec;

/// IP protocol number of ICMP.
pub const PROTO_ICMP: u8 = 1;
/// … of TCP.
pub const PROTO_TCP: u8 = 6;
/// … of UDP.
pub const PROTO_UDP: u8 = 17;

/// IPv4 header length as written (no options).
pub const IPV4_HDR: usize = 20;
/// UDP header length.
pub const UDP_HDR: usize = 8;
/// TCP header length without options.
pub const TCP_HDR: usize = 20;
/// TTL of the network's packets \[S\].
pub const TTL: u8 = 64;
/// The largest packet the network sends whole, octets \[S\]: the usual 1,500, under the 1,520-octet N-PDU over which
/// `ngfxe-vnet`'s SNDCP drops a packet.
pub const MTU: usize = 1_500;
/// The most a UDP datagram carries, in octets: IPv4's 65,535 less the two headers.
pub const UDP_DATA_MAX: usize = 65_535 - IPV4_HDR - UDP_HDR;

/// The one's-complement sum of `p` (RFC 1071), folded, starting from `acc`.
#[must_use]
pub fn sum(p: &[u8], mut acc: u32) -> u32 {
    let mut i = 0usize;
    while i + 1 < p.len() {
        acc += u32::from(u16::from_be_bytes([p[i], p[i + 1]]));
        i += 2;
    }
    if i < p.len() {
        acc += u32::from(p[i]) << 8;
    }
    while acc > 0xFFFF {
        acc = (acc & 0xFFFF) + (acc >> 16);
    }
    acc
}

/// The internet checksum of `p` from running sum `acc`: the complement of the folded sum.
#[must_use]
pub fn checksum(p: &[u8], acc: u32) -> u16 {
    !(sum(p, acc) as u16)
}

/// The TCP/UDP pseudo-header's sum (RFC 9293 §3.1, RFC 768).
#[must_use]
pub fn pseudo(src: [u8; 4], dst: [u8; 4], proto: u8, len: usize) -> u32 {
    let mut a = sum(&src, 0);
    a = sum(&dst, a);
    a += u32::from(proto);
    a += len as u32;
    a
}

/// An IPv4 packet as read.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ipv4<'a> {
    /// Source address.
    pub src: [u8; 4],
    /// Destination address.
    pub dst: [u8; 4],
    /// Protocol.
    pub proto: u8,
    /// Identification.
    pub id: u16,
    /// TTL.
    pub ttl: u8,
    /// The payload, up to the packet's total length (not the buffer's).
    pub payload: &'a [u8],
}

/// Why an IPv4 packet was not taken.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Refused {
    /// Shorter than its header or its total length, or not version 4.
    Malformed,
    /// Wrong header checksum.
    Checksum,
    /// A fragment.
    Fragment,
}

/// Reads an IPv4 packet, checking the version, header length, checksum and total length.
///
/// # Errors
///
/// [`Refused`] says why.
pub fn parse_ipv4(p: &[u8]) -> Result<Ipv4<'_>, Refused> {
    if p.len() < IPV4_HDR || p[0] >> 4 != 4 {
        return Err(Refused::Malformed);
    }
    let ihl = usize::from(p[0] & 0x0F) * 4;
    let total = usize::from(u16::from_be_bytes([p[2], p[3]]));
    if ihl < IPV4_HDR || total < ihl || total > p.len() {
        return Err(Refused::Malformed);
    }
    if checksum(&p[..ihl], 0) != 0 {
        return Err(Refused::Checksum);
    }
    let frag = u16::from_be_bytes([p[6], p[7]]);
    if frag & 0x3FFF != 0 {
        return Err(Refused::Fragment); // MF set or an offset
    }
    Ok(Ipv4 {
        src: [p[12], p[13], p[14], p[15]],
        dst: [p[16], p[17], p[18], p[19]],
        proto: p[9],
        id: u16::from_be_bytes([p[4], p[5]]),
        ttl: p[8],
        payload: &p[ihl..total],
    })
}

/// Writes an IPv4 header for a payload of `len` octets into `out[..20]`: no options, DF clear, TTL [`TTL`].
pub fn write_ipv4(out: &mut [u8], src: [u8; 4], dst: [u8; 4], proto: u8, id: u16, len: usize) {
    let total = (IPV4_HDR + len) as u16;
    out[..IPV4_HDR].copy_from_slice(&[
        0x45,
        0x00,
        (total >> 8) as u8,
        total as u8,
        (id >> 8) as u8,
        id as u8,
        0x00,
        0x00,
        TTL,
        proto,
        0,
        0,
        src[0],
        src[1],
        src[2],
        src[3],
        dst[0],
        dst[1],
        dst[2],
        dst[3],
    ]);
    let c = checksum(&out[..IPV4_HDR], 0);
    out[10..12].copy_from_slice(&c.to_be_bytes());
}

/// `packet`, written by this network (no options), as it goes out: whole when it fits `mtu` octets, else in fragments
/// (RFC 791 §3.2: the header copied, MF on all but the last, offsets in units of 8 octets).
#[must_use]
pub fn fragments(packet: Vec<u8>, mtu: usize) -> Vec<Vec<u8>> {
    if packet.len() <= mtu {
        return alloc::vec![packet];
    }
    let (header, data) = packet.split_at(IPV4_HDR);
    let step = (mtu.saturating_sub(IPV4_HDR) & !7).max(8);
    data.chunks(step)
        .enumerate()
        .map(|(k, part)| {
            let at = k * step;
            let more = if at + part.len() < data.len() { 0x2000 } else { 0 };
            let mut p = header.to_vec();
            p[2..4].copy_from_slice(&((IPV4_HDR + part.len()) as u16).to_be_bytes());
            p[6..8].copy_from_slice(&(more | (at / 8) as u16).to_be_bytes());
            p[10..12].fill(0);
            let c = checksum(&p, 0);
            p[10..12].copy_from_slice(&c.to_be_bytes());
            p.extend_from_slice(part);
            p
        })
        .collect()
}

/// A UDP datagram as read.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Udp<'a> {
    /// Source port.
    pub src_port: u16,
    /// Destination port.
    pub dst_port: u16,
    /// The data.
    pub data: &'a [u8],
}

/// Reads the UDP datagram in `ip`, checking its checksum if it has one.
#[must_use]
pub fn parse_udp<'a>(ip: &Ipv4<'a>) -> Option<Udp<'a>> {
    let p = ip.payload;
    if p.len() < UDP_HDR {
        return None;
    }
    let len = usize::from(u16::from_be_bytes([p[4], p[5]]));
    if len < UDP_HDR || len > p.len() {
        return None;
    }
    let c = u16::from_be_bytes([p[6], p[7]]);
    if c != 0 && checksum(&p[..len], pseudo(ip.src, ip.dst, PROTO_UDP, len)) != 0 {
        return None;
    }
    Some(Udp {
        src_port: u16::from_be_bytes([p[0], p[1]]),
        dst_port: u16::from_be_bytes([p[2], p[3]]),
        data: &p[UDP_HDR..len],
    })
}

/// TCP's flags.
pub mod flag {
    /// FIN.
    pub const FIN: u8 = 0x01;
    /// SYN.
    pub const SYN: u8 = 0x02;
    /// RST.
    pub const RST: u8 = 0x04;
    /// PSH.
    pub const PSH: u8 = 0x08;
    /// ACK.
    pub const ACK: u8 = 0x10;
}

/// A TCP segment as read.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Tcp<'a> {
    /// Source port.
    pub src_port: u16,
    /// Destination port.
    pub dst_port: u16,
    /// Sequence number.
    pub seq: u32,
    /// Acknowledgement number.
    pub ack: u32,
    /// Flags (the low six bits of octet 13).
    pub flags: u8,
    /// Window.
    pub window: u16,
    /// The MSS option, if any.
    pub mss: Option<u16>,
    /// The data.
    pub data: &'a [u8],
}

/// Reads the TCP segment in `ip`, checking its checksum; of the options only MSS is read.
#[must_use]
pub fn parse_tcp<'a>(ip: &Ipv4<'a>) -> Option<Tcp<'a>> {
    let p = ip.payload;
    if p.len() < TCP_HDR {
        return None;
    }
    let off = usize::from(p[12] >> 4) * 4;
    if off < TCP_HDR || off > p.len() {
        return None;
    }
    if checksum(p, pseudo(ip.src, ip.dst, PROTO_TCP, p.len())) != 0 {
        return None;
    }
    let mut mss = None;
    let mut k = TCP_HDR;
    while k < off {
        match p[k] {
            0 => break,
            1 => k += 1,
            kind => {
                let Some(&l) = p.get(k + 1) else { break };
                let l = usize::from(l);
                if l < 2 || k + l > off {
                    break;
                }
                if kind == 2 && l == 4 {
                    mss = Some(u16::from_be_bytes([p[k + 2], p[k + 3]]));
                }
                k += l;
            }
        }
    }
    Some(Tcp {
        src_port: u16::from_be_bytes([p[0], p[1]]),
        dst_port: u16::from_be_bytes([p[2], p[3]]),
        seq: u32::from_be_bytes([p[4], p[5], p[6], p[7]]),
        ack: u32::from_be_bytes([p[8], p[9], p[10], p[11]]),
        flags: p[13] & 0x3F,
        window: u16::from_be_bytes([p[14], p[15]]),
        mss,
        data: &p[off..],
    })
}

/// Addresses and ports of a segment or datagram the network sends.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ends {
    /// The network's address.
    pub src: [u8; 4],
    /// The handset's.
    pub dst: [u8; 4],
    /// The network's port.
    pub src_port: u16,
    /// The handset's.
    pub dst_port: u16,
}

/// The TCP header fields the network sets.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SegHead {
    /// Sequence number.
    pub seq: u32,
    /// Acknowledgement number.
    pub ack: u32,
    /// Flags.
    pub flags: u8,
    /// Window.
    pub window: u16,
    /// The MSS option, if any.
    pub mss: Option<u16>,
}

/// An IPv4 packet carrying one TCP segment with header `h` and `data`.
#[must_use]
pub fn tcp_packet(e: &Ends, id: u16, h: SegHead, data: &[u8]) -> Vec<u8> {
    let SegHead {
        seq,
        ack,
        flags,
        window,
        mss,
    } = h;
    let opt = if mss.is_some() { 4 } else { 0 };
    let tl = TCP_HDR + opt + data.len();
    let mut p = alloc::vec![0u8; IPV4_HDR + tl];
    write_ipv4(&mut p, e.src, e.dst, PROTO_TCP, id, tl);
    let t = &mut p[IPV4_HDR..];
    t[0..2].copy_from_slice(&e.src_port.to_be_bytes());
    t[2..4].copy_from_slice(&e.dst_port.to_be_bytes());
    t[4..8].copy_from_slice(&seq.to_be_bytes());
    t[8..12].copy_from_slice(&ack.to_be_bytes());
    t[12] = (((TCP_HDR + opt) / 4) as u8) << 4;
    t[13] = flags;
    t[14..16].copy_from_slice(&window.to_be_bytes());
    if let Some(m) = mss {
        t[20..24].copy_from_slice(&[2, 4, (m >> 8) as u8, m as u8]);
    }
    t[TCP_HDR + opt..].copy_from_slice(data);
    let c = checksum(t, pseudo(e.src, e.dst, PROTO_TCP, tl));
    t[16..18].copy_from_slice(&c.to_be_bytes());
    p
}

/// An IPv4 packet carrying one UDP datagram.
#[must_use]
pub fn udp_packet(e: &Ends, id: u16, data: &[u8]) -> Vec<u8> {
    let ul = UDP_HDR + data.len();
    let mut p = alloc::vec![0u8; IPV4_HDR + ul];
    write_ipv4(&mut p, e.src, e.dst, PROTO_UDP, id, ul);
    let u = &mut p[IPV4_HDR..];
    u[0..2].copy_from_slice(&e.src_port.to_be_bytes());
    u[2..4].copy_from_slice(&e.dst_port.to_be_bytes());
    u[4..6].copy_from_slice(&(ul as u16).to_be_bytes());
    u[UDP_HDR..].copy_from_slice(data);
    let mut c = checksum(u, pseudo(e.src, e.dst, PROTO_UDP, ul));
    if c == 0 {
        c = 0xFFFF; // RFC 768: a computed zero is sent as all ones
    }
    u[6..8].copy_from_slice(&c.to_be_bytes());
    p
}

/// The reply to an ICMP echo request in `ip` (RFC 792: type 0, identifier, sequence and data echoed); `None` if it is
/// not a well-formed echo request.
#[must_use]
pub fn icmp_echo_reply(ip: &Ipv4<'_>, id: u16) -> Option<Vec<u8>> {
    let q = ip.payload;
    if q.len() < 8 || q[0] != 8 || q[1] != 0 || checksum(q, 0) != 0 {
        return None;
    }
    let mut p = alloc::vec![0u8; IPV4_HDR + q.len()];
    write_ipv4(&mut p, ip.dst, ip.src, PROTO_ICMP, id, q.len());
    let r = &mut p[IPV4_HDR..];
    r.copy_from_slice(q);
    r[0] = 0;
    r[2] = 0;
    r[3] = 0;
    let c = checksum(r, 0);
    r[2..4].copy_from_slice(&c.to_be_bytes());
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RH-20 04.08's first packet to the network: a DNS query for "a" from 10.64.1.5:1025.
    pub(crate) const QUERY: [u8; 47] = [
        0x45, 0x00, 0x00, 0x2F, 0x00, 0x00, 0x00, 0x00, 0xFE, 0x11, 0xA7, 0x38, 0x0A, 0x40, 0x01, 0x05, 0x0A, 0x40,
        0x00, 0x01, 0x04, 0x01, 0x00, 0x35, 0x00, 0x1B, 0xE1, 0x9A, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x61, 0x00, 0x00, 0x01, 0x00, 0x01,
    ];

    #[test]
    fn the_handsets_packet_reads() {
        let ip = parse_ipv4(&QUERY).unwrap();
        assert_eq!(
            (ip.src, ip.dst, ip.proto, ip.ttl),
            ([10, 64, 1, 5], [10, 64, 0, 1], PROTO_UDP, 0xFE)
        );
        let u = parse_udp(&ip).unwrap();
        assert_eq!((u.src_port, u.dst_port, u.data.len()), (1025, 53, 19));
        let mut bad = QUERY;
        bad[11] ^= 1;
        assert_eq!(parse_ipv4(&bad), Err(Refused::Checksum));
        let mut frag = QUERY;
        frag[6] = 0x20; // MF
        let c = checksum(
            &{
                let mut h = frag;
                h[10] = 0;
                h[11] = 0;
                h
            }[..20],
            0,
        );
        frag[10..12].copy_from_slice(&c.to_be_bytes());
        assert_eq!(parse_ipv4(&frag), Err(Refused::Fragment));
        let mut udp = QUERY;
        udp[46] ^= 1;
        assert!(parse_udp(&parse_ipv4(&udp).unwrap()).is_none(), "the UDP checksum");
    }

    #[test]
    fn what_this_network_writes_reads_back() {
        let e = Ends {
            src: [10, 64, 0, 1],
            dst: [10, 64, 1, 5],
            src_port: 80,
            dst_port: 1026,
        };
        let h = SegHead {
            seq: 1000,
            ack: 2000,
            flags: flag::SYN | flag::ACK,
            window: 4096,
            mss: Some(1400),
        };
        let p = tcp_packet(&e, 7, h, b"hi");
        let ip = parse_ipv4(&p).unwrap();
        let t = parse_tcp(&ip).unwrap();
        assert_eq!((t.src_port, t.dst_port, t.seq, t.ack), (80, 1026, 1000, 2000));
        assert_eq!(
            (t.flags, t.window, t.mss, t.data),
            (flag::SYN | flag::ACK, 4096, Some(1400), &b"hi"[..])
        );
        let d = udp_packet(&e, 8, b"answer");
        let u = parse_udp(&parse_ipv4(&d).unwrap()).unwrap();
        assert_eq!(u.data, b"answer");
    }

    /// A datagram over the MTU goes in fragments that join to the same packet, each with its own length, offset and
    /// checksum; one that fits goes unchanged.
    #[test]
    fn a_long_datagram_goes_in_fragments() {
        let e = Ends {
            src: [10, 64, 0, 1],
            dst: [10, 64, 1, 5],
            src_port: 9201,
            dst_port: 49152,
        };
        let whole = udp_packet(&e, 0x1234, &alloc::vec![7u8; MTU - IPV4_HDR - UDP_HDR]);
        assert_eq!(whole.len(), MTU);
        assert_eq!(fragments(whole.clone(), MTU), [whole]);
        let data: Vec<u8> = (0..4_000u32).map(|k| (k * 7) as u8).collect();
        let long = udp_packet(&e, 0x1234, &data);
        let parts = fragments(long.clone(), MTU);
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [1_500, 1_500, 1_068]);
        let mut joined = long[..IPV4_HDR].to_vec();
        for (k, p) in parts.iter().enumerate() {
            assert_eq!(checksum(&p[..IPV4_HDR], 0), 0, "fragment {k}");
            assert_eq!(usize::from(u16::from_be_bytes([p[2], p[3]])), p.len());
            assert_eq!(p[4..6], [0x12, 0x34], "one identification");
            let f = u16::from_be_bytes([p[6], p[7]]);
            assert_eq!(f & 0x2000 != 0, k < 2, "more fragments follow");
            assert_eq!(usize::from(f & 0x1FFF) * 8, joined.len() - IPV4_HDR, "its offset");
            assert_eq!(parse_ipv4(p), Err(Refused::Fragment));
            joined.extend_from_slice(&p[IPV4_HDR..]);
        }
        assert_eq!(joined, long);
    }

    #[test]
    fn an_echo_is_answered() {
        let mut q = alloc::vec![0u8; 28];
        let body = [8u8, 0, 0, 0, 0x12, 0x34, 0x00, 0x01];
        let c = checksum(&body, 0);
        let mut icmp = body;
        icmp[2..4].copy_from_slice(&c.to_be_bytes());
        write_ipv4(&mut q, [10, 64, 1, 5], [10, 64, 0, 1], PROTO_ICMP, 1, 8);
        q[20..].copy_from_slice(&icmp);
        let r = icmp_echo_reply(&parse_ipv4(&q).unwrap(), 9).unwrap();
        let ip = parse_ipv4(&r).unwrap();
        assert_eq!((ip.src, ip.dst, ip.payload[0]), ([10, 64, 0, 1], [10, 64, 1, 5], 0));
        assert_eq!(checksum(ip.payload, 0), 0);
    }
}
