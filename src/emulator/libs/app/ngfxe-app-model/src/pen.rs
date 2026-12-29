// SPDX-License-Identifier: MPL-2.0

//! From a person's finger on a touch screen to the touches the phone is told ([`Pen`]), which the session driver hands
//! the session as `Command::Pointer`. A phone reads its screen now and then, not all the time, and on a machine slower
//! than the real one a finger's whole stroke can lie between two readings. How its software reads is the phone's own fact
//! ([`Pace`]). The rules, in machine time:
//!
//! - one finger touches at a time, on one display. While it is down the phone is told where it goes: every
//!   [`Pace::place_ms`], the newest place alone, and on the way to a far one a place each [`Pace::step`] pixels;
//! - a lift comes [`Pace::stand_ms`] after the last place at the soonest, so that a quick tap is read and a stroke ends
//!   where the finger left;
//! - the next touch comes [`Pace::lifted_ms`] after the lift the phone saw: two taps stay two, however few slices they
//!   fall in;
//! - when the window loses the keyboard a finger that is down is lifted, as a pointer's key is let go;
//! - a phone that states no pace takes no touch.

use std::collections::VecDeque;

/// What a touch keeps to so that the phone reads it whole, as its board says (`Session::pen_pace`). The times are of the
/// machine's.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Pace {
    /// The least between two places, milliseconds.
    pub place_ms: u16,
    /// The farthest from one place to the next, pixels across or down.
    pub step: u16,
    /// The least the last place of a touch stands before the lift, milliseconds.
    pub stand_ms: u16,
    /// The least the screen stays untouched between two touches, milliseconds.
    pub lifted_ms: u16,
}

/// A finger on a display, or its lift.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Touch {
    /// The display, by its place among the phone's.
    pub display: u8,
    /// Its column.
    pub x: u16,
    /// Its row.
    pub y: u16,
    /// Touching, or lifted.
    pub down: bool,
}

/// What a touch in the row is to the one before.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Step {
    /// The finger comes down.
    Down,
    /// It is somewhere else.
    Move,
    /// It leaves.
    Lift,
}

/// The touches between the page and the phone.
#[derive(Clone, Debug, Default)]
pub struct Pen {
    /// How the phone reads them; `None` where no display of its takes touch.
    pace: Option<Pace>,
    /// What the phone is still to be told, in order.
    waiting: VecDeque<(Step, Touch)>,
    /// What it was told last.
    told: Option<Touch>,
    /// When the finger last left, as the phone was told, machine milliseconds.
    lifted_ms: Option<u64>,
    /// When the phone was last told a place, machine milliseconds.
    place_ms: u64,
    now_ms: u64,
    out: Vec<Touch>,
}

impl Pen {
    /// The touches of a phone that reads them at `pace`; `None` for one without a touch screen, which is told none.
    #[must_use]
    pub fn new(pace: Option<Pace>) -> Pen {
        Pen { pace, ..Pen::default() }
    }

    /// A finger's touch, its next place, or its lift. A lift without a touch is nothing.
    pub fn touch(&mut self, t: Touch) {
        if self.pace.is_none() {
            return;
        }
        let held = self.last().filter(|l| l.down);
        match held {
            None if t.down => self.waiting.push_back((Step::Down, t)),
            None => {}
            Some(at) if at.display == t.display => {
                self.go(at, t);
                if !t.down {
                    self.lift();
                }
            }
            // a finger on another display: the first one leaves
            Some(_) => {
                self.lift();
                if t.down {
                    self.waiting.push_back((Step::Down, t));
                }
            }
        }
        self.advance();
    }

    /// The machine's time: what waited for it is told.
    pub fn tick(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
        self.advance();
    }

    /// The window lost the keyboard: a finger that is down is lifted.
    pub fn focus_lost(&mut self) {
        if self.last().is_some_and(|l| l.down) {
            self.lift();
            self.advance();
        }
    }

    /// The phone is as it was at another time now, a snapshot restored: the touches before are forgotten, not how it
    /// reads them. It may have been saved with a finger on its touch screen `screen`, which is not there any more: the
    /// first thing it is told is the lift.
    pub fn forget(&mut self, screen: Option<u8>) {
        let lift = |display| Touch {
            display,
            x: 0,
            y: 0,
            down: false,
        };
        *self = Pen {
            waiting: screen.map(|d| (Step::Lift, lift(d))).into_iter().collect(),
            ..Pen::new(self.pace)
        };
    }

