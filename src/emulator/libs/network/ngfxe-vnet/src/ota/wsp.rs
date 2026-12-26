// SPDX-License-Identifier: MPL-2.0

//! The connectionless WSP Push PDU that carries a provisioning document to the phone's push port
//! (WAP-230-WSP-20010705-a: §8.2.4.1 the Push PDU, §8.4.2 the header encodings).

use alloc::vec::Vec;

use ngfxe_media::wsp::{put_long, put_uintvar, put_value_length, short};

/// The PDU type of Push (WAP-230 §8.2.1, Table 34).
pub const PDU_PUSH: u8 = 0x06;

/// The well-known parameter `Charset` (WAP-230 Table 38, 0x01).
pub const PARAM_CHARSET: u8 = 0x01;
/// The well-known parameter `SEC` (WAP-230 Table 38, 0x11; the provisioning bootstrap's security method).
pub const PARAM_SEC: u8 = 0x11;
/// The well-known parameter `MAC` (WAP-230 Table 38, 0x12).
pub const PARAM_MAC: u8 = 0x12;

/// A content type's media: a well-known code (WAP-230 Table 40) or extension media text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media<'a> {
    /// `Well-known-media`, a short integer.
    Known(u8),
    /// A registered number past the short integers, a long integer.
    Number(u16),
    /// `Extension-media`, a text string (NUL-terminated on the wire).
    Text(&'a [u8]),
}

/// A typed parameter's value: a short integer, or a text value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    /// A short integer (`Integer-value`'s short form).
    Short(u8),
    /// A text string (`Text-value`, NUL-terminated; none here starts at 128 or above, which would need a quote).
    Text(&'a [u8]),
}

/// The content-type value (WAP-230 §8.4.2.24): with parameters, the general form (`Value-length`, the media, then each
/// typed parameter `(Well-known-parameter-token, value)`); without, the media alone.
#[must_use]
pub fn content_type(media: Media<'_>, params: &[(u8, Value<'_>)]) -> Vec<u8> {
    let mut body = Vec::new();
    match media {
        Media::Known(c) => body.push(short(c)),
        Media::Number(n) => put_long(&mut body, u64::from(n)),
        Media::Text(t) => {
            body.extend_from_slice(t);
            body.push(0);
        }
    }
    if params.is_empty() {
        return body;
    }
    for &(p, v) in params {
        body.push(short(p));
        match v {
            Value::Short(x) => body.push(short(x)),
            Value::Text(t) => {
                body.extend_from_slice(t);
                body.push(0);
            }
        }
    }
    let mut out = Vec::with_capacity(body.len() + 3);
    put_value_length(&mut out, body.len());
    out.extend_from_slice(&body);
    out
}

/// The connectionless Push PDU (WAP-230 §8.2.4.1; §8.2.1 puts the transaction identifier first):
/// `[TID][0x06][HeadersLen: uintvar][ContentType][Headers][Data]`, `HeadersLen` counting the content type and headers.
#[must_use]
pub fn push(tid: u8, content_type: &[u8], headers: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + content_type.len() + headers.len() + data.len());
    out.push(tid);
    out.push(PDU_PUSH);
    put_uintvar(&mut out, (content_type.len() + headers.len()) as u32);
    out.extend_from_slice(content_type);
    out.extend_from_slice(headers);
    out.extend_from_slice(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_media_with_the_charset() {
        let ct = content_type(
            Media::Text(b"application/x-wap-prov.browser-settings"),
            &[(PARAM_CHARSET, Value::Short(106))],
        );
        // 39 characters, the NUL and the parameter's two octets: 42, length-quoted
        assert_eq!(&ct[..2], &[0x1F, 0x2A]);
        assert_eq!(&ct[ct.len() - 3..], &[0x00, 0x81, 0xEA]);
        assert_eq!(ct.len(), 2 + 42);
    }

    #[test]
    fn a_known_media_alone_and_with_short_length() {
        assert_eq!(content_type(Media::Known(0x36), &[]), [0xB6]);
        assert_eq!(
            content_type(Media::Known(0x36), &[(PARAM_SEC, Value::Short(1))]),
            [0x03, 0xB6, 0x91, 0x81]
        );
    }

    #[test]
    fn the_push_pdu() {
        let p = push(0x01, &[0xB6], &[], &[0xAA, 0xBB]);
        assert_eq!(p, [0x01, 0x06, 0x01, 0xB6, 0xAA, 0xBB]);
    }
}
