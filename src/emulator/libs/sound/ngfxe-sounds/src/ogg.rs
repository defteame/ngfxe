// SPDX-License-Identifier: MPL-2.0

//! Ogg (RFC 3533) as an Opus file carries it (RFC 7845): one logical stream's pages, checked by their CRC, its packets
//! rebuilt from their lacing, and the identification header (`OpusHead`). It reads only what the set's files hold;
//! anything else is refused ([`OggError`]), never read past.

use alloc::vec::Vec;

/// Why a file is not read.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum OggError {
    /// A page does not start with `OggS`, or is cut short.
    Page,
    /// A page's CRC is not its bytes'.
    Crc,
    /// A page of another stream, or out of sequence.
    Stream,
    /// The first packet is not an `OpusHead` this reader takes (version 1, one or two channels, mapping family 0, no
    /// output gain).
    Head,
    /// No audio packet, or a granule position before the pre-skip.
    Empty,
}

impl core::fmt::Display for OggError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            OggError::Page => "not an Ogg page, or a page cut short",
            OggError::Crc => "an Ogg page's CRC does not match",
            OggError::Stream => "an Ogg page of another stream, or out of sequence",
            OggError::Head => "not an Opus identification header this reader takes",
            OggError::Empty => "no audio, or a granule position before the pre-skip",
        })
    }
}

impl core::error::Error for OggError {}

/// The CRC an Ogg page carries: polynomial `0x04C11DB7`, no reflection, initial value and final XOR 0.
#[must_use]
pub fn crc(bytes: &[u8]) -> u32 {
    let mut c = 0u32;
    for &b in bytes {
        c ^= u32::from(b) << 24;
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 {
                (c << 1) ^ 0x04C1_1DB7
            } else {
                c << 1
            };
        }
    }
    c
}

/// A stream's packets, in order, and the granule position of its last page that has one.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Packets {
    /// The packets.
    pub packets: Vec<Vec<u8>>,
    /// The last page's granule position (`-1` pages, which end no packet, skipped).
    pub granule: u64,
}

/// The packets of a file of one logical stream.
///
/// # Errors
/// [`OggError::Page`], [`OggError::Crc`], [`OggError::Stream`].
pub fn packets(b: &[u8]) -> Result<Packets, OggError> {
    let mut out = Packets::default();
    let mut cur = Vec::new();
    let mut k = 0usize;
    let mut serial = None;
    let mut seq = 0u32;
    while k < b.len() {
        let head = b.get(k..k + 27).ok_or(OggError::Page)?;
        if &head[..4] != b"OggS" || head[4] != 0 {
            return Err(OggError::Page);
        }
        let nseg = usize::from(head[26]);
        let lace = b.get(k + 27..k + 27 + nseg).ok_or(OggError::Page)?;
        let body: usize = lace.iter().map(|&l| usize::from(l)).sum();
        let end = k + 27 + nseg + body;
        let page = b.get(k..end).ok_or(OggError::Page)?;
        let mut zeroed = Vec::from(page);
        zeroed[22..26].fill(0);
        if crc(&zeroed) != u32::from_le_bytes([page[22], page[23], page[24], page[25]]) {
            return Err(OggError::Crc);
        }
        let s = u32::from_le_bytes([page[14], page[15], page[16], page[17]]);
        let n = u32::from_le_bytes([page[18], page[19], page[20], page[21]]);
        if serial.is_some_and(|x| x != s) || n != seq {
            return Err(OggError::Stream);
        }
        serial = Some(s);
        seq = seq.wrapping_add(1);
        let mut granule = [0u8; 8];
        granule.copy_from_slice(&page[6..14]);
        let g = u64::from_le_bytes(granule);
        if g != u64::MAX {
            out.granule = g;
        }
        let mut p = k + 27 + nseg;
        for &l in lace {
            let l = usize::from(l);
            cur.extend_from_slice(&b[p..p + l]);
            p += l;
            if l < 255 {
                out.packets.push(core::mem::take(&mut cur));
            }
        }
        k = end;
    }
    Ok(out)
}

/// An Opus file's identification header, as this reader takes it (RFC 7845 §5.1).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct OpusHead {
    /// 1 or 2.
    pub channels: u8,
    /// The samples at 48 kHz the decoder's output starts with, to drop.
    pub pre_skip: u16,
    /// The rate the encoder was given, for information.
    pub input_rate: u32,
}

/// The identification header's length: the magic, the version, the channels, the pre-skip, the input rate, the output
/// gain and the mapping family.
const HEAD_BYTES: usize = 19;
/// Its magic.
const HEAD_MAGIC: &[u8; 8] = b"OpusHead";
/// The version this reader takes and the writer writes.
const HEAD_VERSION: u8 = 1;

impl OpusHead {
    /// Its bytes as [`opus_head`] takes them: version 1, no output gain, mapping family 0.
    #[must_use]
    pub fn encode(&self) -> [u8; HEAD_BYTES] {
        let mut h = [0u8; HEAD_BYTES];
        h[..8].copy_from_slice(HEAD_MAGIC);
        h[8] = HEAD_VERSION;
        h[9] = self.channels;
        h[10..12].copy_from_slice(&self.pre_skip.to_le_bytes());
        h[12..16].copy_from_slice(&self.input_rate.to_le_bytes());
        h
    }
}

/// The identification header of the first packet.
///
/// # Errors
/// [`OggError::Head`].
pub fn opus_head(p: &[u8]) -> Result<OpusHead, OggError> {
    let ok = p.len() == HEAD_BYTES
        && &p[..8] == HEAD_MAGIC
        && p[8] == HEAD_VERSION
        && matches!(p[9], 1 | 2)
        && p[16..19] == [0, 0, 0];
    if !ok {
        return Err(OggError::Head);
    }
    Ok(OpusHead {
        channels: p[9],
        pre_skip: u16::from_le_bytes([p[10], p[11]]),
        input_rate: u32::from_le_bytes([p[12], p[13], p[14], p[15]]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crc_is_ogg_s() {
        // the CRC of "123456789" under Ogg's parameters (CRC-32/MPEG-2 without its initial value and inversion)
        assert_eq!(crc(b""), 0);
        assert_eq!(crc(b"123456789"), 0x89A1_897F);
    }

    #[test]
    fn a_head_is_taken_as_ours_are() {
        let mut h = Vec::from(&b"OpusHead"[..]);
        h.extend_from_slice(&[1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
        assert_eq!(
            opus_head(&h),
            Ok(OpusHead {
                channels: 2,
                pre_skip: 312,
                input_rate: 48_000
            })
        );
        h[16] = 1; // an output gain
        assert_eq!(opus_head(&h), Err(OggError::Head));
    }

    #[test]
    fn a_head_written_is_read_back() {
        let head = OpusHead {
            channels: 1,
            pre_skip: 312,
            input_rate: 16_000,
        };
        let mut laid_out = Vec::from(&b"OpusHead"[..]);
        laid_out.extend_from_slice(&[1, 1, 0x38, 0x01, 0x80, 0x3E, 0, 0, 0, 0, 0]);
        assert_eq!(head.encode()[..], laid_out[..]);
        assert_eq!(opus_head(&head.encode()), Ok(head));
    }
}
