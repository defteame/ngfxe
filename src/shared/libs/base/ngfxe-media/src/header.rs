// SPDX-License-Identifier: MPL-2.0

//! Pictures and tones: each format recognised by its own bytes and its header read with every offset bounded — what an
//! install plan needs (the format, a picture's size) and what shows a file is what it says. Nothing is decoded.
//!
//! | Format | Recognised by | Read |
//! |---|---|---|
//! | JPEG | `FF D8 FF` | the first SOF segment's height and width (ITU-T T.81 §B.2) |
//! | GIF | `GIF87a`, `GIF89a` | the logical screen's width and height |
//! | PNG | the eight-byte signature and an `IHDR` first | its width and height |
//! | BMP | `BM` and a DIB header of 12 or 40 bytes or more | its width and height |
//! | WBMP | type 0, a fixed header of 0, the name `.wbmp` (it has no magic) | its multi-byte width and height; the data's length |
//! | MIDI | `MThd` of length 6, format 0–2, then `MTrk` chunks | the format, the tracks, the division |
//! | Nokia ringing tone | `02 4A 3A` (Smart Messaging: a command part of two commands, ringing-tone programming then sound) | — |
//! | AMR | `#!AMR\n` or `#!AMR-WB\n` | — |

use core::fmt;

use ngfxe_bytes::endian::{be_u16, be_u32, le_u16, le_u32};

/// A picture format.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PictureFormat {
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// PNG.
    Png,
    /// Windows bitmap.
    Bmp,
    /// Wireless bitmap, type 0.
    Wbmp,
}

impl PictureFormat {
    /// The file extension a phone's services type the format by.
    pub const fn extension(self) -> &'static str {
        match self {
            PictureFormat::Jpeg => "jpg",
            PictureFormat::Gif => "gif",
            PictureFormat::Png => "png",
            PictureFormat::Bmp => "bmp",
            PictureFormat::Wbmp => "wbmp",
        }
    }

    /// Its MIME type.
    pub const fn mime(self) -> &'static str {
        match self {
            PictureFormat::Jpeg => "image/jpeg",
            PictureFormat::Gif => "image/gif",
            PictureFormat::Png => "image/png",
            PictureFormat::Bmp => "image/bmp",
            PictureFormat::Wbmp => "image/vnd.wap.wbmp",
        }
    }
}

/// A picture's header, read.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Picture {
    /// Its format.
    pub format: PictureFormat,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

/// Why a picture or a tone was refused.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MediaError {
    /// Its header is cut short or inconsistent: which part.
    Malformed(&'static str),
    /// A dimension of zero or beyond 65,535.
    Size,
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MediaError::Malformed(w) => write!(f, "a damaged file: {w}"),
            MediaError::Size => f.write_str("a picture of no size, or larger than 65,535 pixels a side"),
        }
    }
}

impl core::error::Error for MediaError {}

fn sized(format: PictureFormat, width: u32, height: u32) -> Result<Picture, MediaError> {
    if width == 0 || height == 0 || width > 0xFFFF || height > 0xFFFF {
        return Err(MediaError::Size);
    }
    Ok(Picture { format, width, height })
}

/// The picture format `b` starts with (WBMP, which has no magic, only when `name` ends in `.wbmp`).
pub fn picture_format(b: &[u8], name: &str) -> Option<PictureFormat> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(PictureFormat::Jpeg)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some(PictureFormat::Gif)
    } else if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(PictureFormat::Png)
    } else if b.starts_with(b"BM") && b.len() >= 26 {
        Some(PictureFormat::Bmp)
    } else if b.starts_with(&[0, 0]) && name.to_ascii_lowercase().ends_with(".wbmp") {
        Some(PictureFormat::Wbmp)
    } else {
        None
    }
}

