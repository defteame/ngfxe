// SPDX-License-Identifier: MPL-2.0

//! A phone's clock that is no longer the computer's: the phone stood still while the computer's went on (a page the
//! browser froze in the background, a computer that slept, a pause, a snapshot or a moment gone on from), or its fast
//! start left it ahead. A real phone hears the time from its network as it registers, so one that has registered already
//! would stay wrong. The network is given the computer's clock again ([`Command::TimeIn`]) and tells the phone, which
//! takes it where its *Auto-update of date and time* says so.
//!
//! - A connection for the time alone keeps the phone busy for some seconds, so nobody is to wait for it. After a
//!   standstill the network has the time at once, and tells the phone at the end of any connection it has.
//! - The network pages the phone for it only once the phone was left alone for [`ALONE_US`]: no key or pen, no sound or
//!   motor, no call, and its own two signs that nobody looks at it: it has put its display's light out, and its picture
//!   stands ([`MOVES_PER_S`]). So a call and a film are never disturbed. From then on it rests until somebody uses it,
//!   whatever it shows by itself: a minute after the last key the 3220 and the 6020 light up for ten seconds and move
//!   their screen saver for two minutes \[C:run\]. How long its processor sleeps says less, with that screen saver half
//!   of the time.
//! - A phone with a data connection (an open page, a browser left running) is not paged: it is told on that connection,
//!   which goes on meanwhile.
//! - The phones set their clock to a full minute, some to the one they are told, some to the nearest \[C:run\], so the
//!   page goes out as a minute of the computer's begins.

use ngfxe_app_model::options::computer_time;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_session::surface::Call;
use ngfxe_hostlink::Opens;

use super::Phone;
use super::host::Host;

/// How far the computer's clock may move between two steps of a running phone, seconds: the phone's own shows minutes.
const STOOD_STILL_S: u64 = 60;
/// How far a fast start may leave the phone's clock ahead, seconds: about what being told the time leaves it behind.
const AHEAD_S: u64 = 5;
/// How long the phone is left alone before it is paged for the time, microseconds of its own time.
const ALONE_US: u64 = 30_000_000;
/// The pictures a second, on average while it is left alone, from which a phone shows a film. An idle screen draws its
/// clock once a minute, or a sign that blinks.
const MOVES_PER_S: u64 = 3;
/// How often the phone is looked at, microseconds of its own time.
const LOOK_US: u64 = 100_000;
/// The seconds of a minute in which it is paged: it hears the time one or two seconds later.
const MINUTE_BEGINS_S: i64 = 2;

/// What the phone is doing, as far as somebody may be using it, and the clocks.
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// The machine's time, microseconds.
    guest: u64,
    /// The computer's clock, seconds since 1970.
    unix: i64,
    /// It is in use: its motor runs, or it is in a call.
    busy: bool,
    /// Its display is lit.
    lit: bool,
    /// The pictures it has shown so far.
    pictures: u64,
    /// It is in the network.
    registered: bool,
    /// The network has yet to tell it a time it was given.
    due: bool,
}

/// A time the phone is owed: its clock is not the computer's.
#[derive(Clone, Copy, Debug, Default)]
struct Owed {
    /// The network has the time and was seen to hold it for the phone.
    held: bool,
    /// The machine's time since which it is owed: somebody may be back at the computer.
    since: Option<u64>,
}

/// Whether anybody uses the phone, as it was seen so far.
#[derive(Clone, Copy, Debug, Default)]
struct Rest {
    /// The machine's time since which its display is dark, and the pictures it had shown then.
    dark: Option<(u64, u64)>,
    /// It was left alone for long enough, and nobody used it since.
    rests: bool,
}

impl Rest {
    /// The phone was looked at, `used` since the last time: whether it rests.
    fn after(&mut self, used: bool, seen: Seen) -> bool {
        if used || seen.busy {
            *self = Rest::default();
        } else if seen.lit {
            self.dark = None;
        } else if !self.rests {
            let (since, shown) = *self.dark.get_or_insert((seen.guest, seen.pictures));
            let dark = seen.guest.saturating_sub(since);
            if dark >= ALONE_US {
                // a film moves: looked at anew
                let film = seen.pictures.saturating_sub(shown) >= dark / 1_000_000 * MOVES_PER_S;
                self.rests = !film;
                self.dark = None;
            }
        }
        self.rests
    }
}

/// When a phone ran last, by the computer's clock, and whether it is owed the time.
#[derive(Debug, Default)]
pub(super) struct Awake {
    /// At its last step, seconds since 1970; `None` before the first.
    last: Option<i64>,
    /// Its clock is another moment's, however short the time since.
    elsewhere: bool,
    owed: Option<Owed>,
    rest: Rest,
    /// The machine's time it is looked at next.
    next: u64,
    /// Somebody used the phone, or it was heard, since it was looked at.
    used: bool,
}

impl Awake {
    /// A phone that starts now, or one that goes on from an earlier moment.
    pub(super) fn new(elsewhere: bool) -> Awake {
        Awake {
            elsewhere,
            ..Awake::default()
        }
    }

