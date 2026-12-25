// SPDX-License-Identifier: MPL-2.0

//! The `Pacer` contract: keeping guest time from running ahead of the wall clock. It is the loop's only wall-clock
//! coupling, and the frontend's (the session reads no clock).
//!
//! A pacer is a pure state machine over two numbers the frontend gives it after each slice of guest time: the
//! guest tick the machine stands at and the wall clock in microseconds. It answers how long to sleep; the frontend
//! sleeps (a native thread blocks, [`crate::clock::Sleep`]; the web worker awaits a `setTimeout`). So one contract
//! serves the CLI's host links, the native session thread and the web worker.
//!
//! Three rules:
//!
//! | Rule | Sleeps when guest time is ahead by more than | Re-anchors when behind by more than |
//! |---|---|---|
//! | [`PaceRule::LINK`] | 4 ms (under a scheduler tick, so the phone never waits on a poll) | 50 ms (a busy host must not make a tool's answer late in the phone's time) |
//! | [`PaceRule::PEER`] | 4 ms | never: the far side is another machine, and the two keep step |
//! | [`PaceRule::WINDOW`] | 2 ms | 250 ms (a dialog, a pause, a slow host: start over rather than race) |
//!
//! A debt ([`Pacer::set_debt`]: the window's, its sound queue's length) moves the window's re-anchoring out to the
//! debt: a phone behind by less runs on without sleeping until guest time is back on the anchor's line, so a busy
//! stretch's lag is paid back rather than given up, and the sound queue it drained fills back to its usual level, never
//! past it (guest time never passes the line by more than the slack). What the queue has no room for is given up
//! ([`Pacer::give_up`]).
//!
//! Each sleeps the whole lead off (`guest − wall`). The speed (guest time over wall time, in percent) is measured
//! over periods of at least one second of wall time (the window's status line). While a host-link client is connected
//! the frontend runs slices of at most [`LINK_BUDGET_US`] of guest time, so it is never more than the rule's slack plus
//! one slice ahead.

/// A slice of guest time while a host-link client is connected: 1 ms, the link pump's period.
pub const LINK_BUDGET_US: u64 = 1_000;

/// When a pacer sleeps and when it starts over.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PaceRule {
    /// Guest time may run this far ahead of the wall before the pacer sleeps, microseconds.
    pub slack_us: u64,
    /// Guest time this far behind the wall re-anchors the pacer instead of racing to catch up; `None`: never.
    pub lag_us: Option<u64>,
}

impl PaceRule {
    /// A PC tool's rule: 4 ms of slack, re-anchoring 50 ms behind. Catching up runs guest time faster than the wall, and a
    /// tool that answers in 40 ms of wall is then late by the phone's clock, which sends its frame again.
    pub const LINK: PaceRule = PaceRule {
        slack_us: 4_000,
        lag_us: Some(50_000),
    };
    /// Another emulated phone's rule: 4 ms of slack, no re-anchoring.
    pub const PEER: PaceRule = PaceRule {
        slack_us: 4_000,
        lag_us: None,
    };
    /// The window's rule: 2 ms of slack, re-anchoring 250 ms behind.
    pub const WINDOW: PaceRule = PaceRule {
        slack_us: 2_000,
        lag_us: Some(250_000),
    };
}

/// A pacer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pacer {
    rule: PaceRule,
    hz: u64,
    on: bool,
    tick0: u64,
    wall0: u64,
    meas: Option<(u64, u64)>,
    speed_pct: Option<u32>,
    sleeps: u64,
    slept_us: u64,
    reanchors: u64,
    debt_us: u64,
}

impl Pacer {
    /// A pacer by `rule` for a machine whose guest ticks run at `hz` per second; not pacing until anchored.
    #[must_use]
    pub fn new(rule: PaceRule, hz: u64) -> Pacer {
        Pacer {
            rule,
            hz: hz.max(1),
            on: false,
            tick0: 0,
            wall0: 0,
            meas: None,
            speed_pct: None,
            sleeps: 0,
            slept_us: 0,
            reanchors: 0,
            debt_us: 0,
        }
    }

