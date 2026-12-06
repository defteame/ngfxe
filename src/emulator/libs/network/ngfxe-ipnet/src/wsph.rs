// SPDX-License-Identifier: MPL-2.0

//! WSP's binary headers (WAP-230 §8.4) read into `Name: value` text, so the gateway treats a WSP browser's request
//! like an HTTP one, and the few headers a reply needs, written. Also the capabilities a Connect proposes (§8.3), and
//! WAP-230's primitives shared with the MMS PDUs ([`crate::mms::pdu`]) and `ngfxe-vnet`'s WAP push.
//!
//! **Reading**: a well-known field (a short integer, table 39) or a text name, then a value (a short integer, a text
//! string, or a length and its data, §8.4.1.2). Known numbers become names: content types by WINA's table, charsets by
//! MIBenum (else `mib<n>`), languages by ISO 639 (else `lang<n>`), `q` parameters as `;q=0.x`. A code page shift
//! (0x7F, or 0x01–0x1F) ends the reading \[S: only the default code page is known\].
//!
//! These readers never refuse a header: a text without its NUL runs to the end, an integer of no octets is 0 and one
//! of more than four keeps its first four, a value that does not read is 0 or empty. The MMS PDU readers are strict.
//! The uintvar reader takes at most five octets; the WBMP readers in `ngfxe-transcode` and `ngfxe-content` take four.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// A uintvar (WAP-230 §8.1.2) at `*k`, `*k` moved past it.
pub fn uintvar(p: &[u8], k: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..5 {
        let b = *p.get(*k)?;
        *k += 1;
        v = (v << 7) | u32::from(b & 0x7F);
        if b & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// Writes `v` as a uintvar.
pub fn put_uintvar(o: &mut Vec<u8>, v: u32) {
    let mut n = 1;
    while n < 5 && v >> (7 * n) != 0 {
        n += 1;
    }
    for i in (0..n).rev() {
        o.push(((v >> (7 * i)) & 0x7F) as u8 | if i != 0 { 0x80 } else { 0 });
    }
}

/// Well-known number of `application/vnd.wap.multipart.mixed`: a message body without a start part.
pub(crate) const MULTIPART_MIXED: u8 = 0x23;
/// … of `application/vnd.wap.multipart.related`: a message body with a start part.
pub(crate) const MULTIPART_RELATED: u8 = 0x33;
/// … of `application/vnd.wap.connectivity-wbxml`: a client provisioning document (OMA-WAP-ProvCont Appendix C).
pub const CONNECTIVITY_WBXML: u8 = 0x36;
/// … of `application/vnd.wap.mms-message`: an MMS PDU.
pub const MMS_MESSAGE: u8 = 0x3E;

/// Well-known content types (WINA's assignments, the OMNA registry of WSP content type numbers \[R\]).
const CONTENT_TYPES: &[(u8, &str)] = &[
    (0x00, "*/*"),
    (0x01, "text/*"),
    (0x02, "text/html"),
    (0x03, "text/plain"),
    (0x06, "text/x-vcalendar"),
    (0x07, "text/x-vcard"),
    (0x08, "text/vnd.wap.wml"),
    (0x09, "text/vnd.wap.wmlscript"),
    (0x0C, "multipart/mixed"),
    (0x0D, "multipart/form-data"),
    (0x10, "application/*"),
    (0x11, "application/java-vm"),
    (0x12, "application/x-www-form-urlencoded"),
    (0x14, "application/vnd.wap.wmlc"),
    (0x15, "application/vnd.wap.wmlscriptc"),
    (0x17, "application/vnd.wap.uaprof"),
    (0x18, "application/vnd.wap.wtls-ca-certificate"),
    (0x19, "application/vnd.wap.wtls-user-certificate"),
    (0x1A, "application/x-x509-ca-cert"),
    (0x1B, "application/x-x509-user-cert"),
    (0x1C, "image/*"),
    (0x1D, "image/gif"),
    (0x1E, "image/jpeg"),
    (0x1F, "image/tiff"),
    (0x20, "image/png"),
    (0x21, "image/vnd.wap.wbmp"),
    (0x22, "application/vnd.wap.multipart.*"),
    (MULTIPART_MIXED, "application/vnd.wap.multipart.mixed"),
    (0x24, "application/vnd.wap.multipart.form-data"),
    (0x26, "application/vnd.wap.multipart.alternative"),
    (0x27, "application/xml"),
    (0x28, "text/xml"),
    (0x29, "application/vnd.wap.wbxml"),
    (0x2D, "text/vnd.wap.si"),
    (0x2E, "application/vnd.wap.sic"),
    (0x2F, "text/vnd.wap.sl"),
    (0x30, "application/vnd.wap.slc"),
    (MULTIPART_RELATED, "application/vnd.wap.multipart.related"),
    (CONNECTIVITY_WBXML, "application/vnd.wap.connectivity-wbxml"),
    (0x3B, "application/xhtml+xml"),
    (0x3D, "text/css"),
    (MMS_MESSAGE, "application/vnd.wap.mms-message"),
    (0x45, "application/vnd.wap.xhtml+xml"),
    (0x48, "application/vnd.oma.drm.message"),
    (0x49, "application/vnd.oma.drm.content"),
    (0x4F, "audio/*"),
    (0x50, "video/*"),
    (0x5A, "application/octet-stream"),
];

/// The name of the well-known content type `n`.
#[must_use]
pub fn content_type_name(n: u8) -> Option<&'static str> {
    CONTENT_TYPES.iter().find(|&&(k, _)| k == n).map(|&(_, s)| s)
}

/// The well-known number of the content type `t` (parameters ignored).
#[must_use]
pub fn content_type_code(t: &str) -> Option<u8> {
    let t = t.split(';').next().unwrap_or("").trim();
    CONTENT_TYPES
        .iter()
        .find(|&&(_, s)| s.eq_ignore_ascii_case(t))
        .map(|&(k, _)| k)
}

/// Header field names (WAP-230 table 39).
const FIELDS: &[(u8, &str)] = &[
    (0x00, "Accept"),
    (0x01, "Accept-Charset"),
    (0x02, "Accept-Encoding"),
    (0x03, "Accept-Language"),
    (0x04, "Accept-Ranges"),
    (0x05, "Age"),
    (0x06, "Allow"),
    (0x07, "Authorization"),
    (0x08, "Cache-Control"),
    (0x09, "Connection"),
    (0x0B, "Content-Encoding"),
    (0x0C, "Content-Language"),
    (0x0D, "Content-Length"),
    (0x0E, "Content-Location"),
    (0x11, "Content-Type"),
    (0x12, "Date"),
    (0x13, "Etag"),
    (0x14, "Expires"),
    (0x15, "From"),
    (0x16, "Host"),
    (0x17, "If-Modified-Since"),
    (0x19, "If-None-Match"),
    (0x1C, "Location"),
    (0x1D, "Last-Modified"),
    (0x1F, "Pragma"),
    (0x21, "Proxy-Authorization"),
    (0x24, "Referer"),
    (0x26, "Server"),
    (0x29, "User-Agent"),
    (0x2A, "Vary"),
    (0x2B, "Via"),
    (0x2F, "X-Wap-Application-Id"),
    (0x32, "Accept-Application"),
    (0x33, "Bearer-Indication"),
    (0x35, "Profile"),
    (0x36, "Profile-Diff"),
    (0x38, "Expect"),
    (0x39, "TE"),
    (0x3B, "Accept-Charset"),
    (0x3C, "Accept-Encoding"),
    (0x3D, "Cache-Control"),
    (0x3F, "X-Wap-Tod"),
    (0x41, "Set-Cookie"),
    (0x42, "Cookie"),
    (0x43, "Encoding-Version"),
    (0x47, "Cache-Control"),
];

fn field_name(n: u8) -> String {
    FIELDS
        .iter()
        .find(|&&(k, _)| k == n)
        .map_or_else(|| format!("X-Field-{n:02X}"), |&(_, s)| String::from(s))
}

/// The well-known number of the field `name`.
#[must_use]
pub fn field_code(name: &str) -> Option<u8> {
    FIELDS
        .iter()
        .find(|&&(_, s)| s.eq_ignore_ascii_case(name))
        .map(|&(k, _)| k)
}

/// A text string at `*k`, to its NUL or the end, a leading `"` or 0x7F dropped.
fn text(p: &[u8], k: &mut usize) -> String {
    let start = *k;
    let end = p[start..].iter().position(|&c| c == 0).map_or(p.len(), |e| start + e);
    *k = (end + 1).min(p.len());
    let mut s = &p[start..end];
    if let [b'"' | 0x7F, rest @ ..] = s {
        s = rest;
    }
    String::from_utf8_lossy(s).into_owned()
}

/// A charset's name in Accept-Charset: 0 is `*` (Any-charset, WAP-230 §8.4.2.8), any other its [`charset_name`].
fn accept_charset(n: u32) -> String {
    if n == 0 { String::from("*") } else { charset_name(n) }
}

/// The charsets sites serve, by MIBenum (IANA's character sets registry \[R\]; WSP's well-known charset values,
/// WAP-230 §8.4.2.8). Each name and each number appears once.
const CHARSETS: &[(&str, u32)] = &[
    ("us-ascii", 3),
    ("iso-8859-1", 4),
    ("iso-8859-2", 5),
    ("iso-8859-5", 8),
    ("iso-8859-7", 10),
    ("iso-8859-9", 12),
    ("shift_jis", 17),
    ("euc-jp", 18),
    ("euc-kr", 38),
    ("utf-8", 106),
    ("iso-8859-15", 111),
    ("iso-10646-ucs-2", 1000),
    ("utf-16", 1015),
    ("gb2312", 2025),
    ("big5", 2026),
    ("koi8-r", 2084),
    ("koi8-u", 2088),
    ("windows-1250", 2250),
    ("windows-1251", 2251),
    ("windows-1252", 2252),
    ("windows-1253", 2253),
    ("windows-1254", 2254),
    ("windows-1255", 2255),
    ("windows-1256", 2256),
    ("windows-1257", 2257),
];

/// The MIBenum of charset `name` (from `CHARSETS`).
#[must_use]
pub fn charset_mib(name: &str) -> Option<u32> {
    CHARSETS
        .iter()
        .find(|&&(n, _)| n.eq_ignore_ascii_case(name))
        .map(|&(_, k)| k)
}

/// The name of charset number `mib`, or `mib<n>` if the table lacks it.
pub(crate) fn charset_name(mib: u32) -> String {
    CHARSETS
        .iter()
        .find(|&&(_, k)| k == mib)
        .map_or_else(|| format!("mib{mib}"), |&(n, _)| String::from(n))
}

/// `v` as a short integer (WAP-230 §8.4.2.1): its seven low bits, bit 7 set.
#[must_use]
pub const fn short(v: u8) -> u8 {
    0x80 | (v & 0x7F)
}

/// Writes `v` as an integer value (WAP-230 §8.4.2.3): a short integer below 128, else a long one (length, octets).
pub fn put_integer(o: &mut Vec<u8>, v: u32) {
    if v < 0x80 {
        o.push(short(v as u8));
        return;
    }
    let b = v.to_be_bytes();
    let skip = b.iter().take_while(|&&x| x == 0).count();
    o.push((4 - skip) as u8);
    o.extend_from_slice(&b[skip..]);
}

/// Writes `s` as a text string (WAP-230 §8.4.2.1): the quote 0x7F before a first octet of 128 or more (else it reads
/// as a short integer), inner NULs dropped, then the terminating NUL.
pub(crate) fn put_text(o: &mut Vec<u8>, s: &str) {
    if s.as_bytes().first().is_some_and(|&c| c >= 0x80) {
        o.push(0x7F);
    }
    o.extend(s.bytes().filter(|&c| c != 0));
    o.push(0);
}

/// A value length at `*k` (WAP-230 §8.4.2.2: one octet up to 30, else the length quote 31 and a uintvar), `*k` moved
/// past it. `None` at the end, on a first octet above 31 (another value form; `*k` still moves past it), or on an
/// unterminated uintvar.
pub(crate) fn value_length(p: &[u8], k: &mut usize) -> Option<usize> {
    let c = *p.get(*k)?;
    *k += 1;
    match c {
        0..=30 => Some(usize::from(c)),
        31 => uintvar(p, k).map(|v| v as usize),
        _ => None,
    }
}

/// Writes a value length (WAP-230 §8.4.2.2).
pub fn put_value_length(o: &mut Vec<u8>, n: usize) {
    if n <= 30 {
        o.push(n as u8);
    } else {
        o.push(31);
        put_uintvar(o, n as u32);
    }
}

fn language(n: u32) -> String {
    match n {
        0x19 => String::from("en"),
        0 => String::from("*"),
        n => format!("lang{n}"),
    }
}

/// A q-value (§8.4.2.3): `1..100` is `0.00…0.99` by 0.01, `101..1099` by 0.001.
fn q(v: u32) -> String {
    match v {
        1..=100 => format!("0.{:02}", v - 1),
        101..=1099 => format!("0.{:03}", v - 100),
        _ => String::from("1"),
    }
}

/// An integer value (short or long) at `*k`; a long one of no octets is 0, one of more than four keeps its first four.
fn integer(p: &[u8], k: &mut usize) -> Option<u32> {
    let b = *p.get(*k)?;
    if b & 0x80 != 0 {
        *k += 1;
        return Some(u32::from(b & 0x7F));
    }
    if b <= 30 {
        let n = usize::from(b);
        let d = p.get(*k + 1..*k + 1 + n)?;
        *k += 1 + n;
        return Some(d.iter().take(4).fold(0u32, |a, &c| (a << 8) | u32::from(c)));
    }
    None
}

/// A value's text for the field numbered `field`: `p[k..end]`.
fn value(field: u8, p: &[u8], mut k: usize, end: usize) -> String {
    let p = &p[..end.min(p.len())];
    let Some(&b) = p.get(k) else { return String::new() };
    let name_of = |n: u8| -> String {
        match field {
            0x00 | 0x11 => content_type_name(n).map_or_else(|| format!("type{n}"), String::from),
            0x01 | 0x3B => accept_charset(u32::from(n)),
            0x03 => language(u32::from(n)),
            0x02 | 0x3C => String::from(match n {
                0 => "gzip",
                1 => "compress",
                2 => "deflate",
                _ => "?",
            }),
            _ => format!("{n}"),
        }
    };
    if b >= 0x80 {
        return name_of(b & 0x7F);
    }
    if b >= 32 {
        return text(p, &mut k);
    }
    // a length, then a first element and its parameters
    let len = value_length(p, &mut k).unwrap_or(0);
    let stop = (k + len).min(p.len());
    let mut s = match p.get(k) {
        Some(&c) if c >= 0x80 => {
            k += 1;
            name_of(c & 0x7F)
        }
        Some(&c) if c >= 32 => text(p, &mut k),
        Some(_) => {
            let v = integer(p, &mut k).unwrap_or(0);
            match field {
                0x01 | 0x3B => accept_charset(v),
                0x03 => language(v),
                _ => format!("{v}"),
            }
        }
        None => String::new(),
    };
    // Accept-Charset, -Language and -Encoding general form: only a q-value follows (§8.4.2.8, .10, .9)
    if matches!(field, 0x01 | 0x3B | 0x03 | 0x3C) {
        if k < stop {
            let v = uintvar(p, &mut k).unwrap_or(0);
            s.push_str(";q=");
            s.push_str(&q(v));
        }
        return s;
    }
    // parameters: a well-known one (a short integer) or a text name, then its value
    while k < stop {
        let c = p[k];
        if c == 0x80 || c == 0x00 {
            // Q (a uintvar q-value), or its token form
            k += 1;
            let v = uintvar(p, &mut k).unwrap_or(0);
            s.push_str(";q=");
            s.push_str(&q(v));
        } else if c >= 0x80 {
            k += 1;
            let v = integer(p, &mut k)
                .map(|v| format!("{v}"))
                .unwrap_or_else(|| text(p, &mut k));
            s.push_str(&format!(";p{}={v}", c & 0x7F));
        } else if c >= 32 {
            let n = text(p, &mut k);
            let v = if p.get(k).is_some_and(|&x| x >= 0x80) {
                let x = p[k];
                k += 1;
                format!("{}", x & 0x7F)
            } else {
                text(p, &mut k)
            };
            s.push_str(&format!(";{n}={v}"));
        } else {
            break;
        }
    }
    s
}

/// Reads the headers in `p` as `(name, value)` text pairs.
#[must_use]
pub fn read(p: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut k = 0usize;
    while k < p.len() {
        let b = p[k];
        if b == 0x7F || (0x01..=0x1F).contains(&b) {
            break; // a code page shift
        }
        let (name, field) = if b >= 0x80 {
            k += 1;
            (field_name(b & 0x7F), b & 0x7F)
        } else {
            (text(p, &mut k), 0xFF)
        };
        // the value's extent
        let start = k;
        let Some(&v) = p.get(k) else { break };
        let end = if v >= 0x80 {
            k + 1
        } else if v >= 32 {
            p[k..].iter().position(|&c| c == 0).map_or(p.len(), |e| k + e + 1)
        } else {
            let mut j = k;
            let n = value_length(p, &mut j).unwrap_or(0);
            j + n
        };
        let val = if field == 0xFF {
            let mut j = start;
            text(p, &mut j)
        } else {
            value(field, p, start, end)
        };
        out.push((name, val));
        k = end.min(p.len()).max(start + 1);
    }
    out
}

/// A session's capabilities (§8.3.2) as proposed in a Connect.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Caps {
    /// Client-SDU-Size: the largest reply it takes (0: not proposed).
    pub client_sdu: u32,
    /// Server-SDU-Size: the largest request it sends.
    pub server_sdu: u32,
    /// Protocol options (the flags octet).
    pub options: u8,
    /// Maximum Outstanding Method Requests (WAP-230 §8.3.2.4).
    pub method_requests: u8,
    /// Maximum Outstanding Push Requests.
    pub push_requests: u8,
    /// Client-Message-Size.
    pub client_msg: u32,
    /// Server-Message-Size.
    pub server_msg: u32,
}

