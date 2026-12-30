// SPDX-License-Identifier: MPL-2.0

//! The phone's sound made longer where the machine is too slow for it, its pitch as it was: a ring or a voice is whole
//! and slow, in place of torn. Between the ring and the resampler ([`crate::native::resample`]), 16 kHz frames in and
//! out, on a host that asks for it ([`crate::native::Options::stretches_sound`]).
//!
//! - **Until the ring is empty while a sound plays, nothing changes**: every frame passes as it came, when it came, and
//!   nothing is held back. Only a frame that isn't there, where the output would fall silent, sets it to work.
//! - Then the sound goes on in blocks of [`BLOCK`]. The first begins a little way back in what was played, where that is
//!   most like the end the sound came to. Each later one begins some way back from where the one before it ended,
//!   further the less there is queued, at the most similar place within [`SEARCH`], and is faded into over [`FADE`]
//!   (synchronous overlap-add with a fixed step out).
//! - The share of new sound in a block follows what is queued against [`FULL`], so it settles at the machine's own
//!   speed: at 60 % of full speed 72 ms are queued and a block has 60 % of new sound.
//! - Once the machine has caught up ([`UP`]), what is queued past the output's own target is taken in a little faster
//!   than it was made ([`TAKING_IN`]), and the frames pass as they came again.
//! - The phone's silence between a key and its tone is not made longer ([`Stretch::hurry`]): the tone comes at once.
//! - Where nothing comes at all the last block fades over some of its kind ([`STILL`]), and the ring has run dry as
//!   without this.

use rtrb::Consumer;

use crate::native::audio::TARGET;

type Frame = [i16; 2];

/// A block, 30 ms.
const BLOCK: usize = 480;
/// The fade from one block into the next, 10 ms: the length two places are compared over, too.
const FADE: usize = 160;
/// How far around its place a block's beginning is looked for, 10 ms each way: a period of 50 Hz in all.
const SEARCH: usize = 160;
/// What is queued when a block is all new sound, 120 ms.
const FULL: usize = 1_920;
/// The machine keeps up again when this share of [`FULL`] is queued, over some blocks.
const UP: f64 = 0.98;
/// The weight of the newest block in what is queued over some blocks (0.3 s).
const LEVEL: f64 = 0.1;
/// The share of new sound in a block while the machine is behind, the least and the most.
const SHARE: (f64, f64) = (0.25, 1.5);
/// The least share while what is queued too much is taken in.
const TAKING_IN: f64 = 1.1;
/// What was played is kept this long, 60 ms: the furthest a block begins back.
const BEHIND: usize = 960;
/// After so many blocks without a new frame the sound fades, and after so many it has run dry.
const STILL: (u32, u32) = (4, 12);

/// What it does with the frames.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
enum Way {
    /// They pass as they come.
    #[default]
    Passes,
    /// The machine is behind; the frames queued, over some blocks.
    Behind(f64),
    /// It has caught up, and what is queued past the target is taken in.
    TakesIn,
}

/// The sound between the ring and the resampler.
#[derive(Debug, Default)]
pub(crate) struct Stretch {
    way: Way,
    /// What was played last, then what was taken from the ring and is to come.
    kept: Vec<Frame>,
    /// Where in it the sound goes on.
    at: usize,
    /// The block being played, and how far it is.
    block: Vec<Frame>,
    played: usize,
    /// How far from its place the last block began: made good by the next one's place, so that the share of new sound is
    /// kept whatever places are alike.
    off: isize,
    /// Blocks since a new frame came.
    still: u32,
    /// A key's tone is to come and the phone is silent before it: a ring run dry is left so.
    hurries: bool,
}

impl Stretch {
    /// Nothing played yet; what it keeps fits without another allocation, which an output's callback is not to make.
    pub(crate) fn new() -> Stretch {
        Stretch {
            kept: Vec::with_capacity(4 * BEHIND),
            block: Vec::with_capacity(BLOCK),
            ..Stretch::default()
        }
    }

    /// The frames taken from the ring and not played yet.
    pub(crate) fn queued(&self) -> usize {
        self.block.len() - self.played + self.kept.len() - self.at
    }

    /// Whether it is at work: the frames played are not the ring's next.
    pub(crate) fn works(&self) -> bool {
        self.way != Way::Passes || self.queued() > 0
    }

    /// Everything dropped: a pause, a flush, another sound.
    pub(crate) fn clear(&mut self) {
        self.way = Way::Passes;
        self.kept.clear();
        self.at = 0;
        self.block.clear();
        self.played = 0;
        self.off = 0;
        self.still = 0;
    }

