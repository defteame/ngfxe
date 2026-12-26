// SPDX-License-Identifier: MPL-2.0

//! The sound's way out of the companion: which output carries the codec's sound, whether the microphone's converter is
//! on with it, and the code of the amplifier before that output, read from the registers as the firmware set them; and
//! each code's gain in dB from the part's documented table. A node plays the phone's sounds by how far that gain is
//! from the gain the phone sets on the same way out with its own setting at the default (a board's volume references,
//! `ngfxe_desc::companion::uem::VolumeRef`). The converters, the amplifiers' noise and their limits are not modelled:
//! only their steps.
//!
//! The UEM family (UEM 4.4, UEMK, UEMK_EDGE): `AudioCtrlR` (0x17) \[C:fw: Phoenix's "UEM Audio" help, (c) 2002 Nokia,
//! tables 4, 10 and 12; its type library's `EnumUEMAudio_Amp3`\]:
//!
//! - bits 9:8 `RXAOSel`: the output, 0 none, 1 EAR, 2 HF, 3 XEAR;
//! - bits 3:0 `GainCtrl`, "Amplifier 3": "0dB to -30dB in 2dB steps", code k is -2k dB, 0 the loudest, no mute code.
//!   One amplifier before the output select serves every output;
//! - bit 13 `ADCEna`: the microphone's converter, on through a call.
//!
//! That the enum's value is the register's code is \[D\]: the firmware's writes agree in direction (the 6610i's loudest
//! ringing volume writes 1, its quietest B; a call's volume key steps the code by one) \[C:run\].
//!
//! The UEMEK (its second device, [`crate::uemek`]) \[C:fw: Phoenix's BB4.5 audio routing for the UEME, its UI's
//! values and the setters of its FN, read for facts\]:
//!
//! - `0x17` bit 0 switches the IHF power amplifier (PAOUTP/N) on, bits 5:1 set its gain: "between -40 and +6.0
//!   decibals in steps of 2 decibals", code k is -40 + 2k dB, 23 the loudest (+6 dB). Its route is separate from the
//!   other outputs' (the help); the firmware sets the other outputs' select to none while the amplifier plays
//!   \[C:run\];
//! - otherwise `0x16` bits 12:10 select the output (0 none, 1 EAR, 2 HF, 3 XEAR, 4 HFR, 6 HF and HFR) and bits 4:0 set
//!   the left attenuator: "between -50 and 0 decibals in steps of 2 decibals", code k is -2k dB;
//! - `0x15` bit 7: the microphone's converter ([`crate::uemek::CODEC_MIC`]).
//!
//! That device 2's `0x15`, `0x16` and `0x17` are Phoenix's `AudioEnCtrl1R`, `AudioEnCtrl2R` and `AudioPAR` is \[D\]:
//! every field the firmware touches sits where the tool puts the field of that name, and the firmware's writes move
//! them as the names say (the 5140's ringing tone on the amplifier at 16, its key tones on EAR at 9, a call's volume
//! key stepping the attenuator by one) \[C:run\]. No document names the registers.

use alloc::boxed::Box;

use crate::uemek;
use crate::{Uem, reg};

/// An output of the companion that carries the codec's sound.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Output {
    /// EARP/EARN, the earpiece's bridge.
    Ear,
    /// HF (with HFCM), and on a UEMEK HFR: the headset's outputs, or an amplifier's input.
    Hf,
    /// XEAR.
    Xear,
    /// A UEMEK's IHF power amplifier, PAOUTP/PAOUTN.
    Pa,
    /// HF into a loudspeaker's amplifier beside the chip, while the board's pin has it on ([`SoundOut::amplified`]).
    Loudspeaker,
}

/// Where the codec's sound goes now and the code of its amplifier.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SoundOut {
    /// The output.
    pub output: Output,
    /// Whether the microphone's converter is on as well: a call, or a recording.
    pub mic: bool,
    /// The amplifier's code ([`gain_db`]).
    pub code: u8,
}

impl SoundOut {
    /// This way out on a board whose loudspeaker has an amplifier of its own behind HF, `on` or shut down by the
    /// board's pin: with it on, what leaves on HF is heard from the loudspeaker.
    #[must_use]
    pub const fn amplified(self, on: bool) -> SoundOut {
        match self.output {
            Output::Hf if on => SoundOut {
                output: Output::Loudspeaker,
                ..self
            },
            _ => self,
        }
    }

