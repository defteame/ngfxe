// SPDX-License-Identifier: MPL-2.0

//! What the UEM's outputs to the board are doing, read from its registers: the two light drivers (DLIGHT, KLIGHT), the
//! vibra and the buzzer. These are pure functions of the register file, what a board would see on the pins; the node
//! binds them through `UemPorts::output`.
//!
//! The layouts are the firmware's own writers, decoded in the three builds \[C\]:
//!
//! * `DriverPWMR` 0x0F: bits 3:0 the display level, 7:4 the keypad level, each written inverted
//!   (`15 - percent * 15 / 100`), so 0 is brightest (`hw_light_display_set`, `hw_light_keypad_set`);
//! * `DriverR` 0x10: bit 0 the display light on, bit 1 the keypad light on, bit 2 CALLED1 ([`Lights::called1`]; no gate
//!   of the others: RM-37 03.10 never writes it and its display light still fades), bit 7 the buzzer's enable;
//! * `VCLKR` 0x11 (write side): the vibra, `(level << 4) | 0x0A` on, `0x0D` for level 15, bit 3 cleared off \[C\];
//!   bit 3 runs the motor \[D\];
//! * `BPWMR` 0x13 (write side): the buzzer's PWM, 0..63 in bits 5:0: that many 128ths of the tone's period \[D: the
//!   loudest ringing volume writes 63\];
//! * `BuzzFreqR` 0x18: the buzzer's 14-bit frequency word, `F = 2^21 / (cbus / f - 1)` (04.08 `0x0136D568`); the
//!   tone played is its inverse `f = cbus * F / (F + 2^21)`, what the firmware asked for \[D\].
//!
//! The Series 30 builds drive the same output another way \[C:fw, C:run\]. They never write `DriverR` bit 0 and write
//! the display level as it is: 15 at 100 %, 0 at 0 %. Off, the S40 builds leave bit 0 clear and the level at 15, so one
//! state of the registers is dark on their boards and lit on these. The circuits behind the pin differ then, an LED
//! driver's enable there and a transistor here \[D\], and the board says which it has ([`Uem::set_light_by_level`]).
//! The 1100's 08.11 drives KLIGHT, its torch, by the level in bits 7:4 alone, never `DriverR` bit 1 \[C:run\], and
//! sets that level from the battery's voltage and temperature so that the LED's mean current stays steady \[C:fw\]:
//! the torch is lit at any level above 0 ([`Uem::set_klight_by_level`]).
//!
//! On a UEMEK the lights are three outputs, each an 8-bit level \[C:fw\]:
//!
//! * the display light: switched by `DriverR` bit 0, its level device 2's `0x09`, written inverted (255 − level), so
//!   that the register holds the share of time the output is low ([`Uem::dlight_low`]);
//! * KLIGHT: switched by `DriverR` bit 1, its level all eight bits of `DriverPWMR`, not inverted;
//! * CALLED2: switched by device 2's `0x1A` bits 0 and 2, its level `0x07`, not inverted (`crate::uemek`); or by
//!   `DriverR` bit 5 at full. That is the 5140's torch, which 3.17 lights through bit 5 alone and never through
//!   device 2 \[C:run\]. The bit has no level register, so a torch is on or off \[S\]; where device 2's switch is on,
//!   it gives the level (the 3220's grips).
//!
//! A level is a percentage of 255 \[D\]: the firmware writes a percentage through a cube curve, so the register holds
//! the output level. The vibra and the buzzer are the UEM's on both parts.
//!
//! On a UEMCLite \[C:fw: the Nokia 1600's 7.02\]:
//!
//! * the screen light is `DriverPWMR` bits 3:0 alone, 0 off and 15 full, written as `(16 x percent - 50) / 100`
//!   (`0x01104186`). There is no key light: the routine for it writes nothing, and one light chain serves both;
//! * the buzzer is switched by bit 14 of `BuzzFreqR`, set after the tone's word and the PWM (`0x0110184A`);
//! * the vibra is `(level << 4) | 0x0B` on and `0x0D` for level 15, which reads as on the UEMK.

use crate::uemek::{self, Uemek};
use crate::{Backend, Uem};

