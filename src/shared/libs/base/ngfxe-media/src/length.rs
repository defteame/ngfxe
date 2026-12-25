// SPDX-License-Identifier: MPL-2.0

//! How long a sound or a video plays, by its container alone: nothing is decoded.
//!
//! | Kind | The length |
//! |---|---|
//! | AMR, AMR-WB | its frames, 20 ms each (RFC 4867 §5.3) |
//! | 3GP, MP4 | its movie header's duration (ISO/IEC 14496-12 §8.2.2) |
//! | WAV | its data over its byte rate |

use ngfxe_bytes::endian::{be_u32, be_u64, le_u32};

use crate::kind::Kind;

/// How long `b`, a file of `kind`, plays, in milliseconds; `None` for a kind that does not say so in its container, or
/// a file that is not whole enough to.
#[must_use]
pub fn length_ms(b: &[u8], kind: Kind) -> Option<u32> {
    match kind {
        // a frame's bytes after its header, by its type; 0 for the types with no data
        Kind::Amr => speech(b, 6, [12, 13, 15, 17, 19, 20, 26, 31, 5, 0, 0, 0, 0, 0, 0, 0]),
        Kind::AmrWb => speech(b, 9, [17, 23, 32, 36, 40, 46, 50, 58, 60, 5, 0, 0, 0, 0, 0, 0]),
        Kind::ThreeGp | Kind::Mp4 => movie(b),
        Kind::Wav => wave(b),
        _ => None,
    }
}

/// `n` of `per_second` as milliseconds.
fn ms(n: u64, per_second: u32) -> Option<u32> {
    let per = u64::from(per_second);
    u32::try_from(n.checked_mul(1_000)?.checked_div(per)?).ok()
}

/// The frames from `at` on, by their types' `sizes`; the last one counts only when it is whole.
fn speech(b: &[u8], mut at: usize, sizes: [u8; 16]) -> Option<u32> {
    let mut frames = 0u64;
    while let Some(head) = b.get(at) {
        let size = sizes.get(usize::from((head >> 3) & 15)).copied().unwrap_or(0);
        at = at.checked_add(1)?.checked_add(usize::from(size))?;
        if at > b.len() {
            break;
        }
        frames = frames.checked_add(1)?;
    }
    ms(frames, 50)
}

/// What the box `name` of `b` (boxes side by side) holds.
fn inside<'a>(b: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    let mut at = 0usize;
    loop {
        let (mut head, len) = (8usize, be_u32(b, at)?);
        let end = match len {
            0 => b.len(),
            1 => {
                head = 16;
                at.checked_add(usize::try_from(be_u64(b, at.checked_add(8)?)?).ok()?)?
            }
            n => at.checked_add(usize::try_from(n).ok()?)?,
        };
        let body = at.checked_add(head)?;
        if b.get(at.checked_add(4)?..at.checked_add(8)?)? == name {
            return b.get(body..end);
        }
        if end < body {
            return None;
        }
        at = end;
    }
}

/// The movie header's duration, in the movie's own time scale.
fn movie(b: &[u8]) -> Option<u32> {
    let head = inside(inside(b, b"moov")?, b"mvhd")?;
    if head.first() == Some(&1) {
        ms(be_u64(head, 24)?, be_u32(head, 20)?)
    } else {
        ms(u64::from(be_u32(head, 16)?), be_u32(head, 12)?)
    }
}

/// The `data` chunk's octets over the `fmt ` chunk's byte rate.
fn wave(b: &[u8]) -> Option<u32> {
    let mut at = 12usize;
    let mut rate = None;
    loop {
        let name = b.get(at..at.checked_add(4)?)?;
        let len = le_u32(b, at.checked_add(4)?)?;
        let body = at.checked_add(8)?;
        match name {
            b"fmt " => rate = le_u32(b, body.checked_add(8)?),
            b"data" => return ms(u64::from(len), rate?),
            _ => {}
        }
        // chunks begin at even offsets
        at = body
            .checked_add(usize::try_from(len).ok()?)?
            .checked_next_multiple_of(2)?;
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use alloc::vec::Vec;

    use super::length_ms;
    use crate::kind::Kind;

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = (body.len() as u32 + 8).to_be_bytes().to_vec();
        b.extend_from_slice(name);
        b.extend_from_slice(body);
        b
    }

    #[test]
    fn speech_plays_for_its_frames() {
        let mut amr = b"#!AMR\n".to_vec();
        for _ in 0..50 {
            amr.push(0x3C); // 12.2 kbit/s, 31 octets
            amr.extend_from_slice(&[0; 31]);
        }
        assert_eq!(length_ms(&amr, Kind::Amr), Some(1_000));
        amr.truncate(amr.len() - 1);
        assert_eq!(length_ms(&amr, Kind::Amr), Some(980), "a cut frame plays nothing");
        assert_eq!(length_ms(b"#!AMR\n", Kind::Amr), Some(0));
    }

    #[test]
    fn a_video_plays_for_its_movie_headers_duration() {
        let mut short = alloc::vec![0u8; 20];
        short[12..16].copy_from_slice(&600u32.to_be_bytes());
        short[16..20].copy_from_slice(&1_530u32.to_be_bytes());
        let mut long = alloc::vec![0u8; 32];
        long[0] = 1;
        long[20..24].copy_from_slice(&1_000u32.to_be_bytes());
        long[24..32].copy_from_slice(&90_000u64.to_be_bytes());
        for (head, want) in [(short, 2_550), (long, 90_000)] {
            let mut file = boxed(b"ftyp", b"3gp4\0\0\0\0");
            file.extend(boxed(b"mdat", &[0; 40]));
            file.extend(boxed(b"moov", &boxed(b"mvhd", &head)));
            assert_eq!(length_ms(&file, Kind::ThreeGp), Some(want));
            for n in 0..file.len() {
                assert_eq!(length_ms(&file[..n], Kind::ThreeGp), None, "cut at {n}");
            }
        }
        // no time scale, no length
        let none = boxed(b"moov", &boxed(b"mvhd", &[0; 20]));
        assert_eq!(length_ms(&none, Kind::Mp4), None);
    }

    #[test]
    fn a_wave_plays_for_its_data() {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&[1, 0, 1, 0]);
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&[2, 0, 16, 0]);
        wav.extend_from_slice(b"LIST");
        wav.extend_from_slice(&3u32.to_le_bytes());
        wav.extend_from_slice(b"abc\0data");
        wav.extend_from_slice(&24_000u32.to_le_bytes());
        assert_eq!(length_ms(&wav, Kind::Wav), Some(1_500));
        assert_eq!(length_ms(b"ID3", Kind::Mp3), None);
    }
}