    /// The machine is another moment's (a snapshot loaded).
    pub(super) fn elsewhere(&mut self) {
        self.elsewhere = true;
        self.rest = Rest::default();
    }

    /// A fast start is over, and the phone's clock `ahead` seconds before the computer's.
    pub(super) fn ran_ahead(&mut self, ahead: u64) {
        if ahead >= AHEAD_S {
            self.owed.get_or_insert_default();
        }
    }

    /// Whether the phone is owed the time.
    pub(super) const fn owes(&self) -> bool {
        self.owed.is_some()
    }

    /// A key or the pen went down or up, its lid moved, or it was heard: nobody left it alone.
    pub(super) const fn used(&mut self) {
        self.used = true;
    }

    /// The phone runs on at `unix`: whether its clock is no longer the computer's. The computer's own clock set to
    /// another time counts as well, forward or back.
    fn runs(&mut self, unix: i64) -> bool {
        let stood = self
            .last
            .replace(unix)
            .is_some_and(|last| last.abs_diff(unix) >= STOOD_STILL_S);
        let wrong = std::mem::take(&mut self.elsewhere) || stood;
        if wrong {
            self.owed = Some(Owed::default());
        }
        wrong
    }

    /// Whether the phone is to be looked at, at the machine's time `guest`.
    fn looks(&self, guest: u64) -> bool {
        // a snapshot loaded may have taken the machine's time back
        guest >= self.next || self.next - guest > LOOK_US
    }

    /// The phone was looked at: whether it is paged for the time now.
    fn pages(&mut self, seen: Seen) -> bool {
        self.next = seen.guest.saturating_add(LOOK_US);
        let rests = self.rest.after(std::mem::take(&mut self.used), seen);
        let Some(o) = self.owed.as_mut() else {
            return false;
        };
        if o.held && !seen.due {
            // told on a connection of its own
            self.owed = None;
            return false;
        }
        o.held = seen.due;
        let since = *o.since.get_or_insert(seen.guest);
        let pages = rests
            && seen.registered
            && seen.guest.saturating_sub(since) >= ALONE_US
            && seen.unix.rem_euclid(60) < MINUTE_BEGINS_S;
        if pages {
            self.owed = None;
        }
        pages
    }
}

impl<E: Opens> Phone<E> {
    /// Before a step: the network has the computer's clock again where the phone stood still, and pages a phone left
    /// alone where its clock is wrong.
    pub(super) fn look_clock<H: Host>(&mut self, h: &mut H) {
        if self.awake.runs(h.unix()) {
            // a fast start's lead is over with it: the phone's clock fell behind. Kept as if it were still ahead, it
            // would be behind by the lead at the next start
            self.start_over(h);
            self.start.elsewhere();
            self.tell_time(false, h);
            return;
        }
        let st = self.s.status();
        if !self.awake.looks(st.guest_us) {
            return;
        }
        // the network's word is for a phone that is owed the time
        let net = self
            .awake
            .owes()
            .then(|| self.s.network())
            .flatten()
            .unwrap_or_default();
        let seen = Seen {
            guest: st.guest_us,
            unix: h.unix(),
            busy: st.vibra || [net.call, net.other].iter().any(|c| *c != Call::None),
            lit: st.lights.display,
            pictures: self.stats.driver.frames_sent,
            registered: net.registered,
            due: net.time_due,
        };
        if self.awake.pages(seen) {
            self.start.elsewhere();
            self.tell_time(true, h);
        }
    }

