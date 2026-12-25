// SPDX-License-Identifier: MPL-2.0

//! DNS messages (RFC 1035): a query read, its answer written. Which names exist is the caller's ([`Lookup`]).
//!
//! One question per query (RFC 1035 §4.1.2, as stub resolvers send): another count is a format error, another opcode
//! "not implemented" (§4.1.1).

use alloc::vec::Vec;

/// TTL of the answers, seconds \[S\].
pub const TTL_S: u32 = 300;
/// Longest name (RFC 1035 §2.3.4).
pub const NAME_MAX: usize = 255;

/// A name's resolution.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Lookup {
    /// Its address.
    Found([u8; 4]),
    /// No such name (NXDOMAIN).
    NoSuchName,
}

/// A query as read.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Query<'a> {
    /// The identifier.
    pub id: u16,
    /// Recursion desired.
    pub rd: bool,
    /// The question section: the name as labels, then type and class.
    pub question: &'a [u8],
    /// Length of the dotted name written into the caller's buffer.
    pub name_len: usize,
    /// QTYPE.
    pub qtype: u16,
    /// QCLASS.
    pub qclass: u16,
}

/// Why a query was answered with an error.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Bad {
    /// RCODE 1: not a query this server reads.
    Format,
    /// RCODE 4: an opcode other than QUERY.
    NotImplemented,
}

/// RCODE for a name that does not exist.
const RCODE_NXDOMAIN: u8 = 3;

/// Reads a query, writing the question's dotted name into `name`. `Err` when it gets an error answer (its id known);
/// `None` when it gets no answer (shorter than a header, or a response).
#[must_use]
pub fn parse_query<'a>(m: &'a [u8], name: &mut [u8]) -> Option<Result<Query<'a>, (u16, Bad)>> {
    if m.len() < 12 || m[2] & 0x80 != 0 {
        return None;
    }
    let id = u16::from_be_bytes([m[0], m[1]]);
    if (m[2] >> 3) & 0x0F != 0 {
        return Some(Err((id, Bad::NotImplemented)));
    }
    let qd = u16::from_be_bytes([m[4], m[5]]);
    if qd != 1 {
        return Some(Err((id, Bad::Format)));
    }
    let (mut k, mut o) = (12usize, 0usize);
    loop {
        let Some(&l) = m.get(k) else {
            return Some(Err((id, Bad::Format)));
        };
        k += 1;
        if l == 0 {
            break;
        }
        let l = usize::from(l);
        if l > 63 || k + l > m.len() || o + l + usize::from(o != 0) > name.len() {
            return Some(Err((id, Bad::Format)));
        }
        if o != 0 {
            name[o] = b'.';
            o += 1;
        }
        name[o..o + l].copy_from_slice(&m[k..k + l]);
        o += l;
        k += l;
    }
    if k + 4 > m.len() {
        return Some(Err((id, Bad::Format)));
    }
    Some(Ok(Query {
        id,
        rd: m[2] & 0x01 != 0,
        question: &m[12..k + 4],
        name_len: o,
        qtype: u16::from_be_bytes([m[k], m[k + 1]]),
        qclass: u16::from_be_bytes([m[k + 2], m[k + 3]]),
    }))
}

/// The answer to `q` (RFC 1035 §4.1), the question echoed: for a name found, an A record if A or ANY was asked in
/// class IN, else no record (NOERROR); NXDOMAIN for a name not found. Authoritative, with **recursion available** (RA)
/// set: RH-20 04.08's resolver asks with RD and ignores every answer without RA \[C\].
#[must_use]
pub fn answer(q: &Query<'_>, found: Lookup) -> Vec<u8> {
    let mut r = Vec::with_capacity(12 + q.question.len() + 16);
    let (rcode, an) = match found {
        Lookup::Found(a) if q.qclass == 1 && (q.qtype == 1 || q.qtype == 255) => (0u8, Some(a)),
        Lookup::Found(_) => (0, None),
        Lookup::NoSuchName => (RCODE_NXDOMAIN, None),
    };
    r.extend_from_slice(&q.id.to_be_bytes());
    r.push(0x84 | u8::from(q.rd)); // QR, AA, RD echoed
    r.push(0x80 | rcode); // RA: the handsets' resolver ignores an answer without it [C]
    r.extend_from_slice(&[0, 1, 0, u8::from(an.is_some()), 0, 0, 0, 0]);
    r.extend_from_slice(q.question);
    if let Some(a) = an {
        r.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1]);
        r.extend_from_slice(&TTL_S.to_be_bytes());
        r.extend_from_slice(&[0, 4, a[0], a[1], a[2], a[3]]);
    }
    r
}

/// A server failure (RCODE 2) for `q`, question echoed and RA set: for a name the host could not resolve.
#[must_use]
pub fn server_failure(q: &Query<'_>) -> Vec<u8> {
    let mut r = Vec::with_capacity(12 + q.question.len());
    r.extend_from_slice(&q.id.to_be_bytes());
    r.push(0x80 | u8::from(q.rd));
    r.push(0x80 | 2);
    r.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]);
    r.extend_from_slice(q.question);
    r
}

/// The error answer for a query with identifier `id`.
#[must_use]
pub fn error(id: u16, bad: Bad) -> [u8; 12] {
    let rcode = match bad {
        Bad::Format => 1,
        Bad::NotImplemented => 4,
    };
    let [a, b] = id.to_be_bytes();
    [a, b, 0x80, rcode, 0, 0, 0, 0, 0, 0, 0, 0]
}
