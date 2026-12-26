// SPDX-License-Identifier: MPL-2.0

//! OBEX packets and headers (IrOBEX 1.2 §2–§3), whatever link carries them; the client's side of a session
//! ([`client`]), work on a phone's folders with it ([`files`]), and the server's side ([`server`]).
//!
//! **A stream.** OBEX runs over a reliable stream of bytes here: a packet's length field (bytes 1–2) says where it ends.
//! Measured over infrared: the phone sends a 1,024-byte PUT as three Tiny TP PDUs (509 + 509 + 6 bytes), none with the
//! segmentation bit.
//!
//! **A directed connection** (IrOBEX 1.2 §2.2.11, §3.3.1, §9.1.2 \[R\]): a CONNECT with a Target header reaches the
//! service it names, here Folder Browsing, which the six builds answer `A0` with a Connection-Id and a Who header
//! (\[C\]). Every later request carries that Connection-Id as its first header. SETPATH (`85`) has two bytes before its
//! headers: the flags (bit 1: do not create the folder) and the constants (`00`).

pub mod client;
pub mod files;
pub mod listing;
pub mod server;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::sl;

/// CONNECT.
pub const CONNECT: u8 = 0x80;
/// DISCONNECT.
pub const DISCONNECT: u8 = 0x81;
/// PUT, more to come.
pub const PUT: u8 = 0x02;
/// PUT, the final packet.
pub const PUT_FINAL: u8 = 0x82;
/// GET, whole in one packet.
pub const GET: u8 = 0x83;
/// ABORT: what is under way is not wanted any more.
pub const ABORT: u8 = 0xFF;
/// SETPATH (always final).
pub const SETPATH: u8 = 0x85;
/// SETPATH's flags: go down into the folder named, and do not make it when it is not there.
pub const SETPATH_NO_CREATE: u8 = 0x02;
/// Success.
pub const SUCCESS: u8 = 0xA0;
/// Created (success: a folder SETPATH made).
pub const CREATED: u8 = 0xA1;
/// Continue.
pub const CONTINUE: u8 = 0x90;
/// The phone's answer to a request it does not accept as it stands: Bad Request.
pub const BAD_REQUEST: u8 = 0xC0;
/// Not implemented.
pub const NOT_IMPLEMENTED: u8 = 0xD1;
/// Header: Name (Unicode).
pub const HI_NAME: u8 = 0x01;
/// Header: Description (Unicode).
pub const HI_DESCRIPTION: u8 = 0x05;
/// Header: Type (bytes).
pub const HI_TYPE: u8 = 0x42;
/// Header: Length (4 bytes).
pub const HI_LENGTH: u8 = 0xC3;
/// Time: the date of the object, `YYYYMMDDTHHMMSS`, with a `Z` behind it where it is UTC.
pub const HI_TIME: u8 = 0x44;
/// Header: Body.
pub const HI_BODY: u8 = 0x48;
/// Header: End of Body.
pub const HI_END_OF_BODY: u8 = 0x49;
/// Header: Target (bytes): the service a CONNECT is for.
pub const HI_TARGET: u8 = 0x46;
/// Header: Who (bytes): the service that answered a directed CONNECT.
pub const HI_WHO: u8 = 0x4A;
/// Header: Connection-Id (4 bytes).
pub const HI_CONNECTION_ID: u8 = 0xCB;

/// The Folder Browsing service's UUID, `F9EC7BC4-953C-11D2-984E-525400DC9E09` (IrOBEX 1.2 §9.1.2 \[R\]): the Target of
/// a CONNECT to PC Suite's file-transfer service on the phone (answered on the six builds \[C\]).
pub const FOLDER_BROWSING: [u8; 16] = [
    0xF9, 0xEC, 0x7B, 0xC4, 0x95, 0x3C, 0x11, 0xD2, 0x98, 0x4E, 0x52, 0x54, 0x00, 0xDC, 0x9E, 0x09,
];

/// A Connection-Id header.
#[must_use]
pub fn connection_id(id: u32) -> [u8; 5] {
    let b = id.to_be_bytes();
    [HI_CONNECTION_ID, b[0], b[1], b[2], b[3]]
}

/// OBEX packets out of a byte stream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObexStream {
    buf: Vec<u8>,
}

