// SPDX-License-Identifier: MPL-2.0

//! An identified accessory on the Pop-Port's accessory line (ACI): a car kit, a loopset, a music stand and their kin,
//! which name themselves to the phone by a class, a type and a version. The phone is the line's master through the
//! UPP's engine (`ngfxe_ip_upp::pup::accline`). This is the accessory's side: its line's level, its answers and the
//! writes it takes.
//!
//! The line (the power chip's ADC channel 5, which the firmware judges only as above or below `0x27F` \[C:fw\]) follows
//! the accessory's supply (the Pop-Port's `VOUT`, which the phone switches) as the firmware's three checks require
//! \[D\]:
//! - low while unpowered and through the phone's first read after it switches the supply on (about 48 ms \[C:run\]);
//! - high at its second read (about 68 ms) until the engine's first measurement: high there starts identification, low
//!   makes it a plain headset \[C:fw\];
//! - low again after the measurement: a later check takes the line high as the accessory gone \[C:fw\].
//!
//! The rise comes [`RISE_MS`] after the supply, between the two reads. Why the line does this physically is \[U\]. The
//! node maps the levels to the ADC's readings ([`Line`]).
//!
//! Its answers \[C:fw: the server's checks; C:run: accepted on the six release builds\]:
//! - A measurement answers [`MEASURED`]. The phone sorts it into a class by its own table.
//! - A command word names a register in bits 6–2; bit 0 set makes it a write, whose value is the next word. A read is
//!   answered by the register's byte at the next receive. Bit 1 is set in the reads of registers 8–10 and clear in the
//!   identity's (registers 0–7) \[C:run\]; its meaning is \[U\] and the model ignores it.
//! - Registers 0–7 hold the identity frame: `0x81`, the length 2, the identity word (class << 10, type << 5, version)
//!   high byte first, a check byte (the complement of the XOR of the four before it), then zeros \[S\]. It is the
//!   3100's format, and the 6220's server checks the same.
//! - Register 10 holds the inputs, the byte the firmware's table masks into phone events (a car kit's ignition): what
//!   the node gives them at rest ([`Identified::rest_at`]), or low while one is held ([`Identified::pull_low`]).
//! - After identification the phone writes register 9 the table's mask byte for the identity, register 8 `0x83`, and
//!   register 10 its outputs (`0x85`, `0x84`, `0x04` seen) \[C:run\]. The writes are kept and read back where a read
//!   asks \[S\]. Register 10's writes are the accessory's outputs ([`Identified::outputs`]; which bit mutes a car
//!   radio is \[U\]).
//!
//! No challenge or authentication is on the path: the phone measures, reads the eight registers, writes three and reads
//! the inputs \[C:run\].
//!
//! An accessory can be plugged in and pulled out while the phone runs ([`Identified::plug`], [`Identified::pull`]).
//! With nothing on it the line gives the board's nothing-plugged reading ([`Line::High`]). One put in unpowered holds
//! the line low, as one fitted when the phone is made, and the phone's own checks identify it as at power-on. What is
//! on the line (an identity, or nothing) is state, part of the node's `accline` section with the engine's.

use ngfxe_emu_state::Visit;

/// What a measurement of the accessory gives \[S\]: class 1 of the firmware's table on the six builds \[C:run\]. A
/// real product's value is \[U\].
pub const MEASURED: u16 = 0x12;

/// The line's rise after the supply comes on, in milliseconds \[S\]: between the phone's reads at about 48 ms and
/// 68 ms \[C:run\].
pub const RISE_MS: u64 = 58;

/// The line's reading while the accessory holds it low \[S\]: about 0.9 V on the ADC's 2.78 V scale, below the
/// firmware's `0x27F` and not the ~0 V of a non-identified accessory (RH-20's troubleshooting chapter).
pub const LINE_LOW: u16 = 0x0152;

/// The register the inputs are read at, and the outputs written to.
pub const REG_IO: u8 = 10;

/// The registers the frame occupies.
pub const FRAME_REGS: usize = 8;

/// The line's level, as the accessory makes it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Line {
    /// Held low: [`LINE_LOW`].
    Low,
    /// Released high: the reading the board gives with nothing plugged in.
    High,
}