    /// This way out if somebody hears it, with a `headset` in the phone's connector or none: HF leads there alone while
    /// no amplifier is on behind it ([`SoundOut::amplified`]), so with nothing plugged in what leaves on it is not
    /// heard.
    #[must_use]
    pub const fn with_headset(self, headset: bool) -> Option<SoundOut> {
        match self.output {
            Output::Hf if !headset => None,
            _ => Some(self),
        }
    }
}

/// `AudioCtrlR`'s `RXAOSel`, bits 9:8.
const RXAOSEL_SHIFT: u32 = 8;
/// `AudioCtrlR`'s `GainCtrl`, bits 3:0.
const GAIN_CTRL: u16 = 0x000F;
/// The UEMEK's output select in `0x16`, bits 12:10.
const EK_OUT_SHIFT: u32 = 10;
/// The UEMEK's left attenuator in `0x16`, bits 4:0.
const EK_LEFT: u16 = 0x001F;
/// The UEMEK's amplifier register, `0x17`.
const EK_PA_REG: usize = uemek::CAL_REG;
/// The UEMEK's output select that drives HF and HFR, a stereo headset's two sides.
const EK_HF_HFR: u16 = 6;
/// `0x17` bit 0: the amplifier on.
const EK_PA_ON: u16 = 0x0001;

/// The gain of `code` on `output`, in dB: -40 + 2·code on the UEMEK's amplifier, -2·code on every other output.
#[must_use]
pub const fn gain_db(output: Output, code: u8) -> i32 {
    match output {
        Output::Pa => -40 + 2 * code as i32,
        Output::Ear | Output::Hf | Output::Xear | Output::Loudspeaker => -2 * code as i32,
    }
}

/// `10^(2k/20)` in Q16 for `k` = -30..=30: the gain of `2k` dB, rounded.
#[rustfmt::skip]
const TWO_DB_Q16: [u32; 61] = [
    66, 83, 104, 131, 165, 207, 261, 328, 414, 521, 655, 825, 1_039, 1_308, 1_646, 2_072, 2_609, 3_285, 4_135, 5_206,
    6_554, 8_250, 10_387, 13_076, 16_462, 20_724, 26_090, 32_846, 41_350, 52_057, 65_536, 82_505, 103_868, 130_762,
    164_619, 207_243, 260_904, 328_458, 413_504, 520_571, 655_360, 825_049, 1_038_676, 1_307_615, 1_646_190,
    2_072_430, 2_609_035, 3_284_581, 4_135_042, 5_205_710, 6_553_600, 8_250_494, 10_386_756, 13_076_151, 16_461_899,
    20_724_303, 26_090_352, 32_845_807, 41_350_421, 52_057_095, 65_536_000,
];

/// The gain of `db` dB in Q16 (65,536 is 0 dB), for the even `db` the tables give, held within -60..=60 dB; an odd
/// `db` takes the even one below it.
#[must_use]
pub const fn q16(db: i32) -> u32 {
    let k = if db < -60 {
        -30
    } else if db > 60 {
        30
    } else {
        db.div_euclid(2)
    };
    TWO_DB_Q16[(k + 30) as usize]
}

impl Uem {
    /// Where the codec's sound goes and the code of its amplifier; `None` while no output is selected (the FM
    /// receiver's route on the UEM family, or nothing on).
    #[must_use]
    pub fn sound_out(&self) -> Option<SoundOut> {
        if let Some(ek) = self.uemek() {
            let mic = ek.reg[uemek::CODEC_REG] & uemek::CODEC_MIC != 0;
            let pa = ek.reg[EK_PA_REG];
            if pa & EK_PA_ON != 0 {
                return Some(SoundOut {
                    output: Output::Pa,
                    mic,
                    code: ((pa >> 1) & 0x1F) as u8,
                });
            }
            let sel = ek.reg[uemek::INPUT_REG];
            let output = match (sel >> EK_OUT_SHIFT) & 7 {
                1 => Output::Ear,
                2 | 4 | 6 => Output::Hf,
                3 => Output::Xear,
                _ => return None,
            };
            return Some(SoundOut {
                output,
                mic,
                code: (sel & EK_LEFT) as u8,
            });
        }
        let r = self.reg[reg::AUDIO_CTRL];
        let output = match (r >> RXAOSEL_SHIFT) & 3 {
            1 => Output::Ear,
            2 => Output::Hf,
            3 => Output::Xear,
            _ => return None,
        };
        Some(SoundOut {
            output,
            mic: r & crate::audio::MIC_ON != 0,
            code: (r & GAIN_CTRL) as u8,
        })
    }
}

