// SPDX-License-Identifier: MPL-2.0

//! A raw LZMA1 stream decoded to its exact size by the streaming decoder, its whole input at once: what a test holds
//! a member's bytes to.

use ngfxe_fw_codec::lzma::{LzmaDecoder, LzmaProps};
use ngfxe_fw_codec::{CodecError, CodecLimits};
use ngfxe_fw_core::CodecId;

/// Decodes `input` to exactly `exact` bytes: the output and the input bytes used. Input that runs out first is
/// [`CodecError::Truncated`], never a short success; the decoder's own refusals as it gives them.
pub(crate) fn decode_exact(
    props: LzmaProps,
    input: &[u8],
    exact: u64,
    limits: &CodecLimits,
) -> Result<(Vec<u8>, usize), CodecError> {
    let mut dec = LzmaDecoder::new(props, exact, limits)?;
    let mut out = vec![0u8; usize::try_from(exact).map_err(|_| CodecError::NoMem { wanted: exact })?];
    let (mut used, mut filled) = (0usize, 0usize);
    while !dec.is_done() {
        let s = dec.decode(&input[used..], &mut out[filled..], true)?;
        used += s.consumed;
        filled += s.produced;
        if s.consumed == 0 && s.produced == 0 && !s.done {
            return Err(CodecError::Truncated {
                codec: CodecId::LZMA_ALONE,
                produced: filled as u64,
                expected: exact,
            });
        }
    }
    Ok((out, used))
}
