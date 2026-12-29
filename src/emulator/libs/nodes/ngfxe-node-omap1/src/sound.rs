// SPDX-License-Identifier: MPL-2.0

//! What the board's codec plays, to the host ([`Sound`]).
//!
//! The codec hangs on McBSP1 as the clocks' master, with a master clock from McBSP3's generator (`Clocked`); its
//! control words come over I²C \[C:doc: the RA-2's schematics 2.0, the audio page\]. Each frame McBSP1 sends it is what
//! a person hears then (`heard`), brought to the mixer's rate ([`ngfxe_part_audio::resample`]). The phone's sound is
//! two channels, as on TIKU's node: the mean's mixer and the half difference's ([`ngfxe_part_audio::render_pairs`]),
//! [`BEHIND`] samples behind the codec.
//!
//! On a board that wires a receiver to the codec's line inputs, what the bypass lets through of it is laid over the
//! mixers' sound ([`crate::line`]).
//!
//! The mixers count the 12 MHz reference, whose products with their rate fit 64 bits for three years of the phone's
//! time.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::{ClockDomain, Leaf, Time, leaf};
use ngfxe_part_audio::resample::{self, Resampler};
use ngfxe_part_audio::{AUDIO_BLOCK, AUDIO_RATE, Aic23b, Audio, Lm4855, SourceId, render_pairs};

use ngfxe_ip_omap::omap1::mcbsp::{Far, Mcbsp};

use crate::line::LineIn;

/// The section of the difference's mixer.
pub const SIDE_SECTION: Leaf = leaf!("audio", "side", ngfxe_part_audio::mixer::STATE_VERSION);
/// How far the host's sound is behind the codec's, in the mixer's samples: 10 ms, by which a clip is whole.
pub const BEHIND: u64 = (AUDIO_RATE / 100) as u64;
const _: () = assert!(BEHIND >= resample::BEHIND);

/// The reference's clocks a second.
const MIXER_HZ: u32 = (crate::TIME_BASE.master_hz() / crate::REFERENCE_TICKS) as u32;
/// The one source of either mixer.
const SOURCE: SourceId = SourceId(0);
/// Its name in the report.
const SOURCE_NAME: &str = "codec";

/// The codec's sound on its way to the host.
#[derive(Debug)]
pub struct Sound {
    /// The mean of left and right.
    pub mean: Box<Audio>,
    /// Half their difference.
    pub side: Box<Audio>,
    /// The frames on their way to the mixers.
    pub frames: Box<Resampler>,
}

/// What the clocks of the codec's port follow from: the node works them out again where it changed.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Clocked {
    words: u64,
    port: [u16; 3],
    clock: Option<ClockDomain>,
}

impl Clocked {
    /// For `codec` with its master clock from the generator of `port`.
    pub(crate) const fn of(codec: &Aic23b, port: &Mcbsp) -> Clocked {
        Clocked {
            words: codec.n_words,
            port: port.generator(),
            clock: port.clock,
        }
    }
}

/// The clocks `codec` gives the port it hangs on, its master clock from the generator of `port`.
pub(crate) fn clocks(codec: &Aic23b, port: &Mcbsp) -> Far {
    let clocks = codec.port(port.drives());
    Far {
        bit: clocks.map(|c| c.bit),
        tx: clocks.map(|c| c.dac),
        rx: clocks.map(|c| c.adc),
    }
}

/// What a person hears while `lines` stands at the line outputs of `codec`, with the amplifier `amp` behind it:
///
/// - The loudspeaker plays the left headphone output, at that output's volume; the amplifier's fixed 12 dB on top are
///   the loudspeaker's own loudness and not the sound's \[S\].
/// - The headset's sides play the same output where the amplifier has it on them, and the codec's line outputs where it
///   has the pair on them, by its volume \[C:doc: the RA-2's schematics 2.0, the audio page\].
/// - While the loudspeaker plays, it alone is heard: both on play the same \[S\].
///
/// With no amplifier the headphone outputs are heard.
pub(crate) fn heard(codec: &Aic23b, amp: Option<&Lm4855>, lines: [i16; 2]) -> [i16; 2] {
    let phones = codec.phones(lines);
    let Some(amp) = amp else { return phones };
    let paths = amp.paths();
    if paths.loudspeaker {
        return [phones[0]; 2];
    }
    let by = |on: bool, gain: u32| if on { i64::from(gain) } else { 0 };
    let shared = i64::from(phones[0]) * by(paths.headset, amp.headset_q16());
    lines.map(|x| {
        let v = i64::from(x) * by(paths.pair, amp.pair_q16()) + shared + (1 << 15);
        (v >> 16).clamp(i16::MIN.into(), i16::MAX.into()) as i16
    })
}