const DRIVER_DISPLAY: u16 = 0x0001;
const DRIVER_KEYPAD: u16 = 0x0002;
const DRIVER_SUPPLY: u16 = 0x0004;
/// `DriverR` bit 5 on a UEMEK: CALLED2 on at full.
const DRIVER_CALLED2: u16 = 0x0020;
const DRIVER_BUZZER: u16 = 0x0080;
/// `BuzzFreqR` bit 14 on a UEMCLite: the buzzer on.
const BUZZ_ON: u16 = 0x4000;
const VCLK_ON: u16 = 0x0008;
/// Set only in the level-15 encoding 0x0D.
const VCLK_FULL: u16 = 0x0004;
const BUZZ_WORD_MASK: u16 = 0x3FFF;
const BUZZ_PWM_MASK: u16 = 0x003F;

/// The light drivers.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Lights {
    /// DLIGHT, the display light: percent, 0 when off.
    pub dlight: u8,
    /// KLIGHT, the keypad light: percent, 0 when off.
    pub klight: u8,
    /// `DriverR` bit 2, CALLED1's switch ([`Lights::called1`]): reported, no gate of the other outputs.
    pub driver: bool,
    /// CALLED2, a UEMEK's third light output: percent, 0 when off or on a part without it.
    pub called2: u8,
}

impl Lights {
    /// CALLED1: percent, full or 0, as no register gives it a level. `DriverR` bit 2 drives it \[D: CALLED1 enables an
    /// LED supply on the 5140's board and on the 7610's (the display's and the keypad's on the one, the keypad's on the
    /// other), and the software of both holds that supply on through `DriverR` bit 2 and `CBCRegR` bit 5\].
    #[must_use]
    pub const fn called1(&self) -> u8 {
        if self.driver { 100 } else { 0 }
    }
}

/// The vibra.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Vibra {
    /// `VCLKR` bit 3.
    pub on: bool,
    /// 0..15 (15: the 0x0D encoding).
    pub level: u8,
    /// `VCLKR` as last written.
    pub raw: u8,
}

/// The buzzer.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Buzzer {
    /// `DriverR` bit 7 (a UEMCLite's `BuzzFreqR` bit 14) and a frequency word to play.
    pub on: bool,
    /// The tone, milli-hertz.
    pub freq_mhz: u32,
    /// `BPWMR` bits 5:0, 0..63.
    pub pwm: u8,
    /// `BuzzFreqR` as last written, 14 bits.
    pub word: u16,
}

/// An inverted brightness nibble as a percentage.
const fn level_percent(inverted_nibble: u16) -> u8 {
    ((15 - (inverted_nibble & 0xF) as u32) * 100 / 15) as u8
}

/// A four-bit output level, not inverted, as a percentage.
const fn level4_percent(nibble: u16) -> u8 {
    ((nibble & 0xF) as u32 * 100 / 15) as u8
}

/// An 8-bit output level as a percentage.
const fn level8_percent(level: u16) -> u8 {
    ((level & 0xFF) as u32 * 100 / 255) as u8
}

/// A UEMEK's three light outputs from `DriverR`, `DriverPWMR` and device 2: CALLED2 by device 2's switch at its level,
/// else by `DriverR` bit 5 at full.
const fn uemek_lights(drv: u16, pwm: u16, ek: &Uemek) -> Lights {
    let r = &ek.reg;
    Lights {
        dlight: if drv & DRIVER_DISPLAY != 0 {
            level8_percent(0xFF - (r[uemek::DLIGHT_LEVEL] & 0xFF))
        } else {
            0
        },
        klight: if drv & DRIVER_KEYPAD != 0 {
            level8_percent(pwm)
        } else {
            0
        },
        driver: drv & DRIVER_SUPPLY != 0,
        called2: if r[uemek::CALLED2_SWITCH] & uemek::CALLED2_ON == uemek::CALLED2_ON {
            level8_percent(r[uemek::CALLED2_LEVEL])
        } else if drv & DRIVER_CALLED2 != 0 {
            100
        } else {
            0
        },
    }
}

