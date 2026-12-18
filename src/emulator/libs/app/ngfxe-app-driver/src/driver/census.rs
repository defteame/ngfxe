// SPDX-License-Identifier: MPL-2.0

//! The driver's timeline (the census: what a person hears and sees): a row every tenth of a second of wall time (the
//! slices' run, the worker's work beside it, the frames handed on and how late, the pacer's lag, the sound handed on)
//! and the sound gaps the host's output reports, both kept for the next reports
//! ([`ngfxe_app_proto::protocol::TraceRow`], [`ngfxe_app_proto::protocol::AudioGap`]). The host's alone: of the machine
//! only its guest time is read.
//!
//! The model ring ([`ModelRing`]) applies the worklet's rule (a 50 ms target, silence until primed, a run dry heard
//! until primed again, a fill past twice the target trimmed to it, and the queue: a sound after a silence plays once
//! the queue's length of it is queued, held until a run dry or a key, let go in a long silence once the machine keeps
//! up) to the sound as the driver hands it out, drained
//! at 16 kHz of wall time: the gaps a listener would hear on any host (kinds 11 and 12; the queue at work 15 and 16),
//! where a host plays none (Linux WebKit in WSL has no audio device) or beside the one it reports (Chrome's worklet,
//! the desktop's `cpal`).

use std::collections::VecDeque;

use ngfxe_app_proto::protocol::{AudioGap, TraceRow};

// the queue's rules, the worklet's and `cpal`'s
use super::takes::RATE;
use ngfxe_app_proto::protocol::sound_ring::{
    DRAIN_CALM_US, DRAIN_SILENCE, KEY_HOLDOFF_SAMPLES, KEY_HOLDOFF_US, ONSET_QUIET, QUIET, STEADY_BAND_PCT, TARGET_MS,
};

/// A row's length, wall microseconds.
pub(super) const ROW_US: u64 = 100_000;
/// The rows every report carries (three seconds: a report missed loses none).
const KEEP_ROWS: usize = 30;
/// The gaps every report carries.
const KEEP_GAPS: usize = 96;

fn sat32(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

fn sat_i32(v: i64) -> i32 {
    i32::try_from(v).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX })
}

/// The timeline.
#[derive(Debug, Default)]
pub(super) struct Timeline {
    /// The open row's start, wall; `None` before the first slice.
    start: Option<u64>,
    cur: TraceRow,
    /// The open row's steps' whole time (the run and the work beside it, the kept state's writes).
    steps_us: u64,
    rows: VecDeque<TraceRow>,
    gaps: VecDeque<AudioGap>,
    /// The last frame handed on in this stretch of running: its wall and guest time.
    last_frame: Option<(u64, u64)>,
    /// The makers' answers counted when the open row began, and the engine's compile time.
    made0: Option<u64>,
    compile0: Option<u64>,
    ring: ModelRing,
    /// The keys so far, and of them those that met a held cushion (a queued sound's, past the target).
    keys: u64,
    keys_held: u64,
    /// The last key, wall microseconds, and the model's runs dry and trims since, within [`AFTER_KEY_US`] of a key.
    last_key: Option<u64>,
    after_key: (u64, u64),
}

/// How long after a key a gap counts as the key's (the key and burst rows' measure), microseconds.
const AFTER_KEY_US: u64 = 2_000_000;

/// The keys a timeline saw: how many, how many met a held cushion, and the model's runs dry and trims (not the key's own
/// cut) within two seconds after one.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyStats {
    /// The keys.
    pub keys: u64,
    /// Those that met a held cushion.
    pub held: u64,
    /// The model's runs dry within two seconds after a key.
    pub dry_after: u64,
    /// The model's trims within two seconds after a key, the key's own cut apart.
    pub trims_after: u64,
}

/// The worklet's ring as a model, 16 kHz samples and wall microseconds.
#[derive(Debug)]
struct ModelRing {
    fill: f64,
    primed: bool,
    /// The wall time the fill was last brought up to; `None`: not running (before the first sound, after a flush).
    last: Option<u64>,
    /// A run dry not over yet: its start.
    dry: Option<u64>,
    /// The sound's queue, 16 kHz samples (0: off), and the fill the ring primes to: the target, or a held queue's.
    queue: f64,
    goal: f64,
    /// What a key leaves queued of a held cushion, 16 kHz samples (`sound_ring::KEY_FLOOR_MS`, or a run's own).
    floor: f64,
    /// Adaptive (`sound_ring::ADAPTIVE_ARMED_MS`): calm (in step, no queue) from the start and after a flush, armed
    /// only by a slowdown.
    adaptive: bool,
    /// The input samples since the last loud one.
    since_loud: u64,
    /// The last key, wall microseconds.
    key_at: Option<u64>,
    /// How many incoming samples remain in the last key interval.
    key_left: usize,
    /// A queued sound not playing yet: when it began.
    onset_at: Option<u64>,
    /// Since when the machine has kept up: the first sound, a flush, the last run dry or resync's trim, a held
    /// cushion's fill out of [`STEADY_BAND_PCT`].
    steady_from: Option<u64>,
    /// The cushion let go in a long silence ([`DRAIN_CALM_US`]): no sound after a silence queues until the machine stops
    /// keeping up.
    calm: bool,
    /// A silence's rest being let go now: the goal follows the fill down as it plays, never under the target (a loud
    /// sample ends it, and the cushion stays where it was left).
    draining: bool,
}