impl ObexStream {
    /// An empty stream.
    #[must_use]
    pub fn new() -> ObexStream {
        ObexStream::default()
    }

    /// Bytes that arrived; the packets they complete.
    pub fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        while self.buf.len() >= 3 {
            let n = usize::from(u16::from_be_bytes([self.buf[1], self.buf[2]])).max(3);
            if self.buf.len() < n {
                break;
            }
            out.push(self.buf.drain(..n).collect());
        }
        out
    }
}

/// A header's value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Value {
    /// A null-terminated Unicode text (high bits 00), trailing NULs taken off.
    Text(String),
    /// A byte sequence (01).
    Bytes(Vec<u8>),
    /// One byte (10).
    Byte(u8),
    /// Four bytes (11).
    Int(u32),
}

/// A packet's headers: the last value of each, and the Body and End-of-Body headers joined.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers {
    /// Each header by its id, Body and End of Body aside.
    pub fields: BTreeMap<u8, Value>,
    /// Body and End of Body, in order.
    pub body: Option<Vec<u8>>,
}

/// Big-endian bytes as a number, as many as there are (up to four: a field's own length).
pub(crate) fn be(b: &[u8]) -> u32 {
    b.iter().fold(0u32, |a, &x| (a << 8) | u32::from(x))
}

/// The headers of a packet's body (after its opcode and length; after CONNECT's fields). A header whose length is
/// 0 ends the scan.
#[must_use]
pub fn headers(b: &[u8]) -> Headers {
    let mut out = Headers::default();
    let mut i = 0usize;
    while i < b.len() {
        let hi = b[i];
        let v = match hi >> 6 {
            0 | 1 => {
                let ln = be(sl(b, i + 1, i + 3)) as usize;
                if ln == 0 {
                    break;
                }
                let raw = sl(b, i + 3, i + ln);
                i += ln;
                if hi >> 6 == 0 {
                    Value::Text(String::from(ngfxe_phonet::text::ucs2_be(raw).trim_end_matches('\0')))
                } else {
                    Value::Bytes(raw.to_vec())
                }
            }
            2 => {
                let Some(&x) = b.get(i + 1) else { break };
                i += 2;
                Value::Byte(x)
            }
            _ => {
                let x = be(sl(b, i + 1, i + 5));
                i += 5;
                Value::Int(x)
            }
        };
        if matches!(hi, HI_BODY | HI_END_OF_BODY) {
            let body = out.body.get_or_insert_with(Vec::new);
            if let Value::Bytes(x) = v {
                body.extend_from_slice(&x);
            }
        } else {
            out.fields.insert(hi, v);
        }
    }
    out
}

