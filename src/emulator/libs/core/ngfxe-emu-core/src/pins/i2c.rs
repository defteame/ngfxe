// SPDX-License-Identifier: MPL-2.0

//! The I²C bus with one target and one master, the master working SCL and SDA by hand (see [`crate::pins`]).
//!
//! Both lines are open-drain on pull-ups: each is low while the master or the target pulls it, else high. SDA falling
//! with SCL high starts a transfer (or starts one again inside it), rising with SCL high stops it. After a start the
//! first byte is a 7-bit address and the direction; the target acknowledges its own ([`I2cTarget::addressed`]). Then
//! bytes go most significant bit first, each with an acknowledge bit from its receiver: the master's to the target
//! ([`I2cTarget::written`]), or the target's to the master ([`I2cTarget::read`]), the next one as long as the master
//! acknowledges.
//!
//! **The decoder** ([`I2c`]) is told the master's two lines whenever it may have moved one ([`I2c::sense`]): `true` a
//! line released, `false` pulled low. A bit is sampled on SCL's rise and the target changes SDA after its fall. The
//! target never holds SCL. [`I2c::sda`] is the level the line stands at, which the node drives into the block's pin.
//! Its state is the section [`SECTION`].

use crate::effects::Effects;
use crate::visit::{Visit, Visitor};

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The decoder's section leaf; the node composes the name (`tiku.i2c`).
pub const SECTION: crate::Leaf = crate::leaf!("i2c", STATE_VERSION);

/// What an I²C part implements.
pub trait I2cTarget {
    /// A start and an address byte: whether the part acknowledges `address` (seven bits) for a read or a write.
    fn addressed(&mut self, address: u8, read: bool, fx: &mut Effects) -> bool;
    /// A byte written to it; whether it acknowledges.
    fn written(&mut self, byte: u8, fx: &mut Effects) -> bool;
    /// The next byte it gives the master.
    fn read(&mut self) -> u8;
}

/// The master's lines: `true` a line released, `false` pulled low.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Lines {
    /// SCL.
    pub scl: bool,
    /// SDA.
    pub sda: bool,
}

/// No transfer, or one for another part.
const IDLE: u8 = 0;
/// A byte from the master.
const IN: u8 = 1;
/// The acknowledge bit after it, the target's.
const ACK: u8 = 2;
/// A byte to the master.
const OUT: u8 = 3;
/// The acknowledge bit after it, the master's.
const MASTER_ACK: u8 = 4;

/// The decoder.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct I2c {
    /// SCL's level.
    scl: bool,
    /// SDA's level.
    sda: bool,
    /// The target pulls SDA.
    pull: bool,
    /// The transfer's phase.
    phase: u8,
    /// Bits of the byte in flight.
    bits: u8,
    /// The byte in flight.
    byte: u8,
    /// The byte in flight is the address.
    address: bool,
    /// The transfer reads from the target.
    reading: bool,
    /// The last acknowledge bit, the target's or the master's.
    acked: bool,
    /// Transfers the target acknowledged.
    pub n_transfers: u64,
    /// Addresses it did not.
    pub n_unanswered: u64,
}

impl Default for I2c {
    fn default() -> Self {
        I2c::new()
    }
}

impl I2c {
    /// A bus at rest, both lines high.
    #[must_use]
    pub const fn new() -> I2c {
        I2c {
            scl: true,
            sda: true,
            pull: false,
            phase: IDLE,
            bits: 0,
            byte: 0,
            address: false,
            reading: false,
            acked: false,
            n_transfers: 0,
            n_unanswered: 0,
        }
    }

    /// SDA's level: low while either side pulls it.
    #[must_use]
    pub const fn sda(&self) -> bool {
        self.sda
    }

    /// The target lost its supply or went into reset: it leaves the bus, whatever was in flight.
    pub const fn release(&mut self) {
        self.phase = IDLE;
        self.pull = false;
    }

    /// The master leaves its lines at `m`. Where both moved since the last call SCL is taken first \[S: the firmware
    /// moves one a write\].
    pub fn sense<T: I2cTarget + ?Sized>(&mut self, m: Lines, target: &mut T, fx: &mut Effects) {
        if m.scl != self.scl {
            self.scl = m.scl;
            if m.scl {
                self.rise();
            } else {
                self.fall(target, fx);
            }
        }
        let sda = m.sda && !self.pull;
        if sda != self.sda {
            self.sda = sda;
            // the target moves SDA on SCL's fall only: SDA moving while SCL is high is the master's start or stop
            if self.scl {
                self.pull = false;
                self.bits = 0;
                self.byte = 0;
                self.phase = if sda { IDLE } else { IN };
                self.address = !sda;
            }
        }
    }

    /// SCL's rise: a bit sampled.
    fn rise(&mut self) {
        match self.phase {
            IN => {
                self.byte = (self.byte << 1) | u8::from(self.sda);
                self.bits += 1;
            }
            MASTER_ACK => self.acked = !self.sda,
            _ => {}
        }
    }

    /// SCL's fall: the end of a bit; at a byte's or an acknowledge's end, the next phase.
    fn fall<T: I2cTarget + ?Sized>(&mut self, target: &mut T, fx: &mut Effects) {
        match self.phase {
            IN if self.bits == 8 => {
                self.acked = if self.address {
                    self.reading = self.byte & 1 != 0;
                    let yes = target.addressed(self.byte >> 1, self.reading, fx);
                    if yes {
                        self.n_transfers = self.n_transfers.wrapping_add(1);
                    } else {
                        self.n_unanswered = self.n_unanswered.wrapping_add(1);
                    }
                    yes
                } else {
                    target.written(self.byte, fx)
                };
                self.address = false;
                self.pull = self.acked;
                self.phase = ACK;
            }
            ACK if !self.acked => self.release(),
            ACK if self.reading => self.next_out(target),
            ACK => {
                self.pull = false;
                self.bits = 0;
                self.byte = 0;
                self.phase = IN;
            }
            OUT => {
                self.bits += 1;
                if self.bits == 8 {
                    self.pull = false;
                    self.phase = MASTER_ACK;
                } else {
                    self.pull = (self.byte << self.bits) & 0x80 == 0;
                }
            }
            MASTER_ACK if self.acked => self.next_out(target),
            MASTER_ACK => self.release(),
            _ => {}
        }
    }

    /// The target's next byte, its first bit on SDA.
    fn next_out<T: I2cTarget + ?Sized>(&mut self, target: &mut T) {
        self.byte = target.read();
        self.bits = 0;
        self.pull = self.byte & 0x80 == 0;
        self.phase = OUT;
    }
}

impl Visit for I2c {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for (name, b) in [
            ("i->scl", &mut self.scl),
            ("i->sda", &mut self.sda),
            ("i->pull", &mut self.pull),
            ("i->address", &mut self.address),
            ("i->reading", &mut self.reading),
            ("i->acked", &mut self.acked),
        ] {
            v.field(name);
            v.bool(b);
        }
        for (name, b) in [
            ("i->phase", &mut self.phase),
            ("i->bits", &mut self.bits),
            ("i->byte", &mut self.byte),
        ] {
            v.field(name);
            v.u8(b);
        }
        for (name, n) in [
            ("i->n_transfers", &mut self.n_transfers),
            ("i->n_unanswered", &mut self.n_unanswered),
        ] {
            v.field(name);
            v.u64(n);
        }
        if v.loading() && v.ok() && (self.phase > MASTER_ACK || self.bits > 8) {
            v.fail(
                crate::ResultCode::ErrFormat,
                alloc::string::String::from("an I2C transfer in no phase the decoder has"),
            );
        }
    }
}
