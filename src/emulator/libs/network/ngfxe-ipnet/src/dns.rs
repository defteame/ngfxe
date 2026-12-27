// SPDX-License-Identifier: MPL-2.0

//! The operator's DNS server (RFC 1035), at the address the GGSN gives in the PCO. It answers the operator's names
//! ([`ZONE`]) authoritatively and any other with "no such name". With the internet port on ([`crate::inet`]), a
//! [`Lookup::NoSuchName`] is looked up on the host instead, and a name that exists there resolves to the gateway. The
//! messages are [`ngfxe_tcpip::dns`]'s.

use alloc::vec::Vec;

pub use ngfxe_tcpip::dns::{Bad, Lookup, NAME_MAX, Query, TTL_S, answer, error, parse_query, server_failure};

/// The operator's names \[S\], all at the gateway `10.64.0.1` ([`crate::GATEWAY`]): web site, HTTP proxy and DNS.
pub const ZONE: &[(&str, [u8; 4])] = &[
    ("home.operator", crate::GATEWAY),
    ("wap.operator", crate::GATEWAY),
    ("gateway.operator", crate::GATEWAY),
    ("operator", crate::GATEWAY),
    // the sample of the web, served through the gateway's content rules
    (crate::sample::HOST, crate::GATEWAY),
    // the MMSC, as the MMS settings name it
    (crate::mms::HOST, crate::GATEWAY),
    // applications offered over the air (`crate::apps`)
    (crate::apps::HOST, crate::GATEWAY),
    // the mail service (`crate::mail`)
    (crate::mail::HOST, crate::GATEWAY),
    // the Sync service (`crate::sync`)
    (crate::sync::HOST, crate::GATEWAY),
    // the picture server (`crate::pictures`)
    (crate::pictures::HOST, crate::GATEWAY),
];

/// The tick until which an answer given at `now` holds: [`TTL_S`] later, at `ticks_ms` ticks per millisecond.
#[must_use]
pub(crate) const fn until(now: u64, ticks_ms: u64) -> u64 {
    now + TTL_S as u64 * 1000 * ticks_ms
}

/// A cached answer for a name: whether it exists (internet port) or its address (relay).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Kept<T> {
    /// The name, lower case.
    pub name: Vec<u8>,
    /// What it resolved to.
    pub value: T,
    /// Valid until this tick.
    pub until: u64,
}

/// The cached answer for `name` (any case), if still valid at `now`.
#[must_use]
pub(crate) fn kept<T: Copy>(cache: &[Kept<T>], name: &[u8], now: u64) -> Option<T> {
    cache
        .iter()
        .find(|k| k.until > now && k.name.eq_ignore_ascii_case(name))
        .map(|k| k.value)
}

/// Caches `value` for `name` until `until`, replacing any answer for the name (any case) and evicting the oldest when
/// `max` are cached. The name is stored lower case, at most [`NAME_MAX`] octets.
pub(crate) fn keep<T>(cache: &mut Vec<Kept<T>>, name: &[u8], value: T, until: u64, max: usize) {
    cache.retain(|k| !k.name.eq_ignore_ascii_case(name));
    if cache.len() >= max {
        cache.remove(0);
    }
    cache.push(Kept {
        name: name[..name.len().min(NAME_MAX)].to_ascii_lowercase(),
        value,
        until,
    });
}

