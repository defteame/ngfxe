// SPDX-License-Identifier: MPL-2.0

//! The service discovery protocol (Bluetooth Core Specification 1.1, part E \[R\]): what a device's records say its
//! services are and where they answer, read from the phone and shown to it.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// A UUID, whole.
pub type Uuid = [u8; 16];

/// The base UUID the short ones stand in (part E, 2.5.1).
const BASE: Uuid = [
    0, 0, 0, 0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB,
];

/// The short UUID `x`, whole.
#[must_use]
pub const fn short(x: u16) -> Uuid {
    let mut u = BASE;
    [u[2], u[3]] = x.to_be_bytes();
    u
}

/// `u` as it is written: a short one as `0x1105`, any other whole.
#[must_use]
pub fn text(u: &Uuid) -> String {
    let x = u16::from_be_bytes([u[2], u[3]]);
    if *u == short(x) {
        return format!("{x:#06x}");
    }
    let mut s = String::new();
    for (i, b) in u.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// The UUIDs this module knows (Bluetooth Assigned Numbers).
pub mod uuid {
    /// RFCOMM, the protocol.
    pub const RFCOMM: u16 = 0x0003;
    /// OBEX, the protocol.
    pub const OBEX: u16 = 0x0008;
    /// L2CAP, the protocol.
    pub const L2CAP: u16 = 0x0100;
    /// The group a browser begins at.
    pub const BROWSE_ROOT: u16 = 0x1002;
    /// Serial Port.
    pub const SERIAL_PORT: u16 = 0x1101;
    /// Object Push.
    pub const OBJECT_PUSH: u16 = 0x1105;
    /// File Transfer.
    pub const FILE_TRANSFER: u16 = 0x1106;
    /// Headset.
    pub const HEADSET: u16 = 0x1108;
    /// Hands-Free.
    pub const HANDS_FREE: u16 = 0x111E;
    /// Whatever carries sound.
    pub const AUDIO: u16 = 0x1203;
}

/// The attributes this module knows (part E, 5.1).
pub mod attribute {
    /// The record's handle.
    pub const HANDLE: u16 = 0x0000;
    /// The classes of the service, by UUID.
    pub const CLASSES: u16 = 0x0001;
    /// The protocols it is reached through, with their parameters.
    pub const PROTOCOLS: u16 = 0x0004;
    /// The browse groups it is in.
    pub const GROUPS: u16 = 0x0005;
    /// The languages of its texts.
    pub const LANGUAGES: u16 = 0x0006;
    /// The profiles it follows, with their versions.
    pub const PROFILES: u16 = 0x0009;
    /// Its name in the first language.
    pub const NAME: u16 = 0x0100;
    /// Headset's: whether its volume can be set from the phone.
    pub const REMOTE_VOLUME: u16 = 0x0302;
    /// Object Push's formats.
    pub const FORMATS: u16 = 0x0303;
    /// Hands-Free's: what the unit can do.
    pub const FEATURES: u16 = 0x0311;
}

/// Requests and answers (part E, 4.3).
mod pdu {
    pub(super) const ERROR: u8 = 1;
    pub(super) const SEARCH: u8 = 2;
    pub(super) const SEARCH_IS: u8 = 3;
    pub(super) const ATTRIBUTES: u8 = 4;
    pub(super) const ATTRIBUTES_ARE: u8 = 5;
    pub(super) const SEARCH_ATTRIBUTES: u8 = 6;
    pub(super) const SEARCH_ATTRIBUTES_ARE: u8 = 7;
}

/// The nesting read at most.
const DEEP: usize = 8;

/// A data element (part E, 3).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Element {
    /// Nothing.
    Nil,
    /// A number, with its bytes: 1, 2, 4, 8 or 16.
    Uint(u128, u8),
    /// A signed number's bytes, high first.
    Int(Vec<u8>),
    /// A UUID.
    Uuid(Uuid),
    /// A text.
    Text(Vec<u8>),
    /// Yes or no.
    Bool(bool),
    /// Elements one after the other.
    Sequence(Vec<Element>),
    /// One of several.
    Choice(Vec<Element>),
    /// A URL.
    Url(Vec<u8>),
}