impl Default for ModelRing {
    fn default() -> Self {
        ModelRing {
            fill: 0.0,
            primed: false,
            last: None,
            dry: None,
            queue: 0.0,
            goal: MODEL_TARGET,
            floor: MODEL_TARGET,
            adaptive: false,
            since_loud: u64::MAX / 2,
            key_at: None,
            key_left: 0,
            onset_at: None,
            steady_from: None,
            calm: false,
            draining: false,
        }
    }
}

/// The model's target fill, 16 kHz samples: the ring's ([`TARGET_MS`], 800 samples).
const MODEL_TARGET: f64 = (RATE * TARGET_MS / 1_000) as f64;

impl ModelRing {
    /// The fill drained to `now` at 16 kHz while primed; a run dry where it ran out (the cushion spent: primed again at
    /// the target).
    fn drain(&mut self, now: u64) {
        if let Some(last) = self.last
            && self.primed
        {
            let need = now.saturating_sub(last) as f64 * 0.016;
            if need >= self.fill {
                // dry at the moment the fill ran out
                let at = last + (self.fill / 0.016) as u64;
                self.fill = 0.0;
                self.primed = false;
                self.dry = Some(at);
                self.goal = MODEL_TARGET;
                self.steady_from = Some(at);
                self.calm = false;
            } else {
                self.fill -= need;
            }
        }
        self.last = Some(now);
    }

    /// `pcm` handed out at `now`: what it heard since, as gaps.
    fn post(&mut self, now: u64, pcm: &[i16], gaps: &mut Vec<AudioGap>) {
        self.drain(now);
        let keyed = self.key_at.is_some_and(|k| now.saturating_sub(k) <= KEY_HOLDOFF_US);
        let steady = now.saturating_sub(*self.steady_from.get_or_insert(now)) >= DRAIN_CALM_US;
        let key_left = self.key_left;
        self.key_left = key_left.saturating_sub(pcm.len());
        for (i, &v) in pcm.iter().enumerate() {
            if v.unsigned_abs() >= QUIET {
                // an onset: nothing but silence queued (dropped), no queue held, not calm; a run dry still open was
                // silence
                if self.queue > 0.0
                    && !self.calm
                    && self.goal <= MODEL_TARGET
                    && self.since_loud >= ONSET_QUIET
                    && self.since_loud as f64 >= self.fill
                {
                    if keyed || i < key_left {
                        gaps.push(AudioGap {
                            t: now,
                            len: 0,
                            kind: AudioGap::MODEL_KEY_AT_ONCE,
                        });
                    } else {
                        self.dry = None;
                        self.fill = 0.0;
                        self.primed = false;
                        self.goal = self.queue.max(MODEL_TARGET);
                        self.onset_at = Some(now);
                    }
                }
                self.since_loud = 0;
                self.draining = false;
            } else {
                self.since_loud = self.since_loud.saturating_add(1);
                // the cushion let go: past the silence kept whole, while the machine keeps up, nothing more of the
                // silence until the ring is back at its target
                if self.since_loud >= DRAIN_SILENCE
                    && self.fill > MODEL_TARGET
                    && (self.calm || (self.goal > MODEL_TARGET && steady))
                {
                    self.calm = true;
                    self.draining = true;
                    continue;
                }
            }
            self.fill += 1.0;
        }
        if !self.primed && self.fill >= self.goal {
            self.primed = true;
            if let Some(at) = self.dry.take() {
                gaps.push(AudioGap {
                    t: at,
                    len: sat32(now.saturating_sub(at)),
                    kind: AudioGap::MODEL_RAN_DRY,
                });
            }
            if let Some(at) = self.onset_at.take() {
                gaps.push(AudioGap {
                    t: at,
                    len: sat32(now.saturating_sub(at)),
                    kind: AudioGap::MODEL_QUEUE_WAIT,
                });
            }
        }
        // the cushion let go: while a silence's rest is let go, the goal follows the fill down as it plays (never a
        // jump, which would trim the sound still queued before the silence)
        if self.draining && self.goal > MODEL_TARGET {
            self.goal = self.goal.min(self.fill.max(MODEL_TARGET));
        }
        // a held cushion's fill out of its band: the machine fell behind, or is catching up (a pacing debt paid back)
        let (low, high) = STEADY_BAND_PCT;
        if self.goal > MODEL_TARGET
            && self.primed
            && !self.draining
            && (self.fill * 100.0 < self.goal * f64::from(low) || self.fill * 100.0 > self.goal * f64::from(high))
        {
            self.steady_from = Some(now);
            self.calm = false;
        }
        if self.primed && self.fill > 2.0 * self.goal {
            gaps.push(AudioGap {
                t: now,
                len: sat32(((self.fill - self.goal) / 0.016) as u64),
                kind: AudioGap::MODEL_TRIM,
            });
            self.fill = self.goal;
            self.steady_from = Some(now);
            self.calm = false;
        }
    }

