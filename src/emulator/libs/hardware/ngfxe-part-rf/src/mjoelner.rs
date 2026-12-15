// SPDX-License-Identifier: MPL-2.0

//! The Mjoelner RF die on the RF bus (PMB3346; N601 on RH-19, the 3100 and 3120): its registers as the DSP's own code
//! programs them, and what they mean where the code, the runs and the service documents say so.
//!
//! The rules come from RH-19 06.31's DSP program (its RF-bus routines, read with `ngfxe-isa-c55x` over
//! `ngfxe-fw-mcu::dsp`'s program view; addresses are 06.31's), checked against RH-50 05.01's, which holds the same
//! length table, routines and constants at its own addresses, and from the transfers 06.31 makes in LLE mode (a die
//! laid from its package, run on the 6610i's board). Tags: \[C\] read in the code or measured, \[D\] derived, \[S\]
//! chosen, \[U\] unknown, \[R\] a facts-only source (RH-19's service manual: its RF and baseband chapters).
//!
//! # The frame
//!
//! The Helgo family's ([`crate::helgo`]): a 6-bit address field, bits 5–1 the register and bit 0 set for a read, then a
//! data word. The code's generic routines (`0x82F6E2` reads, `0x82F73E` writes) take the length from a table indexed by
//! the address's bits 5–1, which gives every register 16 bits ([`BITS`]) \[C\]; a transfer of another length is
//! counted. The synthesiser spans registers 8–11 as on Helgo: the address's bits 2–1 carry the divider word's bits
//! 17–16, the data its bits 15–0 (`0x42C080`–`0x42C0AC`) \[C\]. The MFI's RX and TX programs send 16-bit writes in
//! the same frame.
//!
//! # What the registers mean (as far as the evidence reaches)
//!
//! | Register | What the code writes | Meaning here |
//! |---|---|---|
//! | 8–11 | the divider word before every receive window, search and transmit window (`0x42BFE2`–`0x42C0B2`) | the synthesiser's divider N = 64 × (word >> 7) + (word & 0x7F) ([`divider`]) \[D: a dual-modulus count; the code's packing moves 64 between the two parts for some N, which this reading leaves unchanged\]; the VCO at N × 400 kHz, the 26 MHz VCXO over 65 \[D: the code's per-band bases are the downlink channel × 4 in EGSM900 and × 2 in DCS1800 and PCS1900 for receiving and the uplink channel's for transmitting, at 400 kHz; the scans step N by 2 a channel over E-GSM and P-GSM and by 1 over DCS1800 \[C:run\]\] |
//! | 13 | the AGC's word, through a window's RX program (entries `0x08`, `0x12`, `0x14`) and directly at the AGC's decision (`0x018FC0`–`0x019009`) | bits 15–14 the band: 1 EGSM900, 2 DCS1800, 3 PCS1900 \[C: the code ORs them in by its band code\]; bit 7 the front end's step off \[D\]; bits 11–8 the baseband gain in 6 dB steps \[D\]; bits 5 and 3 \[U\]. A word with no band (bits 15–14 clear: the program's power-down words) is no gain word \[S\] |
//! | 4 | ramped by 128 a write to its target (`0x830F63`), and repeated in each window's RX program (entry 6) \[C\] | the VCXO's AFC word \[D\]: kept; the emulated cell has no frequency error |
//! | 17, 14 | at each RX FSM event 1: 0x70 to 17, 0 to 14, then a read of 17 (`0x0196F4`–`0x019752`) \[C\] | a measurement: the code takes the answer's high byte through a piecewise-linear map and keeps it against a reference the RF start-up sets to 128 (`0x831F3A`) \[C\]; answered with 128 ([`MEASUREMENT`]) \[S\] |
//! | 1 | 0 at a window's power-up and 0x40 at its end (the RX program); 0x7F and 0x40 from the SCU at start-up | the die's mode \[U\]: kept |
//! | 0, 3, 5–7, 10, 16, 19–21, 28–31 | the TX FSM's program at the RF start-up, once \[C:run\] | \[U\]: kept |
//!
//! The AGC's 15 per-step words (its initialised data) are, from step 0: bit 7 with the field at 6 to 10; the field at 6
//! to 15 \[C\]. A unit's calibration reads them so \[C: `3100.PM`'s area 1, its tables taken as differences only; D\]:
//! each step 6.0 dB above the last but between steps 4 and 5, where bit 7 clears and the field falls by 4, and the gain
//! rises 11.7 dB in EGSM900, 11.4 in DCS1800 and 8.2 in PCS1900: bit 7 clear adds about 35.7, 35.4 and 32.2 dB
//! ([`front_db`]). The RF chapter gives the chain's DCN1 0 to 24 dB and its AGC attenuator −48 to 0 dB, each in 6 dB
//! steps \[R\]. Where the field's 0 dB lies is the model's choice \[S\]: field 8, so that the 15 steps span the Helgo
//! family's −12 to 42 dB of baseband gain ([`gain_db`]). The chain's level in each band is the unit's \[C: `3100.PM`'s
//! area 1, its tables' level\]: on the field-8 reference alone the unit's tables sat 7.2–7.5 dB (EGSM900), 10.0–10.4
//! dB (DCS1800) and 8.2–8.3 dB (PCS1900) below the chain's, the same distance at every step, so the chain is that much
//! lower ([`base_db`], to the dB). With it RH-19 06.31 laid with `3100.PM`'s tuning reads the virtual cell at −63 dBm
//! for −62 and finds the cell's FCCH on both timings, as 06.31 and 03.10 laid without a product file do \[C:run\].
//!
//! # Reset and reads
//!
//! - The reset input: the board's line at the board's level \[D: on RH-19 the MCU drives GenIO 6 low from its first
//!   GenIO write and never raises it, and the die receives, so the line is not active low\]. While it is held, every
//!   register reads 0 and transfers are ignored and counted \[S\].
//! - A read of register 17 answers [`MEASUREMENT`] \[S\]; a read of any other answers what was last written \[S\] (no
//!   measured run reads another).
//! - No register reads a version back: one model serves the F3 and F7 parts as far as the code reaches \[C:run; D\].
//! - A transfer takes no time \[S\]: the SCU's idle flag reads 1 at once (`ngfxe_ip_upp::scu`).

