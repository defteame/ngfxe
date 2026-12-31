// SPDX-License-Identifier: MPL-2.0

//! **The frame** a block runs with, beside the register file and the memory: the engine's [`Head`] (the budget, the
//! entry, the six counters, the links' generation and the chain's record, the step's edge, the ages), which the
//! executors' code, their runs and the dispatcher all read and write; then the guest's part
//! ([`crate::guest::Guest::Part`]: the C55x's instruction-cache mirror, the internal RAM's attributes, the step
//! crossing's clock).
//!
//! `#[repr(C)]`, the head at offset 0: an executor's code reaches the fields at their offsets ([`Head`]'s, or
//! [`part_offset`] plus a guest table's own). The head's first lines hold what a run sets and reads back, ahead of the
//! guest's tables, so a run's end does not miss the cache on them.

use alloc::boxed::Box;
use core::sync::atomic::{Ordering, compiler_fence};

/// The counters' indices ([`Head::counters`], [`crate::guest::Guest::COUNTERS`]: counts of what the guest's
/// interpreter would have done, which the dispatcher hands back). The engine reads the first three itself: the steps
/// (the C55x's bundles, the ARM's instructions), the instructions, the cycles. Counters 3–5 are the guest's (the C55x's
/// internal RAM reads and writes and instruction cache hits, `ngfxe_xlat_c55x::frame`; the ARM's view reads and writes
/// and Thumb instructions, `ngfxe_xlat_arm::guest`).
pub const STEPS: usize = 0;
/// The instructions retired (the ages a link's check reads count them, [`Head::age`]).
pub const INSTR: usize = 1;
/// The cycles they cost.
pub const CYCLES: usize = 2;
/// How many counters ([`Head::counters`]).
pub const NCTR: usize = 6;

/// The frame's head: 128 bytes, two cache lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Head {
    /// The limit of the budget's counter, in steps or cycles ([`crate::ir::Func::unit`]); set by the dispatcher before
    /// each entry.
    pub budget: u64,
    /// Where the block is entered: 0 its start, `n` its `n`-th resume point ([`crate::ir::Func::resumes`]; set by the
    /// dispatcher before each entry).
    pub entry: u64,
    /// The counters ([`STEPS`], [`INSTR`], [`CYCLES`], then the guest's three): what the run did.
    pub counters: [u64; NCTR],
    /// The links' generation (set by the dispatcher): a link ([`crate::exec::Link`]) is followed only if set at this
    /// generation ([`crate::blocks`]' invalidation).
    pub link_gen: u64,
    /// The last link followed in this run ([`crate::exec::Link::token`] plus one; 0: none, so the entered block is the
    /// one that left); zeroed by the dispatcher before each run.
    pub link: u64,
    /// The links blocks' code followed in this run (zeroed by the dispatcher before each run).
    pub hops: u64,
    /// The step's edge (set by the dispatcher before each run): the budget's counter value below which a block with
    /// I/O may be entered at its start ([`crate::exec::Link::edge_need`]).
    pub edge: u64,
    /// The run's ages ([`crate::guest::Guest::AGES`]): each `min(ages[i] + n, 255)` after the run's `n`
    /// instructions ([`Head::age`]). The dispatcher sets the bases from the register file before each run and writes
    /// the ages back after it (the C55x's tripwires: BRC0's, BRC1's, MPNMC's).
    pub ages: [i64; 3],
    /// The block a link led to last (zeroed before each run): its variant as the link names it
    /// ([`crate::exec::Link::target`]), the block that left, entered at [`Head::entry`]; or 0 for the block the
    /// dispatcher entered (no live variant's reference is 0, [`crate::blocks::next_generation`]).
    pub last: u64,
}

const _: () = assert!(size_of::<Head>() == 128);
// what a run sets and reads back in the frame's first lines, the block that left in the second
const _: () = assert!(core::mem::offset_of!(Head, last) < 128);

impl Head {
    /// Counter `i` ([`Head::counters`]; past the last, the last).
    #[must_use]
    #[inline(always)]
    pub const fn counter(&self, i: usize) -> u64 {
        self.counters[last_at(i)]
    }

    /// Counter `i`, mutably.
    #[inline(always)]
    pub const fn counter_mut(&mut self, i: usize) -> &mut u64 {
        &mut self.counters[last_at(i)]
    }

    /// Counter `i`'s byte offset in the head, for a guest's field table.
    #[must_use]
    pub const fn counter_offset(i: usize) -> usize {
        core::mem::offset_of!(Head, counters) + size_of::<u64>() * i
    }

    /// Slot `i` of the seven a guest's field table lists in a row (each guest at its own indices): 0 the budget,
    /// 1–6 the counters ([`Head::counter`]'s 0–5).
    #[must_use]
    #[inline(always)]
    pub const fn slot(&self, i: usize) -> u64 {
        if i == 0 { self.budget } else { self.counter(i - 1) }
    }

    /// Slot `i` ([`Head::slot`]), mutably.
    #[inline(always)]
    pub const fn slot_mut(&mut self, i: usize) -> &mut u64 {
        if i == 0 {
            &mut self.budget
        } else {
            self.counter_mut(i - 1)
        }
    }

