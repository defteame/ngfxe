// SPDX-License-Identifier: MPL-2.0

//! The UEMEK's second CBUS device and its A/D's further inputs: what the UEMEK has beyond the UEM's register file,
//! which serves CBUS device 1 as the UEMK's does ([`crate::Backend::Uemek`]).
//!
//! What the firmware does with it \[C:fw, C:run\]:
//!
//! - The second device: the driver's 66-row descriptor table puts its rows 48–65 at CBUS device 2 by the row alone.
//!   They are eighteen registers, `0x01`–`0x09` (8 bits), `0x12`–`0x13` (8 bits, read-only) and `0x14`–`0x1A` (16
//!   bits), of which the builds read use eight: `0x07`, `0x09`, `0x15`–`0x1A`.
//! - The lights: `0x09` is the display light's level, `0x07` and `0x1A` the level and switch of CALLED2, the third
//!   light output (decoded in `crate::out`).
//! - The sound and the loops: the audio driver writes `0x15`–`0x18` where the UEMK's writes `AudioBiasR` and
//!   `AudioCtrlR`. The earpiece loop's self-test saves `0x15` bits 6–7, `0x16` bits 13–15 and `0x18` bit 3, sets
//!   `0x16`'s three bits to 0 and `0x18` bit 3 to 1, and restores them. One routine trims by successive approximation
//!   on `0x17`: bit 6 set, a six-bit trial in bits 7–12, bit 15 read back, six tries.
//! - The A/D: the read routine accepts channels 0–15. Channel 14 is a separate slot, read with channel 7 by a
//!   temperature routine as its divider's reference \[D\]; channel 15 is slot 8 converted while `0x19` bits 13–12 are
//!   `01`.
//! - A regulator: `0x19` bit 7 and `0x1A` bits 3–5, switched by the regulator routine. `0x19` bit 7 is the Pop-Port's
//!   accessory supply (`VOUT`, [`VOUT_REG`]), set right after the accessory server's six reads of the accessory line
//!   with an identified accessory there, on RH-37 06.22 and NPL-5 3.17 \[C:run\]; which supply `0x1A` bits 3–5 switch
//!   is \[U\].
//!
//! The model \[S\] is a store per register that reads back what was written (every save-and-restore and
//! read-modify-write the firmware makes needs that), with behaviour where the firmware's use shows one:
//!
//! - the trim comparator in `0x17` bit 15 ([`Uemek::comparator`]); any answer ends the trim, whose loop is bounded
//!   \[C:run\];
//! - `0x19` bits 13–12 at `01` put the auxiliary input on slot 8 \[C:fw for the bits, D for the reading\];
//! - `0x15` bits 6 and 7 power the codec's two converters ([`CODEC_SOUND`], [`CODEC_MIC`]), handed to the UPP's codec
//!   interface in the UEM's layout ([`Uem::codec_control`](crate::Uem::codec_control)).
//!
//! The other sound fields are stores whose meaning is \[U\]: `0x16`'s two five-bit fields change around each sound
//! (06.22: 6 and 6 at rest, 7 and 7 while a key tone sounds) \[C:run\], gains by their look \[S\]. A power-on reset
//! clears the file \[S\]; the firmware's power-on table writes `0x15`, `0x16`, `0x18` (and, from its 05 builds, `0x09`)
//! to 0 itself. A register the device does not declare is its table's discovery hook, as `SUCDR` is device 1's.
//!
//! It lives in the [`Uem`](crate::Uem) of a UEMEK ([`Uem::uemek`](crate::Uem::uemek)) and is reached through the UEM's
//! CBUS entry points, which route device 2 here. Its state is the [`SECTION`] section (`upp.uem.uemek` on a one-node
//! UPP board), which the node registers for a UEMEK alone.

use core::fmt;

use ngfxe_emu_bus::regs;
use ngfxe_emu_core::{Access, Effects};
use ngfxe_emu_state::Visit;

use crate::consts::{ADC_DEFAULT, NREGS};