    /// A key at `now`: a held queue dropped back to the target (a skip, kind 12), and no onset just after it.
    fn key(&mut self, now: u64, gaps: &mut Vec<AudioGap>) {
        self.drain(now);
        self.key_at = Some(now);
        self.key_left = KEY_HOLDOFF_SAMPLES;
        if self.goal > MODEL_TARGET {
            // what the key leaves queued: the floor (the target unless a run set more), never more than the cushion
            let keep = self.floor.max(MODEL_TARGET).min(self.goal);
            if self.fill > keep {
                gaps.push(AudioGap {
                    t: now,
                    len: sat32(((self.fill - keep) / 0.016) as u64),
                    kind: AudioGap::MODEL_TRIM,
                });
                self.fill = keep;
            }
            self.goal = keep;
        }
    }

    /// How far behind the machine a listener hears its sound at `now`: the fill left, while a sound plays (primed, and
    /// loud within the last 300 ms of input); `None` in a silence or before the ring is primed.
    fn lag_us(&self, now: u64) -> Option<u64> {
        if !self.primed || self.since_loud >= ONSET_QUIET {
            return None;
        }
        let spent = self.last.map_or(0.0, |l| now.saturating_sub(l) as f64 * 0.016);
        Some(((self.fill - spent).max(0.0) / 0.016) as u64)
    }

    /// A pause, a restore, the end of full speed: emptied, nothing a gap until primed again (the queue kept).
    fn flush(&mut self) {
        *self = ModelRing {
            queue: self.queue,
            floor: self.floor,
            adaptive: self.adaptive,
            calm: self.adaptive,
            ..ModelRing::default()
        };
    }
}

impl Timeline {
    /// A stretch of running begins (a start, a resume, a restore): the frames' stalls are measured within it.
    pub(super) fn anchor(&mut self) {
        self.last_frame = None;
        self.ring.flush();
    }

    /// A slice's run took `us`.
    pub(super) fn ran(&mut self, us: u64) {
        self.cur.slices += 1;
        self.cur.run = self.cur.run.saturating_add(sat32(us));
        self.cur.run_max = self.cur.run_max.max(sat32(us));
    }

    /// `n` samples of sound made by a slice that ended at `now` (what a host with sound would be handed).
    pub(super) fn pcm(&mut self, now: u64, pcm: &[i16]) {
        let n = pcm.len();
        self.cur.pcm = self.cur.pcm.saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
        let loud = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        self.cur.level = self.cur.level.max(loud);
        let mut heard = Vec::new();
        self.ring.post(now, pcm, &mut heard);
        for g in heard {
            self.gap(g);
        }
    }

    /// A key at `now` (the model ring's: a held queue cut back to the target).
    pub(super) fn key(&mut self, now: u64) {
        self.keys += 1;
        if self.ring.goal > MODEL_TARGET {
            self.keys_held += 1;
        }
        self.last_key = Some(now);
        let mut heard = Vec::new();
        self.ring.key(now, &mut heard);
        for g in heard {
            self.gap(g);
        }
    }

    /// The sound's queue the page or the launcher chose, milliseconds (the model ring's).
    pub(super) fn queue(&mut self, ms: u32) {
        self.ring.queue = f64::from(ms) * 16.0;
    }

    /// What a key leaves queued of a held cushion, milliseconds (the model ring's).
    pub(super) fn floor(&mut self, ms: u32) {
        self.ring.floor = f64::from(ms) * 16.0;
    }

    /// Adaptive or not (the model ring's): switched on, it starts calm, in step with the picture.
    pub(super) fn adaptive(&mut self, on: bool) {
        if self.ring.adaptive != on {
            self.ring.adaptive = on;
            self.ring.calm = on;
        }
    }