    /// What was taken and not played yet is dropped, and the sound goes on with the ring's next: a key's is heard at once.
    pub(crate) fn cut(&mut self) {
        self.at = self.at.saturating_sub(self.block.len() - self.played);
        self.kept.truncate(self.at);
        self.block.clear();
        self.played = 0;
        self.off = 0;
    }

    /// The phone has been silent for `silence` frames taken from the ring, a key's tone to come (0: none is): once that is
    /// all there is to play it is dropped, and the frames pass as they come until the tone begins.
    pub(crate) fn hurry(&mut self, silence: usize) {
        self.hurries = silence >= BLOCK;
        if self.hurries && self.way != Way::Passes && silence >= self.queued() {
            self.cut();
            self.way = Way::Passes;
        }
    }

    /// The next frame; `None`: the sound has run dry. `taken` is told each frame that leaves the ring.
    pub(crate) fn frame(&mut self, ring: &mut Consumer<Frame>, taken: &mut impl FnMut(Frame)) -> Option<Frame> {
        if self.played == self.block.len() {
            if self.way == Way::Passes {
                if let Some(f) = self.pass(ring, taken) {
                    return Some(f);
                }
                if self.hurries || !self.first() {
                    self.clear();
                    return None;
                }
            } else if !self.next(ring, taken) {
                if self.way != Way::Passes {
                    self.clear();
                    return None;
                }
                return self.frame(ring, taken);
            }
        }
        let f = self.block[self.played];
        self.played += 1;
        Some(f)
    }

    /// A frame as it came; `None`: there is none.
    fn pass(&mut self, ring: &mut Consumer<Frame>, taken: &mut impl FnMut(Frame)) -> Option<Frame> {
        if self.at == self.kept.len() {
            let f = ring.pop().ok()?;
            taken(f);
            self.kept.push(f);
        }
        let f = self.kept[self.at];
        self.at += 1;
        if self.at >= 2 * BEHIND {
            self.forget();
        }
        Some(f)
    }

    /// The first block, with nothing queued: from where the sound was most like the end it has come to, what is left
    /// between the two taken away over a fade. `false`: too little was played to go back to.
    fn first(&mut self) -> bool {
        let end = self.kept.len();
        let Some(last) = end.checked_sub(BLOCK + FADE).filter(|l| *l >= FADE) else {
            return false;
        };
        let place = last.saturating_sub(SEARCH).max(FADE);
        let from = self.alike(end - FADE, place - FADE, last - FADE) + FADE;
        let apart: [i32; 2] =
            core::array::from_fn(|c| i32::from(self.kept[end - 1][c]) - i32::from(self.kept[from - 1][c]));
        self.block.clear();
        self.played = 0;
        for i in 0..BLOCK {
            let left = FADE.saturating_sub(i) as i32;
            let f = self.kept[from + i];
            self.block.push(core::array::from_fn(|c| {
                let v = i32::from(f[c]) + apart[c] * left / FADE as i32;
                v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
            }));
        }
        self.at = from + BLOCK;
        self.off = 0;
        self.still = 0;
        self.way = Way::Behind(0.0);
        true
    }

    /// Makes the next block; `false`: there is none, the frames passing again or the sound run dry.
    fn next(&mut self, ring: &mut Consumer<Frame>, taken: &mut impl FnMut(Frame)) -> bool {
        self.block.clear();
        self.played = 0;
        let there = self.kept.len() - self.at + ring.slots();
        let share = match &mut self.way {
            Way::Behind(level) => {
                *level += (there as f64 - *level) * LEVEL;
                if *level >= FULL as f64 * UP {
                    self.way = Way::TakesIn;
                }
                (there as f64 / FULL as f64).clamp(SHARE.0, SHARE.1)
            }
            Way::TakesIn if there <= TARGET + TARGET / 4 => {
                self.way = Way::Passes;
                return false;
            }
            Way::TakesIn | Way::Passes => (there as f64 / FULL as f64).clamp(TAKING_IN, SHARE.1),
        };
        self.step(share, ring, taken)
    }

