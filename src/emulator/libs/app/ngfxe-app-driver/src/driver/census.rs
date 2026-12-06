// SPDX-License-Identifier: MPL-2.0

//! The driver's timeline (the census: what a person hears and sees): a row every tenth of a second of wall time (the
//! slices' run, the worker's work beside it, the frames handed on and how late, the pacer's lag, the sound handed on)
//! and the sound gaps the host's output reports, both kept for the next reports
//! ([`ngfxe_app_proto::protocol::TraceRow`], [`ngfxe_app_proto::protocol::AudioGap`]). The host's alone: of the machine
//! only its guest time is read.
//!
//! The model ring ([`ModelRing`]) applies the worklet's rule (a 50 ms target, silence until primed, a run dry heard
//! until primed again, a fill past twice the target trimmed to it, and the queue: a sound after a silence plays once
//! the queue's length of it is queued, held until a run dry or a key) to the sound as the driver hands it out, drained
//! at 16 kHz of wall time: the gaps a listener would hear on any host (kinds 11 and 12; the queue at work 15 and 16),
//! where a host plays none (Linux WebKit in WSL has no audio device) or beside the one it reports (Chrome's worklet,
//! the desktop's `cpal`).

use std::collections::VecDeque;

use ngfxe_app_proto::protocol::{AudioGap, TraceRow};

// the queue's rules, the worklet's and `cpal`'s
use super::takes::RATE;
use ngfxe_app_proto::protocol::sound_ring::{KEY_HOLDOFF_US, ONSET_QUIET, QUIET, TARGET_MS};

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
    /// The input samples since the last loud one.
    since_loud: u64,
    /// The last key, wall microseconds.
    key_at: Option<u64>,
    /// A queued sound not playing yet: when it began.
    onset_at: Option<u64>,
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
            since_loud: u64::MAX / 2,
            key_at: None,
            onset_at: None,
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
        for &v in pcm {
            if v.unsigned_abs() >= QUIET {
                // an onset: nothing but silence queued (dropped), no queue held; a run dry still open was silence
                if self.queue > 0.0
                    && self.goal <= MODEL_TARGET
                    && self.since_loud >= ONSET_QUIET
                    && self.since_loud as f64 >= self.fill
                {
                    if keyed {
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
            } else {
                self.since_loud = self.since_loud.saturating_add(1);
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
        if self.primed && self.fill > 2.0 * self.goal {
            gaps.push(AudioGap {
                t: now,
                len: sat32(((self.fill - self.goal) / 0.016) as u64),
                kind: AudioGap::MODEL_TRIM,
            });
            self.fill = self.goal;
        }
    }

    /// A key at `now`: a held queue dropped back to the target (a skip, kind 12), and no onset just after it.
    fn key(&mut self, now: u64, gaps: &mut Vec<AudioGap>) {
        self.drain(now);
        self.key_at = Some(now);
        if self.goal > MODEL_TARGET {
            if self.fill > MODEL_TARGET {
                gaps.push(AudioGap {
                    t: now,
                    len: sat32(((self.fill - MODEL_TARGET) / 0.016) as u64),
                    kind: AudioGap::MODEL_TRIM,
                });
                self.fill = MODEL_TARGET;
            }
            self.goal = MODEL_TARGET;
        }
    }

    /// A pause, a restore, the end of full speed: emptied, nothing a gap until primed again (the queue kept).
    fn flush(&mut self) {
        *self = ModelRing {
            queue: self.queue,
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
