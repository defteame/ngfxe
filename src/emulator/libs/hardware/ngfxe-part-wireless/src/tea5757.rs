// SPDX-License-Identifier: MPL-2.0

//! Philips TEA5757 FM tuning and serial interface. The 25-bit register, rising-edge transfers, and dual-purpose MO/ST
//! output follow the Philips product specification, tables 2–6 and figures 3–4 (26 August 1999) \[R\]. The virtual FM
//! stations settle immediately.

use core::num::NonZeroU32;

use ngfxe_emu_core::pins::three_wire::Lines;

use crate::air;

/// The tuner's shift register and live serial state.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tea5757", 1);

const SEARCH: u32 = 1 << 24;
const UP: u32 = 1 << 23;
const MONO: u32 = 1 << 22;
const BAND: u32 = 3 << 20;
const FREQUENCY: u32 = 0x7fff;
const IF_HZ: i64 = 10_700_000;
const PLL_REFERENCE_DIVIDER: i64 = 6;
const SHIFT_BITS: u8 = 25;

/// The FM tuner on WRITE-ENABLE, BUS-CLOCK and DATA, with a separate MO/ST output.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct Tea5757 {
    #[skip(wiring)]
    reference_hz: NonZeroU32,
    #[state]
    word: u32,
    #[state]
    input: u32,
    #[state]
    bits: u8,
    #[state]
    writing: bool,
    #[state]
    clock: bool,
    #[state]
    writes: u32,
    #[state]
    reads: u32,
}

impl Tea5757 {
    /// A tuner clocked by the board's reference. The nominal FM reference is 75 kHz.
    #[must_use]
    pub const fn new(reference_hz: NonZeroU32) -> Self {
        Self {
            reference_hz,
            word: 0,
            input: 0,
            bits: 0,
            writing: false,
            clock: false,
            writes: 0,
            reads: 0,
        }
    }

    /// Observe the bus levels at a pin transition. WRITE-ENABLE high mutes the analogue output.
    pub fn observe(&mut self, lines: Lines) {
        if self.writing != lines.wr {
            if self.writing && self.bits == SHIFT_BITS {
                self.word = self.complete(self.input);
                self.writes = self.writes.wrapping_add(1);
            }
            self.input = 0;
            self.bits = 0;
            self.writing = lines.wr;
        }
        if lines.clk && !self.clock {
            if self.writing {
                self.input = ((self.input << 1) | u32::from(lines.data)) & ((SEARCH << 1) - 1);
            }
            self.bits = self.bits.saturating_add(1);
            if !self.writing && self.bits == SHIFT_BITS - 1 {
                self.reads = self.reads.wrapping_add(1);
            }
        }
        self.clock = lines.clk;
    }

    /// DATA is released in write mode. In read mode the first bit is available before the first clock.
    #[must_use]
    pub fn data(&self) -> Option<bool> {
        (!self.writing).then(|| self.bits < SHIFT_BITS && (self.word >> (SHIFT_BITS - 1 - self.bits)) & 1 != 0)
    }

    /// MO/ST is active low; the idle high clock selects tune status and the low clock selects stereo.
    #[must_use]
    pub fn mo_st(&self) -> bool {
        let station = self.station();
        if self.clock {
            station.is_none()
        } else {
            self.word & MONO != 0 || !station.is_some_and(|(_, s)| s.stereo)
        }
    }

    /// The current station's programme index when the receiver is not muted.
    #[must_use]
    pub fn playing(&self) -> Option<usize> {
        if self.writing {
            return None;
        }
        self.station().map(|(i, _)| i)
    }

    /// The completed tune word and the serial port's frame counts.
    #[must_use]
    pub const fn report(&self) -> (u32, u32, u32) {
        (self.word, self.writes, self.reads)
    }

    /// The station tuned to, muted or not, and its programme index.
    #[must_use]
    pub fn station(&self) -> Option<(usize, &'static air::Station)> {
        if self.word & BAND != 0 {
            return None;
        }
        air::at_frequency(self.tuned_khz(self.word))
    }

    fn tuned_khz(&self, word: u32) -> i64 {
        let lo_hz = i64::from(word & FREQUENCY) * i64::from(self.reference_hz.get()) / PLL_REFERENCE_DIVIDER;
        (lo_hz - IF_HZ) / 1000
    }

    fn complete(&self, word: u32) -> u32 {
        if word & SEARCH == 0 {
            return word;
        }
        let level = [3, 7, 5, 10][(word as usize >> 16) & 3];
        let frequency = if word & BAND == 0 {
            air::next_frequency(self.tuned_khz(word), word & UP != 0, level)
        } else {
            None
        };
        let reference_hz = i64::from(self.reference_hz.get());
        let pll = frequency
            .map(|khz| {
                let lo_hz = i64::from(khz) * 1000 + IF_HZ;
                ((lo_hz * PLL_REFERENCE_DIVIDER + reference_hz / 2) / reference_hz) as u32
            })
            .filter(|&pll| pll <= FREQUENCY)
            .unwrap_or(0);
        (word & !(SEARCH | FREQUENCY)) | pll
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(tuner: &mut Tea5757, word: u32) {
        for bit in (0..SHIFT_BITS).rev() {
            let data = word & (1 << bit) != 0;
            tuner.observe(Lines {
                wr: true,
                clk: false,
                data,
            });
            assert_eq!(tuner.data(), None);
            tuner.observe(Lines {
                wr: true,
                clk: true,
                data,
            });
        }
        tuner.observe(Lines {
            wr: false,
            clk: true,
            data: false,
        });
    }

    #[test]
    fn presets_and_searches_over_the_serial_port() {
        let mut t = Tea5757::new(NonZeroU32::new(75_000).unwrap());
        let pll_87_5 = 7856;
        write(&mut t, pll_87_5);
        assert_eq!(t.playing(), Some(0));
        assert_eq!(t.station().map(|(i, s)| (i, s.khz)), Some((0, 87_500)));
        assert!(!t.mo_st());
        let mut read = u32::from(t.data().unwrap());
        for _ in 1..SHIFT_BITS {
            t.observe(Lines {
                wr: false,
                clk: false,
                data: false,
            });
            t.observe(Lines {
                wr: false,
                clk: true,
                data: false,
            });
            read = (read << 1) | u32::from(t.data().unwrap());
        }
        assert_eq!(read, pll_87_5);
        assert_eq!(t.report(), (pll_87_5, 1, 1));
        write(&mut t, SEARCH | UP | pll_87_5);
        assert_eq!(t.playing(), Some(1));
        assert_eq!(t.report().0, UP | 8176);
        assert!(!t.mo_st());
        t.observe(Lines::default());
        assert!(t.mo_st());
        write(&mut t, SEARCH | UP | 9496);
        assert_eq!(t.report().0, UP);
        assert_eq!(t.playing(), None);
    }

    #[test]
    fn tuning_uses_the_external_reference() {
        let mut t = Tea5757::new(NonZeroU32::new(74_713).unwrap());
        write(&mut t, MONO | 0x1ECE);
        assert_eq!(t.playing(), Some(0));
        write(&mut t, SEARCH | UP | MONO | 0x1ECE);
        assert_eq!(t.report().0, UP | MONO | 8207);
        assert_eq!(t.playing(), Some(1));
    }
}