    /// Whether the phone is touched, or has a touch still to be told.
    #[must_use]
    pub fn is_down(&self) -> bool {
        !self.waiting.is_empty() || self.told.is_some_and(|t| t.down)
    }

    /// What the phone is told now, in order.
    pub fn take(&mut self) -> Vec<Touch> {
        std::mem::take(&mut self.out)
    }

    /// The finger as the phone will know it once it was told all that waits.
    fn last(&self) -> Option<Touch> {
        self.waiting.back().map(|(_, t)| *t).or(self.told)
    }

    /// The finger went from `at` to `t`'s place: it takes the place of a move that still waits.
    fn go(&mut self, at: Touch, t: Touch) {
        if (at.x, at.y) == (t.x, t.y) {
            return;
        }
        if matches!(self.waiting.back(), Some((Step::Move, _))) {
            self.waiting.pop_back();
        }
        self.waiting.push_back((Step::Move, Touch { down: true, ..t }));
    }

    fn lift(&mut self) {
        if let Some(at) = self.last() {
            self.waiting.push_back((Step::Lift, Touch { down: false, ..at }));
        }
    }

    fn advance(&mut self) {
        let Some(pace) = self.pace else { return };
        while let Some(&(step, to)) = self.waiting.front() {
            let lifted = self.lifted_ms.map_or(u64::MAX, |ms| self.now_ms.saturating_sub(ms));
            let stood = self.now_ms.saturating_sub(self.place_ms);
            let due = match step {
                Step::Down => lifted >= pace.lifted_ms.into(),
                Step::Move => stood >= pace.place_ms.into(),
                Step::Lift => stood >= pace.stand_ms.into(),
            };
            if !due {
                return;
            }
            let t = match self.told {
                Some(at) if step == Step::Move => towards(at, to, pace.step),
                _ => to,
            };
            if t == to {
                self.waiting.pop_front();
            }
            if t.down {
                self.place_ms = self.now_ms;
            } else {
                self.lifted_ms = Some(self.now_ms);
            }
            self.told = Some(t);
            self.out.push(t);
        }
    }
}

/// The place `step` pixels from `at` on the straight way to `to`, or `to` where it is no farther.
fn towards(at: Touch, to: Touch, step: u16) -> Touch {
    let far = at.x.abs_diff(to.x).max(at.y.abs_diff(to.y));
    if far <= step {
        return to;
    }
    let part = |a: u16, b: u16| {
        let gone = u32::from(a.abs_diff(b)) * u32::from(step) / u32::from(far);
        let gone = u16::try_from(gone).unwrap_or(step);
        if b > a { a + gone } else { a - gone }
    };
    Touch {
        x: part(at.x, to.x),
        y: part(at.y, to.y),
        ..to
    }
}

#[cfg(test)]
mod tests {
    use super::{Pace, Pen, Touch};

    const PLACE_MS: u64 = 10;
    const STAND_MS: u64 = 30;
    const LIFTED_MS: u64 = 20;

    /// The pen of a phone read as the 7710 is.
    fn pen() -> Pen {
        Pen::new(Some(Pace {
            place_ms: 10,
            step: 90,
            stand_ms: 30,
            lifted_ms: 20,
        }))
    }

    const fn at(x: u16, y: u16) -> Touch {
        Touch {
            display: 0,
            x,
            y,
            down: true,
        }
    }

    const fn up(x: u16, y: u16) -> Touch {
        Touch {
            down: false,
            ..at(x, y)
        }
    }

    /// The touches the phone is told until `end`, a tick every 2 ms, each with its time.
    fn run(p: &mut Pen, end: u64) -> Vec<(u64, Touch)> {
        let mut told: Vec<_> = p.take().into_iter().map(|t| (p.now_ms, t)).collect();
        while p.now_ms < end {
            p.tick(p.now_ms + 2);
            told.extend(p.take().into_iter().map(|t| (p.now_ms, t)));
        }
        told
    }

