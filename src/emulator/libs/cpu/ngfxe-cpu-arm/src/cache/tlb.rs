// SPDX-License-Identifier: MPL-2.0

//! A TLB for the time its walks cost alone: which translations it holds, never what they say. The MMU's own
//! ([`PageMmu`](crate::mmu::PageMmu)) keeps every entry it walked until it is told to drop it, and answers from that.

use alloc::boxed::Box;

use ngfxe_emu_core::Visitor;

/// The entries.
const ENTRIES: usize = 64;
/// The pages [`Tlb::near`] tells apart.
const NEAR: usize = 256;
/// A small page's size less one.
const SMALL: u32 = 0xFFF;

/// The TI925T's, one of its two: 64 entries, a walk's put in the place the victim counter names, which counts through
/// them all; an invalidation of every entry sets it back to the first \[C:doc: SPRU671 §6.2.4 and §7.1, the counter's
/// mode after a reset\]. The lockdown is not modelled.
#[derive(Clone, Debug)]
pub(super) struct Tlb {
    /// Each entry's first modified virtual address and its size less one, 0 for none.
    entries: [[u32; 2]; ENTRIES],
    /// The entry the next walk takes.
    victim: u8,
    /// The 4 KiB last found held among those of the same low number: their number and one, 0 for none. Not state.
    near: Box<[u32; NEAR]>,
}

impl PartialEq for Tlb {
    fn eq(&self, other: &Self) -> bool {
        (self.entries, self.victim) == (other.entries, other.victim)
    }
}

impl Eq for Tlb {}

impl Default for Tlb {
    fn default() -> Self {
        Self {
            entries: [[0; 2]; ENTRIES],
            victim: 0,
            near: super::boxed(0),
        }
    }
}

/// Whether entry `e` covers `mva`.
#[inline(always)]
const fn covers(e: [u32; 2], mva: u32) -> bool {
    e[1] != 0 && (mva ^ e[0]) & !e[1] == 0
}

impl Tlb {
    /// Whether an entry covers `mva`.
    #[inline(always)]
    pub(super) fn holds(&mut self, mva: u32) -> bool {
        self.near[(mva >> 12) as usize % NEAR] == (mva >> 12) + 1 || self.finds(mva)
    }

    #[inline(never)]
    fn finds(&mut self, mva: u32) -> bool {
        let Some(e) = self.entries.iter().find(|e| covers(**e, mva)) else {
            return false;
        };
        if e[1] >= SMALL {
            self.near[(mva >> 12) as usize % NEAR] = (mva >> 12) + 1;
        }
        true
    }

    /// Takes the entry a walk found for `mva`, of `mask` and one bytes, in the place of the one it answers.
    pub(super) fn take(&mut self, mva: u32, mask: u32) -> [u32; 2] {
        let at = usize::from(self.victim) % ENTRIES;
        self.victim = ((at + 1) % ENTRIES) as u8;
        let old = self.entries[at];
        self.forget(at);
        self.entries[at] = [mva & !mask, mask];
        old
    }

    /// Drops the entry that covers `mva`.
    pub(super) fn drop_entry(&mut self, mva: u32) {
        if let Some(at) = self.entries.iter().position(|e| covers(*e, mva)) {
            self.forget(at);
        }
    }

    /// Drops every entry.
    pub(super) fn drop_all(&mut self) {
        self.entries.fill([0; 2]);
        self.victim = 0;
        self.near.fill(0);
    }

    fn forget(&mut self, at: usize) {
        let e = core::mem::take(&mut self.entries[at]);
        // a small page has one place, a tiny one none
        let one = (e[0] >> 12) as usize % NEAR;
        let places = match e[1] {
            0..SMALL => 0..0,
            SMALL => one..one + 1,
            _ => 0..NEAR,
        };
        for n in &mut self.near[places] {
            if *n != 0 && covers(e, (*n - 1) << 12) {
                *n = 0;
            }
        }
    }

    pub(super) fn visit(&mut self, v: &mut dyn Visitor, entries: &'static str, victim: &'static str) {
        for e in &mut self.entries {
            v.field(entries);
            v.u32s(e);
        }
        v.field(victim);
        v.u8(&mut self.victim);
        if v.ok() && v.loading() {
            self.victim %= ENTRIES as u8;
            self.near.fill(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_s_entry_takes_the_place_of_the_oldest() {
        let mut t = Tlb::default();
        for page in 0..64 {
            assert!(!t.holds(page << 12));
            t.take(page << 12, SMALL);
        }
        // used or not, the first one goes
        assert!((0..64).all(|page| t.holds(page << 12 | 0xFFC)));
        t.take(64 << 12, SMALL);
        assert!(!t.holds(0) && t.holds(64 << 12) && t.holds(1 << 12));
        t.take(0, SMALL);
        assert!(!t.holds(1 << 12) && t.holds(0));
        // one dropped leaves the counter
        t.drop_entry(5 << 12);
        assert!(!t.holds(5 << 12));
        t.take(5 << 12, SMALL);
        assert!(!t.holds(2 << 12) && t.holds(3 << 12));
    }

    #[test]
    fn an_entry_covers_what_its_page_or_section_does() {
        let mut t = Tlb::default();
        t.take(0x1234_5678, 0xF_FFFF);
        t.take(0x0040_0400, 0x3FF);
        assert!(t.holds(0x1230_0000) && t.holds(0x123F_FFFC) && !t.holds(0x1240_0000));
        assert!(t.holds(0x0040_07FC) && !t.holds(0x0040_0000) && !t.holds(0x0040_0800));
        t.drop_entry(0x1231_0000);
        assert!(!t.holds(0x1230_0000) && !t.holds(0x123F_FFFC));
        t.take(0, SMALL);
        t.drop_all();
        assert!(!t.holds(0) && !t.holds(0x0040_0400));
    }

    #[test]
    fn a_dropped_entry_leaves_none_of_its_places() {
        let mut t = Tlb::default();
        // a large page's sixteen, a small page's one among those of the same low number, and one beside it
        t.take(0x0051_0000, 0xFFFF);
        t.take(0x0062_3000, SMALL);
        t.take(0x0062_4000, SMALL);
        let large = |k: u32| 0x0051_0000 + (k << 12);
        assert!((0..16).all(|k| t.holds(large(k))));
        assert!(t.holds(0x0062_3000) && t.holds(0x0062_4000));
        t.drop_entry(large(7));
        assert!(!(0..16).any(|k| t.holds(large(k))));
        assert_eq!(t.near.iter().filter(|n| **n != 0).count(), 2);
        // another page took the small one's place: that one stays
        t.take(0x0072_3000, SMALL);
        assert!(t.holds(0x0072_3000));
        t.drop_entry(0x0062_3000);
        assert!(t.holds(0x0072_3000) && !t.holds(0x0062_3000) && t.holds(0x0062_4000));
    }
}