impl Uem {
    /// Whether the codec's sound leaves in two channels: on a UEMEK with both its converters on and HF and HFR selected,
    /// a stereo headset's left and right, while the loudspeaker's amplifier is off. Every other way out carries one,
    /// and the UEM family has one converter.
    #[must_use]
    pub fn stereo_out(&self) -> bool {
        const BOTH: u16 = uemek::CODEC_SOUND | uemek::CODEC_RIGHT;
        self.two_outputs() && self.uemek().is_some_and(|ek| ek.reg[uemek::CODEC_REG] & BOTH == BOTH)
    }

    /// Whether the FM receiver's sound leaves in two channels: its route ([`Uem::fm_route`]) to the same two outputs.
    /// It is analog and needs no converter.
    #[must_use]
    pub fn fm_stereo(&self) -> bool {
        self.two_outputs() && self.fm_route()
    }

    /// Whether the chip plays its third microphone pair, which the boards wire their FM receiver to, on its way to the
    /// loudspeaker: the pair selected as the input, both converters on, and the way out selected. The DSP reads and
    /// writes no sound meanwhile, so the way from the one converter to the other is the chip's own \[C:run, D\].
    ///
    /// - A UEMEK: input 4 or 5 and the loudspeaker's amplifier on. The 6230's 05.50 writes `0x15` 0x00D5, `0x16` 0x816B
    ///   and `0x17` 0x0FEB when its radio goes to the loudspeaker, the 5140's 3.17 0x38C0, 0x80E7 and 0x0FDF \[C:run\].
    /// - The UEM family: `AudioCtrlR` with MIC3 as its input (bit 14 set, bits 11 and 10 clear), bits 13 and 12, and an
    ///   output in bits 9 and 8. The 6220's 06.34, the 6610i's 03.10 and the 7250i's 05.41 write 0x737C, XEAR into the
    ///   loudspeaker's amplifier \[C:run\].
    #[must_use]
    pub fn mic3_to_loudspeaker(&self) -> bool {
        const EK_BOTH: u16 = uemek::CODEC_SOUND | uemek::CODEC_MIC;
        const BOTH: u16 = crate::audio::CODEC_ON | crate::audio::MIC_ON;
        if let Some(ek) = self.uemek() {
            return matches!(ek.reg[uemek::INPUT_REG] >> uemek::INPUT_SHIFT, 4 | 5)
                && ek.reg[uemek::CODEC_REG] & EK_BOTH == EK_BOTH
                && ek.reg[EK_PA_REG] & EK_PA_ON != 0;
        }
        let r = self.reg[reg::AUDIO_CTRL];
        r & crate::audio::FM_ROUTE_EARLY_MASK == crate::audio::FM_ROUTE_EARLY
            && r & BOTH == BOTH
            && (r >> RXAOSEL_SHIFT) & 3 != 0
    }

    /// The amplifiers the FM receiver's sound passes in the chip: through the microphone's path to the loudspeaker
    /// ([`Uem::mic3_to_loudspeaker`]), or on a UEMEK through its own input to a headset ([`Uem::fm_route`]), where the
    /// output's attenuator is the one it passes. `None` while neither is selected, and on the UEM family for the route
    /// to a headset, which has no amplifier the volume sets.
    #[must_use]
    pub fn radio_out(&self) -> Option<RadioOut> {
        let input = if self.mic3_to_loudspeaker() {
            Some(match self.uemek() {
                Some(ek) => ek.reg[uemek::CODEC_REG] >> uemek::MIC_GAIN_SHIFT & 0xF,
                None => (self.reg[reg::AUDIO_CTRL] & crate::audio::MIC_GAIN) >> crate::audio::MIC_GAIN_SHIFT,
            })
        } else if self.uemek().is_some() && self.fm_route() {
            None
        } else {
            return None;
        };
        let out = self.sound_out()?;
        Some(RadioOut {
            output: out.output,
            input: input.map(|code| code as u8),
            code: out.code,
        })
    }

    /// A UEMEK's HF and HFR selected together, its loudspeaker amplifier off.
    fn two_outputs(&self) -> bool {
        self.uemek().is_some_and(|ek| {
            ek.reg[EK_PA_REG] & EK_PA_ON == 0 && (ek.reg[uemek::INPUT_REG] >> EK_OUT_SHIFT) & 7 == EK_HF_HFR
        })
    }
}

/// 0 dB in Q16: a sound as its words come.
pub const AS_IT_COMES: u32 = 1 << 16;
/// No gain at all: a sound that reaches nobody.
pub const SILENT: u32 = 0;