impl Element {
    /// A UUID by its short form.
    #[must_use]
    pub const fn uuid(x: u16) -> Element {
        Element::Uuid(short(x))
    }

    /// A number of one byte.
    #[must_use]
    pub const fn byte(x: u8) -> Element {
        Element::Uint(x as u128, 1)
    }

    /// A number of two bytes.
    #[must_use]
    pub const fn word(x: u16) -> Element {
        Element::Uint(x as u128, 2)
    }

    /// Its bytes onto `out`.
    pub fn write(&self, out: &mut Vec<u8>) {
        let sized = |out: &mut Vec<u8>, kind: u8, b: &[u8]| {
            let n = b.len();
            if n < 0x100 {
                out.extend_from_slice(&[kind << 3 | 5, n as u8]);
            } else {
                out.push(kind << 3 | 6);
                out.extend_from_slice(&(n as u16).to_be_bytes());
            }
            out.extend_from_slice(b);
        };
        let index = |n: usize| n.trailing_zeros() as u8;
        match self {
            Element::Nil => out.push(0),
            Element::Uint(x, n) => {
                let n = usize::from(*n);
                out.push(1 << 3 | index(n));
                out.extend_from_slice(&x.to_be_bytes()[16 - n..]);
            }
            Element::Int(b) => {
                out.push(2 << 3 | index(b.len()));
                out.extend_from_slice(b);
            }
            Element::Uuid(u) => {
                if u[..2] == BASE[..2] && u[4..] == BASE[4..] {
                    out.extend_from_slice(&[3 << 3 | 1, u[2], u[3]]);
                } else {
                    out.push(3 << 3 | 4);
                    out.extend_from_slice(u);
                }
            }
            Element::Text(b) => sized(out, 4, b),
            Element::Bool(b) => out.extend_from_slice(&[5 << 3, u8::from(*b)]),
            Element::Sequence(v) | Element::Choice(v) => {
                let mut b = Vec::new();
                for e in v {
                    e.write(&mut b);
                }
                sized(out, if matches!(self, Element::Sequence(_)) { 6 } else { 7 }, &b);
            }
            Element::Url(b) => sized(out, 8, b),
        }
    }

    /// The element `b` begins with, and the bytes behind it.
    #[must_use]
    pub fn read(b: &[u8]) -> Option<(Element, &[u8])> {
        Element::read_at(b, 0)
    }

    fn read_at(b: &[u8], depth: usize) -> Option<(Element, &[u8])> {
        let (&head, b) = b.split_first()?;
        let (n, b) = match (head & 7, head >> 3) {
            (_, 0) => (0, b),
            (i @ 0..=4, _) => (1 << i, b),
            (5, _) => (usize::from(*b.first()?), &b[1..]),
            (6, _) => {
                let (n, b) = b.split_first_chunk::<2>()?;
                (usize::from(u16::from_be_bytes(*n)), b)
            }
            _ => {
                let (n, b) = b.split_first_chunk::<4>()?;
                (usize::try_from(u32::from_be_bytes(*n)).ok()?, b)
            }
        };
        let (v, rest) = b.split_at_checked(n)?;
        let number = || v.iter().fold(0u128, |a, &x| a << 8 | u128::from(x));
        let e = match head >> 3 {
            0 => Element::Nil,
            1 if n <= 16 => Element::Uint(number(), n as u8),
            2 => Element::Int(v.to_vec()),
            3 => Element::Uuid(match n {
                2 | 4 => {
                    let mut u = BASE;
                    u[4 - n..4].copy_from_slice(v);
                    u
                }
                _ => v.try_into().ok()?,
            }),
            4 => Element::Text(v.to_vec()),
            5 => Element::Bool(*v.first()? != 0),
            kind @ (6 | 7) => {
                if depth == DEEP {
                    return None;
                }
                let (mut list, mut left) = (Vec::new(), v);
                while !left.is_empty() {
                    let (e, r) = Element::read_at(left, depth + 1)?;
                    list.push(e);
                    left = r;
                }
                if kind == 6 {
                    Element::Sequence(list)
                } else {
                    Element::Choice(list)
                }
            }
            8 => Element::Url(v.to_vec()),
            _ => return None,
        };
        Some((e, rest))
    }