    /// The window pacer's debt now, microseconds: the queue's length while a cushion may be held (a fixed queue, or an
    /// adaptive one armed), none while calm (in step: no cushion to take a payback's burst, so a lag is given up as
    /// with the queue off).
    pub(super) fn debt_us(&self) -> u64 {
        if self.ring.calm {
            0
        } else {
            (self.ring.queue * 62.5) as u64
        }
    }

    /// The keys seen so far ([`KeyStats`]).
    pub(super) fn key_stats(&self) -> KeyStats {
        KeyStats {
            keys: self.keys,
            held: self.keys_held,
            dry_after: self.after_key.0,
            trims_after: self.after_key.1,
        }
    }

    /// How far behind the picture a listener hears the sound at `now`, while one plays (the model ring's fill).
    pub(super) fn sound_lag_us(&self, now: u64) -> Option<u64> {
        self.ring.lag_us(now)
    }

    /// A step's whole time (its slice and what the step did around it), and the kept state's writes within it.
    pub(super) fn step(&mut self, us: u64, persist_us: u64) {
        self.steps_us = self.steps_us.saturating_add(us);
        self.cur.persist = self.cur.persist.saturating_add(sat32(persist_us));
    }

    /// The time between two steps: after a yield (or run on in the same turn) or after a sleep.
    pub(super) fn between(&mut self, us: u64, slept: bool) {
        if slept {
            self.cur.sleep = self.cur.sleep.saturating_add(sat32(us));
        } else {
            self.cur.yields = self.cur.yields.saturating_add(sat32(us));
            self.cur.yield_max = self.cur.yield_max.max(sat32(us));
        }
    }

    /// A frame handed to the display at `wall` with the guest at `guest`, `lag` behind its due time.
    pub(super) fn frame(&mut self, wall: u64, guest: u64, lag: Option<i64>) {
        self.cur.frames += 1;
        if let Some((w, g)) = self.last_frame {
            let stall = i64::try_from(wall.saturating_sub(w)).unwrap_or(i64::MAX)
                - i64::try_from(guest.saturating_sub(g)).unwrap_or(i64::MAX);
            self.cur.hitch = self.cur.hitch.max(sat_i32(stall));
        }
        self.last_frame = Some((wall, guest));
        if let Some(l) = lag {
            self.cur.late = sat_i32(l);
            self.cur.late_max = self.cur.late_max.max(sat_i32(l));
        }
    }

    /// A gap the host's output heard.
    pub(super) fn gap(&mut self, g: AudioGap) {
        // within two seconds after a key: the model's runs dry, its trims but the key's own cut (at the key itself)
        if let Some(k) = self.last_key
            && g.t > k
            && g.t - k <= AFTER_KEY_US
        {
            match g.kind {
                AudioGap::MODEL_RAN_DRY => self.after_key.0 += 1,
                AudioGap::MODEL_TRIM => self.after_key.1 += 1,
                _ => {}
            }
        }
        if self.gaps.len() == KEEP_GAPS {
            self.gaps.pop_front();
        }
        self.gaps.push_back(g);
    }

