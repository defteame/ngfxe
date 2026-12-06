// SPDX-License-Identifier: MPL-2.0

//! A published image's file: one gzip member (RFC 1952) holding the die.
//!
//! [`gzip`] writes it reproducibly: no file name, `MTIME` 0, `XFL` 2, `OS` 255 (unknown), DEFLATE level 9. The same
//! die makes the same bytes on every host, so a manifest published twice from one cache names the same SHA-256s.
//!
//! [`gunzip`] skips the header's optional fields, so a member another tool wrote reads too. The output may pass neither
//! the caller's limit (the manifest's size for the die) nor the trailer's size, the DEFLATE stream must end exactly at
//! the trailer, and the trailer's CRC-32 and length must match the output.

use std::fmt;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
use ngfxe_bytes::endian::{le_u16, le_u32};

/// The header [`gzip`] writes.
const HEADER: [u8; 10] = [0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 2, 255];
/// `FLG`'s bits (RFC 1952 §2.3.1).
const FHCRC: u8 = 0x02;
const FEXTRA: u8 = 0x04;
const FNAME: u8 = 0x08;
const FCOMMENT: u8 = 0x10;
const RESERVED: u8 = 0xE0;
/// DEFLATE's level.
const LEVEL: u8 = 9;

/// Why a gzip member does not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GzipError {
    /// Shorter than a header and a trailer.
    Short,
    /// Not a gzip member (`1F 8B`).
    NotGzip,
    /// A compression method other than DEFLATE.
    Method(u8),
    /// Reserved flag bits set.
    Flags(u8),
    /// The header's optional fields run past the data, or its CRC-16 is wrong.
    Header,
    /// The trailer claims more than the limit.
    TooLarge {
        /// What the trailer claims.
        claimed: u64,
        /// The limit.
        limit: u64,
    },
    /// The DEFLATE stream does not decode: why.
    Corrupt(String),
    /// The stream ends before the trailer (a second member, or bytes after the stream).
    Trailing(usize),
    /// The output is not the length the trailer says.
    Length {
        /// The trailer's.
        want: u64,
        /// The output's (at least).
        got: u64,
    },
    /// The output's CRC-32 is not the trailer's.
    Crc {
        /// The trailer's.
        want: u32,
        /// The output's.
        got: u32,
    },
}

impl fmt::Display for GzipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GzipError::Short => f.write_str("too short for a gzip member"),
            GzipError::NotGzip => f.write_str("not a gzip member (no 1F 8B)"),
            GzipError::Method(m) => write!(f, "compression method {m}, not DEFLATE"),
            GzipError::Flags(b) => write!(f, "reserved flag bits set (FLG 0x{b:02X})"),
            GzipError::Header => f.write_str("the member's header is cut short or its CRC-16 is wrong"),
            GzipError::TooLarge { claimed, limit } => {
                write!(f, "it claims {claimed} bytes; at most {limit} are expected")
            }
            GzipError::Corrupt(why) => write!(f, "the DEFLATE stream does not decode ({why})"),
            GzipError::Trailing(n) => write!(f, "{n} bytes follow the DEFLATE stream before the trailer"),
            GzipError::Length { want, got } => {
                write!(f, "it inflates to {got} bytes; its trailer says {want}")
            }
            GzipError::Crc { want, got } => {
                write!(f, "its CRC-32 is {got:08x}; its trailer says {want:08x}")
            }
        }
    }
}

impl std::error::Error for GzipError {}

/// `data` as one reproducible gzip member.
#[must_use]
pub fn gzip(data: &[u8]) -> Vec<u8> {
    let body = miniz_oxide::deflate::compress_to_vec(data, LEVEL);
    let mut out = Vec::with_capacity(body.len() + HEADER.len() + 8);
    out.extend_from_slice(&HEADER);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
    // ISIZE: the length modulo 2^32
    out.extend_from_slice(&((data.len() as u64 & 0xFFFF_FFFF) as u32).to_le_bytes());
    out
}

/// Where the DEFLATE stream starts: past the header and its optional fields.
fn body_start(gz: &[u8], end: usize) -> Result<usize, GzipError> {
    let flg = gz.get(3).copied().ok_or(GzipError::Short)?;
    let mut pos = 10usize;
    if flg & FEXTRA != 0 {
        let xlen = le_u16(gz, pos).map(usize::from).ok_or(GzipError::Header)?;
        pos += 2 + xlen;
    }
    for bit in [FNAME, FCOMMENT] {
        if flg & bit != 0 {
            let nul = gz
                .get(pos..end)
                .and_then(|rest| rest.iter().position(|&c| c == 0))
                .ok_or(GzipError::Header)?;
            pos += nul + 1;
        }
    }
    if flg & FHCRC != 0 {
        let want = gz
            .get(pos..pos + 2)
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .ok_or(GzipError::Header)?;
        let got = (crc32fast::hash(gz.get(..pos).ok_or(GzipError::Header)?) & 0xFFFF) as u16;
        if want != got {
            return Err(GzipError::Header);
        }
        pos += 2;
    }
    if pos > end {
        return Err(GzipError::Header);
    }
    Ok(pos)
}

