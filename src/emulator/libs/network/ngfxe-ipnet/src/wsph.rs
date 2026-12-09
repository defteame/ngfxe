// SPDX-License-Identifier: MPL-2.0

//! WSP's binary headers (WAP-230 §8.4) read into `Name: value` text, so the gateway treats a WSP browser's request
//! like an HTTP one, and the few headers a reply needs, written. Also the capabilities a Connect proposes (§8.3). The
//! encodings they share with the MMS PDUs and `ngfxe-vnet`'s WAP push are `ngfxe_media::wsp`'s.
//!
//! **Reading**: a well-known field (a short integer, table 39) or a text name, then a value (a short integer, a text
//! string, or a length and its data, §8.4.1.2). Known numbers become names: content types by WINA's table, charsets by
//! MIBenum (else `mib<n>`), languages by ISO 639 (else `lang<n>`), `q` parameters as `;q=0.x`. A code page shift
//! (0x7F, or 0x01–0x1F) ends the reading \[S: only the default code page is known\].
//!
//! These readers never refuse a header: a text without its NUL runs to the end, an integer of no octets is 0 and one
//! of more than four keeps its first four, a value that does not read is 0 or empty. The MMS PDU readers are strict.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::wsp::{charset_name, content_type_name, uintvar, value_length};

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

    /// Accept-Charset values read as names: windows-1251 and utf-16 (long integers in the general form), Any-charset as
    /// `*`, a number outside the table as `mib<n>`.
    #[test]
    fn a_charsets_number_reads_as_its_name() {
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