/// The gain the codec's sound plays at now against the phone's defaults, Q16: the gain of the code on its way out
/// (`now`) less the gain of the default on the same output in the same microphone state (`defaults`, a board's
/// references). [`AS_IT_COMES`] while nothing is selected or the board has no default for that way out.
#[must_use]
pub fn volume_q16(defaults: &[SoundOut], now: Option<SoundOut>) -> u32 {
    let Some(now) = now else {
        return AS_IT_COMES;
    };
    match defaults.iter().find(|d| d.output == now.output && d.mic == now.mic) {
        Some(d) => q16(gain_db(now.output, now.code) - gain_db(d.output, d.code)),
        None => AS_IT_COMES,
    }
}

/// `gain` (Q16) as a listener hears the sound that leaves by `now`: the earpiece `below_db` dB below every other output
/// (a board's `UemSetup::earpiece_below_db`), so the loudspeaker stands out from it as on the phone.
#[must_use]
pub fn heard_q16(gain: u32, now: Option<SoundOut>, below_db: u8) -> u32 {
    if below_db == 0 || now.is_none_or(|n| n.output != Output::Ear) {
        return gain;
    }
    ((u64::from(gain) * u64::from(q16(-i32::from(below_db))) + 0x8000) >> 16) as u32
}

/// The amplifiers the FM receiver's sound passes in the chip.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RadioOut {
    /// The output.
    pub output: Output,
    /// The code of the microphone path's second amplifier, 1.5 dB louder a step up ([`crate::audio::MIC_GAIN`]); `None`
    /// on the receiver's own input, which passes none.
    pub input: Option<u8>,
    /// The code of the output's amplifier ([`gain_db`]).
    pub code: u8,
}

/// The radio on one way out as a new phone sets it: a board's reference.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RadioRef {
    /// The way out and its codes at the volume the radio starts with.
    pub out: RadioOut,
    /// How far below its file a station plays then, dB, an even number: the room the louder settings have.
    pub below_db: u8,
}

/// `10^(1.5k/20)` in Q16 for `k` = -31..=31: the gain of `k` steps of 1.5 dB, rounded.
#[rustfmt::skip]
const THREE_HALVES_DB_Q16: [u32; 63] = [
    310, 369, 438, 521, 619, 735, 874, 1_039, 1_234, 1_467, 1_744, 2_072, 2_463, 2_927, 3_479, 4_135, 4_915, 5_841,
    6_942, 8_250, 9_806, 11_654, 13_851, 16_462, 19_565, 23_253, 27_636, 32_846, 39_037, 46_396, 55_142, 65_536,
    77_890, 92_572, 110_022, 130_762, 155_410, 184_706, 219_523, 260_904, 310_084, 368_536, 438_006, 520_571, 618_700,
    735_326, 873_937, 1_038_676, 1_234_468, 1_467_168, 1_743_733, 2_072_430, 2_463_088, 2_927_386, 3_479_204,
    4_135_042, 4_914_507, 5_840_902, 6_941_925, 8_250_494, 9_805_730, 11_654_132, 13_850_962,
];

/// The gain of `steps` steps of 1.5 dB in Q16 (65,536 is 0 dB), held within -31..=31 steps.
#[must_use]
pub const fn three_halves_q16(steps: i32) -> u32 {
    let k = if steps < -31 {
        -31
    } else if steps > 31 {
        31
    } else {
        steps
    };
    THREE_HALVES_DB_Q16[(k + 31) as usize]
}

/// How loud a station plays that leaves by `now`, against its file, Q16: as far from the board's reference on that way
/// out (`refs`) as the phone's codes are, in the amplifiers' own steps. `None` where the board has no reference for it.
#[must_use]
pub fn radio_q16(refs: &[RadioRef], now: RadioOut) -> Option<u32> {
    let r = refs
        .iter()
        .find(|r| r.out.output == now.output && r.out.input.is_some() == now.input.is_some())?;
    let output = gain_db(now.output, now.code) - gain_db(r.out.output, r.out.code);
    let input = match (now.input, r.out.input) {
        (Some(now), Some(at)) => i32::from(now) - i32::from(at),
        _ => 0,
    };
    Some(steps_q16(output - i32::from(r.below_db), input))
}

/// The gain of `db` dB, an even number, and `steps` steps of 1.5 dB together, Q16 ([`q16`], [`three_halves_q16`]).
#[must_use]
pub fn steps_q16(db: i32, steps: i32) -> u32 {
    let gain = (u64::from(q16(db)) * u64::from(three_halves_q16(steps)) + 0x8000) >> 16;
    u32::try_from(gain).unwrap_or(u32::MAX)
}

