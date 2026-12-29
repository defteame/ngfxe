// SPDX-License-Identifier: MPL-2.0

//! The sound's ring before the speakers, by every host's rules: the fill it aims at, and the queue (a sound after a
//! silence plays once the queue's length of it is queued, never right after a key; its cushion let go in a long
//! silence once the machine keeps up), and what stays queued after a run dry ([`Cover`]). The desktop's output keeps
//! them (`ngfxe-app-driver`'s `native::audio` and `native::resample`); the browser's worklet is their twin
//! (`@ngfxe/core`'s `audio-worklet.ts` and `audio-ring.ts`, via `gen ts`'s `SOUND_RING` and `AUDIO_QUEUES`); the
//! driver's census models them. What a listener hears of the ring is an [`AudioGap`](super::AudioGap) of a kind
//! (`GAP_KINDS`).
//!
//! The worklet reports to the web core on its port ([`report`]) at the places written here (`WORKLET_REPORT`,
//! `WORKLET_COUNTER`), and the core tells one put in place of another where its ring stands ([`carry`],
//! `WORKLET_CARRY`). Where the page may share memory the sound itself goes through a [`share`] (`WORKLET_SHARE`).

/// The phone's mixer rate, the ring's input, Hz.
pub const RATE: u32 = 16_000;
/// The fill the ring aims at, milliseconds of 16 kHz sound (measured `[C]`: a 30 ms target left 0.1 ms of margin under
/// load; `native::resample`).
pub const TARGET_MS: u32 = 50;
/// A sample this high is loud (of 32,768: -42 dBFS); one under it is silence for the queue's onsets, so a stray low
/// sample in a call's setup does not hold off the onset after it, but for [`SOFT`].
pub const QUIET: u16 = 256;
/// A sample under [`QUIET`] is no silence either once this many have been other than 0, those that were 0 taken off,
/// 16 kHz samples (20 ms): music at a low volume, a call's hum ([`Hearing`]).
pub const SOFT: u32 = 320;
/// A sound may begin faint: after a silence a sample above this is its onset already where the queue is armed and no key
/// came just before, so its beginning waits with the rest of it (-60 dBFS: above the codec path's filtered dither).
pub const FAINT: u16 = 32;
/// The silence before a loud sample that makes it an onset, 16 kHz samples (300 ms).
pub const ONSET_QUIET: u64 = 4_800;
/// No onset this long after a key on the wall clock, in microseconds.
pub const KEY_HOLDOFF_US: u64 = 300_000;
/// Protect the same interval in the incoming sound too. When the machine falls behind, a key's
/// response can arrive after the wall interval and would otherwise wait for the queue as well.
pub const KEY_HOLDOFF_SAMPLES: usize = (KEY_HOLDOFF_US * RATE as u64 / 1_000_000) as usize;
/// What a key leaves queued of a held cushion, milliseconds: the target, so the key's own sound (or the sound it stops)
/// is heard at once. A run may set more ([`crate::protocol::Command::AudioQueue`]'s `floor_ms`): the cushion it keeps
/// then rides out a slow stretch right after the key (a camera's photo), and the key's sound comes that much later.
pub const KEY_FLOOR_MS: u32 = TARGET_MS;
/// The queue's cushion goes once the machine keeps up: for this long, microseconds, no run dry, no resync's trim, no
/// stall, and while a cushion is held its fill within [`STEADY_BAND_PCT`] of the goal (lower, the machine fell behind;
/// higher, it is catching up: a pacing debt paid back); a key's cut is the person's, not the machine's. Then, past the
/// first [`DRAIN_SILENCE`] of a silence in the sound as made, the rest of the silence is not kept while the ring holds
/// more than its target, the goal following the fill down only while it drains (so a silence cut short leaves the
/// cushion there), and the sound after it is back in step with the picture; no sound after a silence queues again (it
/// plays at once) until the machine stops keeping up, which arms the queue again. Ten seconds: a row with a slow second
/// every few (a camera's photos) never lets its cushion go, so its slow seconds never run dry.
pub const DRAIN_CALM_US: u64 = 10_000_000;
/// The fill a held cushion keeps while the machine keeps up, percent of the goal: lower and higher, unsteady.
pub const STEADY_BAND_PCT: (u32, u32) = (75, 125);
/// The machine fell behind lately if it ran dry this often within [`DRAIN_CALM_US`] ([`Behind`]).
pub const BEHIND_DRIES: usize = 3;
/// How fast a [`Cover`] goes once it isn't needed, parts per million of the sound played: less than the resampler's
/// 0.5 %, so the fill follows it down unheard (0.24 s in a minute).
pub const COVER_EASE_PPM: u32 = 4_000;
/// A sound that ran dry twice within [`AGAIN_WITHIN_US`] goes on once this much of it is queued, milliseconds, not the
/// target's worth: a machine that goes on stopping is heard as a few stops, not as many (reckoned from the recorded
/// paces of phones' music: a quarter of the stops, the same silence in all).
pub const AGAIN_MS: u32 = 200;
/// So soon after the last run dry another one is the same machine's, microseconds.
pub const AGAIN_WITHIN_US: u64 = 5_000_000;
/// The silence kept whole before the cushion's drain starts, 16 kHz samples (1 s): a rest shorter than this, inside a
/// tune or between words, keeps its length.
pub const DRAIN_SILENCE: u64 = 16_000;
/// The cushion an adaptive queue arms, milliseconds, unless a run sets another
/// ([`crate::protocol::Command::AudioQueue`]'s `adaptive`): the sound plays at once, in step with the picture, while
/// the machine keeps up; the first run dry, trim or stall arms the queue (that gap is heard once), the next sound
/// after a silence queues this much, and the cushion goes again in the next long silence once the machine keeps up
/// ([`DRAIN_CALM_US`]).
pub const ADAPTIVE_ARMED_MS: u32 = 1_500;
/// The queue lengths offered, milliseconds: off, then four lengths. One launcher setting (the desktop's `audio.toml`,
/// the browser's storage); the ring's room is sized for the longest.
pub const QUEUES_MS: [u32; 5] = [0, 400, 800, 1_500, 2_000];

