// SPDX-License-Identifier: MPL-2.0

//! Music as the phones' players read it, from its frames whatever its name: an MP3 (MPEG audio, layer III) and AAC in
//! ADTS frames, told from AAC in an MP4 file, which no phone here plays.
//!
//! An MP3's frames are read as ISO/IEC 11172-3 §2.4.2.3 and 13818-3 lay their headers out: a sync of 11 bits, the
//! version (MPEG-1, 2 or 2.5), the layer, the bitrate and sampling rate indices, the padding bit, the channel mode, the
//! copyright, original and emphasis bits. An ID3v2 tag before the first frame is passed over (its size in the tag's own
//! header). A first frame that holds a `Xing`, `Info` or `VBRI` header is a tag frame, as encoders write one to say how
//! long the file is.
//!
//! The 6230's 05.50 checks each frame's header against its first's, masked with `0x001E0CCF` (the version, the layer,
//! the sampling rate, the channel mode, the copyright, original and emphasis bits; not the bitrate, the padding, the
//! private bit or the mode extension), and stops on a difference \[C:fw: the A-DSP's MP3 code, the mask its two
//! immediates; C:run: a file whose tag frame differs so resets the phone or stops after a second\]. ffmpeg writes its
//! tag frame with none of the three flags and a plain channel mode, so its files differ there; LAME's own tag frame
//! copies the music's flags.

/// An MP3's first frames, as read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mp3 {
    /// The first frame's header.
    pub first: u32,
    /// The second frame's header, where the file holds one.
    pub second: Option<u32>,
    /// The first frame is a tag frame (`Xing`, `Info` or `VBRI`).
    pub tag: bool,
}

/// What the 6230 compares of each frame's header with its first's \[C:fw\].
pub const FIRST_FRAME_MASK: u32 = 0x001E_0CCF;

impl Mp3 {
    /// Whether the first frame is a tag frame whose header differs from the second's in what the 6230 compares: the
    /// file the phone stops on.
    #[must_use]
    pub const fn tag_differs(&self) -> bool {
        match self.second {
            Some(s) => self.tag && (self.first ^ s) & FIRST_FRAME_MASK != 0,
            None => false,
        }
    }
}

/// The bytes of an ID3v2 tag at the start of `b` (its header, its size, a footer where its flags say so), 0 where there
/// is none (ID3v2.4 §3.1).
fn id3_len(b: &[u8]) -> usize {
    match b {
        [b'I', b'D', b'3', _, _, flags, s0, s1, s2, s3, ..] if [s0, s1, s2, s3].iter().all(|s| **s < 0x80) => {
            let size = [s0, s1, s2, s3].iter().fold(0usize, |n, s| (n << 7) | usize::from(**s));
            let footer = if flags & 0x10 != 0 { 10 } else { 0 };
            size.saturating_add(10).saturating_add(footer)
        }
        _ => 0,
    }
}

/// The big-endian word at `at`.
fn word(b: &[u8], at: usize) -> Option<u32> {
    let w = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([w[0], w[1], w[2], w[3]]))
}

/// A layer III frame's length in bytes from its header `h`; `None` for a header that is not one.
fn mp3_frame(h: u32) -> Option<usize> {
    const MPEG1: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const MPEG2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    if h >> 21 != 0x7FF {
        return None;
    }
    let version = (h >> 19) & 3;
    let layer = (h >> 17) & 3;
    let bitrate = ((h >> 12) & 0xF) as usize;
    let rate = (h >> 10) & 3;
    // reserved version, not layer III, the free or the bad bitrate, the reserved sampling rate
    if version == 1 || layer != 1 || bitrate == 0 || bitrate == 15 || rate == 3 {
        return None;
    }
    let base = [44_100u32, 48_000, 32_000][rate as usize];
    let (hz, kbps, per) = match version {
        3 => (base, MPEG1[bitrate], 144_000),
        2 => (base / 2, MPEG2[bitrate], 72_000),
        _ => (base / 4, MPEG2[bitrate], 72_000),
    };
    let padding = (h >> 9) & 1;
    usize::try_from(per * kbps / hz + padding).ok()
}

/// Whether the frame at `at`, of header `h`, holds a tag: `Xing` or `Info` after its side information, or `VBRI` at 36.
fn tag_frame(b: &[u8], at: usize, h: u32) -> bool {
    let mono = (h >> 6) & 3 == 3;
    let side = match ((h >> 19) & 3 == 3, mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };
    let at_name = |off: usize, name: &[u8]| {
        at.checked_add(4 + off)
            .and_then(|s| b.get(s..s.checked_add(4)?))
            .is_some_and(|n| n == name)
    };
    at_name(side, b"Xing")
        || at_name(side, b"Info")
        || at.checked_add(36).and_then(|s| b.get(s..s + 4)) == Some(b"VBRI")
}

