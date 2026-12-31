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
/// The least slices at home before the second node first goes out.
const FEWEST: u32 = 3;
/// The rounds of a trial, and those after which a clear difference is enough, and one by far.
const ROUNDS: u64 = 6;
const SOON: u64 = 3;
const FIRST: u64 = 2;
/// What the work has to save with the second node out for that to stay so: one part of its time in 25.
const WORTH: (u64, u64) = (25, 24);
/// A clear difference, and what is dearer by far.
const CLEAR: (u64, u64) = (10, 9);
const FAR_DEARER: (u64, u64) = (3, 2);
/// The slices of a window once the second node stays out, and what is dearer there in two of them, one after the other.
const WINDOW: u32 = 4;
const DEARER: (u64, u64) = (5, 4);
/// How long the second node stays home where it was, in slices, whatever work comes: at first, twice as long each time it
/// soon is again, and at most.
const RESTS: u64 = 60;
const RESTS_MOST: u64 = 240;

/// Whether `there` is as much more than `home` as `much` is than `little`.
const fn dearer(home: u64, there: u64, (much, little): (u64, u64)) -> bool {
    home != 0 && there * little >= home * much
}

/// Slices of the same work with the second node out and at home by turns. What a film's slices take differs by half from
/// one to the next, far more than what a second node saves. So each round has four of them, home, out, out and home:
/// what grows or falls over it, or changes with every second slice, meets both alike. The dearest slice of either side
/// does not count: the host may have stood still in it, as while its window was out of sight.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Trial {
    /// The slices behind it. The first one is out and does not count: what the second node meets for the first time costs
    /// it once.
    n: u64,
    /// What the others took at home and out there, in nanoseconds for a microsecond of the phone's.
    took: [u64; 2],
    /// The dearest of either.
    most: [u64; 2],
    /// Whether the second node stays out, once that is known.
    pays: Option<bool>,
}

impl Trial {
    /// One more round and all that follow, after the second node has been out for long.
    const AGAIN: Trial = Trial {
        n: 1,
        took: [0; 2],
        most: [0; 2],
        pays: None,
    };

    /// Whether the second node is out in the next slice.
    const fn out(&self) -> bool {
        self.n == 0 || self.n % 4 >= 2
    }

    /// The next slice took `ns`.
    fn takes(&mut self, ns: u64) {
        if self.n != 0 {
            let at = usize::from(self.out());
            (self.took[at], self.most[at]) = (self.took[at] + ns, self.most[at].max(ns));
        }
        self.n += 1;
        let rounds = self.n / 4;
        if rounds < FIRST || self.n % 4 != 1 {
            return;
        }
        let [home, there] = self.sums();
        let saves = |(much, little): (u64, u64)| there * much <= home * little;
        self.pays = if dearer(home, there, FAR_DEARER) || rounds >= SOON && dearer(home, there, CLEAR) {
            Some(false)
        } else if rounds >= SOON && saves(CLEAR) {
            Some(true)
        } else {
            (rounds >= ROUNDS).then(|| saves(WORTH))
        };
    }

    /// What the slices that count took at home and out there.
    const fn sums(&self) -> [u64; 2] {
        [self.took[0] - self.most[0], self.took[1] - self.most[1]]
    }

    /// What one of them took.
    fn each(&self) -> [u64; 2] {
        self.sums().map(|t| t / (self.n / 4 * 2).saturating_sub(1).max(1))
    }
}

/// Whether the second node saves time with work that goes on, by the clock. The account ([`Gain`]) has to guess what the
/// second node's work would take on the machine's thread. Here the time the phone's own takes is measured with the second
/// node out and at home, by turns. It stays out only where that saves something worth it, else it is home until the work
/// ends, and for a time beyond that. Where the work gets clearly dearer later on, the two are held against each other
/// again: it may be the work, or a computer that has other things to do.
#[derive(Clone, Debug)]
pub struct Cost {
    /// A slice's length in microseconds of the phone's time; 0 where nothing is looked at.
    slice: u64,
    /// The slice under way: the phone's time in microseconds and the host's in nanoseconds it began at, and whether the
    /// second node was out.
    from: Option<(u64, u64, bool)>,
    /// The slices at home before the trial.
    seen: u32,
    trial: Trial,
    /// What the slices of the window under way took, and how many they are; whether the window before that was dearer.
    window: (u64, u32),
    dear: bool,
    /// When the second node first went out, and until when it stays home; how long it does the next time, in slices.
    went: u64,
    until: u64,
    rests: u64,
    /// The times it was sent home for good, and what a microsecond last took at home and out there.
    pub shown: (u64, [u64; 2]),
}

