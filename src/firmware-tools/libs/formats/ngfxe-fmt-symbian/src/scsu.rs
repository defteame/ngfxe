// SPDX-License-Identifier: MPL-2.0

//! Text in the standard compression scheme for Unicode (Unicode Technical Standard 6), which Symbian OS stores its
//! sixteen-bit text in.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::Cursor;

/// The windows a single character is quoted from.
const STATIC: [u32; 8] = [0, 0x80, 0x100, 0x300, 0x2000, 0x2080, 0x2100, 0x3000];
/// The windows of 128 characters a text begins with.
const DYNAMIC: [u32; 8] = [0x80, 0xC0, 0x400, 0x600, 0x900, 0x3040, 0x30A0, 0xFF00];
/// The windows the last seven numbers name.
const NAMED: [u32; 7] = [0xC0, 0x250, 0x370, 0x530, 0x3040, 0x30A0, 0xFF60];

/// Where the window a text names by the byte `n` begins.
fn window(n: u8) -> Option<u32> {
    let at = u32::from(n).checked_mul(0x80)?;
    match n {
        0x01..=0x67 => Some(at),
        0x68..=0xA7 => at.checked_add(0xAC00),
        0xF9..=0xFF => NAMED.get(usize::from(n.checked_sub(0xF9)?)).copied(),
        _ => None,
    }
}

/// A text of `units` UTF-16 units at the start of `bytes`, or of all of `bytes` without a number; and the bytes it takes.
/// `None` where the bytes are no such text. Half of a surrogate pair is given as `U+FFFD`.
#[must_use]
pub fn expand(bytes: &[u8], units: Option<usize>) -> Option<(String, usize)> {
    let mut c = Cursor::new(bytes);
    let mut out: Vec<u16> = Vec::new();
    let mut windows = DYNAMIC;
    let mut active = 0u8;
    // whether two bytes are a character
    let mut wide = false;
    let put = |out: &mut Vec<u16>, ch: u32| {
        let ch = char::from_u32(ch)?;
        out.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
        Some(())
    };
    while units.map_or(c.remaining() > 0, |n| out.len() < n) {
        let b = c.u8()?;
        // the tags of the two modes do the same things
        let (tag, n) = match (wide, b) {
            (true, 0xE0..=0xE7) => (b'c', b & 7),
            (true, 0xE8..=0xEF) => (b'd', b & 7),
            (true, 0xF0) => (b'u', 0),
            (true, 0xF1) => (b'x', 0),
            (true, 0xF2) => return None,
            (true, _) => {
                out.push(u16::from_be_bytes([b, c.u8()?]));
                continue;
            }
            (false, 0x80..=0xFF) => {
                let from = windows.get(usize::from(active))?;
                put(&mut out, from.checked_add(u32::from(b & 0x7F))?)?;
                continue;
            }
            (false, 0 | 9 | 10 | 13 | 0x20..=0x7F) => {
                out.push(u16::from(b));
                continue;
            }
            (false, 0x01..=0x08) => (b'q', b.wrapping_sub(1)),
            (false, 0x0B) => (b'x', 0),
            (false, 0x0E) => (b'u', 0),
            (false, 0x0F) => (b'w', 0),
            (false, 0x10..=0x17) => (b'c', b & 7),
            (false, 0x18..=0x1F) => (b'd', b & 7),
            (false, 0x0C) => return None,
        };
        match tag {
            // one character of a window
            b'q' => {
                let ch = c.u8()?;
                let from = if ch < 0x80 { &STATIC } else { &windows };
                put(&mut out, from.get(usize::from(n))?.checked_add(u32::from(ch & 0x7F))?)?;
            }
            // one character as it is
            b'u' => out.push(u16::from_be_bytes(c.array()?)),
            b'w' => wide = true,
            // a window past the first 65,536 characters
            b'x' => {
                let at = u32::from(u16::from_be_bytes(c.array()?));
                active = at.wrapping_shr(13).to_le_bytes()[0];
                let from = (at & 0x1FFF).checked_mul(0x80)?.checked_add(0x1_0000)?;
                *windows.get_mut(usize::from(active))? = from;
                wide = false;
            }
            _ => {
                if tag == b'd' {
                    *windows.get_mut(usize::from(n))? = window(c.u8()?)?;
                }
                active = n;
                wide = false;
            }
        }
    }
    Some((String::from_utf16_lossy(&out), c.pos()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> Option<String> {
        expand(bytes, None).map(|(t, _)| t)
    }

    /// The examples of the standard, and what a phone writes.
    #[test]
    fn a_text_is_expanded() {
        assert_eq!(text(b"\xD6l flie\xDFt").unwrap(), "\u{D6}l flie\u{DF}t");
        let moscow = [0x12, 0x9C, 0xBE, 0xC1, 0xBA, 0xB2, 0xB0];
        assert_eq!(text(&moscow).unwrap(), "\u{41C}\u{43E}\u{441}\u{43A}\u{432}\u{430}");
        // a line's end, quoted from a static window
        assert_eq!(text(b"Hi\x05\x29").unwrap(), "Hi\u{2029}");
        // two bytes a character, and back
        assert_eq!(text(b"\x0F\x4E\x00\xE0A").unwrap(), "\u{4E00}A");
        // a window past the first 65,536 characters
        assert_eq!(text(b"\x0B\x01\xEC\x80").unwrap(), "\u{1F600}");
        assert_eq!(text(b"\x0E\x20\xAC\x18\x08\x90").unwrap(), "\u{20AC}\u{410}");
    }

    #[test]
    fn a_text_ends_where_its_length_says() {
        assert_eq!(expand(b"\x05\x29abc", Some(2)).unwrap(), ("\u{2029}a".into(), 3));
        assert_eq!(expand(b"", Some(0)).unwrap(), (String::new(), 0));
        assert!(expand(b"ab", Some(3)).is_none());
    }

    #[test]
    fn what_is_no_such_text_is_none() {
        for b in [
            &b"\x0C"[..],
            b"\x18\xB0a",
            b"\x18\0a",
            b"\x0F\xF2\0",
            b"\x0E\x20",
            b"\x0F\x4E",
            b"\x01",
        ] {
            assert!(text(b).is_none(), "{b:02X?}");
        }
    }
}
