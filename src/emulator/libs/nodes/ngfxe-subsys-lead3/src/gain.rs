// SPDX-License-Identifier: MPL-2.0

//! Whether a DSP's own processor core ([`crate::ahead`]) is worth it: the work the second node takes off the machine's
//! thread is the gain, every wait for it the loss. A host with no core to spare runs the two in turns of its own and the
//! waits are the longer; the DSP then stays home for a time, and what the split lost is a small part of it. The times
//! choose where the DSP runs, which nothing in the phone can tell.

/// Steps between two looks at the clock while the second node runs.
const LOOK: u64 = 1_024;
/// The most the work between two looks is taken for, in nanoseconds: so much, and so much a step, some four times the
/// phone's own time. What is over is no work of its own: a host with no core to spare gave its core to another thread,
/// for some milliseconds at the least.
const AT_MOST: u64 = 100_000;
const A_STEP: u64 = 150;
/// The split's account, in nanoseconds: what it saves goes in, what it loses out, and one part in [`PARTS`] of the
/// phone's time goes in besides, for so much it may cost on a host that is full for good. The DSP comes home where the
/// account is so far below nothing, and goes out again once the time has made it up. The most there may be on it: a
/// call's first second, whose blocks are made anew, loses some hundred milliseconds before the split pays.
const LOSS: i64 = 100_000_000;
const SAVED: i64 = 400_000_000;
const PARTS: u64 = 30;
/// The most one wait counts, in nanoseconds. A longer one is hardly the host's cores: the whole program stood still, a
/// browser's page or the computer, and the second node with it. So one wait alone brings nothing home that had not lost
/// something already; where long waits are the rule, each counts so much.
const ONE_WAIT: u64 = 100_000_000;

/// What a run of the second node is worth on the machine's thread, by looks at the clock on the way.
pub struct Meter {
    step: u64,
    at: u64,
    worth: u64,
}

impl Meter {
    /// A run from `step` on, begun at `now`.
    #[must_use]
    pub const fn new(step: u64, now: u64) -> Meter {
        Meter {
            step,
            at: now,
            worth: 0,
        }
    }

    /// Whether the run has come far enough for a look.
    #[must_use]
    pub const fn due(&self, step: u64) -> bool {
        step >= self.step + LOOK
    }

    /// The run is at `step` at time `now`: what it was worth up to here.
    pub fn look(&mut self, step: u64, now: u64) -> u64 {
        let most = AT_MOST + step.saturating_sub(self.step) * A_STEP;
        self.worth += now.saturating_sub(self.at).min(most);
        (self.step, self.at) = (step, now);
        self.worth
    }
}

/// What the split has saved, less what it lost, in nanoseconds; then all it saved and all it lost, for the report.
pub struct Gain {
    /// The machine's steps in a microsecond of the phone's time.
    mhz: u64,
    now: i64,
    /// The step the time is counted up to.
    at: u64,
    saved: u64,
    lost: u64,
}

impl Gain {
    /// The account of a machine of `mhz` steps a microsecond, nothing on it.
    #[must_use]
    pub const fn new(mhz: u64) -> Gain {
        Gain {
            mhz,
            now: 0,
            at: 0,
            saved: 0,
            lost: 0,
        }
    }

    /// The second node did work worth `ns`; a tenth of it is what the machine's node does again.
    pub fn worth(&mut self, ns: u64) {
        self.saved += ns / 10 * 9;
        self.now = (self.now + ns as i64 / 10 * 9).min(SAVED);
    }

    /// The machine's node waited, or worked for the split alone, for `ns`.
    pub fn waited(&mut self, ns: u64) {
        self.lost += ns;
        self.now -= ns.min(ONE_WAIT) as i64;
    }

    /// All it saved and all it lost, in seconds.
    #[must_use]
    pub fn sums(&self) -> (f64, f64) {
        (self.saved as f64 / 1e9, self.lost as f64 / 1e9)
    }

