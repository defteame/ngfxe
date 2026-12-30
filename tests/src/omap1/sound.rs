// SPDX-License-Identifier: MPL-2.0

//! What is said into a phone with an application engine, and what is heard from it.
//!
//! [`Voice`] is a tone at the microphone, 800 Hz, pushed as an app pushes the host's, in a [`Rhythm`]. [`Ear`] is what
//! the phone plays, both its processors' sound as an app gets it, judged by the measures of the 7610's trials: the
//! blocks of 10 ms that carry the tone ([`Ear::toned`], `wd2_recorder`'s), and the blocks loud enough to be heard
//! ([`Ear::heard`], `wd2_network`'s). A phone held to the ear plays a little of its own microphone too, the side tone,
//! which alone is loud enough for that. So of a voice that is sent back only what comes once the microphone has been
//! silent for a while counts ([`Ear::heard_back`]), and the voice of a call is short enough for the two to stand apart
//! ([`CALLING`]).

use ngfxe_emu_proto::api::Command;
use ngfxe_testkit::trial::Failed;

use crate::analysis::sin;
use crate::phone::Phone;
use crate::soak::SECOND;

/// The rate of what [`Ear`] keeps.
const RATE: u64 = ngfxe_part_audio::AUDIO_RATE as u64;
/// The microphone's rate.
const MIC_HZ: u64 = 8_000;
/// Steps between two pushes: an app's come every 20 ms.
const PUSH: u64 = SECOND / 50;
/// The tone, Hz: inside the telephone band.
const TONE_HZ: f64 = 800.0;
/// Its level, of full scale.
const TONE_LEVEL: f64 = 12_000.0;

/// How somebody speaks: for how long, and from one beginning to the next, in the microphone's samples.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    on: u64,
    every: u64,
}

/// Into a recorder: 0.4 s of each second, as in `wd2_recorder`.
pub const DICTATING: Rhythm = Rhythm {
    on: MIC_HZ * 2 / 5,
    every: MIC_HZ,
};
/// Into a call that sends it back: 0.1 s of each half second. The side tone is over 60 ms after the voice; what the echo
/// test sends back begins 290 ms after the voice began and is over before the next \[C:run\]. With [`DICTATING`] it
/// would begin while the voice is still on.
pub const CALLING: Rhythm = Rhythm {
    on: MIC_HZ / 10,
    every: MIC_HZ / 2,
};

/// The tone's strength in a block of 10 ms for the block to carry it, as in `wd2_recorder` \[S\].
const PLAYED_LEVEL: f64 = 1_000.0;
/// A recording's playback is listened to for so long ...
pub const PLAYED: u64 = 6 * SECOND;
/// ... and more blocks than these carry the tone where at least 5 s of it are played whole: with one second of five
/// missing there are fewer.
pub const PLAYED_BLOCKS: usize = 160;

/// A call is judged over so long, two of the far end's tunes, as in `wd2_network` ...
pub const TALK: u64 = 4 * SECOND;
/// ... a block of 10 ms counts as heard above this RMS \[S\] ...
const HEARD_RMS: f64 = 100.0;
/// ... and more than these are heard in every [`TALK`].
pub const HEARD: usize = 50;

/// How long after the voice the side tone of it may last: between its end and the beginning of what is sent back, 60 and
/// 190 ms after the voice of [`CALLING`] \[C:run\].
const AFTER: u64 = SECOND * 3 / 20;

/// Somebody at the microphone.
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    rhythm: Rhythm,
    /// The step it began at.
    from: u64,
    /// The samples given so far.
    given: u64,
}

impl Voice {
    /// It begins now, in `rhythm`.
    #[must_use]
    pub fn new(p: &Phone, rhythm: Rhythm) -> Voice {
        Voice {
            rhythm,
            from: p.at(),
            given: 0,
        }
    }

    /// Runs `p` for `steps`, the tone at its microphone; `ear` hears what it plays meanwhile. A phone that doesn't
    /// listen takes in none of it.
    ///
    /// # Errors
    ///
    /// As [`Phone::run_to`]'s.
    pub fn speaks(&mut self, p: &mut Phone, ear: &mut Ear, steps: u64) -> Result<(), Failed> {
        let to = p.at() + steps;
        while p.at() < to {
            let due = (p.at() + PUSH - self.from) * MIC_HZ / SECOND;
            let samples = (self.given..due).map(|n| self.rhythm.sample(n)).collect();
            self.given = due;
            p.give(Command::MicPcm {
                rate: MIC_HZ as u32,
                channels: 1,
                samples,
            });
            p.run_to((p.at() + PUSH).min(to))?;
            ear.take(p);
        }
        Ok(())
    }
}