/// `b` as an MP3: its first frame after any ID3v2 tag, and the frame after it where the file reaches it, which must be
/// one of the same version, layer and sampling rate; `None` for bytes that are no MPEG audio of layer III.
#[must_use]
pub fn mp3(b: &[u8]) -> Option<Mp3> {
    let at = id3_len(b);
    let first = word(b, at)?;
    let len = mp3_frame(first)?;
    let next = at.checked_add(len)?;
    let second = match word(b, next) {
        Some(h) => {
            mp3_frame(h)?;
            // the same stream: its version, layer and sampling rate
            if (h ^ first) & 0x001E_0C00 != 0 {
                return None;
            }
            Some(h)
        }
        // a file of one frame, or cut inside the second's header
        None => None,
    };
    Some(Mp3 {
        first,
        second,
        tag: tag_frame(b, at, first),
    })
}

/// Whether `b`, after any ID3v2 tag, is AAC in ADTS frames (ISO/IEC 13818-7 §6.2): the sync of 12 bits, layer 0, a
/// sampling rate index the table has, a frame length past its header; and the next frame's sync where the file reaches
/// it.
#[must_use]
pub fn adts(b: &[u8]) -> bool {
    let at = id3_len(b);
    let frame = |at: usize| -> Option<usize> {
        let h = b.get(at..at.checked_add(7)?)?;
        if h[0] != 0xFF || h[1] & 0xF6 != 0xF0 || (h[2] >> 2) & 0xF > 12 {
            return None;
        }
        let len = (usize::from(h[3] & 3) << 11) | (usize::from(h[4]) << 3) | usize::from(h[5] >> 5);
        (len > 7).then_some(len)
    };
    let Some(len) = frame(at) else { return false };
    let next = at.saturating_add(len);
    next >= b.len() || frame(next).is_some() || b.len() < next.saturating_add(7)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A layer III frame of header `h`, `len` bytes, with `tag` after the side information.
    fn frame(h: u32, len: usize, tag: Option<&[u8; 4]>) -> alloc::vec::Vec<u8> {
        let mut f = alloc::vec![0u8; len];
        f[..4].copy_from_slice(&h.to_be_bytes());
        if let Some(t) = tag {
            f[13..17].copy_from_slice(t);
        }
        f
    }

    #[test]
    fn an_mp3_is_its_frames_and_its_tag_frame_is_compared_with_its_music() {
        // MPEG-2, 22.05 kHz, 56 kbit/s, mono: 182 bytes; its side information 9 bytes
        assert_eq!(mp3_frame(0xFFF3_70C4), Some(182));
        // ffmpeg's tag frame (no original bit), then the music (original set)
        let mut b = frame(0xFFF3_70C0, 182, Some(b"Info"));
        b.extend(frame(0xFFF3_70C4, 182, None));
        let m = mp3(&b).unwrap();
        assert!(m.tag && m.tag_differs(), "{m:?}");
        // LAME's tag frame copies the music's flags
        let mut b = frame(0xFFF3_70C4, 182, Some(b"Info"));
        b.extend(frame(0xFFF3_70C4, 182, None));
        assert!(!mp3(&b).unwrap().tag_differs());
        // no tag frame: nothing to say, whatever the bitrate does
        let mut b = frame(0xFFF3_70C4, 182, None);
        b.extend(frame(0xFFF3_60C4, 156, None));
        let m = mp3(&b).unwrap();
        assert!(!m.tag && !m.tag_differs());
        // an ID3v2 tag of 20 bytes is passed over
        let mut t = alloc::vec::Vec::from(*b"ID3\x04\x00\x00\x00\x00\x00\x14");
        t.extend([0u8; 20]);
        t.extend(frame(0xFFF3_70C4, 182, None));
        assert!(mp3(&t).is_some());
        // not MPEG audio of layer III: a layer II frame, an ADTS frame, text
        assert!(mp3(&frame(0xFFF5_70C4, 182, None)).is_none());
        assert!(mp3(b"\xFF\xF1\x5C\x40\x23\xDF\xFC").is_none());
        assert!(mp3(b"hello, world").is_none());
    }

    #[test]
    fn aac_in_adts_frames_is_told_from_an_mp4_file_and_from_mp3() {
        // a frame of 17 bytes, then the next
        let mut b = alloc::vec![0xFF, 0xF1, 0x5C, 0x40, 0x02, 0x3F, 0xFC];
        b.extend([0u8; 10]);
        b.extend([0xFF, 0xF1, 0x5C, 0x40, 0x02, 0x3F, 0xFC]);
        assert!(adts(&b));
        assert!(!adts(b"\0\0\0\x1cftypM4A \0\0\x02\0"));
        assert!(!adts(&frame(0xFFF3_70C4, 182, None)));
    }
}
