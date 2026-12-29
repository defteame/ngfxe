// SPDX-License-Identifier: MPL-2.0

//! The one place for the displays' pictures on their way to the page. The core makes one each 15 ms while a screen
//! changes; a page busy with something else must not find them all waiting: it draws each display's newest, and those
//! before it are dropped.

use std::collections::VecDeque;

use ngfxe_app_driver::native::frame_display;

/// Where a picture is on its way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Way {
    /// None is on its way.
    #[default]
    Free,
    /// The shell was told that one waits.
    Told,
    /// The shell has one, and the page has not said it is drawn.
    Taken,
}

/// The place: each display's newest picture, until it is taken; one on its way at a time, of the display that has
/// waited longest.
#[derive(Debug, Default)]
pub struct Pictures {
    newest: VecDeque<Vec<u8>>,
    way: Way,
    dropped: u64,
    unanswered: u64,
}

impl Pictures {
    /// The core made a picture (a frame message). `true` when the shell is to be told that one waits: it takes it when
    /// it can.
    #[must_use]
    pub fn put(&mut self, picture: Vec<u8>) -> bool {
        let of = frame_display(&picture);
        match self.newest.iter_mut().find(|p| frame_display(p) == of) {
            Some(older) => {
                *older = picture;
                self.dropped += 1;
            }
            None => self.newest.push_back(picture),
        }
        let tell = self.way == Way::Free;
        if tell {
            self.way = Way::Told;
        }
        tell
    }

    /// The next picture for the page. None while an earlier one is not drawn yet.
    pub fn take(&mut self) -> Option<Vec<u8>> {
        if self.way == Way::Taken {
            return None;
        }
        let picture = self.newest.pop_front();
        self.way = if picture.is_some() { Way::Taken } else { Way::Free };
        picture
    }

    /// The page drew the picture it was given: the newest since, if there is one, goes next.
    pub fn drawn(&mut self) -> Option<Vec<u8>> {
        self.way = Way::Free;
        self.take()
    }

    /// The page has said nothing of its picture for long: it is not waited for any more.
    pub fn unanswered(&mut self) -> Option<Vec<u8>> {
        self.unanswered += u64::from(self.way == Way::Taken);
        self.drawn()
    }

    /// Pictures a newer one replaced before the page took them, and pictures it never answered.
    #[must_use]
    pub fn counted(&self) -> (u64, u64) {
        (self.dropped, self.unanswered)
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_app_proto::protocol::envelope::desktop::frame_message;

    use super::Pictures;

    /// The main display's picture number `n`.
    fn main(n: u8) -> Vec<u8> {
        of(0, n)
    }

    /// The display `d`'s picture number `n`.
    fn of(d: u8, n: u8) -> Vec<u8> {
        frame_message(d, (1, 1), false, &[n; 4])
    }

    #[test]
    fn a_page_that_keeps_up_gets_every_picture() {
        let mut p = Pictures::default();
        for n in 0..5 {
            assert!(p.put(main(n)), "{n}: the way is free, the shell is told");
            assert_eq!(p.take(), Some(main(n)));
            assert_eq!(p.drawn(), None);
        }
        assert_eq!(p.counted(), (0, 0));
    }

    #[test]
    fn a_page_busy_for_long_draws_the_newest_alone() {
        let mut p = Pictures::default();
        assert!(p.put(main(0)));
        assert_eq!(p.take(), Some(main(0)));
        // half a second at one each 15 ms
        for n in 1..=33 {
            assert!(!p.put(main(n)), "{n}: the shell has one it cannot give yet");
            assert_eq!(p.take(), None);
        }
        assert_eq!(p.drawn(), Some(main(33)));
        assert_eq!(p.drawn(), None);
        assert_eq!(p.counted(), (32, 0));
        assert!(p.put(main(34)), "and the way is free again");
    }

    #[test]
    fn the_shell_is_told_once_for_the_pictures_it_has_not_taken() {
        let mut p = Pictures::default();
        assert_eq!([p.put(main(1)), p.put(main(2)), p.put(main(3))], [true, false, false]);
        assert_eq!(p.take(), Some(main(3)));
        assert_eq!(p.counted(), (2, 0));
    }

    #[test]
    fn a_picture_never_answered_holds_the_way_no_longer_than_the_shell_waits() {
        let mut p = Pictures::default();
        assert!(p.put(main(1)));
        assert_eq!(p.take(), Some(main(1)));
        assert!(!p.put(main(2)));
        assert_eq!(p.unanswered(), Some(main(2)));
        assert_eq!(p.unanswered(), None);
        assert_eq!(p.counted(), (0, 2));
        // nothing on its way: an answer come late asks for nothing
        assert_eq!(p.drawn(), None);
        assert!(p.put(main(3)));
    }

    #[test]
    fn each_display_keeps_its_newest_and_the_one_that_waited_longest_goes_first() {
        let mut p = Pictures::default();
        assert!(p.put(of(0, 1)));
        assert_eq!(p.take(), Some(of(0, 1)));
        // the page is busy: both displays change, the main one twice
        for (d, n) in [(0, 2), (1, 3), (0, 4)] {
            assert!(!p.put(of(d, n)));
        }
        assert_eq!(p.drawn(), Some(of(0, 4)));
        // the main display goes on changing: the second one's picture is not held back by it
        assert!(!p.put(of(0, 5)));
        assert_eq!(p.drawn(), Some(of(1, 3)));
        assert_eq!(p.drawn(), Some(of(0, 5)));
        assert_eq!(p.drawn(), None);
        assert_eq!(p.counted(), (1, 0));
    }
}