/// The identity word of a class, a type and a version: `class << 10 | ty << 5 | version`.
#[must_use]
pub const fn word(class: u8, ty: u8, version: u8) -> u16 {
    ((class as u16) << 10) | (((ty & 0x1F) as u16) << 5) | (version & 0x1F) as u16
}

/// The identity frame registers 0–7 hold.
#[must_use]
pub const fn frame(word: u16) -> [u8; FRAME_REGS] {
    let (hi, lo) = ((word >> 8) as u8, word as u8);
    [0x81, 0x02, hi, lo, !(0x81 ^ 0x02 ^ hi ^ lo), 0, 0, 0]
}

/// The accessory, and its state visit (part of the node's `accline` section).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Visit)]
pub struct Identified {
    /// On the line: an accessory plugged in.
    #[state]
    present: bool,
    /// Its identity word ([`word`]; 0 with nothing plugged in).
    #[state]
    word: u16,
    /// Its supply is on.
    #[state]
    powered: bool,
    /// The tick it came on.
    #[state]
    powered_at: u64,
    /// The engine has measured it since.
    #[state]
    measured: bool,
    /// The next word is a write's value.
    #[state]
    value_next: bool,
    /// A read waits for the next receive.
    #[state]
    read_due: bool,
    /// The register the last command named.
    #[state]
    reg: u8,
    /// The registers as written (0–7 answer the frame, 10 the inputs).
    #[state]
    regs: [u8; 32],
    /// The inputs: register 10 as read.
    #[state]
    inputs: u8,
    /// The supply switched on, a count.
    #[state]
    n_power_ups: u64,
    /// Measurements answered.
    #[state]
    n_measures: u64,
    /// Registers read.
    #[state]
    n_reads: u64,
    /// Registers written.
    #[state]
    n_writes: u64,
    /// Accessories plugged in while the phone runs.
    #[state]
    n_plugs: u64,
    /// Accessories pulled out while the phone runs.
    #[state]
    n_pulls: u64,
    /// The rise's delay in the node's ticks ([`RISE_MS`]).
    #[skip(wiring)]
    rise: u64,
    /// The inputs of an accessory put in, with nothing done to it ([`Identified::rest_at`]).
    #[skip(wiring)]
    rest: u8,
}

impl Identified {
    /// The accessory of `class`, `ty` and `version`, on a node counting `ticks_per_second`; unpowered.
    #[must_use]
    pub fn new(class: u8, ty: u8, version: u8, ticks_per_second: u64) -> Identified {
        Identified {
            present: true,
            word: word(class, ty, version),
            rise: RISE_MS * ticks_per_second / 1000,
            ..Identified::default()
        }
    }

    /// The line with nothing on it, on a node counting `ticks_per_second`: an accessory may be plugged in later.
    #[must_use]
    pub fn empty(ticks_per_second: u64) -> Identified {
        Identified {
            rise: RISE_MS * ticks_per_second / 1000,
            ..Identified::default()
        }
    }

    /// The inputs at rest: of the accessory in now, and of each put in later.
    pub const fn rest_at(&mut self, inputs: u8) {
        self.rest = inputs;
        if self.present {
            self.inputs = inputs;
        }
    }

    /// Its inputs `mask` driven low (`true`) or let go to their rest ([`Identified::rest_at`]). Returns whether they
    /// moved: never with nothing on the line.
    pub const fn pull_low(&mut self, mask: u8, low: bool) -> bool {
        let to = if low {
            self.inputs & !mask
        } else {
            (self.inputs & !mask) | (self.rest & mask)
        };
        let moved = self.present && to != self.inputs;
        if moved {
            self.inputs = to;
        }
        moved
    }

    /// The inputs: register 10 as the phone reads it.
    #[must_use]
    pub const fn inputs(&self) -> u8 {
        self.inputs
    }

    /// Its identity word; `None`: nothing is on the line.
    #[must_use]
    pub const fn identity(&self) -> Option<u16> {
        if self.present { Some(self.word) } else { None }
    }

    /// Puts the accessory of identity `word` on the line at the node's tick `now`: a fresh contact, its registers and
    /// inputs cleared, not yet measured. With the supply on, it starts as if the supply had just come on \[S\].
    pub const fn plug(&mut self, word: u16, now: u64) {
        self.present = true;
        self.word = word;
        self.regs = [0; 32];
        self.inputs = self.rest;
        self.measured = false;
        self.value_next = false;
        self.read_due = false;
        if self.powered {
            self.powered_at = now;
        }
        self.n_plugs = self.n_plugs.wrapping_add(1);
    }

