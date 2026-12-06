// SPDX-License-Identifier: MPL-2.0

//! The DCT-4 MCU checksum: the sum of the big-endian halfwords over the closed interval `[0x100, last]` of the MCU
//! span, modulo 2¹⁶, stored big-endian at `+0x26` (plaintext, below the crypt start).
//!
//! The interval is closed: `+0xFC` addresses the last byte, not one past it. The half-open reading agrees only when the
//! final halfword is `0x0000` (8 of the 30 corpus images) and is a known failure.
//!
//! Where `last` comes from: the MCU span's rule ([`crate::span::mcu_bytes`]), the end pointer at `+0xFC` when it
//! addresses a byte of the image at or past `+0x100`, otherwise the image's own length. 17 of 100 archive builds carry
//! no end pointer there (`0x0299C6B2` in 13: 1220, 1260, 2220, 2260, 30, 31, 3320, 3360, 3361, 3510, 3590, 8310, 8390;
//! `FFFFFFFF` in 4: 3510i, 3520, 3560, 3595) and pass on the image length. The reference tools' checksum rejects all
//! 17, demanding a valid `+0xFC`: a defect the repository's `tests/golden/python-defects.md` records, not reproduced
//! here.
//!
//! Ciphertext would yield a plausible 16-bit sum too, so the computation refuses an image whose entry word is not an
//! ARM `B`, as the reference checksum does: a number for ciphertext is the failure this exists to prevent.

use ngfxe_digest::sum::be16_sum;

use crate::header::McuHeader;
use crate::span::{McuSpan, SpanSource, mcu_span};

/// The first byte the checksum covers.
pub const SUM_START: u32 = 0x100;

/// The verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChecksumVerdict {
    /// The computed sum equals the stored one.
    Match,
    /// They differ: a damaged, patched or wrongly decrypted image.
    Mismatch,
    /// The stored value is `FFFF` and differs: never programmed (two 2002 builds), not a failure.
    NotProgrammed,
}

impl ChecksumVerdict {
    /// Its name, as the tools print it (`Match`, `Mismatch`, `NotProgrammed`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ChecksumVerdict::Match => "Match",
            ChecksumVerdict::Mismatch => "Mismatch",
            ChecksumVerdict::NotProgrammed => "NotProgrammed",
        }
    }
}

/// One image's checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct McuChecksum {
    /// `BE16 @ +0x26`.
    pub stored: u16,
    /// The closed-interval sum.
    pub computed: u16,
    /// The summed range, inclusive byte offsets: `[0x100, last]`.
    pub range: (u32, u32),
    /// The span `last` came from.
    pub span: McuSpan,
    /// The verdict.
    pub verdict: ChecksumVerdict,
}

/// Why no checksum was computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChecksumError {
    /// Shorter than the header and the entry word (the reference checksum refuses it too).
    #[error("{len} bytes: too small to hold an MCU header")]
    TooSmall {
        /// The image length.
        len: usize,
    },
    /// The entry word is not an always-condition ARM `B`: not a decrypted DCT-4 MCU image (the reference checksum
    /// refuses it too).
    #[error("the entry word {word:#010X} is not an ARM B: not a decrypted DCT-4 MCU image")]
    NotDecrypted {
        /// The word at `+0x100`.
        word: u32,
    },
    /// The span has an odd length: it cannot come from a valid container.
    #[error("the MCU span of {bytes} bytes has an odd length")]
    OddSpan {
        /// The span.
        bytes: u32,
    },
}

/// The checksum of the decrypted flat image `image` (index 0 = the flash base `base`).
///
/// # Errors
/// [`ChecksumError`] when the image is too small, not decrypted, or its span is odd.
pub fn mcu_checksum(image: &[u8], base: u32) -> Result<McuChecksum, ChecksumError> {
    let hdr = McuHeader::parse(image).ok_or(ChecksumError::TooSmall { len: image.len() })?;
    if !hdr.entry_is_branch() {
        return Err(ChecksumError::NotDecrypted { word: hdr.entry_word });
    }
    let mut span = mcu_span(image, base);
    if span.bytes <= SUM_START {
        // an end pointer into the header is no end pointer: take the image
        span = McuSpan {
            bytes: u32::try_from(image.len()).unwrap_or(u32::MAX),
            source: SpanSource::Loaded,
        };
    }
    if span.bytes & 1 != 0 {
        return Err(ChecksumError::OddSpan { bytes: span.bytes });
    }
    let summed = image
        .get(SUM_START as usize..span.bytes as usize)
        .ok_or(ChecksumError::TooSmall { len: image.len() })?;
    let computed = be16_sum(summed);
    let stored = hdr.stored_checksum;
    let verdict = if computed == stored {
        ChecksumVerdict::Match
    } else if stored == 0xFFFF {
        ChecksumVerdict::NotProgrammed
    } else {
        ChecksumVerdict::Mismatch
    };
    Ok(McuChecksum {
        stored,
        computed,
        range: (SUM_START, span.bytes.saturating_sub(1)),
        span,
        verdict,
    })
}
