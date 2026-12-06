// SPDX-License-Identifier: MPL-2.0

//! Compressed audio found by its framing: chains of at least [`MIN_FRAMES`] consecutive frames of MPEG audio
//! (ISO/IEC 11172-3 and 13818-3: a frame's length from its header's layer, bit rate, sampling rate and padding bit) or
//! of AAC in ADTS (ISO/IEC 13818-7: the length its header states), a public format's own framing, which TIKU's
//! analysis ([`crate::c55x::tiku`]) searches what nothing claims or reaches for.

/// The fewest consecutive frames a compressed audio stream is taken at.
pub const MIN_FRAMES: u32 = 8;

/// A compressed audio format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StreamKind {
    /// MPEG audio: its version (1, 2, or 25 for 2.5) and layer.
    Mpeg {
        /// The version.
        version: u8,
        /// The layer.
        layer: u8,
    },
    /// AAC in ADTS frames.
    Adts,
}

/// A chain of compressed audio frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stream {
    /// Its format.
    pub kind: StreamKind,
    /// Its first flash byte.
    pub start: u32,
    /// One past its last frame.
    pub end: u32,
    /// Its frames.
    pub frames: u32,
    /// The first frame's sampling rate, in Hz.
    pub rate: u32,
    /// The first frame's bit rate in kbit/s (MPEG audio; 0 for ADTS).
    pub kbps: u32,
}

/// The length of the MPEG audio frame whose header starts `b`, with its format, rate and bit rate.
fn mpeg_frame(b: &[u8]) -> Option<(u32, StreamKind, u32, u32)> {
    let [h0, h1, h2, ..] = *b else { return None };
    if h0 != 0xFF || h1 & 0xE0 != 0xE0 {
        return None;
    }
    let version = match (h1 >> 3) & 3 {
        0 => 25,
        2 => 2,
        3 => 1,
        _ => return None,
    };
    let layer = match (h1 >> 1) & 3 {
        1 => 3,
        2 => 2,
        3 => 1,
        _ => return None,
    };
    let (bri, sri, pad) = (
        usize::from(h2 >> 4),
        usize::from((h2 >> 2) & 3),
        u32::from((h2 >> 1) & 1),
    );
    if bri == 0 || bri == 15 || sri == 3 {
        return None;
    }
    const V1: [[u32; 15]; 3] = [
        [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    ];
    const V2: [[u32; 15]; 2] = [
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    let kbps_row = if version == 1 {
        V1.get(usize::from(layer - 1))
    } else {
        V2.get(usize::from(layer.min(2) - 1))
    }?;
    let kbps = *kbps_row.get(bri)?;
    let rates: [u32; 3] = match version {
        1 => [44_100, 48_000, 32_000],
        2 => [22_050, 24_000, 16_000],
        _ => [11_025, 12_000, 8_000],
    };
    let rate = *rates.get(sri)?;
    let len = match layer {
        1 => (12 * kbps * 1000 / rate + pad) * 4,
        3 if version != 1 => 72 * kbps * 1000 / rate + pad,
        _ => 144 * kbps * 1000 / rate + pad,
    };
    (len >= 4).then_some((len, StreamKind::Mpeg { version, layer }, rate, kbps))
}

/// The length of the ADTS frame whose header starts `b`, with its sampling rate.
fn adts_frame(b: &[u8]) -> Option<(u32, StreamKind, u32, u32)> {
    let [h0, h1, h2, h3, h4, h5, ..] = *b else { return None };
    if h0 != 0xFF || h1 & 0xF6 != 0xF0 {
        return None;
    }
    const RATES: [u32; 13] = [
        96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000, 7_350,
    ];
    let rate = *RATES.get(usize::from((h2 >> 2) & 15))?;
    let len = (u32::from(h3 & 3) << 11) | (u32::from(h4) << 3) | (u32::from(h5) >> 5);
    (len >= 7).then_some((len, StreamKind::Adts, rate, 0))
}

/// The compressed audio streams in `bytes` (flash `base` on): every chain of at least [`MIN_FRAMES`] frames of one
/// format, each frame starting where the last ended.
#[must_use]
pub fn streams(bytes: &[u8], base: u32) -> Vec<Stream> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 6 < bytes.len() {
        let mut best: Option<Stream> = None;
        for frame in [mpeg_frame, adts_frame] {
            let Some((_, kind, rate, kbps)) = bytes.get(i..).and_then(frame) else {
                continue;
            };
            let (mut at, mut n) = (i, 0u32);
            while let Some((len, k, _, _)) = bytes.get(at..).and_then(frame) {
                let same = match (k, kind) {
                    (StreamKind::Mpeg { version: a, layer: b }, StreamKind::Mpeg { version: c, layer: d }) => {
                        a == c && b == d
                    }
                    (x, y) => x == y,
                };
                if !same || at + len as usize > bytes.len() {
                    break;
                }
                at += len as usize;
                n += 1;
            }
            if n >= MIN_FRAMES {
                best = Some(Stream {
                    kind,
                    start: base + i as u32,
                    end: base + at as u32,
                    frames: n,
                    rate,
                    kbps,
                });
                break;
            }
        }
        match best {
            Some(s) => {
                i = (s.end - base) as usize;
                out.push(s);
            }
            None => i += 1,
        }
    }
    out
}