impl Uem {
    /// The light drivers: the UEMK's two, a UEMEK's three, or a UEMCLite's one.
    #[must_use]
    pub fn lights(&self) -> Lights {
        let drv = self.reg[0x10];
        let pwm = self.reg[0x0F];
        if let Some(ek) = self.uemek() {
            return uemek_lights(drv, pwm, ek);
        }
        if self.backend() == Backend::UemcLite {
            return Lights {
                dlight: level4_percent(pwm),
                ..Lights::default()
            };
        }
        Lights {
            dlight: if self.light_by_level {
                level4_percent(pwm)
            } else if drv & DRIVER_DISPLAY != 0 {
                level_percent(pwm)
            } else {
                0
            },
            klight: match self.backend() {
                // The early driver converts a requested 0% to nibble 0 and 100% to nibble 15. It fades up and
                // repeats the full level on key activity while DriverR bit 1 stays clear [C:fw, C:run].
                Backend::Uem44 => level4_percent(pwm >> 4),
                // The 1100's torch: 08.11 sets the level for a steady current and never sets bit 1, so any level is
                // the torch lit [C:fw, C:run].
                _ if self.klight_by_level => {
                    if (pwm >> 4) & 0xF != 0 {
                        100
                    } else {
                        0
                    }
                }
                _ if drv & DRIVER_KEYPAD != 0 => level_percent(pwm >> 4),
                _ => 0,
            },
            driver: drv & DRIVER_SUPPLY != 0,
            called2: 0,
        }
    }

    /// DLIGHT's low side: the share of time the output is low, percent, for a board that lights its display by it (the
    /// 7610's, where a PNP transistor switches the LEDs' supply on while the output is low). The level register holds
    /// that share itself, a UEMEK's device 2's `0x09` and a UEM's `DriverPWMR` bits 3:0: on the boards lit by the high
    /// level the software writes the level inverted, and the 7610's writes it as it is \[C:fw\]. `DriverR` bit 0 does
    /// not gate it \[D: the 7610's software never sets the bit, and its boot code writes 255 for a lit screen\]; that
    /// the bit switches the output's high side alone is supposed \[S\].
    #[must_use]
    pub fn dlight_low(&self) -> u8 {
        match self.uemek() {
            Some(ek) => level8_percent(ek.reg[uemek::DLIGHT_LEVEL]),
            None => (u32::from(self.reg[0x0F] & 0xF) * 100 / 15) as u8,
        }
    }

    /// Whether the FM receiver's sound is routed to the outputs. The early UEM uses the MIC3 route in `AudioCtrlR`,
    /// UEMK_EDGE clears bits 13–8, and UEMEK selects input 7 on device 2's `0x16` \[C:run, D\]. A board that wires its
    /// receiver to MIC3 ([`Uem::set_fm_by_mic3`]) is heard by the MIC3 route on any of them: the Series 30 software opens
    /// it as the early UEM's does (`0x7234` on the 2300's 08.11) \[C:run\].
    #[must_use]
    pub fn fm_route(&self) -> bool {
        if self.fm_by_mic3 {
            return self.reg[crate::reg::AUDIO_CTRL] & crate::audio::FM_ROUTE_EARLY_MASK
                == crate::audio::FM_ROUTE_EARLY;
        }
        match self.uemek() {
            Some(ek) => (ek.reg[uemek::INPUT_REG] >> uemek::INPUT_SHIFT) & 7 == uemek::INPUT_FM,
            None if self.backend() == Backend::Uem44 => {
                self.reg[crate::reg::AUDIO_CTRL] & crate::audio::FM_ROUTE_EARLY_MASK == crate::audio::FM_ROUTE_EARLY
            }
            None => self.reg[crate::reg::AUDIO_CTRL] & crate::audio::FM_ROUTE_MASK == 0,
        }
    }

    /// How loud the FM receiver's sound reaches the outputs, in Q16: 65,536 is the station as it comes. On the early
    /// UEM the radio's ten volumes are ten settings of the route's two amplifiers, from `0x720F` to `0x72A4`
    /// \[C:run\], 3.5 to 4.5 dB apart by the amplifiers' steps ([`crate::audio`]). The loudest is the station as it
    /// comes, and nothing is louder, so a station never clips \[S\]. A board that wires its receiver to MIC3 sets the
    /// same two amplifiers (08.11: `0x7234` and `0x723A`) \[C:run\]. The later companions' own FM input plays as it
    /// comes: a volume is set by what follows it ([`Uem::radio_out`], or a headset's amplifier on the board).
    #[must_use]
    pub fn fm_gain(&self) -> u32 {
        const AS_IT_COMES: u32 = 1 << 16;
        if self.backend() != Backend::Uem44 && !self.fm_by_mic3 {
            return AS_IT_COMES;
        }
        let word = usize::from(self.reg[crate::reg::AUDIO_CTRL]);
        let out = u64::from(crate::audio::FM_OUT_Q16[word & 0xF]);
        let input = u64::from(crate::audio::FM_IN_Q16[word >> 4 & 0xF]);
        u32::try_from((input * out + 0x8000) >> 16).map_or(AS_IT_COMES, |g| g.min(AS_IT_COMES))
    }

