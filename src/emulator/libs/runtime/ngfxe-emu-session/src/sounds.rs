// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds: the host's answer to an [`Event::SoundRequest`](ngfxe_emu_proto::api::Event::SoundRequest) is
//! checked against the SHA-256 the machine named (of the samples, decoded as the set names, `ngfxe_sounds::Form`, or of
//! the frames file, `ngfxe_sounds::Frames`) and becomes the content the machine keeps (shared, never state). An answer
//! decoded otherwise is refused, so a replay, which needs the same sounds by their digests, never hears other ones.

use alloc::sync::Arc;

use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_proto::payload::{SoundAnswer, SoundData};
use ngfxe_sounds::Want;

/// The content of `a`, if it is the sound its SHA-256 names; else why not.
///
/// # Errors
/// A SHA-256 the set does not name, content of another kind or length than the set's, or other samples or bytes.
pub(crate) fn content(a: &SoundAnswer) -> Result<SoundContent, &'static str> {
    match (ngfxe_sounds::find(&a.sha256), &a.data) {
        (None, _) => Err("a sound this build's set does not name"),
        (Some(Want::Pcm { form, .. }), SoundData::Pcm(p)) => {
            let n = u64::from(form.samples) * u64::from(form.channels);
            if p.len() as u64 != n {
                return Err("samples of another length than the set's");
            }
            if ngfxe_digest::sha256(&ngfxe_sounds::pcm_bytes(p)) != a.sha256 {
                return Err("samples other than the set's (another decoder's?)");
            }
            Ok(SoundContent::Pcm(Arc::from(p.as_slice())))
        }
        (Some(Want::Frames { frames, .. }), SoundData::Frames(b)) => {
            if b.len() as u64 != u64::from(frames.bytes) || ngfxe_digest::sha256(b) != a.sha256 {
                return Err("frames other than the set's");
            }
            Ok(SoundContent::Frames(Arc::from(b.as_slice())))
        }
        _ => Err("samples given for frames, or frames for samples"),
    }
}