/// Resolves `name` (dotted, any case, a trailing dot allowed) in the operator's zone.
#[must_use]
pub fn lookup(name: &[u8]) -> Lookup {
    let name = name.strip_suffix(b".").unwrap_or(name);
    ZONE.iter()
        .find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name))
        .map_or(Lookup::NoSuchName, |&(_, a)| Lookup::Found(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The handset's query for "a": id 0, RD, one question, A IN.
    const Q_A: [u8; 19] = [0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, b'a', 0, 0, 1, 0, 1];

    #[test]
    fn a_name_not_the_operators_is_no_such_name() {
        let mut n = [0u8; 64];
        let q = parse_query(&Q_A, &mut n).unwrap().unwrap();
        assert_eq!((q.id, q.rd, q.qtype, q.qclass), (0, true, 1, 1));
        assert_eq!(&n[..q.name_len], b"a");
        let r = answer(&q, lookup(&n[..q.name_len]));
        assert_eq!(&r[..12], &[0, 0, 0x85, 0x83, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&r[12..], &Q_A[12..]);
    }

    #[test]
    fn the_operators_name_is_answered() {
        let mut m = alloc::vec![0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        m.extend_from_slice(b"\x04HOME\x08operator\x00\x00\x01\x00\x01");
        let mut n = [0u8; 64];
        let q = parse_query(&m, &mut n).unwrap().unwrap();
        assert_eq!(lookup(&n[..q.name_len]), Lookup::Found([10, 64, 0, 1]));
        let r = answer(&q, lookup(&n[..q.name_len]));
        assert_eq!(&r[..12], &[0x12, 0x34, 0x85, 0x80, 0, 1, 0, 1, 0, 0, 0, 0]);
        assert_eq!(
            &r[r.len() - 16..],
            &[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 1, 0x2C, 0, 4, 10, 64, 0, 1]
        );
        // AAAA for a name that exists: no record, no error
        let len = m.len();
        m[len - 3] = 28;
        let q = parse_query(&m, &mut n).unwrap().unwrap();
        let r = answer(&q, lookup(&n[..q.name_len]));
        assert_eq!(&r[2..8], &[0x85, 0x80, 0, 1, 0, 0]);
    }

    #[test]
    fn a_bad_query_is_refused() {
        let mut n = [0u8; 64];
        let mut two = Q_A;
        two[5] = 2;
        assert_eq!(parse_query(&two, &mut n), Some(Err((0, Bad::Format))));
        let mut st = Q_A;
        st[2] = 0x10; // opcode 2
        assert_eq!(parse_query(&st, &mut n), Some(Err((0, Bad::NotImplemented))));
        assert_eq!(parse_query(&Q_A[..10], &mut n), None);
        assert_eq!(
            parse_query(&Q_A[..15], &mut n),
            Some(Err((0, Bad::Format))),
            "cut in the question"
        );
        assert_eq!(error(7, Bad::Format), [0, 7, 0x80, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let q = parse_query(&Q_A, &mut n).unwrap().unwrap();
        assert_eq!(&server_failure(&q)[..12], &[0, 0, 0x81, 0x82, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&server_failure(&q)[12..], &Q_A[12..]);
        assert_eq!(lookup(b"home.operator."), Lookup::Found(crate::GATEWAY));
    }

    #[test]
    fn an_answer_is_kept_until_its_time_and_replaced_by_name() {
        let mut c: Vec<Kept<bool>> = Vec::new();
        keep(&mut c, b"A.test", true, 10, 2);
        keep(&mut c, b"b.test", false, 10, 2);
        assert_eq!((kept(&c, b"a.TEST", 9), kept(&c, b"a.test", 10)), (Some(true), None));
        keep(&mut c, b"a.test", false, 20, 2);
        assert_eq!(
            c.iter().map(|k| &k.name[..]).collect::<Vec<_>>(),
            [&b"b.test"[..], b"a.test"]
        );
        keep(&mut c, b"c.test", true, 20, 2);
        assert_eq!(
            c.iter().map(|k| &k.name[..]).collect::<Vec<_>>(),
            [&b"a.test"[..], b"c.test"],
            "the oldest goes"
        );
        assert_eq!(until(5, 26_000), 5 + 300 * 1000 * 26_000);
    }

    /// Each host the gateway routes a service by is in the zone, at the gateway's address.
    #[test]
    fn every_service_host_resolves_to_the_gateway() {
        for host in [crate::sample::HOST, crate::mms::HOST, crate::apps::HOST] {
            assert_eq!(lookup(host.as_bytes()), Lookup::Found(crate::GATEWAY), "{host}");
        }
    }
}
