// SPDX-License-Identifier: MPL-2.0

//! The UIF's codec interface taking the MCU's words: on a die whose main processor makes the ringing tones itself and
//! sends them to the earpiece's register by DMA (the UPP2M, `UppRevFacts::mcu_sound`). It stands beside the DSP's
//! words ([`super::codec`]) and the UIF's latches, changes neither, and works with both kinds of DSP. Only such a die's
//! node has one.
//!
//! The rules come from the driver of two firmwares, `hw_wav.c` (the 1600's 07.02 at `0x01106DF0`, the 2300's 08.11 at
//! `0x010E4FB4`), and from runs of the first:
//!
//! | Rule | Evidence |
//! |---|---|
//! | **`UIFCSER` (`+0x3C`) bit 0 gives the interface to the MCU** ([`SELECT`]), 0 gives it back | \[C:fw\] the driver sets it before the first word and clears it after the last; no build of another die touches the register |
//! | **the words are 40,000 a second, five to a frame of the DSP's** | \[C:fw\] the layer above (`codec.c`, `0x0109DB08`) brings every sound to 40,000 Hz and counts its time as words × 1000 / 40,000; the driver reads the DMA channel's count as (count + 20) / 40 milliseconds. It is the rate of the DSP's five words a sample at 8 kHz |
//! | **the MCU writes the first word by hand, the DMA brings the rest** | \[C:fw\] channel 1 is started first, then the buffer's first word goes to `UIFCRDB`. So that word starts the frames here |
//! | **the interface asks for five words, a frame's, when a frame ends** | \[S\] the DSP's frame. The silicon may hold fewer or more and ask earlier; the sound is the same, the channel's count moves in other steps |
//! | **heard while the companion powers the sound's path** (`AudioCtrlR` bit 12), as the DSP's words | \[S\] the 07.02 powers it 3 ms after the first word and takes the power away 90 ms before it gives the interface back \[C:run\] |
//! | **one stream**: while the MCU has the interface, the DSP's earpiece words go nowhere | \[S\] there is one converter. The node counts them ([`UifWave::unheard`]): the 07.02's DSP sends none in that time \[C:run\] |
//!
//! A frame with fewer than five words is filled with zeros, and a word past a frame's five is dropped, each counted.
//! `UIFCSER` cleared stops the frames at once and drops the clip being filled, under 2 ms. The frames go to the mixer
//! in clips of [`BATCH`], as the DSP's do.
//!
//! **The filter.** The mixer takes 16,000 samples a second, two a frame. The DSP's words reach 4 kHz and need little
//! filtering; these tones reach as far as the words can carry, so what lies above 8 kHz would come back below it.
//! [`PHASE`] is a low-pass in whole numbers alone, the same on every machine: flat within 0.1 dB to 6.5 kHz, −1 dB at
//! 7 kHz, −8 dB at 8 kHz, and at least 61 dB down from 9.5 kHz on. So what a tone has between 8 and 9.5 kHz folds onto
//! 6.5 to 8 kHz, weakened by 8 to 61 dB, and nothing else folds. It is the host's filter, for the mixer's rate, not
//! the companion's \[S\].

use ngfxe_emu_bus::{Fidelity, Rung, Side};
use ngfxe_emu_core::{Access, MasterId};

use super::codec::{BATCH, CLIP, FRAME_HZ, FRAME_WORDS};
use super::{CRDB, CSER};

/// `UIFCSER` bit 0: the interface takes the MCU's words.
pub const SELECT: u32 = 0x0001;

/// The filter's taps for one of a frame's two samples.
pub const TAPS: usize = 40;

/// The filter: the taps of a frame's first sample in Q15, the newest word's first. The second sample, two and a half
/// words later, takes the same taps from the other end, because the two are the even and the odd taps of one symmetric
/// low-pass at 80 kHz. They add up to 1.
pub const PHASE: [i32; TAPS] = [
    -37, -21, 57, 141, 74, -146, -241, 30, 412, 309, -369, -778, -92, 1108, 1079, -842, -2568, -861, 4883,
    10992, //
    12554, 8231, 1650, -2284, -1947, 289, 1345, 545, -578, -678, 7, 449, 245, -150, -232, -29, 133, 108, 10, -30,
];

// the taps add up to 1, and no words overflow the sum: each is at most 0x8000
const _: () = {
    let (mut sum, mut size, mut k) = (0, 0, 0);
    while k < TAPS {
        sum += PHASE[k];
        size += PHASE[k].abs();
        k += 1;
    }
    assert!(sum == 1 << 15 && size < 1 << 16);
};