/// How loud a phone's sounds play: its board's facts.
#[derive(Clone, Debug, Default)]
pub struct Volume {
    /// Each way out at its default ([`volume_q16`]).
    pub defaults: Box<[SoundOut]>,
    /// How far below the other outputs the earpiece is heard, dB ([`heard_q16`]).
    pub earpiece_below_db: u8,
}

impl Volume {
    /// The gain a sound that leaves by `out` plays at, Q16; [`SILENT`] while no output leads to an ear. From a sound's
    /// end on the 6230 has its output select at none and its loudspeaker's amplifier off, so that nothing carries a
    /// sound \[D: the select's documented value 0 and the amplifier's switch\], while its DSP writes the rest of it some
    /// 50 ms longer \[C:run\].
    #[must_use]
    pub fn gain(&self, out: Option<SoundOut>) -> u32 {
        if out.is_none() {
            return SILENT;
        }
        heard_q16(volume_q16(&self.defaults, out), out, self.earpiece_below_db)
    }
}

/// `pcm` at `gain` (Q16), rounded and held within 16 bits; at [`AS_IT_COMES`] it is not touched.
pub fn scale(pcm: &mut [i16], gain: u32) {
    if gain == AS_IT_COMES {
        return;
    }
    for x in pcm {
        let y = (i64::from(*x) * i64::from(gain) + 0x8000) >> 16;
        *x = y.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
    }
}