/// The second register file's CBUS device: the driver sends every handle of its descriptor table's rows 48–65 to
/// device 2, by the row alone \[C:fw\].
pub const SECOND_DEVICE: u8 = 2;

/// What `VersionR` answers on a UEMEK: index 1 in bits 11–8 (the firmware's table gives type 7), major 9 (bit 3 set:
/// type 8, major `(9 & 7) + 1` = 2), minor 0. That is type 8 version 2.0, the part's name. The accessory layer asserts
/// unless the type is 7 or 8, and 0 sends the driver to the older parts' path (type 1): with 0 the firmware stops
/// itself within half a second of its DSP's start, with `0x0190` it runs to the network \[C:run\]. The value is chosen
/// \[S\]: no unit has been read; a v1.1 part would read type 7, or type 8 version 1.1.
pub const VERSION_R: u16 = 0x0190;

/// The A/D's multiplexer slots on the wire: 0–14 \[C:fw: the read routine's bound is 15, and its 15 is slot 8\].
pub const ADC_SLOTS: u8 = 15;
/// Channel 14: a separate slot, the reference of a temperature divider whose sense is channel 7 \[C:fw for the reads,
/// D for the reading\]; which thermistor is \[U\].
pub const ADC_CH_SLOT14: u8 = 14;
/// Channel 15, as the driver numbers it: the auxiliary input, converted on [`AUX_SLOT`] while device 2's `0x19` bits
/// 13–12 are `01` \[C:fw\]; what it measures is \[U\].
pub const ADC_CH_AUX: u8 = 15;
/// The slot the auxiliary input is converted on.
pub const AUX_SLOT: u8 = 8;
/// Device 2's register that selects the auxiliary input.
pub const AUX_SELECT_REG: usize = 0x19;
/// Its selector field, bits 13–12 \[C:fw\].
pub const AUX_SELECT_MASK: u16 = 0x3000;
/// The selector's value that puts the auxiliary input on slot 8: bit 12 set, bit 13 clear \[C:fw\].
pub const AUX_SELECT: u16 = 0x1000;

/// Device 2's register whose [`VOUT_BIT`] switches the Pop-Port's accessory supply \[C:run\].
pub const VOUT_REG: usize = 0x19;
/// The supply's bit.
pub const VOUT_BIT: u16 = 0x0080;
/// The same register's bit that takes the accessory line off HEADINT for the UPP's serial engine
/// ([`crate::Uem::line_taken`]).
pub const LINE_TAKEN: u16 = 0x0400;

/// Device 2's register of the trim comparator.
pub const CAL_REG: usize = 0x17;
/// `0x17` bit 6: the trim runs \[C:fw for the bit, D for the reading\].
pub const CAL_ON: u16 = 0x0040;
/// `0x17` bits 7–12: the trial, six bits.
pub const CAL_TRIAL_SHIFT: u32 = 7;
/// The trial's field after the shift.
pub const CAL_TRIAL_MASK: u16 = 0x003F;
/// The comparator's midpoint: a trial at or above it reads 1 \[S\].
pub const CAL_MIDPOINT: u16 = 32;
/// `0x17` bit 15: the comparator's output, read-only \[C:fw: read\]. The trim's read-modify-writes carry it back (04.94
/// writes `0xD06F`, `0xD02F`, … at `0x0109352C` \[C:run\]): a write's bit 15 is not stored and breaks no contract.
pub const CAL_OUT: u16 = 0x8000;

/// Device 2's register of the codec's two converters' power: `0x15` (its field `0x00C0`).
pub const CODEC_REG: usize = 0x15;
/// `0x15` bit 6: the sound's converter powered \[D\]. It is set before every sound and cleared after it, as the UEM's
/// `AudioCtrlR` bit 12 is ([`crate::audio::CODEC_ON`]). On the 3220's 06.22 a key tone writes `0x2C00` → `0x2C40`
/// after the MCU's `UIFCRCR` ← `0x3C00` and before its `F3/01` to the DSP, and back after; the ringback and the call
/// the same \[C:run\].
pub const CODEC_SOUND: u16 = 0x0040;
/// `0x15` bit 7: the microphone's converter powered \[D\]. It is set beside bit 6 when a call is answered and cleared
/// when it ends, together with `0x18` bit 0 (the twin of the UEM's `AudioBiasR` bit 0, the microphone's bias), as the
/// UEM's `AudioCtrlR` bit 13 is ([`crate::audio::MIC_ON`]). 06.22 writes `0x2C40` → `0x2CC0` at the far end's answer,
/// and back at the End key \[C:run\].
pub const CODEC_MIC: u16 = 0x0080;

