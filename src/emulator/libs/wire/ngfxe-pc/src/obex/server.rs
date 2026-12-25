// SPDX-License-Identifier: MPL-2.0

//! The server's side of an OBEX session, one for every link: the PC's inbox, which takes what the phone pushes.

use alloc::string::String;
use alloc::vec::Vec;

use serde::Serialize;

use super::{ObexStream, Value, packet};
use crate::io::Arrival;

/// The largest packet the inbox takes.
const MAX: u16 = 0x2000;

/// An object the phone pushed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Received {
    /// Its OBEX Name (`object.bin` when it had none).
    pub name: String,
    /// Bytes received.
    pub bytes: usize,
    /// Its OBEX Length header.
    pub length: Option<u32>,
    /// Its OBEX Type.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Where it was kept.
    pub path: String,
    /// Its bytes.
    #[serde(skip)]
    pub body: Vec<u8>,
}

impl From<Received> for Arrival {
    fn from(o: Received) -> Arrival {
        Arrival::Arrived {
            name: o.name,
            mime: o.kind,
            bytes: o.body,
        }
    }
}

/// What a request of the phone's was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Happened {
    /// CONNECT, with the phone's version and the largest packet it takes; `None`: cut short.
    Connected(Option<(u8, u32)>),
    /// A part of an object: its name, the bytes so far, and its length when the phone said it.
    Part {
        /// The name.
        name: String,
        /// The bytes so far.
        done: usize,
        /// The length.
        length: Option<u32>,
    },
    /// An object, whole.
    Object(Received),
    /// The phone gave up the object under way, of this name.
    GivenUp(String),
    /// DISCONNECT.
    Disconnected,
    /// Something else, refused or without a meaning here.
    Other(u8),
}

/// The inbox: the phone's bytes in, the answers out.
#[derive(Clone, Debug, Default)]
pub struct Inbox {
    stream: ObexStream,
    name: Option<String>,
    kind: Option<Vec<u8>>,
    length: Option<u32>,
    body: Vec<u8>,
    /// An object is under way: a part has come and its last has not.
    under_way: bool,
}

impl Inbox {
    /// An inbox with nothing in it.
    #[must_use]
    pub fn new() -> Inbox {
        Inbox::default()
    }

    /// Bytes from the phone: for each request they complete, the answer and what it was.
    pub fn feed(&mut self, data: &[u8]) -> Vec<(Vec<u8>, Happened)> {
        let packets = self.stream.feed(data);
        packets.iter().map(|p| self.request(p)).collect()
    }

    /// What was under way is over.
    fn clear(&mut self) {
        (self.name, self.kind, self.length) = (None, None, None);
        self.body.clear();
        self.under_way = false;
    }

    /// The object's name.
    fn named(&self) -> String {
        match self.name.as_deref() {
            Some(s) if !s.is_empty() => String::from(s),
            _ => String::from("object.bin"),
        }
    }

    /// The object under way given up, as its line or its link ends: its name; `None` when there was none.
    pub fn give_up(&mut self) -> Option<String> {
        let name = self.under_way.then(|| self.named());
        self.clear();
        name
    }

