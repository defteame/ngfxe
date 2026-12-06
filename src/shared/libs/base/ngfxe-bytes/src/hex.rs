// SPDX-License-Identifier: MPL-2.0

//! Hexadecimal digits read and written: [`unhex`] (a `const fn`, so a digest written as code is checked where the
//! constant is evaluated), [`unhex_vec`], [`digit`]; [`Hex`], [`HexUpper`], [`HexSpaced`], [`HexSpacedUpper`] for
//! `Display`, [`HexDigits`] without an allocation. Digits read in either case; where the spelling is an identity (a
//! digest, a key), only lower case is one ([`is_lower_hex`], [`unhex_lower`]).

use alloc::vec::Vec;
use core::fmt;

/// The value of the hexadecimal digit `c`, either case; `None` for any other byte.
#[must_use]
pub const fn digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c.wrapping_sub(b'0')),
        b'a'..=b'f' => Some(c.wrapping_sub(b'a').wrapping_add(10)),
        b'A'..=b'F' => Some(c.wrapping_sub(b'A').wrapping_add(10)),
        _ => None,
    }
}

/// The byte two hexadecimal digits spell, the first the high one.
const fn pair(hi: u8, lo: u8) -> Option<u8> {
    match (digit(hi), digit(lo)) {
        (Some(hi), Some(lo)) => Some(hi << 4 | lo),
        _ => None,
    }
}

/// `N` bytes from `text`, which must be exactly `2 * N` hexadecimal digits of either case; anything else (a byte that
/// is not a digit, fewer or more digits) is `None`, and a half-read value is never produced.
#[must_use]
// a const fn cannot use `get` or an iterator: `i` stays below `N`, the array's length
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
pub const fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut out = [0u8; N];
    let mut rest = text.as_bytes();
    let mut i = 0;
    while i < N {
        let [hi, lo, tail @ ..] = rest else {
            return None;
        };
        let Some(b) = pair(*hi, *lo) else {
            return None;
        };
        out[i] = b;
        rest = tail;
        i += 1;
    }
    if rest.is_empty() { Some(out) } else { None }
}

/// `N` bytes from `text`, which must be exactly `2 * N` lower-case hexadecimal digits (`0-9`, `a-f`): [`unhex`] that
/// refuses an upper-case digit too.
#[must_use]
pub const fn unhex_lower<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut rest = text.as_bytes();
    while let [c, tail @ ..] = rest {
        if c.is_ascii_uppercase() {
            return None;
        }
        rest = tail;
    }
    unhex(text)
}

/// Whether `text` is exactly `digits` lower-case hexadecimal digits (`0-9`, `a-f`), nothing else.
#[must_use]
pub fn is_lower_hex(text: &str, digits: usize) -> bool {
    text.len() == digits && text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// The bytes `text` spells: an even number of hexadecimal digits of either case (none is an empty value); `None` for
/// an odd count or a byte that is not a digit.
#[must_use]
pub fn unhex_vec(text: &[u8]) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    text.chunks_exact(2)
        .map(|p| match p {
            [hi, lo] => pair(*hi, *lo),
            _ => None,
        })
        .collect()
}

/// Lower-case hexadecimal of a byte string, for `Display` (`format!("{}", Hex(&digest))`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hex<'a>(pub &'a [u8]);

impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Upper-case hexadecimal of a byte string, for `Display` (`format!("{}", HexUpper(&mac))` is `0A1B…`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HexUpper<'a>(pub &'a [u8]);

impl fmt::Display for HexUpper<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02X}")?;
        }
        Ok(())
    }
}

/// Lower-case hexadecimal of a byte string with one space between bytes, for `Display` (`0a 1b 2c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HexSpaced<'a>(pub &'a [u8]);

impl fmt::Display for HexSpaced<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut gap = "";
        for b in self.0 {
            write!(f, "{gap}{b:02x}")?;
            gap = " ";
        }
        Ok(())
    }
}

/// Upper-case hexadecimal of a byte string with a space before each byte, for `Display` (` 0A 1B 2C`): a line's bytes
/// after its label. No bytes print nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HexSpacedUpper<'a>(pub &'a [u8]);