    /// At step `step`: where the split lost more than it may, the steps the DSP stays home.
    pub fn lost(&mut self, step: u64) -> Option<u64> {
        let steps = step.saturating_sub(core::mem::replace(&mut self.at, step));
        self.now = (self.now + (steps * 1_000 / self.mhz / PARTS) as i64).min(SAVED);
        (self.now < -LOSS).then(|| self.now.unsigned_abs() * PARTS / 1_000 * self.mhz)
    }
}

/// How long a core has been at work without a rest, in steps. Its way to the second node costs the machine's thread some
/// milliseconds, and a burst of work may be over by then: a key's sound, a frame of the network heard at rest. A person
/// waits for just that key's picture. So the core goes out only once it has been at work for a while.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Stretch {
    /// The step it began at and the last it was seen at work; `None` at rest.
    from: Option<(u64, u64)>,
}

impl Stretch {
    /// At step `step` the core has worked since the last look, or not. How long it has been at work, a pause of up to
    /// `rest` steps counted in; `None` where it has not worked now.
    pub fn look(&mut self, step: u64, works: bool, rest: u64) -> Option<u64> {
        if !works {
            return None;
        }
        let from = match self.from {
            Some((from, last)) if step.saturating_sub(last) <= rest => from,
            _ => step,
        };
        self.from = Some((from, step));
        Some(step.saturating_sub(from))
    }

    /// Whether it has rested for longer than `rest` steps at step `step`.
    #[must_use]
    pub fn over(&self, step: u64, rest: u64) -> bool {
        self.from.is_none_or(|(_, last)| step.saturating_sub(last) > rest)
    }

    /// It was at work up to step `step`, elsewhere.
    pub fn worked(&mut self, step: u64) {
        if let Some((_, last)) = &mut self.from {
            *last = step;
        }
    }
}

/// What much to do is, in instructions a step: five in four steps.
const MUCH: (u64, u64) = (5, 4);

/// Whether a core that is at work has much to do, and has it for two parts of its work in a row. A text message on its way
/// in keeps the UPP's DSP at work for some seconds with half an instruction a step, and keys pressed so fast that their
/// tones meet with nine tenths of one. The machine's thread does so little in less time than it would wait for the second
/// node. A page over GPRS has one, and 1.3 for a part now and then; a call has 1.3 or 1.5 all the time it rings, and two or
/// more once it is answered.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Load {
    /// The step and the core's instructions the part under way began at.
    from: (u64, u64),
    /// What the last whole part showed, and the one before it.
    much: (bool, bool),
}

impl Load {
    /// The core's work begins at step `step`, with `done` instructions behind it.
    pub const fn begins(&mut self, step: u64, done: u64) {
        (self.from, self.much) = ((step, done), (false, false));
    }

    /// At step `step` it has done `done` instructions in all. Whether it had much to do in each of the last two whole
    /// parts of `part` steps, wherever it ran.
    pub fn look(&mut self, step: u64, done: u64, part: u64) -> bool {
        let steps = step.saturating_sub(self.from.0);
        if steps >= part {
            let much = done.saturating_sub(self.from.1) * MUCH.1 >= steps * MUCH.0;
            (self.much, self.from) = ((much, self.much.0), (step, done));
        }
        self.much.0 && self.much.1
    }
}

/// The phone's time a slice of a [`Cost`] takes, in microseconds: a film has three of its pictures in it.
pub const SLICE: u64 = 200_000;
/// The slices of a window, and the least that say what the work costs at home.
const WINDOW: usize = 3;
const FEWEST: usize = 3;
/// What is clearly dearer: five parts of the time for four in two windows, or three for two in one.
const DEARER: (u64, u64) = (5, 4);
const FAR_DEARER: (u64, u64) = (3, 2);
/// How long the second node stays home where it was, in slices: at first, twice as long each time it soon is again, and at
/// most.
const RESTS: u64 = 60;
const RESTS_MOST: u64 = 240;

