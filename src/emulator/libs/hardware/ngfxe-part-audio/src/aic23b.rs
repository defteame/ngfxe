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
//! No sound passes it yet: its converters and its serial audio port are not modelled
//! (`docs/reference/known-limitations.md`).

use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::{Effects, Fidelity, Leaf, Rung, leaf};
use ngfxe_emu_state::Visit;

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
}

impl Aic23b {
    /// The model's fidelity: its registers.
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
