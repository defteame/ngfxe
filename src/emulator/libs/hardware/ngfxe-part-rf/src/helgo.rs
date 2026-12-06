// SPDX-License-Identifier: MPL-2.0

//! The Helgo RF die on the RF bus: its registers as the DSP's code programs them, and what they mean where the code and
//! the service documents say so.
//!
//! The rules come from the six builds' DSP code (the RF-bus routines, read with `ngfxe-isa-c55x` over
//! `ngfxe-fw-mcu::dsp`'s program view; addresses are A 04.08's, family B has the same routines at its own) and from
//! every transfer they make in LLE mode (the lab's `rf-traffic`); the later DSP generation's traffic (RH-37's 03.30,
//! 04.94 and 06.22) where named. Tags: \[C\] read in the code or measured, \[D\] derived, \[S\] chosen, \[U\]
//! unknown, \[R\] a facts-only source (the RH-20 service manuals).
//!
//! # The frame
//!
//! A transfer carries a 6-bit address field and a data word of the register's length:
//!
//! - Bits 5–1 of the address are the register (0–31); bit 0 is set for a read \[C\]. The generic routines
//!   (`0x840D54` reads, `0x840DE1` writes) index a table of lengths by the address's bits 5–1 (`BFXTR #3Eh`), and the
//!   read sets bit 0 (`OR #401h`) before taking the answer from the data registers. The version read at boot, the only
//!   other read, sets it too (`0x41D`); every other transfer leaves it clear.
//! - Each register's length is the code's table ([`WIDTHS`]), the same on the builds measured \[C\]. A transfer of
//!   another length is counted (register 22's version-dependent width below aside).
//! - The synthesiser spans registers 8–11: the address's bits 2–1 carry the divider word's bits 17–16, the data its
//!   bits 15–0 (`0x429C20`: the address is `0x10 | (word >> 15) & 6`; the table gives registers 8–11 18 bits) \[C\].
//!
//! # What the registers mean (as far as the evidence reaches)
//!
//! | Register | What the code writes | Meaning here |
//! |---|---|---|
//! | 8–11 | the divider word, before every RX window and search (`0x429BF0`–`0x429C41`) | the synthesiser's divider N: the word packs N as `((N >> 6) << 7) \| (N & 63)`, bit 6 always 0 \[C\]; the VCO runs at N × 400 kHz (26 MHz / 65) \[D: N steps by 1 per 200 kHz channel in the builds' DCS1800 scans and by 2 in their EGSM900 scans, and the service manual's reference channels give the same N: GSM900 ch 37's RX VCO 3769.6 MHz = 9424 × 400 kHz, GSM1800 ch 700's 3685.6 = 9214 × 400 kHz, GSM1900 ch 661's 3920.0 = 9800 × 400 kHz\] |
//! | 2 | the MFI's RX FSM program (entries 3, 5, 7 and `0x1B`: a window's power-up and end) \[C\]; the TX FSM's: the six builds' access-burst program at its power-down (A 04.08's entry `0x75`, a word the RX program also writes) and the later DSP generation's normal-burst program at its power-up (RH-37 04.94's entry `0x43`, a word only it writes) \[C:run\] | the band, bits 14–13: 3 GSM900, 2 DCS1800, 1 PCS1900 \[C: the RX program's register-2 entries under every EGSM900, DCS1800 and PCS1900 tune of the six builds' scans, PCS1900 in family A's second band scan\]; in a transmit word, not the band (below) |
//! | 13 | directly at the AGC's decision (`0x01D20B`–`0x01D252`: one word shared by steps 3–4 and 8–12), and the step's gain word through the RX FSM program (entry `0x13`) \[C\] | the receiver's gain: bit 15 the LNA, bit 9 −12 dB, bits 2–0 the baseband gain in 6 dB steps ([`gain_db`]) \[D, R\]; a word with bit 11 set is the register's other function, not a gain ([`GAIN_OTHER`]) \[S\] |
//! | 14 | read once at boot (`0x84BEB4`–`0x84BED1`); the code keeps bits 15–12 | the die's version, [`HelgoConfig::version`] (a part fact). The code treats 0 and 10 alike (the same frames; 10 runs a compare that 0 branches past, which only the DSP's timing sees). For any other value it ORs `0x180` into both gain words and writes register 22 as 16 bits instead of 22 \[C\] |
//! | 21 | the RX FSM program's entry 9, at a window's power-up: `0x2022` under every EGSM900 tune, `0x2028` under every DCS1800 tune, in both DSP generations; the six builds' TX programs at their power-up, `0x2022` (A 04.08's entry `0x48`) \[C:run\] | \[U\]: stored and read back |
//! | 22 | before every window, 22 bits for versions 0 and 10 (`0x42A6F3`–`0x42A721`) | the MCU's per-band RF tuning (`0x7A93`–`0x7A95`) in the die's layout \[C\]; its fields \[U\] |
//! | 1, 6 | in routines no measured run reaches (`0x884C12`–`0x884C68`, `0x880E01`–`0x880E1F`) \[C\] | \[U\] |
//!
//! The gain and the band reach the die through the MFI's RX FSM (`ngfxe_ip_upp::mfi::fsm`). The model keeps what every
//! transfer writes and derives the tuned channel ([`Helgo::tuned`]) and the gain ([`Helgo::gain`]); the node's receive
//! path applies the gain to the network's samples (`ngfxe_node_upp::lle::air`).
//!
//! Bit 11 splits register 13's words \[C: the words' shapes; S: the reading\]. The AGC's per-step words (the FSM's
//! gain entries `0x11` and `0x13` of a window's program) never set it; the SCU's direct word at the AGC's decision and
//! the program's entries at a window's power-up and power-down (`0x0B`, `0x19`) always do. So the direct word, written
//! between the FSM's two gain entries, is not a gain.
//!
//! The transmit word \[C:run; S the rule\]. The node takes the uplink's carrier from the die's tune at a transmit
//! window's close. The six builds' TX programs leave the RX program's last word in register 2 (their only register-2
//! entry runs after the window). The later DSP generation's normal-burst program writes register 2 at its power-up
//! with bits 13 and 12 cleared (RH-37 03.30, 04.94 and 06.22, entry `0x43`): a word its RX program never writes, whose
//! bits 14–13 read DCS1800 while the divider sits on the EGSM900 cell's channel. Where the transmitter takes its band
//! from is \[U\]. The model reads such a transmit word as no band and takes the band of the RX program's last
//! register-2 word ([`Helgo::transmit_tuned`]) \[S\]; with it the three builds register on the EGSM900 cell \[C:run\].
//! The receive path takes the same tune \[C:run\]: the later generation starts its TX FSM before the receive window of
//! the frame it transmits in, where a receiver tuned by the transmit word hears a quiet carrier.
//!
//! # Reset and reads
//!
//! - The reset input is GenIO 6, active high \[D\]: the MCU's boot pulses it high twice and leaves it low before the
//!   DSP's first transfer \[C: A 04.08 at 3.32 M steps, family B at 2.26 M\]; "RESET (GENIO6) UPP→Helgo" \[R\]. While
//!   it is held, every register reads 0 and transfers are ignored and counted \[S\].
//! - A read of register 14 answers the version in bits 15–12, the rest 0 \[S\]; a read of any other register answers
//!   what was last written \[S\] (no measured run reads another).
//! - A transfer takes no time \[S\]: the SCU's idle flag reads 1 at once (`ngfxe_ip_upp::scu`).