    /// A run's start (the dispatcher's): sets the budget, the step's edge and the entry, and zeroes what a run reads
    /// back.
    #[inline(always)]
    pub const fn start_run(&mut self, budget: u64, edge: u64, entry: u64) {
        self.budget = budget;
        self.entry = entry;
        self.counters = [0; NCTR];
        self.link = 0;
        self.hops = 0;
        self.edge = edge;
        self.last = 0;
    }

    /// A hop's entry (a link followed, or the run loop's lookup): adds `delta` to the counters, sets `entry`, `link`
    /// and `last`, and counts a hop.
    ///
    /// Counter by counter ([`compiler_fence`], no instruction of its own): the blocks' code has just written each by
    /// itself, and two read as one would wait for both writes to reach the cache.
    #[inline(always)]
    pub fn enter_hop(&mut self, delta: [i64; NCTR], entry: u64, link: u64, last: u64) {
        for (i, d) in delta.iter().enumerate() {
            let c = self.counter_mut(i);
            *c = c.wrapping_add(*d as u64);
            compiler_fence(Ordering::SeqCst);
        }
        self.entry = entry;
        self.link = link;
        self.last = last;
        self.hops += 1;
    }

    /// Age `k` as the run has made it ([`Head::ages`]): its base plus the run's instructions `n`, held to 0–255;
    /// `n` is the frame's instruction counter plus `extra`, the instructions not yet counted (a link exit's
    /// straight-line part, what a resume point's entry owed).
    #[must_use]
    #[inline(always)]
    pub fn age(&self, k: usize, extra: u64) -> i64 {
        let n = self.counters[INSTR].wrapping_add(extra) as i64;
        self.ages[k].wrapping_add(n).clamp(0, 255)
    }
}

/// A counter's index as [`Head::counter`] takes it: past the last, the last.
#[inline(always)]
const fn last_at(i: usize) -> usize {
    if i < NCTR { i } else { NCTR - 1 }
}

/// The frame: the engine's head, then the guest's part.
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Frame<X> {
    /// The engine's part.
    pub head: Head,
    /// The guest's part ([`crate::guest::Guest::Part`]).
    pub guest: X,
}

impl<X: Default> Frame<X> {
    /// A boxed frame: the head zeroed, the guest part its default.
    #[must_use]
    pub fn new() -> Box<Frame<X>> {
        Box::new(Frame {
            head: Head::default(),
            guest: X::default(),
        })
    }
}

/// The byte offset of the guest part in a [`Frame<X>`]: the head's size rounded up to the part's alignment
/// (`#[repr(C)]`'s rule), as `core::mem::offset_of!(Frame<X>, guest)` gives it.
#[must_use]
pub const fn part_offset<X>() -> usize {
    size_of::<Head>().next_multiple_of(align_of::<X>())
}

#[cfg(test)]
mod tests {
    use super::{Frame, Head, part_offset};

    #[repr(C, align(64))]
    #[derive(Default)]
    struct Wide([u8; 3]);

    /// The guest part lies where `#[repr(C)]` puts it, whatever its alignment.
    #[test]
    fn the_part_follows_the_head() {
        assert_eq!(part_offset::<u8>(), core::mem::offset_of!(Frame<u8>, guest));
        assert_eq!(part_offset::<u64>(), core::mem::offset_of!(Frame<u64>, guest));
        assert_eq!(part_offset::<Wide>(), core::mem::offset_of!(Frame<Wide>, guest));
        assert_eq!(core::mem::offset_of!(Frame<Wide>, head), 0);
        let f = Frame::<Wide>::new();
        assert_eq!(f.head, Head::default());
    }

    /// A run's start sets the budget, the edge and the entry and zeroes what a run reads back (the links' generation
    /// and the ages' bases kept); a hop adds its counts and names where it went; an age is its base plus the run's
    /// instructions, held to 0–255.
    #[test]
    fn the_head_rules() {
        let mut h = Head {
            counters: [5, 0, 0, 0, 0, 6],
            link: 2,
            hops: 3,
            last: 9,
            link_gen: 4,
            ages: [250, -10, 7],
            ..Head::default()
        };
        h.start_run(100, 40, 2);
        let start = Head {
            budget: 100,
            edge: 40,
            entry: 2,
            link_gen: 4,
            ages: [250, -10, 7],
            ..Head::default()
        };
        assert_eq!(h, start);
        h.enter_hop([1, 2, 3, 4, 5, -1], 3, 7, 11);
        assert_eq!(
            (0..6).map(|i| h.counter(i)).collect::<alloc::vec::Vec<_>>(),
            [1, 2, 3, 4, 5, u64::MAX]
        );
        assert_eq!((h.entry, h.link, h.last, h.hops), (3, 7, 11, 1));
        assert_eq!(
            (0..7).map(|i| h.slot(i)).collect::<alloc::vec::Vec<_>>(),
            [100, 1, 2, 3, 4, 5, u64::MAX]
        );
        *h.slot_mut(0) = 8;
        *h.slot_mut(6) = 9;
        assert_eq!((h.budget, h.counters[5]), (8, 9));
        assert_eq!([h.age(0, 1), h.age(1, 1), h.age(2, 1)], [253, 0, 10]);
        assert_eq!([h.age(0, 10), h.age(1, 20)], [255, 12]);
    }
}
