// SPDX-License-Identifier: MPL-2.0

//! Base64 (RFC 4648 §4, the standard alphabet): [`base64`] writes it padded; [`unbase64`] reads it with padding
//! optional and white space skipped; [`unbase64_forgiving`] reads it as a browser reads a `data:` URL (WHATWG Infra's
//! forgiving-base64 decode), refusing what a browser refuses.

use alloc::string::String;
use alloc::vec::Vec;

/// The standard alphabet (RFC 4648 §4, Table 1).
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The letter of a six-bit value (its low six bits).
fn letter(v: u32) -> char {
    let i = usize::try_from(v & 63).unwrap_or(0);
    ALPHABET.get(i).map_or('A', |b| char::from(*b))
}

/// `bytes` in Base64, `=`-padded to a multiple of four letters.
#[must_use]
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .zip([16u32, 8, 0])
            .fold(0u32, |n, (b, shift)| n | (u32::from(*b) << shift));
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(letter(n >> shift));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The octets of Base64 `text` (RFC 4648 §4): its letters up to the first `=` (padding optional, nothing after it
/// read), white space (space, tab, CR, LF) skipped; `None` for any other byte.
#[must_use]
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((text.len() / 4).saturating_mul(3));
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c.wrapping_sub(b'A'),
            b'a'..=b'z' => c.wrapping_sub(b'a').wrapping_add(26),
            b'0'..=b'9' => c.wrapping_sub(b'0').wrapping_add(52),
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = acc.wrapping_shl(6) | u32::from(v);
        bits = bits.wrapping_add(6);
        if bits >= 8 {
            bits = bits.wrapping_sub(8);
            // the eight bits above the `bits` not yet taken: a byte, the bits above it cut off
            let [byte, ..] = acc.wrapping_shr(bits).to_le_bytes();
            out.push(byte);
        }
    }
    Some(out)
}

