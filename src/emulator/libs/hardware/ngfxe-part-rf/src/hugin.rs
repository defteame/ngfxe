// SPDX-License-Identifier: MPL-2.0

//! The Hugin+ RF die on the RF bus (PMB3258; N7600 on RH-64, the 1600): the words the DSP's own code sends it, and what
//! they mean where the code and the service documents say so.
//!
//! The rules come from RH-64 7.02's DSP program (its RF-bus routines, tables and radio programs, read with
//! `ngfxe-isa-c55x` over `ngfxe-fw-mcu::dsp`'s program view; addresses are 7.02's). Tags: \[C\] read in the code or
//! measured, \[D\] derived, \[S\] chosen, \[U\] unknown, \[R\] a facts-only source (RH-64's service manual).
//!
//! # The word
//!
//! This die takes no address field: a command is one 24-bit word, the register in its bits 2–0 \[C: every word the code
//! sends to registers 0, 2 and 4 is formed so\]. Nothing is read back \[C\]. The code sends a word in three ways, and
//! the model gets the same word from each ([`Hugin::word`]): at once through the SCU (`0x81CB4E`; the AGC's interrupt
//! has it in line, `0x018D4B` and `0x019041`), at a time through the SCU's scheduled slot (`0x019BD9`, `0x01A766`), and
//! from the MFI's radio programs (`ngfxe_ip_upp::mfi::fsm`).
//!
//! # What the registers mean (as far as the evidence reaches)
//!
//! | Register | Bits | Meaning here |
//! |---|---|---|
//! | 4, the synthesiser (`0x406B5A`–`0x406BE3`) | 20 receive; 19 the upper bands; 18 set in every word that tunes | the direction and the band pair \[D: the code's eight bases\] |
//! | 4 | 17–15 F; 14–10 and 9–3 the low five and the high seven bits of A | the divider 5A + F ([`divider`]) \[D: with it the code's bases and its step of 2 a channel in the lower bands and 1 in the upper name the GSM channels' frequencies exactly, receiving and transmitting, in all four bands\]; the VCO at the divider × 400 kHz, the 26 MHz reference over 65 \[D\], a carrier a quarter of it in the lower bands and half in the upper ("divided by 2 for PCN … or by 4 for EGSM operation") \[R\] |
//! | 4 | bits 20–18 clear, the word of the programs' power-down | the synthesiser off \[D\] |
//! | 2, band and gain | 22 receiver on; 21 the upper bands | \[D: the code ORs them in by its band code\]; a word with bit 22 clear (the programs' idle words) is no gain word \[S\] |
//! | 2 | 14–9, 8–6 and 5–3 | the gain's three parts ([`gain_db`]) \[D\]; bits 19, 16 and 15 go with the upper settings and add nothing in that reading \[U\] |
//! | 0, the mode | 17–15 a step, 4 on | the receiver's start word and its off word \[C: where they are sent; U: the step\]: kept |
//!
//! Bits 23–21 are 100 in every word that tunes and in the mode's, and 001 in the synthesiser's off word \[C\]; what
//! they are is open \[U\], and the model reads nothing from them but register 2's band.
//!
//! The AGC has 15 settings (its initialised data). [`gain_db`] follows the program's own level tables, which it fills
//! at its start and uses as they are when the phone has no tuning record (`0x829EDC` for the lower bands, `0x82A011`
//! for the upper) \[C\]: 6 dB a setting, 5 from setting 4 to 5, the upper bands 1 dB above the lower. Seven weights for
//! the word's parts give all 15 \[D\]. The chain's level is the one at which those tables read the emulated cell at its
//! level \[D\]: −26 to 57 dB in the lower bands. The manual names setting 8 "FEG_ON + DTOS_ON + BB_6 = Vgain_36" \[R\],
//! 15 dB above that: the die's own voltage gain, without the losses before it and the converter after it.
//!
//! The VCXO's AFC is not this die's: "generated in the UEM" \[R\].
//!
//! # What is read and what is fitted
//!
//! Read in the code: the words, the registers, the divider's bases and steps, and the steps between the gain settings.
//! Read in the service manual: the 26 MHz reference, the VCO over 2 and over 4, that nothing resets the die, and the
//! name of setting 8. Fitted on the emulated board: the gain's level (one number for each pair of bands) and, in the
//! part's row (`ngfxe-parts`' `rf`), the transmit lead and the receive delay. No figure is measured on a phone.
//!
//! # Reset
//!
//! The board draws no reset line to it \[R\]. A board that has one holds the die as the other models are held: every
//! register 0 and every word ignored, counted \[S\]. A word takes no time \[S\].

