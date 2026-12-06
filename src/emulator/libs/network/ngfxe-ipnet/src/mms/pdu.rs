// SPDX-License-Identifier: MPL-2.0

//! MMS PDUs (WAP-209-MMSEncapsulation, MMS 1.0; OMA-MMS-ENC V1.2 §7.2 field encodings, §7.3 table 21 field numbers;
//! "ENC" below) and the WSP multipart body that carries a message (WAP-230 §8.5). The five measured phones \[C:run\]
//! send `m-send-req` and `m-notifyresp-ind` in 1.0, take `m-notification-ind` and `m-retrieve-conf` in 1.0 or 1.2, and
//! use `multipart.related` with SMIL or `multipart.mixed` without. Everything is written in 1.0.
//!
//! [`read`] is strict ([`crate::wsph`]'s readers are lenient): it skips unused fields by their value's form, ends the
//! headers at the content type (ENC §6), and returns `None` for a malformed PDU, never panicking.

use alloc::string::String;
use alloc::vec::Vec;

use crate::wsph::{self, put_text};

/// `X-Mms-Message-Type` values (ENC §7.2.20).
pub mod ty {
    /// `m-send-req`.
    pub const SEND_REQ: u8 = 0x80;
    /// `m-send-conf`.
    pub const SEND_CONF: u8 = 0x81;
    /// `m-notification-ind`.
    pub const NOTIFICATION_IND: u8 = 0x82;
    /// `m-notifyresp-ind`.
    pub const NOTIFYRESP_IND: u8 = 0x83;
    /// `m-retrieve-conf`.
    pub const RETRIEVE_CONF: u8 = 0x84;
    /// `m-acknowledge-ind`.
    pub const ACKNOWLEDGE_IND: u8 = 0x85;
    /// `m-delivery-ind`.
    pub const DELIVERY_IND: u8 = 0x86;

    /// The name of message type `t`.
    #[must_use]
    pub const fn name(t: u8) -> &'static str {
        match t {
            SEND_REQ => "m-send-req",
            SEND_CONF => "m-send-conf",
            NOTIFICATION_IND => "m-notification-ind",
            NOTIFYRESP_IND => "m-notifyresp-ind",
            RETRIEVE_CONF => "m-retrieve-conf",
            ACKNOWLEDGE_IND => "m-acknowledge-ind",
            DELIVERY_IND => "m-delivery-ind",
            _ => "an MMS PDU of unknown type",
        }
    }
}

/// Header field numbers (ENC table 21).
pub mod field {
    /// `Bcc`.
    pub const BCC: u8 = 0x01;
    /// `Cc`.
    pub const CC: u8 = 0x02;
    /// `X-Mms-Content-Location`.
    pub const CONTENT_LOCATION: u8 = 0x03;
    /// `Content-Type`.
    pub const CONTENT_TYPE: u8 = 0x04;
    /// `Date`.
    pub const DATE: u8 = 0x05;
    /// `X-Mms-Expiry`.
    pub const EXPIRY: u8 = 0x08;
    /// `From`.
    pub const FROM: u8 = 0x09;
    /// `X-Mms-Message-Class`.
    pub const MESSAGE_CLASS: u8 = 0x0A;
    /// `Message-ID`.
    pub const MESSAGE_ID: u8 = 0x0B;
    /// `X-Mms-Message-Type`.
    pub const MESSAGE_TYPE: u8 = 0x0C;
    /// `X-Mms-MMS-Version`.
    pub const MMS_VERSION: u8 = 0x0D;
    /// `X-Mms-Message-Size`.
    pub const MESSAGE_SIZE: u8 = 0x0E;
    /// `X-Mms-Response-Status`.
    pub const RESPONSE_STATUS: u8 = 0x12;
    /// `X-Mms-Status`.
    pub const STATUS: u8 = 0x15;
    /// `Subject`.
    pub const SUBJECT: u8 = 0x16;
    /// `To`.
    pub const TO: u8 = 0x17;
    /// `X-Mms-Transaction-Id`.
    pub const TRANSACTION_ID: u8 = 0x18;
}

/// `X-Mms-Status` values (ENC §7.2.33).
pub mod status {
    /// Expired.
    pub const EXPIRED: u8 = 0x80;
    /// Retrieved.
    pub const RETRIEVED: u8 = 0x81;
    /// Rejected.
    pub const REJECTED: u8 = 0x82;
    /// Deferred.
    pub const DEFERRED: u8 = 0x83;
    /// Unrecognised.
    pub const UNRECOGNISED: u8 = 0x84;