/// The octets of Base64 `text` as a browser reads a `data:` URL's (WHATWG Infra, "forgiving-base64 decode"): ASCII
/// white space (tab, line feed, form feed, carriage return, space) removed anywhere; then, where the letters are a
/// multiple of four, one or two `=` at the end dropped; a remainder of one letter in four refused; any byte but the
/// alphabet's then refused (a `=` left over among them); the letters read six bits each, and the 12 or 18 bits of a
/// last short group read as one or two octets, its last 4 or 2 bits dropped. `None` where a browser fails: `QQ=` and
/// a lone `Q` among them, which [`unbase64`] reads.
#[must_use]
pub fn unbase64_forgiving(text: &str) -> Option<Vec<u8>> {
    let mut data: Vec<u8> = text
        .bytes()
        .filter(|b| !matches!(b, b'\t' | b'\n' | 0x0C | b'\r' | b' '))
        .collect();
    if data.len().is_multiple_of(4) {
        for _ in 0..2 {
            if data.last() == Some(&b'=') {
                data.pop();
            }
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity((data.len() / 4).saturating_mul(3).saturating_add(2));
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in data {
        let v = match c {
            b'A'..=b'Z' => c.wrapping_sub(b'A'),
            b'a'..=b'z' => c.wrapping_sub(b'a').wrapping_add(26),
            b'0'..=b'9' => c.wrapping_sub(b'0').wrapping_add(52),
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc.wrapping_shl(6) | u32::from(v);
        bits = bits.wrapping_add(6);
        if bits >= 8 {
            bits = bits.wrapping_sub(8);
            // the eight bits above the `bits` not yet taken: a byte, the bits above it cut off
            let [byte, ..] = acc.wrapping_shr(bits).to_le_bytes();
            out.push(byte);
        }
    }
    // a last group of 12 or 18 bits: its octets taken above, its last 4 or 2 bits dropped
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rfcs_test_vectors() {
        // RFC 4648 §10
        for (text, want) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(text.as_bytes()), want, "{text:?}");
            assert_eq!(unbase64(want).as_deref(), Some(text.as_bytes()), "{want:?}");
        }
        assert_eq!(base64(&[0xFB, 0xFF, 0xBF]), "+/+/", "the alphabet's last two letters");
        assert_eq!(base64(&[0xFF, 0xFE, 0x00]), "//4A");
        assert_eq!(unbase64("+/+/").as_deref(), Some(&[0xFB, 0xFF, 0xBF][..]));
    }

    #[test]
    fn read_with_its_padding_optional_and_white_space_skipped() {
        assert_eq!(unbase64("Zm9v\nYmFy").as_deref(), Some(&b"foobar"[..]));
        assert_eq!(unbase64(" Zm9v\r\n\tYmFy ").as_deref(), Some(&b"foobar"[..]));
        assert_eq!(unbase64("Zm8").as_deref(), Some(&b"fo"[..]), "no padding");
        assert_eq!(
            unbase64("Zg==Zm9v").as_deref(),
            Some(&b"f"[..]),
            "nothing after the padding is read"
        );
        assert_eq!(unbase64("Zm9v*"), None);
        assert_eq!(unbase64("Zm9v-_"), None, "the URL-safe alphabet is not this one");
        let bytes: Vec<u8> = (0..=255u8).collect();
        assert_eq!(
            unbase64(&base64(&bytes)),
            Some(bytes),
            "the reader reads what the printer writes"
        );
    }

    #[test]
    fn read_as_a_browser_reads_a_data_url() {
        // the cases of the web platform's own tests of forgiving-base64 (`fetch/data-urls/resources/base64.json`)
        let abcd: &[u8] = &[105, 183, 29];
        let cases: &[(&str, Option<&[u8]>)] = &[
            ("", Some(&[])),
            ("abcd", Some(abcd)),
            (" abcd", Some(abcd)),
            ("abcd ", Some(abcd)),
            (" abcd===", None),
            ("abcd=== ", None),
            ("abcd ===", None),
            ("a", None),
            ("ab", Some(&[105])),
            ("abc", Some(&[105, 183])),
            ("abcde", None),
            ("\u{10000}", None),
            ("=", None),
            ("==", None),
            ("===", None),
            ("====", None),
            ("=====", None),
            ("a=", None),
            ("a==", None),
            ("a===", None),
            ("a====", None),
            ("a=====", None),
            ("ab=", None),
            ("ab==", Some(&[105])),
            ("ab===", None),
            ("ab====", None),
            ("ab=====", None),
            ("abc=", Some(&[105, 183])),
            ("abc==", None),
            ("abc===", None),
            ("abc====", None),
            ("abc=====", None),
            ("abcd=", None),
            ("abcd==", None),
            ("abcd===", None),
            ("abcd====", None),
            ("abcd=====", None),
            ("abcde=", None),
            ("abcde==", None),
            ("abcde===", None),
            ("abcde====", None),
            ("abcde=====", None),
            ("=a", None),
            ("=a=", None),
            ("a=b", None),
            ("a=b=", None),
            ("ab=c", None),
            ("ab=c=", None),
            ("abc=d", None),
            ("abc=d=", None),
            ("ab\u{000B}cd", None),
            ("ab\u{3000}cd", None),
            ("ab\u{3001}cd", None),
            ("ab\tcd", Some(abcd)),
            ("ab\ncd", Some(abcd)),
            ("ab\u{000C}cd", Some(abcd)),
            ("ab\rcd", Some(abcd)),
            ("ab cd", Some(abcd)),
            ("ab\u{00A0}cd", None),
            ("ab\t\n\u{000C}\r cd", Some(abcd)),
            (" \t\n\u{000C}\r ab\t\n\u{000C}\r cd\t\n\u{000C}\r ", Some(abcd)),
            ("ab\t\n\u{000C}\r =\t\n\u{000C}\r =\t\n\u{000C}\r ", Some(&[105])),
            ("A", None),
            ("/A", Some(&[252])),
            ("//A", Some(&[255, 240])),
            ("///A", Some(&[255, 255, 192])),
            ("////A", None),
            ("/", None),
            ("A/", Some(&[3])),
            ("AA/", Some(&[0, 15])),
            ("AAAA/", None),
            ("AAA/", Some(&[0, 0, 63])),
            ("\u{0000}nonsense", None),
            ("abcd\u{0000}nonsense", None),
            ("YQ", Some(&[97])),
            ("YR", Some(&[97])),
            ("~~", None),
            ("..", None),
            ("--", None),
            ("__", None),
        ];
        for (text, want) in cases {
            assert_eq!(unbase64_forgiving(text).as_deref(), *want, "{text:?}");
        }
        // what the plain reader takes and a browser refuses
        for text in ["QQ=", "Q", "Zg==Zm9v"] {
            assert!(
                unbase64(text).is_some() && unbase64_forgiving(text).is_none(),
                "{text:?}"
            );
        }
        let bytes: Vec<u8> = (0..=255u8).collect();
        assert_eq!(
            unbase64_forgiving(&base64(&bytes)),
            Some(bytes),
            "the reader reads what the printer writes"
        );
    }
}