/// Tells a silence from a soft place in a sound that goes on, sample by sample as they come: only a silence makes the
/// loud sample after it an onset, unless the machine fell behind lately ([`Behind`]). The worklet's `hears` is its twin.
#[derive(Copy, Clone, Debug)]
pub struct Hearing {
    /// The samples other than 0, less those that were 0, from 0 to twice [`SOFT`].
    soft: u32,
    /// The samples since the last one that was no silence.
    silent: u64,
    /// A silence of [`ONSET_QUIET`] came since the last loud sample.
    rested: bool,
}

impl Default for Hearing {
    fn default() -> Self {
        Hearing {
            soft: 0,
            silent: 0,
            rested: true,
        }
    }
}

impl Hearing {
    /// The next sample came in, `level` its magnitude (of two channels the larger).
    pub fn sample(&mut self, level: u16) {
        self.soft = if level == 0 {
            self.soft.saturating_sub(1)
        } else {
            (self.soft + 1).min(2 * SOFT)
        };
        if level >= QUIET || (level != 0 && self.soft >= SOFT) {
            self.silent = 0;
        } else {
            self.silent += 1;
            self.rested |= self.silent >= ONSET_QUIET;
        }
    }

    /// That sample was loud: whether a silence came since the last loud one.
    pub fn loud(&mut self) -> bool {
        std::mem::replace(&mut self.rested, false)
    }

    /// Whether a silence came since the last loud sample.
    #[must_use]
    pub fn rested(&self) -> bool {
        self.rested
    }

    /// The samples since the last one that was no silence.
    #[must_use]
    pub fn silent(&self) -> u64 {
        self.silent
    }
}

/// Whether the machine fell behind lately: [`BEHIND_DRIES`] run drys within [`DRAIN_CALM_US`], or a held cushion so short
/// that it would have run dry at the target. A soft place then counts as a silence, for its wait buys a cushion that
/// saves more run drys. Microseconds, by any one clock.
#[derive(Copy, Clone, Debug, Default)]
pub struct Behind {
    /// The last run drys, the oldest first.
    dries: [Option<u64>; BEHIND_DRIES],
}