    /// The name of status `s`.
    #[must_use]
    pub const fn name(s: u8) -> &'static str {
        match s {
            EXPIRED => "expired",
            RETRIEVED => "retrieved",
            REJECTED => "rejected",
            DEFERRED => "deferred",
            UNRECOGNISED => "unrecognised",
            _ => "an unknown status",
        }
    }
}

/// `X-Mms-MMS-Version` 1.0 (ENC §7.2.21: a short integer, major in bits 6–4, minor in 3–0).
pub const VERSION_1_0: u8 = 0x90;
/// `X-Mms-Response-Status` Ok (ENC §7.2.27).
pub const RESPONSE_OK: u8 = 0x80;
/// `X-Mms-Message-Class` Personal (ENC §7.2.18).
pub const CLASS_PERSONAL: u8 = 0x80;
/// A PDU's content type (well-known WSP type [`wsph::MMS_MESSAGE`]).
pub const MEDIA: &str = "application/vnd.wap.mms-message";
/// The SMIL media type, written as text (no well-known WSP number).
pub const SMIL: &str = "application/smil";

/// WSP header fields a part carries (WAP-230 table 39; `Content-ID` encoding version 1.3).
mod part_field {
    /// `Content-Location`.
    pub(super) const CONTENT_LOCATION: u8 = 0x0E;
    /// `Content-ID`.
    pub(super) const CONTENT_ID: u8 = 0x40;
}

/// Well-known content type parameters (WAP-230 table 38).
mod param {
    /// `charset`.
    pub(super) const CHARSET: u8 = 0x01;
    /// `name` (encoding 1.1).
    pub(super) const NAME: u8 = 0x05;
    /// `filename` (encoding 1.1).
    pub(super) const FILENAME: u8 = 0x06;
    /// `type` (a multipart's, encoding 1.2).
    pub(super) const TYPE: u8 = 0x09;
    /// `start` (encoding 1.2).
    pub(super) const START: u8 = 0x0A;
    /// `name` (encoding 1.4, a text value).
    pub(super) const NAME_14: u8 = 0x17;
    /// `filename` (encoding 1.4, a text value).
    pub(super) const FILENAME_14: u8 = 0x18;
}

/// One part of a message's body.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Part {
    /// Media type, with `charset` when given (`text/plain; charset=utf-8`).
    pub content_type: String,
    /// Name: the `Content-Location`, else the content type's `name` or `filename`.
    pub name: String,
    /// `Content-ID` without angle brackets; empty for none.
    pub content_id: String,
    /// The data.
    pub data: Vec<u8>,
}

impl Part {
    /// The media type without parameters, lower case.
    #[must_use]
    pub fn media(&self) -> String {
        self.content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    }
}

/// A PDU as read: the headers the MMSC uses and the body's parts.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Pdu {
    /// `X-Mms-Message-Type` ([`ty`]).
    pub kind: u8,
    /// `X-Mms-Transaction-Id`.
    pub tid: String,
    /// `X-Mms-MMS-Version`, as encoded ([`VERSION_1_0`]).
    pub version: u8,
    /// `From` address; empty for the insert-address token or none.
    pub from: String,
    /// `To` addresses.
    pub to: Vec<String>,
    /// `Cc`.
    pub cc: Vec<String>,
    /// `Bcc`.
    pub bcc: Vec<String>,
    /// `Subject`.
    pub subject: String,
    /// `X-Mms-Status` (0: none).
    pub status: u8,
    /// `X-Mms-Content-Location`.
    pub location: String,
    /// `X-Mms-Message-Size` (0: none).
    pub size: u32,
    /// The body's media type; empty when there is no body.
    pub content_type: String,
    /// The body's parts.
    pub parts: Vec<Part>,
}

// --- reading ----------------------------------------------------------------------------------------------------------

/// A NUL-terminated text string at `*k` (WAP-230 §8.4.2.1), a leading quote (0x7F or `"`) dropped; `None` without
/// the NUL.
fn text(b: &[u8], k: &mut usize) -> Option<String> {
    let rest = b.get(*k..)?;
    let n = rest.iter().position(|&c| c == 0)?;
    let mut s = &rest[..n];
    if matches!(s.first(), Some(0x7F | b'"')) {
        s = &s[1..];
    }
    *k += n + 1;
    Some(String::from_utf8_lossy(s).into_owned())
}

