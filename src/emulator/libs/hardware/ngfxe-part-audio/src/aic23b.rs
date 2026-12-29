// SPDX-License-Identifier: MPL-2.0

//! TI's TLV320AIC23B: a stereo codec, its registers written over I²C \[C:doc: TI's data manual SLWS106H\].
//!
//! It answers one address, for a write alone: a master that wants to read hears no acknowledge (§3.1.2). Two bytes make
//! a control word: a register's number in bits 15:9, its nine bits in 8:0. The word is taken with its second byte's
//! acknowledge, and a third byte is refused \[S: the manual draws a stop there\]. The registers are §3.1.3's, at their
//! defaults from power-on and after a 0 written to number 15. A word for a number that names none changes nothing. A
//! volume written with its top bit set goes to the other side too.
//!
//! The chip has no reset pin: a phone's processor that starts again finds it as it was.
//!
//! **Its serial audio port** is the bus's master ([`Aic23b::port`]): from its master clock it makes the bit clock and
//! the frames of either converter, by the rate register's tables (§3.3.2). A setting the tables don't have makes none
//! \[S\]. A frame's two words, the left one first, are the ones after its sync, as the DSP format has them (§3.3.1.4,
//! [`Aic23b::take_in`]); the other formats' pauses between the two are not modelled, nor the port as a slave.
//!
//! **What is heard**: the line outputs have the playing converter's sound as it is ([`Aic23b::lines`]) and, through the
//! bypass, the line inputs' at their volumes ([`Aic23b::bypass`], §3.2.1, §3.2.5); the headphone outputs have the same at
//! volumes of their own ([`Aic23b::phones`]). A path that is off, muted or without power is silent. Not modelled: the
//! microphone's input with its side tone, the recording converter, whose words are 0, the de-emphasis and the wait for
//! a zero crossing (`docs/reference/known-limitations.md`).

use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::{ClockDomain, Effects, Fidelity, Leaf, Rung, leaf};
use ngfxe_emu_state::Visit;

use crate::lm4855::STEPS;

/// The key a part's model names it by.
pub const MODEL_KEY: &str = "aic23b";
/// The `aic23b` section's version.
pub const STATE_VERSION: u32 = 1;
/// The chip's section.
pub const SECTION: Leaf = leaf!("aic23b", STATE_VERSION);

/// Its address with the CS pin low, and one more with it high (§3.1.2).
pub const ADDRESS: u8 = 0x1A;

/// Its registers' numbers.
pub mod reg {
    /// The left line input's volume.
    pub const LINE_LEFT: usize = 0;
    /// The right one's.
    pub const LINE_RIGHT: usize = 1;
    /// The left headphone's volume.
    pub const PHONE_LEFT: usize = 2;
    /// The right one's.
    pub const PHONE_RIGHT: usize = 3;
    /// The analogue paths.
    pub const ANALOG: usize = 4;
    /// The digital paths.
    pub const DIGITAL: usize = 5;
    /// What is powered down.
    pub const POWER_DOWN: usize = 6;
    /// The serial audio port's format.
    pub const FORMAT: usize = 7;
    /// The sample rate.
    pub const RATE: usize = 8;
    /// The serial audio port's switch.
    pub const ACTIVE: usize = 9;
    /// The reset: a 0 written puts every register at its default.
    pub const RESET: usize = 15;
}

/// How many registers it keeps.
pub const REGS: usize = 10;
/// Their defaults.
pub const DEFAULTS: [u16; REGS] = [0x097, 0x097, 0x0F9, 0x0F9, 0x00A, 0x008, 0x007, 0x001, 0x020, 0x000];

