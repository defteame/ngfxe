// SPDX-License-Identifier: MPL-2.0

//! The horizon (`docs/architecture/machine.md#the-fast-variants`): item 17's cadences, the top-of-step points, the
//! folds and the budget as one list. The plain batch (item 19's `plain_until`) and the sleep skip (item 21) stop at it.
//!
//! Each entry's **due step** is the count at the top of the step that must run as a general step for it:
//!
//! | Entry | Due step (from `s0`, the next step's count) |
//! |---|---|
//! | the network pump, 4,096 steps | `s0 \| 0xFFF` |
//! | the FBUS script, 256 steps | `s0 \| 0xFF` |
//! | the host links, 1 ms | `s0 + link_left − 1` |
//! | the scenario's poll, 262,144 steps | the next multiple − 1 |
//! | the next input | `at − 1` |
//! | the outputs and sound, 10 ms | `s0 + audio_left − 1` |
//! | the screenshots | `s0 + shot_left − 1` |
//! | a `--snapshot-at` point ahead | `at` |
//! | the rewind capture | its next due |
//! | a fold (an observed step) | its step |
//!
//! A countdown at or below zero, or an input at step 0, is due at once (due step 0). The sleep skip also stops for a
//! point behind `s0` whose event holds now, and the quiet window and the budget bound it. The interactive frame's
//! countdown is no entry: it is counted on its 1/60 s grid through every batch and skip ([`RunnerState::count_down`]
//! wraps it in phase, as the frame's reload did on its boundary), stopping and firing nothing while the phone is on;
//! the off branch's iterations still fire it, each a frame at most.

use ngfxe_emu_core::Visitor;

use crate::config::{Cadences, FBUS_SCRIPT_MASK, NETWORK_MASK, SCN_POLL, StepClock};

/// The `runner` section's version (2: the UPP node's part has no boot-ROM forced-return count).
pub const RUNNER_STATE_VERSION: u32 = 2;

/// The runner's countdowns and the key position: the head of the `runner` section, saved but for `link_left`. The
/// node's part follows ([`StepNode::visit_runner_part`]).
///
/// [`StepNode::visit_runner_part`]: ngfxe_emu_core::StepNode::visit_runner_part
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RunnerState {
    /// Steps to the next screenshot.
    pub shot_left: i64,
    /// The panel generation last shot.
    pub shot_gen: u64,
    /// Steps to the next interactive frame.
    pub win_left: i64,
    /// Steps to the next outputs tick and sound render.
    pub audio_left: i64,
    /// One past the step keys last ran at; the key position re-derives from it.
    pub keys_through: u64,
    /// Steps to the next host-link pump. Not saved: a restore re-plugs the host links and restarts it.
    pub link_left: i64,
    /// The interactive frame's period, steps (the clock's 1/60 s). Not saved: the period `win_left` wraps by.
    pub frame: i64,
}

impl RunnerState {
    /// The countdowns as a run starts them.
    #[must_use]
    pub fn new(clock: &StepClock, cad: &Cadences) -> RunnerState {
        RunnerState {
            shot_left: i64::try_from(cad.shot_every).unwrap_or(i64::MAX),
            shot_gen: 0,
            win_left: i64::try_from(clock.frame_steps()).unwrap_or(i64::MAX),
            audio_left: i64::try_from(clock.audio_step()).unwrap_or(i64::MAX),
            keys_through: 0,
            link_left: i64::try_from(clock.link_step()).unwrap_or(i64::MAX),
            frame: i64::try_from(clock.frame_steps()).unwrap_or(i64::MAX).max(1),
        }
    }

    /// Takes `n` steps off the interactive frame's countdown, kept on its grid: past a boundary it wraps to where the
    /// frame's reload at the boundary would have left it (the countdown is saved; nothing stops or fires for it).
    pub fn frame_down(&mut self, n: i64) {
        let left = self.win_left.saturating_sub(n);
        self.win_left = match left.rem_euclid(self.frame) {
            _ if left > 0 => left,
            0 => self.frame,
            r => r,
        };
    }

    /// The machine's part of the `runner` section, in its saved order.
    pub fn visit_head(&mut self, v: &mut dyn Visitor) {
        v.field("v");
        v.i64(&mut self.shot_left);
        v.field("r->shot_gen");
        v.u64(&mut self.shot_gen);
        v.field("v");
        v.i64(&mut self.win_left);
        v.field("v");
        v.i64(&mut self.audio_left);
        v.field("r->keys_through");
        v.u64(&mut self.keys_through);
    }