/// What some slices took, in nanoseconds for a microsecond of the phone's: the middle one of a window's counts, so a
/// slice in which much code was made, or the host did something else, does not.
#[derive(Copy, Clone, Debug, Default)]
struct Slices {
    took: [u64; WINDOW],
    n: usize,
}

impl Slices {
    fn takes(&mut self, ns: u64) {
        self.took[self.n % WINDOW] = ns;
        self.n += 1;
    }

    /// The middle one of the last window's, or of as many as there are.
    fn middle(&self) -> u64 {
        let mut took = self.took;
        let took = &mut took[..self.n.min(WINDOW)];
        took.sort_unstable();
        took.get(took.len() / 2).copied().unwrap_or(0)
    }
}

/// Whether the second node makes work that goes on clearly dearer, by the clock. The account ([`Gain`]) has to guess what
/// the second node's work would take on the machine's thread. Here the time the phone's own takes is held against what it
/// took before the second node went out. Work changes, and a pair of figures says little: so the second node stays out
/// unless each of its last two windows was dearer by a quarter, or the last one by half. Then it stays home for a time,
/// and what the work costs there is seen anew.
#[derive(Clone, Debug)]
pub struct Cost {
    /// A slice's length in microseconds of the phone's time; 0 where nothing is looked at.
    slice: u64,
    /// The slice under way: the phone's time in microseconds and the host's in nanoseconds it began at, and whether the
    /// second node was out.
    from: Option<(u64, u64, bool)>,
    /// What the work took at home, and in the window under way out there; whether the window before that was dearer.
    home: Slices,
    out: Slices,
    dear: bool,
    /// When the second node went out, and until when it stays home; how long it does the next time, in slices.
    went: u64,
    until: u64,
    rests: u64,
    /// The times it was sent home, and what the last whole window took out there and what the work had taken at home.
    pub shown: (u64, [u64; 2]),
}

impl Cost {
    /// Nothing seen yet, in slices of `slice` microseconds; without any where that is 0: the second node is out.
    #[must_use]
    pub const fn new(slice: u64) -> Cost {
        const NONE: Slices = Slices {
            took: [0; WINDOW],
            n: 0,
        };
        Cost {
            slice,
            from: None,
            home: NONE,
            out: NONE,
            dear: false,
            went: 0,
            until: 0,
            rests: RESTS,
            shown: (0, [0; 2]),
        }
    }

    /// The work is over: what another one takes is seen anew.
    pub const fn ends(&mut self) {
        let was = Cost::new(self.slice);
        (self.from, self.home, self.out, self.dear) = (was.from, was.home, was.out, was.dear);
    }

    /// What the work takes at home is seen anew, though it goes on.
    pub const fn anew(&mut self) {
        let was = Cost::new(self.slice);
        (self.from, self.home) = (was.from, was.home);
    }

    /// Whether the second node may go out at `us`, the phone's time in microseconds: what the work takes at home is known,
    /// and it need not stay there.
    #[must_use]
    pub const fn may(&self, us: u64) -> bool {
        self.slice == 0 || self.home.n >= FEWEST && us >= self.until
    }

    /// Whether anything is looked at.
    #[must_use]
    pub const fn looks(&self) -> bool {
        self.slice != 0
    }

    /// Whether the clock is needed at `us`, with the second node `out` or not.
    #[must_use]
    pub const fn due(&self, us: u64, out: bool) -> bool {
        self.slice != 0
            && match self.from {
                Some((from, _, was)) => was != out || us >= from + self.slice,
                None => true,
            }
    }