    fn request(&mut self, p: &[u8]) -> (Vec<u8>, Happened) {
        match p[0] {
            super::CONNECT => {
                self.clear();
                let [h, l] = MAX.to_be_bytes();
                let hello = p.get(3).map(|&version| (version, super::be(crate::sl(p, 5, 7))));
                (packet(super::SUCCESS, &[0x10, 0x00, h, l]), Happened::Connected(hello))
            }
            op @ (super::PUT | super::PUT_FINAL) => {
                let h = super::headers(&p[3..]);
                if let Some(Value::Text(s)) = h.fields.get(&super::HI_NAME) {
                    self.name = Some(s.clone());
                }
                if let Some(Value::Bytes(b)) = h.fields.get(&super::HI_TYPE) {
                    self.kind = Some(b.clone());
                }
                if let Some(Value::Int(n)) = h.fields.get(&super::HI_LENGTH) {
                    self.length = Some(*n);
                }
                self.body.extend(h.body.unwrap_or_default());
                let name = self.named();
                if op == super::PUT {
                    self.under_way = true;
                    let part = Happened::Part {
                        name,
                        done: self.body.len(),
                        length: self.length,
                    };
                    return (packet(super::CONTINUE, &[]), part);
                }
                let body = core::mem::take(&mut self.body);
                let kind = self.kind.as_ref().map(|b| {
                    let s: String = b.iter().map(|&x| char::from(x)).collect();
                    String::from(s.trim_end_matches('\0'))
                });
                let o = Received {
                    path: name.clone(),
                    name,
                    bytes: body.len(),
                    length: self.length,
                    kind,
                    body,
                };
                self.clear();
                (packet(super::SUCCESS, &[]), Happened::Object(o))
            }
            super::DISCONNECT => (packet(super::SUCCESS, &[]), Happened::Disconnected),
            super::ABORT => {
                let what = self.give_up().map_or(Happened::Other(super::ABORT), Happened::GivenUp);
                (packet(super::SUCCESS, &[]), what)
            }
            op => (packet(super::NOT_IMPLEMENTED, &[]), Happened::Other(op)),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::super::{HI_BODY, HI_END_OF_BODY, HI_LENGTH, HI_NAME, HI_TYPE, bytes, unicode};
    use super::*;

    #[test]
    fn two_objects_in_one_session_and_one_given_up() {
        let mut inbox = Inbox::new();
        let hello = [0x80, 0, 7, 0x10, 0, 0x0F, 0xA0];
        let a = inbox.feed(&hello);
        assert_eq!(
            a,
            [(
                [0xA0, 0, 7, 0x10, 0, 0x20, 0].to_vec(),
                Happened::Connected(Some((0x10, 4000)))
            )]
        );
        let first = [
            unicode(HI_NAME, "a.jpg"),
            bytes(HI_TYPE, b"image/jpeg\0"),
            vec![HI_LENGTH, 0, 0, 0, 5],
        ]
        .concat();
        let one = [
            packet(super::super::PUT, &first),
            packet(super::super::PUT, &bytes(HI_BODY, b"abc")),
            packet(super::super::PUT_FINAL, &bytes(HI_END_OF_BODY, b"de")),
        ]
        .concat();
        // in any pieces
        let mut got = Vec::new();
        for piece in one.chunks(7) {
            got.extend(inbox.feed(piece));
        }
        assert_eq!(got.iter().map(|(a, _)| a[0]).collect::<Vec<_>>(), [0x90, 0x90, 0xA0]);
        assert!(matches!(
            &got[1].1,
            Happened::Part {
                done: 3,
                length: Some(5),
                ..
            }
        ));
        let Happened::Object(o) = &got[2].1 else {
            panic!("{got:?}");
        };
        assert_eq!((o.name.as_str(), o.kind.as_deref()), ("a.jpg", Some("image/jpeg")));
        assert_eq!((o.body.as_slice(), o.bytes, o.length), (&b"abcde"[..], 5, Some(5)));
        // one given up leaves nothing for the next
        inbox.feed(&packet(super::super::PUT, &first));
        assert_eq!(
            inbox.feed(&[0xFF, 0, 3])[0],
            ([0xA0, 0, 3].to_vec(), Happened::GivenUp(String::from("a.jpg")))
        );
        assert_eq!(inbox.give_up(), None);
        inbox.feed(&packet(super::super::PUT, &first));
        assert_eq!(inbox.give_up().as_deref(), Some("a.jpg"));
        let got = inbox.feed(&packet(super::super::PUT_FINAL, &bytes(HI_END_OF_BODY, b"x")));
        let Happened::Object(o) = &got[0].1 else {
            panic!("{got:?}");
        };
        assert_eq!(
            (o.name.as_str(), &o.kind, o.body.as_slice()),
            ("object.bin", &None, &b"x"[..])
        );
        assert_eq!(inbox.feed(&[0x83, 0, 3])[0].0, [0xD1, 0, 3]);
        assert_eq!(inbox.feed(&[0x81, 0, 3])[0].1, Happened::Disconnected);
        assert_eq!(inbox.feed(&[0x80, 0, 3])[0].1, Happened::Connected(None));
    }
}