    /// The elements in it, when it is a sequence.
    #[must_use]
    pub fn list(&self) -> &[Element] {
        match self {
            Element::Sequence(v) => v,
            _ => &[],
        }
    }

    /// Whether `u` is in it, at any depth.
    #[must_use]
    pub fn names(&self, u: &Uuid) -> bool {
        match self {
            Element::Uuid(x) => x == u,
            Element::Sequence(v) | Element::Choice(v) => v.iter().any(|e| e.names(u)),
            _ => false,
        }
    }
}

/// A service's record: its attributes.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Record(pub BTreeMap<u16, Element>);

impl Record {
    /// The RFCOMM server channel it is reached at.
    #[must_use]
    pub fn channel(&self) -> Option<u8> {
        // one stack of protocols, or a choice of several
        let p = self.0.get(&attribute::PROTOCOLS)?;
        let stacks = match p {
            Element::Choice(v) => v.as_slice(),
            _ => core::slice::from_ref(p),
        };
        stacks.iter().flat_map(Element::list).find_map(|p| match p.list() {
            [Element::Uuid(u), Element::Uint(c, _), ..] if *u == short(uuid::RFCOMM) => u8::try_from(*c).ok(),
            _ => None,
        })
    }

    /// Its classes.
    #[must_use]
    pub fn classes(&self) -> Vec<Uuid> {
        let classes = self.0.get(&attribute::CLASSES).map_or(&[][..], Element::list);
        classes
            .iter()
            .filter_map(|e| match e {
                Element::Uuid(u) => Some(*u),
                _ => None,
            })
            .collect()
    }

    /// Its name, in its first language.
    #[must_use]
    pub fn name(&self) -> String {
        match self.0.get(&attribute::NAME) {
            Some(Element::Text(b)) => String::from(String::from_utf8_lossy(b).trim_end_matches('\0')),
            _ => String::new(),
        }
    }

    /// The attributes as an answer carries them: each number and its value, those in `ranges` alone.
    fn attributes(&self, ranges: &[(u16, u16)]) -> Element {
        let mut out = Vec::new();
        for (&k, v) in &self.0 {
            if ranges.iter().any(|&(a, b)| (a..=b).contains(&k)) {
                out.extend([Element::word(k), v.clone()]);
            }
        }
        Element::Sequence(out)
    }

    /// The record an attribute list is.
    fn of(e: &Element) -> Record {
        let pairs = e.list().chunks_exact(2);
        Record(
            pairs
                .filter_map(|p| match p {
                    [Element::Uint(k, 2), v] => Some((*k as u16, v.clone())),
                    _ => None,
                })
                .collect(),
        )
    }

