// SPDX-License-Identifier: MPL-2.0

//! What the UEM's outputs to the board are doing, read from its registers: the two light drivers (DLIGHT, KLIGHT), the
//! vibra and the buzzer. These are pure functions of the register file, what a board would see on the pins; the node
//! binds them through `UemPorts::output`.
//!
//! The layouts are the firmware's own writers, decoded in the three builds \[C\]:
//!
//! * `DriverPWMR` 0x0F: bits 3:0 the display level, 7:4 the keypad level, each written inverted
//!   (`15 - percent * 15 / 100`), so 0 is brightest (`hw_light_display_set`, `hw_light_keypad_set`);
//! * `DriverR` 0x10: bit 0 the display light on, bit 1 the keypad light on, bit 2 reported only (RM-37 03.10 never
//!   writes it and its display light still fades), bit 7 the buzzer's enable;
//! * `VCLKR` 0x11 (write side): the vibra, `(level << 4) | 0x0A` on, `0x0D` for level 15, bit 3 cleared off \[C\];
//!   bit 3 runs the motor \[D\];
//! * `BPWMR` 0x13 (write side): the buzzer's PWM, 0..63 in bits 5:0: that many 128ths of the tone's period \[D: the
//!   loudest ringing volume writes 63\];
//! * `BuzzFreqR` 0x18: the buzzer's 14-bit frequency word, `F = 2^21 / (cbus / f - 1)` (04.08 `0x0136D568`); the
//!   tone played is its inverse `f = cbus * F / (F + 2^21)`, what the firmware asked for \[D\].
//!
//! On a UEMEK the lights are three outputs, each an 8-bit level \[C:fw\]:
//!
//! * the display light: switched by `DriverR` bit 0, its level device 2's `0x09`, written inverted (255 − level);
//! * KLIGHT: switched by `DriverR` bit 1, its level all eight bits of `DriverPWMR`, not inverted;
//! * CALLED2: switched by device 2's `0x1A` bits 0 and 2, its level `0x07`, not inverted (`crate::uemek`); or by
//!   `DriverR` bit 5 at full. That is the 5140's torch, which 3.17 lights through bit 5 alone and never through
//!   device 2 \[C:run\]. The bit has no level register, so a torch is on or off \[S\]; where device 2's switch is on,
//!   it gives the level (the 3220's grips).
//!
//! A level is a percentage of 255 \[D\]: the firmware writes a percentage through a cube curve, so the register holds
//! the output level. The vibra and the buzzer are the UEM's on both parts.

use crate::uemek::{self, Uemek};
use crate::{Backend, Uem};

const DRIVER_DISPLAY: u16 = 0x0001;
const DRIVER_KEYPAD: u16 = 0x0002;
const DRIVER_SUPPLY: u16 = 0x0004;
/// `DriverR` bit 5 on a UEMEK: CALLED2 on at full.
const DRIVER_CALLED2: u16 = 0x0020;
const DRIVER_BUZZER: u16 = 0x0080;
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
    /// `DriverR` bit 2: reported, not a gate.
    pub driver: bool,
    /// CALLED2, a UEMEK's third light output: percent, 0 when off or on a part without it.
    pub called2: u8,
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
    /// `DriverR` bit 7 and a frequency word to play.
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
    /// The light drivers: the UEMK's two, or a UEMEK's three.
    #[must_use]
    pub fn lights(&self) -> Lights {
        let drv = self.reg[0x10];
        let pwm = self.reg[0x0F];
        if let Some(ek) = self.uemek() {
            return uemek_lights(drv, pwm, ek);
        }
        Lights {
            dlight: if drv & DRIVER_DISPLAY != 0 {
                level_percent(pwm)
            } else {
                0
            },
            klight: match self.backend() {
                // The early driver converts a requested 0% to nibble 0 and 100% to nibble 15. It fades up and
                // repeats the full level on key activity while DriverR bit 1 stays clear [C:fw, C:run].
                Backend::Uem44 => (u32::from((pwm >> 4) & 0x0F) * 100 / 15) as u8,
                _ if drv & DRIVER_KEYPAD != 0 => level_percent(pwm >> 4),
                _ => 0,
            },
            driver: drv & DRIVER_SUPPLY != 0,
            called2: 0,
        }
    }

    /// Whether the FM receiver's sound is routed to the outputs. The early UEM uses the MIC3 route in `AudioCtrlR`,
    /// UEMK_EDGE clears bits 13–8, and UEMEK selects input 7 on device 2's `0x16` \[C:run, D\].
    #[must_use]
    pub fn fm_route(&self) -> bool {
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
    /// comes, and nothing is louder, so a station never clips \[S\]. The later companions' radio plays as it comes at
    /// every volume: their settings are not followed yet.
    #[must_use]
    pub fn fm_gain(&self) -> u32 {
        const AS_IT_COMES: u32 = 1 << 16;
        if self.backend() != Backend::Uem44 {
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
    /// bit 6 gives bit 12, bit 7 gives bit 13, and the microphone's input and gain are [`crate::audio::MIC_REFERENCE`],
    /// the internal microphone's as the UEM's driver programs it \[S\].
    #[must_use]
    pub fn codec_control(&self) -> u16 {
        let Some(ek) = self.uemek() else {
            return self.reg[crate::reg::AUDIO_CTRL];
        };
        let r = ek.reg[uemek::CODEC_REG];
        let sound = if r & uemek::CODEC_SOUND != 0 {
            crate::audio::CODEC_ON
        } else {
            0
        };
        let mic = if r & uemek::CODEC_MIC != 0 {
            crate::audio::MIC_ON
        } else {
            0
        };
        sound | mic | crate::audio::MIC_REFERENCE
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
        if self.reg[0x10] & DRIVER_BUZZER == 0 || word == 0 || cbus_hz == 0 {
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