impl Sound {
    /// Nothing sounding yet; `None` for a mixer that takes no source, which none is.
    pub(crate) fn new() -> Option<Sound> {
        let mut mean = Audio::new(MIXER_HZ).map(Box::new).ok()?;
        mean.source(SOURCE_NAME)?;
        let side = Box::new(mean.beside());
        let frames = Box::new(Resampler::new(crate::TIME_BASE.master_hz() as u32));
        Some(Sound { mean, side, frames })
    }

    /// `f` on the frames, their clips to the mixers.
    fn bring(&mut self, f: impl FnOnce(&mut Resampler, &mut dyn FnMut(u64, &[[i16; 2]]))) {
        let (mean, side) = (&mut self.mean, &mut self.side);
        f(&mut self.frames, &mut |k, pairs| {
            let at = mean.tick_of(k + BEHIND);
            let half = |d: fn(i32, i32) -> i32| -> Vec<i16> {
                let of = |&[l, r]: &[i16; 2]| (d(l.into(), r.into()) >> 1) as i16;
                pairs.iter().map(of).collect()
            };
            // a full queue refuses and counts the clip
            let _ = mean.pcm(SOURCE, at, AUDIO_RATE, &half(|l, r| l + r));
            if pairs.iter().any(|[l, r]| l != r) {
                let _ = side.pcm(SOURCE, at, AUDIO_RATE, &half(|l, r| l - r));
            }
        });
    }

    /// The outputs have `heard` from `at` on, one frame of every `period`.
    pub(crate) fn frame(&mut self, at: Time, period: ClockDomain, heard: [i16; 2]) {
        self.bring(|frames, mut out| frames.frame(at, period, heard, &mut out));
    }

    /// The codec's frames ended.
    pub(crate) fn end(&mut self) {
        self.bring(|frames, mut out| frames.end(&mut out));
    }

    /// The board's supply came at `now`: silence.
    pub(crate) fn reset(&mut self, now: Time) {
        self.end();
        for m in [&mut self.mean, &mut self.side] {
            m.stop_all(now.0 / crate::REFERENCE_TICKS);
        }
    }

    /// What the host hears to `now`, left and right in turn, with the sound at the codec's line inputs `line`.
    pub(crate) fn render(&mut self, now: Time, line: Option<&mut LineIn>, mut sink: impl FnMut(&[i16])) {
        // the last frames of a sound that has ended are in the filter still
        self.bring(|frames, mut out| frames.until(now, &mut out));
        let mut pos = self.mean.pos();
        let mut line = line.filter(|l| l.sounds());
        render_pairs(
            &mut self.mean,
            &mut self.side,
            now.0 / crate::REFERENCE_TICKS,
            |pairs| {
                let Some(line) = &mut line else { return sink(pairs) };
                let mut both = [0; 2 * AUDIO_BLOCK];
                let both = &mut both[..pairs.len()];
                both.copy_from_slice(pairs);
                line.over(pos, both);
                pos += (pairs.len() / 2) as u64;
                sink(both);
            },
        );
    }

    /// Whether the host hears anything now, of the codec's frames or of the sound at its line inputs `line`.
    pub(crate) fn sounding(&self, line: Option<&LineIn>) -> bool {
        // the mean has a clip wherever the difference has one, and silence is none
        self.mean.sounding().0 || line.is_some_and(LineIn::sounding)
    }

    /// The host's sample at which it hears what the codec's outputs have at `now`.
    pub(crate) fn sample_of(&self, now: Time) -> u64 {
        self.mean.sample_of(now.0 / crate::REFERENCE_TICKS) + BEHIND
    }

    /// The report's lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub(crate) fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        self.mean.report(f)
    }
}
