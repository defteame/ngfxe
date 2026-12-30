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
//! up; what stays queued after a run dry; a call by its own rules, [`talk`]) to the sound as the driver hands it out,
//! drained
//! at 16 kHz of wall time: the gaps a listener would hear on any host (kinds 11 and 12; the queue at work 15 and 16),
//! where a host plays none (Linux WebKit in WSL has no audio device) or beside the one it reports (Chrome's worklet,
//! the desktop's `cpal`).

use std::collections::VecDeque;

use ngfxe_app_proto::protocol::{AudioGap, TraceRow};

// the queue's rules, the worklet's and `cpal`'s
use super::takes::{FLOOR, RATE};
use ngfxe_app_proto::protocol::sound_ring::{
    Behind, Cover, DRAIN_CALM_US, DRAIN_SILENCE, FAINT, Hearing, KEY_HOLDOFF_SAMPLES, KEY_HOLDOFF_US, ONSET_QUIET,
    QUIET, STEADY_BAND_PCT, TARGET_MS, talk,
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

/// The ring as an output put in place of another goes on from it (`Timeline::carry`), 16 kHz samples.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RingCarry {
    /// The newest samples handed out that are still to play.
    pub queued: usize,
    /// The fill the ring primes to: the target, or a held queue's.
    pub goal: usize,
    /// The input samples between the last loud one and those queued.
    pub since_loud: u64,
    /// The cushion let go: no sound after a silence queues until the machine stops keeping up.
    pub calm: bool,
    /// The queue is adaptive.
    pub adaptive: bool,
    /// A silence came since the last loud sample.
    pub rested: bool,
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
    /// What stays queued past the target after a run dry; none while a queue is held.
    cover: Cover,
    /// What a key leaves queued of a held cushion, 16 kHz samples (`sound_ring::KEY_FLOOR_MS`, or a run's own).
    floor: f64,
    /// Adaptive (`sound_ring::ADAPTIVE_ARMED_MS`): calm (in step, no queue) from the start and after a flush, armed
    /// only by a slowdown.
    adaptive: bool,
    /// The input samples since the last loud one.
    since_loud: u64,
    /// The samples put in since the last above the floor a fast start hears by, or made while the motor ran
    /// ([`super::start`]).
    since_heard: u64,
    /// Tells a silence from a soft place in a sound that goes on.
    hearing: Hearing,
    /// A sound began with a sample above [`FAINT`] or the driver's word, and nothing in it was loud yet.
    faint: bool,
    /// The last key, wall microseconds.
    key_at: Option<u64>,
    /// How many incoming samples remain in the last key interval.
    key_left: usize,
    /// A queued sound not playing yet: when it began.
    onset_at: Option<u64>,
    /// Since when the machine has kept up: the first sound, a flush, the last run dry or resync's trim, a held
    /// cushion's fill out of [`STEADY_BAND_PCT`].
    steady_from: Option<u64>,
    /// The end of the last wait the machine was behind in ([`ModelRing::late`]): nothing runs dry in one, so
    /// `steady_from` doesn't know. Read where an output is put in place of another ([`ModelRing::carry`]), nowhere else.
    late_at: Option<u64>,
    /// Whether the machine fell behind lately.
    behind: Behind,
    /// The cushion let go in a long silence ([`DRAIN_CALM_US`]): no sound after a silence queues until the machine stops
    /// keeping up.
    calm: bool,
    /// A silence's rest being let go now: the goal follows the fill down as it plays, never under the target (a loud
    /// sample ends it, and the cushion stays where it was left).
    draining: bool,
    /// A call's rules hold ([`talk`]), and the call is over: they do until what it left is played.
    call: bool,
    call_ends: bool,
    /// Whether the sound put in ends in a quiet of the call.
    still: talk::Still,
    /// The samples handed out so far, and how far the machine fell behind by them.
    came: u64,
    fell: talk::Fell,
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
            cover: Cover::default(),
            floor: MODEL_TARGET,
            adaptive: false,
            since_loud: u64::MAX / 2,
            since_heard: u64::MAX / 2,
            hearing: Hearing::default(),
            faint: false,
            key_at: None,
            key_left: 0,
            onset_at: None,
            steady_from: None,
            late_at: None,
            behind: Behind::default(),
            calm: false,
            draining: false,
            call: false,
            call_ends: false,
            still: talk::Still::default(),
            came: 0,
            fell: talk::Fell::default(),
        }
    }
}

/// The model's target fill, 16 kHz samples: the ring's ([`TARGET_MS`], 800 samples).
const MODEL_TARGET: f64 = (RATE * TARGET_MS / 1_000) as f64;
/// The fill lost time is made up to with no cushion held, 16 kHz samples: 87.5 ms, under the 100 ms a ring at its
/// target is trimmed at, by a chunk of sound and a little more, so nothing made up is thrown away.
const MADE_UP_TO: f64 = MODEL_TARGET * 1.75;
/// The silence after a sound that is played too before the ring is emptied ([`ModelRing::played_out`]), 16 kHz samples:
/// 300 ms, for an output a little behind this model.
const TAIL_KEPT: u64 = RATE as u64 * 300 / 1_000;

