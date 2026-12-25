// SPDX-License-Identifier: MPL-2.0

//! The pages' preview module: the decoders of the pictures a browser has none for, in a wasm module and worker of their
//! own.
//!
//! The browser's own decoders show a JPEG, a PNG, a BMP and a still GIF; this module an animated GIF's frames, a wireless
//! bitmap and a picture message's picture. The worker that runs it (`@ngfxe/preview`'s `src/worker.ts`) is the boundary: it has no way to the
//! network, and is ended when a file takes too long. [`decode`] runs natively too, where its tests are.

use ngfxe_media::Kind;
use ngfxe_media_image::{Picture, Refusal, preview};

#[cfg(target_arch = "wasm32")]
pub mod web;

/// The picture a file of the kind `kind` (by its protocol name) holds, within a preview's limits.
///
/// # Errors
/// The [`Refusal`].
pub fn decode(kind: &str, file: &[u8]) -> Result<Picture, Refusal> {
    let kind = Kind::ALL.into_iter().find(|k| k.name() == kind).ok_or(Refusal::Kind)?;
    preview(kind, file)
}

#[cfg(test)]
mod tests {
    use super::{Refusal, decode};

    #[test]
    fn a_file_is_decoded_by_its_kinds_name_or_refused_by_a_word() {
        let p = decode("wbmp", &[0, 0, 8, 1, 0xF0]).unwrap();
        assert_eq!((p.width, p.height, p.frames.len(), p.mono), (8, 1, 1, true));
        assert_eq!(
            decode("nokia-picture", &[0, 8, 1, 1, 0xF0]),
            decode("wbmp", &[0, 0, 8, 1, 0x0F])
        );
        assert_eq!(decode("gif", b"GIF89a"), Err(Refusal::Damaged));
        assert_eq!(decode("no-such", &[]), Err(Refusal::Kind));
    }
}