/// A WBMP multi-byte integer at `*i`: seven bits a byte, the high bit set on all but the last (at most four bytes).
fn wbmp_int(b: &[u8], i: &mut usize) -> Option<u32> {
    let mut v: u32 = 0;
    for _ in 0..4 {
        let x = *b.get(*i)?;
        *i = i.checked_add(1)?;
        v = (v << 7) | u32::from(x & 0x7F);
        if x & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// Reads a picture's header.
///
/// # Errors
///
/// [`MediaError`]: not a picture this reader knows, or a header that is cut short or of no size.
pub fn picture(b: &[u8], name: &str) -> Result<Picture, MediaError> {
    let m = MediaError::Malformed;
    match picture_format(b, name) {
        Some(PictureFormat::Jpeg) => {
            // segments from after SOI: FF xx, a length, until an SOFn
            let mut rest = b.get(2..).unwrap_or_default();
            loop {
                while let [0xFF, next @ ..] = rest
                    && next.first() == Some(&0xFF)
                {
                    rest = next; // fill bytes
                }
                let [0xFF, marker, segment @ ..] = rest else {
                    return Err(m("a JPEG segment"));
                };
                if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                    let h = be_u16(segment, 3).ok_or(m("a JPEG frame header"))?;
                    let w = be_u16(segment, 5).ok_or(m("a JPEG frame header"))?;
                    return sized(PictureFormat::Jpeg, u32::from(w), u32::from(h));
                }
                if matches!(marker, 0xD9 | 0xDA) {
                    return Err(m("a JPEG with no frame header before its scan"));
                }
                let len = usize::from(be_u16(segment, 0).ok_or(m("a JPEG segment length"))?);
                if len < 2 {
                    return Err(m("a JPEG segment length"));
                }
                rest = segment.get(len..).unwrap_or_default();
            }
        }
        Some(PictureFormat::Gif) => {
            let w = le_u16(b, 6).ok_or(m("a GIF screen descriptor"))?;
            let h = le_u16(b, 8).ok_or(m("a GIF screen descriptor"))?;
            sized(PictureFormat::Gif, u32::from(w), u32::from(h))
        }
        Some(PictureFormat::Png) => {
            if b.get(12..16) != Some(b"IHDR") || be_u32(b, 8) != Some(13) {
                return Err(m("a PNG whose first chunk is not IHDR"));
            }
            let w = be_u32(b, 16).ok_or(m("a PNG header"))?;
            let h = be_u32(b, 20).ok_or(m("a PNG header"))?;
            sized(PictureFormat::Png, w, h)
        }
        Some(PictureFormat::Bmp) => {
            let dib = le_u32(b, 14).ok_or(m("a BMP header"))?;
            let (w, h) = if dib == 12 {
                (
                    u32::from(le_u16(b, 18).ok_or(m("a BMP header"))?),
                    u32::from(le_u16(b, 20).ok_or(m("a BMP header"))?),
                )
            } else if dib >= 40 {
                let w = le_u32(b, 18).ok_or(m("a BMP header"))?;
                let h = le_u32(b, 22).ok_or(m("a BMP header"))? as i32;
                (w, h.unsigned_abs())
            } else {
                return Err(m("a BMP header of an unknown size"));
            };
            sized(PictureFormat::Bmp, w, h)
        }
        Some(PictureFormat::Wbmp) => {
            let mut i = 2;
            let w = wbmp_int(b, &mut i).ok_or(m("a WBMP width"))?;
            let h = wbmp_int(b, &mut i).ok_or(m("a WBMP height"))?;
            let p = sized(PictureFormat::Wbmp, w, h)?;
            let need = u64::from(w.div_ceil(8)).saturating_mul(u64::from(h));
            if b.len().saturating_sub(i) as u64 != need {
                return Err(m("a WBMP whose data is not its size"));
            }
            Ok(p)
        }
        None => Err(m("not a picture of a known format")),
    }
}

/// A standard MIDI file's header.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Midi {
    /// The format: 0 one track, 1 simultaneous tracks, 2 sequences.
    pub format: u16,
    /// The tracks.
    pub tracks: u16,
    /// The division (ticks per quarter note, or SMPTE when bit 15 is set).
    pub division: u16,
}

/// Whether `b` starts as a standard MIDI file.
pub fn is_midi(b: &[u8]) -> bool {
    b.starts_with(b"MThd")
}