/// The analogue paths' bit that puts the playing converter on the outputs ...
const DAC: u16 = 1 << 4;
/// ... and the one that puts the line inputs there.
const BYPASS: u16 = 1 << 3;
/// The digital paths' that mutes it.
const DACM: u16 = 1 << 3;
/// What is powered down: the chip ...
const OFF: u16 = 1 << 7;
/// ... its clock ...
const CLK_OFF: u16 = 1 << 6;
/// ... its outputs ...
const OUT_OFF: u16 = 1 << 4;
/// ... the playing converter ...
const DAC_OFF: u16 = 1 << 3;
/// ... and the line inputs.
const LINE_OFF: u16 = 1 << 0;
/// A line input's bit that mutes it.
const LINE_MUTE: u16 = 1 << 7;
/// The format's bit that makes the chip the port's master.
const MASTER: u16 = 1 << 6;
/// The one that gives the left word to the right side and the right one to the left.
const SWAP: u16 = 1 << 5;
/// The rate's: the chip runs from half its master clock ...
const HALVED: u16 = 1 << 6;
/// ... its `BOSR` ...
const BOSR: u16 = 1 << 1;
/// ... and the USB mode.
const USB: u16 = 1 << 0;

/// The headphones' volumes, Q16: 6 dB, and each 1 dB below the last. 20 on it is a tenth.
const VOLUMES: [u32; 20] = [
    130_762, 116_541, 103_868, 92_572, 82_505, 73_533, 65_536, 58_409, 52_057, 46_396, 41_350, 36_854, 32_846, 29_274,
    26_090, 23_253, 20_724, 18_471, 16_462, 14_672,
];

/// The full scale of its line inputs and outputs on a supply of 2.8 V, mV rms: 1 V at 3.3 V \[C:doc: §2.2\], and in
/// proportion to the supply \[S\].
pub const FULL_SCALE_MV: u32 = 848;

/// The clocks the serial audio port gives out.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct PortClocks {
    /// The bit clock.
    pub bit: ClockDomain,
    /// The playing converter's frames.
    pub dac: ClockDomain,
    /// The recording one's.
    pub adc: ClockDomain,
}

/// The master clocks a frame of the recording and of the playing converter takes, by the rate register \[C:doc:
/// §3.3.2.1, §3.3.2.2\]; `None` for a setting the tables don't have.
const fn frame_clocks(rate: u16) -> Option<[u64; 2]> {
    let (usb, bosr, upper) = (rate & USB != 0, rate & BOSR != 0, rate & 1 << 5 != 0);
    if usb && bosr != upper {
        return None;
    }
    let full = match (usb, bosr) {
        (true, false) => 250,
        (true, true) => 272,
        (false, false) => 256,
        (false, true) => 384,
    };
    // 8 kHz of the 48 kHz family, 8.021 of the other
    let slow = if upper { full * 11 / 2 } else { full * 6 };
    match rate >> 2 & 7 {
        0 => Some([full, full]),
        1 => Some([full, slow]),
        2 => Some([slow, full]),
        3 => Some([slow, slow]),
        6 if !upper => Some([full * 3 / 2, full * 3 / 2]),
        7 => Some([full / 2, full / 2]),
        _ => None,
    }
}

/// A volume's bit that gives it to the other side too.
const BOTH: u16 = 1 << 8;
/// A line input's mute and volume.
const LINE: u16 = 0x09F;
/// A headphone's volume.
const PHONE: u16 = 0x07F;

/// The chip.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Visit)]
pub struct Aic23b {
    /// Its address: the board's.
    #[skip(wiring)]
    address: u8,
    /// The registers.
    #[state]
    regs: [u16; REGS],
    /// The word's first byte.
    #[state]
    first: u8,
    /// The bytes of the write under way.
    #[state]
    bytes: u8,
    /// The words taken.
    #[state]
    pub n_words: u64,
    /// The port's bits of the frame under way ...
    #[state]
    shift: u64,
    /// ... and how many; past the frame's last word, [`WHOLE`].
    #[state]
    came: u8,
    /// The frames played.
    #[state]
    pub n_frames: u64,
}

/// The frame under way has both its words.
const WHOLE: u8 = 0xFF;