use core::fmt;

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

use crate::band::{Band, arfcn, arfcn_tx};

/// The model's key, as a board's part names it (`ngfxe_desc::RfPart::model`).
pub const MODEL_KEY: &str = "hugin";

/// The section's leaf, LLE mode only (`rf.hugin` on the UPP node, a flat name as Helgo's).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rf.hugin", STATE_VERSION);
/// The `rf.hugin` section's version.
pub const STATE_VERSION: u32 = 1;

/// Registers: the word's bits 2–0.
pub const REGS: usize = 8;
/// A word's bits.
pub const WORD_MASK: u32 = 0xFF_FFFF;

/// The mode register.
pub const REG_MODE: u8 = 0;
/// The band and gain register.
pub const REG_GAIN: u8 = 2;
/// The synthesiser's register.
pub const REG_SYNTH: u8 = 4;

/// A synthesiser word's receive bit.
pub const SYNTH_RECEIVE: u32 = 1 << 20;
/// Its upper-bands bit.
pub const SYNTH_UPPER: u32 = 1 << 19;
/// Its bit set in every word that tunes.
pub const SYNTH_ON: u32 = 1 << 18;
/// A gain word's receiver-on bit.
pub const GAIN_ON: u32 = 1 << 22;
/// Its upper-bands bit.
pub const GAIN_UPPER: u32 = 1 << 21;

/// The synthesiser's comparison frequency: the 26 MHz reference over 65, 400 kHz \[D\].
pub const COMPARISON_HZ: u64 = 26_000_000 / 65;

/// The chain's level in the lower and the upper bands, dB \[D: the program's own level tables, in its units 16 and 17
/// dB above the sum of the parts, less the 80 dB that a 0 dBm signal reads there at a gain of 0 dB on the emulated
/// board\].
const GAIN_BASE_DB: [i32; 2] = [-64, -63];

/// The register a word goes to.
#[must_use]
pub const fn reg_of(word: u32) -> u8 {
    (word & 7) as u8
}

/// The synthesiser's divider of a register-4 word \[D\]: 5A + F, A's low five bits in bits 14–10 and its high seven in
/// 9–3, F in 17–15.
#[must_use]
pub const fn divider(word: u32) -> u32 {
    let a = ((word >> 10) & 0x1F) | (((word >> 3) & 0x7F) << 5);
    5 * a + ((word >> 15) & 7)
}

/// The register-4 word that tunes to divider `n` for receiving (`receive`) or transmitting in the upper or the lower
/// bands, as the code forms it.
#[must_use]
pub const fn synth_word(receive: bool, upper: bool, n: u32) -> u32 {
    let (a, f) = (n / 5, n % 5);
    let mut word = 0x80_0000 | SYNTH_ON | REG_SYNTH as u32;
    if receive {
        word |= SYNTH_RECEIVE;
    }
    if upper {
        word |= SYNTH_UPPER;
    }
    word | (f << 15) | ((a & 0x1F) << 10) | (((a >> 5) & 0x7F) << 3)
}

/// The carrier a register-4 word names, Hz: the VCO ([`divider`] × [`COMPARISON_HZ`]) over 2 in the upper bands and 4
/// in the lower; `None` for a word that leaves the synthesiser off.
#[must_use]
pub const fn carrier_hz(word: u32) -> Option<u64> {
    if word & SYNTH_ON == 0 {
        return None;
    }
    let over = if word & SYNTH_UPPER != 0 { 2 } else { 4 };
    Some(divider(word) as u64 * COMPARISON_HZ / over)
}

