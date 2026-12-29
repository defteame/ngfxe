// SPDX-License-Identifier: MPL-2.0

//! The telephone of a phone whose power key switches that alone. The rest of such a phone starts with its battery and
//! leaves the telephone off, so a person holds the key once more. The driver holds it for them, as long as the board
//! says ([`Session::telephone_start`](ngfxe_emu_session::Session::telephone_start)): at a start from switched off, when
//! the board says, so that like every other phone this one is then on; and on a running phone when a person asks for it
//! ([`PhoneCmd::TelephoneOn`](ngfxe_app_model::command::PhoneCmd::TelephoneOn)).
//!
//! - The press is a command of the session's, in the replay log as a person's is. It is no person's key all the same: a
//!   fast start goes on, and a reset soon after it is one nobody asked for. It is the machine's alone, so nothing a
//!   page does with its own keys (a lid moved, the window left) lets it go.
//! - Until the modem says that the telephone is on, the status says nothing of it, where the modem alone would say that
//!   it is off: it starts. After [`GIVEN_UP_MS`] the status says what the modem does.
//! - A person's own press of the key comes before it, and a snapshot loaded ends it.
//!
//! Asked for by a person, the phone may stand in a position its software leaves the key unanswered in (the 9500's lid
//! open). It is then brought into one where the key works, and back once the telephone is on or given up, unless the
//! person moves it meanwhile: that ends it, for the phone is in their hands. A phone that is still starting can lose
//! the press, so the key is held again until the modem says that the telephone is on. The 9500 loses every one that
//! begins from 18 s to 43 s after a start, without harm, and takes one at 46 s; its modem says that the telephone is off
//! from 17.5 s on.

use ngfxe_app_proto::status::PhoneStatus;

/// When the status no longer waits for the telephone, milliseconds of machine time from the start or from the asking:
/// the 9500's is on 46 s after a start.
const GIVEN_UP_MS: u64 = 60_000;

/// Between a move of the phone and the key, before it goes down and after it came up, milliseconds of machine time: its
/// software has seen the one before the other begins.
const MOVED_MS: u64 = 500;

/// How long the telephone has to come on after the key came up before the key is held again, milliseconds of machine
/// time: the 9500's comes on while the key is still down.
const AGAIN_MS: u64 = 5_000;

/// The start of a phone's telephone: the press that switches it on, and how far it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SwitchOn {
    /// The power key, by its place in the board's key set.
    key: u16,
    /// When it goes down and when it comes up, machine milliseconds.
    down_at: u64,
    up_at: u64,
    /// The key is down.
    down: bool,
    /// Why it is pressed.
    by: By,
}

/// Why the key is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    /// The start from switched off: the telephone's display is at rest at this machine millisecond.
    Start(u64),
    /// A person asked, on a phone that runs.
    Asked {
        /// When they did, machine milliseconds.
        since: u64,
        /// The position the phone was in, where it was brought into another for the key.
        back: Option<usize>,
    },
}

/// What the driver does with the key now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Edge {
    /// The key.
    pub(super) key: u16,
    /// It goes down, or up.
    pub(super) down: bool,
}

/// How what a person asked for ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Done {
    /// The telephone is on; else it was given up.
    pub(super) on: bool,
    /// The position to bring the phone back into.
    pub(super) back: Option<usize>,
}

impl SwitchOn {
    /// The press of `key`, down after `after` milliseconds of machine time and held for `hold`; the telephone's display
    /// is at rest at `ready`.
    pub(super) fn new(key: u16, (after, hold): (u32, u32), ready: u32) -> SwitchOn {
        SwitchOn {
            key,
            down_at: after.into(),
            up_at: u64::from(after) + u64::from(hold),
            down: false,
            by: By::Start(ready.into()),
        }
    }

    /// The press of `key` a person asked for at machine millisecond `now`, held for `hold`; `back`: the position the
    /// phone was in, where it has just been brought into another.
    pub(super) fn asked(key: u16, now: u64, hold: u32, back: Option<usize>) -> SwitchOn {
        let down_at = now + if back.is_some() { MOVED_MS } else { 0 };
        SwitchOn {
            key,
            down_at,
            up_at: down_at + u64::from(hold),
            down: false,
            by: By::Asked { since: now, back },
        }
    }

    /// The key it presses.
    pub(super) const fn key(&self) -> u16 {
        self.key
    }