/// Where the second amplifier's code of the microphone's path sits in [`CODEC_REG`], four bits: 1.5 dB a step from
/// 0 dB, the UEM's `MicGainCtrl` \[C:fw: Phoenix's BB4.5 audio routing for the UEME, the FN's setter of the field,
/// read for facts\]. The phones' writes agree \[C:run\]: 11 on the 3220 (`0x2C40`), 13 on the 7610 (`0x3440`), 15 on
/// the 6230 (`0x3C55`).
pub const MIC_GAIN_SHIFT: u32 = 10;

/// `0x15` bit 5: the sound's second converter, the right channel's, powered \[C:fw: Phoenix's BB4.5 audio routing for
/// the UEME, the FN's setter of the field, read for facts\]; [`CODEC_SOUND`] is the left's. A key tone and a call leave
/// it off \[C:run: the 6230's `0x3C55`\].
pub const CODEC_RIGHT: u16 = 0x0020;

/// Device 2's register whose bits 15–13 select the analog input, the UEM's `MicSel`: `0x16` \[C:fw: Phoenix's BB4.5
/// audio routing for the UEME, the FN's setter of the field, read for facts\]. 1 is MIC2 at 0 dB, 2 MIC2 at 20 dB, 3
/// MIC1 at 20 dB, 4 MIC3 at 0 dB, 5 MIC3 at 20 dB, 0 none, and 7 the FM receiver's ([`INPUT_FM`]).
pub const INPUT_REG: usize = 0x16;
/// Where the input's three bits sit in [`INPUT_REG`].
pub const INPUT_SHIFT: u32 = 13;
/// [`INPUT_REG`]'s input for the FM receiver \[D\]. 3.17 writes it when its radio opens (`0x16` `0x59CE` → `0xF9CE`
/// → `0xF8C6`, with `0x15` bit 6 cleared: the sound's converter off) and puts back 2 when the radio is switched off
/// (`0x59CE`). In calls with and without a headset, and at rest, the field reads 0, 2 or 3, never 7 \[C:run:
/// `--uem-log` on the 5140's die\].
pub const INPUT_FM: u16 = 7;

/// Device 2's registers behind the light outputs: `0x07` (CALLED2's level), `0x09` (the display light's), `0x1A`
/// (CALLED2's switch). A write to one signals the outputs.
pub const OUTPUT_REGS: u32 = (1 << 0x07) | (1 << 0x09) | (1 << 0x1A);
/// `0x07`: CALLED2's 8-bit level, not inverted \[C:fw\].
pub const CALLED2_LEVEL: usize = 0x07;
/// `0x09`: the display light's 8-bit level, written inverted \[C:fw\]; as it is on a board whose display the output's
/// low side lights ([`crate::Uem::dlight_low`]).
pub const DLIGHT_LEVEL: usize = 0x09;
/// `0x1A`: CALLED2's switch in bits 0 and 2 \[C:fw\]; on while both are set \[S: the driver writes them together\].
pub const CALLED2_SWITCH: usize = 0x1A;
/// The switch's two bits.
pub const CALLED2_ON: u16 = 0x0005;

/// The declared CBUS transfer width of each of device 2's registers, in bits; 0 for a register the descriptor table
/// does not declare \[C:fw\].
pub const REG_BITS: [u8; NREGS] = [
    0, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 0, 0, 0, 0, 0, 0, 8, 8, 16, 16, 16, 16, 16, 16, 16, 0, 0, 0, 0, 0,
];

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf: the UEM's `uemek` sub-section (`upp.uem.uemek` on a one-node UPP board), registered for a UEMEK
/// alone.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uem", "uemek", STATE_VERSION);