/// A tone's peak `level` (Q15) at `gain` (Q16), rounded and held at full scale (32,767); at [`AS_IT_COMES`] it is not
/// touched.
#[must_use]
pub const fn scale_level(level: u16, gain: u32) -> u16 {
    if gain == AS_IT_COMES {
        return level;
    }
    let y = (level as u64 * gain as u64 + 0x8000) >> 16;
    if y > 32_767 { 32_767 } else { y as u16 }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::Backend;

    /// The earpiece stands back by the board's difference on top of its volume; the other outputs don't move.
    #[test]
    fn the_earpiece_is_heard_below_the_loudspeaker() {
        let out = |output| {
            Some(SoundOut {
                output,
                mic: true,
                code: 6,
            })
        };
        assert_eq!(heard_q16(AS_IT_COMES, out(Output::Ear), 6), q16(-6));
        assert_eq!(heard_q16(2 * AS_IT_COMES, out(Output::Ear), 6), 2 * q16(-6));
        assert_eq!(heard_q16(AS_IT_COMES, out(Output::Ear), 0), AS_IT_COMES);
        for other in [out(Output::Pa), out(Output::Hf), out(Output::Xear), None] {
            assert_eq!(heard_q16(12_345, other, 6), 12_345);
        }
    }

    /// HF is the loudspeaker while its amplifier is on and the headset's while it is shut down, each with its own
    /// default; every other output stays what it is.
    #[test]
    fn hf_is_the_loudspeaker_while_its_amplifier_is_on() {
        let at = |output, code| SoundOut {
            output,
            mic: true,
            code,
        };
        let v = Volume {
            defaults: Box::new([at(Output::Loudspeaker, 6), at(Output::Hf, 12)]),
            earpiece_below_db: 6,
        };
        assert_eq!(v.gain(Some(at(Output::Hf, 6).amplified(true))), AS_IT_COMES);
        assert_eq!(v.gain(Some(at(Output::Hf, 12).amplified(false))), AS_IT_COMES);
        assert_eq!(v.gain(Some(at(Output::Hf, 12).amplified(true))), q16(-12));
        assert_eq!(v.gain(None), SILENT, "no output on");
        for other in [Output::Ear, Output::Xear, Output::Pa] {
            assert_eq!(at(other, 3).amplified(true), at(other, 3));
        }
    }

    /// HF alone needs a headset in the connector to be heard; the earpiece and a loudspeaker need none.
    #[test]
    fn hf_is_heard_in_a_headset_alone() {
        let at = |output| SoundOut {
            output,
            mic: false,
            code: 5,
        };
        assert_eq!(at(Output::Hf).with_headset(false), None);
        assert_eq!(at(Output::Hf).amplified(false).with_headset(false), None);
        assert_eq!(at(Output::Hf).with_headset(true), Some(at(Output::Hf)));
        for other in [Output::Ear, Output::Xear, Output::Pa, Output::Loudspeaker] {
            assert_eq!(at(other).with_headset(false), Some(at(other)));
        }
        let on = at(Output::Hf).amplified(true);
        assert_eq!(on.with_headset(false), Some(on));
    }

    /// The registers the 6230's software leaves with its radio on the loudspeaker, and on the headset before it.
    #[test]
    fn the_third_microphone_pair_reaches_the_loudspeaker() {
        let mut u = uem(Backend::Uemek);
        let mut set = |r15, r16, r17| {
            let ek = u.uemek_mut().expect("its second device");
            (ek.reg[uemek::CODEC_REG], ek.reg[uemek::INPUT_REG], ek.reg[EK_PA_REG]) = (r15, r16, r17);
            u.mic3_to_loudspeaker()
        };
        assert!(set(0x00D5, 0x816B, 0x0FEB));
        assert!(!set(0x00D5, 0x816B, 0x0FEA), "the amplifier off");
        assert!(!set(0x0015, 0x816B, 0x0FEB), "the converters off");
        assert!(
            !set(0x24D5, 0x6339, 0x0FE3),
            "a call on the loudspeaker hears the phone's own microphone"
        );
        assert!(!set(0x3C15, 0xF96B, 0x0FE6), "the receiver's own input, to a headset");
    }

    /// The registers the software of the 5140, the 6230 and the three UEMK phones leaves with the radio on the
    /// loudspeaker, at each of its ten volumes from the quietest, and the 5140's with the radio on a headset.
    #[test]
    fn the_radio_s_volumes() {
        let mut u = uem(Backend::Uemek);
        let mut heard = Vec::new();
        let at = |output, input, code| RadioRef {
            out: RadioOut { output, input, code },
            below_db: 0,
        };
        let refs = [at(Output::Pa, Some(14), 15), at(Output::Hf, None, 7)];
        for (r15, r17) in [
            (0x10C0, 0x0FCB),
            (0x14C0, 0x0FCD),
            (0x18C0, 0x0FCF),
            (0x1CC0, 0x0FD1),
            (0x20C0, 0x0FD3),
            (0x24C0, 0x0FD5),
            (0x28C0, 0x0FD7),
            (0x2CC0, 0x0FD9),
            (0x30C0, 0x0FDB),
            (0x38C0, 0x0FDF),
        ] {
            let ek = u.uemek_mut().expect("its second device");
            (ek.reg[uemek::CODEC_REG], ek.reg[uemek::INPUT_REG], ek.reg[EK_PA_REG]) = (r15, 0x80E7, r17);
            heard.push(radio_q16(&refs, u.radio_out().expect("on the loudspeaker")).expect("a reference"));
        }
        assert_eq!(heard[9], AS_IT_COMES, "a new phone's volume, the loudest");
        steps(&heard, &[7, 7, 7, 7, 7, 7, 7, 7, 14]);
        // a headset: the attenuator at each of the ten volumes
        let heard = [22u16, 20, 18, 17, 16, 14, 13, 11, 9, 7].map(|code| {
            let ek = u.uemek_mut().expect("its second device");
            (ek.reg[uemek::CODEC_REG], ek.reg[EK_PA_REG]) = (0x3800, 0x0FDA);
            ek.reg[uemek::INPUT_REG] = 0xF800 | code << 5 | code;
            radio_q16(&refs, u.radio_out().expect("on a headset")).expect("a reference")
        });
        assert_eq!(heard[9], AS_IT_COMES, "a new phone's volume, the loudest");
        steps(&heard, &[8, 8, 4, 4, 8, 4, 8, 8, 8]);
        // the 6230: the output's amplifier up to its loudest there, then the microphone path's
        let refs = [at(Output::Pa, Some(0), 21)];
        let heard = [
            (0x00D5, 0x0FE5),
            (0x00D5, 0x0FE7),
            (0x00D5, 0x0FE9),
            (0x00D5, 0x0FEB),
            (0x00D5, 0x0FED),
            (0x00D5, 0x0FEF),
            (0x04D5, 0x0FEF),
            (0x08D5, 0x0FEF),
            (0x0CD5, 0x0FEF),
            (0x10D5, 0x0FEF),
        ]
        .map(|(r15, r17)| {
            let ek = u.uemek_mut().expect("its second device");
            (ek.reg[uemek::CODEC_REG], ek.reg[uemek::INPUT_REG], ek.reg[EK_PA_REG]) = (r15, 0x8210, r17);
            radio_q16(&refs, u.radio_out().expect("on the loudspeaker")).expect("a reference")
        });
        assert_eq!(heard[3], AS_IT_COMES, "a new phone's volume, the fourth");
        steps(&heard, &[4, 4, 4, 4, 4, 3, 3, 3, 3]);

        let mut u = uem(Backend::UemkEdge);
        let refs = [RadioRef {
            out: RadioOut {
                output: Output::Xear,
                input: Some(7),
                code: 12,
            },
            below_db: 12,
        }];
        let heard: Vec<u32> = [
            0x734F, 0x735E, 0x736D, 0x737C, 0x738B, 0x739A, 0x73A9, 0x73B8, 0x73C7, 0x73D6,
        ]
        .map(|r| {
            u.reg[reg::AUDIO_CTRL] = r;
            radio_q16(&refs, u.radio_out().expect("on the loudspeaker")).expect("a reference")
        })
        .into();
        assert_eq!(heard[3], q16(-12), "a new phone's volume");
        steps(&heard, &[7; 9]);
        // a headset's radio, a call, and the pair with a converter off
        for r in [0x00CC, 0x3BEC, 0x537C, 0x707C] {
            u.reg[reg::AUDIO_CTRL] = r;
            assert_eq!(u.radio_out(), None, "{r:#06x}");
        }
        assert_eq!(
            radio_q16(
                &[],
                RadioOut {
                    output: Output::Xear,
                    input: Some(0),
                    code: 0
                }
            ),
            None,
            "no reference"
        );
    }

    /// Each of `heard` is louder than the one before by so many half dB, within 0.02 dB.
    fn steps(heard: &[u32], halves: &[u32]) {
        // half a dB as an amplitude, 10^(0.5/20)
        const HALF_DB: f64 = 1.059_253_725_177_288_9;
        assert_eq!(heard.len(), halves.len() + 1);
        for (pair, &n) in heard.windows(2).zip(halves) {
            let want = (0..n).fold(1.0, |ratio, _| ratio * HALF_DB);
            let got = f64::from(pair[1]) / f64::from(pair[0]);
            assert!(
                (got / want - 1.0).abs() < 0.0023,
                "{got:.4} times as loud for {n} half dB: {pair:?}"
            );
        }
    }

    #[test]
    fn the_input_s_table_is_three_halves_db_a_step() {
        // 1.5 dB as an amplitude, 10^(1.5/20); row 31 is 0 dB
        const STEP: f64 = 1.188_502_227_437_018_5;
        let mut up = 1.0f64;
        for k in 0..=31i32 {
            assert_eq!(three_halves_q16(k), (65_536.0 * up).round() as u32, "{k} steps up");
            assert_eq!(three_halves_q16(-k), (65_536.0 / up).round() as u32, "{k} steps down");
            up *= STEP;
        }
        assert_eq!(
            (three_halves_q16(40), three_halves_q16(-40)),
            (three_halves_q16(31), three_halves_q16(-31))
        );
    }

    #[test]
    fn the_table_is_two_db_a_step() {
        // 2 dB as an amplitude, 10^(2/20); row 30 is 0 dB
        const STEP: f64 = 1.258_925_411_794_167_2;
        let mut up = 1.0f64;
        for k in 0..=30 {
            assert_eq!(TWO_DB_Q16[30 + k], (65_536.0 * up).round() as u32, "+{} dB", 2 * k);
            assert_eq!(TWO_DB_Q16[30 - k], (65_536.0 / up).round() as u32, "-{} dB", 2 * k);
            up *= STEP;
        }
        assert_eq!(q16(0), AS_IT_COMES);
        assert_eq!(q16(-6), 32_846);
        // an odd dB takes the even one below it; beyond the table, its end
        assert_eq!(q16(-1), q16(-2));
        assert_eq!(q16(-90), q16(-60));
        assert_eq!(q16(90), q16(60));
    }

    #[test]
    fn each_output_has_its_table() {
        assert_eq!(gain_db(Output::Ear, 0), 0);
        assert_eq!(gain_db(Output::Xear, 15), -30);
        assert_eq!(gain_db(Output::Pa, 0), -40);
        assert_eq!(gain_db(Output::Pa, 23), 6);
    }

    fn uem(b: Backend) -> Uem {
        Uem::new(b, 26_000_000).expect("a power chip")
    }

    #[test]
    fn the_uem_family_reads_audio_ctrl() {
        let mut u = uem(Backend::Uem44);
        assert_eq!(u.sound_out(), None, "nothing selected at reset");
        // XEAR at code 4, then the earpiece at 9 with the microphone's converter
        u.reg[reg::AUDIO_CTRL] = (3 << RXAOSEL_SHIFT) | 4;
        assert_eq!(
            u.sound_out(),
            Some(SoundOut {
                output: Output::Xear,
                mic: false,
                code: 4
            })
        );
        u.reg[reg::AUDIO_CTRL] = crate::audio::MIC_ON | (1 << RXAOSEL_SHIFT) | 9;
        assert_eq!(
            u.sound_out(),
            Some(SoundOut {
                output: Output::Ear,
                mic: true,
                code: 9
            })
        );
    }

    #[test]
    fn the_uemek_reads_its_second_device() {
        let mut u = uem(Backend::Uemek);
        let ek = u.uemek_mut().expect("its second device");
        ek.reg[uemek::INPUT_REG] = (1 << EK_OUT_SHIFT) | (7 << 5) | 7;
        ek.reg[uemek::CODEC_REG] |= uemek::CODEC_MIC;
        assert_eq!(
            u.sound_out(),
            Some(SoundOut {
                output: Output::Ear,
                mic: true,
                code: 7
            }),
            "the left attenuator, not the right"
        );
        // the amplifier on takes the sound whatever the select says
        let ek = u.uemek_mut().expect("its second device");
        ek.reg[uemek::CODEC_REG] &= !uemek::CODEC_MIC;
        ek.reg[EK_PA_REG] = (19 << 1) | EK_PA_ON;
        assert_eq!(
            u.sound_out(),
            Some(SoundOut {
                output: Output::Pa,
                mic: false,
                code: 19
            })
        );
        let ek = u.uemek_mut().expect("its second device");
        ek.reg[EK_PA_REG] = 0;
        ek.reg[uemek::INPUT_REG] = 25;
        assert_eq!(u.sound_out(), None, "no output selected");
    }

    #[test]
    fn two_channels_take_both_converters_and_both_outputs() {
        let mut u = uem(Backend::Uemek);
        let both = uemek::CODEC_SOUND | uemek::CODEC_RIGHT;
        for (converters, sel, pa, want) in [
            (both, 6, 0, true),
            (uemek::CODEC_SOUND, 6, 0, false),
            (both, 2, 0, false),
            (both, 1, 0, false),
            (both, 6, EK_PA_ON, false),
        ] {
            let ek = u.uemek_mut().expect("its second device");
            ek.reg[uemek::CODEC_REG] = converters;
            ek.reg[uemek::INPUT_REG] = sel << EK_OUT_SHIFT;
            ek.reg[EK_PA_REG] = pa;
            assert_eq!(u.stereo_out(), want, "{converters:#x} {sel} {pa}");
        }
        assert!(!uem(Backend::Uem44).stereo_out());
    }

    const fn at(output: Output, mic: bool, code: u8) -> SoundOut {
        SoundOut { output, mic, code }
    }

    #[test]
    fn a_sound_at_its_default_comes_as_it_is() {
        let defaults = [
            at(Output::Ear, false, 7),
            at(Output::Xear, false, 4),
            at(Output::Ear, true, 0xA),
        ];
        // each at its default, and the call apart from the key tones on the same output
        for d in defaults {
            assert_eq!(volume_q16(&defaults, Some(d)), AS_IT_COMES, "{d:?}");
        }
        assert_eq!(volume_q16(&defaults, Some(at(Output::Ear, true, 8))), q16(4));
        assert_eq!(volume_q16(&defaults, Some(at(Output::Ear, false, 10))), q16(-6));
        assert_eq!(volume_q16(&defaults, Some(at(Output::Xear, false, 0))), q16(8));
        // a way out with no default, and none
        assert_eq!(volume_q16(&defaults, Some(at(Output::Hf, false, 3))), AS_IT_COMES);
        assert_eq!(volume_q16(&defaults, None), AS_IT_COMES);
        assert_eq!(volume_q16(&[], Some(at(Output::Ear, false, 15))), AS_IT_COMES);
        // the amplifier's steps rise with the code
        let pa = [at(Output::Pa, false, 16)];
        assert_eq!(volume_q16(&pa, Some(at(Output::Pa, false, 19))), q16(6));
    }

    #[test]
    fn scaling_rounds_and_holds_within_sixteen_bits() {
        let mut pcm = [1_000i16, -1_000, 30_000, -30_000, 0];
        scale(&mut pcm, AS_IT_COMES);
        assert_eq!(pcm, [1_000, -1_000, 30_000, -30_000, 0]);
        scale(&mut pcm, q16(6));
        assert_eq!(pcm, [1_995, -1_995, i16::MAX, i16::MIN, 0]);
        let mut pcm = [1_000i16, -1_000];
        scale(&mut pcm, q16(-6));
        assert_eq!(pcm, [501, -501]);
        assert_eq!(scale_level(16_384, AS_IT_COMES), 16_384);
        assert_eq!(scale_level(16_384, q16(-6)), 8_212);
        assert_eq!(scale_level(30_000, q16(6)), 32_767);
    }
}