    /// A block with the share `share` of new sound.
    fn step(&mut self, share: f64, ring: &mut Consumer<Frame>, taken: &mut impl FnMut(Frame)) -> bool {
        let before = self.kept.len();
        let wanted = (self.at + (BLOCK as f64 * share) as usize).saturating_add_signed(-self.off);
        self.take(wanted + SEARCH + FADE, ring, taken);
        self.still = if self.kept.len() > before || ring.slots() > 0 {
            0
        } else {
            self.still + 1
        };
        // the furthest a block can begin, its end and the next fade there
        let Some(last) = self.kept.len().checked_sub(BLOCK + FADE) else {
            return false;
        };
        if self.still >= STILL.1 || self.at + FADE > self.kept.len() {
            return false;
        }
        let place = wanted.saturating_sub(BLOCK).min(last);
        let from = self.alike(self.at, place, last);
        self.off = from as isize - place as isize;
        for i in 0..FADE {
            let (old, new) = (self.kept[self.at + i], self.kept[from + i]);
            let k = (i as i32 * 2 + 1) * 64 / FADE as i32; // of 128
            self.block.push(core::array::from_fn(|c| {
                ((i32::from(old[c]) * (128 - k) + i32::from(new[c]) * k) / 128) as i16
            }));
        }
        self.block.extend_from_slice(&self.kept[from + FADE..from + BLOCK]);
        self.at = from + BLOCK;
        // nothing new for a while: the same place over and over, ever softer
        if self.still > STILL.0 {
            let k = (STILL.1 - self.still) as i32;
            let of = (STILL.1 - STILL.0) as i32;
            for s in self.block.iter_mut().flatten() {
                *s = (i32::from(*s) * k / of) as i16;
            }
        }
        self.forget();
        true
    }

    /// Where within [`SEARCH`] of `place`, no further than `last`, the sound over a fade's length is most like the one at
    /// `here`: the highest correlation for its loudness, of equal ones the nearest.
    fn alike(&self, here: usize, place: usize, last: usize) -> usize {
        let mid = |f: &Frame| i64::from((i32::from(f[0]) + i32::from(f[1])) / 2);
        let here = &self.kept[here..here + FADE];
        let mut best = (f64::MIN, place);
        let around = (0..=SEARCH).flat_map(|d| [place.checked_sub(d), Some(place + d)]);
        for from in around.flatten().filter(|from| *from <= last) {
            let there = &self.kept[from..from + FADE];
            let (mut product, mut power) = (0i64, 1i64);
            // every other frame is enough to tell two places by
            for (a, b) in here.iter().zip(there).step_by(2) {
                let (a, b) = (mid(a), mid(b));
                product += a * b;
                power += b * b;
            }
            let score = product as f64 / (power as f64).sqrt();
            if score > best.0 {
                best = (score, from);
            }
        }
        best.1
    }

    /// Takes frames from the ring until `kept` holds `to`, or the ring none.
    fn take(&mut self, to: usize, ring: &mut Consumer<Frame>, taken: &mut impl FnMut(Frame)) {
        let n = to.saturating_sub(self.kept.len()).min(ring.slots());
        if let Ok(chunk) = ring.read_chunk(n) {
            self.kept.extend(chunk.into_iter().inspect(|&f| taken(f)));
        }
    }