impl Cost {
    /// Nothing seen yet, in slices of `slice` microseconds; without any where that is 0: the second node is out.
    #[must_use]
    pub const fn new(slice: u64) -> Cost {
        Cost {
            slice,
            from: None,
            seen: 0,
            trial: Trial {
                n: 0,
                took: [0; 2],
                most: [0; 2],
                pays: None,
            },
            window: (0, 0),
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
        (self.from, self.seen, self.trial) = (was.from, was.seen, was.trial);
        (self.window, self.dear) = (was.window, was.dear);
    }

    /// What the work takes at home is seen anew, though it goes on.
    pub const fn anew(&mut self) {
        (self.from, self.seen) = (None, 0);
    }

    /// Whether the second node may go out at `us`, the phone's time in microseconds.
    #[must_use]
    pub const fn may(&self, us: u64) -> bool {
        self.slice == 0
            || match self.trial.pays {
                Some(pays) => pays,
                None if self.trial.n == 0 => self.seen >= FEWEST && us >= self.until,
                None => self.trial.out(),
            }
    }

    /// Whether anything is looked at.
    #[must_use]
    pub const fn looks(&self) -> bool {
        self.slice != 0
    }

    /// Whether the second node has been out with this work.
    #[must_use]
    pub const fn tried(&self) -> bool {
        self.trial.n != 0
    }

    /// Whether the clock is needed at `us`, with the second node `out` or not.
    #[must_use]
    pub const fn due(&self, us: u64, out: bool) -> bool {
        self.slice != 0
            && !matches!(self.trial.pays, Some(false))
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
            if out && self.trial.n == 0 {
                self.went = us;
            }
            return false;
        };
        let took = ns.saturating_sub(at) / (us - from);
        if self.trial.pays.is_some() {
            return out && self.dears(took);
        }
        if self.trial.n == 0 && !out {
            self.seen += 1;
            return false;
        }
        if out == self.trial.out() {
            self.trial.takes(took);
        }
        if self.trial.pays.is_some() {
            self.shown.1 = self.trial.each();
        }
        if self.trial.pays == Some(false) {
            // it paid for longer than it was home: the next time counts as the first
            let long = us - self.went > 2 * self.rests * self.slice;
            let rests = if long { RESTS } else { self.rests };
            (self.until, self.rests) = (us + rests * self.slice, (2 * rests).min(RESTS_MOST));
            self.shown.0 += 1;
        }
        out && !self.may(us)
    }

