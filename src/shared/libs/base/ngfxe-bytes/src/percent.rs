// SPDX-License-Identifier: MPL-2.0

//! Percent-encoding (RFC 3986 §2.1): [`encode`] writes each byte the caller does not keep as `%XX` in upper case;
//! [`unreserved`] is §2.3's set. A `%` reads two hexadecimal digits of either case; a `%` that does not start two is
//! refused ([`decode_strict`]), kept ([`decode_lenient`]), or kept with `+` read as a space ([`decode_form`]). Each
//! returns bytes.

use alloc::string::String;
use alloc::vec::Vec;

use crate::hex::{HexDigits, digit};

/// Whether `c` is one of RFC 3986's unreserved characters (§2.3): `A-Z a-z 0-9 - . _ ~`.
#[must_use]
pub const fn unreserved(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~')
}

/// `bytes` with each byte `keep` refuses written as `%XX` (two upper-case digits) and each it keeps as it is.
///
/// `keep` must keep only ASCII bytes: a byte it keeps is written as the character of that value.
#[must_use]
pub fn encode(bytes: &[u8], keep: impl Fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if keep(b) {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push_str(HexDigits::<2>::upper(&[b]).as_str());
        }
    }
    out
}

/// What a `%` that does not start two hexadecimal digits is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bad {
    /// A refusal.
    Refused,
    /// The `%` itself, the bytes after it read on.
    Kept,
}

/// The escapes of `text` decoded; `plus` the byte a `+` is.
fn decode(text: &str, bad: Bad, plus: u8) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [c, tail @ ..] = rest {
        rest = tail;
        match c {
            b'%' => {
                let escape = match tail {
                    [hi, lo, after @ ..] => digit(*hi).zip(digit(*lo)).map(|(h, l)| (h << 4 | l, after)),
                    _ => None,
                };
                match escape {
                    Some((byte, after)) => {
                        out.push(byte);
                        rest = after;
                    }
                    None if bad == Bad::Refused => return None,
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(plus),
            _ => out.push(*c),
        }
    }
    Some(out)
}

/// The bytes `text`'s escapes spell, every other byte as it is; `None` for a `%` that does not start two
/// hexadecimal digits.
#[must_use]
pub fn decode_strict(text: &str) -> Option<Vec<u8>> {
    decode(text, Bad::Refused, b'+')
}

/// The bytes `text`'s escapes spell, every other byte as it is; a `%` that does not start two hexadecimal digits is
/// kept as it is, and what follows it read on.
#[must_use]
pub fn decode_lenient(text: &str) -> Vec<u8> {
    decode(text, Bad::Kept, b'+').unwrap_or_default()
}

/// An `application/x-www-form-urlencoded` value's bytes: [`decode_lenient`] with a `+` a space (an escaped `%2B` is
/// the `+`).
#[must_use]
pub fn decode_form(text: &str) -> Vec<u8> {
    decode(text, Bad::Kept, b' ').unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_upper_case_where_not_kept() {
        assert_eq!(encode(b"a b/~", unreserved), "a%20b%2F~");
        assert_eq!(encode(b"a b/~", |c| unreserved(c) || c == b'/'), "a%20b/~");
        assert_eq!(encode("é".as_bytes(), unreserved), "%C3%A9", "each byte of a letter");
        assert_eq!(encode(&[0x00, 0x0F, 0xFF], |_| false), "%00%0F%FF");
        assert_eq!(encode(b"", unreserved), "");
        let all: Vec<u8> = (0..=255u8).collect();
        for c in 0..=255u8 {
            let want = c.is_ascii_alphanumeric() || b"-._~".contains(&c);
            assert_eq!(unreserved(c), want, "{c:#04x}");
        }
        assert_eq!(
            decode_strict(&encode(&all, unreserved)).as_deref(),
            Some(&all[..]),
            "the reader reads what the printer writes"
        );
    }

    #[test]
    fn a_bad_escape_refused_or_kept() {
        assert_eq!(
            decode_strict("127.0.0.1%3A5555").as_deref(),
            Some(&b"127.0.0.1:5555"[..])
        );
        assert_eq!(decode_strict("%3a%3A").as_deref(), Some(&b"::"[..]), "either case");
        assert_eq!(decode_strict("a+b").as_deref(), Some(&b"a+b"[..]), "a plus is a plus");
        for bad in ["%zz", "%", "%4", "100%", "%+5", "%-5", "% 5", "%4é"] {
            assert_eq!(decode_strict(bad), None, "{bad:?}");
        }
        assert_eq!(decode_lenient("my%20images"), b"my images");
        assert_eq!(decode_lenient("100%"), b"100%");
        assert_eq!(decode_lenient("%4"), b"%4");
        assert_eq!(decode_lenient("%zz%41"), b"%zzA", "read on after a kept escape");
        assert_eq!(decode_lenient("%%41"), b"%A");
        assert_eq!(decode_lenient("%+5"), b"%+5", "no sign");
        assert_eq!(decode_lenient("a+b"), b"a+b");
        assert_eq!(decode_lenient("%C3%A9"), "é".as_bytes());
        assert_eq!(decode_lenient(""), b"");
    }

    #[test]
    fn a_form_value_takes_a_plus_for_a_space() {
        assert_eq!(decode_form("a+b%26c%3D%C3%A9"), "a b&c=é".as_bytes());
        assert_eq!(decode_form("%2B+"), b"+ ", "an escaped plus is the plus");
        assert_eq!(decode_form("100%"), b"100%");
        assert_eq!(decode_form("%+5"), b"% 5", "the plus after a kept escape is a space");
    }
}