use core::fmt;

use ngfxe_emu_core::band::{self, Arfcns};
use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

/// The model's key, as a board's part names it (`ngfxe_desc::RfPart::model`; the node checks it).
pub const MODEL_KEY: &str = "helgo";

/// The section's leaf, LLE mode only (`rf.helgo` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rf.helgo", STATE_VERSION);
/// The `rf.helgo` section's version.
pub const STATE_VERSION: u32 = 2;

/// Registers on the bus: the address's bits 5–1.
pub const REGS: usize = 32;

/// Each register's length in bits, from the DSP's table of lengths less one, indexed by the register (A 04.08 data
/// word `0xE538`, 06.34 `0xE54E`, RM-37 03.10 `0xCB8C`; the same on all three) \[C\]. Registers 8–11 are the
/// synthesiser's 18 bits, 16 of them in the data.
pub const WIDTHS: [u8; REGS] = [
    16, 16, 16, 16, 16, 16, 22, 16, 18, 18, 18, 18, 12, 16, 16, 10, 10, 10, 10, 10, 10, 16, 22, 16, 8, 8, 8, 8, 8, 8,
    10, 10,
];

/// The synthesiser's first register (8–11: the address's bits 2–1 carry the word's bits 17–16).
pub const REG_SYNTH: u8 = 8;
/// The band register (bits 14–13).
pub const REG_BAND: u8 = 2;
/// The gain register (the RX FSM's gain word, [`gain_db`]).
pub const REG_GAIN: u8 = 13;
/// The version register (bits 15–12).
pub const REG_VERSION: u8 = 14;
/// The tuning register the code writes as 22 bits for versions 0 and 10, as 16 for any other.
pub const REG_TUNING: u8 = 22;
/// A register-13 word with this bit set is the register's other function, not a gain word \[S\].
pub const GAIN_OTHER: u32 = 1 << 11;