    /// The work has come to `us`, the phone's time, at `ns`, the host's, with the second node `out` or not. Whether it has
    /// to come home.
    pub fn look(&mut self, us: u64, ns: u64, out: bool) -> bool {
        let was = self.from.replace((us, ns, out));
        let Some((from, at, _)) = was.filter(|w| w.2 == out && us > w.0) else {
            if out {
                (self.went, self.out, self.dear) = (us, Slices::default(), false);
            }
            return false;
        };
        let took = ns.saturating_sub(at) / (us - from);
        if !out {
            self.home.takes(took);
            return false;
        }
        self.out.takes(took);
        if self.out.n < WINDOW {
            return false;
        }
        let (home, there) = (self.home.middle(), core::mem::take(&mut self.out).middle());
        self.shown.1 = [home, there];
        let by = |(there_is, home_is): (u64, u64)| home != 0 && there * home_is >= home * there_is;
        let twice = core::mem::replace(&mut self.dear, by(DEARER)) && self.dear;
        if !twice && !by(FAR_DEARER) {
            return false;
        }
        // it paid for longer than it was home: the next time counts as the first
        let long = us - self.went > 2 * self.rests * self.slice;
        let rests = if long { RESTS } else { self.rests };
        (self.until, self.rests) = (us + rests * self.slice, (2 * rests).min(RESTS_MOST));
        (self.from, self.home, self.dear) = (None, Slices::default(), false);
        self.shown.0 += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Cost, Gain, Load, Meter, SLICE, Stretch};
    use alloc::vec::Vec;

    /// A run of `looks` looks, `ns` each; one in `every` waits `turn` for its core besides: its worth and its time.
    fn run(looks: u64, ns: u64, every: u64, turn: u64) -> (u64, u64) {
        let (mut m, mut now, mut worth) = (Meter::new(0, 0), 0, 0);
        for k in 1..=looks {
            now += ns + if every != 0 && k % every == 0 { turn } else { 0 };
            assert!(m.due(k * 1_024) && !m.due(k * 1_024 - 1));
            worth = m.look(k * 1_024, now);
        }
        (worth, now)
    }

    /// Steps in a millisecond.
    const MS: u64 = 26_000;

    #[test]
    fn a_core_of_its_own_is_kept() {
        let mut g = Gain::new(26);
        for k in 0..1_000 {
            // now light work, now heavy: each is worth what it took
            let (worth, took) = run(5, if k % 2 == 0 { 10_000 } else { 90_000 }, 0, 0);
            assert_eq!(worth, took);
            g.worth(worth);
            g.waited(took * 4 / 5);
            assert_eq!(g.lost(0), None);
        }
    }

    #[test]
    fn a_core_shared_with_others_sends_it_home() {
        let mut g = Gain::new(26);
        // work of 50 us a look, three quarters of the time another thread's turns of 15 ms, all waited for
        let mut turn = |step| {
            (0..1_000).find_map(|_| {
                let (worth, took) = run(100, 50_000, 100, 15_000_000);
                assert!(worth < took / 3, "{worth} of {took}");
                g.worth(worth);
                g.waited(took);
                g.lost(step)
            })
        };
        // 100 ms lost: three seconds at home, and as much again to lose after them
        let mut step = 0;
        for _ in 0..2 {
            let home = turn(step).expect("it comes home");
            assert!((3_000..3_600).contains(&(home / MS)), "{home}");
            step += home;
        }
    }

    /// Ten minutes on a host that is full for good: the split loses half of any time it is out.
    #[test]
    fn a_host_with_all_cores_busy_brings_it_home() {
        let (mut g, mut step, mut lost, mut out) = (Gain::new(26), 0, 0u64, 0u64);
        while step < 600_000 * MS {
            step += MS;
            out += 1;
            g.waited(500_000);
            lost += 500_000;
            if let Some(home) = g.lost(step) {
                step += home;
            }
        }
        let part = lost as f64 / (step / MS * 1_000_000) as f64;
        assert!(part < 0.034 && out > 10_000, "{part} of the time lost, out {out} ms");
    }