/// `id`, the total length (big-endian, counting its own three bytes), then `data`: the shape of both a header and a
/// packet.
fn framed(id: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![id];
    out.extend_from_slice(&((3 + data.len()) as u16).to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// A Unicode header: `hi`, its length, the text in UTF-16BE with a terminating NUL.
#[must_use]
pub fn unicode(hi: u8, s: &str) -> Vec<u8> {
    let mut v: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
    v.extend_from_slice(&[0, 0]);
    framed(hi, &v)
}

/// A byte-sequence header.
#[must_use]
pub fn bytes(hi: u8, v: &[u8]) -> Vec<u8> {
    framed(hi, v)
}

/// A packet: the opcode (or response code), its length, the body.
#[must_use]
pub fn packet(op: u8, body: &[u8]) -> Vec<u8> {
    framed(op, body)
}

/// A response code as a message, its final bit ignored (IrOBEX 1.2 §3.2.1, read for facts; the phone's answers
/// measured): what a folder-browsing refusal ([`crate::Error::Refused`]) tells the person.
#[must_use]
pub const fn response_words(code: u8) -> &'static str {
    match code & 0x7F {
        // the 7610's PC Suite service, its drive full \[C:run\]
        0x06 => "the phone has no room left",
        0x10 => "continue",
        0x20 => "done",
        0x21 => "created",
        0x40 => "the phone refused the request (Bad Request)",
        0x41 => "the phone asks for authentication",
        0x43 => "the phone does not allow it there (Forbidden)",
        0x44 => "the phone has no such folder (Not Found)",
        0x4D => "the object is too large for the phone",
        0x4F => "the phone does not take this type",
        0x50 => "the phone failed (Internal Server Error)",
        0x51 => "the phone does not implement it",
        0x53 => "the service is unavailable on the phone",
        _ => "the phone refused it",
    }
}

/// The last component of `name`, `/` or `\` separated.
#[must_use]
pub fn base_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// The MIME type of `name` by its extension (the peer's own short table).
#[must_use]
pub fn guess_type(name: &str) -> &'static str {
    let base = base_name(name);
    let ext = match base.rfind('.') {
        Some(k) if k > 0 && k + 1 < base.len() => base[k..].to_ascii_lowercase(),
        _ => String::new(),
    };
    match ext.as_str() {
        ".vcf" => "text/x-vcard",
        ".vcs" => "text/x-vcalendar",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".png" => "image/png",
        ".bmp" => "image/bmp",
        ".txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stream_cuts_packets_by_their_length() {
        let a = packet(PUT, &bytes(HI_BODY, &[1, 2, 3]));
        let b = packet(DISCONNECT, &[]);
        let mut all = a.clone();
        all.extend_from_slice(&b);
        let mut s = ObexStream::new();
        assert!(s.feed(&all[..4]).is_empty());
        assert_eq!(s.feed(&all[4..]), [a, b]);
    }

    #[test]
    fn headers_decode_and_bodies_join() {
        let mut h = unicode(HI_NAME, "iris.vcf");
        h.extend(bytes(HI_TYPE, b"text/x-vcard\0"));
        h.extend_from_slice(&[HI_LENGTH, 0, 0, 0, 5]);
        h.extend(bytes(HI_BODY, b"ab"));
        h.extend(bytes(HI_END_OF_BODY, b"cde"));
        let got = headers(&h);
        assert_eq!(got.fields.get(&HI_NAME), Some(&Value::Text(String::from("iris.vcf"))));
        assert_eq!(
            got.fields.get(&HI_TYPE),
            Some(&Value::Bytes(b"text/x-vcard\0".to_vec()))
        );
        assert_eq!(got.fields.get(&HI_LENGTH), Some(&Value::Int(5)));
        assert_eq!(got.body.as_deref(), Some(&b"abcde"[..]));
        // a zero length ends the scan
        assert_eq!(headers(&[HI_NAME, 0, 0, 9, 9]), Headers::default());
    }

    #[test]
    fn a_directed_connection_s_headers() {
        // the measured CONNECT: 80 00 1A 10 00 04 00, then the Target
        let mut body = vec![0x10, 0x00, 0x04, 0x00];
        body.extend(bytes(HI_TARGET, &FOLDER_BROWSING));
        let c = packet(CONNECT, &body);
        assert_eq!(&c[..10], &[0x80, 0x00, 0x1A, 0x10, 0x00, 0x04, 0x00, 0x46, 0x00, 0x13]);
        assert_eq!(c.len(), 0x1A);
        assert_eq!(connection_id(1), [0xCB, 0, 0, 0, 1]);
        // an answer's Connection-Id and Who read back
        let mut a = connection_id(1).to_vec();
        a.extend(bytes(HI_WHO, &FOLDER_BROWSING));
        let h = headers(&a);
        assert_eq!(h.fields.get(&HI_CONNECTION_ID), Some(&Value::Int(1)));
        assert_eq!(h.fields.get(&HI_WHO), Some(&Value::Bytes(FOLDER_BROWSING.to_vec())));
    }

    #[test]
    fn response_codes_in_words() {
        assert_eq!(response_words(0xC3), "the phone does not allow it there (Forbidden)");
        assert_eq!(response_words(SUCCESS), "done");
        assert_eq!(response_words(CREATED), "created");
        assert_eq!(response_words(CONTINUE), "continue");
        assert_eq!(response_words(NOT_IMPLEMENTED), "the phone does not implement it");
        // the final bit aside
        assert!((0..=0xFFu8).all(|c| response_words(c) == response_words(c ^ 0x80)));
    }

    #[test]
    fn types_by_extension() {
        assert_eq!(guess_type("iris.vcf"), "text/x-vcard");
        assert_eq!(guess_type("predefgallery/predefgraphics/a.GIF"), "image/gif");
        assert_eq!(guess_type("noext"), "application/octet-stream");
        assert_eq!(base_name("a/b\\c.gif"), "c.gif");
    }
}