/// The synthesiser's comparison frequency: the 26 MHz VCTCXO divided by 65, 400 kHz \[D\].
pub const COMPARISON_HZ: u64 = REFERENCE_HZ / 65;
/// The VCTCXO, Hz ("26 MHz VCTCXO for frequency reference") \[R\].
pub const REFERENCE_HZ: u64 = 26_000_000;

/// A GSM band the die receives in.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Band {
    /// P-GSM and E-GSM 900: the VCO at four times the channel.
    Gsm900,
    /// DCS 1800: the VCO at twice the channel.
    Dcs1800,
    /// PCS 1900: the VCO at twice the channel.
    Pcs1900,
}

impl Band {
    /// Its carriers, in runs (3GPP TS 45.005 §2), from `ngfxe_emu_core::band`, which the radio uses too
    /// (`ngfxe_gsm::band`).
    #[must_use]
    pub const fn arfcns(self) -> Arfcns {
        match self {
            Band::Gsm900 => band::GSM900,
            Band::Dcs1800 => band::DCS1800,
            Band::Pcs1900 => band::PCS1900,
        }
    }

    /// The band a value of register 2's bits 14–13 selects \[C\].
    #[must_use]
    pub const fn of_field(field: u32) -> Option<Band> {
        match field & 3 {
            3 => Some(Band::Gsm900),
            2 => Some(Band::Dcs1800),
            1 => Some(Band::Pcs1900),
            _ => None,
        }
    }

    /// The VCO's multiple of the channel frequency: 4 in GSM900, 2 in the upper bands (SYSMOD p.40: "the VCO runs at 2×
    /// or 4× the channel frequency depending on band"; the reference channels) \[R\].
    #[must_use]
    pub const fn vco_multiple(self) -> u64 {
        match self {
            Band::Gsm900 => 4,
            Band::Dcs1800 | Band::Pcs1900 => 2,
        }
    }

    /// The LNA's gain step in dB: 25 in EGSM900, 30 in the upper bands ("typical AGC step in LNA 30 dB GSM1800/GSM1900,
    /// 25 dB EGSM900", SYSMOD p.45) \[R\].
    #[must_use]
    pub const fn lna_db(self) -> i32 {
        match self {
            Band::Gsm900 => 25,
            Band::Dcs1800 | Band::Pcs1900 => 30,
        }
    }