/// The words before a frame that its samples still use: the first sample's filter ends at the frame's third word.
const PAST: usize = TAPS - 3;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf: the UIF's `wave` sub-section (`upp.uif.wave`), registered only on a die that has the path.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uif", "wave", STATE_VERSION);

/// Its known-limitations row (`ngfxe-ip-upp::uif.wave`): the words' rate and path are the firmware's, when the silicon
/// asks for them is not known.
pub const FIDELITY: Fidelity = Fidelity {
    device: "uif.wave",
    rung: Rung::L1,
    target: Rung::L2,
};

/// The codec interface fed by the MCU.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct UifWave {
    /// Machine ticks a frame: five words at 40 kHz on the build's clock.
    #[fact("the wave interface's frame period in machine ticks")]
    pub frame_ticks: u64,
    /// The MCU has the interface (`UIFCSER` bit 0).
    #[state]
    pub on: bool,
    /// Its first word has come: the frames run.
    #[state]
    pub running: bool,
    /// The machine tick they started at.
    #[state]
    pub start: u64,
    /// Frames ended since.
    #[state]
    pub frames: u64,
    /// The running frame's words.
    #[whole]
    pub words: [u16; FRAME_WORDS],
    /// Of them written.
    #[state]
    pub n: u8,
    /// Words asked for and not yet brought: the DMA request.
    #[state]
    pub asked: u8,
    /// The words before the running frame, the newest last: the filter's.
    #[whole]
    pub past: [u16; PAST],
    /// The clip being filled: two mixer samples a frame.
    #[whole]
    pub clip: [u16; CLIP],
    /// Of its frames filled.
    #[state]
    pub clip_frames: u8,
    /// Of them, frames not silent.
    #[state]
    pub clip_heard: u8,
    /// Sounds started.
    #[state]
    pub n_starts: u64,
    /// Frames ended.
    #[state]
    pub n_frames: u64,
    /// Words taken.
    #[state]
    pub n_words: u64,
    /// Frames that ended with fewer than five.
    #[state]
    pub n_short: u64,
    /// Words past a frame's five, dropped.
    #[state]
    pub n_over: u64,
    /// Clips handed to the mixer.
    #[state]
    pub n_clips: u64,
    /// The DSP's earpiece words while the MCU had the interface: not heard.
    #[state]
    pub n_dsp_words: u64,
    /// Clips of them that were not silence.
    #[state]
    pub n_dsp_clips: u64,
}

impl UifWave {
    /// The interface the DSP's, for machine ticks at `machine_hz`.
    #[must_use]
    pub fn new(machine_hz: u64) -> UifWave {
        UifWave {
            frame_ticks: (machine_hz / FRAME_HZ).max(1),
            on: false,
            running: false,
            start: 0,
            frames: 0,
            words: [0; FRAME_WORDS],
            n: 0,
            asked: 0,
            past: [0; PAST],
            clip: [0; CLIP],
            clip_frames: 0,
            clip_heard: 0,
            n_starts: 0,
            n_frames: 0,
            n_words: 0,
            n_short: 0,
            n_over: 0,
            n_clips: 0,
            n_dsp_words: 0,
            n_dsp_clips: 0,
        }
    }

    /// A write of `value` to the UIF's register at `a.off`, after the register itself has taken it (`dsp` the DSP's
    /// master, whose writes mean nothing here): the MCU's `UIFCSER` takes the interface or gives it back, and its word
    /// to `UIFCRDB`, by hand or by DMA, joins the frame. The first word after `UIFCSER` starts the frames.
    pub fn write(&mut self, a: &Access, value: u32, dsp: MasterId) {
        if Side::of(a, dsp) == Side::Dsp {
            return;
        }
        match a.off & !1 {
            CSER => {
                self.on = value & SELECT != 0;
                if !self.on {
                    self.stop();
                }
            }
            CRDB if self.on => {
                if !self.running {
                    self.begin(crate::clock::ticks(a.time));
                }
                if let Some(w) = self.words.get_mut(usize::from(self.n)) {
                    *w = value as u16;
                    self.n += 1;
                    self.n_words = self.n_words.wrapping_add(1);
                } else {
                    self.n_over = self.n_over.wrapping_add(1);
                }
            }
            _ => {}
        }
    }

    /// The frames start at machine tick `now`, with the word the MCU writes by hand; the interface asks for the rest
    /// of the first frame's.
    fn begin(&mut self, now: u64) {
        self.running = true;
        self.start = now;
        self.frames = 0;
        self.n = 0;
        self.asked = FRAME_WORDS as u8 - 1;
        self.past = [0; PAST];
        self.clip_frames = 0;
        self.clip_heard = 0;
        self.n_starts = self.n_starts.wrapping_add(1);
    }