/// An integer value at `*k` (WAP-230 §8.4.2.3). `None` for a long integer of 0 or more than 30 octets; past four
/// octets the last four count (wsph's `integer` keeps the first four).
fn integer(b: &[u8], k: &mut usize) -> Option<u32> {
    let c = *b.get(*k)?;
    if c >= 0x80 {
        *k += 1;
        return Some(u32::from(c & 0x7F));
    }
    let n = usize::from(c);
    if n == 0 || n > 30 {
        return None;
    }
    let o = b.get(*k + 1..*k + 1 + n)?;
    *k += 1 + n;
    Some(o.iter().fold(0u32, |v, &x| (v << 8) | u32::from(x)))
}

/// Steps over one value at `*k`, whatever its form.
fn skip_value(b: &[u8], k: &mut usize) -> Option<()> {
    let c = *b.get(*k)?;
    match c {
        0..=31 => {
            let n = wsph::value_length(b, k)?;
            *k = k.checked_add(n).filter(|&e| e <= b.len())?;
        }
        32..=127 => {
            text(b, k)?;
        }
        _ => *k += 1,
    }
    Some(())
}

/// An encoded string value at `*k` (ENC §7.2.9): a text, or a value length, a charset and a text.
fn encoded_string(b: &[u8], k: &mut usize) -> Option<String> {
    let c = *b.get(*k)?;
    if c > 31 {
        return text(b, k);
    }
    let n = wsph::value_length(b, k)?;
    let end = k.checked_add(n).filter(|&e| e <= b.len())?;
    integer(b, k)?;
    let s = text(b, k).unwrap_or_default();
    *k = end;
    Some(s)
}

/// An address without its type suffix: `+15551234/TYPE=PLMN` → `+15551234`.
fn address(s: &str) -> String {
    match s.find("/TYPE=") {
        Some(i) => String::from(&s[..i]),
        None => String::from(s),
    }
}

/// A content type as read: media type, charset, and the `name` or `filename` parameter.
#[derive(Default)]
struct ContentType {
    media: String,
    charset: String,
    name: String,
}

impl ContentType {
    fn full(&self) -> String {
        if self.charset.is_empty() {
            self.media.clone()
        } else {
            alloc::format!("{}; charset={}", self.media, self.charset)
        }
    }
}

/// A content type at `*k` (WAP-230 §8.4.2.24); a multipart's `type` and `start` are skipped (parts are read in order).
fn content_type(b: &[u8], k: &mut usize) -> Option<ContentType> {
    let c = *b.get(*k)?;
    let mut ct = ContentType::default();
    if c >= 0x80 {
        *k += 1;
        ct.media = String::from(wsph::content_type_name(c & 0x7F).unwrap_or("application/octet-stream"));
        return Some(ct);
    }
    if c > 31 {
        ct.media = text(b, k)?.to_ascii_lowercase();
        return Some(ct);
    }
    let n = wsph::value_length(b, k)?;
    let end = k.checked_add(n).filter(|&e| e <= b.len())?;
    let m = *b.get(*k)?;
    if m >= 0x80 {
        *k += 1;
        ct.media = String::from(wsph::content_type_name(m & 0x7F).unwrap_or("application/octet-stream"));
    } else if m <= 30 {
        // a media type as a long integer: no well-known number known here
        integer(b, k)?;
        ct.media = String::from("application/octet-stream");
    } else {
        ct.media = text(b, k)?.to_ascii_lowercase();
    }
    while *k < end {
        let p = b[*k];
        if p >= 0x80 {
            *k += 1;
            match p & 0x7F {
                param::CHARSET => {
                    if b.get(*k) == Some(&0x80) {
                        *k += 1;
                    } else {
                        ct.charset = wsph::charset_name(integer(b, k)?);
                    }
                }
                param::NAME | param::FILENAME | param::NAME_14 | param::FILENAME_14 => {
                    let v = text(b, k)?;
                    if ct.name.is_empty() {
                        ct.name = v;
                    }
                }
                param::START => {
                    text(b, k)?;
                }
                param::TYPE => {
                    skip_value(b, k)?;
                }
                _ => skip_value(b, k)?,
            }
        } else {
            // an untyped parameter: a token text and its value
            let name = text(b, k)?;
            let v = if b.get(*k).is_some_and(|&x| !(32..0x80).contains(&x)) {
                integer(b, k).map(|v| alloc::format!("{v}")).unwrap_or_default()
            } else {
                text(b, k)?
            };
            if name.eq_ignore_ascii_case("charset") {
                ct.charset = v.to_ascii_lowercase();
            } else if name.eq_ignore_ascii_case("name") && ct.name.is_empty() {
                ct.name = v;
            }
        }
    }
    *k = end;
    Some(ct)
}

