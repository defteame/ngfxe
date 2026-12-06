// SPDX-License-Identifier: MPL-2.0

//! A page's octets to text. The charset comes from a byte-order mark, else the `Content-Type` header, else a `<meta>`
//! in the first 1,024 octets; with none, UTF-8 when the octets are valid UTF-8 and Windows-1252 otherwise (HTML's
//! Western default). Read: UTF-8, UTF-16 (with a BOM), Windows-1252 (also for ISO-8859-1 and US-ASCII, as HTML does),
//! ISO-8859-15, Windows-1251 and KOI8-R; any other as UTF-8, errors as U+FFFD \[S: the charsets of a 2003 phone's
//! pages and of today's web, nearly all UTF-8\].

use alloc::string::String;
use alloc::vec::Vec;

/// The `charset` parameter of a `Content-Type` value, lower case.
#[must_use]
pub fn of_content_type(ct: &str) -> Option<String> {
    ct.split(';').skip(1).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        (k.trim().eq_ignore_ascii_case("charset")).then(|| v.trim().trim_matches(['"', '\'']).to_ascii_lowercase())
    })
}

/// Whether `c` may appear in a charset label (letters, digits, `-`, `_`, `:`, `.`).
fn label_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b':' || c == b'.'
}

/// The charset a page names in its first 1,024 octets (`<meta charset=…>` or a `Content-Type` meta).
#[must_use]
pub fn of_meta(b: &[u8]) -> Option<String> {
    let head = &b[..b.len().min(1024)];
    let lower: Vec<u8> = head.iter().map(u8::to_ascii_lowercase).collect();
    let mut k = 0;
    while let Some(p) = lower[k..].windows(5).position(|w| w == b"<meta") {
        let start = k + p;
        let end = lower[start..]
            .iter()
            .position(|&c| c == b'>')
            .map_or(lower.len(), |e| start + e);
        let tag = &lower[start..end];
        if let Some(c) = tag.windows(8).position(|w| w == b"charset=") {
            let v = &tag[c + 8..];
            let v: Vec<u8> = v
                .iter()
                .copied()
                .skip_while(|&c| c == b'"' || c == b'\'' || c == b' ')
                .take_while(|&c| label_char(c))
                .collect();
            if !v.is_empty() {
                return Some(String::from_utf8_lossy(&v).into_owned());
            }
        }
        k = end;
        if k >= lower.len() {
            break;
        }
    }
    None
}

/// The `encoding` named by an XML declaration at the very start of `b`, lower case. The `served` setting uses it for a
/// deck whose header names no charset.
#[must_use]
pub(crate) fn of_xml_decl(b: &[u8]) -> Option<String> {
    let rest = b.strip_prefix(b"<?xml")?;
    let decl = &rest[..rest.windows(2).position(|w| w == b"?>")?.min(256)];
    let lower: Vec<u8> = decl.iter().map(u8::to_ascii_lowercase).collect();
    let at = lower.windows(8).position(|w| w == b"encoding")? + 8;
    let v: Vec<u8> = lower[at..]
        .iter()
        .copied()
        .skip_while(|&c| c == b'=' || c == b'"' || c == b'\'' || c == b' ')
        .take_while(|&c| label_char(c))
        .collect();
    (!v.is_empty()).then(|| String::from_utf8_lossy(&v).into_owned())
}

/// Windows-1252's 0x80…0x9F as the WHATWG Encoding Standard maps them, also HTML's repair of a numeric reference in
/// that range. 0x81, 0x8D, 0x8F, 0x90 and 0x9D map to C1 controls, unlike `ngfxe-fw-core`'s table, which leaves them
/// undefined.
pub(crate) const CP1252_C1: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D,
    0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D,
    0x017E, 0x0178,
];

/// ISO-8859-15's differences from ISO-8859-1.
const LATIN9: [(u8, char); 8] = [
    (0xA4, '€'),
    (0xA6, 'Š'),
    (0xA8, 'š'),
    (0xB4, 'Ž'),
    (0xB8, 'ž'),
    (0xBC, 'Œ'),
    (0xBD, 'œ'),
    (0xBE, 'Ÿ'),
];