    /// The key's edge due at machine millisecond `now`, with the modem saying `telephone`, and how what a person asked
    /// for ended, once it has.
    pub(super) fn step(&mut self, now: u64, telephone: Option<bool>) -> (Option<Edge>, Option<Done>) {
        let on = telephone == Some(true);
        self.again(now, on);
        (self.edge(now), self.done(now, on))
    }

    /// Where the telephone a person asked for has not come on, the key is held again as long as there is time.
    fn again(&mut self, now: u64, on: bool) {
        let By::Asked { since, .. } = self.by else {
            return;
        };
        let hold = self.up_at - self.down_at;
        if !on && now >= self.up_at + AGAIN_MS && now + hold + AGAIN_MS <= since + GIVEN_UP_MS {
            self.down_at = now;
            self.up_at = now + hold;
        }
    }

    fn edge(&mut self, now: u64) -> Option<Edge> {
        let down = (self.down_at..self.up_at).contains(&now);
        (down != self.down).then(|| {
            self.down = down;
            Edge { key: self.key, down }
        })
    }

    /// The person moves the phone themselves: whether that ends it, with the key's edge up where it is down.
    pub(super) fn taken(&self) -> (bool, Option<Edge>) {
        let asked = matches!(self.by, By::Asked { .. });
        let up = Edge {
            key: self.key,
            down: false,
        };
        (asked, (asked && self.down).then_some(up))
    }

    /// How what a person asked for ended: with the telephone on once the phone has seen the key come up, or given up
    /// where no press is left.
    fn done(&self, now: u64, on: bool) -> Option<Done> {
        let By::Asked { back, .. } = self.by else {
            return None;
        };
        let after = now.checked_sub(self.up_at)?;
        let rest = match (on, back) {
            (true, None) => 0,
            (true, Some(_)) => MOVED_MS,
            (false, _) => AGAIN_MS,
        };
        (after >= rest).then_some(Done { on, back })
    }