impl Behind {
    /// The ring ran dry.
    pub fn ran_dry(&mut self, at: u64) {
        self.dries.rotate_left(1);
        self.dries[BEHIND_DRIES - 1] = Some(at);
    }

    /// A held cushion was short of its goal by more than the target.
    pub fn short(&mut self, at: u64) {
        self.dries = [Some(at); BEHIND_DRIES];
    }

    /// Since when it counts as behind.
    #[must_use]
    pub fn since(&self) -> Option<u64> {
        self.dries[0]
    }

    /// Whether it fell behind in the time before `now`.
    #[must_use]
    pub fn lately(since: Option<u64>, now: u64) -> bool {
        since.is_some_and(|at| now.saturating_sub(at) < DRAIN_CALM_US)
    }
}

/// What stays queued past the target after a run dry inside a sound: as much as the run dry was long, so the next one
/// like it isn't heard. A machine a little too slow for a phone's music stops for a tenth of a second again and again,
/// and makes the lost time up each time; without a cover that sound is trimmed, and the next stop finds the ring as
/// low.
///
/// Nothing waits for it. The ring is primed at its target as ever, and only what the machine makes up afterwards stays.
/// It is at most the queue's length with the target, so none with the queue off, and none in a call, whose other side
/// would be heard that much later. It goes where a sound after a silence begins (that one has the queue), at a key, at
/// a flush, and by [`COVER_EASE_PPM`] once [`DRAIN_CALM_US`] passed in which the ring would not have run dry without
/// it. The worklet's `cover` is its twin.
///
/// A sound that runs dry a second time within [`AGAIN_WITHIN_US`] is primed at [`AGAIN_MS`] ([`Cover::again`]), at most
/// the queue's length; not in a call either, and not after a key. 16 kHz samples, and microseconds by any one clock.
#[derive(Copy, Clone, Debug, Default)]
pub struct Cover {
    /// The samples past the target.
    past: f64,
    /// Since when it wasn't needed.
    spare_from: u64,
    /// The last run dry.
    dry_at: Option<u64>,
    /// The fill the ring waits for after it; 0: the target's.
    again: f64,
}

impl Cover {
    /// The samples past the target the ring aims at.
    #[must_use]
    pub fn past(&self) -> f64 {
        self.past
    }

    /// The fill the ring waits for before it plays again, if that is more than its goal.
    #[must_use]
    pub fn again(&self) -> f64 {
        self.again
    }

    /// The ring ran dry at `now`: `most` is what it may wait for, its queue's length inside a sound, 0 in a silence and
    /// in a call.
    pub fn runs_dry(&mut self, now: u64, most: f64) {
        let soon = self.dry_at.is_some_and(|at| now.saturating_sub(at) < AGAIN_WITHIN_US);
        self.again = if soon {
            f64::from(RATE * AGAIN_MS / 1_000).min(most)
        } else {
            0.0
        };
        self.dry_at = Some(now);
    }

    /// A key: its sound waits for the ring's goal alone.
    pub fn at_once(&mut self) {
        self.again = 0.0;
    }

    /// The ring is primed again at `now`, `lost` samples of silence heard inside a sound; its queue holds `queue`.
    pub fn ran_dry(&mut self, now: u64, lost: f64, queue: f64) {
        let most = queue - f64::from(RATE * TARGET_MS / 1_000);
        self.past = self.past.max(lost).min(most.max(0.0));
        self.spare_from = now;
    }

    /// `n` samples play from `now` on, `fill` queued.
    pub fn plays(&mut self, now: u64, fill: f64, n: f64) {
        if fill < self.past {
            self.spare_from = now;
        } else if now.saturating_sub(self.spare_from) >= DRAIN_CALM_US {
            self.keep(self.past - n * f64::from(COVER_EASE_PPM) / 1e6);
        }
    }

    /// No more than `most` samples stay past the target.
    pub fn keep(&mut self, most: f64) {
        self.past = self.past.min(most.max(0.0));
    }
}