    /// Object Push at the RFCOMM server `channel`, taking every kind of object: the PC's own.
    #[must_use]
    pub fn object_push(channel: u8, name: &str) -> Record {
        let seq = Element::Sequence;
        let formats = [1, 2, 3, 4, 5, 6, 0xFF].map(Element::byte);
        Record(BTreeMap::from([
            (attribute::HANDLE, Element::Uint(0x0001_0001, 4)),
            (attribute::CLASSES, seq(vec![Element::uuid(uuid::OBJECT_PUSH)])),
            (
                attribute::PROTOCOLS,
                seq(vec![
                    seq(vec![Element::uuid(uuid::L2CAP)]),
                    seq(vec![Element::uuid(uuid::RFCOMM), Element::byte(channel)]),
                    seq(vec![Element::uuid(uuid::OBEX)]),
                ]),
            ),
            (attribute::GROUPS, seq(vec![Element::uuid(uuid::BROWSE_ROOT)])),
            // English in UTF-8, its texts from 0x0100 on
            (
                attribute::LANGUAGES,
                seq(vec![Element::word(0x656E), Element::word(106), Element::word(0x0100)]),
            ),
            (
                attribute::PROFILES,
                seq(vec![seq(vec![Element::uuid(uuid::OBJECT_PUSH), Element::word(0x0100)])]),
            ),
            (attribute::NAME, Element::Text(name.as_bytes().to_vec())),
            (attribute::FORMATS, seq(formats.to_vec())),
        ]))
    }

    /// Serial Port at the RFCOMM server `channel` (part K:5, 6.1).
    #[must_use]
    pub fn serial_port(channel: u8, name: &str) -> Record {
        let seq = Element::Sequence;
        Record(BTreeMap::from([
            (attribute::HANDLE, Element::Uint(0x0001_0002, 4)),
            (attribute::CLASSES, seq(vec![Element::uuid(uuid::SERIAL_PORT)])),
            (
                attribute::PROTOCOLS,
                seq(vec![
                    seq(vec![Element::uuid(uuid::L2CAP)]),
                    seq(vec![Element::uuid(uuid::RFCOMM), Element::byte(channel)]),
                ]),
            ),
            (attribute::GROUPS, seq(vec![Element::uuid(uuid::BROWSE_ROOT)])),
            (
                attribute::LANGUAGES,
                seq(vec![Element::word(0x656E), Element::word(106), Element::word(0x0100)]),
            ),
            (attribute::NAME, Element::Text(name.as_bytes().to_vec())),
        ]))
    }

    /// Headset at the RFCOMM server `channel` (part K:6, 5.3).
    #[must_use]
    pub fn headset(channel: u8, name: &str) -> Record {
        let volume = (attribute::REMOTE_VOLUME, Element::Bool(true));
        Record::sound(0x0001_0001, (uuid::HEADSET, 0x0100), channel, name, volume)
    }

    /// Hands-Free's unit at the RFCOMM server `channel` (Hands-Free 1.0, 5.3): its volumes can be set from the phone.
    #[must_use]
    pub fn hands_free(channel: u8, name: &str) -> Record {
        let features = (attribute::FEATURES, Element::word(0x0010));
        Record::sound(0x0001_0002, (uuid::HANDS_FREE, 0x0101), channel, name, features)
    }

    /// The record `handle` of a line that goes with a call's sound: the profile `is` with its version, and `own`, what
    /// that profile alone has.
    fn sound(handle: u128, is: (u16, u16), channel: u8, name: &str, own: (u16, Element)) -> Record {
        let seq = Element::Sequence;
        Record(BTreeMap::from([
            (attribute::HANDLE, Element::Uint(handle, 4)),
            (
                attribute::CLASSES,
                seq(vec![Element::uuid(is.0), Element::uuid(uuid::AUDIO)]),
            ),
            (
                attribute::PROTOCOLS,
                seq(vec![
                    seq(vec![Element::uuid(uuid::L2CAP)]),
                    seq(vec![Element::uuid(uuid::RFCOMM), Element::byte(channel)]),
                ]),
            ),
            (attribute::GROUPS, seq(vec![Element::uuid(uuid::BROWSE_ROOT)])),
            (
                attribute::LANGUAGES,
                seq(vec![Element::word(0x656E), Element::word(106), Element::word(0x0100)]),
            ),
            (
                attribute::PROFILES,
                seq(vec![seq(vec![Element::uuid(is.0), Element::word(is.1)])]),
            ),
            (attribute::NAME, Element::Text(name.as_bytes().to_vec())),
            own,
        ]))
    }
}