    /// Guest time up to `us` behind is a debt paid back, not a lag given up: the rule's re-anchoring waits until it is
    /// further behind than the larger of the two (the window's: its sound queue's length, so paying a debt back never
    /// adds latency the person did not choose; 0, the rule as it is).
    pub fn set_debt(&mut self, us: u64) {
        self.debt_us = us;
    }

    /// Guest time at tick `tick` is no more than `most_us` behind wall time `wall_us` from here on: a lag beyond it is
    /// given up at once, however it came about (the window's while a sound plays: what its ring has room for); a
    /// smaller one stays. Not among the [`Pacer::reanchors`]: a phone below real time gives a little up after every
    /// slice.
    pub fn give_up(&mut self, tick: u64, wall_us: u64, most_us: u64) {
        let lag = self
            .lag_us(tick, wall_us)
            .and_then(|lag| u64::try_from(lag).ok())
            .unwrap_or(0);
        if lag > most_us {
            self.wall0 = self.wall0.saturating_add(lag - most_us);
        }
    }

    /// Guest time follows the wall from here: guest tick `tick` is wall time `wall_us` (a host link's at a new client;
    /// the window's `anchor`).
    pub fn anchor(&mut self, tick: u64, wall_us: u64) {
        self.on = true;
        self.tick0 = tick;
        self.wall0 = wall_us;
    }

    /// Guest time runs free again (the client went; the window was unpaced).
    pub fn stop(&mut self) {
        self.on = false;
    }

    /// Whether guest time follows the wall.
    #[must_use]
    pub const fn pacing(&self) -> bool {
        self.on
    }

    /// Guest microseconds from `a` to `b` ticks.
    fn us(&self, a: u64, b: u64) -> u64 {
        let d = u128::from(b.saturating_sub(a)) * 1_000_000 / u128::from(self.hz);
        u64::try_from(d).unwrap_or(u64::MAX)
    }

    /// Where guest tick `tick` stands against wall time `wall_us`: the sleep that keeps guest time from running ahead
    /// (counted), or `None`; re-anchors when the rule says it is too far behind. Measures the speed as it goes.
    pub fn pace(&mut self, tick: u64, wall_us: u64) -> Option<u64> {
        match self.meas {
            None => self.meas = Some((wall_us, tick)),
            Some((w, t)) if wall_us >= w.saturating_add(1_000_000) => {
                let guest = self.us(t, tick);
                self.speed_pct = u32::try_from(u128::from(guest) * 100 / u128::from(wall_us - w)).ok();
                self.meas = Some((wall_us, tick));
            }
            Some(_) => {}
        }
        if !self.on {
            return None;
        }
        let guest = self.us(self.tick0, tick);
        let wall = wall_us.saturating_sub(self.wall0);
        if guest > wall.saturating_add(self.rule.slack_us) {
            let d = guest - wall;
            self.sleeps += 1;
            self.slept_us = self.slept_us.saturating_add(d);
            return Some(d);
        }
        if let Some(lag) = self.rule.lag_us
            && wall > guest.saturating_add(lag.max(self.debt_us))
        {
            self.anchor(tick, wall_us);
            self.reanchors += 1;
        }
        None
    }

    /// How far guest tick `tick` stands behind wall time `wall_us` since the anchor, microseconds (negative: ahead);
    /// `None` while not pacing. What a frame shown at `wall_us` is late by against its due time.
    #[must_use]
    pub fn lag_us(&self, tick: u64, wall_us: u64) -> Option<i64> {
        if !self.on {
            return None;
        }
        let guest = i64::try_from(self.us(self.tick0, tick)).unwrap_or(i64::MAX);
        let wall = i64::try_from(wall_us.saturating_sub(self.wall0)).unwrap_or(i64::MAX);
        Some(wall.saturating_sub(guest))
    }

    /// The times the window's rule re-anchored, too far behind, so far.
    #[must_use]
    pub const fn reanchors(&self) -> u64 {
        self.reanchors
    }

    /// The sleeps asked for so far and their total, microseconds.
    #[must_use]
    pub const fn sleeps(&self) -> (u64, u64) {
        (self.sleeps, self.slept_us)
    }