    /// The companion's codec control in the UEM's `AudioCtrlR` layout, as the UPP's codec interface reads it
    /// (`ngfxe_ip_upp::uif::codec`): its paths, bits 12 and 13 ([`crate::audio::CODEC_ON`], [`crate::audio::MIC_ON`]),
    /// and the microphone's input and gain. On the UEM it is the register itself. A UEMEK's audio driver never writes
    /// `AudioCtrlR` and powers the converters with device 2's `0x15` instead ([`crate::uemek`]) \[C:run, D\]: there
    /// bit 6 gives bit 12 and bit 7 gives bit 13.
    ///
    /// The microphone's input and gain follow the phone where the board records the gain of its own microphone
    /// ([`Uem::set_mic_gain`]): the input is the one selected if it has a microphone on it (MIC1 has the phone's own,
    /// MIC2 a headset's while one is in, MIC3 none), otherwise none; and the gain is as far from
    /// [`crate::audio::MIC_GAIN_REFERENCE`] as the phone's is from the board's. So a phone hears its own microphone as
    /// loud as the UEM's reference whatever code its board needs for that, and a headset's as much louder or softer as
    /// it sets it \[S: a headset's microphone as sensitive as the phone's\]. Without the board's gain a UEMEK gives
    /// [`crate::audio::MIC_REFERENCE`], the internal microphone's as the UEM's driver programs it \[S\].
    ///
    /// A phone may give its own microphone another gain in a video clip than in a call. The host's sound is as near as
    /// ever, so a board can name the clip's gain too ([`Uem::set_clip_gain`]): it is the reference while the phone's
    /// own microphone is on and no output is selected. The 6230 sets the chip so for a clip alone: in a call and in its
    /// voice recorder an output is selected \[C:run\]. That the host's sound then goes in as it comes is chosen
    /// \[S\]: a clip and a voice memo of one voice are played about as loud as each other. A loud voice the phone
    /// still turns down, by its own lower codes, and a headset's microphone has the call's gain in a clip too.
    ///
    /// This is the control with no accessory on the accessory line; a node with one there asks
    /// [`Uem::codec_control_with`].
    #[must_use]
    pub fn codec_control(&self) -> u16 {
        self.codec_control_with(false)
    }

    /// [`Uem::codec_control`], with whether an accessory that names itself is on the accessory line. Its microphone is
    /// on MIC2 as a plain headset's is, though HEADINT and [`Uem::headset_present`] know nothing of it: with a headset
    /// that names itself the 6230's 05.50 selects MIC2 in a call \[C:run\]. An accessory without a microphone needs no
    /// case of its own: the phone selects its own microphone with one \[D\].
    #[must_use]
    pub fn codec_control_with(&self, accessory: bool) -> u16 {
        use crate::audio::{CODEC_ON, MIC_GAIN, MIC_GAIN_REFERENCE, MIC_GAIN_SHIFT, MIC_ON, MIC_REFERENCE, MIC_SEL};
        let set = self.codec_set();
        let Some(call) = self.mic_gain else {
            return if self.uemek().is_some() {
                set & (CODEC_ON | MIC_ON) | MIC_REFERENCE
            } else {
                set
            };
        };
        // MicSel 3 is MIC1, 1 and 2 are MIC2
        let clip = set & (MIC_ON | MIC_SEL) == MIC_ON | 0x0C00 && self.sound_out().is_none();
        let own = self.clip_gain.filter(|_| clip).unwrap_or(call);
        let connected = match set & MIC_SEL {
            0x0C00 => true,
            0x0400 | 0x0800 => self.headset_present || accessory,
            _ => false,
        };
        let sel = if connected { set & MIC_SEL } else { 0 };
        let code = (set & MIC_GAIN) >> MIC_GAIN_SHIFT;
        let gain = (code + u16::from(MIC_GAIN_REFERENCE))
            .saturating_sub(u16::from(own))
            .min(15);
        set & !(MIC_SEL | MIC_GAIN) | sel | gain << MIC_GAIN_SHIFT
    }