    /// One more slice out there took `ns`, after the trial. Whether another trial is due.
    fn dears(&mut self, ns: u64) -> bool {
        self.window = (self.window.0 + ns, self.window.1 + 1);
        if self.window.1 < WINDOW {
            return false;
        }
        let there = core::mem::take(&mut self.window).0 / u64::from(WINDOW);
        let [home, _] = self.trial.each();
        self.shown.1 = [home, there];
        let twice = core::mem::replace(&mut self.dear, dearer(home, there, DEARER)) && self.dear;
        if twice || dearer(home, there, FAR_DEARER) {
            (self.trial, self.dear) = (Trial::AGAIN, false);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{Cost, Gain, Load, Meter, ROUNDS, SLICE, Stretch, Trial};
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
    /// is out, a third more or less from one picture to the next: the times it was sent home, and the part of the minute it
    /// was out, in thousandths.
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

    /// Work that takes a seventh less with the second node out keeps it there, also where it grows twice as heavy or takes
    /// more and less as it goes on, and with a first moment out there whose code is made.
    #[test]
    fn a_second_node_that_saves_stays_out() {
        let less = |n: u64, is: bool| if is { n * 6 / 7 } else { n };
        for (name, (homes, away)) in [
            ("even", minute(|_, is| less(1290, is))),
            ("heavier", minute(|s, is| less(if s < 20 { 1000 } else { 2000 }, is))),
            ("up and down", minute(|s, is| less(1000 + 100 * (s % 3), is))),
            (
                "code made",
                minute(|s, is| if s == 0 && is { 4000 } else { less(1000, is) }),
            ),
        ] {
            assert!(homes == 0 && away > 900, "{name}: {homes} time(s), out {away}");
        }
    }

    /// Work that takes as much with it out, or hardly less, or more sends it home once, for as long as the work goes on:
    /// after five seconds at most, and the sooner the dearer it is.
    #[test]
    fn a_second_node_that_saves_nothing_comes_home_once() {
        for (out, most) in [(1000, 60), (985, 60), (1100, 60), (1250, 40), (1700, 30)] {
            let (homes, away) = minute(|_, is| if is { out } else { 1000 });
            assert!(homes == 1 && away <= most, "{out}: {homes} time(s), out {away}");
        }
    }

    /// Where the computer has other things to do after half a minute, and the second node's core is no longer its own, it
    /// comes home within some seconds.
    #[test]
    fn a_second_node_that_no_longer_saves_comes_home() {
        let (homes, away) = minute(|s, is| match (s < 30, is) {
            (true, true) => 850,
            (false, true) => 1500,
            _ => 1000,
        });
        assert!(homes == 1 && (440..560).contains(&away), "{homes} time(s), out {away}");
    }

    /// Slices that take half as much again every other time, or more from one to the next, say nothing of the second node.
    #[test]
    fn a_trial_meets_what_changes_with_the_work_alike() {
        for (name, takes) in [
            ("every other", (|n| 1000 + n % 2 * 500) as fn(u64) -> u64),
            ("ever more", |n| 1000 + n * 40),
        ] {
            for (saves, pays) in [(0, false), (2, false), (6, true)] {
                let mut t = Trial::default();
                while t.pays.is_none() {
                    let ns = takes(t.n);
                    t.takes(if t.out() { ns - ns * saves / 100 } else { ns });
                }
                assert_eq!((t.pays, t.n), (Some(pays), 25), "{name}, {saves} % saved: {t:?}");
            }
        }
    }

    /// The host stands still for 0.3 seconds or for five in any one slice of the trial: work that takes a twentieth more
    /// with the second node out comes home all the same, one that takes a seventh less stays, and what it takes at home is
    /// known as before.
    #[test]
    fn a_host_that_stood_still_once_decides_nothing() {
        for stood in [300_000_000, 5_000_000_000] {
            for at in 0..=4 * ROUNDS {
                for (there, pays) in [(1150, false), (1050, false), (1000, false), (850, true)] {
                    let mut t = Trial::default();
                    while t.pays.is_none() {
                        let ns = if t.out() { there } else { 1000 };
                        t.takes(ns + if t.n == at { stood / SLICE } else { 0 });
                    }
                    assert_eq!(
                        (t.pays, t.each()),
                        (Some(pays), [1000, there]),
                        "{stood} ns in slice {at}: {t:?}"
                    );
                }
            }
        }
    }

    /// Other work is seen anew, and a rest goes on over it. With no slices the second node may be out at once.
    #[test]
    fn what_work_costs_ends_with_it() {
        let mut c = Cost::new(SLICE);
        let mut home = None;
        let (mut out, mut ns) = (false, 0);
        for us in (0..9_000_000).step_by(250) {
            if c.due(us, out) && c.look(us, ns, out) {
                out = false;
            } else {
                out |= c.may(us);
            }
            if c.shown.0 != 0 {
                home = Some(us);
                break;
            }
            ns += 250 * if out { 1300 } else { 1000 };
        }
        let home = home.expect("it comes home");
        assert!((3_200_000..3_300_000).contains(&home), "{home}");
        assert!(c.tried() && !c.due(home + 60_000_000, false) && !c.may(home + 60_000_000));
        c.ends();
        assert!(!c.tried() && c.due(home, false) && !c.may(home + 11_900_000), "{c:?}");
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