    /// The frames stop: no request, no due.
    fn stop(&mut self) {
        self.running = false;
        self.n = 0;
        self.asked = 0;
        self.clip_frames = 0;
        self.clip_heard = 0;
    }

    /// The machine tick the running frame ends at; `u64::MAX` with none running.
    #[must_use]
    pub fn due(&self) -> u64 {
        if !self.running {
            return u64::MAX;
        }
        self.start
            .saturating_add(crate::clock::mul_sat(self.frames.saturating_add(1), self.frame_ticks))
    }

    /// When [`UifWave::dreq_take`] may answer true: at once while words are asked for.
    #[must_use]
    pub const fn dreq_due(&self) -> u64 {
        if self.asked != 0 { 0 } else { u64::MAX }
    }

    /// The DMA request for the next word: true, and consumed, while words are asked for. It is a level (a channel
    /// started later finds it), not a pulse as the LCD transmitter's \[S\].
    pub const fn dreq_take(&mut self) -> bool {
        if self.asked == 0 {
            return false;
        }
        self.asked -= 1;
        true
    }

    /// Ends the frame at [`UifWave::due`] and asks for the next one's words. `powered`: the companion's sound path is
    /// on, else the frame is silence. A full clip with a heard frame comes back as `Some`, to play from now at
    /// [`OUT_RATE_HZ`](super::codec::OUT_RATE_HZ).
    pub fn end_frame(&mut self, powered: bool) -> Option<[i16; CLIP]> {
        let n = usize::from(self.n);
        if n < FRAME_WORDS {
            self.n_short = self.n_short.wrapping_add(1);
        }
        let cur = core::array::from_fn(|k| if powered && k < n { self.words[k] } else { 0 });
        let [y0, y1] = low_pass(&self.past, &cur);
        self.past.copy_within(FRAME_WORDS.., 0);
        self.past[PAST - FRAME_WORDS..].copy_from_slice(&cur);
        let k = 2 * usize::from(self.clip_frames);
        self.clip[k] = y0 as u16;
        self.clip[k + 1] = y1 as u16;
        if y0 != 0 || y1 != 0 {
            self.clip_heard += 1;
        }
        self.clip_frames += 1;
        self.n = 0;
        self.asked = FRAME_WORDS as u8;
        self.frames = self.frames.wrapping_add(1);
        self.n_frames = self.n_frames.wrapping_add(1);
        if usize::from(self.clip_frames) < BATCH {
            return None;
        }
        let heard = self.clip_heard != 0;
        self.clip_frames = 0;
        self.clip_heard = 0;
        heard.then(|| {
            self.n_clips = self.n_clips.wrapping_add(1);
            self.clip.map(|x| x as i16)
        })
    }

    /// A frame of the DSP's that ended while the MCU had the interface: its words are not heard. `clip`: it filled a
    /// clip that was not silence.
    pub const fn unheard(&mut self, words: u8, clip: bool) {
        self.n_dsp_words = self.n_dsp_words.wrapping_add(words as u64);
        self.n_dsp_clips = self.n_dsp_clips.wrapping_add(clip as u64);
    }

    /// The UPP's reset: the interface the DSP's again, its frames stopped. The counts stay.
    pub fn reset(&mut self) {
        self.on = false;
        self.stop();
    }

    /// The model's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "uif.wave  {}: {} sound(s) from the MCU, {} word(s) in {} frame(s) of {FRAME_WORDS} every {} machine \
             tick(s) ({} short, {} word(s) past a frame); {} clip(s) to the mixer; {} word(s) of the DSP's not heard \
             meanwhile, {} clip(s) of them not silence",
            if self.running {
                "running"
            } else if self.on {
                "waiting for its first word"
            } else {
                "stopped"
            },
            self.n_starts,
            self.n_words,
            self.n_frames,
            self.frame_ticks,
            self.n_short,
            self.n_over,
            self.n_clips,
            self.n_dsp_words,
            self.n_dsp_clips
        )
    }
}

/// The mixer's two samples for the frame of words `cur` after `past` ([`PHASE`]): the first filter ends at the frame's
/// third word, the second, two and a half words later, at its last. Rounded and saturated; half a millisecond behind the
/// words.
fn low_pass(past: &[u16; PAST], cur: &[u16; FRAME_WORDS]) -> [i16; 2] {
    // the stream's word `i`, the oldest used 0
    let word = |i: usize| i32::from(if i < PAST { past[i] } else { cur[i - PAST] } as i16);
    let (mut y0, mut y1) = (0x4000, 0x4000);
    for (k, c) in PHASE.iter().enumerate() {
        y0 += c * word(PAST + 2 - k);
        y1 += c * word(PAST + 4 - (TAPS - 1 - k));
    }
    [y0, y1].map(|y| (y >> 15).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
}