/// Windows-1251's 0x80…0xBF (0xC0…0xFF are U+0410…U+044F).
const CP1251_HIGH: [u16; 64] = [
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039, 0x040A, 0x040C,
    0x040B, 0x040F, 0x0452, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0xFFFD, 0x2122, 0x0459, 0x203A,
    0x045A, 0x045C, 0x045B, 0x045F, 0x00A0, 0x040E, 0x045E, 0x0408, 0x00A4, 0x0490, 0x00A6, 0x00A7, 0x0401, 0x00A9,
    0x0404, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x0407, 0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7,
    0x0451, 0x2116, 0x0454, 0x00BB, 0x0458, 0x0405, 0x0455, 0x0457,
];

/// KOI8-R's letters, 0xC0…0xFF (its 0x80…0xBF are box drawing, read as U+FFFD but 0xA3 ё and 0xB3 Ё).
const KOI8R_LETTERS: &str = "юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";

/// `b` as text, its charset found by the [module's](self) rules; `label` is the header's charset, if any.
#[must_use]
pub fn decode(b: &[u8], label: Option<&str>) -> String {
    if let Some(rest) = b.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if b.starts_with(b"\xFF\xFE") || b.starts_with(b"\xFE\xFF") {
        let le = b[0] == 0xFF;
        let units: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect();
    }
    let named = label.map(String::from).or_else(|| of_meta(b));
    let cs = named.as_deref().unwrap_or("");
    match cs {
        "utf-8" | "utf8" | "unicode-1-1-utf-8" => String::from_utf8_lossy(b).into_owned(),
        "iso-8859-1" | "latin1" | "l1" | "us-ascii" | "ascii" | "windows-1252" | "cp1252" | "x-cp1252" => cp1252(b),
        "iso-8859-15" | "latin9" | "l9" => b
            .iter()
            .map(|&c| {
                LATIN9
                    .iter()
                    .find(|&&(k, _)| k == c)
                    .map_or(char::from(c), |&(_, ch)| ch)
            })
            .collect(),
        "windows-1251" | "cp1251" | "x-cp1251" => b
            .iter()
            .map(|&c| match c {
                0..=0x7F => char::from(c),
                0x80..=0xBF => char::from_u32(u32::from(CP1251_HIGH[usize::from(c - 0x80)])).unwrap_or('\u{FFFD}'),
                _ => char::from_u32(0x410 + u32::from(c - 0xC0)).unwrap_or('\u{FFFD}'),
            })
            .collect(),
        "koi8-r" | "koi8" | "koi8-u" => b
            .iter()
            .map(|&c| match c {
                0..=0x7F => char::from(c),
                0xA3 => 'ё',
                0xB3 => 'Ё',
                0xC0..=0xFF => KOI8R_LETTERS.chars().nth(usize::from(c - 0xC0)).unwrap_or('\u{FFFD}'),
                _ => '\u{FFFD}',
            })
            .collect(),
        "" => match core::str::from_utf8(b) {
            Ok(s) => String::from(s),
            Err(_) => cp1252(b),
        },
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

/// The character the phones' browsers draw for `c`, or `None` to leave it out. Both families' browsers take UCS-2
/// (their `Accept-Charset` names ISO-10646-UCS-2) and refuse a whole page holding any character past U+FFFF \[C: the
/// glyph pages, U+1F600 with U+2764 and U+2713 on a page, refused on RH-20 04.08 and RM-37 03.10; Latin, Greek,
/// Cyrillic, Hebrew, Arabic, arrows, typographic quotes and dashes drawn, CJK as boxes\]. So emoji and other
/// pictographs are dropped, with the joiners and variation selectors that build emoji sequences, and any other
/// character past U+FFFF becomes `?`.
#[must_use]
pub fn for_phone(c: char) -> Option<char> {
    match c {
        '\u{200D}' | '\u{FE0E}' | '\u{FE0F}' | '\u{20E3}' => None,
        '\u{1F000}'..='\u{1FAFF}' | '\u{E0000}'..='\u{E007F}' => None,
        c if u32::from(c) > 0xFFFF => Some('?'),
        c => Some(c),
    }
}

/// `s` as the phones draw it ([`for_phone`], character by character).
#[must_use]
pub fn fold(s: &str) -> String {
    if s.chars().all(|c| for_phone(c) == Some(c)) {
        return String::from(s);
    }
    s.chars().filter_map(for_phone).collect()
}

/// An XML document's text for the phone: characters folded ([`fold`]) and the declaration's `encoding`, if any, set to
/// UTF-8, which the octets now are.
#[must_use]
pub fn utf8_xml(text: &str) -> String {
    let t = fold(text);
    let Some(rest) = t.strip_prefix("<?xml") else { return t };
    let Some(end) = rest.find("?>") else { return t };
    let decl = &rest[..end];
    let lower = decl.to_ascii_lowercase();
    let Some(at) = lower.find("encoding") else { return t };
    let after = &decl[at + 8..];
    let Some(q0) = after.find(['"', '\'']) else { return t };
    let quote = after.as_bytes()[q0];
    let Some(q1) = after[q0 + 1..].find(char::from(quote)) else {
        return t;
    };
    let mut o = String::with_capacity(t.len());
    o.push_str("<?xml");
    o.push_str(&decl[..at + 8]);
    o.push_str(&after[..q0]);
    o.push_str("\"UTF-8\"");
    o.push_str(&after[q0 + 2 + q1..]);
    o.push_str(&rest[end..]);
    o
}

fn cp1252(b: &[u8]) -> String {
    b.iter()
        .map(|&c| match c {
            0x80..=0x9F => char::from_u32(u32::from(CP1252_C1[usize::from(c - 0x80)])).unwrap_or('\u{FFFD}'),
            c => char::from(c),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charsets_are_found_and_read() {
        assert_eq!(
            of_content_type("text/html; Charset=\"ISO-8859-1\""),
            Some(String::from("iso-8859-1"))
        );
        assert_eq!(
            of_meta(b"<html><head><META charset=\"Windows-1251\">"),
            Some(String::from("windows-1251"))
        );
        assert_eq!(
            of_meta(b"<meta http-equiv=Content-Type content='text/html; charset=koi8-r'>"),
            Some(String::from("koi8-r"))
        );
        assert_eq!(
            of_xml_decl(b"<?xml version='1.0' Encoding = \"Windows-1251\"?><wml/>"),
            Some(String::from("windows-1251"))
        );
        assert_eq!(of_xml_decl(b"<?xml version=\"1.0\"?><wml/>"), None);
        assert_eq!(of_xml_decl(b"<wml><!-- encoding=\"x\" --></wml>"), None);
        assert_eq!(of_xml_decl(b"<?xml encoding="), None, "cut short");
        assert_eq!(decode(b"\xe9t\xe9 \x80 \x93", Some("iso-8859-1")), "été € “");
        assert_eq!(decode(b"\xc3\xa9t\xc3\xa9", None), "été");
        assert_eq!(decode(b"\xe9t\xe9", None), "été", "not UTF-8: Windows-1252");
        assert_eq!(decode(b"\xcf\xf0\xe8\xe2\xe5\xf2", Some("windows-1251")), "Привет");
        assert_eq!(decode(b"\xf0\xd2\xc9\xd7\xc5\xd4", Some("koi8-r")), "Привет");
        assert_eq!(decode(b"\xa4", Some("iso-8859-15")), "€");
        assert_eq!(decode(b"\xff\xfeh\x00i\x00", None), "hi");
        assert_eq!(
            fold("ok \u{1F600}\u{FE0F} \u{2764}\u{FE0F} \u{1D400} é"),
            "ok  \u{2764} ? é"
        );
        assert_eq!(
            utf8_xml("<?xml version='1.0' encoding='ISO-8859-1'?><wml/>"),
            "<?xml version='1.0' encoding=\"UTF-8\"?><wml/>"
        );
        assert_eq!(utf8_xml("<wml/>"), "<wml/>");
    }
}