    /// The band's name in a report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Band::Gsm900 => "GSM900",
            Band::Dcs1800 => "DCS1800",
            Band::Pcs1900 => "PCS1900",
        }
    }
}

/// The downlink (RX) frequency of ARFCN `n` in `band`, Hz, or `None` when the band has no such channel (3GPP TS 45.005
/// §2) \[C\]: GSM900 935.0 + 0.2 n MHz for n 0–124 and 935.0 + 0.2 (n − 1024) for n 975–1023; DCS1800 1805.2 + 0.2 (n
/// − 512) for n 512–885; PCS1900 1930.2 + 0.2 (n − 512) for n 512–810. The runs are [`Band::arfcns`].
#[must_use]
pub const fn rx_hz(band: Band, n: u16) -> Option<u64> {
    if !band.arfcns().holds(n) {
        return None;
    }
    let n = n as u64;
    Some(match band {
        // E-GSM's channels, numbered down from 1024
        Band::Gsm900 if n >= 512 => 935_000_000 - 200_000 * (1024 - n),
        Band::Gsm900 => 935_000_000 + 200_000 * n,
        Band::Dcs1800 => 1_805_200_000 + 200_000 * (n - 512),
        Band::Pcs1900 => 1_930_200_000 + 200_000 * (n - 512),
    })
}

/// The ARFCN whose downlink frequency is `hz` in `band` ([`rx_hz`]'s inverse); `None` off the band's raster or its
/// runs.
#[must_use]
pub const fn arfcn(band: Band, hz: u64) -> Option<u16> {
    let n = match band {
        // E-GSM's 975–1023 lie below 935.0 MHz, numbered down from 1024; P-GSM's 0–124 from it, up from 0
        Band::Gsm900 if hz < 935_000_000 => match raster(935_000_000 - hz) {
            Some(k) if k >= 1 && k <= 512 => 1024 - k,
            _ => return None,
        },
        Band::Gsm900 => match raster(hz - 935_000_000) {
            Some(k) if k < 512 => k,
            _ => return None,
        },
        Band::Dcs1800 if hz >= 1_805_200_000 => match raster(hz - 1_805_200_000) {
            Some(k) if k < 512 => 512 + k,
            _ => return None,
        },
        Band::Pcs1900 if hz >= 1_930_200_000 => match raster(hz - 1_930_200_000) {
            Some(k) if k < 512 => 512 + k,
            _ => return None,
        },
        Band::Dcs1800 | Band::Pcs1900 => return None,
    };
    // below 1024: a whole ARFCN
    let n = n as u16;
    if band.arfcns().holds(n) { Some(n) } else { None }
}

/// Channels of 200 kHz in `offset` Hz, when it is a whole number of them.
const fn raster(offset: u64) -> Option<u64> {
    if offset.is_multiple_of(200_000) {
        Some(offset / 200_000)
    } else {
        None
    }
}

/// The synthesiser's divider N from its 18-bit word \[C\]: `((word >> 7) << 6) | (word & 63)`.
#[must_use]
pub const fn divider(word: u32) -> u32 {
    ((word >> 7) << 6) | (word & 0x3F)
}

/// The synthesiser's 18-bit word for divider `n` as the DSP's code packs it (`0x429C09`–`0x429C18`; the inverse of
/// [`divider`]), split as the transfer carries it: the address field (register 8 with the word's bits 17–16 in its
/// bits 2–1, a write) and the 16 data bits.
#[must_use]
pub const fn synth_transfer(n: u32) -> (u8, u32) {
    let word = ((n >> 6) << 7) | (n & 0x3F);
    let addr = (REG_SYNTH << 1) | (((word >> 15) & 6) as u8);
    (addr, word & 0xFFFF)
}