use core::fmt;

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

use crate::band::{Band, arfcn, arfcn_tx};

/// The model's key, as a board's part names it (`ngfxe_desc::RfPart::model`).
pub const MODEL_KEY: &str = "mjoelner";

/// The section's leaf, LLE mode only (`rf.mjoelner` on the UPP node, a flat name as Helgo's).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rf.mjoelner", STATE_VERSION);
/// The `rf.mjoelner` section's version.
pub const STATE_VERSION: u32 = 1;

/// Registers on the bus: the address's bits 5–1.
pub const REGS: usize = 32;
/// Every register's length in bits: the code's table gives each 16 \[C\].
pub const BITS: u8 = 16;

/// The synthesiser's first register (8–11: the address's bits 2–1 carry the word's bits 17–16).
pub const REG_SYNTH: u8 = 8;
/// The AFC register.
pub const REG_AFC: u8 = 4;
/// The band and gain register.
pub const REG_GAIN: u8 = 13;
/// The register the code reads a measurement from.
pub const REG_MEASURE: u8 = 17;

/// What a read of register 17 answers: 128 in the high byte, the code's own reference, so that its measurement's
/// difference from the reference is 0 \[S\].
pub const MEASUREMENT: u32 = 128 << 8;

/// The synthesiser's comparison frequency: the 26 MHz VCXO divided by 65, 400 kHz \[D\].
pub const COMPARISON_HZ: u64 = REFERENCE_HZ / 65;
/// The VCXO, Hz ("26 MHz" crystal, the UPP's clock too) \[R\].
pub const REFERENCE_HZ: u64 = 26_000_000;

/// The baseband field's value at 0 dB \[S\]: the 15 AGC steps then span −12 to 42 dB of baseband gain (the module's
/// gain notes).
pub const FIELD_0DB: i32 = 8;

/// The synthesiser's divider N from its 18-bit word \[D\]: `64 × (word >> 7) + (word & 0x7F)`.
#[must_use]
pub const fn divider(word: u32) -> u32 {
    64 * (word >> 7) + (word & 0x7F)
}