    /// Takes `n` steps off each countdown whose cadence is on (the sound's always), as a batch or a sleep skip does.
    pub fn count_down(&mut self, n: u64, cad: &Cadences) {
        let n = i64::try_from(n).unwrap_or(i64::MAX);
        self.audio_left = self.audio_left.saturating_sub(n);
        if cad.window {
            self.frame_down(n);
        }
        if cad.shots_on() {
            self.shot_left = self.shot_left.saturating_sub(n);
        }
        if cad.links {
            self.link_left = self.link_left.saturating_sub(n);
        }
    }
}

fn countdown_due(s0: u64, left: i64) -> u64 {
    match u64::try_from(left) {
        Ok(l) if l > 0 => s0.saturating_add(l - 1),
        _ => 0,
    }
}

/// A `--snapshot-at` point's handle.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct PointId(pub u16);

/// A `--snapshot-at` point: taken at the top of the first step at or after `at` whose event holds (a step point:
/// always).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Point {
    /// The step it is taken at or after.
    pub at: u64,
    /// The node's event it waits for ([`StepNode::event_now`]); `None` for a step point.
    ///
    /// [`StepNode::event_now`]: ngfxe_emu_core::StepNode::event_now
    pub event: Option<u16>,
    /// Taken (or history after a restore).
    pub done: bool,
}

/// The cap on `--snapshot-at` points.
pub const MAX_POINTS: usize = 16;

/// What the horizon reads at one moment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entries<'a> {
    pub(crate) rs: &'a RunnerState,
    pub(crate) cad: &'a Cadences,
    pub(crate) key_at: Option<u64>,
    pub(crate) points: &'a [Point],
    pub(crate) rewind_due: Option<u64>,
    pub(crate) fold: Option<u64>,
}

