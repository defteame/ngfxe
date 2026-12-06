// SPDX-License-Identifier: MPL-2.0

//! The UCS-2 big-endian text the wire's messages carry, decoded one way for every reader. Each reader applies its own
//! NUL rule: the file system's and the cable's text end at the first NUL, an OBEX header loses its trailing ones.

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

#[cfg(test)]
mod tests {
    use super::ucs2_be;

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