impl Aic23b {
    /// The model's fidelity: its registers, its port as the master, and what it plays.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "aic23b",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The chip at power-on, at `address`.
    #[must_use]
    pub const fn new(address: u8) -> Aic23b {
        Aic23b {
            address,
            regs: DEFAULTS,
            first: 0,
            bytes: 0,
            n_words: 0,
            shift: 0,
            came: WHOLE,
            n_frames: 0,
        }
    }

    /// Its supply came: every register at its default, nothing under way.
    pub const fn power_on(&mut self) {
        *self = Aic23b::new(self.address);
    }

    /// Register `n` ([`reg`]), `None` for a number it does not keep.
    #[must_use]
    pub fn register(&self, n: usize) -> Option<u16> {
        self.regs.get(n).copied()
    }

    const fn reg(&self, n: usize) -> u16 {
        self.regs[n]
    }

    /// The clocks the serial audio port gives out while `mclk` runs at the master clock's pin: none while it is
    /// inactive, a slave, or without power or clock.
    #[must_use]
    pub fn port(&self, mclk: Option<ClockDomain>) -> Option<PortClocks> {
        let rate = self.reg(reg::RATE);
        if self.reg(reg::ACTIVE) & 1 == 0
            || self.reg(reg::FORMAT) & MASTER == 0
            || self.reg(reg::POWER_DOWN) & (OFF | CLK_OFF) != 0
        {
            return None;
        }
        let [adc, dac] = frame_clocks(rate)?;
        let (num, den) = mclk?.ratio();
        let num = if rate & HALVED != 0 { 2 * num } else { num };
        let of = |clocks: u64| ClockDomain::new(num * clocks, den);
        // in the USB mode, and at the two highest rates, a bit takes one master clock, else four
        let bit = if rate & USB != 0 || rate >> 2 & 7 == 7 { 1 } else { 4 };
        Some(PortClocks {
            bit: of(bit)?,
            dac: of(dac)?,
            adc: of(adc)?,
        })
    }

    /// The next `bits` bits at the port's input, `data` with the last in bit 0, `first` after a frame's sync: the
    /// frame, left and right, once both its words are there, each cut to its upper 16 bits.
    pub fn take_in(&mut self, data: u32, bits: u8, first: bool) -> Option<[i16; 2]> {
        if first {
            (self.shift, self.came) = (0, 0);
        } else if self.came == WHOLE {
            return None;
        }
        self.shift = self.shift << bits | u64::from(data);
        self.came += bits;
        let word = [16, 20, 24, 32][usize::from(self.reg(reg::FORMAT) >> 2 & 3)];
        let over = self.came.checked_sub(2 * word)?;
        self.came = WHOLE;
        self.n_frames = self.n_frames.wrapping_add(1);
        let both = self.shift >> over;
        let upper = |v: u64| (v >> (word - 16)) as u16 as i16;
        let (left, right) = (upper(both >> word), upper(both));
        Some(if self.reg(reg::FORMAT) & SWAP != 0 {
            [right, left]
        } else {
            [left, right]
        })
    }

    /// Whether the playing converter is on the outputs.
    #[must_use]
    pub const fn plays(&self) -> bool {
        self.reg(reg::ANALOG) & DAC != 0
            && self.reg(reg::DIGITAL) & DACM == 0
            && self.reg(reg::POWER_DOWN) & (OFF | OUT_OFF | DAC_OFF) == 0
    }

    /// The left and right line output for the converter's `frame`.
    #[must_use]
    pub const fn lines(&self, frame: [i16; 2]) -> [i16; 2] {
        if self.plays() { frame } else { [0; 2] }
    }

    /// What the line inputs' `inputs`, left and right, add at the line outputs: each side at its own volume, from 12 dB
    /// at 0x1F down by 1.5 dB a step, while the bypass is on.
    #[must_use]
    pub fn bypass(&self, inputs: [i16; 2]) -> [i16; 2] {
        if self.reg(reg::ANALOG) & BYPASS == 0 || self.reg(reg::POWER_DOWN) & (OFF | OUT_OFF | LINE_OFF) != 0 {
            return [0; 2];
        }
        let at = |x: i16, n| match self.reg(n) {
            v if v & LINE_MUTE != 0 => 0,
            v => scaled(x, STEPS[usize::from(v & 0x1F)]),
        };
        [at(inputs[0], reg::LINE_LEFT), at(inputs[1], reg::LINE_RIGHT)]
    }

