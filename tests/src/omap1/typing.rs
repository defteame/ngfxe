// SPDX-License-Identifier: MPL-2.0

//! Typing on a phone ([`Phone::types`]): on its keyboard where its key set says what one types (the 9500's), otherwise
//! on the keyboard its software draws on the display (the 7710's), with the pen.

use ngfxe_desc::Typing;
use ngfxe_testkit::trial::Failed;

use super::{DRAWN_BY, Drawn, HOLD, MAIN, Part};
use crate::fail;
use crate::phone::Phone;
use crate::soak::SECOND;

/// How long after a key or a tap the next one comes \[C:run: both phones take every one\].
const GAP: u64 = 300 * SECOND / 1_000;
/// How long the drawn keyboard may take to show other signs.
const TURNS_BY: u64 = 2 * SECOND;

/// The drawn keyboard's signs, row by row \[C:run: read on the display\]: capital letters, small ones, and digits.
const PAGES: [[&str; 3]; 3] = [
    ["QWERTYUIOP/", "ASDFGHJKL\"&", "ZXCVBNM;:_~"],
    ["qwertyuiop?", "asdfghjkl'!", "zxcvbnm,.-@"],
    ["123+-%(){}?", "456/*<>$€£!", "7890=.,¢„\"@"],
];
/// The place of the digits in [`PAGES`].
const DIGITS: usize = 2;
/// The first sign's middle, and how far the next one is in its row and in the row below.
const FIRST: (u16, u16) = (257, 115);
/// See [`FIRST`].
const APART: (u16, u16) = (28, 31);
/// The drawn keys below the signs: Shift, the space bar, and the one that turns between letters and digits.
const SHIFT: (u16, u16) = (327, 208);
/// See [`SHIFT`].
const SPACE: (u16, u16) = (397, 208);
/// See [`SHIFT`].
const TURN: (u16, u16) = (453, 208);
/// The sign that closes the window one writes in, the pad for handwriting or the keyboard.
const CLOSES: (u16, u16) = (551, 87);
/// The pad's sign that turns it to the keyboard, and its picture's SHA-256.
const PAD: ((u16, u16), Drawn) = (
    (562, 239),
    Drawn {
        part: Part {
            display: MAIN,
            columns: 547..573,
            rows: 228..250,
        },
        sha256: "0e89d68a806b394a994e1604746a8fe79c8419ec73492e3f68e11eb9aebc10df",
    },
);
/// The first sign's key on the display, and its picture's SHA-256 on each of [`PAGES`].
const KNOWN_BY: ([usize; 4], [&str; 3]) = (
    [246, 268, 104, 127],
    [
        "3d86780735456f8e7f049fadebb30f44452eae03ed2d69f1be78739507bbe583",
        "4339e5a105729b2eb9c7a7bf888b4621f14ef53958939b27f7f012f9a825a168",
        "b48fe27cc719b8acab555cd1072cd03be40c636ace06dea13e4661370483488c",
    ],
);

impl Phone {
    /// Types `text`. On a drawn keyboard, which [`Phone::draws_keyboard`] opens, the small and the capital letters and
    /// the digits are turned to as `text` needs them.
    ///
    /// # Errors
    ///
    /// The keyboard has no key for one of its characters, none is drawn, or the session stops.
    pub fn types(&mut self, text: &str) -> Result<(), Failed> {
        let keyboard = self.f.s.keypad().and_then(|k| k.typing);
        for c in text.chars() {
            match keyboard {
                Some(t) => self.press_sign(&t, c)?,
                None => self.tap_sign(c)?,
            }
            self.on(GAP)?;
        }
        Ok(())
    }

    /// Presses the key of `keyboard` that types `c`, Shift held where it has to be.
    fn press_sign(&mut self, keyboard: &Typing, c: char) -> Result<(), Failed> {
        let of = |k: &&ngfxe_desc::KeySigns| k.alone == c || k.shift == Some(c);
        let key = keyboard.keys.iter().find(of).ok_or_else(|| no_key(c))?;
        let shift = keyboard.shift.first().filter(|_| key.alone != c);
        if let Some(shift) = shift {
            self.key(shift, true);
            self.on(HOLD)?;
        }
        self.press(key.name, HOLD)?;
        if let Some(shift) = shift {
            self.on(HOLD)?;
            self.key(shift, false);
        }
        Ok(())
    }

    /// The keyboard the phone draws comes, a field having been tapped, or goes. The field brings the window one wrote in
    /// last: on a new phone it is the pad for handwriting, and that is turned to the keyboard.
    ///
    /// # Errors
    ///
    /// It does not come, or does not go.
    pub fn draws_keyboard(&mut self, open: bool) -> Result<(), Failed> {
        if open {
            let ((x, y), pad) = PAD;
            let is_pad = |p: &Phone| p.sum(&pad.part) == pad.sha256;
            self.until("a window to write in", DRAWN_BY, |p| p.page().is_some() || is_pad(p))?;
            self.on(GAP)?;
            if self.page().is_none() {
                self.tap(x, y)?;
            }
        } else {
            self.tap(CLOSES.0, CLOSES.1)?;
        }
        let what = if open { "a keyboard drawn" } else { "the keyboard gone" };
        self.until(what, DRAWN_BY, |p| p.page().is_some() == open)?;
        self.on(GAP)
    }

    /// Which of [`PAGES`] the drawn keyboard shows; `None`: none is drawn.
    fn page(&self) -> Option<usize> {
        let ([left, right, top, bottom], sums) = KNOWN_BY;
        let first = Part {
            display: MAIN,
            columns: left..right,
            rows: top..bottom,
        };
        let now = self.sum(&first);
        sums.iter().position(|s| *s == now)
    }

    /// Taps `c` on the drawn keyboard, the page that has it turned to first.
    fn tap_sign(&mut self, c: char) -> Result<(), Failed> {
        let place = |page: usize| {
            let rows = PAGES[page].iter().enumerate();
            rows.filter_map(|(y, row)| Some((row.chars().position(|s| s == c)?, y)))
                .next()
        };
        // one turn at most to the letters, and one more to their size
        for _ in 0..=PAGES.len() {
            let now = self.page().ok_or_else(|| fail("no keyboard is drawn"))?;
            if c == ' ' {
                return self.tap(SPACE.0, SPACE.1);
            }
            if let Some((x, y)) = place(now) {
                return self.tap(FIRST.0 + APART.0 * x as u16, FIRST.1 + APART.1 * y as u16);
            }
            let wanted = (0..PAGES.len())
                .find(|&p| place(p).is_some())
                .ok_or_else(|| no_key(c))?;
            let (x, y) = if now == DIGITS || wanted == DIGITS { TURN } else { SHIFT };
            self.tap(x, y)?;
            self.until("the keyboard's other signs", TURNS_BY, |p| {
                p.page().is_some_and(|p| p != now)
            })?;
            self.on(GAP)?;
        }
        Err(fail(format!("the drawn keyboard does not turn to {c:?}")))
    }
}

/// The keyboard has no key for `c`.
fn no_key(c: char) -> Failed {
    fail(format!("no key types {c:?}"))
}