    /// A tap over before the next slice stays down until the phone read it, and one right after it is a second one. A
    /// lift without a touch is nothing.
    #[test]
    fn two_quick_taps_are_two() {
        let mut p = pen();
        p.tick(1_000);
        p.touch(up(1, 1));
        assert!(!p.is_down());
        for t in [at(1, 1), up(1, 1), at(9, 9), up(9, 9)] {
            p.touch(t);
        }
        assert!(p.is_down());
        let second = 1_000 + STAND_MS + LIFTED_MS;
        assert_eq!(
            run(&mut p, 2_000),
            [
                (1_000, at(1, 1)),
                (1_000 + STAND_MS, up(1, 1)),
                (second, at(9, 9)),
                (second + STAND_MS, up(9, 9)),
            ]
        );
        assert!(!p.is_down());
    }

    /// Of the places a finger went through meanwhile the phone is told the last, and it is lifted where the finger left,
    /// that place told long enough before. A finger that stands still is told once.
    #[test]
    fn a_stroke_ends_where_the_finger_left() {
        let mut p = pen();
        for t in [at(0, 0), at(10, 0), at(20, 0), at(30, 0), at(30, 0)] {
            p.touch(t);
        }
        assert_eq!(run(&mut p, 500), [(0, at(0, 0)), (PLACE_MS, at(30, 0))]);
        p.touch(at(35, 2));
        p.touch(up(40, 5));
        let last = 500 + PLACE_MS;
        let want = [(500, at(35, 2)), (last, at(40, 5)), (last + STAND_MS, up(40, 5))];
        assert_eq!(run(&mut p, 600), want);
    }

    /// A far place is reached in steps, straight, however late the phone hears of it; a new one meanwhile turns the way.
    #[test]
    fn a_fast_stroke_goes_step_by_step() {
        let mut p = pen();
        p.touch(at(600, 10));
        p.touch(at(330, 145));
        let places = |told: Vec<(u64, Touch)>| -> Vec<_> { told.iter().map(|(ms, t)| (*ms, t.x, t.y)).collect() };
        let start = places(run(&mut p, 20));
        assert_eq!(start, [(0, 600, 10), (10, 510, 55), (20, 420, 100)]);
        p.touch(up(420, 319));
        let rest = places(run(&mut p, 200));
        assert_eq!(rest, [(30, 420, 190), (40, 420, 280), (50, 420, 319), (80, 420, 319)]);
        assert!(!p.is_down());
    }

    /// A finger on another display lifts the first one there; so does the window's lost keyboard. After a snapshot the
    /// phone hears of no touch from before, but of one lift on its touch screen, whatever its clock says now.
    #[test]
    fn one_finger_touches_at_a_time() {
        let other = Touch { display: 1, ..at(3, 3) };
        let mut p = pen();
        p.touch(at(1, 1));
        p.touch(other);
        let told: Vec<_> = run(&mut p, 400).into_iter().map(|(_, t)| t).collect();
        assert_eq!(told, [at(1, 1), up(1, 1), other]);
        p.focus_lost();
        assert_eq!(p.take(), [Touch { down: false, ..other }]);
        p.focus_lost();
        assert!(!p.is_down());

        p.tick(1_000);
        p.touch(at(5, 5));
        p.touch(up(5, 5));
        let _ = p.take();
        let mut plain = p.clone();
        plain.forget(None);
        assert_eq!((plain.is_down(), run(&mut plain, 2_000)), (false, vec![]));
        p.forget(Some(0));
        p.touch(at(7, 7));
        p.tick(600);
        assert_eq!(run(&mut p, 700), [(600, up(0, 0)), (600 + LIFTED_MS, at(7, 7))]);
    }

    /// A stroke after a snapshot goes at the phone's pace, as one before it. A phone without one is told nothing.
    #[test]
    fn a_snapshot_keeps_the_phone_s_pace() {
        let stroke = |p: &mut Pen| {
            p.touch(at(0, 0));
            p.touch(at(200, 0));
            p.touch(up(200, 0));
            run(p, 100)
        };
        let want = [
            (0, at(0, 0)),
            (10, at(90, 0)),
            (20, at(180, 0)),
            (30, at(200, 0)),
            (60, up(200, 0)),
        ];
        let mut p = pen();
        assert_eq!(stroke(&mut p), want);
        p.forget(None);
        assert_eq!(stroke(&mut p), want);

        let mut none = Pen::new(None);
        assert!(stroke(&mut none).is_empty());
        none.forget(None);
        assert!(!none.is_down());
    }
}