impl fmt::Display for HexSpacedUpper<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, " {b:02X}")?;
        }
        Ok(())
    }
}

/// The digit of `v`'s low four bits; `a` is the letter of ten (`a` or `A`).
const fn digit_of(v: u8, a: u8) -> u8 {
    let n = v & 0xF;
    if n < 10 {
        b'0'.wrapping_add(n)
    } else {
        a.wrapping_add(n.wrapping_sub(10))
    }
}

/// The hexadecimal digits of a value of `N / 2` bytes, held without an allocation, in lower case ([`HexDigits::of`])
/// or upper ([`HexDigits::upper`]): it reads as a `str` (`Deref`, [`HexDigits::as_str`]), prints as one, and compares
/// with one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HexDigits<const N: usize>([u8; N]);

impl<const N: usize> HexDigits<N> {
    /// The lower-case digits of `bytes`, two a byte, the high one first. `N` must be twice `B`: another pair does not
    /// compile.
    #[must_use]
    pub const fn of<const B: usize>(bytes: &[u8; B]) -> Self {
        Self::digits(bytes, b'a')
    }

    /// The upper-case digits of `bytes`, laid out as [`HexDigits::of`] lays them.
    #[must_use]
    pub const fn upper<const B: usize>(bytes: &[u8; B]) -> Self {
        Self::digits(bytes, b'A')
    }

    // a const fn cannot use `get` or an iterator: `i` stays below `B`, and `2 * i + 1` below `N == 2 * B`
    #[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
    const fn digits<const B: usize>(bytes: &[u8; B], a: u8) -> Self {
        const { assert!(N == B * 2, "HexDigits<N> holds the digits of N / 2 bytes") };
        let mut out = [b'0'; N];
        let mut i = 0;
        while i < B {
            out[2 * i] = digit_of(bytes[i] >> 4, a);
            out[2 * i + 1] = digit_of(bytes[i], a);
            i += 1;
        }
        HexDigits(out)
    }