    /// The codec control as the phone set it, before anything the board says of its microphones
    /// ([`Uem::codec_control`]): `AudioCtrlR`, or the same fields from a UEMEK's two registers.
    fn codec_set(&self) -> u16 {
        use crate::audio::{CODEC_ON, MIC_GAIN_SHIFT, MIC_ON};
        let Some(ek) = self.uemek() else {
            return self.reg[crate::reg::AUDIO_CTRL];
        };
        let (r, input) = (ek.reg[uemek::CODEC_REG], ek.reg[uemek::INPUT_REG] >> uemek::INPUT_SHIFT);
        let sound = if r & uemek::CODEC_SOUND != 0 { CODEC_ON } else { 0 };
        let mic = if r & uemek::CODEC_MIC != 0 { MIC_ON } else { 0 };
        let gain = (r >> uemek::MIC_GAIN_SHIFT & 0xF) << MIC_GAIN_SHIFT;
        sound | mic | (input & 4) << 12 | (input & 3) << 10 | gain
    }

    /// Whether the phone listens to a microphone now: the microphone's converter is on and the input selected has a
    /// microphone on it. That is MIC1, the phone's own, and MIC2, a headset's; and on a UEMCLite MIC3 with its first
    /// amplifier at 20 dB, where the 1600's 7.02 has its own microphone in a call (`0xF577`) \[C:run\]. A radio can have
    /// the converter on with none of them: on the loudspeaker its sound comes in at MIC3
    /// ([`Uem::mic3_to_loudspeaker`]), and the 7710 selects no input while its radio plays (`0x32E6` to a headset,
    /// `0x33E6` to the loudspeaker; a call on the same headset `0x3BE6`) \[C:run\].
    #[must_use]
    pub fn microphone_on(&self) -> bool {
        use crate::audio::{MIC_ON, MIC_SEL};
        let set = self.codec_set();
        set & MIC_ON != 0
            && match set & MIC_SEL {
                0x0400 | 0x0800 | 0x0C00 => true,
                0x4400 => self.backend() == Backend::UemcLite,
                _ => false,
            }
    }

    /// The vibra.
    #[must_use]
    pub fn vibra(&self) -> Vibra {
        let v = self.reg[0x11];
        Vibra {
            on: v & VCLK_ON != 0,
            level: if v & VCLK_FULL != 0 { 15 } else { ((v >> 4) & 0xF) as u8 },
            raw: v as u8,
        }
    }

    /// The buzzer, on a board whose CBUS clock (the buzzer's time base) is `cbus_hz`.
    #[must_use]
    pub fn buzzer(&self, cbus_hz: u32) -> Buzzer {
        let word = self.reg[0x18] & BUZZ_WORD_MASK;
        let mut out = Buzzer {
            on: false,
            freq_mhz: 0,
            pwm: (self.reg[0x13] & BUZZ_PWM_MASK) as u8,
            word,
        };
        let switched = match self.backend() {
            Backend::UemcLite => self.reg[0x18] & BUZZ_ON != 0,
            _ => self.reg[0x10] & DRIVER_BUZZER != 0,
        };
        if !switched || word == 0 || cbus_hz == 0 {
            return out;
        }
        out.freq_mhz = (u64::from(cbus_hz) * 1000 * u64::from(word) / (u64::from(word) + (1 << 21))) as u32;
        out.on = out.freq_mhz != 0;
        out
    }
}

/// `hw_buzzer_write`'s arithmetic (04.08 `0x0136D568`): the frequency word the firmware writes for `freq_hz` on a
/// machine of `sysclk_hz` with `UIFCBCCR` = `cbccr`, `q1 = sysclk / (f * (CCR[3:0] + 2))`, `F = 2^21 / (q1 - 1)`.
#[must_use]
pub const fn buzzfreq_word(freq_hz: u32, sysclk_hz: u32, cbccr: u16) -> u16 {
    if freq_hz == 0 {
        return 0;
    }
    let q1 = sysclk_hz as u64 / (freq_hz as u64 * ((cbccr & 0xF) as u64 + 2));
    if q1 < 2 {
        return 0;
    }
    let f = (1u64 << 21) / (q1 - 1);
    (f & 0xFFFF) as u16
}