    /// Puts the start into the status `st` (its time, telephone and `drawn` as they are now). Whether it goes on.
    pub(super) fn say(&self, st: &mut PhoneStatus) -> bool {
        let now = st.guest_ms;
        let ready_at = match self.by {
            By::Start(at) => at,
            By::Asked { .. } => {
                st.telephone = st.telephone.filter(|on| *on);
                return true;
            }
        };
        if st.telephone != Some(true) {
            if now >= GIVEN_UP_MS {
                return false;
            }
            st.telephone = None;
        }
        let on = self.down || now < ready_at || !st.drawn;
        if on {
            let share = now.saturating_mul(1000) / ready_at.max(1);
            st.starting = Some(u16::try_from(share.min(1000)).unwrap_or(1000));
        }
        on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 9500's.
    fn start() -> SwitchOn {
        SwitchOn::new(3, (5_000, 3_000), 65_000)
    }

    #[test]
    fn the_key_goes_down_and_up_once_at_its_times() {
        let mut s = start();
        let edges: Vec<(u64, bool)> = (0..70_000)
            .step_by(4)
            .filter_map(|now| s.step(now, None).0.map(|e| (now, e.down)))
            .collect();
        assert_eq!(edges, [(5_000, true), (8_000, false)]);
        // a slice longer than what is left of it still lets the key go
        let mut s = start();
        assert_eq!(s.step(5_300, None).0, Some(Edge { key: 3, down: true }));
        assert_eq!(
            s.step(9_000, Some(true)),
            (Some(Edge { key: 3, down: false }), None),
            "a start ends by its status"
        );
    }

    /// The status at `guest_ms`, the modem saying `telephone`: whether the start goes on, and what the page is told.
    fn said(guest_ms: u64, telephone: Option<bool>, drawn: bool) -> (bool, Option<bool>, Option<u16>) {
        let mut st = PhoneStatus {
            guest_ms,
            telephone,
            drawn,
            ..PhoneStatus::default()
        };
        let on = start().say(&mut st);
        (on, st.telephone, st.starting)
    }

    #[test]
    fn a_start_says_how_far_it_is_until_the_telephone_is_at_rest() {
        assert_eq!(said(0, None, false), (true, None, Some(0)));
        assert_eq!(
            said(17_550, Some(false), false),
            (true, None, Some(270)),
            "not off: it starts"
        );
        assert_eq!(said(46_000, Some(true), false), (true, Some(true), Some(707)));
        assert_eq!(said(64_999, Some(true), true), (true, Some(true), Some(999)));
        assert_eq!(said(65_000, Some(true), true), (false, Some(true), None));
        assert_eq!(
            said(80_000, Some(true), false),
            (true, Some(true), Some(1000)),
            "nothing seen yet"
        );
    }

    #[test]
    fn a_telephone_that_stays_off_is_off() {
        assert_eq!(said(59_999, Some(false), true), (true, None, Some(923)));
        assert_eq!(said(60_000, Some(false), true), (false, Some(false), None));
        assert_eq!(said(60_000, None, true), (false, None, None));
    }

    /// When a person asks, machine milliseconds.
    const ASKED: u64 = 100_000;

    /// The key's edges and the end of what a person asks for at [`ASKED`], milliseconds from then: on a phone whose
    /// telephone comes on `takes` of them after the key went down, but hears no press that began before `deaf`.
    fn asked(back: Option<usize>, takes: u64, deaf: u64) -> (Vec<(u64, bool)>, (u64, Done)) {
        let mut s = SwitchOn::asked(3, ASKED, 3_000, back);
        let (mut edges, mut since, mut on) = (Vec::new(), None, false);
        for t in (0..120_000).step_by(4) {
            let now = ASKED + t;
            on |= since.is_some_and(|from| t >= from + takes);
            let (edge, done) = s.step(now, Some(on));
            if let Some(e) = edge {
                edges.push((t, e.down));
                since = since.or((e.down && t >= deaf).then_some(t));
            }
            let mut st = PhoneStatus {
                guest_ms: now,
                telephone: Some(on),
                ..PhoneStatus::default()
            };
            assert!(s.say(&mut st));
            assert_eq!((st.telephone, st.starting), (on.then_some(true), None), "at {t}");
            if let Some(done) = done {
                return (edges, (t, done));
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn a_person_asks_and_the_key_is_held_at_once() {
        let (edges, end) = asked(None, 2_900, 0);
        assert_eq!(
            edges,
            [(0, true), (3_000, false)],
            "held to its end, though the telephone is on"
        );
        assert_eq!(end, (3_000, Done { on: true, back: None }));
    }

    #[test]
    fn a_phone_brought_into_another_position_has_time_to_see_it_and_goes_back() {
        let (edges, end) = asked(Some(1), 2_900, 0);
        assert_eq!(edges, [(500, true), (3_500, false)]);
        assert_eq!(
            end,
            (
                4_000,
                Done {
                    on: true,
                    back: Some(1)
                }
            )
        );
        // on only after the key came up
        assert_eq!(asked(Some(1), 4_000, 0).1.0, 4_500);
    }

    #[test]
    fn a_press_the_phone_loses_comes_again() {
        let (edges, end) = asked(Some(1), 2_900, 10_000);
        assert_eq!(
            edges,
            [
                (500, true),
                (3_500, false),
                (8_500, true),
                (11_500, false),
                (16_500, true),
                (19_500, false)
            ]
        );
        assert_eq!(
            end,
            (
                20_000,
                Done {
                    on: true,
                    back: Some(1)
                }
            )
        );
    }

    #[test]
    fn a_telephone_that_does_not_come_on_is_given_up_and_the_phone_goes_back() {
        for back in [None, Some(1)] {
            let (edges, (at, done)) = asked(back, 2_900, u64::MAX);
            assert_eq!(done, Done { on: false, back });
            assert!((GIVEN_UP_MS - 8_000..=GIVEN_UP_MS).contains(&at), "{at}");
            assert_eq!(edges.last().map(|e| e.1), Some(false), "the key is up");
        }
    }

    #[test]
    fn a_person_who_moves_the_phone_has_it_in_hand() {
        let mut s = SwitchOn::asked(3, ASKED, 3_000, Some(1));
        assert_eq!(s.taken(), (true, None));
        assert!(s.step(ASKED + 500, None).0.is_some_and(|e| e.down));
        assert_eq!(s.taken(), (true, Some(Edge { key: 3, down: false })));
        // the start's own press goes on
        let mut s = start();
        assert!(s.step(5_000, None).0.is_some_and(|e| e.down));
        assert_eq!(s.taken(), (false, None));
    }
}