impl Entries<'_> {
    /// The least due step over the list, seen from `s0` (item 19's `plain_until`).
    pub(crate) fn horizon(&self, s0: u64) -> u64 {
        let mut u = s0 | NETWORK_MASK;
        if self.cad.fbus_script {
            u = u.min(s0 | FBUS_SCRIPT_MASK);
        }
        if self.cad.links {
            u = u.min(countdown_due(s0, self.rs.link_left));
        }
        if self.cad.scenario {
            u = u.min((s0 / SCN_POLL + 1) * SCN_POLL - 1);
        }
        if let Some(at) = self.key_at {
            u = u.min(at.saturating_sub(1));
        }
        u = u.min(countdown_due(s0, self.rs.audio_left));
        if self.cad.shots_on() {
            u = u.min(countdown_due(s0, self.rs.shot_left));
        }
        for p in self.points.iter().filter(|p| !p.done && p.at > s0) {
            u = u.min(p.at);
        }
        if let Some(d) = self.rewind_due {
            u = u.min(d);
        }
        if let Some(f) = self.fold {
            u = u.min(f);
        }
        u
    }

    /// The steps the list lets the sleep skip take from `s0`: up to the horizon, and none when a point already reached
    /// is due now (a step point, or an event point whose event holds).
    pub(crate) fn sleep_bound(&self, s0: u64, event_holds: impl Fn(u16) -> bool) -> u64 {
        let reached = self
            .points
            .iter()
            .any(|p| !p.done && p.at <= s0 && p.event.is_none_or(&event_holds));
        if reached {
            return 0;
        }
        self.horizon(s0).saturating_sub(s0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> StepClock {
        StepClock {
            ticks_per_step: 90,
            hz: 26_000,
        }
    }

    /// The interactive frame's countdown counted down by batches and skips of any length stays where the frame's reload
    /// on each boundary kept it a step at a time, so the saved `runner` section is the same.
    #[test]
    fn the_frame_countdown_keeps_its_grid_through_any_jump() {
        let cad = Cadences {
            window: true,
            ..Cadences::default()
        };
        let mut one = RunnerState::new(&clock(), &cad);
        let frame = one.frame;
        assert_eq!(frame, 433);
        let mut jumped = one;
        let mut stepped = 0;
        for n in [1, 5, 427, 1, 433, 434, 1_000, 3 * 433, 7, 432] {
            for _ in 0..n {
                one.win_left -= 1;
                if one.win_left <= 0 {
                    one.win_left = frame;
                }
            }
            jumped.count_down(n, &cad);
            stepped += n;
            assert_eq!(jumped.win_left, one.win_left, "after {stepped} steps");
        }
    }

    #[test]
    fn countdowns_start_as_recorded() {
        let cad = Cadences {
            shot_every: 77,
            shots: true,
            ..Cadences::default()
        };
        let rs = RunnerState::new(&clock(), &cad);
        assert_eq!(
            (rs.shot_left, rs.win_left, rs.audio_left, rs.link_left),
            (77, 433, 260, 26)
        );
    }

    /// With `--shot-every` but no screenshot taken, the saved countdown starts at the option's value, never moves and
    /// is no horizon entry.
    #[test]
    fn a_countdown_with_no_screenshot_starts_at_the_option_and_stays() {
        let cad = Cadences {
            shot_every: 5_000_000,
            shots: false,
            ..Cadences::default()
        };
        assert!(!cad.shots_on());
        let mut rs = RunnerState::new(&clock(), &cad);
        assert_eq!(rs.shot_left, 5_000_000);
        rs.count_down(1_234_567, &cad);
        assert_eq!(
            rs.shot_left, 5_000_000,
            "no screenshot is taken: the countdown does not run"
        );
        // no horizon entry (the sound's countdown moved away, so the network pump bounds it)
        rs.audio_left = i64::MAX;
        rs.shot_left = 100;
        assert_eq!(entries(&rs, &cad, None).horizon(1), 1 | NETWORK_MASK);
        let on = Cadences { shots: true, ..cad };
        assert_eq!(entries(&rs, &on, None).horizon(1), 100, "with screenshots it is");
        // the section's head: the countdown first
        let mut rs = RunnerState::new(&clock(), &cad);
        let mut w = ngfxe_emu_state::Saver::new("runner");
        rs.visit_head(&mut w);
        assert_eq!(&w.bytes()[..8], &5_000_000_i64.to_le_bytes());
        // screenshots with no period are off
        assert!(
            !Cadences {
                shots: true,
                ..Cadences::default()
            }
            .shots_on()
        );
    }

    fn entries<'a>(rs: &'a RunnerState, cad: &'a Cadences, key_at: Option<u64>) -> Entries<'a> {
        Entries {
            rs,
            cad,
            key_at,
            points: &[],
            rewind_due: None,
            fold: None,
        }
    }

    #[test]
    fn the_horizon_is_the_least_due_step() {
        let cad = Cadences::default();
        let mut rs = RunnerState::new(&clock(), &cad);
        rs.audio_left = 5;
        // the sound's step: s0 + 5 - 1
        assert_eq!(entries(&rs, &cad, None).horizon(100), 104);
        assert_eq!(entries(&rs, &cad, None).sleep_bound(100, |_| false), 4);
        // the network pump bounds everything at the next 4,096-step boundary
        rs.audio_left = 1_000_000;
        let e = entries(&rs, &cad, None);
        assert_eq!(e.horizon(100), 0xFFF);
        assert_eq!(e.horizon(0xFFF), 0xFFF, "the pump's own step");
        assert_eq!(e.horizon(0x1000), 0x1FFF);
        // a key at step 50 runs in the step that makes the count 50: its top is 49
        let e = entries(&rs, &cad, Some(50));
        assert_eq!(e.horizon(10), 49);
        assert_eq!(e.sleep_bound(10, |_| false), 39);
        assert_eq!(e.sleep_bound(49, |_| false), 0);
        assert_eq!(e.sleep_bound(60, |_| false), 0, "a key behind the count: at once");
        // a countdown at zero or below is due at once
        rs.audio_left = 0;
        assert_eq!(entries(&rs, &cad, None).horizon(10), 0);
    }

    #[test]
    fn points_bound_both_and_stop_the_sleep_when_reached() {
        let cad = Cadences::default();
        let rs = RunnerState::new(&clock(), &cad);
        let pts = [
            Point {
                at: 300,
                event: None,
                done: false,
            },
            Point {
                at: 10,
                event: Some(3),
                done: false,
            },
        ];
        let e = Entries {
            rs: &rs,
            cad: &cad,
            key_at: None,
            points: &pts,
            rewind_due: Some(250),
            fold: Some(200),
        };
        assert_eq!(e.horizon(100), 200, "the fold first");
        assert_eq!(e.sleep_bound(100, |_| false), 100);
        assert_eq!(
            e.sleep_bound(100, |ev| ev == 3),
            0,
            "an event point reached whose event holds"
        );
    }
}
