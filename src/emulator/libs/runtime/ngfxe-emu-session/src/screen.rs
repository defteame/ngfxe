// SPDX-License-Identifier: MPL-2.0

//! A display's picture as the session keeps it for its frontend ([`Session::frames`](crate::Session::frames)): copied
//! from the display's frame source after a stretch of the machine, and only where the display says it changed.

use alloc::vec::Vec;

use ngfxe_emu_core::surface::FrameSource;

/// A display's picture as last copied from its frame source.
#[derive(Default)]
pub(crate) struct Screen {
    /// RGB888, row-major; empty until the first copy.
    pub(crate) rgb: Vec<u8>,
    /// Pixels per row, and rows.
    pub(crate) size: (u16, u16),
    /// The source's generation it was copied at.
    pub(crate) generation: u64,
}

impl Screen {
    /// Copies the picture `d` shows. Whether its generation is another than the last copy's.
    pub(crate) fn copy(&mut self, d: &dyn FrameSource) -> bool {
        let (w, h) = d.size();
        self.rgb.resize(usize::from(w) * usize::from(h) * 3, 0);
        let _ = d.rgb888(&mut self.rgb);
        self.size = (w, h);
        let before = core::mem::replace(&mut self.generation, d.generation());
        before != self.generation
    }

    /// [`Screen::copy`] where the picture `d` shows may be another than the last one copied, or none was: a still picture
    /// costs the one question.
    pub(crate) fn follow(&mut self, d: &dyn FrameSource) -> bool {
        (d.generation() != self.generation || self.rgb.is_empty()) && self.copy(d)
    }
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use ngfxe_emu_core::surface::PixelFormat;

    use super::*;

    /// A display of 2 x 1 pixels that counts what it is asked.
    #[derive(Default)]
    struct Counting {
        generation: u64,
        shade: u8,
        asked: Cell<u32>,
        read: Cell<u32>,
    }

    impl FrameSource for Counting {
        fn size(&self) -> (u16, u16) {
            (2, 1)
        }
        fn generation(&self) -> u64 {
            self.asked.set(self.asked.get() + 1);
            self.generation
        }
        fn format(&self) -> PixelFormat {
            PixelFormat::Rgb565
        }
        fn rgb888(&self, out: &mut [u8]) -> bool {
            self.read.set(self.read.get() + 1);
            out.fill(self.shade);
            true
        }
    }

    /// The questions and the readings since the last look.
    fn spent(d: &Counting) -> (u32, u32) {
        (d.asked.take(), d.read.take())
    }

    /// A still picture costs one question a stretch and is never read; a new one is read once, whatever came between.
    #[test]
    fn a_still_picture_is_not_read_again() {
        let mut d = Counting {
            generation: 1,
            ..Counting::default()
        };
        let mut screen = Screen::default();
        assert!(screen.copy(&d), "the first");
        assert_eq!((screen.size, screen.rgb.as_slice()), ((2, 1), &[0; 6][..]));
        assert_eq!(spent(&d), (1, 1));
        for _ in 0..3 {
            assert!(!screen.follow(&d));
            assert_eq!(spent(&d), (1, 0), "still");
        }
        (d.generation, d.shade) = (5, 7);
        assert!(screen.follow(&d));
        assert_eq!((spent(&d), screen.rgb.as_slice()), ((2, 1), &[7; 6][..]));
        assert!(!screen.follow(&d));
        assert_eq!(spent(&d), (1, 0), "still again");
    }

    /// A display that has drawn nothing yet has a picture all the same, and nothing is new about it.
    #[test]
    fn a_picture_never_copied_is_copied_without_being_new() {
        let d = Counting::default();
        let mut screen = Screen::default();
        assert!(!screen.follow(&d));
        assert_eq!((spent(&d), screen.rgb.len()), ((2, 1), 6));
    }
}
