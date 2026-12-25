// SPDX-License-Identifier: MPL-2.0

//! The pictures of old phones that a browser does not decode, or not whole: GIF's frames, WBMP and the pictures of picture
//! messages.
//!
//! [`gif`] gives a GIF's first frame ([`gif::decode`]) or every one composed as a viewer shows it ([`gif::frames`]);
//! [`wbmp`] a wireless bitmap, [`nokia`] a picture message's picture. [`picture`] decodes a file of these kinds within its
//! [`Limits`], [`preview`] within a preview's, and [`Picture::pack`] gives a picture as bytes to a page that draws it.
//!
//! `no_std` + `alloc`; nothing here panics, and every decoder is fuzzed (`ngfxe-fuzz`'s `frames` harness).

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

use ngfxe_media::{Kind, Limits};

pub mod gif;
pub mod nokia;
pub mod wbmp;

/// Why a picture could not be read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// Malformed; the text says what is wrong.
    Bad(&'static str),
    /// Cut short.
    Truncated,
    /// No pixels, or more than the caller's limit.
    TooLarge,
}

/// An RGBA image, row by row from the top.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Pixels.
    pub px: Vec<[u8; 4]>,
}

impl Image {
    /// A transparent image.
    #[must_use]
    pub fn new(w: u32, h: u32) -> Image {
        Image {
            w,
            h,
            px: vec![[0, 0, 0, 0]; (w * h) as usize],
        }
    }
}

/// A frame of a picture.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Frame {
    /// The whole picture while it is shown.
    pub image: Image,
    /// How long it is shown, milliseconds (0: the file does not say).
    pub ms: u32,
}

/// A picture as a viewer shows it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Picture {
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
    /// Its frames, one for a still.
    pub frames: Vec<Frame>,
    /// How often an animation runs (0: without end).
    pub loops: u32,
    /// The file ends early: these are the frames before that.
    pub cut: bool,
    /// One bit a pixel: black and white, as a phone's light screen showed it.
    pub mono: bool,
}

impl Picture {
    /// Whether what is behind it shows through anywhere.
    #[must_use]
    pub fn clear(&self) -> bool {
        self.frames.iter().any(|f| f.image.px.iter().any(|p| p[3] < 255))
    }

    /// Whether it is drawn on a light ground, as on a phone's screen: one bit a pixel, or seen through somewhere.
    #[must_use]
    pub fn ground(&self) -> bool {
        self.mono || self.clear()
    }

    /// The picture as bytes, for a page that draws it: its width, its height, how often it runs, its flags (1: the file ends
    /// early; 2: on a light ground) and its number of frames, then how long each is shown, all little-endian 32-bit numbers;
    /// then the frames' pixels, RGBA.
    #[must_use]
    pub fn pack(&self) -> Vec<u8> {
        let flags = u32::from(self.cut) | u32::from(self.ground()) << 1;
        let head = [self.width, self.height, self.loops, flags, self.frames.len() as u32];
        let mut out: Vec<u8> = head
            .into_iter()
            .chain(self.frames.iter().map(|f| f.ms))
            .flat_map(u32::to_le_bytes)
            .collect();
        for f in &self.frames {
            out.extend(f.image.px.iter().flatten());
        }
        out
    }
}

/// Why a file is not shown, by a word the page has its sentence for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    /// Not a kind decoded here.
    Kind,
    /// Past a preview's limits.
    TooLarge,
    /// Malformed, or cut short before its first picture.
    Damaged,
}

impl Refusal {
    /// Its word.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Refusal::Kind => "kind",
            Refusal::TooLarge => "too-large",
            Refusal::Damaged => "damaged",
        }
    }
}

/// The picture a file of `kind` holds, within a preview's limits.
///
/// # Errors
/// The [`Refusal`].
pub fn preview(kind: Kind, file: &[u8]) -> Result<Picture, Refusal> {
    picture(kind, file, &Limits::PREVIEW)
        .ok_or(Refusal::Kind)?
        .map_err(|e| match e {
            Error::TooLarge => Refusal::TooLarge,
            Error::Bad(_) | Error::Truncated => Refusal::Damaged,
        })
}

/// The picture `b` holds, for a file of `kind`; `None` for a kind this crate does not decode.
#[must_use]
pub fn picture(kind: Kind, b: &[u8], limits: &Limits) -> Option<Result<Picture, Error>> {
    let mono = match kind {
        Kind::Gif => return Some(gif::frames(b, limits)),
        Kind::Wbmp => wbmp::decode(b, limits.frame_pixels),
        Kind::NokiaPicture => nokia::decode(b, limits.frame_pixels),
        _ => return None,
    };
    Some(mono.map(|still| Picture {
        width: still.w,
        height: still.h,
        frames: vec![Frame { image: still, ms: 0 }],
        loops: 0,
        cut: false,
        mono: true,
    }))
}

/// The kinds [`picture`] decodes.
pub const KINDS: [Kind; 3] = [Kind::Gif, Kind::Wbmp, Kind::NokiaPicture];

#[cfg(test)]
mod tests {
    use super::{KINDS, Refusal, picture, preview};
    use ngfxe_media::{Kind, Limits};

    #[test]
    fn a_picture_is_packed_with_its_facts_before_its_pixels_or_refused_by_a_word() {
        let b = preview(Kind::Wbmp, &[0, 0, 2, 1, 0x80]).map(|p| p.pack());
        let mut want = alloc::vec![2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0];
        want.extend([255, 255, 255, 255, 0, 0, 0, 255]);
        assert_eq!(b, Ok(want));
        for (kind, file, why) in [
            (Kind::Jpeg, &[0xFF, 0xD8][..], Refusal::Kind),
            (Kind::Gif, b"GIF89a", Refusal::Damaged),
            (Kind::Wbmp, &[0, 0, 8, 2, 0], Refusal::Damaged),
            (
                Kind::Wbmp,
                &[0, 0, 0xFF, 0xFF, 0x7F, 0xFF, 0xFF, 0x7F],
                Refusal::TooLarge,
            ),
        ] {
            assert_eq!(preview(kind, file), Err(why), "{kind:?}");
        }
    }

    #[test]
    fn the_kinds_named_are_the_kinds_decoded() {
        for k in Kind::ALL {
            assert_eq!(picture(k, b"", &Limits::PREVIEW).is_some(), KINDS.contains(&k), "{k:?}");
        }
    }
}