    /// Guest time over wall time in percent, over the last period of at least a second; `None` before the first.
    #[must_use]
    pub const fn speed_pct(&self) -> Option<u32> {
        self.speed_pct
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ: u64 = 1_000_000; // a tick a microsecond

    /// A host link's pacing: 20 ms of guest time ahead of the wall is slept off; caught up, no sleep.
    #[test]
    fn the_link_rule_sleeps_the_lead_off() {
        let mut p = Pacer::new(PaceRule::LINK, HZ);
        assert_eq!(p.pace(20_000, 0), None, "not pacing before a client");
        p.anchor(0, 1_000);
        assert_eq!(p.pace(20_000, 1_000), Some(20_000));
        assert_eq!(p.sleeps(), (1, 20_000));
        assert_eq!(p.pace(20_000, 21_000), None, "caught up");
        assert_eq!(p.pace(24_000, 21_000), None, "4 ms ahead is inside the slack");
        assert_eq!(p.pace(24_001, 21_000), Some(4_001));
        // 50 ms behind is inside the lag: made up
        assert_eq!(p.pace(30_000, 81_000), None);
        assert_eq!(p.pace(80_000, 81_000), None);
        // a stall of the host's: guest time goes on from here at the wall's pace, so a tool's answer is never late by the
        // phone's clock because of it
        assert_eq!(p.pace(90_000, 5_000_000), None);
        assert_eq!(
            p.pace(100_000, 5_000_000),
            Some(10_000),
            "anchored at the stall's end: no race"
        );
        p.stop();
        assert_eq!(p.pace(99_000_000, 5_000_000), None);
        assert_eq!(p.sleeps().0, 3);
        // another phone's link makes up everything: the two keep step
        let mut peer = Pacer::new(PaceRule::PEER, HZ);
        peer.anchor(0, 0);
        assert_eq!(peer.pace(30_000, 5_000_000), None);
        assert_eq!(peer.pace(5_000_000, 5_000_000), None, "the anchor stayed");
    }

    #[test]
    fn the_window_rule_reanchors_rather_than_race() {
        let mut p = Pacer::new(PaceRule::WINDOW, HZ);
        p.anchor(0, 0);
        assert_eq!(p.pace(2_000, 0), None, "2 ms is inside the slack");
        assert_eq!(p.pace(2_001, 0), Some(2_001));
        // a dialog held the machine for a second: 1 s behind, start over
        assert_eq!(p.pace(10_000, 1_010_000), None);
        assert_eq!(p.pace(13_000, 1_010_000), Some(3_000), "anchored at the stall's end");
    }

    /// The lag a frame is late by, and the re-anchors counted.
    #[test]
    fn the_lag_is_wall_less_guest_since_the_anchor_and_the_reanchors_count() {
        let mut p = Pacer::new(PaceRule::WINDOW, HZ);
        assert_eq!(p.lag_us(0, 0), None, "not pacing");
        p.anchor(1_000, 10_000);
        assert_eq!(p.lag_us(1_000, 10_000), Some(0));
        assert_eq!(
            p.lag_us(41_000, 90_000),
            Some(40_000),
            "80 ms of wall, 40 of guest: 40 ms behind"
        );
        assert_eq!(p.lag_us(51_000, 50_000), Some(-10_000), "ahead");
        assert_eq!(p.reanchors(), 0);
        assert_eq!(p.pace(2_000, 1_000_000), None, "a second behind: anchored again");
        assert_eq!(p.reanchors(), 1);
        assert_eq!(p.lag_us(2_000, 1_000_000), Some(0));
    }

    /// A lag beyond what is left to it is given up at once; one within it stays and is made up.
    #[test]
    fn a_lag_beyond_the_most_is_given_up_and_a_smaller_one_stays() {
        let mut p = Pacer::new(PaceRule::WINDOW, HZ);
        p.give_up(0, 1_000_000, 0);
        assert_eq!((p.lag_us(0, 0), p.reanchors()), (None, 0), "not pacing");
        p.anchor(0, 0);
        p.give_up(100_000, 200_000, 100_000);
        assert_eq!(
            (p.lag_us(100_000, 200_000), p.reanchors()),
            (Some(100_000), 0),
            "as it was"
        );
        p.give_up(100_000, 200_000, 30_000);
        assert_eq!((p.lag_us(100_000, 200_000), p.reanchors()), (Some(30_000), 0));
        assert_eq!(p.pace(120_000, 200_000), None, "the rest is made up without a sleep");
        assert_eq!(p.pace(134_000, 200_000), Some(4_000), "then the lead is slept");
        p.give_up(134_000, 200_000, 0);
        assert_eq!((p.lag_us(134_000, 200_000), p.reanchors()), (Some(-4_000), 0), "ahead");
    }

    #[test]
    fn the_speed_is_measured_over_a_second_or_more() {
        let mut p = Pacer::new(PaceRule::WINDOW, 26_000_000);
        assert_eq!(p.pace(0, 0), None);
        assert_eq!(p.speed_pct(), None);
        let _ = p.pace(13_000_000, 999_999);
        assert_eq!(p.speed_pct(), None, "under a second");
        let _ = p.pace(13_000_000, 1_000_000);
        assert_eq!(p.speed_pct(), Some(50), "half a second of guest in a second of wall");
    }

    /// A phone whose slices take `wall` microseconds each and give `guest` of guest time, paced as a frontend paces it
    /// (sleeping what the pacer asks): its guest and wall time after `n` slices, the sound queue's level at its worst
    /// (the usual level `queue` plus guest less wall since the anchor) and whether it slept while behind.
    fn paced(p: &mut Pacer, (guest, wall): (u64, u64), n: u32, at: &mut (u64, u64), queue: u64) -> (u64, bool) {
        let mut most = 0;
        let mut slept_behind = false;
        for _ in 0..n {
            at.0 += guest;
            at.1 += wall;
            let behind = at.1 > at.0;
            if let Some(d) = p.pace(at.0, at.1) {
                slept_behind |= behind;
                at.1 += d;
            }
            most = most.max((queue + at.0).saturating_sub(at.1));
        }
        (most, slept_behind)
    }

    /// The window's debt (its sound queue's length): a busy stretch's lag is paid back at full speed without a sleep,
    /// and the queue it drained fills back to its usual level, never past it by more than the slack; a lag past the
    /// debt is given up as without one.
    #[test]
    fn a_debt_is_paid_back_without_a_sleep_and_never_fills_the_queue_past_its_level() {
        const QUEUE: u64 = 1_500_000;
        let mut p = Pacer::new(PaceRule::WINDOW, HZ);
        p.set_debt(QUEUE);
        p.anchor(0, 0);
        let mut at = (0, 0);
        // a photo's second: each 4 ms slice takes 8 ms of wall, 500 ms behind by its end
        let (most, slept) = paced(&mut p, (4_000, 8_000), 125, &mut at, QUEUE);
        assert_eq!(
            (at.1 - at.0, p.reanchors(), slept),
            (500_000, 0, false),
            "behind, kept as a debt"
        );
        assert!(most <= QUEUE, "the queue drains, never fills: {most}");
        // the viewfinder after it: 4 ms slices in 2.8 ms of wall pay the debt back, then the pacer sleeps the lead
        let (most, slept) = paced(&mut p, (4_000, 2_800), 1_000, &mut at, QUEUE);
        assert!(!slept, "no sleep while behind");
        assert!(at.0 + 2_000 >= at.1, "the debt paid back: {at:?}");
        assert!(
            most <= QUEUE + PaceRule::WINDOW.slack_us,
            "the queue back at its level, never past it by more than the slack: {most}"
        );
        assert!(p.sleeps().0 > 0, "then on the line, the lead slept");
        assert_eq!(p.reanchors(), 0);
        // a dialog held it two seconds: past the debt, given up
        assert_eq!(p.pace(at.0, at.1 + 2_000_000), None);
        assert_eq!(p.reanchors(), 1);
        // without a debt (the queue off) the rule is as it was: 300 ms behind is given up
        let mut q = Pacer::new(PaceRule::WINDOW, HZ);
        q.anchor(0, 0);
        assert_eq!(q.pace(0, 300_000), None);
        assert_eq!(q.reanchors(), 1);
        // with it, the same 300 ms is a debt
        let mut d = Pacer::new(PaceRule::WINDOW, HZ);
        d.set_debt(QUEUE);
        d.anchor(0, 0);
        assert_eq!(d.pace(0, 300_000), None);
        assert_eq!((d.reanchors(), d.lag_us(0, 300_000)), (0, Some(300_000)));
    }
}