    /// The seconds of the 6230's day as a page with cores to spare had them, from its ringing on to its call: what the
    /// second node's work was worth and what was waited for it, in milliseconds. In the call's first two it makes its
    /// blocks, and loses 300 ms more than it gains \[I: counted in the 6230's scenes\].
    #[test]
    fn a_pause_for_making_blocks_keeps_it_out() {
        let (mut g, mut step) = (Gain::new(26), 0);
        let day = [
            (162, 182),
            (291, 29),
            (281, 24),
            (282, 15),
            (268, 8),
            (254, 16),
            (276, 17),
            (277, 23),
        ];
        let call = [
            (424, 420),
            (505, 730),
            (409, 312),
            (386, 231),
            (354, 126),
            (362, 153),
            (360, 123),
        ];
        for (at, (worth, waited)) in day.into_iter().chain(call).enumerate() {
            for ms in 0..1_000 {
                step += MS;
                g.worth(worth * 1_000);
                g.waited(waited * 1_000);
                assert_eq!(g.lost(step), None, "second {at}, {ms} ms");
            }
        }
    }

    /// Bursts of 40 ms, 100 ms apart, are never a stretch of 150 ms; work with pauses of 5 ms is one, and stays one over
    /// the time it was elsewhere.
    #[test]
    fn a_stretch_goes_on_over_short_pauses_alone() {
        let longest = |on: u64, off: u64| {
            let mut s = Stretch::default();
            let looks = (0..4_000).filter_map(|k| s.look(k * MS / 2, k % (2 * (on + off)) < 2 * on, 10 * MS));
            looks.max().unwrap_or(0) / MS
        };
        assert_eq!([longest(40, 60), longest(40, 5)], [39, 1_999]);
        let mut s = Stretch::default();
        assert_eq!(s.look(MS, true, 10 * MS), Some(0));
        s.worked(500 * MS);
        assert_eq!(s.look(505 * MS, false, 10 * MS), None);
        assert_eq!(s.look(510 * MS, true, 10 * MS), Some(509 * MS));
        assert_eq!(s.look(521 * MS, true, 10 * MS), Some(0));
    }

    /// Half an instruction a step is little to do however long it goes on; more is much from the end of the second part that
    /// has it to the end of the first that has not, and what was done elsewhere counts.
    #[test]
    fn a_core_with_little_to_do_is_not_loaded() {
        let mut l = Load::default();
        l.begins(1_000, 70);
        let mut done = 70;
        let mut seen = Vec::new();
        for (steps, a_step) in [(1_000, 1), (1_000, 4), (1_000, 1)] {
            for _ in 0..steps / 10 {
                done += 10 * a_step / 2;
                seen.push(l.look(1_000 + 10 * (seen.len() as u64 + 1), done, 350));
            }
        }
        // the parts of 350 steps: two of little, one half and half, and so on
        let much: Vec<usize> = (1..seen.len())
            .filter(|&k| seen[k] != seen[k - 1])
            .map(|k| k + 1)
            .collect();
        assert!(!seen[0]);
        assert_eq!(much, [175, 245]);
        assert!(!l.look(9_000, done + 9_000, 350), "one part alone");
        assert!(l.look(18_000, done + 21_000, 350), "away for a while, at work");
        assert!(!l.look(18_350, done + 21_100, 350));
        l.begins(18_400, done + 21_900);
        assert!(
            !l.look(18_410, done + 21_990, 350),
            "work begins with nothing known of it"
        );
    }

    /// A minute of work whose every microsecond takes `takes` nanoseconds, by the second of it and whether the second node
    /// is out, a third more or less from one picture to the next: the times it came home, and the part of the minute it was
    /// out, in thousandths.
    fn minute(takes: impl Fn(u64, bool) -> u64) -> (u64, u64) {
        let (mut c, mut ns, mut out) = (Cost::new(SLICE), 0, false);
        let (mut away, mut part, mut seed) = (0, 1000, 7u64);
        for k in 0..240_000u64 {
            let us = 500_000 + k * 250;
            if us.is_multiple_of(66_500) {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                part = 700 + (seed >> 33) % 601;
            }
            if c.due(us, out) && c.look(us, ns, out) {
                out = false;
            } else {
                out |= c.may(us);
            }
            away += u64::from(out);
            ns += 250 * takes(k / 4_000, out) * part / 1000;
        }
        (c.shown.0, away / 240)
    }

