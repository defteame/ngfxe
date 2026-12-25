// SPDX-License-Identifier: MPL-2.0

//! What a second node ([`crate::ahead`]) makes, as words: for a ring two threads share ([`crate::link`]) and for a line
//! between two workers of a page.

use alloc::vec::Vec;

use crate::ahead::{Kind, Rec};

/// Words an item takes.
pub const WORDS: usize = 6;

const FRONT: u64 = 7;
const EPOCH: u64 = 8;

/// What goes along the second node's way to the machine's, in its order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A record.
    Rec(Rec),
    /// Every step below it is done, whether the core halted there, the time the work since is worth
    /// ([`crate::gain::Meter`]), and the time it took.
    Front(u64, bool, u64, u64),
    /// What follows is after this many starts and set-backs.
    Epoch(u64),
}

/// `r` in three words of 64 bits.
#[must_use]
pub fn pack(r: &Rec) -> [u64; 3] {
    let kind = match r.kind {
        Kind::Lines => 0,
        Kind::PortRead => 1,
        Kind::PortWrite => 2,
        Kind::Read => 3,
        Kind::Write => 4,
        Kind::Home => 5,
        Kind::Heard => 6,
    };
    [
        r.step,
        r.value,
        u64::from(r.pc & 0xFF_FFFF)
            | u64::from(r.at & 0xFF_FFFF) << 24
            | kind << 48
            | u64::from(r.after) << 52
            | u64::from(r.quiet) << 53,
    ]
}

/// The record of three words ([`pack`]).
#[must_use]
pub const fn unpack([step, value, w]: [u64; 3]) -> Rec {
    Rec {
        step,
        value,
        pc: (w & 0xFF_FFFF) as u32,
        at: (w >> 24 & 0xFF_FFFF) as u32,
        kind: match w >> 48 & 15 {
            0 => Kind::Lines,
            1 => Kind::PortRead,
            2 => Kind::PortWrite,
            3 => Kind::Read,
            4 => Kind::Write,
            5 => Kind::Home,
            _ => Kind::Heard,
        },
        after: w >> 52 & 1 != 0,
        quiet: w >> 53 & 1 != 0,
    }
}

impl Item {
    /// Appends it to `out`.
    pub fn put(&self, out: &mut Vec<u32>) {
        let w = match self {
            Item::Rec(r) => pack(r),
            Item::Front(step, halted, worth, took) => [
                *step,
                u64::from(*halted) | worth << 1,
                FRONT << 48 | (*took).min((1 << 48) - 1),
            ],
            Item::Epoch(n) => [*n, 0, EPOCH << 48],
        };
        for w in w {
            out.extend([w as u32, (w >> 32) as u32]);
        }
    }

    /// The item of [`WORDS`] words.
    #[must_use]
    pub fn of(w: &[u32]) -> Item {
        let w = [0, 2, 4].map(|k: usize| u64::from(w[k]) | u64::from(w[k + 1]) << 32);
        match w[2] >> 48 & 15 {
            FRONT => Item::Front(w[0], w[1] & 1 != 0, w[1] >> 1, w[2] & ((1 << 48) - 1)),
            EPOCH => Item::Epoch(w[0]),
            _ => Item::Rec(unpack(w)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_comes_back_as_it_went() {
        let mut items = alloc::vec![Item::Front(1 << 40, true, 77, 1_000), Item::Epoch(3)];
        for kind in [
            Kind::Lines,
            Kind::PortRead,
            Kind::PortWrite,
            Kind::Read,
            Kind::Write,
            Kind::Home,
            Kind::Heard,
        ] {
            for (after, quiet) in [(false, true), (true, false)] {
                items.push(Item::Rec(Rec {
                    step: (1 << 46) + 5,
                    pc: 0xFF_8001,
                    kind,
                    after,
                    quiet,
                    at: 0x5F_FFFE,
                    value: u64::MAX - 2,
                }));
            }
        }
        let mut words = Vec::new();
        for i in &items {
            i.put(&mut words);
        }
        let back: Vec<Item> = words.chunks_exact(WORDS).map(Item::of).collect();
        assert_eq!(back, items);
    }
}