impl ModelRing {
    /// The fill drained to `now` at 16 kHz while primed; a run dry where it ran out (the cushion spent: primed again at
    /// the target, or at what [`Cover`] says).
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
                self.behind.ran_dry(at);
                let inside = !self.hearing.rested() && !self.keyed(at) && !(self.call && self.still.hurries());
                self.cover.runs_dry(at, if inside { self.queue } else { 0.0 });
                self.calm = false;
            } else {
                self.fill -= need;
                self.cover.plays(now, self.fill, need);
            }
        }
        self.last = Some(now);
    }

    /// A call is connected at the sound's end, or over; the queue off, it plays as everything else does.
    fn talk(&mut self, now: u64, on: bool) {
        let on = on && self.queue > 0.0;
        self.call_ends = self.call && !on;
        if on && !self.call {
            self.call = true;
            self.fell.connects(now, self.came);
            self.still = talk::Still::since(self.since_loud);
            self.onset_at = None;
            self.draining = false;
            self.cover = Cover::default();
            self.goal = self.call_goal();
            self.fill = self.fill.min(self.goal);
        }
    }

    /// The fill a call's ring aims at.
    fn call_goal(&self) -> f64 {
        f64::from(talk::goal(self.queue as u32, self.adaptive, self.fell.most()))
    }

    /// Whether the last key was within [`KEY_HOLDOFF_US`] of `now`.
    fn key_within(&self, now: u64) -> bool {
        self.key_at.is_some_and(|k| now.saturating_sub(k) <= KEY_HOLDOFF_US)
    }

    /// Whether what is put in at `now` is within the last key's interval, by the wall or by the samples since.
    fn keyed(&self, now: u64) -> bool {
        self.key_left > 0 || self.key_within(now)
    }

    /// A sound begins at `now`: the silence queued before it is dropped, and it waits for the queue.
    fn onset(&mut self, now: u64) {
        self.dry = None;
        self.fill = 0.0;
        self.primed = false;
        self.goal = self.queue.max(MODEL_TARGET);
        self.cover = Cover::default();
        self.onset_at = Some(now);
    }

    /// The fill aimed at while the ring plays: the goal, and what stays queued after a run dry.
    fn aim(&self) -> f64 {
        self.goal + self.cover.past()
    }

    /// Whether a loud sample now is an onset, but for a key's own sound and a soft place: nothing but silence queued, no
    /// queue held, not calm.
    fn queues(&self) -> bool {
        self.queue > 0.0
            && !self.call
            && !self.calm
            && self.goal <= MODEL_TARGET
            && self.since_loud >= ONSET_QUIET
            && self.since_loud as f64 >= self.fill
    }

    /// The same where the driver says so ([`Host::audio_queue_next`](super::Host::audio_queue_next)), calm or not, and
    /// where a sound begins faint.
    fn queue_next(&mut self, now: u64) {
        self.calm = false;
        if self.queue > 0.0 && !self.call && self.goal <= MODEL_TARGET {
            self.onset(now);
        }
        self.hearing.loud();
        self.since_loud = 0;
        self.faint = true;
        self.draining = false;
    }

    /// `pcm` handed out at `now`: what it heard since, as gaps.
    fn post(&mut self, now: u64, pcm: &[i16], gaps: &mut Vec<AudioGap>) {
        self.drain(now);
        self.fell.look(now, self.came, self.call && self.still.quiet());
        self.came += pcm.len() as u64;
        // a call's rules, where the host's output has them at the sample it plays: here at the one that comes in
        let call = self.call.then(|| self.call_goal());
        let keyed = self.key_within(now);
        let steady = now.saturating_sub(*self.steady_from.get_or_insert(now)) >= DRAIN_CALM_US;
        let key_left = self.key_left;
        self.key_left = key_left.saturating_sub(pcm.len());
        for (i, &v) in pcm.iter().enumerate() {
            self.hearing.sample(v.unsigned_abs());
            self.still.sample(v.unsigned_abs());
            let keyed = keyed || i < key_left;
            if v.unsigned_abs() >= QUIET {
                let rested = self.hearing.loud();
                // an onset: the silence queued is dropped; a run dry still open was silence
                if self.queues() {
                    if keyed {
                        gaps.push(AudioGap {
                            t: now,
                            len: 0,
                            kind: AudioGap::MODEL_KEY_AT_ONCE,
                        });
                    } else if !rested && !Behind::lately(self.behind.since(), now) {
                        // a soft place in a sound that goes on: it plays on, in step where the machine kept up
                        self.calm = steady;
                    } else {
                        self.onset(now);
                    }
                }
                self.since_loud = 0;
                self.faint = false;
                self.draining = false;
            } else if v.unsigned_abs() > FAINT && self.hearing.rested() && self.queues() && !keyed {
                // a sound that begins faint: its beginning waits with the rest of it
                self.queue_next(now);
            } else {
                self.since_loud = self.since_loud.saturating_add(1);
                // a sound with nothing loud in it yet is no silence
                let quiet = if self.faint {
                    self.since_loud.min(self.hearing.silent())
                } else {
                    self.since_loud
                };
                if call.is_some_and(|goal| self.still.quiet() && self.fill >= goal) {
                    continue;
                }
                // the cushion let go: past the silence kept whole, while the machine keeps up, nothing more of the
                // silence until the ring is back at its target
                if call.is_none()
                    && quiet >= DRAIN_SILENCE
                    && self.fill > MODEL_TARGET
                    && (self.calm || (self.goal > MODEL_TARGET && steady))
                {
                    self.calm = true;
                    self.draining = true;
                    continue;
                }
            }
            self.since_heard = if v.unsigned_abs() > FLOOR {
                0
            } else {
                self.since_heard.saturating_add(1)
            };
            self.fill += 1.0;
        }
        if let Some(goal) = call {
            if self.primed && self.still.quiet() && self.fill < goal - MODEL_TARGET {
                self.primed = false;
                self.goal = goal;
            }
            if self.call_ends && self.since_loud as f64 >= self.fill {
                (self.call, self.call_ends) = (false, false);
                self.fill = self.fill.min(MODEL_TARGET);
                self.goal = MODEL_TARGET;
            }
        }
        if !self.primed && self.fill >= self.goal.max(self.cover.again()) {
            if self.late(now) {
                self.late_at = Some(now);
            }
            self.primed = true;
            if let Some(at) = self.dry.take() {
                if !self.hearing.rested() && !self.call {
                    self.cover
                        .ran_dry(now, now.saturating_sub(at) as f64 * 0.016, self.queue);
                }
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
        if self.call && self.primed {
            self.goal = self.call_goal();
        }
        // the cushion let go: while a silence's rest is let go, the goal follows the fill down as it plays (never a
        // jump, which would trim the sound still queued before the silence)
        if self.draining && self.goal > MODEL_TARGET {
            self.goal = self.goal.min(self.fill.max(MODEL_TARGET));
        }
        if self.draining {
            self.cover.keep(self.fill - MODEL_TARGET);
        }
        // a held cushion this short would have run dry at the target: the machine fell behind
        let held = self.goal > MODEL_TARGET && self.primed && !self.draining && !self.call;
        if held && self.fill < self.goal - MODEL_TARGET {
            self.behind.short(now);
        }
        // a held cushion's fill out of its band: the machine fell behind, or is catching up (a pacing debt paid back)
        let (low, high) = STEADY_BAND_PCT;
        if held && (self.fill * 100.0 < self.goal * f64::from(low) || self.fill * 100.0 > self.goal * f64::from(high)) {
            self.steady_from = Some(now);
            self.calm = false;
        }
        let aim = self.aim();
        let most = if self.call {
            self.queue + f64::from(talk::samples(talk::LATE_MS))
        } else {
            2.0 * aim
        };
        if self.primed && self.fill > most {
            gaps.push(AudioGap {
                t: now,
                len: sat32(((self.fill - aim) / 0.016) as u64),
                kind: AudioGap::MODEL_TRIM,
            });
            self.fill = aim;
            self.steady_from = Some(now);
            self.calm = false;
        }
    }

    /// A key at `now`: a held queue dropped back to the target (a skip, kind 12), and no onset just after it.
    fn key(&mut self, now: u64, gaps: &mut Vec<AudioGap>) {
        self.drain(now);
        self.key_at = Some(now);
        self.key_left = KEY_HOLDOFF_SAMPLES;
        self.still.pressed();
        // what a sound run dry again waits for is cut too
        let held = self.aim().max(self.cover.again());
        self.cover.at_once();
        if held > MODEL_TARGET {
            // what the key leaves queued: the floor (the target unless a run set more), never more than the cushion
            let keep = self.floor.max(MODEL_TARGET).min(held);
            if self.fill > keep {
                gaps.push(AudioGap {
                    t: now,
                    len: sat32(((self.fill - keep) / 0.016) as u64),
                    kind: AudioGap::MODEL_TRIM,
                });
                self.fill = keep;
            }
            self.goal = self.goal.min(keep);
            self.cover.keep(keep - self.goal);
        }
    }

    /// Whether the machine is behind in the wait open at `now`: a run dry isn't over, or less of a queued sound has come
    /// in than the wait took, by more than a held cushion may lack ([`STEADY_BAND_PCT`]).
    fn late(&self, now: u64) -> bool {
        let lacks = self
            .onset_at
            .map_or(0.0, |at| now.saturating_sub(at) as f64 * 0.016 - self.fill);
        self.dry.is_some() || lacks * 100.0 > self.goal * f64::from(100 - STEADY_BAND_PCT.0)
    }

    /// The output about to be replaced at `now` said last that it held `fill`: no cushion, where that is no more than a
    /// ring at its target may hold. This model can't see that. A new output whose first sound came before it rendered
    /// didn't know its queue yet and played at once, where the model has the queue filled.
    fn held(&mut self, now: u64, fill: u32) {
        self.drain(now);
        if self.primed && self.goal > MODEL_TARGET && f64::from(fill) <= 2.0 * MODEL_TARGET {
            self.goal = MODEL_TARGET;
            self.fill = self.fill.min(MODEL_TARGET);
        }
    }

    /// An output is put in place of another at `now`: what it goes on from, where the machine keeps up (the cushion let
    /// go, or [`DRAIN_CALM_US`] without a run dry, a trim, a held cushion's fill out of its band or a wait it was behind
    /// in). `None` otherwise: it starts afresh and takes the sound that goes on for one after a silence, and so does the
    /// model.
    fn carry(&mut self, now: u64) -> Option<RingCarry> {
        self.drain(now);
        if self.late(now) {
            self.late_at = Some(now);
        }
        let past = |at: u64| now.saturating_sub(at) >= DRAIN_CALM_US;
        let steady = self.steady_from.is_some_and(past) && self.late_at.is_none_or(past);
        if !self.calm && !steady {
            // since when the machine has kept up is the machine's, whatever plays its sound
            let (steady_from, late_at) = (self.steady_from, self.late_at);
            self.flush();
            (self.steady_from, self.late_at) = (steady_from, late_at);
            return None;
        }
        // no more than the goal, so the sound is no further behind the picture than it was; a cushion a little under
        // its goal goes on as it is, one still filling goes on filling
        let queued = self.fill.min(self.goal);
        if self.cover.past() > 0.0 {
            // no cover goes with it
            self.cover = Cover::default();
            self.fill = queued;
        }
        let goal = if self.primed {
            queued.max(MODEL_TARGET)
        } else {
            self.goal
        };
        Some(RingCarry {
            queued: queued as usize,
            goal: goal as usize,
            since_loud: self.since_loud.saturating_sub(queued as u64),
            calm: self.calm,
            adaptive: self.adaptive,
            rested: self.hearing.rested(),
        })
    }

    /// How far behind the machine a listener hears its sound at `now`: the fill left, while a sound plays (primed, and
    /// loud within the last 300 ms of input); `None` in a silence or before the ring is primed.
    fn lag_us(&self, now: u64) -> Option<u64> {
        if !self.primed || self.since_loud >= ONSET_QUIET {
            return None;
        }
        Some((self.left(now) / 0.016) as u64)
    }

    /// Whether nothing of the sounds handed out is left to play at `now`: the ring holds only the silence after them, the
    /// first of it ([`TAIL_KEPT`]) played too.
    fn played_out(&self, now: u64) -> bool {
        let kept = if self.primed { TAIL_KEPT } else { 0 };
        self.left(now) + kept as f64 <= self.since_heard as f64
    }

    /// Whether the ring plays at `now` and holds more than its goal, by a target's worth.
    fn full(&self, now: u64) -> bool {
        self.primed && self.left(now) >= self.aim() + MODEL_TARGET
    }

    /// Whether the ring plays at `now`: it waits for no more of a sound, and has not run dry.
    fn plays(&self, now: u64) -> bool {
        self.primed && self.left(now) > 0.0
    }

    /// The fill as it stands at `now`.
    fn left(&self, now: u64) -> f64 {
        let spent = match self.last {
            Some(last) if self.primed => now.saturating_sub(last) as f64 * 0.016,
            _ => 0.0,
        };
        (self.fill - spent).max(0.0)
    }

    /// How far behind the machine may stay while the ring plays, microseconds: what the ring lacks to its goal, and to
    /// [`MADE_UP_TO`] at least, for it has room for no more sound than that. The time lost before the sound began, or
    /// in a run dry, was heard as silence already: made up after it, its sound would play that much further behind the
    /// picture, or be trimmed. `None`: no such bound, where the ring is not primed (what comes fills it) or hears a
    /// silence with no cushion held.
    fn room_us(&self) -> Option<u64> {
        let held = self.goal > MODEL_TARGET;
        if !self.primed || (!held && self.since_loud >= ONSET_QUIET) {
            return None;
        }
        Some(((self.aim().max(MADE_UP_TO) - self.fill).max(0.0) / 0.016) as u64)
    }

    /// A pause, a restore, the end of full speed: emptied, nothing a gap until primed again (the queue kept).
    fn flush(&mut self) {
        *self = ModelRing {
            queue: self.queue,
            floor: self.floor,
            adaptive: self.adaptive,
            calm: self.adaptive,
            call: self.call,
            call_ends: self.call_ends,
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

    /// The pace changes and the sound goes on: a stretch begins for the frames alone.
    pub(super) fn paced_anew(&mut self) {
        self.last_frame = None;
    }

    /// Whether the output has played all it was handed of the phone's sounds by `now` (the model ring).
    pub(super) fn played_out(&self, now: u64) -> bool {
        self.ring.played_out(now)
    }

    /// Whether the output plays at `now` (the model ring).
    pub(super) fn plays(&self, now: u64) -> bool {
        self.ring.plays(now)
    }

    /// The motor ran in the sound given last: the output plays that too to its end (the model ring).
    pub(super) const fn felt(&mut self) {
        self.ring.since_heard = 0;
    }

    /// A sound begins with the samples given next, and waits for the queue however well the machine keeps up (the model
    /// ring).
    pub(super) fn queue_next(&mut self, now: u64) {
        self.ring.queue_next(now);
    }

    /// Whether the output plays at `now` with its queue full (the model ring).
    pub(super) fn full(&self, now: u64) -> bool {
        self.ring.full(now)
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
        if self.ring.aim() > MODEL_TARGET {
            self.keys_held += 1;
        }
        self.last_key = Some(now);
        let mut heard = Vec::new();
        self.ring.key(now, &mut heard);
        for g in heard {
            self.gap(g);
        }
    }

    /// A call is connected now, or none is (the model ring's).
    pub(super) fn talk(&mut self, now: u64, on: bool) {
        self.ring.talk(now, on);
    }

    /// Whether a key `down` or let go is said to the sound: in a call only one pressed (`Phone::say_key`).
    pub(super) fn takes_key(&self, down: bool) -> bool {
        down || !self.ring.call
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
    /// with the queue off); in a call what its ring aims at, so that what is made up never lies in the ring past it.
    pub(super) fn debt_us(&self) -> u64 {
        if self.ring.call {
            (self.ring.call_goal() * 62.5) as u64
        } else if self.ring.calm {
            0
        } else {
            (self.ring.queue * 62.5) as u64
        }
    }

    /// How far behind the machine may stay now, microseconds: while a sound plays, what the ring has room for; `None`
    /// otherwise ([`Timeline::debt_us`] alone bounds it).
    pub(super) fn room_us(&self) -> Option<u64> {
        self.ring.room_us()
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

    /// The output about to be replaced at `now` said last that it held `fill` (the model ring's: no cushion it doesn't).
    pub(super) fn held(&mut self, now: u64, fill: u32) {
        self.ring.held(now, fill);
    }

    /// An output is put in place of another at `now`: what it goes on from (the model ring's), where the machine keeps up;
    /// `None` where it starts afresh, and the model with it.
    pub(super) fn carry(&mut self, now: u64) -> Option<RingCarry> {
        self.ring.carry(now)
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
    fn the_model_ring_says_when_a_sound_is_played_out_and_when_its_queue_is_full() {
        // no queue: a sound of 0.1 s is heard 50 ms behind, and 300 ms of the silence after it are played too
        let mut t = Timeline::default();
        for ms in (0..500).step_by(10) {
            t.pcm(ms * 1_000, &[if ms < 100 { 900 } else { 0 }; 160]);
            assert_eq!(t.played_out(ms * 1_000), ms >= 440, "at {ms} ms");
        }
        // behind a queue of 1.5 s a sound of 0.1 s waits, whatever time passes
        let mut t = Timeline::default();
        t.queue(1_500);
        t.pcm(0, &[900; 1_600]);
        t.pcm(100_000, &[0; 8_000]);
        assert!(!t.played_out(60_000_000) && !t.full(60_000_000));
        // the silence after it fills the queue: it plays, and is over once that and 300 ms more have played
        t.pcm(600_000, &vec![0; 15_200]);
        assert!(t.full(600_000) && !t.played_out(600_000));
        assert!(!t.full(700_000), "room for more");
        assert!(!t.played_out(900_000));
        assert!(t.played_out(1_010_000));
        // nothing handed on: nothing to play
        assert!(Timeline::default().played_out(0));
        // the motor's run is played to its end as a sound is
        let mut t = Timeline::default();
        t.pcm(0, &[0; 1_600]);
        t.felt();
        assert!(!t.played_out(0));
    }

    /// An adaptive queue plays a sound at once until the machine falls behind; the next one waits where it is told to, its
    /// faint beginning with it.
    #[test]
    fn the_model_ring_queues_the_next_sound_where_it_is_told_to() {
        for told in [false, true] {
            let mut t = Timeline::default();
            t.queue(1_500);
            t.adaptive(true);
            t.anchor();
            if told {
                t.queue_next(0);
            }
            t.pcm(0, &[100; 2_000]);
            assert_eq!(t.plays(0), !told, "told {told}");
            t.pcm(0, &[900; 6_000]);
            assert_eq!(t.plays(0), !told, "told {told}");
            t.pcm(0, &vec![900; 16_000]);
            assert!(t.plays(0));
            assert_eq!(t.plays(1_400_000), told, "50 ms or a queue's length");
        }
    }

    /// A sound that begins faint waits for the queue with its beginning, but for a key's own; one with nothing loud in it is
    /// kept whole, however long the machine has kept up.
    #[test]
    fn a_sound_that_begins_faint_waits_with_its_beginning() {
        for (keyed, waits) in [(false, vec![(480_000, 1_480_000)]), (true, vec![])] {
            let mut t = Timeline::default();
            t.queue(1_500);
            let mut now = 0;
            posts(&mut t, &mut now, 12, 640, 0);
            if keyed {
                t.key(now);
            }
            posts(&mut t, &mut now, 3, 640, 100);
            assert_eq!(t.plays(now), keyed, "keyed {keyed}");
            posts(&mut t, &mut now, 50, 640, 1_000);
            let heard = t.latest().1;
            let of = |kind| heard.iter().filter(move |g| g.kind == kind);
            let queued: Vec<_> = of(AudioGap::MODEL_QUEUE_WAIT).map(|g| (g.t, g.len)).collect();
            assert_eq!(queued, waits, "keyed {keyed}: {heard:?}");
            assert_eq!(of(AudioGap::MODEL_RAN_DRY).count(), 0, "keyed {keyed}: {heard:?}");
        }
        let mut t = Timeline::default();
        t.queue(1_500);
        let mut now = 0;
        posts(&mut t, &mut now, 300, 640, 0);
        posts(&mut t, &mut now, 100, 640, 100);
        assert!(t.ring.left(now) > 22_000.0, "kept: {}", t.ring.left(now));
        // over, it is let go of as any sound's silence is
        posts(&mut t, &mut now, 60, 640, 0);
        assert!(
            t.ring.calm && t.ring.left(now) <= MODEL_TARGET + 640.0,
            "{}",
            t.ring.left(now)
        );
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

    /// What is played after three loud seconds and before a key cuts the queue, then, seconds of loud sound later, before
    /// three loud seconds more, 24 ms a letter (`L` loud, `s` soft, `1` the softest there is, `0` silence, `x` silence
    /// with a stray sample, `d` 120 ms in which nothing comes), and how many sounds wait for their queue after the key.
    /// The rows of the desktop's output's test and of the worklet's (`native::audio`, `audio-worklet.test.ts`).
    const SOFT_PLACES: [(&str, usize, &str, usize); 10] = [
        // a soft place plays on, however soft
        ("", 1, "ssssssssssssssss", 0),
        ("", 1, "1111111111111111", 0),
        // a silence is one, a stray sample in it or not, before a loud sound and before a soft beginning
        ("", 1, "0000000000000000", 1),
        ("", 1, "0000000x00000000", 1),
        ("", 1, "0000000000000000ssssssssssssssss", 1),
        // two run drys are a hiccup; three, or a held cushion short, and the machine fell behind: a soft place buys one
        ("", 1, "LLLLdLLLLdLLLLssssssssssssssss", 0),
        ("", 1, "LLLLdLLLLdLLLLLLLLLLdddLLLLLLLLLLssssssssssssssss", 1),
        ("dL", 1, "ssssssssssssssss", 1),
        // the sound after a later silence queues, but not where the machine had kept up: in step from the soft place on
        ("", 1, "ssssssssssssssssLLLL0000000000000000", 1),
        ("", 11, "ssssssssssssssssLLLL0000000000000000", 0),
    ];

    /// The samples of a letter of [`SOFT_PLACES`].
    fn letter(c: char) -> Vec<i16> {
        (0..384)
            .map(|i| match (c, i) {
                ('L', _) => [1_000, -1_000][i % 2],
                ('s', _) => [100, -100][i % 2],
                ('1', _) => [1, -1][i % 2],
                ('x', 200) => 65,
                _ => 0,
            })
            .collect()
    }

    /// A soft place in a sound that goes on makes no onset, unless the machine fell behind lately.
    #[test]
    fn a_soft_place_waits_for_no_queue_unless_the_machine_fell_behind() {
        for (before, seconds, between, waits) in SOFT_PLACES {
            let mut t = Timeline::default();
            t.queue(1_500);
            let second = "L".repeat(42);
            let (three, some) = (second.repeat(3), second.repeat(seconds));
            let script = ["0000000000000000", &three, before, "K", &some, between, &three].concat();
            let mut now = 0;
            let mut cut = 0;
            for c in script.chars() {
                match c {
                    'K' => {
                        t.key(now);
                        cut = now;
                    }
                    'd' => now += 120_000,
                    _ => {
                        t.pcm(now, &letter(c));
                        now += 24_000;
                    }
                }
            }
            let heard = t.latest().1;
            let after = heard.iter().filter(|g| g.t > cut);
            let n = after.filter(|g| g.kind == AudioGap::MODEL_QUEUE_WAIT).count();
            assert_eq!(n, waits, "{before}, {seconds} s, {between}: {heard:?}");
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

    /// A machine that stands still for a quarter of a second again and again in a loud sound, and makes it up at once:
    /// the first stop is heard, and then what was made up covers the others ([`Cover`]), but with the queue off. It goes
    /// at a key and, once nothing stops any more, by itself; a call holds as much by rules of its own, and goes on
    /// holding it. The rows of the desktop's output's test and of the worklet's (`native::audio`,
    /// `audio-worklet.test.ts`).
    #[test]
    fn what_is_made_up_after_a_run_dry_covers_the_next() {
        for (queue, talk, heard) in [(1_500, false, 1), (400, false, 1), (1_500, true, 1), (0, false, 4)] {
            let what = format!("{queue} ms queued, a call: {talk}");
            let mut t = Timeline::default();
            t.queue(queue);
            t.talk(0, talk);
            let mut now = 0;
            posts(&mut t, &mut now, 100, 640, 1_000);
            t.key(now);
            t.gaps.clear();
            let stops = |t: &mut Timeline, now: &mut u64| {
                for ms in [250, 200, 200, 200] {
                    *now += ms * 1_000;
                    t.pcm(*now, &vec![1_000; ms as usize * 16]);
                    posts(t, now, 50, 640, 1_000);
                }
            };
            stops(&mut t, &mut now);
            let dries = |t: &Timeline| t.gaps.iter().filter(|g| g.kind == AudioGap::MODEL_RAN_DRY).count();
            let lag = |t: &Timeline, now| t.sound_lag_us(now).expect("playing") / 1_000;
            assert_eq!(dries(&t), heard, "{what}: {:?}", t.gaps);
            let trims = t.gaps.iter().filter(|g| g.kind == AudioGap::MODEL_TRIM).count();
            assert_eq!(trims, if heard == 1 { 0 } else { 4 }, "{what}: {:?}", t.gaps);
            let late = if heard == 1 { 180..=280 } else { 10..=100 };
            assert!(late.contains(&lag(&t, now)), "{what}: {} ms", lag(&t, now));
            // a key's sound isn't behind it
            t.key(now);
            assert!(lag(&t, now) <= 50, "{what}: {} ms after a key", lag(&t, now));
            // and a cover not needed any more is gone after a while
            stops(&mut t, &mut now);
            posts(&mut t, &mut now, 1_800, 640, 1_000);
            assert!(t.ring.cover.past() < 1.0, "{what}: {:?}", t.ring.cover);
            assert_eq!(dries(&t), 2 * heard, "{what}: {:?}", t.gaps);
        }
    }

    /// A sound made at a third of its time, 32 ms every 96 ms, stops less often than at the target alone (the worklet's
    /// rows) once the key's own interval is over, and a key's sound after it waits for the target's worth.
    #[test]
    fn a_sound_that_goes_on_running_dry_waits_for_more_at_a_time() {
        for (queue, talk, stops) in [
            (1_500, false, 9..=12),
            (100, false, 14..=17),
            (1_500, true, 17..=21),
            (0, false, 29..=33),
        ] {
            let what = format!("{queue} ms queued, a call: {talk}");
            let mut t = Timeline::default();
            t.queue(queue);
            t.talk(0, talk);
            let mut now = 0;
            posts(&mut t, &mut now, 100, 640, 1_000);
            t.key(now);
            t.gaps.clear();
            for _ in 0..63 {
                now += 96_000;
                t.pcm(now, &[1_000; 512]);
            }
            let heard = t.gaps.iter().filter(|g| g.kind == AudioGap::MODEL_RAN_DRY).count();
            assert!(stops.contains(&heard), "{what}: {heard}");
            now += 96_000;
            t.key(now);
            t.pcm(now, &[1_000; 800]);
            assert!(t.ring.primed, "{what}: {:?}", t.ring);
            // the rest of it as well, though the ring ran dry again before it came
            now += 90_000;
            t.pcm(now, &[1_000; 800]);
            assert!(t.ring.primed, "{what}: {:?}", t.ring);
        }
    }

    /// The machine may stay behind by what the ring's cover lacks; a new output is given no cover.
    #[test]
    fn a_ring_with_a_cover_has_room_for_it_and_hands_none_on() {
        let mut t = Timeline::default();
        t.queue(1_500);
        let mut now = 0;
        posts(&mut t, &mut now, 100, 640, 1_000);
        t.key(now);
        now += 250_000;
        // 200 ms heard; as much is due, and the 40 ms given leave the ring short of its target
        posts(&mut t, &mut now, 2, 640, 1_000);
        let room = t.room_us().expect("playing") / 1_000;
        assert!((150..=250).contains(&room), "{room} ms");
        t.pcm(now, &[1_000; 3_200]);
        posts(&mut t, &mut now, 255, 640, 1_000);
        let c = t.carry(now).expect("kept up");
        assert_eq!((c.goal, c.queued), (MODEL_TARGET as usize, MODEL_TARGET as usize));
        assert!(t.sound_lag_us(now) <= Some(50_000), "and the model with it");
    }

    /// An output put in place of another goes on from the ring as it stands once the machine has kept up for 10 s: a
    /// queued sound's cushion whole, the queue as long as it was. Before that, or after a run dry, a trim or a flush, it
    /// is given nothing and queues the sound afresh.
    #[test]
    fn a_new_output_goes_on_from_the_ring_only_where_the_machine_keeps_up() {
        let mut t = Timeline::default();
        t.queue(1_500);
        let mut now = 0;
        assert_eq!(t.carry(now), None, "nothing handed out yet");
        posts(&mut t, &mut now, 20, 640, 0);
        posts(&mut t, &mut now, 200, 640, 1_000);
        assert_eq!(t.carry(now), None, "kept up for less than 10 s");
        // the new output starts afresh, and the model with it: the sound that goes on queues again
        let waits = |t: &Timeline| {
            let gaps = t.latest().1;
            gaps.iter().filter(|g| g.kind == AudioGap::MODEL_QUEUE_WAIT).count()
        };
        assert_eq!(waits(&t), 1);
        posts(&mut t, &mut now, 60, 640, 1_000);
        assert_eq!(waits(&t), 2);
        let behind = t.sound_lag_us(now).expect("playing");
        assert!(
            (1_400_000..=1_500_000).contains(&behind),
            "the queue's length: {behind}"
        );
        // ten seconds kept up by now, whatever output played
        let c = t.carry(now).expect("kept up");
        assert_eq!((c.calm, c.adaptive, c.since_loud), (false, false, 0));
        assert!((22_000..=24_000).contains(&c.queued), "the cushion: {c:?}");
        assert_eq!(c.goal, c.queued, "goes on at once");
        assert!(
            c.queued as u64 * 1_000 / 16 <= behind,
            "no further behind: {c:?}, {behind}"
        );
        // asked for, the ring stands as it stood
        assert_eq!(t.carry(now), Some(c));
        // the machine a second late: a run dry
        now += 2_000_000;
        posts(&mut t, &mut now, 260, 640, 1_000);
        // in step (no silence, so no queue) and kept up with again: the target's worth, still not calm
        let c = t.carry(now).expect("kept up again");
        assert!(c.queued <= MODEL_TARGET as usize && !c.calm, "{c:?}");
        assert_eq!((c.goal, c.since_loud), (MODEL_TARGET as usize, 0));
        // a run dry not ten seconds ago, then a pause: nothing
        now += 2_000_000;
        posts(&mut t, &mut now, 5, 640, 1_000);
        assert_eq!(t.carry(now), None, "after a run dry");
        posts(&mut t, &mut now, 300, 640, 1_000);
        t.anchor();
        assert_eq!(t.carry(now), None, "after a flush");
    }

    /// The ten seconds, a post (40 ms) to each side of them from the first sound, a microsecond from a run dry's end.
    #[test]
    fn a_new_output_goes_on_from_the_ring_ten_seconds_after_the_machine_last_fell_behind_not_sooner() {
        for (posted, carried) in [(249, false), (250, true)] {
            let mut t = Timeline::default();
            t.queue(1_500);
            let mut now = 0;
            posts(&mut t, &mut now, 20, 640, 0);
            posts(&mut t, &mut now, posted - 20, 640, 1_000);
            assert_eq!(t.carry(now).is_some(), carried, "{now} us after the first sound");
            // two seconds without a sound: the cushion runs dry 1.5 s into them, less what the last post had played
            let mut t = Timeline::default();
            t.queue(1_500);
            now = 0;
            posts(&mut t, &mut now, 20, 640, 0);
            posts(&mut t, &mut now, 300, 640, 1_000);
            now += 2_000_000;
            posts(&mut t, &mut now, 1, 640, 1_000);
            let dry = t.ring.steady_from.expect("it ran dry");
            // the next post fills the ring to its target: the run dry is over, and kept up with from there
            let over = dry + 600_000;
            now = over + 10_000_000 - if carried { 0 } else { 1 };
            let mut at = over;
            while at + 40_000 <= now {
                t.pcm(at, &[1_000; 640]);
                at += 40_000;
            }
            assert_eq!(
                (t.ring.steady_from, t.ring.late_at),
                (Some(dry), Some(over)),
                "no other run dry"
            );
            assert_eq!(t.carry(now).is_some(), carried, "{} us after a run dry", now - over);
        }
    }

    /// Nothing runs dry while a sound waits for its queue, nor in a run dry that isn't over: there the machine is seen to
    /// be behind by what came in.
    #[test]
    fn a_new_output_starts_afresh_where_the_machine_was_behind_in_a_wait_however_long() {
        // a tenth of real time: 40 ms of sound every 400 ms, so the queue of 1.5 s takes 15 s to fill
        let slow = |t: &mut Timeline, now: &mut u64, n: u32| {
            for _ in 0..n {
                *now += 400_000;
                t.pcm(*now, &[1_000; 640]);
            }
        };
        let mut t = Timeline::default();
        t.queue(1_500);
        let mut now = 0;
        posts(&mut t, &mut now, 20, 640, 0);
        slow(&mut t, &mut now, 30);
        assert!(!t.ring.primed && now - t.ring.steady_from.expect("posted") > 10_000_000);
        assert_eq!(t.carry(now), None, "12 s into the wait");
        assert_eq!(t.carry(now), None, "nor for the next one, at once");
        slow(&mut t, &mut now, 38);
        assert!(t.ring.primed && now - t.ring.steady_from.expect("posted") > 10_000_000);
        assert_eq!(t.carry(now), None, "the wait just over");
        // kept up with from there
        posts(&mut t, &mut now, 300, 640, 1_000);
        assert!(t.carry(now).is_some());
        // it stands still for longer than ten seconds: the run dry isn't over
        now += 12_000_000;
        assert_eq!(t.carry(now), None, "standing still");
        assert_eq!(t.carry(now), None, "nor for the next one, at once");
        // a hiccup of 300 ms in a wait is no more than a held cushion takes
        let mut t = Timeline::default();
        t.queue(1_500);
        now = 0;
        posts(&mut t, &mut now, 300, 640, 0);
        posts(&mut t, &mut now, 10, 640, 1_000);
        now += 300_000;
        posts(&mut t, &mut now, 10, 640, 1_000);
        assert!(t.carry(now).is_some(), "a hiccup in the wait");
    }

    /// Where a held cushion's fill left its band the machine didn't keep up, though nothing was heard of it and no gap is
    /// reported: at a queue of 400 ms, 120 ms late are enough and 60 ms are not.
    #[test]
    fn a_new_output_starts_afresh_where_a_held_cushion_left_its_band() {
        for (late, carried) in [(60_000, true), (120_000, false)] {
            let mut t = Timeline::default();
            t.queue(400);
            let mut now = 0;
            posts(&mut t, &mut now, 20, 640, 0);
            posts(&mut t, &mut now, 300, 640, 1_000);
            let reported = t.latest().1.len();
            now += late;
            // then the rest of it at once
            t.pcm(now, &[1_000; 640]);
            posts(&mut t, &mut now, 1, late as usize * 16 / 1_000, 1_000);
            assert_eq!(t.latest().1.len(), reported, "{late} us late is no gap");
            posts(&mut t, &mut now, 100, 640, 1_000);
            assert_eq!(t.carry(now).is_some(), carried, "{late} us late, 4 s ago");
            assert_eq!(t.latest().1.len(), reported);
            // and kept up with for ten seconds since
            posts(&mut t, &mut now, 270, 640, 1_000);
            assert!(t.carry(now).is_some(), "{late} us late, 15 s ago");
        }
    }

    /// A new output that played at once, its first sound there before it rendered, holds no cushion, whatever this model
    /// says: the one after it is given none, so nothing heard before is played again. A cushion the output did hold is
    /// handed over whole.
    #[test]
    fn a_new_output_is_given_no_cushion_the_one_before_did_not_hold() {
        for (held, cushion) in [(640, false), (1_600, false), (23_000, true)] {
            let mut t = Timeline::default();
            t.queue(1_500);
            let mut now = 0;
            posts(&mut t, &mut now, 20, 640, 0);
            posts(&mut t, &mut now, 200, 640, 1_000);
            t.held(now, 23_000);
            assert_eq!(t.carry(now), None, "kept up for less than 10 s");
            posts(&mut t, &mut now, 300, 640, 1_000);
            assert!(t.sound_lag_us(now) > Some(1_400_000), "the model has the queue filled");
            t.held(now, held);
            let c = t.carry(now).expect("kept up");
            assert_eq!(c.queued > 22_000, cushion, "it held {held}: {c:?}");
            assert_eq!(c.goal > 22_000, cushion, "it held {held}: {c:?}");
            assert_eq!(c.since_loud, 0);
            // and the model goes on as the new output does
            let lag = t.sound_lag_us(now).expect("playing");
            assert_eq!(lag > 1_400_000, cushion, "it held {held}: {lag}");
            posts(&mut t, &mut now, 50, 640, 1_000);
            assert_eq!(t.sound_lag_us(now) > Some(1_400_000), cushion);
        }
    }

    /// The same in a silence with the cushion let go (the next sound plays at once), and where a queued sound is still
    /// filling its queue: that goes on filling, never cut short.
    #[test]
    fn a_new_output_stays_calm_and_fills_a_queue_begun() {
        let mut t = Timeline::default();
        t.queue(800);
        let mut now = 0;
        posts(&mut t, &mut now, 20, 640, 0);
        posts(&mut t, &mut now, 275, 640, 1_000);
        posts(&mut t, &mut now, 50, 640, 0);
        let c = t.carry(now).expect("calm");
        assert!(c.calm && c.queued <= MODEL_TARGET as usize, "{c:?}");
        assert_eq!(c.goal, MODEL_TARGET as usize);
        assert!(
            c.since_loud >= ONSET_QUIET && c.since_loud <= 32_000,
            "the silence so far: {c:?}"
        );
        // 12 s of silence, then 400 ms of a sound that queues 800 ms
        let mut t = Timeline::default();
        t.queue(800);
        now = 0;
        posts(&mut t, &mut now, 300, 640, 0);
        posts(&mut t, &mut now, 10, 640, 1_000);
        let c = t.carry(now).expect("kept up");
        assert_eq!((c.queued, c.goal, c.calm), (6_400, 12_800, false));
    }

    /// A machine and its pacer as the driver runs them, `us` of guest time a slice, its sound posted after each: it
    /// takes 2.5 times as long as real time in `slow` (guest time), two thirds of it elsewhere; loud in `loud`; a key
    /// at `key`. The gaps heard after the first second, and the time not made up by the end, microseconds.
    fn runs(
        us: u64,
        queue: u32,
        slow: std::ops::Range<u64>,
        loud: std::ops::Range<u64>,
        key: Option<u64>,
    ) -> (Vec<AudioGap>, u64) {
        let mut t = Timeline::default();
        t.queue(queue);
        runs_on(&mut t, us, slow, loud, key)
    }

    /// The same on a timeline of its own.
    fn runs_on(
        t: &mut Timeline,
        us: u64,
        slow: std::ops::Range<u64>,
        loud: std::ops::Range<u64>,
        key: Option<u64>,
    ) -> (Vec<AudioGap>, u64) {
        use ngfxe_host::pace::{PaceRule, Pacer};
        let mut p = Pacer::new(PaceRule::WINDOW, 1_000_000);
        p.anchor(0, 0);
        let (mut guest, mut now, mut key) = (0, 0, key);
        let mut gaps = Vec::new();
        while guest < slow.end + 10_000_000 {
            now += if slow.contains(&guest) { us * 5 / 2 } else { us * 2 / 3 };
            let v = if loud.contains(&guest) { 1_000 } else { 0 };
            guest += us;
            t.pcm(now, &vec![v; usize::try_from(us * 16 / 1_000).unwrap()]);
            p.set_debt(t.debt_us());
            if let Some(most) = t.room_us() {
                p.give_up(guest, now, most);
            }
            if key.take_if(|at| guest >= *at).is_some() {
                t.key(now);
            }
            now += p.pace(guest, now).unwrap_or(0);
            gaps.extend(t.gaps.drain(..).filter(|g| g.t >= 1_000_000));
        }
        (gaps, now.saturating_sub(guest))
    }

    /// In a call the machine makes up no more of a stall than its ring aims at: the sound made up doesn't lie in it, and
    /// the call is no further behind after it.
    #[test]
    fn what_is_made_up_after_a_stall_leaves_a_call_no_later() {
        for us in SLICES {
            for slow in [200_000, 600_000, 2_000_000] {
                let mut t = Timeline::default();
                t.queue(1_500);
                t.talk(0, true);
                let from = 3_000_000;
                let (gaps, _) = runs_on(&mut t, us, from..from + slow, 0..u64::MAX, None);
                let (aims, holds) = (t.ring.call_goal(), t.ring.fill);
                assert!(holds < aims + 2.0 * MODEL_TARGET, "{us} {slow}: {holds} of {aims}");
                assert!(
                    gaps.iter().all(|g| g.kind != AudioGap::MODEL_TRIM),
                    "{us} {slow}: {gaps:?}"
                );
            }
        }
    }

    #[test]
    fn a_call_holds_what_the_machine_needs_and_the_tune_after_it_its_queue() {
        let (mut t, mut now) = (Timeline::default(), 0);
        t.queue(1_500);
        posts(&mut t, &mut now, 25, 640, 0);
        t.talk(now, true);
        let word = |t: &mut Timeline, now: &mut u64| {
            posts(t, now, 40, 640, 1_000);
            let lag = t.sound_lag_us(*now).expect("a word plays") / 1_000;
            posts(t, now, 10, 640, 0);
            lag
        };
        let _ = word(&mut t, &mut now);
        let lag = word(&mut t, &mut now);
        assert!((220..=340).contains(&lag), "{lag} ms");
        assert_eq!(t.debt_us(), 300_000, "no more made up than it holds");
        // a key's tone is heard at once: the ring is cut, and the silence before it doesn't wait. The key let go isn't
        // said
        assert!(t.takes_key(true) && !t.takes_key(false));
        t.key(now);
        assert!(t.ring.fill <= MODEL_TARGET);
        posts(&mut t, &mut now, 14, 640, 0);
        assert!(t.ring.primed && t.ring.left(now) <= MODEL_TARGET, "{:?}", t.ring);
        posts(&mut t, &mut now, 10, 640, 0);
        assert!(t.ring.left(now) > 4_000.0, "{:?}", t.ring);
        // 500 ms with nothing: as much from then on
        now += 500_000;
        posts(&mut t, &mut now, 1, 640 + 8_000, 0);
        assert_eq!(t.debt_us(), 550_000);
        let _ = word(&mut t, &mut now);
        let lag = word(&mut t, &mut now);
        assert!((470..=590).contains(&lag), "{lag} ms");
        // over: the queue before it again, once what is left is played
        t.talk(now, false);
        posts(&mut t, &mut now, 25, 640, 0);
        assert_eq!(t.debt_us(), 1_500_000);
        t.gaps.clear();
        posts(&mut t, &mut now, 60, 640, 1_000);
        assert!(t.gaps.iter().any(|g| g.kind == AudioGap::MODEL_QUEUE_WAIT));
        // off, a call plays as everything else does
        t.queue(0);
        t.talk(now, true);
        assert!(!t.ring.call && t.takes_key(false));
    }

    /// The slices the tests run in, guest microseconds: a link's, a paced one, a full-speed one.
    const SLICES: [u64; 3] = [1_000, 4_000, 40_000];

    /// The time lost before a sound plays is not made up under it: a key then skips no more than the queue's length,
    /// and nothing of the sound is trimmed, whether the time went in long slices or in short ones.
    #[test]
    fn a_sound_that_begins_behind_real_time_is_no_further_behind_than_its_queue() {
        for (queue, slow) in [
            (1_500, 600_000),
            (1_500, 900_000),
            (1_500, 1_500_000),
            (400, 200_000),
            (400, 600_000),
        ] {
            for us in SLICES {
                let end = 1_000_000 + slow;
                let (gaps, _) = runs(
                    us,
                    queue,
                    1_000_000..end,
                    end - 100_000..u64::MAX,
                    Some(end + 6_000_000),
                );
                let trims: Vec<u32> = gaps
                    .iter()
                    .filter(|g| g.kind == AudioGap::MODEL_TRIM)
                    .map(|g| g.len / 1_000)
                    .collect();
                let what = format!("{trims:?} ({queue} ms queued, {slow} us slow, slices of {us} us)");
                assert_eq!(trims.len(), 1, "the key's own skip alone: {what}");
                // the queue less the target, a slice and the pacer's slack
                let most = queue - TARGET_MS + u32::try_from(us / 1_000).unwrap() + 2;
                assert!(trims[0] <= most, "over {most} ms: {what}");
            }
        }
    }

    /// A slow stretch under a queued sound is made up whole, as before: the cushion fills back to its level, and
    /// nothing is heard of it.
    #[test]
    fn a_slow_stretch_under_a_queued_sound_is_made_up_whole() {
        for us in SLICES {
            // 0.8 s at 0.4 of real time: 1.2 s behind by its end; the sound's own queue began before the first second
            let (gaps, lost) = runs(us, 1_500, 5_000_000..5_800_000, 500_000..u64::MAX, None);
            assert!(gaps.is_empty(), "{gaps:?}, slices of {us} us");
            // the cushion's own slice over its goal apart
            assert!(lost <= us, "{lost} us not made up, slices of {us} us");
        }
    }

    /// A slow stretch in a silence with no sound queued is made up whole, as before.
    #[test]
    fn a_slow_stretch_in_a_silence_is_made_up_whole() {
        for us in SLICES {
            let (_, lost) = runs(us, 1_500, 5_000_000..5_800_000, 0..0, None);
            assert!(lost <= 2_000, "{lost} us not made up, slices of {us} us");
        }
    }

    /// How far behind the machine may stay: no bound before a sound plays or in a silence with no cushion held; what
    /// the ring lacks to its goal while one plays, through its rests too while a cushion is held; little after a key,
    /// whose cut leaves the target.
    #[test]
    fn a_playing_ring_has_room_for_what_it_lacks_and_no_more() {
        let room = |t: &Timeline| t.room_us().map(|us| us / 1_000);
        let mut t = Timeline::default();
        t.queue(800);
        let mut now = 0;
        assert_eq!(room(&t), None, "nothing handed out yet");
        posts(&mut t, &mut now, 20, 640, 0);
        assert_eq!(room(&t), None, "a silence, no cushion held");
        posts(&mut t, &mut now, 19, 640, 1_000);
        assert_eq!(room(&t), None, "a queue still filling");
        posts(&mut t, &mut now, 10, 640, 1_000);
        assert_eq!(room(&t), Some(0), "the cushion whole");
        // half a second at half speed
        posts(&mut t, &mut now, 12, 320, 1_000);
        assert_eq!(room(&t), Some(240), "what the ring gave");
        posts(&mut t, &mut now, 10, 320, 0);
        assert_eq!(room(&t), Some(440), "a rest inside the sound");
        t.key(now);
        posts(&mut t, &mut now, 1, 640, 1_000);
        assert_eq!(room(&t), Some(0), "after a key: 50 ms left, and 40 ms made");
        posts(&mut t, &mut now, 8, 640, 0);
        assert_eq!(room(&t), None, "a silence again");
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