/// The receiver's gain in dB of a register-2 word \[D\]: 2 dB for each unit of bits 14–9; 19, 8 and 18 dB for bits 3, 4
/// and 5; 6, 12 and 6 dB for bits 6, 7 and 8; at the band's level.
#[must_use]
pub const fn gain_db(word: u32) -> i32 {
    const PARTS: [(u32, i32); 6] = [(3, 19), (4, 8), (5, 18), (6, 6), (7, 12), (8, 6)];
    let base = GAIN_BASE_DB[(word & GAIN_UPPER != 0) as usize];
    let mut db = base + 2 * ((word >> 9) & 0x3F) as i32;
    let mut k = 0;
    while k < PARTS.len() {
        if word & (1 << PARTS[k].0) != 0 {
            db += PARTS[k].1;
        }
        k += 1;
    }
    db
}

/// The RF die; its section is [`SECTION`].
#[derive(Visit, Clone, Debug, PartialEq, Eq, Default)]
pub struct Hugin {
    /// Each register's word as last written, whole.
    #[state]
    pub regs: [u32; REGS],
    /// A bit per register written since the last reset.
    #[state]
    pub written: u8,
    /// The reset input is held.
    #[state]
    pub in_reset: bool,
    /// The last register-4 word that tunes.
    #[state]
    pub tune: u32,
    /// The last register-2 word with the receiver on.
    #[state]
    pub gain_word: u32,
    /// Such a word has been written since the last reset.
    #[state]
    pub gain_set: bool,
    /// Words, per register.
    #[state]
    pub n_writes: [u32; REGS],
    /// Words while the reset input was held: ignored.
    #[state]
    pub n_ignored: u64,
    /// Transfers in the address-field form, which this die does not take: ignored.
    #[state]
    pub n_addressed: u64,
    /// Times the reset input was raised.
    #[state]
    pub n_resets: u64,
    /// Synthesiser words that changed its divider.
    #[state]
    pub n_retunes: u64,
}

impl Hugin {
    /// Its known-limitations row (`ngfxe-part-rf::hugin`): the words, the synthesiser and the band are exact; the
    /// gain's parts and its level follow the program's own tables, not a phone's; a word takes no time, and nothing
    /// analogue is modelled.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "hugin",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The die out of reset, every register 0 \[S\].
    #[must_use]
    pub const fn new() -> Hugin {
        Hugin {
            regs: [0; REGS],
            written: 0,
            in_reset: false,
            tune: 0,
            gain_word: 0,
            gain_set: false,
            n_writes: [0; REGS],
            n_ignored: 0,
            n_addressed: 0,
            n_resets: 0,
            n_retunes: 0,
        }
    }

    /// One 24-bit word, whichever way it came.
    pub fn word(&mut self, word: u32) {
        if self.in_reset {
            self.n_ignored = self.n_ignored.wrapping_add(1);
            return;
        }
        let word = word & WORD_MASK;
        let reg = reg_of(word);
        let r = usize::from(reg);
        self.n_writes[r] = self.n_writes[r].wrapping_add(1);
        self.written |= 1 << r;
        self.regs[r] = word;
        if reg == REG_SYNTH && word & SYNTH_ON != 0 {
            if self.tune & SYNTH_ON == 0 || divider(word) != divider(self.tune) {
                self.n_retunes = self.n_retunes.wrapping_add(1);
            }
            self.tune = word;
        }
        if reg == REG_GAIN && word & GAIN_ON != 0 {
            self.gain_word = word;
            self.gain_set = true;
        }
    }

    /// A transfer in the address-field form of the other dies: not this die's, counted; nothing answers.
    pub fn transfer(&mut self) -> Option<u32> {
        self.n_addressed = self.n_addressed.wrapping_add(1);
        None
    }

    /// The reset input's level. Held, the die is in reset: every register 0 and every word ignored.
    pub fn set_reset(&mut self, held: bool) {
        if held && !self.in_reset {
            self.n_resets = self.n_resets.wrapping_add(1);
        }
        if held {
            self.regs = [0; REGS];
            self.written = 0;
            self.tune = 0;
            self.gain_word = 0;
            self.gain_set = false;
        }
        self.in_reset = held;
    }