regs! {
    /// Device 2's register file, named `"UEMEK.2"` in every diagnostic. No register here has a measured name (Nokia's
    /// register map names only device 1's): each is `R` and the descriptor table's number in two hex digits \[C:fw\],
    /// an inferred name that a measured one replaces (`docs/decisions.md#naming`).
    pub const SECOND_REGS: RegTable<Uemek> = "UEMEK.2" {
        0x02 R01 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x01, 0x00FF>);
        0x04 R02 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x02, 0x00FF>);
        0x06 R03 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x03, 0x00FF>);
        0x08 R04 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x04, 0x00FF>);
        0x0A R05 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x05, 0x00FF>);
        0x0C R06 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x06, 0x00FF>);
        0x0E R07 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x07, 0x00FF>);
        0x10 R08 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x08, 0x00FF>);
        0x12 R09 L1 warn(0x00FF) rw(Uemek::rd, Uemek::wr_plain::<0x09, 0x00FF>);
        0x24 R12 L1 warn         r(Uemek::rd);
        0x26 R13 L1 warn         r(Uemek::rd);
        0x28 R14 L1 warn(0xFFFF) rw(Uemek::rd, Uemek::wr_plain::<0x14, 0xFFFF>);
        0x2A R15 L1 warn(0xFFFF) rw(Uemek::rd, Uemek::wr_plain::<0x15, 0xFFFF>);
        0x2C R16 L1 warn(0xFFFF) rw(Uemek::rd, Uemek::wr_plain::<0x16, 0xFFFF>);
        0x2E R17 L1 warn(0xFFFF) rw(Uemek::rd, Uemek::wr_plain::<0x17, 0x7FFF>);
        0x30 R18 L1 warn(0xFFFF) rw(Uemek::rd, Uemek::wr_plain::<0x18, 0xFFFF>);
        0x32 R19 L1 warn(0xFFFF) rw(Uemek::rd, Uemek::wr_plain::<0x19, 0xFFFF>);
        0x34 R1A L1 warn(0xFFFF) rw(Uemek::rd, Uemek::wr_plain::<0x1A, 0xFFFF>);
    }
}

/// A register of device 2's name, `None` for one it does not declare.
#[must_use]
pub fn reg_name(reg: u8) -> Option<&'static str> {
    SECOND_REGS.name_at(u32::from(reg) << 1)
}

/// A register of device 2's declared width in bits, 0 for one it does not declare.
#[must_use]
pub fn reg_bits(reg: u8) -> u8 {
    REG_BITS.get(usize::from(reg)).copied().unwrap_or(0)
}

/// The UEMEK's second device: device 2's register file and the A/D's further inputs, in the section's order.
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "ek->")]
pub struct Uemek {
    /// Device 2's registers as last written, by register number (a slot the device does not declare stays 0).
    #[state]
    pub reg: [u16; NREGS],
    /// The A/D's inputs past the UEM's fourteen, the world's readings, which no reset moves: slot 14's, then the
    /// auxiliary input's ([`ADC_CH_SLOT14`], [`ADC_CH_AUX`]).
    #[state]
    pub adc: [u16; 2],
    /// CBUS reads of device 2 that reached the file.
    #[state]
    pub n_reads: u64,
    /// CBUS writes to device 2 that reached the file.
    #[state]
    pub n_writes: u64,
    /// CBUS transfers to device 2 past `MAX_CBUS_REGS`, refused.
    #[state]
    pub n_bad_reg: u64,
    /// Transfers to device 2 at a width other than the register's declared one, carried on at the declared width.
    #[state]
    pub n_width_mismatch: u64,
    /// Conversions of slot 14.
    #[state]
    pub n_slot14: u64,
    /// Conversions of the auxiliary input.
    #[state]
    pub n_aux: u64,
}

impl Default for Uemek {
    fn default() -> Self {
        Uemek::new()
    }
}