/// The synthesiser's 18-bit word for divider `n` with the low count below 64, split as the transfer carries it: the
/// address field (register 8 with the word's bits 17–16 in its bits 2–1, a write) and the 16 data bits.
#[must_use]
pub const fn synth_transfer(n: u32) -> (u8, u32) {
    let word = ((n >> 6) << 7) | (n & 0x3F);
    let addr = (REG_SYNTH << 1) | (((word >> 15) & 6) as u8);
    (addr, word & 0xFFFF)
}

/// The band a register-13 word's bits 15–14 select \[C\]; `None` for a word that names none.
#[must_use]
pub const fn band_of(word: u32) -> Option<Band> {
    match (word >> 14) & 3 {
        1 => Some(Band::Gsm900),
        2 => Some(Band::Dcs1800),
        3 => Some(Band::Pcs1900),
        _ => None,
    }
}

/// The front end's step in `band` when bit 7 is clear, dB \[S: fitted to a unit's calibration, 35.7, 35.4 and 32.2
/// dB, to the dB\].
#[must_use]
pub const fn front_db(band: Band) -> i32 {
    match band {
        Band::Gsm900 => 36,
        Band::Dcs1800 => 35,
        Band::Pcs1900 => 32,
    }
}

/// The chain's level in `band` against the field-8 reference, dB \[C: `3100.PM`'s area 1, its tables 7.2–7.5, 10.0–10.4
/// and 8.2–8.3 dB below that reference's at every step; to the dB\].
#[must_use]
pub const fn base_db(band: Band) -> i32 {
    match band {
        Band::Gsm900 => -7,
        Band::Dcs1800 => -10,
        Band::Pcs1900 => -8,
    }
}

/// The receiver's gain in dB of a register-13 word in `band` \[D, S\]: the band's level ([`base_db`]), the front end's
/// step with bit 7 clear ([`front_db`]), and 6 dB for each unit of bits 11–8 above [`FIELD_0DB`].
#[must_use]
pub const fn gain_db(band: Band, word: u16) -> i32 {
    let front = if word & 0x80 == 0 { front_db(band) } else { 0 };
    base_db(band) + front + 6 * (((word >> 8) & 0xF) as i32 - FIELD_0DB)
}

/// The RF die; its section is [`SECTION`].
#[derive(Visit, Clone, Debug, PartialEq, Eq, Default)]
pub struct Mjoelner {
    /// Each register as last written (its own bits; the synthesiser's word in registers 8–11 whole).
    #[state]
    pub regs: [u32; REGS],
    /// A bit per register written since the last reset.
    #[state]
    pub written: u32,
    /// The reset input is held.
    #[state]
    pub in_reset: bool,
    /// The synthesiser's 18-bit word, as last written.
    #[state]
    pub synth: u32,
    /// The last register-13 word that names a band.
    #[state]
    pub gain_word: u16,
    /// Such a word has been written since the last reset.
    #[state]
    pub gain_set: bool,
    /// Writes, per register.
    #[state]
    pub n_writes: [u32; REGS],
    /// Reads, per register.
    #[state]
    pub n_reads: [u32; REGS],
    /// Transfers while the reset input was held: ignored.
    #[state]
    pub n_ignored: u64,
    /// Transfers of another length than 16 bits.
    #[state]
    pub n_width: u64,
    /// Times the reset input was raised.
    #[state]
    pub n_resets: u64,
    /// Synthesiser writes that changed its divider.
    #[state]
    pub n_retunes: u64,
    /// Writes that came as the SCU's scheduled frames ([`Mjoelner::scheduled`]), counted in [`Mjoelner::n_writes`] too.
    #[state]
    pub n_scheduled: u64,
}

impl Mjoelner {
    /// Its known-limitations row (`ngfxe-part-rf::mjoelner`): the frames, the synthesiser and the band are exact; the
    /// gain's reference within the steps and the measurement's answer are chosen (the chain's level in each band is a
    /// unit's calibration's), a transfer takes no time, and nothing analogue is modelled.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "mjoelner",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The die out of reset, every register 0 \[S\].
    #[must_use]
    pub const fn new() -> Mjoelner {
        Mjoelner {
            regs: [0; REGS],
            written: 0,
            in_reset: false,
            synth: 0,
            gain_word: 0,
            gain_set: false,
            n_writes: [0; REGS],
            n_reads: [0; REGS],
            n_ignored: 0,
            n_width: 0,
            n_resets: 0,
            n_retunes: 0,
            n_scheduled: 0,
        }
    }

