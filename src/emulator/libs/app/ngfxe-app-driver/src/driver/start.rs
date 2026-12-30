// SPDX-License-Identifier: MPL-2.0

//! The fast start ([`super::Launch::fast_start`], a person's setting; where they have not chosen, on for a phone whose
//! start takes a minute and longer, `FaceAbilities::starts_fast`): from its first slice a phone runs as fast as the
//! computer can while it makes no sound, and at real time while its sound plays or its motor runs, so what is heard and
//! felt of a start is as long as ever.
//!
//! - A sound begins with a sample above the floor of LLE mode's whole sounds ([`super::takes::FLOOR`]) and is over once
//!   [`QUIET_US`] of machine time pass without one: a rest within a tune is played at its own length.
//! - Each sound waits for the output's queue ([`Host::audio_queue_next`](super::Host::audio_queue_next)), a second and a
//!   half in a browser, and the phone makes that much of it as fast as it can. So a computer a little slower than the
//!   phone has the cushion a start as ever gives it.
//! - The output may still hold much of a sound that is over. The phone goes on as fast as it can, and the output plays
//!   the sound to its end ([`Tail`]).
//! - The start is over, for good, at the first of these: the phone rests for [`RESTED_US`] on end without a sound (its
//!   processor asleep for [`REST`] per mille of the last second, the session's quiet signal), a key goes down, a pause, a
//!   PC's link, a snapshot loaded, a speed the person chose, or [`LONGEST_US`] of machine time.
//! - A phone whose product says how long it starts (`FaceAbilities::long_start_s`) goes on for that long, whether it rests
//!   or not. The 7710 rests for seconds halfway to its desk, and the 9500 works on for half a minute behind its own.
//! - Nothing of it reaches the machine: its slices are the paced ones, so it runs the same steps as without it.
//! - The machine's clock is ahead of the wall's by what the start gained ([`FastStart::ahead_s`]): it is kept as of the
//!   time it has reached, so a phone started again is on time.

/// The quiet after which a sound is over, microseconds of machine time: longer than any rest in a phone's start tune
/// (0.3 s at most in fifteen builds').
pub(super) const QUIET_US: u64 = 500_000;
/// A phone at rest: its processor asleep for this much of the last second, per mille.
pub(super) const REST: u32 = 500;
/// The rest that ends a start, microseconds of machine time. A phone rests while it plays its tune, and for 2 s at most
/// before its idle screen stands (fifteen builds'); asleep, these seconds take a computer next to no time.
pub(super) const RESTED_US: u64 = 3_000_000;
/// The longest a start is taken to last, microseconds of machine time, where the product doesn't say how long it does: no
/// such phone was seen to take a minute.
pub(super) const LONGEST_US: u64 = 120_000_000;

/// What becomes of the sound made while a start runs fast: the output fills its queue for a sound that began, and still
/// holds the end of the sound before a silence, or all of a short one, which it doesn't play before its queue is full.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tail {
    /// Nothing is left to play: the silence is dropped, and the next sound waits for the output's queue.
    #[default]
    Over,
    /// The sound is handed on, and the silence after it: the output's queue has room.
    Fills,
    /// The output's queue is full, and plays: the silence is dropped until there is room again.
    Full,
}

/// The phone's time and the host's, microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Moment {
    pub(super) guest: u64,
    pub(super) wall: u64,
}

/// What a slice said of the phone.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Said {
    /// It sounded, or its motor ran.
    pub(super) heard: bool,
    /// The output plays: it waits for no more of the sound.
    pub(super) plays: bool,
    /// Its processor slept for [`REST`] of the last second.
    pub(super) rests: bool,
    /// A PC is there: the start is over.
    pub(super) done: bool,
}

/// How the phone runs from here, where that changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    /// As fast as the computer can.
    Fast,
    /// At real time.
    Real,
}

/// A phone's fast start.
#[derive(Debug, Default)]
pub(super) struct FastStart {
    /// The moment it began at; `None` once the start is over, or was not asked to be fast.
    began: Option<Moment>,
    /// The phone runs as fast as the computer can.
    fast: bool,
    /// How long it goes on, microseconds of machine time, where the phone's product says so: no rest ends it then.
    lasts: Option<u64>,
    /// The machine time of the last thing heard or felt.
    heard: Option<u64>,
    /// The machine time since which it rests without a sound.
    rests: Option<u64>,
    /// How far the machine's clock was ahead of the wall's when it began, microseconds.
    before: u64,
    /// How far it is now.
    ahead: u64,
}