/// An answer's or a request's head: what it is, the number that joins the two, the length of the rest.
fn framed(id: u8, transaction: u16, body: &[u8]) -> Vec<u8> {
    let mut p = vec![id];
    p.extend_from_slice(&transaction.to_be_bytes());
    p.extend_from_slice(&(body.len() as u16).to_be_bytes());
    p.extend_from_slice(body);
    p
}

/// The most bytes of attributes asked for in one answer: it fits the default payload of a channel.
const ANSWER_MAX: u16 = 600;

/// The question for the records of the services that name one UUID, with all their attributes.
#[derive(Clone, Debug)]
pub struct Query {
    uuid: Uuid,
    transaction: u16,
    got: Vec<u8>,
}

/// What an answer brought.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    /// There is more: ask with this.
    More(Vec<u8>),
    /// The records.
    Records(Vec<Record>),
    /// The phone's error code, or 0 for an answer that can't be read.
    Failed(u16),
}

impl Query {
    /// A question for `uuid`, and its first packet.
    #[must_use]
    pub fn new(uuid: Uuid) -> (Query, Vec<u8>) {
        let mut q = Query {
            uuid,
            transaction: 0,
            got: Vec::new(),
        };
        let p = q.ask(&[0]);
        (q, p)
    }

    fn ask(&mut self, state: &[u8]) -> Vec<u8> {
        self.transaction = self.transaction.wrapping_add(1);
        let mut b = Vec::new();
        Element::Sequence(vec![Element::Uuid(self.uuid)]).write(&mut b);
        b.extend_from_slice(&ANSWER_MAX.to_be_bytes());
        Element::Sequence(vec![Element::Uint(0x0000_FFFF, 4)]).write(&mut b);
        b.extend_from_slice(state);
        framed(pdu::SEARCH_ATTRIBUTES, self.transaction, &b)
    }

    /// The phone's answer `p`.
    pub fn hears(&mut self, p: &[u8]) -> Answer {
        let word = |at: usize| {
            let b = p.get(at..).and_then(<[u8]>::first_chunk);
            b.map(|b| u16::from_be_bytes(*b))
        };
        match (p.first(), word(5)) {
            (Some(&pdu::ERROR), code) => return Answer::Failed(code.unwrap_or(0)),
            (Some(&pdu::SEARCH_ATTRIBUTES_ARE), Some(n)) => {
                let n = usize::from(n);
                let (Some(part), Some(&state)) = (p.get(7..7 + n), p.get(7 + n)) else {
                    return Answer::Failed(0);
                };
                self.got.extend_from_slice(part);
                if state != 0 {
                    let Some(state) = p.get(7 + n..8 + n + usize::from(state)).filter(|_| n > 0) else {
                        return Answer::Failed(0);
                    };
                    let state = state.to_vec();
                    return Answer::More(self.ask(&state));
                }
            }
            _ => return Answer::Failed(0),
        }
        match Element::read(&self.got) {
            Some((e @ Element::Sequence(_), _)) => Answer::Records(e.list().iter().map(Record::of).collect()),
            _ => Answer::Failed(0),
        }
    }
}

