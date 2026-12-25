// SPDX-License-Identifier: MPL-2.0

//! The text the wire's messages carry, decoded one way for every reader: UCS-2 big-endian, and the text messages' packed
//! GSM alphabet. Each reader applies its own NUL rule: the file system's and the cable's text end at the first NUL
//! ([`ucs2_to_nul`]), an OBEX header loses its trailing ones.

use alloc::string::String;

/// UCS-2 (UTF-16) big-endian as text. An unpaired surrogate and an odd last byte each become U+FFFD; a NUL stays, for
/// the caller's rule.
#[must_use]
pub fn ucs2_be(b: &[u8]) -> String {
    let units = b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
    let mut s: String = char::decode_utf16(units)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if b.len() % 2 == 1 {
        s.push(char::REPLACEMENT_CHARACTER);
    }
    s
}

/// [`ucs2_be`] up to its first NUL.
#[must_use]
pub fn ucs2_to_nul(b: &[u8]) -> String {
    let mut s = ucs2_be(b);
    if let Some(k) = s.find('\0') {
        s.truncate(k);
    }
    s
}

/// GSM 03.38's default alphabet, the 128 septets in order; `0x1B` announces one of [`GSM7_MORE`].
pub const GSM7: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞ\x1bÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";

/// The alphabet's second table, by septet: each is written after an announcing `0x1B`.
pub const GSM7_MORE: [(u8, char); 10] = [
    (0x0A, '\u{0C}'),
    (0x14, '^'),
    (0x28, '{'),
    (0x29, '}'),
    (0x2F, '\\'),
    (0x3C, '['),
    (0x3D, '~'),
    (0x3E, ']'),
    (0x40, '|'),
    (0x65, '€'),
];

/// `n` septets of packed GSM text from the septet `skip` on, fewer when the bytes end first. A septet announced from the
/// second table that is not in it is read from the first, as the standard has a phone do.
#[must_use]
pub fn gsm7(b: &[u8], skip: usize, n: usize) -> String {
    let septet = |k: usize| {
        let bit = k.checked_mul(7)?;
        let (at, shift) = (bit / 8, bit % 8);
        let low = u16::from(*b.get(at)?);
        // the last septet may lie in the last byte alone
        let high = b.get(at + 1).copied().map(u16::from);
        (shift <= 1 || high.is_some()).then(|| ((low | high.unwrap_or(0) << 8) >> shift & 0x7F) as u8)
    };
    letters((skip..skip.saturating_add(n)).map_while(septet))
}

/// GSM text with a byte for each septet, as a SIM card has it.
#[must_use]
pub fn gsm8(b: &[u8]) -> String {
    letters(b.iter().copied())
}

/// The text of `septets`.
fn letters(septets: impl Iterator<Item = u8>) -> String {
    let mut out = String::new();
    let mut more = false;
    for s in septets {
        if s == 0x1B && !more {
            more = true;
            continue;
        }
        let second = GSM7_MORE.iter().find(|(k, _)| more && *k == s).map(|(_, c)| *c);
        out.extend(second.or_else(|| GSM7.chars().nth(usize::from(s))));
        more = false;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_text_unpacks_from_any_septet() {
        // "hellohello", GSM 03.38's own example
        let packed = [0xE8, 0x32, 0x9B, 0xFD, 0x46, 0x97, 0xD9, 0xEC, 0x37];
        assert_eq!(gsm7(&packed, 0, 10), "hellohello");
        assert_eq!(gsm7(&packed, 5, 5), "hello");
        assert_eq!(gsm7(&packed, 9, 9), "o\u{A3}\u{40}".chars().take(1).collect::<String>());
        assert_eq!(gsm7(&[], 0, 3), "");
        // "€5": announced, then plain
        assert_eq!(gsm7(&[0x9B, 0x72, 0x0D], 0, 3), "€5");
        assert_eq!(GSM7.chars().count(), 128);
    }

    #[test]
    fn text_decodes_lossily() {
        assert_eq!(ucs2_be(&[0x00, 0x41, 0x00, 0x6C]), "Al");
        assert_eq!(ucs2_be(&[]), "");
        // a NUL is the caller's to judge
        assert_eq!(ucs2_be(&[0x00, 0x41, 0x00, 0x00, 0x00, 0x42]), "A\0B");
        // an odd last byte
        assert_eq!(ucs2_be(&[0x00, 0x41, 0x00]), "A\u{FFFD}");
        // a surrogate pair, and an unpaired one before a NUL and at the end
        assert_eq!(ucs2_be(&[0xD8, 0x3D, 0xDE, 0x00]), "\u{1F600}");
        assert_eq!(ucs2_be(&[0xD8, 0x3D, 0x00, 0x00]), "\u{FFFD}\0");
        assert_eq!(ucs2_be(&[0x00, 0x41, 0xDC, 0x00]), "A\u{FFFD}");
        // Latin-1, and past it
        assert_eq!(ucs2_be(&[0x00, 0xE9, 0x04, 0x14]), "\u{E9}\u{414}");
    }
}
