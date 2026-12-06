// SPDX-License-Identifier: MPL-2.0

//! The writer: samples to an Ogg Opus file by ropus's encoder, 20 ms frames, the bitrate constrained around its target,
//! the stream's end trimmed by its last granule position (RFC 7845 §4), so a file decoded by
//! [`ngfxe_sounds::opus::decode`] at the rate it was made at gives back exactly as many samples as went in. Only this
//! tool writes Opus; `ngfxe-sounds` keeps the reader and the decoder every host uses. The Ogg pages are written here,
//! not by an Ogg library, because their flush policy fixes the stored files' bytes.

use ngfxe_sounds::ogg;
use ropus::{Application, Bitrate, Channels, Encoder, Signal};

/// How a file is made.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Settings {
    /// The samples' rate: 8, 12, 16, 24 or 48 kHz.
    pub(crate) rate: u32,
    /// 1 or 2.
    pub(crate) channels: u8,
    /// The target bitrate, bits a second.
    pub(crate) bitrate: u32,
    /// Music (the stations) or speech's path (the calls' items): the encoder's application.
    pub(crate) music: bool,
}

/// Why a file is not made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EncodeFailure(pub(crate) String);

/// The Ogg Opus file of `pcm` (interleaved), with `vendor` in its comment header and `tags` (`KEY=value`) after it.
///
/// # Errors
/// What the encoder refused, as text.
#[allow(
    clippy::large_stack_frames,
    reason = "ropus's encoder holds its state inline (44 KB): the sounds' tool's, a program's thread, never the machine's"
)]
pub(crate) fn encode(pcm: &[i16], s: &Settings, vendor: &str, tags: &[String]) -> Result<Vec<u8>, EncodeFailure> {
    let fail = |what: &str| EncodeFailure(String::from(what));
    let ch = match s.channels {
        1 => Channels::Mono,
        2 => Channels::Stereo,
        _ => return Err(fail("channels other than 1 or 2")),
    };
    let app = if s.music { Application::Audio } else { Application::Voip };
    let mut e = Encoder::builder(s.rate, ch, app)
        .bitrate(Bitrate::Bits(s.bitrate))
        .vbr(true)
        .vbr_constraint(true)
        .complexity(10)
        .signal(if s.music { Signal::Music } else { Signal::Auto })
        .build()
        .map_err(|_| fail("an encoder the settings do not make"))?;
    let n = usize::from(s.channels);
    let frame = (s.rate as usize) / 50;
    // the encoder's lookahead, in 48 kHz samples (ropus's `lookahead`): the decoder drops it
    let pre_skip = u16::try_from(e.lookahead()).map_err(|_| fail("a lookahead past 16 bits"))?;
    let per48 = |samples: u64| samples * 48_000 / u64::from(s.rate);
    let frames_in = pcm.len() / n;
    let mut w = Pages::new(0x6E67_6678);
    let head = ogg::OpusHead {
        channels: s.channels,
        pre_skip,
        input_rate: s.rate,
    };
    w.page(&[&head.encode()], 0, true, false);
    let mut tagp = Vec::from(&b"OpusTags"[..]);
    let le = |v: usize| u32::try_from(v).unwrap_or(u32::MAX).to_le_bytes();
    tagp.extend_from_slice(&le(vendor.len()));
    tagp.extend_from_slice(vendor.as_bytes());
    tagp.extend_from_slice(&le(tags.len()));
    for t in tags {
        tagp.extend_from_slice(&le(t.len()));
        tagp.extend_from_slice(t.as_bytes());
    }
    w.page(&[&tagp], 0, false, false);
    // every frame of 20 ms, the last padded with silence; then enough silence for the lookahead to come out
    let total = frames_in + (pre_skip as usize * s.rate as usize).div_ceil(48_000);
    let mut buf = vec![0i16; frame * n];
    let mut out = vec![0u8; 4000];
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut segments = 0usize;
    let mut at = 0usize;
    let end48 = u64::from(pre_skip) + per48(frames_in as u64);
    while at < total {
        buf.fill(0);
        let take = frame.min(frames_in.saturating_sub(at));
        if take > 0 {
            buf[..take * n].copy_from_slice(&pcm[at * n..(at + take) * n]);
        }
        let len = e
            .encode(&buf, &mut out)
            .map_err(|_| fail("a frame the encoder refused"))?;
        // a page holds at most 255 lacing values: the packets so far go out on their own page first
        let lacing = len / 255 + 1;
        if segments + lacing > 255 {
            let refs: Vec<&[u8]> = packets.iter().map(Vec::as_slice).collect();
            w.page(&refs, per48(at as u64), false, false);
            packets.clear();
            segments = 0;
        }
        packets.push(out[..len].to_vec());
        segments += lacing;
        at += frame;
        let last = at >= total;
        // a page a second; the last ends at the input's end (RFC 7845 §4: the end trimmed by the granule position)
        if packets.len() == 50 || last {
            let g = if last { end48 } else { per48(at as u64) };
            let refs: Vec<&[u8]> = packets.iter().map(Vec::as_slice).collect();
            w.page(&refs, g, false, last);
            packets.clear();
            segments = 0;
        }
    }
    Ok(w.bytes)
}