pub mod report {
    //! The audio worklet's reports on its port, a `Float64Array` each, told apart by the first number: its counters
    //! ([`COUNTERS`], each at its place below, [`LEN`] numbers in all), or the gaps a listener heard since the last
    //! report ([`GAPS`], then three numbers per gap: its start in `Date.now()` milliseconds, its length in
    //! microseconds, its kind).

    /// A report of the worklet's counters.
    pub const COUNTERS: u8 = 1;
    /// A report of the gaps a listener heard.
    pub const GAPS: u8 = 2;
    /// The `AudioContext`'s rate, Hz.
    pub const RATE: usize = 1;
    /// Render quanta that found the ring empty after it had been primed.
    pub const UNDERRUN_EVENTS: usize = 2;
    /// Output samples those quanta filled with silence.
    pub const UNDERRUN_SAMPLES: usize = 3;
    /// The ring's fill at the last quantum, 16 kHz samples.
    pub const FILL: usize = 4;
    /// The fill the resampler steers toward.
    pub const TARGET: usize = 5;
    /// The resampler's steering, parts per million.
    pub const STEER_PPM: usize = 6;
    /// Samples dropped because the ring was full.
    pub const OVERFLOW: usize = 7;
    /// Samples the ring was given.
    pub const RECEIVED: usize = 8;
    /// Samples dropped on purpose to bound the latency.
    pub const FLUSHED: usize = 9;
    /// The resynchronisations after a stall (the fill past twice the target trimmed).
    pub const TRIMS: usize = 10;
    /// The samples they dropped.
    pub const TRIMMED: usize = 11;
    /// A counters report's numbers, its kind among them.
    pub const LEN: usize = 12;
}

pub mod carry {
    //! The ring of an output put in place of another while the machine keeps up, as the core gives it to the new
    //! worklet before anything else: a `Float64Array`, each number at its place below, then the sound still to play.

    /// The fill the ring primes to, 16 kHz samples.
    pub const GOAL: usize = 0;
    /// The input samples between the last loud one and the sound that follows.
    pub const SINCE_LOUD: usize = 1;
    /// 1: the cushion let go, so no sound after a silence queues until the machine stops keeping up.
    pub const CALM: usize = 2;
    /// 1: the queue is adaptive.
    pub const ADAPTIVE: usize = 3;
    /// 1: a silence came since the last loud sample.
    pub const RESTED: usize = 4;
    /// The numbers in all.
    pub const LEN: usize = 5;
}

pub mod share {
    //! The sound handed to the worklet in shared memory, where the page may share it (cross-origin isolated). A hundred
    //! messages a second to a worklet cost a browser more than their sound: Firefox keeps something of each until the
    //! page goes (measured: 5 MB a minute).
    //!
    //! A `SharedArrayBuffer` of [`LEN`] bytes, which the page makes for each sink: [`HEAD`] bytes with the 32-bit words
    //! below, then [`SLOTS`] slots of [`SLOT`] bytes. A slot holds a PCM message's length, the count of messages the core
    //! had posted on the port before it (32 bits each), and the message as the port would carry it ([`SLOT_HEAD`]). The
    //! core writes. The worklet reads before each quantum and before each message it takes from the port, every slot
    //! whose messages before it are taken, so all is taken in the order it was sent.
    //!
    //! Everything but the sound goes on the port, and so does sound that finds no free slot: a context that stands still
    //! reads nothing, and that message makes the worklet read. The core never waits.

    /// The bytes before the first slot.
    pub const HEAD: usize = 64;
    /// The slots, a power of two.
    pub const SLOTS: u32 = 64;
    /// A slot's bytes: 31 ms of two channels' sound, longer than the driver's messages.
    pub const SLOT: usize = 2_048;
    /// The bytes of a slot before its message.
    pub const SLOT_HEAD: usize = 8;
    /// The bytes in all.
    pub const LEN: usize = HEAD + SLOTS as usize * SLOT;
    /// The word that counts the slots written, by the core.
    pub const WRITTEN: u32 = 0;
    /// The word that counts the slots read, by the worklet.
    pub const READ: u32 = 1;
    /// The word the worklet sets to 1 once it has the memory.
    pub const READY: u32 = 2;