/// The answer to the phone's request `p`, from `records`; at most `mtu` bytes. Nothing is kept between requests: an
/// answer in parts says where the next begins.
#[must_use]
pub fn answer(records: &[Record], p: &[u8], mtu: usize) -> Option<Vec<u8>> {
    let (&[id, t0, t1, _, _], b) = p.split_first_chunk::<5>()?;
    let transaction = u16::from_be_bytes([t0, t1]);
    let error = |code: u16| Some(framed(pdu::ERROR, transaction, &code.to_be_bytes()));
    // which services, the most to say, which attributes, from where on
    let (found, b): (Vec<&Record>, &[u8]) = match id {
        pdu::SEARCH | pdu::SEARCH_ATTRIBUTES => {
            let Some((pattern @ Element::Sequence(_), b)) = Element::read(b) else {
                return error(3);
            };
            let all = |r: &&Record| {
                pattern.list().iter().all(|e| match e {
                    Element::Uuid(u) => r.0.values().any(|v| v.names(u)),
                    _ => false,
                })
            };
            (records.iter().filter(all).collect(), b)
        }
        pdu::ATTRIBUTES => {
            let (h, b) = b.split_first_chunk::<4>()?;
            let h = Element::Uint(u128::from(u32::from_be_bytes(*h)), 4);
            let r: Vec<&Record> = records
                .iter()
                .filter(|r| r.0.get(&attribute::HANDLE) == Some(&h))
                .collect();
            if r.is_empty() {
                return error(2);
            }
            (r, b)
        }
        _ => return error(3),
    };
    let (max, b) = b.split_first_chunk::<2>()?;
    let max = usize::from(u16::from_be_bytes(*max));
    if id == pdu::SEARCH {
        let handles: Vec<u8> = found
            .iter()
            .take(max)
            .filter_map(|r| match r.0.get(&attribute::HANDLE) {
                Some(Element::Uint(h, _)) => Some((*h as u32).to_be_bytes()),
                _ => None,
            })
            .flatten()
            .collect();
        let n = ((handles.len() / 4) as u16).to_be_bytes();
        let body = [&n[..], &n, &handles, &[0]].concat();
        return Some(framed(pdu::SEARCH_IS, transaction, &body));
    }
    let Some((asked @ Element::Sequence(_), state)) = Element::read(b) else {
        return error(3);
    };
    let ranges: Vec<(u16, u16)> = asked
        .list()
        .iter()
        .filter_map(|e| match *e {
            Element::Uint(x, 2) => Some((x as u16, x as u16)),
            Element::Uint(x, 4) => Some(((x >> 16) as u16, x as u16)),
            _ => None,
        })
        .collect();
    let mut all = Vec::new();
    let mut lists = found.iter().map(|r| r.attributes(&ranges));
    if id == pdu::ATTRIBUTES {
        lists.next()?.write(&mut all);
    } else {
        Element::Sequence(lists.collect()).write(&mut all);
    }
    let from = match *state {
        [2, h, l, ..] => usize::from(u16::from_be_bytes([h, l])),
        [0, ..] | [] => 0,
        _ => return error(5),
    };
    let Some(rest) = all.get(from..) else {
        return error(5);
    };
    let n = rest.len().min(max).min(mtu.saturating_sub(10).max(1));
    let mut body = (n as u16).to_be_bytes().to_vec();
    body.extend_from_slice(&rest[..n]);
    if n < rest.len() {
        body.push(2);
        body.extend_from_slice(&((from + n) as u16).to_be_bytes());
    } else {
        body.push(0);
    }
    let answer = if id == pdu::ATTRIBUTES {
        pdu::ATTRIBUTES_ARE
    } else {
        pdu::SEARCH_ATTRIBUTES_ARE
    };
    Some(framed(answer, transaction, &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(records: &[Record], uuid: Uuid, mtu: usize) -> Answer {
        let (mut q, mut p) = Query::new(uuid);
        loop {
            let a = answer(records, &p, mtu).expect("a request it knows");
            assert!(a.len() <= mtu, "{} bytes", a.len());
            match q.hears(&a) {
                Answer::More(next) => p = next,
                a => return a,
            }
        }
    }

    #[test]
    fn a_record_is_found_and_read_whole_however_small_the_answers() {
        let r = Record::object_push(5, "Files");
        assert_eq!((r.channel(), r.name().as_str()), (Some(5), "Files"));
        assert_eq!(r.classes(), [short(uuid::OBJECT_PUSH)]);
        let records = [r.clone(), Record::object_push(6, "Other")];
        for mtu in [48, 100, 672] {
            for u in [uuid::OBJECT_PUSH, uuid::RFCOMM, uuid::BROWSE_ROOT] {
                assert_eq!(ask(&records, short(u), mtu), Answer::Records(records.to_vec()), "{mtu}");
            }
            assert_eq!(ask(&records, short(uuid::FILE_TRANSFER), mtu), Answer::Records(vec![]));
        }
    }

    /// The question's bytes as the specification's figures lay them out, and the other two kinds of request.
    #[test]
    fn the_bytes_of_the_requests() {
        let (_, p) = Query::new(short(uuid::OBJECT_PUSH));
        assert_eq!(
            p,
            [
                6, 0, 1, 0, 15, 0x35, 3, 0x19, 0x11, 0x05, 2, 0x58, 0x35, 5, 0x0A, 0, 0, 0xFF, 0xFF, 0
            ]
        );
        let records = [Record::object_push(5, "Files")];
        let search = [2, 0, 9, 0, 8, 0x35, 3, 0x19, 0x11, 0x05, 0, 10, 0];
        assert_eq!(
            answer(&records, &search, 672).unwrap(),
            [3, 0, 9, 0, 9, 0, 1, 0, 1, 0, 1, 0, 1, 0]
        );
        // the protocols of that handle: attribute 4 alone
        let one = [4, 0, 10, 0, 12, 0, 1, 0, 1, 1, 0, 0x35, 3, 9, 0, 4, 0];
        let a = answer(&records, &one, 672).unwrap();
        assert_eq!(a[..3], [5, 0, 10]);
        assert_eq!(
            a[7..],
            [
                0x35, 0x16, 9, 0, 4, 0x35, 0x11, 0x35, 3, 0x19, 1, 0, 0x35, 5, 0x19, 0, 3, 8, 5, 0x35, 3, 0x19, 0, 8, 0
            ][..]
        );
        // a handle that isn't there, a request that can't be read
        let mut other = one;
        other[8] = 9;
        assert_eq!(answer(&records, &other, 672).unwrap(), [1, 0, 10, 0, 2, 0, 2]);
        assert_eq!(answer(&records, &[9, 0, 1, 0, 0], 672).unwrap(), [1, 0, 1, 0, 2, 0, 3]);
        assert_eq!(answer(&records, &[6, 0], 672), None);
    }

    #[test]
    fn elements_read_back_and_what_is_cut_does_not() {
        let e = Element::Sequence(vec![
            Element::Nil,
            Element::byte(7),
            Element::Uint(0x0102_0304, 4),
            Element::Int(vec![0xFF, 0xFE]),
            Element::uuid(3),
            Element::Uuid([9; 16]),
            Element::Text(vec![b'a'; 300]),
            Element::Bool(true),
            Element::Choice(vec![Element::Url(b"http://a".to_vec())]),
        ]);
        let mut b = Vec::new();
        e.write(&mut b);
        assert_eq!(Element::read(&b), Some((e, &[][..])));
        for n in 0..b.len() {
            assert_eq!(Element::read(&b[..n]), None);
        }
        // a UUID of four bytes, and a nest too deep
        assert_eq!(Element::read(&[0x1A, 0, 0, 0x11, 5]).unwrap().0, Element::uuid(0x1105));
        let mut deep = vec![0x35, 0];
        for _ in 0..20 {
            deep = [&[0x35, deep.len() as u8][..], &deep].concat();
        }
        assert_eq!(Element::read(&deep), None);
    }

    #[test]
    fn a_phone_s_answer_that_makes_no_sense() {
        let (mut q, _) = Query::new(short(1));
        for (p, code) in [
            (&[1, 0, 1, 0, 2, 0, 3][..], 3),
            (&[], 0),
            (&[7, 0, 1, 0, 9, 0, 40, 1], 0),
            (&[7, 0, 1, 0, 3, 0, 0, 1, 1], 0),
        ] {
            assert_eq!(q.hears(p), Answer::Failed(code));
        }
    }
}