/// The parts of the multipart `b` (WAP-230 §8.5).
fn multipart(b: &[u8]) -> Option<Vec<Part>> {
    let mut k = 0usize;
    let n = wsph::uintvar(b, &mut k)?;
    let mut parts = Vec::new();
    for _ in 0..n.min(crate::mms::PARTS_MAX as u32) {
        let hlen = wsph::uintvar(b, &mut k)? as usize;
        let dlen = wsph::uintvar(b, &mut k)? as usize;
        let hend = k.checked_add(hlen).filter(|&e| e <= b.len())?;
        let dend = hend.checked_add(dlen).filter(|&e| e <= b.len())?;
        let h = &b[k..hend];
        let mut j = 0usize;
        let ct = content_type(h, &mut j)?;
        let mut part = Part {
            content_type: ct.full(),
            name: ct.name,
            content_id: String::new(),
            data: b[hend..dend].to_vec(),
        };
        while j < h.len() {
            let f = h[j];
            if f >= 0x80 {
                j += 1;
                match f & 0x7F {
                    part_field::CONTENT_LOCATION => {
                        let v = text(h, &mut j)?;
                        if !v.is_empty() {
                            part.name = v;
                        }
                    }
                    part_field::CONTENT_ID => {
                        part.content_id = String::from(text(h, &mut j)?.trim_matches(|c| c == '<' || c == '>'));
                    }
                    _ => skip_value(h, &mut j)?,
                }
            } else if f >= 32 {
                text(h, &mut j)?;
                skip_value(h, &mut j)?;
            } else {
                // a code page shift: the rest of this part's headers is not read
                break;
            }
        }
        parts.push(part);
        k = dend;
    }
    Some(parts)
}

/// Reads a PDU; `None` if it does not start with the message type or a field is malformed.
#[must_use]
pub fn read(b: &[u8]) -> Option<Pdu> {
    if b.first() != Some(&(0x80 | field::MESSAGE_TYPE)) {
        return None;
    }
    let mut p = Pdu::default();
    let mut k = 0usize;
    while k < b.len() {
        let f = b[k];
        if f < 0x80 {
            // an application header: its name and value as texts
            text(b, &mut k)?;
            text(b, &mut k)?;
            continue;
        }
        k += 1;
        match f & 0x7F {
            field::MESSAGE_TYPE => {
                p.kind = *b.get(k)?;
                k += 1;
            }
            field::TRANSACTION_ID => p.tid = text(b, &mut k)?,
            field::MMS_VERSION => {
                p.version = *b.get(k)?;
                k += 1;
            }
            field::FROM => {
                let n = wsph::value_length(b, &mut k)?;
                let end = k.checked_add(n).filter(|&e| e <= b.len())?;
                if b.get(k) == Some(&0x80) {
                    let mut j = k + 1;
                    p.from = address(&encoded_string(b, &mut j)?);
                }
                k = end;
            }
            field::TO => p.to.push(address(&encoded_string(b, &mut k)?)),
            field::CC => p.cc.push(address(&encoded_string(b, &mut k)?)),
            field::BCC => p.bcc.push(address(&encoded_string(b, &mut k)?)),
            field::SUBJECT => p.subject = encoded_string(b, &mut k)?,
            field::STATUS => {
                p.status = *b.get(k)?;
                k += 1;
            }
            field::CONTENT_LOCATION => p.location = text(b, &mut k)?,
            field::MESSAGE_SIZE => p.size = integer(b, &mut k)?,
            field::CONTENT_TYPE => {
                let ct = content_type(b, &mut k)?;
                p.content_type = ct.media.clone();
                p.parts = if p.content_type.starts_with("application/vnd.wap.multipart.") {
                    multipart(b.get(k..)?)?
                } else {
                    // a single part (ENC §6.1: a body need not be a multipart)
                    alloc::vec![Part {
                        content_type: ct.full(),
                        name: ct.name,
                        content_id: String::new(),
                        data: b[k..].to_vec(),
                    }]
                };
                return Some(p);
            }
            _ => skip_value(b, &mut k)?,
        }
    }
    Some(p)
}

// --- writing ----------------------------------------------------------------------------------------------------------

