// SPDX-License-Identifier: MPL-2.0

//! HAGAR 5 on the NHM-7's RF bus. The 8310 v06.04 DSP writes 16 data bits per transaction through the SCU
//! and the MFI's timed programs \[C:run\]. Register 8 tunes the PLL, register 2 selects the band and register 13
//! is programmed at the receive window's gain changes \[D\]. The other observed writes are kept as register state.
//!
//! Nokia's NHM-7 System Module (Issue 2, pp.31, 34–36) describes a 400 kHz PLL comparison clock, a divide-by-four LO
//! in EGSM900 and divide-by-two in DCS1800 \[R\]. The DSP's scan exhausts both bands when the divider is unpacked with
//! the HAGAR offset below \[D\]. The receive-gain mapping uses the firmware's nine gain settings and the manual's
//! 10 dB baseband steps \[D\]. Analogue settling and absolute gain remain unmeasured.

use core::fmt;

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

use crate::band::{Band, arfcn};
use crate::helgo::divider;

/// The board model key. Other HAGAR revisions can use their own key and describe their register differences here.
pub const MODEL_KEY: &str = "hagar5";

/// HAGAR's snapshot section, independent of the silicon revision and of Helgo's snapshot format.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rf.hagar", 2);

/// The RF-bus register whose words select the receive band and participate in receive mode changes.
pub const REG_BAND: u8 = 2;

/// Register-2 words issued by the timed receive program for the tracking phase \[C:run\].
pub const RX_TRACKING_WORDS: [u32; 2] = [0x1054, 0x082A];

/// Extra receive sample periods from the strobe in a timed program with a tracking word \[S, fitted\].
pub const RX_TRACKING_DELAY: u64 = 16;

/// The register the chip's identity is read from, ten bits wide \[C:run: the NHM-7 04.04's start-up test
/// `ST_RF_CHIP_ID_TEST`, the one read any build makes\].
pub const REG_IDENTITY: u8 = 14;
/// The length of that read.
const IDENTITY_BITS: u8 = 10;
/// HAGAR 5's identity \[D\]: the test takes `0104` and `0105` and no other \[C:fw: 04.04, 0x0143749C\], of which the
/// second is this revision's by its number. Later builds leave the test out.
pub const IDENTITY: u16 = 0x105;

const REG_SYNTH: usize = 8;
const REG_GAIN: usize = 13;
const REG_COUNT: usize = 32;
const COMPARISON_HZ: u64 = 400_000;

/// The difference between the raw PLL word and the packed prescaler counters.
const PLL_OFFSET: u16 = 38;

/// HAGAR 5's RF-bus state.
#[derive(Visit, Clone, Debug, Default, PartialEq, Eq)]
pub struct Hagar {
    #[state]
    regs: [u16; REG_COUNT],
    #[state]
    band_select: u16,
    #[state]
    rx_gain: u16,
    #[state]
    writes: [u32; REG_COUNT],
    #[state]
    reads: u64,
    #[state]
    rejected: u64,
    #[state]
    resets: u64,
    #[state]
    in_reset: bool,
}

impl Hagar {
    /// Its known-limitations row (`ngfxe-part-rf::hagar`): the PLL, the band and the receiver's gain steps are read
    /// from the DSP's own writes. A read other than the identity's goes unanswered, the gain's absolute level and its
    /// split across the control words are provisional, a transfer takes no time, and nothing analogue is modelled.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "hagar",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// Drives the reset input. Asserting it clears the register file \[S\].
    pub fn set_reset(&mut self, asserted: bool) {
        if asserted && !self.in_reset {
            self.regs = [0; REG_COUNT];
            self.band_select = 0;
            self.rx_gain = 0;
            self.resets = self.resets.wrapping_add(1);
        }
        self.in_reset = asserted;
    }