/// Reads a standard MIDI file's header and walks its chunks to the end: every `MTrk` present and within the file.
///
/// # Errors
///
/// [`MediaError::Malformed`] naming what is wrong.
pub fn midi(b: &[u8]) -> Result<Midi, MediaError> {
    let m = MediaError::Malformed;
    if !is_midi(b) || be_u32(b, 4) != Some(6) {
        return Err(m("a MIDI header"));
    }
    let format = be_u16(b, 8).ok_or(m("a MIDI header"))?;
    let tracks = be_u16(b, 10).ok_or(m("a MIDI header"))?;
    let division = be_u16(b, 12).ok_or(m("a MIDI header"))?;
    if format > 2 || tracks == 0 || (format == 0 && tracks != 1) {
        return Err(m("a MIDI header's format and tracks"));
    }
    let mut i = 14usize;
    let mut seen = 0u16;
    while i < b.len() {
        let rest = b.get(i..).unwrap_or_default();
        let len = be_u32(rest, 4).ok_or(m("a MIDI chunk"))? as usize;
        let end = len
            .checked_add(8)
            .and_then(|n| i.checked_add(n))
            .ok_or(m("a MIDI chunk"))?;
        if end > b.len() {
            return Err(m("a MIDI chunk runs past the file"));
        }
        if rest.starts_with(b"MTrk") {
            seen = seen.saturating_add(1);
        }
        i = end;
    }
    if seen != tracks {
        return Err(m("a MIDI file whose tracks are not its header's"));
    }
    Ok(Midi {
        format,
        tracks,
        division,
    })
}

/// Whether `b` is a Nokia ringing tone in the Smart Messaging binary form: a command part of two commands,
/// ringing-tone programming (`0100101`) then sound (`0011101`) — `02 4A 3A` (Nokia's Smart Messaging Specification
/// 3.0.0, §3.6.6, read for facts).
pub fn is_nokia_tone(b: &[u8]) -> bool {
    b.len() >= 4 && b.starts_with(&[0x02, 0x4A, 0x3A])
}

/// Whether `b` is an AMR speech file (RFC 4867 §5: `#!AMR\n`, `#!AMR-WB\n`).
pub fn is_amr(b: &[u8]) -> bool {
    b.starts_with(b"#!AMR\n") || b.starts_with(b"#!AMR-WB\n")
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn headers_read_and_their_refusals() {
        let gif = [b"GIF89a".as_slice(), &[40, 0, 30, 0, 0x80, 0, 0]].concat();
        assert_eq!(
            picture(&gif, "a.gif").unwrap(),
            Picture {
                format: PictureFormat::Gif,
                width: 40,
                height: 30
            }
        );
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&[0, 0, 0, 16, 0, 0, 0, 8, 8, 2, 0, 0, 0]);
        assert_eq!(picture(&png, "x").unwrap().height, 8);
        let wbmp = [0, 0, 8, 2, 0xFF, 0x00];
        assert_eq!(picture(&wbmp, "w.WBMP").unwrap().width, 8);
        assert!(picture(&wbmp, "w.bin").is_err());
        assert!(picture(&wbmp[..5], "w.wbmp").is_err());
        let zero = [b"GIF87a".as_slice(), &[0, 0, 1, 0]].concat();
        assert_eq!(picture(&zero, "z.gif"), Err(MediaError::Size));
        // a JPEG: SOI, APP0 of 16, SOF0 with 8 x 16
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0xFF, 0xC0, 0, 11, 8,
            0, 16, 0, 8, 1, 1, 0x11, 0,
        ];
        assert_eq!(
            picture(&jpeg, "j.jpg").unwrap(),
            Picture {
                format: PictureFormat::Jpeg,
                width: 8,
                height: 16
            }
        );
        for n in 0..jpeg.len() {
            let _ = picture(&jpeg[..n], "j.jpg");
        }
    }

    #[test]
    fn a_midi_file_walks_to_its_end() {
        let mut f = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk\0\0\0\x04".to_vec();
        f.extend_from_slice(&[0, 0xFF, 0x2F, 0]);
        assert_eq!(
            midi(&f).unwrap(),
            Midi {
                format: 0,
                tracks: 1,
                division: 480
            }
        );
        assert!(midi(&f[..f.len() - 1]).is_err());
        assert!(is_nokia_tone(&[0x02, 0x4A, 0x3A, 0x51]));
        assert!(!is_nokia_tone(&[0x02, 0x4A, 0x3A]));
        assert!(is_amr(b"#!AMR\n\x3c"));
    }
}
