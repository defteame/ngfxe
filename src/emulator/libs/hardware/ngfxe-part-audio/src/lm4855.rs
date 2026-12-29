// SPDX-License-Identifier: MPL-2.0

//! National's LM4855: an amplifier for a loudspeaker and a stereo headset, its paths and its volume set over three
//! lines \[D: the maker's data sheet SNAS164C, tables 2 to 4 and "SPI operational description"\].
//!
//! ENB high opens a word, each rising CLK samples DATA, least significant bit first, and ENB falling latches the word
//! if eight bits came. Clocks past the eighth are ignored, and a word cut short changes nothing. The chip never drives
//! a line, so the program can't read it back. Bits 2:0 choose what plays where ([`Paths`]), bits 7:3 are the volume, 32
//! steps of 1.5 dB ([`Lm4855::step`]). At power-on the word is 0: every output is off.
//!
//! It has three inputs: one for the loudspeaker, at a fixed 12 dB, one for both sides of the headset, and a pair, left
//! and right, for the headset's sides. A phone wires the pair to its FM receiver.
//!
//! On a modem's node the pair plays at the volume's steps. What comes in at the other two inputs is the power chip's
//! there, and plays at that chip's volume: the step beside it is not heard (`docs/reference/known-limitations.md`).
//! Behind an application processor's codec both of the headset's inputs play at the volume's step
//! ([`Lm4855::pair_q16`], [`Lm4855::headset_q16`]).
//!
//! A serial port that frames its words sets the chip as the three lines do ([`Lm4855::framed`]).

use ngfxe_emu_core::{Fidelity, Leaf, Rung, leaf};
use ngfxe_emu_state::Visit;

/// The key a part's model names it by.
pub const MODEL_KEY: &str = "lm4855";
/// The `lm4855` section's version.
pub const STATE_VERSION: u32 = 1;
/// The chip's section.
pub const SECTION: Leaf = leaf!("lm4855", STATE_VERSION);

/// The bits of a word.
const BITS: u8 = 8;
/// The pair's gain at each of the volume's steps, Q16: 1.5 dB a step from -34.5 dB to 12 dB \[D: SNAS164C table 4\]. A
/// codec's line inputs have the same steps ([`crate::aic23b`]).
pub(crate) const STEPS: [u32; 32] = [
    1234, 1467, 1744, 2072, 2463, 2927, 3479, 4135, 4915, 5841, 6942, 8250, 9806, 11_654, 13_851, 16_462, 19_565,
    23_253, 27_636, 32_846, 39_037, 46_396, 55_142, 65_536, 77_890, 92_572, 110_022, 130_762, 155_410, 184_706,
    219_523, 260_904,
];
/// How much lower the headset's shared input plays at the same step, Q16: 6 dB, from -40.5 dB to 6 dB \[D: the same\].
const SHARED: u64 = 32_846;

/// What plays where.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Paths {
    /// The loudspeaker plays its input.
    pub loudspeaker: bool,
    /// Both sides of the headset play the one input they share.
    pub headset: bool,
    /// The headset's left and right play the pair.
    pub pair: bool,
}

/// The chip: the word it holds, and the word on its way in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Visit)]
pub struct Lm4855 {
    /// The word last latched.
    #[state]
    word: u8,
    /// ENB as last seen.
    #[state]
    enable: bool,
    /// CLK as last seen.
    #[state]
    clock: bool,
    /// The bits sampled since ENB rose.
    #[state]
    shift: u8,
    /// How many of them.
    #[state]
    bits: u8,
}

impl Lm4855 {
    /// The model's fidelity: the port, the paths and the volume's steps.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "lm4855",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The chip at power-on with its lines as they stand.
    #[must_use]
    pub const fn new(enable: bool, clock: bool) -> Lm4855 {
        Lm4855 {
            word: 0,
            enable,
            clock,
            shift: 0,
            bits: 0,
        }
    }

    /// ENB, CLK and DATA stand as given: an edge of CLK samples `data`, an edge of ENB opens or ends a word.
    pub const fn lines(&mut self, enable: bool, clock: bool, data: bool) {
        if enable && !self.enable {
            (self.shift, self.bits) = (0, 0);
        }
        if enable && clock && !self.clock && self.bits < BITS {
            self.shift |= (data as u8) << self.bits;
            self.bits += 1;
        }
        if !enable && self.enable && self.bits == BITS {
            self.word = self.shift;
        }
        (self.enable, self.clock) = (enable, clock);
    }