    /// Receives a six-bit address and a data word. A read of the chip's identity ([`REG_IDENTITY`]) is answered; any
    /// other goes unanswered: no build makes one.
    pub fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        let reg = usize::from((addr >> 1) & 0x1F);
        if !self.in_reset && addr & 1 != 0 && reg == usize::from(REG_IDENTITY) && bits == IDENTITY_BITS {
            return Some(u32::from(IDENTITY));
        }
        if self.in_reset || bits != 16 {
            self.rejected = self.rejected.wrapping_add(1);
        } else if addr & 1 != 0 {
            self.reads = self.reads.wrapping_add(1);
        } else {
            let word = data as u16;
            self.regs[reg] = word;
            self.writes[reg] = self.writes[reg].wrapping_add(1);
            // The FSM also writes all ones here. It supplies no band selection [S]. Invalidating the selection
            // during this write muted the remainder of the DSP's still-open FCCH window [C:run].
            if reg == usize::from(REG_BAND) && word != u16::MAX {
                self.band_select = word;
            }
            // The SCU writes companion controls during the MFI's timed gain changes [C:run].
            if reg == REG_GAIN && !matches!(word, 0x001E | 0x801E | 0x811E | 0x00DE | 0x003C) {
                self.rx_gain = word;
            }
        }
        None
    }

    fn band(&self) -> Option<Band> {
        // Both the timed and direct register-2 writes select the same band [D: paired with the scan ranges].
        match self.band_select & 0x7FFF {
            0x1054 => Some(Band::Gsm900),
            0x082A => Some(Band::Dcs1800),
            _ => None,
        }
    }

    fn vco_hz(&self) -> Option<u64> {
        let packed = self.regs[REG_SYNTH].checked_sub(PLL_OFFSET)?;
        if packed & 0x40 != 0 {
            return None;
        }
        // Bit 6 separates the modulo-64 A counter from the main counter. Restore the offset after unpacking [D].
        let n = divider(u32::from(packed)) + u32::from(PLL_OFFSET);
        Some(u64::from(n) * COMPARISON_HZ)
    }

    /// The downlink currently selected by the DSP, on the ARFCN raster.
    #[must_use]
    pub fn tuned(&self) -> Option<(Band, u16)> {
        let band = self.band()?;
        let rx = self.vco_hz()? / band.vco_multiple();
        Some((band, arfcn(band, rx)?))
    }

    /// The uplink selected by the DSP's transmit schedule. A program leaving the paired downlink divider in
    /// place uses that channel \[S\]. During paging access the DSP explicitly tunes to the uplink \[C:run\].
    #[must_use]
    pub fn transmit_tuned(&self) -> Option<(Band, u16)> {
        let band = self.band()?;
        let hz = self.vco_hz()? / band.vco_multiple();
        let duplex_hz = match band {
            Band::Gsm900 => 45_000_000,
            Band::Dcs1800 => 95_000_000,
            Band::Pcs1900 => return None,
        };
        let n = arfcn(band, hz + duplex_hz).or_else(|| arfcn(band, hz))?;
        Some((band, n))
    }

    /// Estimated receiver gain in dB relative to the low-LNA, zero-baseband-gain setting.
    #[must_use]
    pub fn gain(&self) -> Option<i32> {
        gain_db(self.band()?, self.rx_gain)
    }

    /// The traffic accepted by this die and its last tune.
    /// # Errors
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        let writes = self.writes.iter().map(|&n| u64::from(n)).sum::<u64>();
        writeln!(
            f,
            "rf.hagar  HAGAR 5: {writes} write(s), {} unanswered read(s), {} rejected transfer(s), {} reset(s); {} PLL write(s)",
            self.reads, self.rejected, self.resets, self.writes[REG_SYNTH],
        )?;
        if let Some((band, arfcn)) = self.tuned() {
            writeln!(f, "rf.hagar  tuned to {} ARFCN {arfcn}", band.name())?;
        }
        Ok(())
    }
}

/// The LNA's gain step in dB: 25 in both bands \[C: the NHM-7 06.20 DSP's own default gain tables, read in its data
/// memory at the idle screen (EGSM900 at `0x8ABC`, DCS1800 at `0x8AC5`, nine settings in 1/64 dB): each LNA-on setting
/// stands 25.0 dB above its LNA-off twin in both bands (DCS1800 `0x16F8` - `0x10B8`, `0x1978` - `0x1338`)\]. The NHM-7
/// System Module gives a typical step of 30 dB in GSM1800 (p.34) \[R\], but a phone with no factory receive tuning (this
/// one formats its own permanent memory) reads its levels by the DSP's defaults, so the model takes those. Helgo's step
/// ([`crate::helgo::lna_db`]) is its own.
#[must_use]
pub const fn lna_db(band: Band) -> i32 {
    match band {
        Band::Gsm900 | Band::Dcs1800 | Band::Pcs1900 => 25,
    }
}

/// Receiver gain for a full AGC setting \[C\]: the DSP's nine-word table at its data `0x8018` orders the settings, and
/// its per-band tables give each one's gain, -10, 0, +10, +15, +25, +35, +45, +55 and +65 dB from `0x0024` in both bands
/// (see [`lna_db`]). Nokia's system module gives a 10 dB baseband increment and a further 10 dB step in the offset
/// stages \[R\]. The preceding control writes hold the last full setting \[S\].
#[must_use]
pub const fn gain_db(band: Band, word: u16) -> Option<i32> {
    let bb = match word & !1 {
        0x0224 | 0x8224 => -10,
        0x0024 | 0x8024 => 0,
        0x004C | 0x804C => 10,
        0x80D8 => 20,
        0x8118 => 30,
        0x8018 => 40,
        _ => return None,
    };
    let lna = if word & 0x8000 != 0 { lna_db(band) } else { 0 };
    Some(bb + lna)
}