    /// A slice ended at `wall`, the guest at `guest`; the row closes once it is [`ROW_US`] long. `lag` and `reanchors`
    /// are the pacer's, `fill` the host ring's, `made` the makers' answers so far.
    #[allow(clippy::too_many_arguments, reason = "a row's ends, each its own reading")]
    pub(super) fn slice_end(
        &mut self,
        wall: u64,
        guest: u64,
        lag: Option<i64>,
        reanchors: u64,
        fill: u32,
        made: u64,
        compile: u64,
    ) {
        let Some(start) = self.start else {
            self.start = Some(wall);
            self.made0 = Some(made);
            self.compile0 = Some(compile);
            return;
        };
        if wall.saturating_sub(start) < ROW_US {
            return;
        }
        let mut row = std::mem::take(&mut self.cur);
        row.t = wall;
        row.g = guest;
        row.lag = lag.unwrap_or(0);
        row.reanchors = sat32(reanchors);
        row.fill = fill;
        row.work = sat32(
            self.steps_us
                .saturating_sub(u64::from(row.run))
                .saturating_sub(u64::from(row.persist)),
        );
        row.made = sat32(made.saturating_sub(self.made0.unwrap_or(made)));
        row.compile = sat32(compile.saturating_sub(self.compile0.unwrap_or(compile)));
        self.steps_us = 0;
        self.start = Some(wall);
        self.made0 = Some(made);
        self.compile0 = Some(compile);
        if self.rows.len() == KEEP_ROWS {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
    }

    /// The rows and the gaps a report carries.
    #[must_use]
    pub(super) fn latest(&self) -> (Vec<TraceRow>, Vec<AudioGap>) {
        (self.rows.iter().copied().collect(), self.gaps.iter().copied().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_models_target_is_the_rings_50_ms() {
        // the worklet's `TARGET` (`@ngfxe/core`'s `src/audio-ring.ts`) is these 800 samples too
        assert!((MODEL_TARGET - 800.0).abs() < f64::EPSILON, "{MODEL_TARGET}");
    }

    #[test]
    fn a_row_closes_each_tenth_of_a_second_with_its_frames_stall() {
        let mut t = Timeline::default();
        t.slice_end(0, 0, Some(0), 0, 800, 0, 0);
        t.ran(3_000);
        t.pcm(1_000, &[0; 800]);
        t.frame(10_000, 10_000, Some(0));
        t.frame(80_000, 20_000, Some(60_000));
        t.slice_end(50_000, 20_000, Some(30_000), 0, 700, 2, 0);
        assert!(t.latest().0.is_empty(), "under a tenth of a second");
        t.ran(5_000);
        t.slice_end(120_000, 40_000, Some(80_000), 1, 600, 5, 0);
        let (rows, _) = t.latest();
        assert_eq!(rows.len(), 1);
        let r = rows[0];
        assert_eq!(
            (r.t, r.g, r.slices, r.run, r.run_max),
            (120_000, 40_000, 2, 8_000, 5_000)
        );
        assert_eq!((r.frames, r.hitch, r.late, r.late_max), (2, 60_000, 60_000, 60_000));
        assert_eq!((r.lag, r.reanchors, r.fill, r.made), (80_000, 1, 600, 5));
    }

    #[test]
    fn the_model_ring_hears_a_run_dry_until_primed_again_and_a_burst_trimmed() {
        let mut t = Timeline::default();
        // primed at 50 ms of sound, then 40 ms a 40 ms: steady
        t.pcm(0, &[0; 800]);
        t.pcm(40_000, &[0; 640]);
        t.pcm(80_000, &[0; 640]);
        assert!(t.latest().1.is_empty(), "{:?}", t.latest().1);
        // 200 ms with nothing: dry 50 ms after the last post, heard until 50 ms are queued again
        t.pcm(280_000, &[0; 400]);
        t.pcm(300_000, &[0; 400]);
        let g = t.latest().1;
        assert_eq!(g.len(), 1, "{g:?}");
        assert_eq!((g[0].t, g[0].len, g[0].kind), (130_000, 170_000, 11));
        // a burst: 300 ms at once is trimmed to the target
        t.pcm(310_000, &[0; 4_800]);
        let g = t.latest().1;
        assert_eq!((g[1].kind, g[1].t), (12, 310_000));
        // a flush is no gap
        t.anchor();
        t.pcm(900_000, &[0; 100]);
        assert_eq!(t.latest().1.len(), 2);
    }

    #[test]
    fn a_late_key_sound_uses_its_place_in_the_input() {
        for (quiet, split, flush, immediate) in [
            (1_600, 800, false, true),
            (4_799, 0, false, true),
            (4_800, 4_700, false, false),
            (4_800, 4_800, false, false),
            (1_600, 800, true, false),
        ] {
            let mut t = Timeline::default();
            t.queue(1_500);
            t.key(1);
            t.pcm(100_000, &vec![0; split]);
            if flush {
                t.anchor();
            }
            let mut tail = vec![0; quiet - split];
            tail.push(900);
            t.pcm(400_000, &tail);
            let heard = t.latest().1.iter().any(|g| g.kind == AudioGap::MODEL_KEY_AT_ONCE);
            assert_eq!(heard, immediate, "late key sound at {quiet}");
            assert_eq!(t.ring.onset_at.is_some(), !immediate);
        }
    }

    #[test]
    fn the_model_ring_queues_a_sound_after_a_silence_holds_it_and_lets_it_go_at_a_key_or_a_run_dry() {
        let kinds = |t: &Timeline| t.latest().1.iter().map(|g| (g.kind, g.t, g.len)).collect::<Vec<_>>();
        let mut t = Timeline::default();
        t.queue(800); // 12,800 samples
        // silence, steady at 40 ms a 40 ms
        let mut now = 0;
        for _ in 0..20 {
            t.pcm(now, &[0; 640]);
            now += 40_000;
        }
        assert!(kinds(&t).is_empty());
        // a sound after the silence: queued, played once 800 ms of it are, its wait logged (kind 15)
        let loud = [1_000i16; 640];
        for _ in 0..20 {
            t.pcm(now, &loud);
            now += 40_000;
        }
        assert_eq!(kinds(&t), vec![(15, 800_000, 760_000)]);
        // held through a rest: the rest keeps its length, the next sound no onset
        for _ in 0..10 {
            t.pcm(now, &[0; 640]);
            now += 40_000;
        }
        t.pcm(now, &loud);
        assert_eq!(kinds(&t).len(), 1, "held: {:?}", kinds(&t));
        // a key: what is queued dropped back to the target (a skip, kind 12)
        now += 40_000;
        t.key(now);
        let k = kinds(&t);
        assert_eq!((k.len(), k[1].0, k[1].1), (2, 12, now));
        // a key's own sound after a silence is never queued (kind 16)
        for _ in 0..10 {
            t.pcm(now, &[0; 640]);
            now += 40_000;
        }
        t.key(now);
        t.pcm(now + 1_000, &loud);
        now += 40_000;
        assert_eq!(kinds(&t)[2].0, 16);
        // a queued sound whose cushion is spent primes again at the target: its run dry no longer than without a queue
        for _ in 0..10 {
            t.pcm(now, &[0; 640]);
            now += 40_000;
        }
        for _ in 0..21 {
            t.pcm(now, &loud);
            now += 40_000;
        }
        assert_eq!(kinds(&t)[3].0, 15);
        now += 1_000_000; // nothing for a second: dry
        t.pcm(now, &loud[..400]);
        t.pcm(now + 20_000, &loud[..400]);
        let k = kinds(&t);
        assert_eq!(k[4].0, 11, "{k:?}");
        assert_eq!(
            k[4].1 + u64::from(k[4].2),
            now + 20_000,
            "primed again at the target: {k:?}"
        );
    }

    /// The cushion let go: once the machine has kept up for 10 s, a silence past its first second is not kept while the
    /// ring holds more than its target, and the sound after it plays at once, in step with the picture; a run dry arms
    /// the queue again.
    #[test]
    fn the_queues_cushion_goes_in_a_long_silence_once_the_machine_keeps_up_and_comes_back_at_a_run_dry() {
        let waits = |t: &Timeline| {
            t.latest()
                .1
                .iter()
                .filter(|g| g.kind == AudioGap::MODEL_QUEUE_WAIT)
                .count()
        };
        let mut t = Timeline::default();
        t.queue(800);
        let mut now = 0;
        let post = |t: &mut Timeline, now: &mut u64, n: usize, v: i16| {
            for _ in 0..n {
                t.pcm(*now, &[v; 640]);
                *now += 40_000;
            }
        };
        // silence, then a sound queued 800 ms behind the picture, kept up with for 11 s
        post(&mut t, &mut now, 20, 0);
        post(&mut t, &mut now, 275, 1_000);
        assert_eq!(waits(&t), 1);
        let behind = t.sound_lag_us(now).expect("playing");
        assert!(behind >= 700_000, "the queue's length behind: {behind}");
        // two seconds of silence: its first second kept, the rest not while the ring holds more than its target
        post(&mut t, &mut now, 50, 0);
        // the next sound: no queue, at once, in step
        post(&mut t, &mut now, 1, 1_000);
        let behind = t.sound_lag_us(now).expect("playing");
        assert!(behind <= 60_000, "back in step with the picture: {behind}");
        assert_eq!(waits(&t), 1, "no queued wait while calm");
        // a rest shorter than a second inside a sound keeps its length (nothing let go of it)
        post(&mut t, &mut now, 40, 1_000);
        post(&mut t, &mut now, 20, 0);
        post(&mut t, &mut now, 1, 1_000);
        assert_eq!(waits(&t), 1, "still calm");
        // a run dry: nothing handed for a second; the queue armed again, the next sound after a silence queued
        now += 1_000_000;
        post(&mut t, &mut now, 5, 1_000);
        post(&mut t, &mut now, 10, 0);
        post(&mut t, &mut now, 30, 1_000);
        assert_eq!(waits(&t), 2, "queued again after the run dry");
    }

    /// `n` posts of 40 ms of wall, each of `per` samples of `v` (640 a post: real time; fewer: the machine behind, more:
    /// catching up).
    fn posts(t: &mut Timeline, now: &mut u64, n: usize, per: usize, v: i16) {
        let pcm = vec![v; per];
        for _ in 0..n {
            t.pcm(*now, &pcm);
            *now += 40_000;
        }
    }

    /// The cushion let go only in the silence it drains: a silence that ends before the ring is back at its target
    /// leaves the cushion where the drain left it, and a slow stretch of sound after it (the fill a little low a while,
    /// then made up) leaves the goal there too, never following the fill down under sound.
    #[test]
    fn under_sound_the_goal_never_follows_the_fill_down() {
        let mut t = Timeline::default();
        t.queue(800);
        let mut now = 0;
        // silence, a sound queued 800 ms behind and kept up with for 11 s
        posts(&mut t, &mut now, 20, 640, 0);
        posts(&mut t, &mut now, 275, 640, 1_000);
        // 1.3 s of silence: its first second kept, then let go for 0.3 s while the ring held more than its target
        posts(&mut t, &mut now, 33, 640, 0);
        posts(&mut t, &mut now, 1, 640, 1_000);
        let left = t.ring.goal;
        assert!(
            left > MODEL_TARGET && left < 12_800.0,
            "the cushion part let go: {left}"
        );
        // a slow stretch under sound: 0.9x for a second, then 1.1x for a second
        posts(&mut t, &mut now, 25, 576, 1_000);
        posts(&mut t, &mut now, 25, 704, 1_000);
        assert!(
            (t.ring.goal - left).abs() < 1.0,
            "the goal followed the fill down under sound: {} from {left}",
            t.ring.goal
        );
    }

    /// A bursty row as camera-photos is: a photo every 6 s, its second at 0.55x (the pacer's debt), paid back at 1.45x,
    /// a short shutter sound, then silence. The cushion must stay: the slow second is the machine falling behind, so
    /// the long silences after it never let it go, and no slow second runs dry nor its catch-up is trimmed.
    #[test]
    fn a_bursty_row_keeps_its_cushion_no_slow_second_runs_dry() {
        let mut t = Timeline::default();
        t.queue(1_500);
        let mut now = 0;
        let kinds = |t: &Timeline| t.latest().1.iter().map(|g| g.kind).collect::<Vec<_>>();
        // silence, then the first shutter: an onset, the cushion held at 1.5 s
        posts(&mut t, &mut now, 20, 640, 0);
        posts(&mut t, &mut now, 8, 640, 1_000);
        posts(&mut t, &mut now, 80, 640, 0);
        assert_eq!(kinds(&t), vec![AudioGap::MODEL_QUEUE_WAIT], "queued once");
        for _ in 0..5 {
            posts(&mut t, &mut now, 25, 352, 0); // the photo's second: 0.55x
            posts(&mut t, &mut now, 25, 928, 0); // paid back: 1.45x
            posts(&mut t, &mut now, 8, 640, 1_000); // the shutter
            posts(&mut t, &mut now, 92, 640, 0); // silence to the next photo
        }
        let k = kinds(&t);
        assert!(
            !k.contains(&AudioGap::MODEL_RAN_DRY) && !k.contains(&AudioGap::MODEL_TRIM),
            "a slow second ran dry or its catch-up was trimmed: {k:?}"
        );
    }

    /// Adaptive: in step with the picture from the start (a sound after a silence plays at once, the pacer owes nothing);
    /// the first run dry arms the queue (the pacer's debt the queue's length, the next sound after a silence queued);
    /// a fixed queue owes its length from the start.
    #[test]
    fn an_adaptive_queue_starts_in_step_and_arms_at_the_first_run_dry() {
        let waits = |t: &Timeline| {
            t.latest()
                .1
                .iter()
                .filter(|g| g.kind == AudioGap::MODEL_QUEUE_WAIT)
                .count()
        };
        let mut fixed = Timeline::default();
        fixed.queue(1_500);
        assert_eq!(fixed.debt_us(), 1_500_000, "a fixed queue owes its length");
        let mut t = Timeline::default();
        t.queue(1_500);
        t.adaptive(true);
        assert_eq!(t.debt_us(), 0, "calm: no debt");
        let mut now = 0;
        posts(&mut t, &mut now, 20, 640, 0);
        posts(&mut t, &mut now, 30, 640, 1_000);
        assert_eq!(waits(&t), 0, "in step: no queued wait");
        let behind = t.sound_lag_us(now).expect("playing");
        assert!(behind <= 60_000, "in step with the picture: {behind}");
        // a run dry (nothing handed for a second): armed
        now += 1_000_000;
        posts(&mut t, &mut now, 5, 640, 1_000);
        assert_eq!(t.debt_us(), 1_500_000, "armed: the queue's length");
        // the next sound after a silence queues
        posts(&mut t, &mut now, 10, 640, 0);
        posts(&mut t, &mut now, 40, 640, 1_000);
        assert_eq!(waits(&t), 1, "queued once armed");
        // a flush (a pause, a restore): in step again
        t.anchor();
        assert_eq!(t.debt_us(), 0, "calm again after a flush");
    }

    /// The keys a timeline saw: each counted, those that met a held cushion apart, and the model's run dry within two
    /// seconds after a key (the key's own cut not among the trims after it).
    #[test]
    fn the_keys_are_counted_with_the_cushions_they_met_and_the_gaps_after_them() {
        let mut t = Timeline::default();
        t.queue(1_500);
        let mut now = 0;
        posts(&mut t, &mut now, 20, 640, 0);
        t.key(now); // no cushion yet
        posts(&mut t, &mut now, 10, 640, 0); // 400 ms more: past the key's holdoff, so the sound after it queues
        posts(&mut t, &mut now, 60, 640, 1_000); // queued and held
        t.key(now); // a held cushion: cut back to the target, its own trim not counted after it
        now += 500_000; // nothing for half a second: dry after the key
        posts(&mut t, &mut now, 5, 640, 1_000);
        let k = t.key_stats();
        assert_eq!((k.keys, k.held, k.dry_after, k.trims_after), (2, 1, 1, 0), "{k:?}");
    }

    /// A run's key floor: a key leaves that much of a held cushion queued (the goal there), so a short slow stretch
    /// right after the key (a camera's photo) is ridden out; the default leaves the target, and the same stretch runs dry.
    #[test]
    fn a_key_leaves_the_floor_queued_and_rides_out_a_short_slow_stretch_after_it() {
        use ngfxe_app_proto::protocol::sound_ring::KEY_FLOOR_MS;
        for (floor, runs_dry) in [(250u32, false), (KEY_FLOOR_MS, true)] {
            let mut t = Timeline::default();
            t.queue(1_500);
            t.floor(floor);
            let mut now = 0;
            // silence, a sound queued 1.5 s behind and kept up with
            posts(&mut t, &mut now, 20, 640, 0);
            posts(&mut t, &mut now, 60, 640, 1_000);
            t.key(now);
            assert!(
                (t.ring.fill - f64::from(floor.max(KEY_FLOOR_MS)) * 16.0).abs() < 1.0,
                "{floor}: {}",
                t.ring.fill
            );
            assert!(
                (t.ring.goal - t.ring.fill).abs() < 1.0,
                "{floor}: the goal at what the key left"
            );
            // 320 ms at 0.5x right after the key, then made up
            posts(&mut t, &mut now, 8, 320, 1_000);
            posts(&mut t, &mut now, 8, 960, 1_000);
            let dry = t.latest().1.iter().any(|g| g.kind == AudioGap::MODEL_RAN_DRY);
            assert_eq!(dry, runs_dry, "floor {floor} ms");
        }
    }

    /// The sound behind the picture: the queue's length while a queued sound plays, the target's after a key, nothing in
    /// a silence.
    #[test]
    fn the_sound_runs_the_queue_behind_the_picture_until_a_key_and_none_in_silence() {
        let mut t = Timeline::default();
        t.queue(800);
        let mut now = 0;
        for _ in 0..20 {
            t.pcm(now, &[0; 640]);
            now += 40_000;
        }
        assert_eq!(t.sound_lag_us(now), None, "silence");
        let loud = [1_000i16; 640];
        for _ in 0..40 {
            t.pcm(now, &loud);
            now += 40_000;
        }
        let lag = t.sound_lag_us(now).expect("a sound playing");
        assert!((740_000..=800_000).contains(&lag), "the queue's length behind: {lag}");
        t.key(now);
        let lag = t.sound_lag_us(now).expect("still playing");
        assert!(lag <= 50_000, "cut back to the target at a key: {lag}");
        for _ in 0..10 {
            t.pcm(now, &[0; 640]);
            now += 40_000;
        }
        assert_eq!(t.sound_lag_us(now), None, "300 ms of silence: no sound to be behind");
    }

    #[test]
    fn the_model_ring_queues_a_sound_that_starts_in_a_silent_run_dry_and_takes_a_faint_sample_for_silence() {
        let kinds = |t: &Timeline| t.latest().1.iter().map(|g| (g.kind, g.t, g.len)).collect::<Vec<_>>();
        let mut t = Timeline::default();
        t.queue(800);
        let mut now = 0;
        for _ in 0..10 {
            t.pcm(now, &[0; 640]);
            now += 40_000;
        }
        // the machine slow: a run dry in silence, a lone faint sample in it
        let mut faint = [0i16; 160];
        faint[80] = 200;
        for _ in 0..20 {
            t.pcm(now, &faint);
            now += 40_000;
        }
        // the sound starts while the run dry is open: queued all the same, the silent run dry forgotten
        for _ in 0..30 {
            t.pcm(now, &[1_000i16; 640]);
            now += 40_000;
        }
        let k = kinds(&t);
        let onsets: Vec<u64> = k.iter().filter(|g| g.0 == 15).map(|g| g.1).collect();
        assert_eq!(onsets.len(), 1, "{k:?}");
        // the run drys of the slow stretch that closed are logged (silent: a reader finds them unheard); the one open
        // at the onset is dropped, not stretched over the queue's wait
        assert!(
            k.iter()
                .filter(|g| g.0 == 11)
                .all(|g| g.1 + u64::from(g.2) <= onsets[0]),
            "{k:?}"
        );
    }
}