    /// A word of `bits` bits from a serial port whose frame signal is on ENB, as the port sends them: the last in bit 0
    /// of `data`.
    pub const fn framed(&mut self, data: u32, bits: u8) {
        self.lines(true, false, false);
        let mut k = bits;
        while k != 0 {
            k -= 1;
            let bit = data >> k & 1 != 0;
            self.lines(true, false, bit);
            self.lines(true, true, bit);
        }
        self.lines(true, false, false);
        self.lines(false, false, false);
    }

    /// What plays where, by the word it holds.
    #[must_use]
    pub const fn paths(&self) -> Paths {
        let mode = self.word & 7;
        Paths {
            loudspeaker: mode & 1 != 0,
            headset: mode & 2 != 0,
            pair: mode & 4 != 0,
        }
    }

    /// The volume's step, 0 (the quietest) to 31, each 1.5 dB.
    #[must_use]
    pub const fn step(&self) -> u8 {
        self.word >> 3
    }

    /// The gain of the headset's pair at the volume's step, Q16.
    #[must_use]
    pub fn pair_q16(&self) -> u32 {
        STEPS[usize::from(self.step())]
    }

    /// The gain of the input the headset's sides share at the volume's step, Q16.
    #[must_use]
    pub fn headset_q16(&self) -> u32 {
        ((u64::from(self.pair_q16()) * SHARED) >> 16) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends the low `bits` bits of `word`, the least significant first.
    fn send(chip: &mut Lm4855, word: u16, bits: u32) {
        chip.lines(true, false, false);
        for k in 0..bits {
            let data = word >> k & 1 != 0;
            chip.lines(true, false, data);
            chip.lines(true, true, data);
        }
        chip.lines(true, false, false);
        chip.lines(false, false, false);
    }

    /// Eight bits make a word, the least significant first: the mode in the low three, the step above them.
    #[test]
    fn a_word_of_eight_bits_sets_the_paths_and_the_step() {
        let mut c = Lm4855::new(false, false);
        assert_eq!((c.paths(), c.step()), (Paths::default(), 0), "all off at power-on");
        let paths = |loudspeaker, headset, pair| Paths {
            loudspeaker,
            headset,
            pair,
        };
        let modes = [
            paths(false, false, false),
            paths(true, false, false),
            paths(false, true, false),
            paths(true, true, false),
            paths(false, false, true),
            paths(true, false, true),
            paths(false, true, true),
            paths(true, true, true),
        ];
        for (mode, want) in (0u16..).zip(modes) {
            send(&mut c, 21 << 3 | mode, 8);
            assert_eq!((c.paths(), c.step()), (want, 21), "mode {mode}");
        }
    }

    /// A serial port sends the highest bit first, so the program turns its word round.
    #[test]
    fn a_framed_word_is_taken_as_the_lines_bring_it() {
        let mut c = Lm4855::new(false, false);
        c.framed(u32::from((23u8 << 3 | 5).reverse_bits()), 8);
        let paths = c.paths();
        assert_eq!((paths.loudspeaker, paths.headset, paths.pair), (true, false, true));
        assert_eq!((c.step(), c.pair_q16(), c.headset_q16()), (23, 1 << 16, 32_846));
        c.framed(0, 7);
        assert_eq!(c.step(), 23, "seven bits are no word");
        c.framed(0xFF, 8);
        assert_eq!((c.pair_q16(), c.headset_q16()), (260_904, 130_762), "12 dB and 6 dB");
        c.framed(0, 8);
        assert_eq!((c.pair_q16(), c.headset_q16()), (1_234, 618), "-34.5 dB and -40.5 dB");
    }

    /// A word cut short is dropped, clocks past the eighth and clocks with ENB low count for nothing, and a word takes
    /// effect when ENB falls.
    #[test]
    fn only_a_whole_word_is_taken_and_at_its_end() {
        let mut c = Lm4855::new(false, false);
        send(&mut c, 16 << 3 | 4, 8);
        let held = (c.paths(), c.step());
        send(&mut c, 0xFF, 7);
        assert_eq!((c.paths(), c.step()), held, "seven bits");
        send(&mut c, 0x3FF, 0);
        assert_eq!((c.paths(), c.step()), held, "none");
        for clock in [true, false].repeat(8) {
            c.lines(false, clock, true);
        }
        assert_eq!((c.paths(), c.step()), held, "ENB low");
        send(&mut c, 0b11_0001_1010, 10);
        assert_eq!((c.paths().headset, c.step()), (true, 3), "the first eight of ten");
        c.lines(true, false, true);
        for clock in [true, false].repeat(8) {
            c.lines(true, clock, true);
        }
        assert_eq!(c.step(), 3, "not before ENB falls");
        c.lines(false, false, true);
        assert_eq!(c.step(), 31);
    }
}