/// The receiver's gain in dB of a gain word in the RX FSM's layout, relative to every stage off, in `band` \[D, R\]:
/// bit 15 the LNA (its step, [`Band::lna_db`]), bit 9 −12 dB, bits 2–0 the baseband gain in 6 dB steps.
///
/// The AGC's 15 per-step words (`0x01D20B`, the table the RX FSM's gain entry takes) are, from step 0: bit 9 with codes
/// 0 and 1; codes 0–2; the LNA, bit 9 and codes 0 and 1; the LNA and codes 0–7. Read so, each step is 6 dB wherever
/// the LNA stays, and the service manual's settings match: step 12 = "FEG_ON + DTOS_ON + BB_30 = Vgain60", step 14 =
/// "FEG_ON + DTOS_ON + BB_42 = Vgain72" (the LNA's 30 dB and code × 6 dB). The DSP's per-band tables (the MCU's
/// "RSSI 0..14" tuning) absorb the LNA's smaller step in EGSM900.
#[must_use]
pub const fn gain_db(band: Band, word: u16) -> i32 {
    let lna = if word & 0x8000 != 0 { band.lna_db() } else { 0 };
    let atten = if word & 0x0200 != 0 { -12 } else { 0 };
    lna + atten + 6 * (word & 7) as i32
}

/// What a board's part gives the model; the node builds it from `ngfxe_desc::RfPart`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct HelgoConfig {
    /// The version field register 14 reads back in its bits 15–12 (the part's fact).
    pub version: u8,
}

/// The RF die; its section is [`SECTION`].
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct Helgo {
    /// The version field register 14 reads back.
    #[fact("the RF die's version field")]
    pub version: u8,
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
    /// The last register-13 word without [`GAIN_OTHER`].
    #[state]
    pub gain_word: u16,
    /// A gain word has been written since the last reset.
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
    /// Transfers of another length than the register's.
    #[state]
    pub n_width: u64,
    /// Times the reset input was raised.
    #[state]
    pub n_resets: u64,
    /// Synthesiser writes that changed its divider.
    #[state]
    pub n_retunes: u64,
}

impl Helgo {
    /// Its known-limitations row (`ngfxe-part-rf::helgo`): the registers, reads and decodes are exact; a transfer
    /// takes no time on the bus, and nothing analogue is modelled.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "helgo",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The die out of reset, every register 0 \[S\].
    #[must_use]
    pub const fn new(cfg: &HelgoConfig) -> Helgo {
        Helgo {
            version: cfg.version & 0xF,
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
        }
    }

    /// The length a transfer to register `reg` carries: its table's ([`WIDTHS`]), the synthesiser's 16 data bits, and
    /// register 22's 16 bits for a version other than 0 and 10.
    #[must_use]
    pub const fn transfer_bits(&self, reg: u8) -> u8 {
        let r = reg as usize & (REGS - 1);
        if r >= REG_SYNTH as usize && r < REG_SYNTH as usize + 4 {
            return 16;
        }
        if r == REG_TUNING as usize && self.version != 0 && self.version != 10 {
            return 16;
        }
        WIDTHS[r]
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
        if bits != self.transfer_bits(reg) {
            self.n_width = self.n_width.wrapping_add(1);
        }
        let mask = if bits >= 32 { u32::MAX } else { (1u32 << bits) - 1 };
        if read {
            self.n_reads[r] = self.n_reads[r].wrapping_add(1);
            let v = if reg == REG_VERSION {
                u32::from(self.version) << 12
            } else {
                self.regs[r]
            };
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
            if reg == REG_GAIN && d & GAIN_OTHER == 0 {
                self.gain_word = d as u16;
                self.gain_set = true;
            }
        }
        None
    }