    /// Pulls the accessory out: the line is released and nothing answers.
    pub const fn pull(&mut self) {
        self.present = false;
        self.measured = false;
        self.value_next = false;
        self.read_due = false;
        self.n_pulls = self.n_pulls.wrapping_add(1);
    }

    /// Whether its supply is on.
    #[must_use]
    pub const fn powered(&self) -> bool {
        self.powered
    }

    /// The supply switched on (`true`) or off at the node's tick `now`; the same level again changes nothing.
    pub const fn supply(&mut self, on: bool, now: u64) {
        if on == self.powered {
            return;
        }
        self.powered = on;
        self.measured = false;
        self.value_next = false;
        self.read_due = false;
        if on {
            self.powered_at = now;
            self.n_power_ups = self.n_power_ups.wrapping_add(1);
        }
    }

    /// The line's level at the node's tick `now`.
    #[must_use]
    pub const fn line(&self, now: u64) -> Line {
        if !self.present {
            return Line::High;
        }
        if self.powered && !self.measured && now >= self.powered_at.saturating_add(self.rise) {
            Line::High
        } else {
            Line::Low
        }
    }

    /// The outputs: what the phone last wrote register 10.
    #[must_use]
    pub const fn outputs(&self) -> u8 {
        self.regs[REG_IO as usize]
    }

    /// Register `reg` as a read answers it.
    const fn reg_byte(&self, reg: u8) -> u8 {
        let r = reg as usize;
        if r < FRAME_REGS {
            frame(self.word)[r]
        } else if reg == REG_IO {
            self.inputs
        } else {
            self.regs[r & 31]
        }
    }

    /// The engine measures it: [`MEASURED`] while powered (the line goes low), nothing unpowered.
    pub const fn measure(&mut self) -> Option<u16> {
        if !self.powered || !self.present {
            return None;
        }
        self.measured = true;
        self.n_measures = self.n_measures.wrapping_add(1);
        Some(MEASURED)
    }

    /// A word the engine sent it: a command, or a write's value. Unpowered, nothing hears it.
    pub const fn word_in(&mut self, w: u16) {
        if !self.powered || !self.present {
            return;
        }
        if self.value_next {
            self.value_next = false;
            self.regs[(self.reg & 31) as usize] = w as u8;
            self.n_writes = self.n_writes.wrapping_add(1);
            return;
        }
        self.reg = ((w >> 2) & 0x1F) as u8;
        if w & 1 != 0 {
            self.value_next = true;
            self.read_due = false;
        } else {
            self.read_due = true;
        }
    }

    /// Its answer at a receive: the byte of the register a read named, once; nothing else, nor unpowered.
    pub const fn answer(&mut self) -> Option<u8> {
        if !self.powered || !self.present || !self.read_due {
            return None;
        }
        self.read_due = false;
        self.n_reads = self.n_reads.wrapping_add(1);
        Some(self.reg_byte(self.reg))
    }