impl Uemek {
    /// The part as built: every register 0, both further inputs at `ADC_DEFAULT` (0x0180), no transfer.
    #[must_use]
    pub const fn new() -> Uemek {
        Uemek {
            reg: [0; NREGS],
            adc: [ADC_DEFAULT; 2],
            n_reads: 0,
            n_writes: 0,
            n_bad_reg: 0,
            n_width_mismatch: 0,
            n_slot14: 0,
            n_aux: 0,
        }
    }

    /// A power-on reset: every register to 0 \[S\]; the inputs and the counters stay.
    pub(crate) fn power_on_reset(&mut self) {
        self.reg = [0; NREGS];
    }

    /// Register `reg` as a read answers it, with no side effect: the stored bits under the register's width, and the
    /// comparator in `0x17` bit 15; 0 for a register the device does not declare.
    #[must_use]
    pub fn read(&self, reg: u8) -> u32 {
        let r = usize::from(reg);
        let v = match reg_bits(reg) {
            0 => 0,
            8 => self.reg[r] & 0x00FF,
            _ => self.reg[r],
        };
        if r == CAL_REG {
            return u32::from((v & !CAL_OUT) | if self.comparator() { CAL_OUT } else { 0 });
        }
        u32::from(v)
    }

    /// The trim comparator, `0x17` bit 15: 1 while bit 6 is set and the trial is at least [`CAL_MIDPOINT`] \[S\].
    #[must_use]
    pub const fn comparator(&self) -> bool {
        let v = self.reg[CAL_REG];
        v & CAL_ON != 0 && (v >> CAL_TRIAL_SHIFT) & CAL_TRIAL_MASK >= CAL_MIDPOINT
    }

    /// Whether `0x19`'s selector puts the auxiliary input on slot 8.
    #[must_use]
    pub(crate) const fn aux_selected(&self) -> bool {
        self.reg[AUX_SELECT_REG] & AUX_SELECT_MASK == AUX_SELECT
    }

    /// A further input's reading as stored: channel 14's or the auxiliary input's; `None` for any other channel.
    #[must_use]
    pub fn input(&self, channel: u8) -> Option<u16> {
        self.adc.get(usize::from(channel.checked_sub(ADC_CH_SLOT14)?)).copied()
    }

    /// Sets a further input (channel 14 or 15); `false` for any other channel, which is not this file's.
    pub fn set_input(&mut self, channel: u8, value: u16) -> bool {
        match channel
            .checked_sub(ADC_CH_SLOT14)
            .and_then(|k| self.adc.get_mut(usize::from(k)))
        {
            Some(a) => {
                *a = value;
                true
            }
            None => false,
        }
    }

    /// Counts a conversion of a further input.
    pub(crate) fn count_conversion(&mut self, channel: u8) {
        match channel {
            ADC_CH_SLOT14 => self.n_slot14 = self.n_slot14.wrapping_add(1),
            ADC_CH_AUX => self.n_aux = self.n_aux.wrapping_add(1),
            _ => {}
        }
    }

    /// Every readable register's table entry: its pure reader.
    pub(crate) fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.read((a.off >> 1) as u8)
    }

    /// A store under the register's field.
    pub(crate) fn wr_plain<const REG: usize, const MASK: u16>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[REG] = (v as u16) & MASK;
    }

    /// The report's line: device 2's transfers, the registers the firmware uses, the further inputs' conversions.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report<W: fmt::Write + ?Sized>(&self, f: &mut W) -> fmt::Result {
        let r = &self.reg;
        writeln!(
            f,
            "uem-2     device 2: reads {} writes {}  07={:02X} 09={:02X} 15={:04X} 16={:04X} 17={:04X} 18={:04X} 19={:04X} \
             1A={:04X}  slot 14 conversions {}, aux {}",
            self.n_reads,
            self.n_writes,
            r[0x07],
            r[0x09],
            r[0x15],
            r[0x16],
            r[0x17],
            r[0x18],
            r[0x19],
            r[0x1A],
            self.n_slot14,
            self.n_aux,
        )
    }
}
