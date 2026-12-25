// SPDX-License-Identifier: MPL-2.0

//! The binary data plane: a PCM chunk is a tag byte and a fixed little-endian header, then the samples, so an audio
//! worklet reads it without a decoder. Nothing here panics on a malformed message.

use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32, le_u64};

use crate::ProtoError;

/// The first byte of a data-plane message.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Tag {
    /// A [`PcmHeader`] and signed 16-bit little-endian samples follow.
    Pcm = 0x11,
}

impl Tag {
    /// The tag a message starts with, if it is a known one.
    #[must_use]
    pub fn of(msg: &[u8]) -> Option<Tag> {
        match msg.first()? {
            0x11 => Some(Tag::Pcm),
            _ => None,
        }
    }
}

fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
    if let Some(d) = out.get_mut(at..at + bytes.len()) {
        d.copy_from_slice(bytes);
    }
}

/// A PCM chunk's header. A PCM message is the 16-byte header, then interleaved signed 16-bit little-endian samples:
///
/// | offset | bytes | field |
/// |---|---|---|
/// | 0 | 1 | [`Tag::Pcm`] |
/// | 1 | 1 | channels |
/// | 2 | 2 | 0 |
/// | 4 | 4 | rate, Hz |
/// | 8 | 8 | index of the chunk's first sample in the session's stream |
///
/// The samples start at an even offset, so a JavaScript reader takes them with one `Int16Array` view (all
/// platforms that run a browser are little-endian).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PcmHeader {
    /// Interleaved channels, the left first (the session's sound: 2 while the phone plays its channels apart, else 1).
    pub channels: u8,
    /// Samples per second per channel (16,000 for the session's sound).
    pub rate: u32,
    /// Index of the chunk's first sample in the session's stream; a gap means samples were lost on the way.
    pub first: u64,
}

impl PcmHeader {
    /// The header's size in bytes, the tag included.
    pub const LEN: usize = 16;

    /// Builds a whole PCM message.
    #[must_use]
    pub fn message(&self, samples: &[i16]) -> Vec<u8> {
        let mut out = alloc::vec![0u8; Self::LEN];
        out[0] = Tag::Pcm as u8;
        out[1] = self.channels;
        put(&mut out, 4, &self.rate.to_le_bytes());
        put(&mut out, 8, &self.first.to_le_bytes());
        out.reserve(samples.len() * 2);
        for s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    /// Reads a PCM message: its header and its samples.
    ///
    /// # Errors
    /// [`ProtoError::WrongTag`], [`ProtoError::Truncated`] (an odd number of sample bytes, or a partial last frame
    /// of channels) or [`ProtoError::BadHeader`] (zero channels, a zero rate, a reserved byte set).
    pub fn parse(msg: &[u8]) -> Result<(PcmHeader, PcmSamples<'_>), ProtoError> {
        if msg.first() != Some(&(Tag::Pcm as u8)) {
            return Err(ProtoError::WrongTag);
        }
        let head = msg.get(..Self::LEN).ok_or(ProtoError::Truncated)?;
        let h = PcmHeader {
            channels: head[1],
            rate: le_u32(head, 4).unwrap_or(0),
            first: le_u64(head, 8).unwrap_or(0),
        };
        if h.channels == 0 || h.rate == 0 || le_u16(head, 2).unwrap_or(0) != 0 {
            return Err(ProtoError::BadHeader);
        }
        let data = &msg[Self::LEN..];
        if !data.len().is_multiple_of(2 * usize::from(h.channels)) {
            return Err(ProtoError::Truncated);
        }
        Ok((h, PcmSamples(data)))
    }
}

/// The samples of a PCM message, read without copying.
#[derive(Copy, Clone, Debug)]
pub struct PcmSamples<'a>(&'a [u8]);

impl<'a> PcmSamples<'a> {
    /// Number of samples (all channels).
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len() / 2
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The samples in order.
    pub fn iter(&self) -> impl Iterator<Item = i16> + 'a {
        self.0.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]))
    }
}