impl Rhythm {
    /// The voice's `n`th sample.
    fn sample(self, n: u64) -> i16 {
        let n = n % self.every;
        if n >= self.on {
            return 0;
        }
        let t = n as f64 / MIC_HZ as f64;
        (TONE_LEVEL * sin(2.0 * core::f64::consts::PI * TONE_HZ * t)) as i16
    }
}

/// What a phone plays.
#[derive(Clone, Debug)]
pub struct Ear {
    /// The step it listens from.
    from: u64,
    pcm: Vec<i16>,
}

impl Ear {
    /// It listens from now on: what `p` played before is forgotten.
    #[must_use]
    pub fn new(p: &mut Phone) -> Ear {
        let mut ear = Ear {
            from: p.at(),
            pcm: Vec::new(),
        };
        ear.take(p);
        ear.pcm.clear();
        ear
    }

    /// Takes what `p` has played since the last time.
    pub fn take(&mut self, p: &mut Phone) {
        p.f.s.drain_audio(&mut self.pcm);
    }

    /// Runs `p` for `steps`, and takes what it plays.
    ///
    /// # Errors
    ///
    /// As [`Phone::run_to`]'s.
    pub fn listens(&mut self, p: &mut Phone, steps: u64) -> Result<(), Failed> {
        p.on(steps)?;
        self.take(p);
        Ok(())
    }

    /// The blocks of 10 ms that carry the voice's tone, and the strongest block's strength.
    #[must_use]
    pub fn toned(&self) -> (usize, f64) {
        let levels = self.pcm.chunks_exact((RATE / 100) as usize).map(tone_in);
        levels.fold((0, 0.0), |(n, most), l| {
            (n + usize::from(l > PLAYED_LEVEL), most.max(l))
        })
    }

    /// The fewest blocks of 10 ms heard in one whole [`TALK`], and the loudest block's RMS.
    #[must_use]
    pub fn heard(&self) -> (usize, f64) {
        self.heard_where(|_| true)
    }

    /// As [`Ear::heard`], of the blocks alone that come once `voice` has been silent for longer than its side tone lasts.
    #[must_use]
    pub fn heard_back(&self, voice: &Voice) -> (usize, f64) {
        let [on, every] = [voice.rhythm.on, voice.rhythm.every].map(|n| n * SECOND / MIC_HZ);
        self.heard_where(|step| step.saturating_sub(voice.from) % every >= on + AFTER)
    }

    /// As [`Ear::heard`], of the blocks alone that begin at a step `counts` holds for.
    fn heard_where(&self, counts: impl Fn(u64) -> bool) -> (usize, f64) {
        let (block, talk) = ((RATE / 100) as usize, (RATE * TALK / SECOND) as usize);
        let (mut fewest, mut loudest) = (None, 0.0f64);
        for (n, sound) in self.pcm.chunks(talk).enumerate() {
            // the last one may be a block short: the sound of the last steps is on its way still
            if sound.len() + block < talk {
                break;
            }
            let mut heard = 0;
            for (k, b) in sound.chunks_exact(block).enumerate() {
                let rms = rms_of(b);
                if rms > HEARD_RMS && counts(self.from + n as u64 * TALK + k as u64 * (SECOND / 100)) {
                    loudest = loudest.max(rms);
                    heard += 1;
                }
            }
            fewest = Some(fewest.map_or(heard, |f: usize| f.min(heard)));
        }
        (fewest.unwrap_or(0), loudest)
    }
}

/// The tone's strength in `x` (Goertzel), half its amplitude, as `wd2_recorder` takes it.
#[allow(
    clippy::disallowed_methods,
    reason = "the tone's level in the phone's sound: a test's analysis in floating point, never the machine's"
)]
fn tone_in(x: &[i16]) -> f64 {
    let c = 2.0 * (2.0 * core::f64::consts::PI * TONE_HZ / RATE as f64).cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &v in x {
        (s1, s2) = (f64::from(v) + c * s1 - s2, s1);
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt() / x.len() as f64
}

/// The level of `x`, RMS.
fn rms_of(x: &[i16]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
}
