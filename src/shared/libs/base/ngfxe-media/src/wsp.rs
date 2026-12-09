// SPDX-License-Identifier: MPL-2.0

//! WSP's binary encodings (WAP-230 §8.4) that an MMS PDU ([`crate::mms`]), the operator's WAP gateway and its pushes
//! share: integers, lengths, texts, and the well-known numbers of content types and charsets.
//!
//! The uintvar reader takes at most five octets; the WBMP readers here and in `ngfxe-transcode` take four.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Moves `*k` past the octet it is at and gives the octet.
fn octet(p: &[u8], k: &mut usize) -> Option<u8> {
    let b = *p.get(*k)?;
    *k = k.checked_add(1)?;
    Some(b)
}

/// A uintvar (WAP-230 §8.1.2) at `*k`, `*k` moved past it.
pub fn uintvar(p: &[u8], k: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..5 {
        let b = octet(p, k)?;
        v = (v << 7) | u32::from(b & 0x7F);
        if b & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// Writes `v` as a uintvar.
pub fn put_uintvar(o: &mut Vec<u8>, v: u32) {
    // seven bits an octet from the highest that holds one, the high bit set on all but the last
    let shifts = [28u32, 21, 14, 7];
    for s in shifts {
        if v >> s != 0 {
            o.push(0x80 | ((v >> s) & 0x7F) as u8);
        }
    }
    o.push((v & 0x7F) as u8);
}

/// Well-known number of `application/vnd.wap.multipart.mixed`: a message body without a start part.
pub const MULTIPART_MIXED: u8 = 0x23;
/// … of `application/vnd.wap.multipart.related`: a message body with a start part.
pub const MULTIPART_RELATED: u8 = 0x33;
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
#[must_use]
pub fn charset_name(mib: u32) -> String {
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

/// Writes `v` as a long integer (WAP-230 §8.4.2.1): a count, then that many octets, the highest first and not 0.
pub fn put_long(o: &mut Vec<u8>, v: u64) {
    let b = v.to_be_bytes();
    let from = b.iter().position(|x| *x != 0).unwrap_or(7);
    let octets = b.get(from..).unwrap_or_default();
    o.push(octets.len() as u8);
    o.extend_from_slice(octets);
}

/// Writes `v` as an integer value (WAP-230 §8.4.2.3): a short integer below 128, else a long one (length, octets).
pub fn put_integer(o: &mut Vec<u8>, v: u32) {
    if v < 0x80 {
        o.push(short(v as u8));
    } else {
        put_long(o, u64::from(v));
    }
}

/// Writes `s` as a text string (WAP-230 §8.4.2.1): the quote 0x7F before a first octet of 128 or more (else it reads
/// as a short integer), inner NULs dropped, then the terminating NUL.
pub fn put_text(o: &mut Vec<u8>, s: &str) {
    if s.as_bytes().first().is_some_and(|&c| c >= 0x80) {
        o.push(0x7F);
    }
    o.extend(s.bytes().filter(|&c| c != 0));
    o.push(0);
}

/// A value length at `*k` (WAP-230 §8.4.2.2: one octet up to 30, else the length quote 31 and a uintvar), `*k` moved
/// past it. `None` at the end, on a first octet above 31 (another value form; `*k` still moves past it), or on an
/// unterminated uintvar.
pub fn value_length(p: &[u8], k: &mut usize) -> Option<usize> {
    match octet(p, k)? {
        c @ 0..=30 => Some(usize::from(c)),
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

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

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
        let long = |v| {
            let mut o = Vec::new();
            put_long(&mut o, v);
            o
        };
        assert_eq!(long(0), [1, 0]);
        assert_eq!(long(1_790_000_000), [4, 0x6A, 0xB1, 0x3B, 0x80]);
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
    }

    /// The charset table reads both ways, each name and number once; a number outside it is `mib<n>`.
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
        assert_eq!(charset_mib("UTF-8"), Some(106));
        assert_eq!(charset_mib("x-mystery"), None);
        assert_eq!(charset_name(2027), "mib2027");
    }
}