/// An encoded string value (ENC §7.2.9): ASCII as a text string, else with the charset UTF-8.
fn put_encoded(o: &mut Vec<u8>, s: &str) {
    if s.is_ascii() {
        put_text(o, s);
        return;
    }
    let mut v = alloc::vec![0x80 | 106];
    put_text(&mut v, s);
    wsph::put_value_length(o, v.len());
    o.extend(v);
}

/// An address as phones take it: a number gets `/TYPE=PLMN` (ENC §8); an e-mail address goes as is.
fn put_address(o: &mut Vec<u8>, a: &str) {
    if a.contains('@') || a.contains("/TYPE=") {
        put_encoded(o, a);
    } else {
        put_encoded(o, &alloc::format!("{a}/TYPE=PLMN"));
    }
}

/// A long integer (WAP-230 §8.4.2.1): length, then big-endian octets without leading zeros.
fn put_long(o: &mut Vec<u8>, v: u64) {
    let b = v.to_be_bytes();
    let skip = b.iter().take_while(|&&x| x == 0).count().min(7);
    o.push((8 - skip) as u8);
    o.extend_from_slice(&b[skip..]);
}

/// The common headers: type, transaction id (if any), version 1.0.
fn head(kind: u8, tid: &str) -> Vec<u8> {
    let mut o = alloc::vec![0x80 | field::MESSAGE_TYPE, kind];
    if !tid.is_empty() {
        o.push(0x80 | field::TRANSACTION_ID);
        put_text(&mut o, tid);
    }
    o.extend_from_slice(&[0x80 | field::MMS_VERSION, VERSION_1_0]);
    o
}

/// `From`, address present.
fn put_from(o: &mut Vec<u8>, from: &str) {
    let mut v = alloc::vec![0x80];
    put_address(&mut v, from);
    o.push(0x80 | field::FROM);
    wsph::put_value_length(o, v.len());
    o.extend(v);
}

/// `m-send-conf` (ENC §6.1.2) with status `response` ([`RESPONSE_OK`]).
#[must_use]
pub fn send_conf(tid: &str, response: u8, message_id: &str) -> Vec<u8> {
    let mut o = head(ty::SEND_CONF, tid);
    o.extend_from_slice(&[0x80 | field::RESPONSE_STATUS, response]);
    if !message_id.is_empty() {
        o.push(0x80 | field::MESSAGE_ID);
        put_text(&mut o, message_id);
    }
    o
}

/// `m-notification-ind` (ENC §6.2), class Personal.
#[must_use]
pub fn notification(tid: &str, from: &str, subject: &str, size: u32, expiry_s: u32, location: &str) -> Vec<u8> {
    let mut o = head(ty::NOTIFICATION_IND, tid);
    if !from.is_empty() {
        put_from(&mut o, from);
    }
    if !subject.is_empty() {
        o.push(0x80 | field::SUBJECT);
        put_encoded(&mut o, subject);
    }
    o.extend_from_slice(&[0x80 | field::MESSAGE_CLASS, CLASS_PERSONAL]);
    o.push(0x80 | field::MESSAGE_SIZE);
    put_long(&mut o, u64::from(size));
    // relative expiry: the token 0x81, then the seconds as a long integer
    let mut e = alloc::vec![0x81];
    put_long(&mut e, u64::from(expiry_s));
    o.push(0x80 | field::EXPIRY);
    wsph::put_value_length(&mut o, e.len());
    o.extend(e);
    o.push(0x80 | field::CONTENT_LOCATION);
    put_text(&mut o, location);
    o
}

/// A part's content type (WAP-230 §8.4.2.24): a well-known type by number, else text; the general form when the part
/// has a charset or name.
fn put_part_type(o: &mut Vec<u8>, p: &Part) {
    let media = p.media();
    let charset = p
        .content_type
        .split(';')
        .skip(1)
        .find_map(|x| {
            let (k, v) = x.split_once('=')?;
            k.trim()
                .eq_ignore_ascii_case("charset")
                .then(|| String::from(v.trim().trim_matches('"')))
        })
        .unwrap_or_default();
    let mut v = Vec::new();
    match wsph::content_type_code(&media) {
        Some(c) => v.push(0x80 | c),
        None => put_text(&mut v, &media),
    }
    if !charset.is_empty()
        && let Some(mib) = wsph::charset_mib(&charset)
    {
        v.push(0x80 | param::CHARSET);
        wsph::put_integer(&mut v, mib);
    }
    if !p.name.is_empty() {
        v.push(0x80 | param::NAME);
        put_text(&mut v, &p.name);
    }
    if charset.is_empty() && p.name.is_empty() {
        // the constrained form: the media type alone
        o.extend(v);
        return;
    }
    wsph::put_value_length(o, v.len());
    o.extend(v);
}