    /// Work that takes less with the second node out, as much, or a tenth more keeps it there, and so does work that takes
    /// more and less as it goes on, and a first second out there whose code is made.
    #[test]
    fn a_second_node_that_is_not_clearly_dearer_stays_out() {
        for (home, out) in [(1290, 1086), (1000, 1000), (1000, 1100)] {
            assert_eq!(minute(|_, is| if is { out } else { home }), (0, 990), "{home} {out}");
        }
        assert_eq!(minute(|s, _| 1000 + 100 * (s % 3)), (0, 990));
        assert_eq!(minute(|s, is| if s == 1 && is { 1450 } else { 1000 }), (0, 990));
    }

    /// Work that takes half as much again with it out sends it home after two seconds, for three, then for six and so on.
    /// Where the work grew heavier for both, it goes out again and stays.
    #[test]
    fn a_dearer_second_node_comes_home() {
        let (homes, away) = minute(|_, is| if is { 1400 } else { 1000 });
        assert!(homes == 3 && (55..95).contains(&away), "{homes} time(s), out {away}");
        let (homes, away) = minute(|_, is| if is { 1600 } else { 1000 });
        assert!(homes == 3 && (25..60).contains(&away), "{homes} time(s), out {away}");
        let (homes, away) = minute(|s, _| if s < 2 { 1000 } else { 2000 });
        assert!(homes == 1 && away > 780, "{homes} time(s), out {away}");
    }

    /// Other work is seen anew, and a rest goes on over it. With no slices the second node may be out at once.
    #[test]
    fn what_work_costs_ends_with_it() {
        let mut c = Cost::new(SLICE);
        let mut home = None;
        let mut out = false;
        for us in (0..3_000_000).step_by(250) {
            out |= c.may(us);
            if c.due(us, out) && c.look(us, us * if out { 1300 } else { 1000 }, out) {
                home = Some(us);
                break;
            }
        }
        let home = home.expect("it comes home");
        assert!((1_800_000..1_900_000).contains(&home), "{home}");
        c.ends();
        assert!(c.due(home, false) && !c.may(home + 11_900_000), "{c:?}");
        assert!(!c.may(home + 12_100_000), "nothing known of the new work: {c:?}");
        for k in 0..4 {
            assert!(!c.look(home + 12_100_000 + k * SLICE, 0, false));
        }
        assert!(c.may(home + 12_800_000), "{c:?}");
        assert!(Cost::new(0).may(0) && !Cost::new(0).due(5_000_000, true));
    }

    /// The program halted in the midst of one wait, for 0.75 s and for ten: it stays out, whether the split had saved
    /// something before or not.
    #[test]
    fn a_halt_in_one_wait_keeps_it_out() {
        for halt in [750_000_000, 10_000_000_000] {
            for saved in [0, 1_000_000_000] {
                let mut g = Gain::new(26);
                g.worth(saved);
                g.waited(halt);
                assert_eq!(g.lost(0), None, "{halt} ns, {saved} ns saved before");
            }
        }
    }

    /// Long waits one after another are the host's: the sixth from a full account brings it home, for six seconds.
    #[test]
    fn long_waits_one_after_another_bring_it_home() {
        let mut g = Gain::new(26);
        g.worth(1_000_000_000);
        let home = (1..=10).find_map(|n| {
            g.waited(200_000_000);
            g.lost(0).map(|steps| (n, steps / MS))
        });
        assert_eq!(home, Some((6, 6_000)));
    }
}
