// SPDX-License-Identifier: MPL-2.0

//! The bare harness's peripherals: per I/O port, a rule that changes what a read returns, the least model of a port a
//! firmware polls (a loop only a device can end). Rules are named and tagged with their evidence, and a bus takes them
//! as one table ([`crate::BareBus::with_peripherals`]); other ports stay log-and-latch. They are not the machine's
//! models: they let the bare harness run a firmware to its first idle, and each row says what the machine's model must
//! provide instead. A die's table lives in the test kit (`ngfxe-c55x-kit`'s `dct4`).

use ngfxe_c55x_deltas::Tag;

/// What a rule does to a read of its port; the latch still keeps what was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answer {
    /// A ready (or done) flag: bit `bit` reads 1 on every read, as if the unit finishes every transfer at once.
    Ready {
        /// The bit.
        bit: u8,
    },
    /// A PLL's lock flag: bit `bit` reads 0 on the first `settle` reads after a write of the register (the write
    /// restarts the lock) and 1 on every other read, including those before the first write (the PLL runs locked when
    /// the DSP starts).
    Lock {
        /// The bit.
        bit: u8,
        /// Reads that see the lock deasserted after a write.
        settle: u8,
    },
}

impl Answer {
    /// The value a read returns: the latch `v` with the rule applied. `since_write` counts the port's reads since its
    /// last write (`None` before the first write).
    #[must_use]
    pub const fn apply(self, v: u16, since_write: Option<u32>) -> u16 {
        match self {
            Answer::Ready { bit } => v | 1 << bit,
            Answer::Lock { bit, settle } => {
                let locked = match since_write {
                    Some(n) => n >= settle as u32,
                    None => true,
                };
                if locked { v | 1 << bit } else { v & !(1 << bit) }
            }
        }
    }
}

/// One port the bare harness answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PortRule {
    /// The DSP I/O word.
    pub port: u16,
    /// The block it falls in, on the MCU's side of the bus the DSP reaches it through.
    pub block: &'static str,
    /// Its byte offset in that block.
    pub offset: u32,
    /// The register there (its maker's name), with the alternative where the block's identity is open.
    pub register: &'static str,
    /// The rule.
    pub answer: Answer,
    /// Its tag.
    pub tag: Tag,
    /// The evidence: where the firmware polls, and why the rule reads as it does.
    pub evidence: &'static str,
    /// What the machine's model must provide in its place.
    pub machine: &'static str,
}

/// The rule for `port`, if the table has one.
#[must_use]
pub fn rule(rules: &[PortRule], port: u16) -> Option<(usize, &PortRule)> {
    rules.iter().enumerate().find(|(_, r)| r.port == port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_sets_its_bit_and_keeps_the_rest() {
        let a = Answer::Ready { bit: 12 };
        assert_eq!(a.apply(0x0305, None), 0x1305);
        assert_eq!(a.apply(0x1305, Some(7)), 0x1305);
    }

    #[test]
    fn lock_drops_for_the_settle_after_a_write() {
        let a = Answer::Lock { bit: 0, settle: 1 };
        assert_eq!(a.apply(0x4A50, None), 0x4A51, "locked before any write");
        assert_eq!(
            a.apply(0x4A51, Some(0)),
            0x4A50,
            "the first read after a write: unlocked"
        );
        assert_eq!(a.apply(0x4A50, Some(1)), 0x4A51, "then locked");
        let slow = Answer::Lock { bit: 0, settle: 3 };
        assert_eq!(
            (0..5)
                .map(|n| slow.apply(0, Some(n)) & 1)
                .collect::<alloc::vec::Vec<_>>(),
            [0, 0, 0, 1, 1]
        );
    }
}