impl FastStart {
    /// A start from `now` on, fast where the person asked for it: with the seconds its clock is `ahead` by already, a
    /// start's at most.
    /// `long_s`: how long the phone takes to start, where its product says so (`FaceAbilities::long_start_s`).
    pub(super) fn new(ahead: Option<u64>, long_s: Option<u8>, now: Moment) -> FastStart {
        let before = ahead.unwrap_or(0).saturating_mul(1_000_000).min(LONGEST_US);
        FastStart {
            began: ahead.map(|_| now),
            fast: ahead.is_some(),
            lasts: long_s.map(|s| u64::from(s) * 1_000_000),
            before,
            ahead: before,
            ..FastStart::default()
        }
    }

    /// Whether the start still goes on, now fast, now at real time.
    pub(super) const fn going(&self) -> bool {
        self.began.is_some()
    }

    /// Whether the phone runs as fast as the computer can now.
    pub(super) const fn fast(&self) -> bool {
        self.fast
    }

    /// How far the machine's clock is ahead of the wall's, to the nearest second; not at all on a computer that runs the
    /// phone no faster than real time.
    pub(super) const fn ahead_s(&self) -> u64 {
        self.ahead.saturating_add(500_000) / 1_000_000
    }

    /// The machine is another moment's (a snapshot loaded): its clock is not one this start ran ahead.
    pub(super) const fn elsewhere(&mut self) {
        self.ahead = 0;
    }

    /// After a slice that ended at `now` and `said` this: how the phone runs from here, where that changes.
    pub(super) fn after(&mut self, now: Moment, said: Said) -> Option<Turn> {
        let began = self.began?;
        if said.heard {
            self.heard = Some(now.guest);
        }
        self.rests = (said.rests && !said.heard).then(|| self.rests.unwrap_or(now.guest));
        let rested = self.rests.is_some_and(|t| now.guest.saturating_sub(t) >= RESTED_US);
        let ran = now.guest.saturating_sub(began.guest);
        let stands = self.lasts.map_or(rested || ran >= LONGEST_US, |t| ran >= t);
        if said.done || stands {
            return self.over(now);
        }
        self.count(began, now);
        let sounds = self.heard.is_some_and(|t| now.guest.saturating_sub(t) < QUIET_US);
        // a sound the output still waits for is made as fast as the silence before it
        let fast = !(sounds && said.plays);
        (fast != self.fast).then(|| {
            self.fast = fast;
            if fast { Turn::Fast } else { Turn::Real }
        })
    }

    /// The start is over at `now`, for good.
    pub(super) fn over(&mut self, now: Moment) -> Option<Turn> {
        if let Some(began) = self.began.take() {
            self.count(began, now);
        }
        std::mem::take(&mut self.fast).then_some(Turn::Real)
    }