    /// The digits as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // every byte is one of `0-9a-fA-F` (`digits`), so the text is ASCII
        core::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl<const N: usize> core::ops::Deref for HexDigits<N> {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> AsRef<str> for HexDigits<N> {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> fmt::Display for HexDigits<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<const N: usize> fmt::Debug for HexDigits<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> PartialEq<str> for HexDigits<N> {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl<const N: usize> PartialEq<&str> for HexDigits<N> {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl<const N: usize> PartialEq<HexDigits<N>> for str {
    fn eq(&self, other: &HexDigits<N>) -> bool {
        self == other.as_str()
    }
}

impl<const N: usize> PartialEq<HexDigits<N>> for &str {
    fn eq(&self, other: &HexDigits<N>) -> bool {
        *self == other.as_str()
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn digits_of_either_case() {
        let all: Vec<Option<u8>> = (0..=255u8).map(digit).collect();
        for (c, d) in (0..=255u8).zip(&all) {
            let want = (c as char).to_digit(16).and_then(|v| u8::try_from(v).ok());
            assert_eq!(*d, want, "{c:#04x}");
        }
    }

    #[test]
    fn unhex_takes_exactly_two_digits_a_byte() {
        const K: Option<[u8; 4]> = unhex("DEADbeef");
        assert_eq!(K, Some([0xDE, 0xAD, 0xBE, 0xEF]));
        assert_eq!(unhex::<0>(""), Some([]));
        assert_eq!(unhex::<2>("0a1"), None, "an odd count");
        assert_eq!(unhex::<2>("0a1b2c"), None, "more than N bytes");
        assert_eq!(unhex::<2>("0a"), None, "fewer than N bytes");
        assert_eq!(unhex::<2>("0a1g"), None, "not a digit");
        assert_eq!(unhex::<1>("+a"), None, "no sign");
        assert_eq!(unhex::<1>("é"), None, "a two-byte letter");
    }

    #[test]
    fn lower_case_alone_where_the_spelling_is_an_identity() {
        assert_eq!(unhex_lower::<2>("0aff"), Some([0x0A, 0xFF]));
        assert_eq!(unhex_lower::<2>("0aFf"), None, "an upper-case digit");
        assert_eq!(unhex_lower::<2>("0af"), None, "an odd count");
        assert_eq!(unhex_lower::<1>("+a"), None, "no sign");
        assert_eq!(unhex_lower::<0>(""), Some([]));
        assert!(is_lower_hex("0123456789abcdef", 16));
        assert!(!is_lower_hex("0123456789abcdef", 15), "the count is exact");
        assert!(!is_lower_hex("0123456789abcdeF", 16));
        assert!(!is_lower_hex("0123456789abcdeg", 16));
        assert!(!is_lower_hex("+123456789abcdef", 16));
        assert!(is_lower_hex("", 0));
        for c in 0..=127u8 {
            let pair = [c, b'0'];
            let text = core::str::from_utf8(&pair).unwrap_or_default();
            let lower = c.is_ascii_hexdigit() && !c.is_ascii_uppercase();
            assert_eq!(is_lower_hex(text, 2), lower, "{c:#04x}");
            assert_eq!(unhex_lower::<1>(text).is_some(), lower, "{c:#04x}");
        }
    }

    #[test]
    fn unhex_vec_takes_any_even_run() {
        assert_eq!(unhex_vec(b""), Some(Vec::new()));
        assert_eq!(unhex_vec(b"00ff7F"), Some(alloc::vec![0, 0xFF, 0x7F]));
        assert_eq!(unhex_vec(b"0"), None);
        assert_eq!(unhex_vec(b"0x"), None);
    }

    #[test]
    fn printed_lower_case_two_digits_a_byte() {
        assert_eq!(Hex(&[0x00, 0x0F, 0xA0, 0xFF]).to_string(), "000fa0ff");
        let d: HexDigits<8> = HexDigits::of(&[0x00, 0x0F, 0xA0, 0xFF]);
        assert_eq!(d, "000fa0ff");
        assert_eq!(d.to_string(), "000fa0ff");
        assert_eq!(&d[..2], "00");
        let bytes: [u8; 32] = core::array::from_fn(|i| (i as u8).wrapping_mul(37));
        let digits: HexDigits<64> = HexDigits::of(&bytes);
        assert_eq!(digits.as_str(), Hex(&bytes).to_string());
        assert_eq!(
            unhex::<32>(&digits),
            Some(bytes),
            "the parser reads what the printer writes"
        );
    }

    #[test]
    fn printed_upper_case_or_spaced() {
        let b = [0x00, 0x0F, 0xA0, 0xFF];
        assert_eq!(HexUpper(&b).to_string(), "000FA0FF");
        assert_eq!(HexUpper(&[]).to_string(), "");
        assert_eq!(HexSpaced(&b).to_string(), "00 0f a0 ff");
        assert_eq!(HexSpaced(&[0x7F]).to_string(), "7f");
        assert_eq!(HexSpaced(&[]).to_string(), "");
        let d: HexDigits<8> = HexDigits::upper(&b);
        assert_eq!(d, "000FA0FF");
        let bytes: [u8; 20] = core::array::from_fn(|i| (i as u8).wrapping_mul(53));
        let up: HexDigits<40> = HexDigits::upper(&bytes);
        assert_eq!(up.as_str(), HexUpper(&bytes).to_string());
        assert_eq!(unhex::<20>(&up), Some(bytes));
        assert_eq!(unhex_lower::<20>(&up), None);
    }

    #[test]
    fn printed_upper_case_with_a_space_before_each_byte() {
        assert_eq!(HexSpacedUpper(&[]).to_string(), "");
        assert_eq!(HexSpacedUpper(&[0x0A]).to_string(), " 0A");
        let all: Vec<u8> = (0..=255u8).collect();
        let mut want = alloc::string::String::new();
        for b in &all {
            want.push(' ');
            want.push_str(HexDigits::<2>::upper(&[*b]).as_str());
        }
        assert_eq!(HexSpacedUpper(&all).to_string(), want);
    }
}