    /// One transfer on the bus: `addr` the 6-bit address field (bits 5–1 the register, bit 0 set for a read), `bits`
    /// the data's length, `data` what a write carries. A read's answer; `None` for a write, or while the die is held
    /// in reset (the transfer ignored, counted).
    pub fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        let reg = (addr >> 1) & 0x1F;
        let r = usize::from(reg);
        let read = addr & 1 != 0;
        if self.in_reset {
            self.n_ignored = self.n_ignored.wrapping_add(1);
            return read.then_some(0);
        }
        if bits != BITS {
            self.n_width = self.n_width.wrapping_add(1);
        }
        let mask = if bits >= 32 { u32::MAX } else { (1u32 << bits) - 1 };
        if read {
            self.n_reads[r] = self.n_reads[r].wrapping_add(1);
            let v = if reg == REG_MEASURE { MEASUREMENT } else { self.regs[r] };
            return Some(v & mask);
        }
        self.n_writes[r] = self.n_writes[r].wrapping_add(1);
        let tuned = self.written & SYNTH_SET != 0;
        self.written |= 1 << r;
        let d = data & mask;
        if (REG_SYNTH..REG_SYNTH + 4).contains(&reg) {
            let word = (u32::from(reg - REG_SYNTH) << 16) | (d & 0xFFFF);
            if !tuned || divider(word) != divider(self.synth) {
                self.n_retunes = self.n_retunes.wrapping_add(1);
            }
            self.written |= SYNTH_SET;
            self.synth = word;
            self.regs[r] = word;
        } else {
            self.regs[r] = d;
            if reg == REG_GAIN && band_of(d).is_some() {
                self.gain_word = d as u16;
                self.gain_set = true;
            }
        }
        None
    }

    /// A frame the SCU sends at its scheduled time (`ngfxe_ip_upp::scu::Scu::scheduled`): a write, as
    /// [`Mjoelner::transfer`]'s, counted apart. Once camped the DSP's code sends its synthesiser words only so: the
    /// receive dividers of its windows and the transmit divider of each burst (RH-19 06.31) \[C:run\].
    pub fn scheduled(&mut self, addr: u8, bits: u8, data: u32) {
        if self.in_reset {
            self.n_ignored = self.n_ignored.wrapping_add(1);
            return;
        }
        self.n_scheduled = self.n_scheduled.wrapping_add(1);
        let _ = self.transfer(addr & !1, bits, data);
    }

    /// The reset input's level. Held, the die is in reset: every register 0 and every transfer ignored.
    pub fn set_reset(&mut self, held: bool) {
        if held && !self.in_reset {
            self.n_resets = self.n_resets.wrapping_add(1);
        }
        if held {
            self.regs = [0; REGS];
            self.written = 0;
            self.synth = 0;
            self.gain_word = 0;
            self.gain_set = false;
        }
        self.in_reset = held;
    }

    /// Register `reg` as last written, when it has been since the last reset.
    #[must_use]
    pub const fn reg(&self, reg: u8) -> Option<u32> {
        let r = reg as usize & (REGS - 1);
        if self.written & (1 << r) != 0 {
            Some(self.regs[r])
        } else {
            None
        }
    }

    /// The synthesiser's divider N, once written.
    #[must_use]
    pub const fn synth_n(&self) -> Option<u32> {
        if self.written & SYNTH_SET != 0 {
            Some(divider(self.synth))
        } else {
            None
        }
    }

    /// The VCO's frequency, Hz: N × [`COMPARISON_HZ`].
    #[must_use]
    pub const fn vco_hz(&self) -> Option<u64> {
        match self.synth_n() {
            Some(n) => Some(n as u64 * COMPARISON_HZ),
            None => None,
        }
    }

    /// The band the last gain word selects, once one is written.
    #[must_use]
    pub const fn band(&self) -> Option<Band> {
        if self.gain_set {
            band_of(self.gain_word as u32)
        } else {
            None
        }
    }

    /// The carrier frequency the VCO names in `band`, Hz: its frequency over the band's multiple; `None` off the
    /// multiple's grid or before a tune.
    #[must_use]
    pub const fn carrier_hz(&self, band: Band) -> Option<u64> {
        match self.vco_hz() {
            Some(v) if v.is_multiple_of(band.vco_multiple()) => Some(v / band.vco_multiple()),
            _ => None,
        }
    }

    /// The channel a receive window hears: the band the gain word selects and the ARFCN whose downlink the VCO names
    /// in it; `None` until both are written, or off the band's channels.
    #[must_use]
    pub const fn rx_tuned(&self) -> Option<(Band, u16)> {
        let Some(b) = self.band() else { return None };
        match self.carrier_hz(b) {
            Some(hz) => match arfcn(b, hz) {
                Some(n) => Some((b, n)),
                None => None,
            },
            None => None,
        }
    }

    /// The channel a transmit window sends on: the band the gain word selects and the ARFCN whose uplink the VCO names
    /// in it; or, when the VCO names a downlink instead, that channel (its uplink) \[S\]; `None` until both are
    /// written, or off the band's channels. Within a band the code's receive and transmit dividers never meet (EGSM900
    /// 9252–9598 against 8802–9148, DCS1800 9026–9399 against 8551–8924, PCS1900 9651–9949 against 9251–9549) \[D\].
    ///
    /// The second rule stands in for a transmit word the die does not get: once camped, the code sends its dividers
    /// through the SCU's scheduled command, at the CTSI's `SCSBFTCR` compare (`0x426263`–`0x426287`, the queue at
    /// `0x019B5D`) \[C\], which the SCU keeps as latches (`ngfxe_ip_upp::scu`). The die then still holds the receive
    /// divider when a burst goes out, and the burst goes on that channel's uplink, as a Helgo's does.
    #[must_use]
    pub const fn tx_tuned(&self) -> Option<(Band, u16)> {
        let Some(b) = self.band() else { return None };
        let Some(hz) = self.carrier_hz(b) else { return None };
        match arfcn_tx(b, hz) {
            Some(n) => Some((b, n)),
            None => match arfcn(b, hz) {
                Some(n) => Some((b, n)),
                None => None,
            },
        }
    }

    /// The receiver's gain in dB, once a gain word is written: [`gain_db`] of the last.
    #[must_use]
    pub const fn gain(&self) -> Option<i32> {
        match self.band() {
            Some(b) => Some(gain_db(b, self.gain_word)),
            None => None,
        }
    }

    /// Transfers that reached the registers: writes and reads.
    #[must_use]
    pub fn transfers(&self) -> (u64, u64) {
        let sum = |a: &[u32; REGS]| a.iter().map(|&n| u64::from(n)).sum::<u64>();
        (sum(&self.n_writes), sum(&self.n_reads))
    }

    /// The report line: the transfers, the resets, the synthesiser, the band and gain, and the registers written.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        let (w, r) = self.transfers();
        write!(
            f,
            "rf.mjoelner the RF die: {w} write(s) ({} scheduled), {r} read(s); {} while in reset, ",
            self.n_scheduled, self.n_ignored
        )?;
        write!(
            f,
            "{} of another length; {} reset(s){}",
            self.n_width,
            self.n_resets,
            if self.in_reset { ", held" } else { "" }
        )?;
        match self.synth_n() {
            Some(n) => {
                write!(
                    f,
                    "; the synthesiser N {n} ({} retune(s)), the VCO at {} kHz",
                    self.n_retunes,
                    u64::from(n) * COMPARISON_HZ / 1000
                )?;
                match (self.rx_tuned(), self.tx_tuned(), self.band()) {
                    (Some((b, a)), _, _) => write!(f, ", receiving {} ARFCN {a}", b.name())?,
                    (None, Some((b, a)), _) => write!(f, ", transmitting on {} ARFCN {a}", b.name())?,
                    (None, None, Some(b)) => write!(f, ", on no channel of {}", b.name())?,
                    (None, None, None) => write!(f, ", the band not written")?,
                }
            }
            None => write!(f, "; the synthesiser not written")?,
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

/// The synthesiser's mark in [`Mjoelner::written`], register 8's bit.
const SYNTH_SET: u32 = 1 << REG_SYNTH;
