// SPDX-License-Identifier: MPL-2.0

//! The one place for the LCD's pictures on their way to the page. The core makes one each 15 ms while the screen
//! changes; a page busy with something else must not find them all waiting: it draws the newest, and those before it
//! are dropped.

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

/// The place: the newest picture, until it is taken; one on its way at a time.
#[derive(Debug, Default)]
pub struct Pictures {
    newest: Option<Vec<u8>>,
    way: Way,
    dropped: u64,
    unanswered: u64,
}

impl Pictures {
    /// The core made a picture. `true` when the shell is to be told that one waits: it takes it when it can.
    #[must_use]
    pub fn put(&mut self, picture: Vec<u8>) -> bool {
        self.dropped += u64::from(self.newest.replace(picture).is_some());
        let tell = self.way == Way::Free;
        if tell {
            self.way = Way::Told;
        }
        tell
    }

    /// The newest picture, for the page. None while an earlier one is not drawn yet.
    pub fn take(&mut self) -> Option<Vec<u8>> {
        if self.way == Way::Taken {
            return None;
        }
        let picture = self.newest.take();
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
    use super::Pictures;

    #[test]
    fn a_page_that_keeps_up_gets_every_picture() {
        let mut p = Pictures::default();
        for n in 0..5 {
            assert!(p.put(vec![n]), "{n}: the way is free, the shell is told");
            assert_eq!(p.take(), Some(vec![n]));
            assert_eq!(p.drawn(), None);
        }
        assert_eq!(p.counted(), (0, 0));
    }

    #[test]
    fn a_page_busy_for_long_draws_the_newest_alone() {
        let mut p = Pictures::default();
        assert!(p.put(vec![0]));
        assert_eq!(p.take(), Some(vec![0]));
        // half a second at one each 15 ms
        for n in 1..=33 {
            assert!(!p.put(vec![n]), "{n}: the shell has one it cannot give yet");
            assert_eq!(p.take(), None);
        }
        assert_eq!(p.drawn(), Some(vec![33]));
        assert_eq!(p.drawn(), None);
        assert_eq!(p.counted(), (32, 0));
        assert!(p.put(vec![34]), "and the way is free again");
    }

    #[test]
    fn the_shell_is_told_once_for_the_pictures_it_has_not_taken() {
        let mut p = Pictures::default();
        assert_eq!([p.put(vec![1]), p.put(vec![2]), p.put(vec![3])], [true, false, false]);
        assert_eq!(p.take(), Some(vec![3]));
        assert_eq!(p.counted(), (2, 0));
    }

    #[test]
    fn a_picture_never_answered_holds_the_way_no_longer_than_the_shell_waits() {
        let mut p = Pictures::default();
        assert!(p.put(vec![1]));
        assert_eq!(p.take(), Some(vec![1]));
        assert!(!p.put(vec![2]));
        assert_eq!(p.unanswered(), Some(vec![2]));
        assert_eq!(p.unanswered(), None);
        assert_eq!(p.counted(), (0, 2));
        // nothing on its way: an answer come late asks for nothing
        assert_eq!(p.drawn(), None);
        assert!(p.put(vec![3]));
    }
}