    /// A headphone output's volume, Q16: 0 where it mutes.
    fn volume(&self, n: usize) -> u32 {
        // 0x7F is 6 dB, 0x30 and everything below it silence
        let below = usize::from(PHONE - (self.reg(n) & PHONE));
        if below >= 79 {
            return 0;
        }
        VOLUMES[below % 20] / 10u32.pow((below / 20) as u32)
    }

    /// The left and right headphone output while `lines` stands at the line outputs, by their volumes.
    #[must_use]
    pub fn phones(&self, lines: [i16; 2]) -> [i16; 2] {
        let at = |x, n| scaled(x, self.volume(n));
        [at(lines[0], reg::PHONE_LEFT), at(lines[1], reg::PHONE_RIGHT)]
    }

    /// A control word.
    fn take(&mut self, word: u16) {
        self.n_words = self.n_words.wrapping_add(1);
        let (n, bits) = (usize::from(word >> 9), word & 0x1FF);
        if n == reg::RESET && bits == 0 {
            self.regs = DEFAULTS;
        }
        let Some(kept) = self.regs.get_mut(n) else { return };
        *kept = bits;
        if bits & BOTH == 0 {
            return;
        }
        let (other, shared) = match n {
            reg::LINE_LEFT | reg::LINE_RIGHT => (n ^ 1, LINE),
            reg::PHONE_LEFT | reg::PHONE_RIGHT => (n ^ 1, PHONE),
            _ => return,
        };
        self.regs[other] = self.regs[other] & !shared | bits & shared;
    }
}

/// `x` at the volume `q16`, no more than the full scale.
fn scaled(x: i16, q16: u32) -> i16 {
    let v = i64::from(x) * i64::from(q16) + (1 << 15);
    (v >> 16).clamp(i16::MIN.into(), i16::MAX.into()) as i16
}

impl I2cTarget for Aic23b {
    fn addressed(&mut self, address: u8, read: bool, _: &mut Effects) -> bool {
        self.bytes = 0;
        address == self.address && !read
    }

    fn written(&mut self, byte: u8, _: &mut Effects) -> bool {
        match self.bytes {
            0 => self.first = byte,
            1 => self.take(u16::from_be_bytes([self.first, byte])),
            _ => return false,
        }
        self.bytes += 1;
        true
    }

