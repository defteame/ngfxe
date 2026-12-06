// SPDX-License-Identifier: MPL-2.0

//! gzip's framing (RFC 1952) around a raw DEFLATE stream: the member header and the trailer's check. The stream
//! between them is [`deflate`](crate::deflate)'s.
//!
//! ```text
//! member   1F 8B 08 ‖ FLG ‖ MTIME u32le ‖ XFL ‖ OS ‖ [FEXTRA u16le n, n bytes] ‖ [FNAME\0] ‖ [FCOMMENT\0] ‖ [FHCRC u16le]
//!          ‖ raw DEFLATE ‖ CRC-32 u32le ‖ ISIZE u32le (the output length mod 2^32)
//! ```

use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32};

/// The member magic and the only method (8, DEFLATE).
pub const MAGIC: [u8; 3] = [0x1F, 0x8B, 0x08];
/// `FTEXT`: a hint that the data is text, which the reader ignores (kept so the flag set is RFC 1952's whole).
pub const FTEXT: u8 = 0x01;
/// `FHCRC`.
pub const FHCRC: u8 = 0x02;
/// `FEXTRA`.
pub const FEXTRA: u8 = 0x04;
/// `FNAME`.
pub const FNAME: u8 = 0x08;
/// `FCOMMENT`.
pub const FCOMMENT: u8 = 0x10;
/// The reserved flag bits (5–7).
pub const RESERVED: u8 = 0xE0;
/// The fixed header's length.
pub const HEADER_LEN: usize = 10;
/// The trailer's length.
pub const TRAILER_LEN: u64 = 8;
/// The longest name or comment read (RFC 1952 sets none; 64 KiB is generous).
pub const STRING_MAX: usize = 64 << 10;

/// Why a member header does not parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// Not `1F 8B 08`.
    Magic,
    /// A reserved flag bit (5–7) is set.
    Reserved,
    /// The header runs past the bytes given.
    Short,
    /// `FHCRC` is set and the CRC-16 disagrees.
    HeaderCrc,
}

/// A member's header (RFC 1952 §2.3.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberHeader {
    /// `FLG`.
    pub flags: u8,
    /// `MTIME` (0 = none).
    pub mtime: u32,
    /// `XFL`.
    pub xfl: u8,
    /// `OS`.
    pub os: u8,
    /// `FNAME`, without its NUL, when present.
    pub name: Option<Vec<u8>>,
    /// The header's whole length (the DEFLATE stream starts here).
    pub len: usize,
}

/// Parses a member header from the start of `b` (which must hold the whole header): every optional field, a name or
/// comment of at most [`STRING_MAX`] bytes, and `FHCRC` checked (the low half of the header's CRC-32).
///
/// # Errors
/// [`HeaderError`].
pub fn member_header(b: &[u8]) -> Result<MemberHeader, HeaderError> {
    if b.get(..3) != Some(&MAGIC[..]) {
        return Err(if b.len() < 3 {
            HeaderError::Short
        } else {
            HeaderError::Magic
        });
    }
    let flags = *b.get(3).ok_or(HeaderError::Short)?;
    if flags & RESERVED != 0 {
        return Err(HeaderError::Reserved);
    }
    let mtime = le_u32(b, 4).ok_or(HeaderError::Short)?;
    let xfl = *b.get(8).ok_or(HeaderError::Short)?;
    let os = *b.get(9).ok_or(HeaderError::Short)?;
    let mut p = HEADER_LEN;
    if flags & FEXTRA != 0 {
        let n = usize::from(le_u16(b, p).ok_or(HeaderError::Short)?);
        p = p.checked_add(2 + n).ok_or(HeaderError::Short)?;
        if p > b.len() {
            return Err(HeaderError::Short);
        }
    }
    let mut name = None;
    for bit in [FNAME, FCOMMENT] {
        if flags & bit != 0 {
            let rest = b.get(p..).ok_or(HeaderError::Short)?;
            let z = rest
                .iter()
                .take(STRING_MAX)
                .position(|&c| c == 0)
                .ok_or(HeaderError::Short)?;
            if bit == FNAME {
                name = Some(rest.get(..z).unwrap_or_default().to_vec());
            }
            p = p.checked_add(z.saturating_add(1)).ok_or(HeaderError::Short)?;
        }
    }
    if flags & FHCRC != 0 {
        let want = le_u16(b, p).ok_or(HeaderError::Short)?;
        let got = (ngfxe_digest::crc32(b.get(..p).ok_or(HeaderError::Short)?) & 0xFFFF) as u16;
        if want != got {
            return Err(HeaderError::HeaderCrc);
        }
        p = p.checked_add(2).ok_or(HeaderError::Short)?;
    }
    Ok(MemberHeader {
        flags,
        mtime,
        xfl,
        os,
        name,
        len: p,
    })
}

/// Whether a member's trailer holds for what its stream gave: its CRC-32 is `computed`, and its ISIZE is `produced`
/// modulo 2^32.
#[must_use]
pub fn trailer_ok(crc32: u32, isize: u32, computed: u32, produced: u64) -> bool {
    crc32 == computed && u64::from(isize) == produced & 0xFFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::{FCOMMENT, FEXTRA, FHCRC, FNAME, HeaderError, member_header, trailer_ok};

    #[test]
    fn headers_with_every_optional_field() {
        let mut h = alloc::vec![0x1F, 0x8B, 8, FEXTRA | FNAME | FCOMMENT | FHCRC, 1, 2, 3, 4, 2, 11];
        h.extend_from_slice(&3u16.to_le_bytes());
        h.extend_from_slice(b"xyz");
        h.extend_from_slice(b"a.bin\0comment\0");
        let crc = (ngfxe_digest::crc32(&h) & 0xFFFF) as u16;
        h.extend_from_slice(&crc.to_le_bytes());
        let m = member_header(&h).unwrap();
        assert_eq!((m.len, m.os, m.mtime), (h.len(), 11, 0x0403_0201));
        assert_eq!(m.name.as_deref(), Some(&b"a.bin"[..]));
        let mut bad_crc = h.clone();
        *bad_crc.last_mut().unwrap() ^= 1;
        assert_eq!(member_header(&bad_crc), Err(HeaderError::HeaderCrc));
        assert_eq!(member_header(&h[..h.len() - 1]), Err(HeaderError::Short));
        assert_eq!(
            member_header(&[0x1F, 0x8B, 8, 0x20, 0, 0, 0, 0, 0, 0]),
            Err(HeaderError::Reserved)
        );
        assert_eq!(
            member_header(&[0x1F, 0x8B, 9, 0, 0, 0, 0, 0, 0, 0]),
            Err(HeaderError::Magic)
        );
    }

    #[test]
    fn a_trailer_holds_the_length_modulo_two_to_the_32() {
        assert!(trailer_ok(7, 5, 7, 5));
        assert!(trailer_ok(7, 5, 7, (1 << 32) + 5));
        assert!(!trailer_ok(7, 5, 8, 5));
        assert!(!trailer_ok(7, 5, 7, 6));
    }
}
