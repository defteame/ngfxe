// SPDX-License-Identifier: MPL-2.0

//! The decoder (feature `decode`): an Ogg Opus file to 16-bit samples at a rate and channels the machine chooses, by
//! ropus's fixed-point decoder. Every host decodes this way, so the samples a [`crate::Form`] names are the same
//! wherever they are made.
//!
//! The rule (RFC 7845 §4): a fresh decoder at the asked rate and channels decodes every audio packet in order (none is
//! lost, so no concealment runs). The first `pre_skip × rate / 48,000` samples a channel are dropped, and the output
//! ends `(granule − pre_skip) × rate / 48,000` samples later, the granule being the last page's (the encoder's end
//! trimming). A two-channel file decoded to one channel uses the decoder's integer down-mix.

use alloc::vec::Vec;

use ropus::{Channels, DecodeMode, Decoder};

use crate::ogg::{self, OggError};

/// Why a file is not decoded.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DecodeError {
    /// The container.
    Ogg(OggError),
    /// A rate the decoder does not make (8, 12, 16, 24 or 48 kHz), or channels other than 1 or 2.
    Form,
    /// A packet the decoder refused.
    Packet,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            DecodeError::Ogg(e) => write!(f, "{e}"),
            DecodeError::Form => f.write_str("a decoding at a rate or channels Opus does not make"),
            DecodeError::Packet => f.write_str("an Opus packet the decoder refused"),
        }
    }
}

impl core::error::Error for DecodeError {}

/// The samples of the Ogg Opus file `file` at `rate` with `channels` (interleaved).
///
/// # Errors
/// [`DecodeError`].
#[allow(
    clippy::large_stack_frames,
    reason = "ropus's decoder holds its state inline (5 KB) and its working buffers on the stack (26 KB in all): a host's \
              call, between the machine's steps, never inside them"
)]
pub fn decode(file: &[u8], rate: u32, channels: u8) -> Result<Vec<i16>, DecodeError> {
    let ch = match channels {
        1 => Channels::Mono,
        2 => Channels::Stereo,
        _ => return Err(DecodeError::Form),
    };
    if !matches!(rate, 8_000 | 12_000 | 16_000 | 24_000 | 48_000) {
        return Err(DecodeError::Form);
    }
    let p = ogg::packets(file).map_err(DecodeError::Ogg)?;
    let head = ogg::opus_head(p.packets.first().ok_or(DecodeError::Ogg(OggError::Head))?).map_err(DecodeError::Ogg)?;
    let audio = p
        .packets
        .get(2..)
        .filter(|a| !a.is_empty())
        .ok_or(DecodeError::Ogg(OggError::Empty))?;
    let pre = u64::from(head.pre_skip);
    let total48 = p.granule.checked_sub(pre).ok_or(DecodeError::Ogg(OggError::Empty))?;
    let per = |n48: u64| usize::try_from(n48 * u64::from(rate) / 48_000).unwrap_or(usize::MAX);
    let (skip, total) = (per(pre), per(total48));
    let n = usize::from(channels);
    let mut d = Decoder::new(rate, ch).map_err(|_| DecodeError::Form)?;
    // the longest packet Opus carries: 120 ms
    let mut buf = alloc::vec![0i16; (rate as usize * 120 / 1000) * n];
    let mut pcm = Vec::with_capacity((skip + total) * n);
    for packet in audio {
        let got = d
            .decode(packet, &mut buf, DecodeMode::Normal)
            .map_err(|_| DecodeError::Packet)?;
        pcm.extend_from_slice(&buf[..got * n]);
    }
    let end = ((skip + total) * n).min(pcm.len());
    let start = (skip * n).min(end);
    pcm.truncate(end);
    pcm.drain(..start);
    Ok(pcm)
}