    /// Never asked: it acknowledges no read. The line is high.
    fn read(&mut self) -> u8 {
        0xFF
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::FaultPolicy;

    use super::*;

    /// Writes `bytes` to `address`: the acknowledges, the address's first.
    fn send(chip: &mut Aic23b, address: u8, bytes: &[u8]) -> (bool, alloc::vec::Vec<bool>) {
        let mut fx = Effects::new(FaultPolicy::Zero);
        let there = chip.addressed(address, false, &mut fx);
        let taken = bytes.iter().filter(|_| there).map(|b| chip.written(*b, &mut fx));
        (there, taken.collect())
    }

    /// A register's number and its nine bits, as the bus carries them.
    fn word(n: usize, bits: u16) -> [u8; 2] {
        ((n as u16) << 9 | bits).to_be_bytes()
    }

    /// Two bytes set a register, each acknowledged; a third is refused.
    #[test]
    fn a_word_of_two_bytes_sets_a_register() {
        let mut c = Aic23b::new(ADDRESS);
        assert_eq!(
            send(&mut c, ADDRESS, &word(reg::RATE, 0x1A3)),
            (true, [true, true].into())
        );
        assert_eq!(c.register(reg::RATE), Some(0x1A3), "the ninth bit too");
        let [high, low] = word(reg::ACTIVE, 1);
        assert_eq!(send(&mut c, ADDRESS, &[high, low, 0]).1, [true, true, false]);
        assert_eq!(c.register(reg::ACTIVE), Some(1));
        assert_eq!(send(&mut c, ADDRESS, &[word(reg::ACTIVE, 0)[0]]).1, [true]);
        assert_eq!(
            (c.register(reg::ACTIVE), c.n_words),
            (Some(1), 2),
            "half a word is none"
        );
    }

    /// It answers its own address and no read.
    #[test]
    fn it_answers_a_write_to_its_own_address_alone() {
        let mut c = Aic23b::new(ADDRESS);
        assert!(!send(&mut c, ADDRESS + 1, &[]).0);
        assert!(!c.addressed(ADDRESS, true, &mut Effects::new(FaultPolicy::Zero)));
        assert!(
            send(&mut Aic23b::new(ADDRESS + 1), ADDRESS + 1, &[]).0,
            "the CS pin high"
        );
    }

    /// The manual's defaults come back with a 0 to register 15 alone, and at power-on.
    #[test]
    fn the_reset_register_brings_the_defaults_back() {
        let mut c = Aic23b::new(ADDRESS);
        for n in 0..REGS {
            send(&mut c, ADDRESS, &word(n, 0x055));
        }
        for (n, bits) in [(reg::RESET, 1), (10, 0), (127, 0)] {
            send(&mut c, ADDRESS, &word(n, bits));
            assert_eq!(c.regs, [0x055; REGS], "{bits} to {n}");
        }
        send(&mut c, ADDRESS, &word(reg::RESET, 0));
        assert_eq!(c.regs, DEFAULTS);
        assert_eq!(c.register(reg::RESET), None);
        send(&mut c, ADDRESS, &word(reg::ACTIVE, 1));
        c.power_on();
        assert_eq!(c, Aic23b::new(ADDRESS));
    }

    /// A chip with the registers `set`, the others at their defaults.
    fn with(set: &[(usize, u16)]) -> Aic23b {
        let mut c = Aic23b::new(ADDRESS);
        for &(n, bits) in set {
            send(&mut c, ADDRESS, &word(n, bits));
        }
        c
    }

    /// The master of a port at the rate register's `rate`: the master clocks a bit and a frame of either converter
    /// take, the recording one's last.
    fn clocks(rate: u16) -> Option<[u64; 3]> {
        let c = with(&[
            (reg::POWER_DOWN, 0),
            (reg::FORMAT, 0x43),
            (reg::RATE, rate),
            (reg::ACTIVE, 1),
        ]);
        let p = c.port(ClockDomain::new(1, 1))?;
        Some([p.bit, p.dac, p.adc].map(|c| c.ratio().0))
    }

    /// The manual's two tables of rates, each setting's `SR3` to `BOSR` and the clocks at its master clock.
    #[test]
    fn the_rates_are_the_manuals() {
        // the USB mode at 12 MHz
        for (bits, dac, adc) in [
            (0b0_1110, 125, 125),
            (0b1_1111, 136, 136),
            (0b0_0000, 250, 250),
            (0b1_0001, 272, 272),
            (0b0_1100, 375, 375),
            (0b1_0111, 1496, 1496),
            (0b0_0110, 1500, 1500),
            (0b0_0010, 1500, 250),
            (0b1_0011, 1496, 272),
            (0b0_0100, 250, 1500),
            (0b1_0101, 272, 1496),
        ] {
            assert_eq!(clocks(bits << 1 | 1), Some([1, dac, adc]), "{bits:05b}");
            assert_eq!(
                clocks(HALVED | bits << 1 | 1),
                Some([2, 2 * dac, 2 * adc]),
                "{bits:05b}"
            );
        }
        // the normal mode at 12.288 and 11.2896 MHz, and at 18.432 and 16.9344 MHz
        for (bits, bit, dac, adc) in [
            (0b0_1110, 1, 128, 128),
            (0b0_0000, 4, 256, 256),
            (0b0_1100, 4, 384, 384),
            (0b0_0110, 4, 1536, 1536),
            (0b0_0010, 4, 1536, 256),
            (0b0_0100, 4, 256, 1536),
            (0b1_1110, 1, 128, 128),
            (0b1_0110, 4, 1408, 1408),
            (0b0_0001, 4, 384, 384),
            (0b0_1101, 4, 576, 576),
            (0b0_0111, 4, 2304, 2304),
            (0b1_0111, 4, 2112, 2112),
        ] {
            assert_eq!(clocks(bits << 1), Some([bit, dac, adc]), "{bits:05b}");
        }
        for bits in [0b0_0001, 0b1_0000, 0b0_1000, 0b1_1101] {
            assert_eq!(clocks(bits << 1 | 1), None, "{bits:05b}: no table has it");
        }
    }

    /// The port gives clocks as the master alone, while it is active and has a clock and power.
    #[test]
    fn the_port_is_the_master_while_it_is_active() {
        let on = [
            (reg::POWER_DOWN, 0),
            (reg::FORMAT, 0x43),
            (reg::RATE, 1),
            (reg::ACTIVE, 1),
        ];
        let mclk = ClockDomain::new(195, 1);
        assert!(with(&on).port(mclk).is_some());
        assert_eq!(with(&on).port(None), None, "no master clock");
        for (n, bits) in [
            (reg::ACTIVE, 0),
            (reg::FORMAT, 0x03),
            (reg::POWER_DOWN, OFF),
            (reg::POWER_DOWN, CLK_OFF),
        ] {
            let mut c = with(&on);
            send(&mut c, ADDRESS, &word(n, bits));
            assert_eq!(c.port(mclk), None, "{bits:03X} to {n}");
        }
    }

    /// The left word comes first, in one piece or in two, whatever its length; bits past the second are nobody's.
    #[test]
    fn a_frame_is_two_words_the_left_one_first() {
        let mut c = with(&[(reg::FORMAT, 0x43)]);
        assert_eq!(c.take_in(0x1234, 16, false), None, "no frame began");
        assert_eq!(c.take_in(0x1234_8765, 32, true), Some([0x1234, 0x8765u16 as i16]));
        assert_eq!(c.take_in(0x5555, 16, false), None, "past its second word");
        assert_eq!(c.take_in(0x1111, 16, true), None);
        assert_eq!(c.take_in(0x2222, 16, true), None, "a sync starts it again");
        assert_eq!(c.take_in(0x3333, 16, false), Some([0x2222, 0x3333]));
        send(&mut c, ADDRESS, &word(reg::FORMAT, 0x43 | SWAP));
        assert_eq!(c.take_in(0x1234_0001, 32, true), Some([1, 0x1234]));
        for (iwl, bits) in [(1, 20), (2, 24), (3, 32)] {
            send(&mut c, ADDRESS, &word(reg::FORMAT, 0x43 | iwl << 2));
            assert_eq!(c.take_in(0x4321 << (bits - 16) | 5, bits, true), None);
            assert_eq!(c.take_in(0x0765 << (bits - 16), bits, false), Some([0x4321, 0x0765]));
        }
        assert_eq!(c.n_frames, 6);
    }

    /// The headphone outputs' volumes are 1 dB apart from 6 dB down to the mute at 0x30; the line outputs have none.
    #[test]
    fn a_volume_is_the_headphones_alone() {
        let on = [(reg::POWER_DOWN, 0), (reg::ANALOG, 0x12), (reg::DIGITAL, 0)];
        let level = |v: u16| {
            let mut c = with(&on);
            send(&mut c, ADDRESS, &word(reg::PHONE_LEFT, v));
            assert_eq!(c.lines([10_000, -10_000]), [10_000, -10_000]);
            let [left, right] = c.phones(c.lines([10_000, -10_000]));
            assert_eq!(right, -10_000, "0 dB, its default");
            left
        };
        assert_eq!(
            [0x79, 0x7F, 0x65, 0x51, 0x31, 0x30, 0x00].map(level),
            [10_000, 19_953, 1_000, 100, 2, 0, 0]
        );
        let mut c = with(&on);
        assert_eq!(c.phones([i16::MIN, i16::MAX]), [i16::MIN, i16::MAX]);
        send(&mut c, ADDRESS, &word(reg::PHONE_LEFT, 0x1FF));
        assert_eq!(
            c.phones([20_000, -20_000]),
            [i16::MAX, i16::MIN],
            "no more than the full scale"
        );
    }

    /// Nothing is heard of a converter that is off the outputs, muted, or without power.
    #[test]
    fn a_path_that_is_off_is_silent() {
        let on = [(reg::POWER_DOWN, 0), (reg::ANALOG, 0x12), (reg::DIGITAL, 0)];
        assert!(with(&on).plays() && !Aic23b::new(ADDRESS).plays());
        for (n, bits) in [
            (reg::ANALOG, 0x02),
            (reg::DIGITAL, DACM),
            (reg::POWER_DOWN, OFF),
            (reg::POWER_DOWN, OUT_OFF),
            (reg::POWER_DOWN, DAC_OFF),
        ] {
            let mut c = with(&on);
            send(&mut c, ADDRESS, &word(n, bits));
            assert_eq!(
                (c.lines([9; 2]), c.phones(c.lines([9; 2]))),
                ([0; 2], [0; 2]),
                "{bits:03X} to {n}"
            );
        }
    }

    /// The bypass has the line inputs at the outputs, each side at its volume, the playing converter off or on.
    #[test]
    fn the_bypass_plays_the_line_inputs() {
        let on = [
            (reg::LINE_LEFT, 0x117),
            (reg::ANALOG, 0x10A),
            (reg::DIGITAL, 0),
            (reg::POWER_DOWN, 0x06E),
        ];
        let c = with(&on);
        assert_eq!(c.bypass([10_000, -5_000]), [10_000, -5_000], "0 dB on both sides");
        assert_eq!(c.lines([9; 2]), [0; 2], "the converter is off");
        let level = |v: u16| {
            let mut c = with(&on);
            send(&mut c, ADDRESS, &word(reg::LINE_RIGHT, v));
            let [left, right] = c.bypass([10_000, 10_000]);
            assert_eq!(left, 10_000, "the other side's stays");
            right
        };
        assert_eq!(
            [0x1F, 0x18, 0x17, 0x10, 0x00, 0x97].map(level),
            [32_767, 11_885, 10_000, 2_985, 188, 0],
            "12 dB, 1.5 dB, none, -10.5 dB, -34.5 dB, muted"
        );
        for (n, bits) in [
            (reg::ANALOG, 0x102),
            (reg::LINE_LEFT, 0x197),
            (reg::POWER_DOWN, 0x06F),
            (reg::POWER_DOWN, 0x07E),
            (reg::POWER_DOWN, 0x0EE),
        ] {
            let mut c = with(&on);
            send(&mut c, ADDRESS, &word(n, bits));
            assert_eq!(c.bypass([9_000; 2]), [0; 2], "{bits:03X} to {n}");
        }
    }

    /// A volume with the top bit set is the other side's too, and nothing else of it is.
    #[test]
    fn a_volume_can_go_to_both_sides() {
        let mut c = Aic23b::new(ADDRESS);
        send(&mut c, ADDRESS, &word(reg::LINE_LEFT, 0x11F));
        assert_eq!((c.regs[0], c.regs[1]), (0x11F, 0x01F), "unmuted, at the loudest");
        send(&mut c, ADDRESS, &word(reg::PHONE_RIGHT, 0x130));
        assert_eq!(
            (c.regs[3], c.regs[2]),
            (0x130, 0x0B0),
            "the left keeps its zero-cross bit"
        );
        send(&mut c, ADDRESS, &word(reg::PHONE_LEFT, 0x07F));
        assert_eq!((c.regs[2], c.regs[3]), (0x07F, 0x130), "one side alone");
    }
}