    /// Register `reg`'s word as last written, when it has been since the last reset.
    #[must_use]
    pub const fn reg(&self, reg: u8) -> Option<u32> {
        let r = reg as usize & (REGS - 1);
        if self.written & (1 << r) != 0 {
            Some(self.regs[r])
        } else {
            None
        }
    }

    /// Whether the synthesiser runs: the last register-4 word tunes.
    #[must_use]
    pub const fn synth_on(&self) -> bool {
        self.regs[REG_SYNTH as usize] & SYNTH_ON != 0
    }

    /// The channel a receive window hears: the band and the ARFCN whose downlink the synthesiser's word names; `None`
    /// while it is off or set for transmitting, and off the bands' channels. GSM 850 names no [`Band`]: the emulated
    /// network has none there.
    #[must_use]
    pub const fn rx_tuned(&self) -> Option<(Band, u16)> {
        let word = self.regs[REG_SYNTH as usize];
        if word & SYNTH_RECEIVE == 0 {
            return None;
        }
        channel(word, false)
    }

    /// The channel a transmit window sends on: the band and the ARFCN whose uplink the last word that tunes names;
    /// `None` when that word is for receiving, and off the bands' channels. The word is kept past the programs'
    /// power-down word, which comes while the node still takes the closed window's samples \[S\].
    #[must_use]
    pub const fn tx_tuned(&self) -> Option<(Band, u16)> {
        if self.tune & SYNTH_RECEIVE != 0 {
            return None;
        }
        channel(self.tune, true)
    }

    /// The receiver's gain in dB, once a gain word is written: [`gain_db`] of the last.
    #[must_use]
    pub const fn gain(&self) -> Option<i32> {
        if self.gain_set {
            Some(gain_db(self.gain_word))
        } else {
            None
        }
    }

    /// The words that reached the registers.
    #[must_use]
    pub fn words(&self) -> u64 {
        self.n_writes.iter().map(|&n| u64::from(n)).sum()
    }

    /// The report line: the words, the resets, the synthesiser, the gain, and the registers written.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        write!(
            f,
            "rf.hugin  the RF die: {} word(s); {} while in reset, {} in another die's form; {} reset(s){}",
            self.words(),
            self.n_ignored,
            self.n_addressed,
            self.n_resets,
            if self.in_reset { ", held" } else { "" }
        )?;
        match carrier_hz(self.tune) {
            Some(hz) => {
                write!(
                    f,
                    "; the synthesiser {} at {} kHz ({} retune(s))",
                    if self.synth_on() { "on" } else { "off, last" },
                    hz / 1000,
                    self.n_retunes
                )?;
                match (self.rx_tuned(), self.tx_tuned()) {
                    (Some((b, a)), _) => write!(f, ", receiving {} ARFCN {a}", b.name())?,
                    (None, Some((b, a))) => write!(f, ", transmitting on {} ARFCN {a}", b.name())?,
                    (None, None) => {}
                }
            }
            None => write!(f, "; the synthesiser not tuned")?,
        }
        if let Some(g) = self.gain() {
            write!(f, "; the gain {g} dB")?;
        }
        write!(f, "; registers written:")?;
        for (k, n) in self.n_writes.iter().enumerate() {
            if *n != 0 {
                write!(f, " {k} x{n}")?;
            }
        }
        writeln!(f)
    }
}

/// The channel of a register-4 word: its band and the ARFCN whose uplink (`up`) or downlink its carrier is; `None` for
/// a word that does not tune and for a carrier of no [`Band`].
const fn channel(word: u32, up: bool) -> Option<(Band, u16)> {
    let Some(hz) = carrier_hz(word) else { return None };
    let bands: &[Band] = if word & SYNTH_UPPER != 0 {
        &[Band::Dcs1800, Band::Pcs1900]
    } else {
        &[Band::Gsm900]
    };
    let mut k = 0;
    while k < bands.len() {
        let found = if up {
            arfcn_tx(bands[k], hz)
        } else {
            arfcn(bands[k], hz)
        };
        if let Some(n) = found {
            return Some((bands[k], n));
        }
        k += 1;
    }
    None
}
