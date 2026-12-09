// SPDX-License-Identifier: MPL-2.0

//! What a decoder may spend on one file, the same on every host: a file past a limit is refused in words, never decoded
//! in part without saying so.

/// The bounds of a preview's decoder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    /// The most pixels of one frame.
    pub frame_pixels: u32,
    /// The most bytes of pixels of one file, all its frames together.
    pub file_bytes: u64,
    /// The most frames of one file.
    pub frames: u32,
}

impl Limits {
    /// The previews' limits: a frame of 16 megapixels, 64 MB of pixels a file, 2,000 frames.
    pub const PREVIEW: Limits = Limits {
        frame_pixels: 16_000_000,
        file_bytes: 64_000_000,
        frames: 2000,
    };

    /// Whether a frame of `width` by `height` is within them.
    #[must_use]
    pub fn frame(&self, width: u32, height: u32) -> bool {
        u64::from(width).saturating_mul(u64::from(height)) <= u64::from(self.frame_pixels)
    }

    /// Whether `frames` frames of `width` by `height`, four bytes a pixel, are within them.
    #[must_use]
    pub fn file(&self, width: u32, height: u32, frames: u32) -> bool {
        self.frame(width, height)
            && frames <= self.frames
            && u64::from(width)
                .saturating_mul(u64::from(height))
                .saturating_mul(4)
                .saturating_mul(u64::from(frames))
                <= self.file_bytes
    }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::PREVIEW
    }
}

#[cfg(test)]
mod tests {
    use super::Limits;

    #[test]
    fn a_file_is_held_to_its_frames_and_their_sum() {
        let l = Limits::default();
        assert!(l.frame(4000, 4000) && !l.frame(4001, 4000) && !l.frame(u32::MAX, u32::MAX));
        assert!(l.file(128, 128, 900) && !l.file(128, 128, 1000), "64 MB in all");
        assert!(!l.file(1, 1, 2001));
    }
}