    /// The clock's lead at `now`: what the start as a whole gained, its stretches at real time counted too, where a
    /// computer slower than the phone loses some of it.
    const fn count(&mut self, began: Moment, now: Moment) {
        let ran = now.guest.saturating_sub(began.guest);
        self.ahead = self
            .before
            .saturating_add(ran)
            .saturating_sub(now.wall.saturating_sub(began.wall));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000;

    fn at(guest: u64, wall: u64) -> Moment {
        Moment { guest, wall }
    }

    const QUIET: Said = Said {
        heard: false,
        plays: true,
        rests: false,
        done: false,
    };
    const HEARD: Said = Said { heard: true, ..QUIET };
    const RESTS: Said = Said { rests: true, ..QUIET };
    const DONE: Said = Said { done: true, ..QUIET };

    #[test]
    fn a_start_nobody_asked_to_be_fast_is_at_real_time_throughout() {
        let mut f = FastStart::new(None, None, at(0, 0));
        assert!(!f.going() && !f.fast());
        for said in [QUIET, HEARD, DONE] {
            assert_eq!(f.after(at(S, S), said), None);
        }
        assert_eq!(f.over(at(2 * S, 2 * S)), None);
        assert_eq!(f.ahead_s(), 0);
    }

    #[test]
    fn it_is_fast_while_quiet_real_while_heard_and_over_for_good() {
        let mut f = FastStart::new(Some(0), None, at(0, 0));
        assert!(f.fast(), "from the first slice");
        assert_eq!(f.after(at(4 * S, S), QUIET), None);
        assert_eq!(f.ahead_s(), 3, "counted while it goes on");
        // a tune from 5 s: 3 s gained until there (5 s in 2)
        assert_eq!(f.after(at(5 * S, 2 * S), HEARD), Some(Turn::Real));
        assert_eq!(f.ahead_s(), 3);
        assert_eq!(f.after(at(6 * S, 3 * S), HEARD), None);
        // a rest within it is played at its length
        assert_eq!(f.after(at(6 * S + QUIET_US - 1, 4 * S), QUIET), None);
        assert_eq!(f.after(at(7 * S, 4 * S), HEARD), None);
        // over: fast again, and with a PC there real time for good
        assert_eq!(f.after(at(8 * S, 5 * S), QUIET), Some(Turn::Fast));
        assert_eq!(f.after(at(10 * S, 6 * S), DONE), Some(Turn::Real));
        assert_eq!(f.ahead_s(), 4);
        assert!(!f.going());
        assert_eq!(f.after(at(20 * S, 11 * S), QUIET), None, "no second start");
        assert_eq!(f.ahead_s(), 4);
        f.elsewhere();
        assert_eq!(f.ahead_s(), 0, "a snapshot's clock is its own");
    }

    #[test]
    fn it_is_fast_until_the_output_plays_and_where_that_ran_dry() {
        let waits = Said { plays: false, ..HEARD };
        let mut f = FastStart::new(Some(0), None, at(0, 0));
        assert_eq!(f.after(at(S, 0), waits), None, "a sound's queue is filled fast");
        assert_eq!(f.after(at(2 * S, 0), HEARD), Some(Turn::Real));
        assert_eq!(f.after(at(3 * S, 2 * S), waits), Some(Turn::Fast), "it ran dry");
        assert_eq!(f.after(at(3 * S + 1, 2 * S), HEARD), Some(Turn::Real));
    }

    #[test]
    fn a_rest_ends_it_once_it_lasts_and_nothing_is_heard() {
        let mut f = FastStart::new(Some(0), None, at(0, 0));
        // it rests within its tune, and shortly before its screen stands
        let tune = Said { heard: true, ..RESTS };
        assert_eq!(f.after(at(S, S), tune), Some(Turn::Real));
        assert_eq!(f.after(at(5 * S, 5 * S), tune), None);
        assert_eq!(f.after(at(6 * S, 6 * S), RESTS), Some(Turn::Fast));
        assert_eq!(f.after(at(6 * S + RESTED_US - 1, 7 * S), RESTS), None);
        assert_eq!(f.after(at(9 * S, 7 * S), QUIET), None);
        // and then for good
        assert_eq!(f.after(at(12 * S, 8 * S), RESTS), None);
        assert!(f.going());
        assert_eq!(f.after(at(12 * S + RESTED_US, 8 * S), RESTS), Some(Turn::Real));
        assert!(!f.going());
    }

    #[test]
    fn a_long_start_lasts_as_long_as_its_product_says() {
        let mut f = FastStart::new(Some(0), Some(104), at(S, 0));
        // it rests for longer than ends another phone's
        for t in 40..60 {
            assert_eq!(f.after(at(t * S, S), RESTS), None, "{t} s");
        }
        // and is at work when it is over
        assert_eq!(f.after(at(105 * S - 1, 2 * S), QUIET), None);
        assert_eq!(f.after(at(105 * S, 2 * S), QUIET), Some(Turn::Real));
        assert_eq!((f.going(), f.ahead_s()), (false, 102));
        // what ends any start ends it too
        let mut f = FastStart::new(Some(0), Some(104), at(0, 0));
        assert_eq!(f.after(at(S, 0), DONE), Some(Turn::Real));
    }

    #[test]
    fn a_phone_started_again_at_once_is_still_ahead() {
        let mut f = FastStart::new(Some(5), None, at(0, 0));
        assert_eq!(f.ahead_s(), 5);
        assert_eq!(f.over(at(4 * S, S)), Some(Turn::Real));
        assert_eq!(f.ahead_s(), 8);
        assert_eq!(
            FastStart::new(Some(u64::MAX), None, at(0, 0)).ahead_s(),
            120,
            "a start's at most"
        );
    }

    #[test]
    fn it_ends_after_a_minute_and_while_a_sound_plays() {
        let mut f = FastStart::new(Some(0), None, at(S, 0));
        assert_eq!(f.after(at(LONGEST_US, 9 * S), QUIET), None);
        assert_eq!(f.after(at(S + LONGEST_US, 9 * S), QUIET), Some(Turn::Real));
        let mut f = FastStart::new(Some(0), None, at(0, 0));
        assert_eq!(f.after(at(S, 0), HEARD), Some(Turn::Real));
        assert_eq!(f.over(at(2 * S, S)), None, "real already, and over");
        assert_eq!(f.after(at(9 * S, 8 * S), QUIET), None);
    }

    #[test]
    fn a_computer_slower_than_the_phone_gains_nothing() {
        let mut f = FastStart::new(Some(0), None, at(0, 0));
        assert_eq!(f.over(at(5 * S, 9 * S)), Some(Turn::Real));
        assert_eq!(f.ahead_s(), 0);
        // and one slower than the phone's tune alone loses what that took
        let mut f = FastStart::new(Some(0), None, at(0, 0));
        assert_eq!(f.after(at(6 * S, S), HEARD), Some(Turn::Real));
        assert_eq!(f.after(at(8 * S, 5 * S), HEARD), None);
        assert_eq!(f.ahead_s(), 3);
    }
}