/// `parts` as a WSP multipart (WAP-230 §8.5).
fn put_multipart(parts: &[Part]) -> Vec<u8> {
    let mut o = Vec::new();
    wsph::put_uintvar(&mut o, parts.len() as u32);
    for p in parts {
        let mut h = Vec::new();
        put_part_type(&mut h, p);
        if !p.name.is_empty() {
            h.push(0x80 | part_field::CONTENT_LOCATION);
            put_text(&mut h, &p.name);
        }
        if !p.content_id.is_empty() {
            h.extend_from_slice(&[0x80 | part_field::CONTENT_ID, b'"']);
            h.extend(alloc::format!("<{}>", p.content_id).bytes().filter(|&c| c != 0));
            h.push(0);
        }
        wsph::put_uintvar(&mut o, h.len() as u32);
        wsph::put_uintvar(&mut o, p.data.len() as u32);
        o.extend(h);
        o.extend_from_slice(&p.data);
    }
    o
}

/// The body's content type: `multipart.related` starting at the SMIL part if there is one, else `multipart.mixed`.
fn put_body_type(o: &mut Vec<u8>, parts: &[Part]) {
    match parts.iter().find(|p| p.media() == SMIL) {
        Some(s) => {
            let mut v = alloc::vec![0x80 | wsph::MULTIPART_RELATED, 0x80 | param::TYPE];
            put_text(&mut v, SMIL);
            if !s.content_id.is_empty() {
                v.push(0x80 | param::START);
                put_text(&mut v, &alloc::format!("<{}>", s.content_id));
            }
            wsph::put_value_length(o, v.len());
            o.extend(v);
        }
        None => o.push(0x80 | wsph::MULTIPART_MIXED),
    }
}

/// What `m-retrieve-conf` carries besides its parts.
#[derive(Clone, Copy, Debug)]
pub struct Envelope<'a> {
    /// Transaction id; empty for none.
    pub tid: &'a str,
    /// `Message-ID`.
    pub message_id: &'a str,
    /// `Date`, written as given (the format counts seconds since 1970-01-01).
    pub date: u64,
    /// `From`.
    pub from: &'a str,
    /// `To`.
    pub to: &'a [String],
    /// `Subject`.
    pub subject: &'a str,
}

/// `m-retrieve-conf` (ENC §6.3).
#[must_use]
pub fn retrieve_conf(e: &Envelope<'_>, parts: &[Part]) -> Vec<u8> {
    let mut o = head(ty::RETRIEVE_CONF, e.tid);
    if !e.message_id.is_empty() {
        o.push(0x80 | field::MESSAGE_ID);
        put_text(&mut o, e.message_id);
    }
    o.push(0x80 | field::DATE);
    put_long(&mut o, e.date);
    if !e.from.is_empty() {
        put_from(&mut o, e.from);
    }
    for t in e.to {
        o.push(0x80 | field::TO);
        put_address(&mut o, t);
    }
    if !e.subject.is_empty() {
        o.push(0x80 | field::SUBJECT);
        put_encoded(&mut o, e.subject);
    }
    o.push(0x80 | field::CONTENT_TYPE);
    put_body_type(&mut o, parts);
    o.extend(put_multipart(parts));
    o
}

/// `m-send-req` (ENC §6.1.1) as a phone sends it, for tests.
#[must_use]
pub fn send_req(tid: &str, to: &[String], subject: &str, parts: &[Part]) -> Vec<u8> {
    let mut o = head(ty::SEND_REQ, tid);
    o.extend_from_slice(&[0x80 | field::FROM, 0x01, 0x81]);
    for t in to {
        o.push(0x80 | field::TO);
        put_address(&mut o, t);
    }
    if !subject.is_empty() {
        o.push(0x80 | field::SUBJECT);
        put_encoded(&mut o, subject);
    }
    o.push(0x80 | field::CONTENT_TYPE);
    put_body_type(&mut o, parts);
    o.extend(put_multipart(parts));
    o
}

/// `m-notifyresp-ind` (ENC §6.2) as a phone sends it, for the module tests.
#[cfg(test)]
#[must_use]
pub(crate) fn notifyresp(tid: &str, status: u8) -> Vec<u8> {
    let mut o = head(ty::NOTIFYRESP_IND, tid);
    o.extend_from_slice(&[0x80 | field::STATUS, status]);
    o
}