    /// The report: its identity, its supply, the engine's work with it, its inputs and outputs.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write) -> core::fmt::Result {
        if self.n_plugs != 0 || self.n_pulls != 0 {
            writeln!(
                f,
                "accline   plugged in {} time(s), pulled out {} time(s) while the phone ran",
                self.n_plugs, self.n_pulls
            )?;
        }
        if !self.present {
            return writeln!(
                f,
                "accline   accessory none: powered={} power-ups={}",
                u8::from(self.powered),
                self.n_power_ups
            );
        }
        writeln!(
            f,
            "accline   accessory {}.{} v{}: powered={} power-ups={} measured={} registers read={} written={} \
             inputs=0x{:02X} outputs=0x{:02X}",
            self.word >> 10,
            (self.word >> 5) & 0x1F,
            self.word & 0x1F,
            u8::from(self.powered),
            self.n_power_ups,
            self.n_measures,
            self.n_reads,
            self.n_writes,
            self.inputs,
            self.outputs()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame of the car kit, 2.1 version 1: `0x81 0x02 0x08 0x21`, its check the complement of their XOR.
    #[test]
    fn the_frame_is_the_word_and_its_check() {
        assert_eq!(word(2, 1, 1), 0x0821);
        assert_eq!(frame(0x0821), [0x81, 0x02, 0x08, 0x21, 0x55, 0, 0, 0]);
        let f = frame(word(1, 2, 1));
        assert_eq!(f[0] ^ f[1] ^ f[2] ^ f[3] ^ f[4], 0xFF);
    }

    /// The line: low unpowered and until the rise; high until measured; low after, and again once the supply has gone.
    #[test]
    fn the_line_follows_the_supply_and_the_measurement() {
        let hz = 26_000_000;
        let rise = RISE_MS * hz / 1000;
        let mut a = Identified::new(2, 1, 1, hz);
        assert_eq!(a.line(5_000_000), Line::Low);
        assert_eq!(a.measure(), None);
        a.supply(true, 1_000);
        assert_eq!(a.line(1_000 + rise - 1), Line::Low);
        assert_eq!(a.line(1_000 + rise), Line::High);
        assert_eq!(a.measure(), Some(MEASURED));
        assert_eq!(a.line(1_000 + rise + 1), Line::Low);
        a.supply(false, 9_000_000);
        a.supply(true, 10_000_000);
        assert_eq!(a.line(10_000_000 + rise), Line::High);
    }

    /// The inputs at rest are the accessory's that is in and each later one's, 0 until they are given.
    #[test]
    fn the_inputs_rest_where_they_are_told_for_each_accessory_put_in() {
        let read = |a: &mut Identified| {
            a.supply(true, 0);
            a.word_in(0x2A);
            a.answer()
        };
        let mut a = Identified::new(1, 1, 1, 26_000_000);
        assert_eq!(read(&mut a), Some(0));
        a.rest_at(0x01);
        assert_eq!(read(&mut a), Some(0x01));
        a.inputs = 0;
        a.pull();
        a.plug(word(1, 2, 1), 0);
        assert_eq!(read(&mut a), Some(0x01));
    }

    /// The identity's eight reads, the three writes and the inputs' read, as the 6220's server makes them.
    #[test]
    fn the_phone_reads_the_frame_writes_three_and_reads_the_inputs() {
        let mut a = Identified::new(2, 1, 1, 26_000_000);
        a.supply(true, 0);
        let mut got = alloc::vec::Vec::new();
        for r in 0..8u16 {
            a.word_in(r << 2);
            got.push(a.answer().unwrap());
        }
        assert_eq!(got, frame(0x0821));
        assert_eq!(a.answer(), None, "one answer a read");
        for (cmd, v) in [(0x2B, 0x85), (0x27, 0x8F), (0x23, 0x83)] {
            a.word_in(cmd);
            assert_eq!(a.answer(), None, "a write is not answered");
            a.word_in(v);
        }
        assert_eq!(a.outputs(), 0x85);
        a.inputs = 0x40;
        a.word_in(0x2A);
        assert_eq!(a.answer(), Some(0x40));
        a.word_in(0x26);
        assert_eq!(a.answer(), Some(0x8F), "a written register reads back");
        assert_eq!((a.n_reads, a.n_writes), (10, 3));
    }

    /// Plugged in and pulled out: nothing on the line reads high and answers nothing; put in unpowered it holds the
    /// line low, as at power-on; put in under the supply it rises after the contact; pulled, high again.
    #[test]
    fn an_accessory_plugged_in_and_pulled_out_moves_the_line() {
        let hz = 26_000_000;
        let rise = RISE_MS * hz / 1000;
        let mut a = Identified::empty(hz);
        assert_eq!((a.identity(), a.line(0)), (None, Line::High));
        a.supply(true, 100);
        assert_eq!(a.measure(), None, "nothing to measure");
        a.word_in(0);
        assert_eq!(a.answer(), None);
        a.plug(word(2, 1, 1), 5_000);
        assert_eq!(a.identity(), Some(0x0821));
        assert_eq!(a.line(5_000 + rise - 1), Line::Low, "the contact under the supply");
        assert_eq!(a.line(5_000 + rise), Line::High);
        assert_eq!(a.measure(), Some(MEASURED));
        a.pull();
        assert_eq!((a.identity(), a.line(9_000_000)), (None, Line::High));
        a.supply(false, 9_000_000);
        a.plug(word(1, 2, 1), 10_000_000);
        assert_eq!(a.line(20_000_000), Line::Low, "unpowered, it holds the line low");
        assert_eq!((a.n_plugs, a.n_pulls), (2, 1));
    }
}