/// An Ogg stream being written, page by page.
struct Pages {
    serial: u32,
    seq: u32,
    bytes: Vec<u8>,
}

impl Pages {
    const fn new(serial: u32) -> Pages {
        Pages {
            serial,
            seq: 0,
            bytes: Vec::new(),
        }
    }

    /// One page holding `packets` whole, ending at `granule`.
    fn page(&mut self, packets: &[&[u8]], granule: u64, first: bool, last: bool) {
        let mut lace = Vec::new();
        for p in packets {
            let mut l = p.len();
            while l >= 255 {
                lace.push(255u8);
                l -= 255;
            }
            lace.push(u8::try_from(l).unwrap_or(0));
        }
        let start = self.bytes.len();
        self.bytes.extend_from_slice(b"OggS");
        self.bytes.push(0);
        self.bytes.push((u8::from(first) * 2) | (u8::from(last) * 4));
        self.bytes.extend_from_slice(&granule.to_le_bytes());
        self.bytes.extend_from_slice(&self.serial.to_le_bytes());
        self.bytes.extend_from_slice(&self.seq.to_le_bytes());
        self.bytes.extend_from_slice(&[0; 4]);
        self.bytes.push(u8::try_from(lace.len()).unwrap_or(255));
        self.bytes.extend_from_slice(&lace);
        for p in packets {
            self.bytes.extend_from_slice(p);
        }
        let c = ogg::crc(&self.bytes[start..]);
        self.bytes[start + 22..start + 26].copy_from_slice(&c.to_le_bytes());
        self.seq += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone of `n` frames at `rate`, `ch` channels.
    fn tone(n: usize, rate: u32, ch: usize) -> Vec<i16> {
        let mut v = Vec::with_capacity(n * ch);
        let mut phase = 0u32;
        let step = u32::try_from(440u64 * (1u64 << 32) / u64::from(rate)).unwrap_or(0);
        for _ in 0..n {
            phase = phase.wrapping_add(step);
            // a triangle, integers only
            let t = i32::try_from(phase >> 16).unwrap_or(0) - 32_768;
            let s = i16::try_from((t.abs() - 16_384) / 4).unwrap_or(0);
            for _ in 0..ch {
                v.push(s);
            }
        }
        v
    }

    #[test]
    fn a_file_decodes_to_as_many_samples_as_went_in() {
        for (rate, ch, n) in [(48_000, 2, 48_000 + 123), (8_000, 1, 8_000 * 3 + 7), (16_000, 1, 1000)] {
            let pcm = tone(n, rate, usize::from(ch));
            let s = Settings {
                rate,
                channels: ch,
                bitrate: 32_000,
                music: rate == 48_000,
            };
            let f = encode(&pcm, &s, "test", &[String::from("TITLE=a tone")]).unwrap();
            let back = ngfxe_sounds::opus::decode(&f, rate, ch).unwrap();
            assert_eq!(back.len(), pcm.len(), "{rate} {ch}");
            // decoded at another rate: as many samples a second
            let half = ngfxe_sounds::opus::decode(&f, 24_000, 1).unwrap();
            assert_eq!(
                half.len() as u64,
                n as u64 * 24_000 / u64::from(rate),
                "{rate} {ch} at 24 kHz"
            );
        }
    }
}