/// The data of one gzip member, at most `limit` bytes.
///
/// # Errors
/// [`GzipError`].
pub fn gunzip(gz: &[u8], limit: u64) -> Result<Vec<u8>, GzipError> {
    if gz.len() < HEADER.len() + 8 {
        return Err(GzipError::Short);
    }
    if gz.get(..2) != Some(&[0x1F, 0x8B]) {
        return Err(GzipError::NotGzip);
    }
    match gz.get(2..4) {
        Some([8, flg]) if flg & RESERVED != 0 => return Err(GzipError::Flags(*flg)),
        Some([8, _]) => {}
        Some([m, _]) => return Err(GzipError::Method(*m)),
        _ => return Err(GzipError::Short),
    }
    let end = gz.len() - 8;
    let start = body_start(gz, end)?;
    let (want_crc, claimed) = match (le_u32(gz, end), le_u32(gz, end + 4)) {
        (Some(c), Some(n)) => (c, u64::from(n)),
        _ => return Err(GzipError::Short),
    };
    if claimed > limit {
        return Err(GzipError::TooLarge { claimed, limit });
    }
    let body = gz.get(start..end).ok_or(GzipError::Header)?;
    // one buffer of the trailer's length (bounded above): a longer stream stops at its end
    let cap = usize::try_from(claimed).map_err(|_| GzipError::TooLarge { claimed, limit })?;
    let mut out = vec![0u8; cap.max(1)];
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let r = inflate(&mut state, body, &mut out, MZFlush::Finish);
    match r.status {
        Ok(MZStatus::StreamEnd) => {}
        Err(MZError::Buf) if r.bytes_written == out.len() && r.bytes_written as u64 >= claimed => {
            return Err(GzipError::Length {
                want: claimed,
                got: r.bytes_written as u64 + 1,
            });
        }
        Err(MZError::Buf) => return Err(GzipError::Corrupt("the stream is cut short".to_owned())),
        Err(e) => return Err(GzipError::Corrupt(format!("{e:?}"))),
        Ok(s) => return Err(GzipError::Corrupt(format!("{s:?} before the stream's end"))),
    }
    if r.bytes_consumed != body.len() {
        return Err(GzipError::Trailing(body.len() - r.bytes_consumed));
    }
    if r.bytes_written as u64 != claimed {
        return Err(GzipError::Length {
            want: claimed,
            got: r.bytes_written as u64,
        });
    }
    out.truncate(r.bytes_written);
    let got = crc32fast::hash(&out);
    if got != want_crc {
        return Err(GzipError::Crc { want: want_crc, got });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes a die is like: long runs of the erased 0xFF and patterned stretches.
    fn die_like(n: usize) -> Vec<u8> {
        (0..n)
            .map(|i| {
                if (i / 4096) % 3 == 0 {
                    0xFF
                } else {
                    ((i * 131 + 7) % 251) as u8
                }
            })
            .collect()
    }

    #[test]
    fn a_member_round_trips_and_is_reproducible() {
        let d = die_like(300_000);
        let gz = gzip(&d);
        assert!(gz.len() < d.len() / 2, "it compresses: {} of {}", gz.len(), d.len());
        assert_eq!(gz.get(..10), Some(&HEADER[..]));
        assert_eq!(gunzip(&gz, d.len() as u64).unwrap(), d);
        assert_eq!(gzip(&d), gz, "the same bytes every time");
        assert_eq!(gunzip(&gzip(&[]), 0).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn a_member_another_tool_wrote_reads() {
        // FNAME, FCOMMENT, FEXTRA and FHCRC set: the fields are skipped, the header's CRC-16 checked
        let d = die_like(5000);
        let body = miniz_oxide::deflate::compress_to_vec(&d, 6);
        let mut gz = vec![0x1F, 0x8B, 8, FEXTRA | FNAME | FCOMMENT | FHCRC, 1, 2, 3, 4, 0, 3];
        gz.extend_from_slice(&[4, 0, b'A', b'B', 2, 0]);
        gz.extend_from_slice(b"die.nor\0a comment\0");
        let crc = (crc32fast::hash(&gz) & 0xFFFF) as u16;
        gz.extend_from_slice(&crc.to_le_bytes());
        gz.extend_from_slice(&body);
        gz.extend_from_slice(&crc32fast::hash(&d).to_le_bytes());
        gz.extend_from_slice(&(d.len() as u32).to_le_bytes());
        assert_eq!(gunzip(&gz, 1 << 20).unwrap(), d);
        let hdr_crc_at = gz.len() - body.len() - 8 - 2;
        gz[hdr_crc_at] ^= 1;
        assert_eq!(gunzip(&gz, 1 << 20), Err(GzipError::Header));
    }

    #[test]
    fn a_bad_member_is_refused() {
        let d = die_like(70_000);
        let gz = gzip(&d);
        let n = d.len() as u64;
        assert_eq!(gunzip(&gz[..10], n), Err(GzipError::Short));
        assert_eq!(gunzip(b"PK\x03\x04 not a gzip at all", n), Err(GzipError::NotGzip));
        assert_eq!(
            gunzip(&gz, n - 1),
            Err(GzipError::TooLarge {
                claimed: n,
                limit: n - 1
            })
        );
        let mut crc = gz.clone();
        let at = crc.len() - 8;
        crc[at] ^= 0x55;
        assert!(matches!(gunzip(&crc, n), Err(GzipError::Crc { .. })));
        let mut short = gz.clone();
        let at = short.len() - 4;
        short[at..].copy_from_slice(&((n - 10) as u32).to_le_bytes());
        assert!(matches!(gunzip(&short, n), Err(GzipError::Length { .. })));
        let mut long = gz.clone();
        long[at..].copy_from_slice(&((n + 10) as u32).to_le_bytes());
        assert_eq!(gunzip(&long, n + 10), Err(GzipError::Length { want: n + 10, got: n }));
        let mut two = gz.clone();
        two.splice(gz.len() - 8..gz.len() - 8, gzip(b"x"));
        assert!(matches!(gunzip(&two, n), Err(GzipError::Trailing(_))));
        let mut flipped = gz.clone();
        flipped[40] ^= 0xFF;
        assert!(gunzip(&flipped, n).is_err(), "a flipped byte in the stream is found");
        let mut method = gz;
        method[2] = 9;
        assert_eq!(gunzip(&method, n), Err(GzipError::Method(9)));
    }
}