    /// Where the next message goes, `len` bytes long, in bytes from the start: the slot after the `written` ones, if
    /// it is free and the message fits. The counts wrap.
    #[must_use]
    pub fn slot(written: u32, read: u32, len: usize) -> Option<usize> {
        (written.wrapping_sub(read) < SLOTS && len <= SLOT - SLOT_HEAD)
            .then_some(HEAD + (written % SLOTS) as usize * SLOT)
    }

    #[cfg(test)]
    mod tests {
        use super::{HEAD, LEN, SLOT, SLOT_HEAD, SLOTS, slot};

        #[test]
        fn the_sound_goes_into_the_next_free_slot() {
            assert_eq!(slot(0, 0, 336), Some(HEAD));
            assert_eq!(slot(SLOTS + 1, SLOTS, 336), Some(HEAD + SLOT));
            let last = slot(SLOTS - 1, 0, SLOT - SLOT_HEAD).expect("a free slot");
            assert_eq!(last + SLOT, LEN);
            assert_eq!(slot(SLOTS, 0, 336), None, "none is free");
            assert_eq!(slot(0, 0, SLOT - SLOT_HEAD + 1), None, "too long");
            // the counts wrap, the slots with them
            assert_eq!(slot(0, u32::MAX, 336), Some(HEAD));
            assert_eq!(slot(u32::MAX, u32::MAX, 336), Some(LEN - SLOT));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AGAIN_WITHIN_US, Cover, DRAIN_CALM_US};

    #[test]
    fn a_cover_is_the_longest_run_dry_and_goes_once_it_is_not_needed() {
        let past = |c: &Cover| c.past().round() as u32;
        let mut c = Cover::default();
        c.plays(0, 0.0, 128.0);
        assert_eq!(past(&c), 0, "none without a run dry");
        c.ran_dry(0, 1_600.0, 24_000.0);
        c.ran_dry(1_000_000, 800.0, 24_000.0);
        assert_eq!(past(&c), 1_600, "the longest");
        // needed at five seconds, so kept until fifteen
        let mut now = 1_000_000;
        while now < 15_000_000 {
            c.plays(now, if now == 5_000_000 { 1_599.0 } else { 2_400.0 }, 160.0);
            now += 10_000;
        }
        assert_eq!(past(&c), 1_600);
        // then 0.4 % of what is played
        for _ in 0..1_000 {
            c.plays(now, 2_400.0, 160.0);
            now += 10_000;
        }
        assert_eq!(past(&c), 960);
        c.plays(now + DRAIN_CALM_US, 2_400.0, 1e9);
        assert_eq!(past(&c), 0, "never under the target");
        // at most the queue's length with the target, and none with the queue off
        for (queue, most) in [(6_400.0, 5_600), (0.0, 0)] {
            let mut c = Cover::default();
            c.ran_dry(0, 9_000.0, queue);
            assert_eq!(past(&c), most);
        }
        // a key's cut
        c.ran_dry(now, 1_600.0, 24_000.0);
        c.keep(400.0);
        assert_eq!(past(&c), 400);
        c.keep(-1.0);
        assert_eq!(past(&c), 0);
    }

    #[test]
    fn a_sound_that_runs_dry_again_waits_for_more() {
        let mut c = Cover::default();
        let mut dry = |now: u64, most: f64| {
            c.runs_dry(now, most);
            c.again() as u32
        };
        assert_eq!(dry(0, 24_000.0), 0, "the first plays on at the target");
        assert_eq!(dry(AGAIN_WITHIN_US - 1, 24_000.0), 3_200);
        assert_eq!(dry(2 * AGAIN_WITHIN_US, 24_000.0), 0, "long after the last");
        assert_eq!(dry(2 * AGAIN_WITHIN_US + 1, 1_600.0), 1_600, "at most the queue");
        assert_eq!(dry(2 * AGAIN_WITHIN_US + 2, 0.0), 0, "a silence, a call");
        assert_eq!(dry(2 * AGAIN_WITHIN_US + 3, 24_000.0), 3_200);
        c.at_once();
        assert_eq!(c.again() as u32, 0, "a key");
    }
}