    /// The reset input's level. Held high, the die is in reset: every register 0 and every transfer ignored.
    pub fn set_reset(&mut self, high: bool) {
        if high && !self.in_reset {
            self.n_resets = self.n_resets.wrapping_add(1);
        }
        if high {
            self.regs = [0; REGS];
            self.written = 0;
            self.synth = 0;
            self.gain_word = 0;
            self.gain_set = false;
        }
        self.in_reset = high;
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

    /// The band register 2 selects, once written.
    #[must_use]
    pub const fn band(&self) -> Option<Band> {
        match self.reg(REG_BAND) {
            Some(v) => Band::of_field(v >> 13),
            None => None,
        }
    }

    /// The downlink frequency the die receives on in `band`, Hz: the VCO's over the band's multiple; `None` off the
    /// multiple's grid or before a tune.
    #[must_use]
    pub const fn rx_hz_in(&self, band: Band) -> Option<u64> {
        match self.vco_hz() {
            Some(v) if v.is_multiple_of(band.vco_multiple()) => Some(v / band.vco_multiple()),
            _ => None,
        }
    }

    /// The ARFCN the die is tuned to in `band` ([`arfcn`] of [`Helgo::rx_hz_in`]).
    #[must_use]
    pub const fn arfcn_in(&self, band: Band) -> Option<u16> {
        match self.rx_hz_in(band) {
            Some(hz) => arfcn(band, hz),
            None => None,
        }
    }

    /// The ARFCN the die is tuned to, in the band register 2 selects; `None` until both are written.
    #[must_use]
    pub const fn tuned(&self) -> Option<(Band, u16)> {
        match self.band() {
            Some(b) => match self.arfcn_in(b) {
                Some(n) => Some((b, n)),
                None => None,
            },
            None => None,
        }
    }

    /// The ARFCN the die's divider names in the band a register-2 word `word` selects (its bits 14–13).
    #[must_use]
    pub const fn tuned_by(&self, word: u32) -> Option<(Band, u16)> {
        match Band::of_field(word >> 13) {
            Some(b) => match self.arfcn_in(b) {
                Some(n) => Some((b, n)),
                None => None,
            },
            None => None,
        }
    }

    /// The tune a transmit window ends on and a receive window hears (the module's transmit word): the die's tune
    /// ([`Helgo::tuned`]), unless register 2 holds a transmit word (`transmit_word`: one the MFI's transmit program
    /// writes there and its receive program does not). Then it is the divider's channel in the band of `rx_word`, the
    /// receive program's last register-2 word \[S\].
    #[must_use]
    pub const fn transmit_tuned(&self, transmit_word: bool, rx_word: Option<u16>) -> Option<(Band, u16)> {
        if !transmit_word {
            return self.tuned();
        }
        match rx_word {
            Some(w) => self.tuned_by(w as u32),
            None => None,
        }
    }

    /// The receiver's gain in dB in the band register 2 selects, once both it and a gain word are written: the last
    /// register-13 word without [`GAIN_OTHER`], read by [`gain_db`].
    #[must_use]
    pub const fn gain(&self) -> Option<i32> {
        match self.band() {
            Some(b) if self.gain_set => Some(gain_db(b, self.gain_word)),
            _ => None,
        }
    }

    /// Transfers that reached the registers: writes and reads.
    #[must_use]
    pub fn transfers(&self) -> (u64, u64) {
        let sum = |a: &[u32; REGS]| a.iter().map(|&n| u64::from(n)).sum::<u64>();
        (sum(&self.n_writes), sum(&self.n_reads))
    }

    /// The report line: the transfers, the resets, the synthesiser and the registers written.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        let (w, r) = self.transfers();
        write!(
            f,
            "rf.helgo  the RF die (version {}): {w} write(s), {r} read(s); {} while in reset, {} of another length; {} \
             reset(s){}",
            self.version,
            self.n_ignored,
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
                    n * 400
                )?;
                match self.tuned() {
                    Some((b, a)) => write!(f, ", tuned to {} ARFCN {a}", b.name())?,
                    None => write!(f, ", the band not written")?,
                }
            }
            None => write!(f, "; the synthesiser not written")?,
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

/// The synthesiser's mark in [`Helgo::written`], register 8's bit (a bit above the 32 registers' would overflow).
const SYNTH_SET: u32 = 1 << REG_SYNTH;