/// Reads the capabilities in `p` (each a length, an identifier, then its parameters).
#[must_use]
pub fn read_caps(p: &[u8]) -> Caps {
    let mut c = Caps::default();
    let mut k = 0usize;
    while k < p.len() {
        let Some(n) = uintvar(p, &mut k) else { break };
        let end = (k + n as usize).min(p.len());
        let Some(&id) = p.get(k) else { break };
        let mut j = k + 1;
        match id & 0x7F {
            0x00 => c.client_sdu = uintvar(p, &mut j).unwrap_or(0),
            0x01 => c.server_sdu = uintvar(p, &mut j).unwrap_or(0),
            0x02 => c.options = p.get(j).copied().unwrap_or(0),
            0x03 => c.method_requests = p.get(j).copied().unwrap_or(0),
            0x04 => c.push_requests = p.get(j).copied().unwrap_or(0),
            0x08 => c.client_msg = uintvar(p, &mut j).unwrap_or(0),
            0x09 => c.server_msg = uintvar(p, &mut j).unwrap_or(0),
            _ => {}
        }
        k = end;
    }
    c
}

/// The headers as one line for a trace: `Name: value | Name: value`.
#[must_use]
pub fn line(h: &[(String, String)]) -> String {
    let mut s = String::new();
    for (i, (n, v)) in h.iter().enumerate() {
        if i > 0 {
            s.push_str(" | ");
        }
        s.push_str(n);
        s.push_str(": ");
        s.push_str(v);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wap_230s_examples_read() {
        // §8.4.2.4's Accept: application/vnd.wap.wmlc as a short integer; a text header; a q-valued charset
        let p = [
            0x80, 0x94, // Accept: application/vnd.wap.wmlc
            0xA9, b'N', b'o', 0x00, // User-Agent: "No"
            0x81, 0x02, 0xEA, 0x33, // Accept-Charset: utf-8;q=0.50
            b'X', b'-', b'A', 0x00, b'b', 0x00, // X-A: b
            0x83, 0x99, // Accept-Language: en
        ];
        let h = read(&p);
        let h: Vec<(&str, &str)> = h.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(
            h,
            [
                ("Accept", "application/vnd.wap.wmlc"),
                ("User-Agent", "No"),
                ("Accept-Charset", "utf-8;q=0.50"),
                ("X-A", "b"),
                ("Accept-Language", "en"),
            ]
        );
    }

    #[test]
    fn uintvars_are_written_as_wap_192_and_wap_230_say() {
        let enc = |v| {
            let mut o = Vec::new();
            put_uintvar(&mut o, v);
            o
        };
        // WAP-192 §5.1's example (its mb_u_int32 is WSP's uintvar): 0xA0 is 0x81 0x20
        assert_eq!(enc(0xA0), [0x81, 0x20]);
        assert_eq!(enc(0), [0x00]);
        assert_eq!(enc(0x7F), [0x7F]);
        assert_eq!(enc(0x80), [0x81, 0x00]);
        assert_eq!(enc(106), [0x6A]);
        assert_eq!(enc(0x3FFF), [0xFF, 0x7F]);
        assert_eq!(enc(0x4000), [0x81, 0x80, 0x00]);
        assert_eq!(enc(u32::MAX), [0x8F, 0xFF, 0xFF, 0xFF, 0x7F]);
        for v in [0, 0x7F, 0x80, 0x3FFF, 0x4000, u32::MAX] {
            let o = enc(v);
            let mut k = 0;
            assert_eq!(uintvar(&o, &mut k), Some(v), "the reader's own");
            assert_eq!(k, o.len());
        }
    }

    #[test]
    fn integers_lengths_and_texts_are_written_as_wap_230_says() {
        let int = |v| {
            let mut o = Vec::new();
            put_integer(&mut o, v);
            o
        };
        assert_eq!(short(0x36), 0xB6);
        assert_eq!(int(106), [0xEA]);
        assert_eq!(int(127), [0xFF]);
        assert_eq!(int(128), [0x01, 0x80]);
        assert_eq!(int(2251), [0x02, 0x08, 0xCB]);
        let mut k = 0;
        assert_eq!(integer(&int(2251), &mut k), Some(2251), "the reader's own");
        let len = |n| {
            let mut o = Vec::new();
            put_value_length(&mut o, n);
            o
        };
        assert_eq!(len(30), [30]);
        assert_eq!(len(31), [31, 31]);
        assert_eq!(len(300), [31, 0x82, 0x2C]);
        for n in [0, 30, 31, 300] {
            let o = len(n);
            let mut k = 0;
            assert_eq!(value_length(&o, &mut k), Some(n), "the reader's own");
            assert_eq!(k, o.len());
        }
        let mut k = 0;
        assert_eq!(value_length(&[0x20], &mut k), None, "a text, not a length");
        assert_eq!(k, 1);
        let text = |s| {
            let mut o = Vec::new();
            put_text(&mut o, s);
            o
        };
        assert_eq!(text("ab"), b"ab\0");
        assert_eq!(text("a\0b"), b"ab\0", "a NUL inside dropped");
        assert_eq!(
            text("é"),
            [0x7F, 0xC3, 0xA9, 0x00],
            "quoted: 0xC3 would read as a short integer"
        );
        assert_eq!(charset_mib("UTF-8"), Some(106));
        assert_eq!(charset_mib("Windows-1251"), Some(2251));
        assert_eq!(charset_mib("x-mystery"), None);
    }

    /// The charset table reads both ways, each name and number once. Accept-Charset values read as names: windows-1251
    /// and utf-16 (long integers in the general form), Any-charset as `*`, a number outside the table as `mib<n>`.
    #[test]
    fn a_charsets_number_reads_as_its_name() {
        for (i, &(name, mib)) in CHARSETS.iter().enumerate() {
            assert_eq!(charset_mib(name), Some(mib), "{name}");
            assert_eq!(charset_name(mib), name, "{mib}");
            assert!(
                CHARSETS[..i]
                    .iter()
                    .all(|&(n, k)| k != mib && !n.eq_ignore_ascii_case(name)),
                "{name} {mib}: once"
            );
        }
        assert_eq!(charset_name(2027), "mib2027");
        let p = [
            0x81, 0x03, 0x02, 0x08, 0xCB, // Accept-Charset: windows-1251 (2251)
            0x81, 0x03, 0x02, 0x03, 0xF7, // Accept-Charset: utf-16 (1015)
            0x81, 0x80, // Accept-Charset: * (Any-charset)
            0x81, 0x03, 0x02, 0x07, 0xEB, // Accept-Charset: 2027, a number outside the table
        ];
        let h = read(&p);
        let v: Vec<&str> = h.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(v, ["windows-1251", "utf-16", "*", "mib2027"]);
    }

    #[test]
    fn capabilities_are_read() {
        // two capabilities (length, identifier, uintvar value): Client-SDU-Size 3,000, Server-SDU-Size 1,400
        let c = read_caps(&[3, 0x80, 0x97, 0x38, 3, 0x81, 0x8A, 0x78]);
        assert_eq!((c.client_sdu, c.server_sdu), (3000, 1400));
    }
}