    /// The network is given the computer's clock, where the session may have it anew, and pages the phone for it (`page`)
    /// or tells it on its next connection.
    fn tell_time<H: Host>(&mut self, page: bool, h: &mut H) {
        if !self.s.options().net.cell.clock_again {
            return;
        }
        let (offset, daylight) = h.zone();
        let time = computer_time(h.unix(), offset, daylight);
        if let Some(clock) = time.clock {
            self.s.command(Command::TimeIn {
                clock,
                zone_q: time.zone_q,
                dst: time.dst,
                page,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000;

    #[test]
    fn a_phone_that_stood_still_for_a_minute_is_owed_the_time_once() {
        let mut a = Awake::new(false);
        assert!(!a.runs(1_000), "the start: the phone registers and hears it");
        assert!(!a.runs(1_000) && !a.runs(1_059), "it ran, slowly");
        assert!(!a.owes());
        assert!(a.runs(1_119) && a.owes(), "a minute");
        assert!(!a.runs(1_120));
        assert!(a.runs(8_000), "asleep for two hours");
        assert!(a.runs(4_400), "the computer's clock set back an hour");
        assert!(!a.runs(4_401));
    }

    #[test]
    fn a_phone_of_another_moment_is_owed_it_at_once() {
        let mut a = Awake::new(true);
        assert!(a.runs(1_000) && !a.runs(1_001));
        a.elsewhere();
        assert!(a.runs(1_002) && !a.runs(1_003));
    }

    #[test]
    fn a_fast_start_s_lead_is_owed_from_five_seconds_on() {
        for (ahead, owes) in [(0, false), (4, false), (5, true), (104, true)] {
            let mut a = Awake::new(false);
            a.ran_ahead(ahead);
            assert_eq!(a.owes(), owes, "{ahead} s");
        }
    }

    /// A phone left alone from its second 100 on, the computer's clock at 40 s past a minute then.
    fn seen(s: u64) -> Seen {
        Seen {
            guest: s * S,
            unix: 6_040 + i64::try_from(s).unwrap() - 100,
            busy: false,
            lit: false,
            pictures: s / 60,
            registered: true,
            due: true,
        }
    }

    /// The seconds from 100 up to `to` at which the phone is paged, where `at` says what is seen at each.
    fn paged(a: &mut Awake, to: u64, mut at: impl FnMut(&mut Awake, u64) -> Seen) -> Vec<u64> {
        let mut paged = Vec::new();
        for s in 100..to {
            let seen = at(a, s);
            if a.looks(seen.guest) && a.pages(seen) {
                paged.push(s);
            }
        }
        paged
    }

    #[test]
    fn it_is_paged_once_as_a_minute_begins_after_thirty_seconds_alone() {
        let mut a = Awake::new(true);
        a.runs(6_040);
        // the minute that begins at 120 is too early
        assert_eq!(paged(&mut a, 400, |_, s| seen(s)), [180]);
        assert!(!a.owes());
    }

    #[test]
    fn whatever_uses_it_starts_the_thirty_seconds_again() {
        // a key, the pen, a sound
        let mut a = Awake::new(true);
        a.runs(6_040);
        let keys = |a: &mut Awake, s: u64| {
            if [105, 129, 151].contains(&s) {
                a.used();
            }
            seen(s)
        };
        assert_eq!(
            paged(&mut a, 400, keys),
            [240],
            "the key at 151 s leaves 29 s to the next minute"
        );
        // a call: for as long as it lasts
        let mut a = Awake::new(true);
        a.runs(6_040);
        let call = |_: &mut Awake, s: u64| Seen {
            busy: (110..1_000).contains(&s),
            ..seen(s)
        };
        assert_eq!(paged(&mut a, 1_200, call), [1_080]);
        // and so its light, until it goes out
        let mut a = Awake::new(true);
        a.runs(6_040);
        let lit = |_: &mut Awake, s: u64| Seen {
            lit: s < 1_000,
            ..seen(s)
        };
        assert_eq!(paged(&mut a, 1_200, lit), [1_080]);
    }

    #[test]
    fn what_a_phone_at_rest_shows_by_itself_keeps_it_from_nothing() {
        // its light goes out at 115 s; at 159 s it lights up for ten seconds and moves its screen saver
        let saver = |_: &mut Awake, s: u64| Seen {
            lit: s < 115 || (159..169).contains(&s),
            pictures: s.saturating_sub(159) * 44,
            ..seen(s)
        };
        let mut a = Awake::new(true);
        a.runs(6_040);
        assert_eq!(paged(&mut a, 400, saver), [180]);
        // a key wakes it: what moves then may be a film
        let mut a = Awake::new(true);
        a.runs(6_040);
        let key = |a: &mut Awake, s: u64| {
            if s == 170 {
                a.used();
            }
            saver(a, s)
        };
        assert_eq!(paged(&mut a, 400, key), [0; 0]);
    }

    #[test]
    fn a_film_is_not_disturbed_though_the_light_is_out() {
        // five pictures a second from 110 s to 1,000 s, with ten seconds of black in it
        let film = |s: u64| {
            let black = s.clamp(500, 510) - 500;
            (s.clamp(110, 1_000) - 110 - black) * 5
        };
        let mut a = Awake::new(true);
        a.runs(6_040);
        let shown = |_: &mut Awake, s: u64| Seen {
            pictures: film(s),
            ..seen(s)
        };
        assert_eq!(paged(&mut a, 1_200, shown), [1_080]);
        // a sign that blinks once a second is none
        let mut a = Awake::new(true);
        a.runs(6_040);
        let blinks = |_: &mut Awake, s: u64| Seen {
            pictures: 2 * s,
            ..seen(s)
        };
        assert_eq!(paged(&mut a, 400, blinks), [180]);
    }

    #[test]
    fn a_phone_that_heard_it_or_is_in_no_network_is_not_paged() {
        let mut a = Awake::new(true);
        a.runs(6_040);
        let own = |_: &mut Awake, s: u64| Seen {
            due: s < 150,
            ..seen(s)
        };
        assert_eq!(paged(&mut a, 400, own), [0; 0], "a text at 150 s brought it");
        assert!(!a.owes());
        let mut a = Awake::new(false);
        a.ran_ahead(76);
        let away = |_: &mut Awake, s: u64| Seen {
            due: false,
            registered: s >= 200,
            ..seen(s)
        };
        assert_eq!(
            paged(&mut a, 400, away),
            [240],
            "a lead's time is none the network holds"
        );
    }
}