    /// Lets go of what lies too far back.
    fn forget(&mut self) {
        let old = self.at.saturating_sub(BEHIND);
        self.kept.drain(..old);
        self.at -= old;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` frames of a tone of `hz` from its frame `from` on.
    fn tone(hz: f64, from: usize, n: usize) -> impl Iterator<Item = Frame> {
        (from..from + n).map(move |i| {
            let s = (i as f64 * hz * core::f64::consts::TAU / 16_000.0).sin() * 9_000.0;
            [s as i16, (s / 2.0) as i16]
        })
    }

    /// What is heard in `seconds` where `share` of the sound's frames come in time, `every` frames of time at once.
    fn heard(hz: f64, share: f64, seconds: usize, every: usize) -> (Vec<Frame>, usize) {
        let (mut p, mut c) = rtrb::RingBuffer::<Frame>::new(72_000);
        let mut s = Stretch::default();
        let (mut out, mut made, mut dry) = (Vec::new(), 0usize, 0usize);
        for f in tone(hz, 0, 1_600) {
            p.push(f).unwrap();
            made += 1;
        }
        for t in 0..seconds * 16_000 {
            if t % every == 0 {
                let due = 1_600 + (t as f64 * share) as usize;
                for f in tone(hz, made, due.saturating_sub(made)) {
                    p.push(f).unwrap();
                }
                made = made.max(due);
            }
            match s.frame(&mut c, &mut |_| ()) {
                Some(f) => out.push(f),
                None => dry += 1,
            }
        }
        (out, dry)
    }

    /// The crossings upwards of a tone's heard frames a second, and the largest step between two.
    fn told(out: &[Frame]) -> (f64, i32) {
        let up = out.windows(2).filter(|w| w[0][0] < 0 && w[1][0] >= 0).count();
        let step = out
            .windows(2)
            .map(|w| (i32::from(w[1][0]) - i32::from(w[0][0])).abs())
            .max()
            .unwrap_or(0);
        (up as f64 * 16_000.0 / out.len() as f64, step)
    }

    /// However low the ring gets, as long as it is not empty: the frames as they came, none held back.
    #[test]
    fn nothing_changes_until_the_ring_is_empty() {
        let (mut p, mut c) = rtrb::RingBuffer::<Frame>::new(72_000);
        let mut s = Stretch::default();
        let mut sound = tone(440.0, 0, 64_000);
        let mut out = Vec::new();
        let mut noise = 1u32;
        while out.len() < 60_000 {
            // from one frame to 100 ms at once, and all but one taken
            noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            for f in sound.by_ref().take(1 + (noise >> 16) as usize % 1_600) {
                p.push(f).unwrap();
            }
            while c.slots() > 1 {
                out.push(s.frame(&mut c, &mut |_| ()).unwrap());
                assert!(!s.works(), "at {}", out.len());
            }
        }
        let n = out.len();
        assert_eq!(out, tone(440.0, 0, n).collect::<Vec<_>>());
    }

    #[test]
    fn a_slow_machines_tone_is_whole_and_keeps_its_pitch() {
        for hz in [220.0, 440.0, 1_000.0, 2_600.0] {
            for share in [0.3, 0.5, 0.8, 0.97] {
                let (out, dry) = heard(hz, share, 6, 480);
                let (pitch, step) = told(&out);
                assert_eq!(dry, 0, "{hz} Hz at {share}: run dry");
                assert!((pitch / hz - 1.0).abs() < 0.02, "{hz} Hz at {share}: heard as {pitch}");
                // a tone's own largest step from frame to frame, and a little
                let own = 9_000.0 * hz * core::f64::consts::TAU / 16_000.0;
                assert!(
                    f64::from(step) < own * 1.3 + 40.0,
                    "{hz} Hz at {share}: a click of {step}"
                );
            }
        }
    }

    /// One stop of the machine, made up afterwards: heard as a longer tone, then every frame as it comes again, with no
    /// more queued than before.
    #[test]
    fn a_machine_that_catches_up_is_left_alone_again() {
        let (mut p, mut c) = rtrb::RingBuffer::<Frame>::new(72_000);
        let mut s = Stretch::default();
        let mut sound = tone(440.0, 0, 200_000);
        for f in sound.by_ref().take(TARGET) {
            p.push(f).unwrap();
        }
        let (mut worked, mut late) = (0, 0);
        for t in 0..96_000 {
            if t % 160 == 0 {
                late += 160;
                // nothing for 100 ms from the first second on, then all of it
                if !(16_000..17_600).contains(&t) {
                    for f in sound.by_ref().take(late) {
                        p.push(f).unwrap();
                    }
                    late = 0;
                }
            }
            assert!(s.frame(&mut c, &mut |_| ()).is_some(), "at {t}");
            worked += usize::from(s.works());
            assert!(!s.works() || t >= 16_000, "at {t}");
        }
        assert!(!s.works(), "still at work");
        assert!((1_600..48_000).contains(&worked), "{worked}");
        assert!(c.slots() <= TARGET + TARGET / 4 + 160, "{} queued", c.slots());
    }

    #[test]
    fn a_sound_that_stops_coming_fades_and_runs_dry() {
        let (mut p, mut c) = rtrb::RingBuffer::<Frame>::new(72_000);
        for f in tone(440.0, 0, 4_000) {
            p.push(f).unwrap();
        }
        let mut s = Stretch::default();
        let mut out = Vec::new();
        while let Some(f) = s.frame(&mut c, &mut |_| ()) {
            out.push(f);
            assert!(out.len() < 16_000, "it goes on for ever");
        }
        assert!(out.len() > 4_000, "{}", out.len());
        let end = out.iter().rev().take(BLOCK).map(|f| f[0].unsigned_abs()).max();
        assert!(end < Some(2_000), "it ends loud: {end:?}");
        assert!(!s.works());
    }

    /// A sound shorter than what a block needs runs dry as without it.
    #[test]
    fn a_short_sound_is_not_made_longer() {
        let (mut p, mut c) = rtrb::RingBuffer::<Frame>::new(72_000);
        for f in tone(440.0, 0, BLOCK) {
            p.push(f).unwrap();
        }
        let mut s = Stretch::default();
        assert_eq!(core::iter::from_fn(|| s.frame(&mut c, &mut |_| ())).count(), BLOCK);
    }
}
