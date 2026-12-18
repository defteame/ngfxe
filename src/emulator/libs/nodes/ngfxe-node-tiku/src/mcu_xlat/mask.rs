// SPDX-License-Identifier: MPL-2.0

//! The TLB's entries that write into the SDRAM the DSPs' window shows, kept apart for the runs inside the MCU's lead
//! (`super::lead`): in such a run an entry of theirs writes nothing ([`TlbEntry::NONE`]), so its store leaves to the
//! interpreter, whose watch refuses it; in every other run it writes as filled.
//!
//! Lazily (the switch [`crate::levers::MCU_LEAD_LAZY_MASK`], on as built): the writes are masked as a lead run starts
//! where they are not masked already, and stay masked after it; they are put back only before a run outside the lead.
//! The leads' runs come a million a guest second in the camera's scenes, each a few instructions, and the window's
//! entries in hundreds there (its frames lie in the window): masked and put back around every run, they took a third of
//! the browser's worker. While masked, every change to the TLB keeps its meaning:
//!
//! | Change | While masked |
//! |---|---|
//! | a fill of a window entry ([`WindowMask::filled`]) | it writes nothing; its write is kept aside |
//! | a fill of another entry at a window entry's index | the index is no window entry's any more; it writes as filled |
//! | a fill refused (a device, a hole) | nothing: the entry there is the same, a window entry still where it was one |
//! | pages newly code (`super::run`'s retag, [`WindowMask::retag_kept`]) | a kept write into them is cleared, as a written one is |
//! | the TLB emptied ([`WindowMask::clear`]: a regime met, a flush, a carry) | every window entry forgotten |
//!
//! Off, each lead run masks as it starts and puts back as it ends, as before.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_arm::ti925t::guest::TLB_N;

use crate::mcu_xlat_setup::MaskStats;

/// The window's entries and their kept writes.
pub(super) struct WindowMask {
    /// Their indexes, in the order met.
    list: Vec<u16>,
    /// Per index: its place in `list` plus one; 0, no window entry.
    slot: Box<[u16]>,
    /// Per index: the write a window entry has while masked.
    kept: Box<[u64]>,
    /// Their writes masked now.
    masked: bool,
    /// The counts.
    pub(super) stats: MaskStats,
}

impl WindowMask {
    /// None, nothing masked.
    pub(super) fn new() -> WindowMask {
        WindowMask {
            list: Vec::new(),
            slot: vec![0u16; TLB_N].into_boxed_slice(),
            kept: vec![TlbEntry::NONE; TLB_N].into_boxed_slice(),
            masked: false,
            stats: MaskStats::default(),
        }
    }

    /// Whether the writes are masked now.
    pub(super) const fn masked(&self) -> bool {
        self.masked
    }

    /// The window entries, in the order met.
    pub(super) fn indexes(&self) -> impl Iterator<Item = usize> + '_ {
        self.list.iter().map(|&i| usize::from(i))
    }

    /// The entry at `i` just filled (`tlb[i]` as filled): a window entry (`window`) or not. While masked, a window
    /// entry's write is kept aside and it writes nothing.
    pub(super) fn filled(&mut self, tlb: &mut [TlbEntry], i: usize, window: bool) {
        let was = self.slot[i] != 0;
        if window && !was {
            self.list.push(i as u16);
            self.slot[i] = self.list.len() as u16;
        } else if !window && was {
            let p = usize::from(self.slot[i]) - 1;
            self.list.swap_remove(p);
            if let Some(&moved) = self.list.get(p) {
                self.slot[usize::from(moved)] = p as u16 + 1;
            }
            self.slot[i] = 0;
        }
        if window && self.masked {
            self.kept[i] = tlb[i].write;
            tlb[i].write = TlbEntry::NONE;
            self.stats.masked_fills += 1;
        }
    }

    /// The writes masked, where they are not: each window entry's kept aside, the entry writing nothing.
    pub(super) fn mask(&mut self, tlb: &mut [TlbEntry]) {
        if self.masked {
            return;
        }
        for &i in &self.list {
            let i = usize::from(i);
            self.kept[i] = tlb[i].write;
            tlb[i].write = TlbEntry::NONE;
        }
        self.masked = true;
        self.stats.masks += 1;
        self.stats.entries += self.list.len() as u64;
    }

    /// The writes put back, where they are masked.
    pub(super) fn unmask(&mut self, tlb: &mut [TlbEntry]) {
        if !self.masked {
            return;
        }
        for &i in &self.list {
            let i = usize::from(i);
            tlb[i].write = self.kept[i];
        }
        self.masked = false;
        self.stats.unmasks += 1;
    }

    /// While masked, each kept write `code` says goes into code (its write tag and its entry's addend) cleared, as the
    /// retag clears a written one: put back, it writes nothing.
    pub(super) fn retag_kept(&mut self, tlb: &[TlbEntry], mut code: impl FnMut(u64, u64) -> bool) {
        if !self.masked {
            return;
        }
        for &i in &self.list {
            let i = usize::from(i);
            if self.kept[i] != TlbEntry::NONE && code(self.kept[i], tlb[i].addend) {
                self.kept[i] = TlbEntry::NONE;
                self.stats.retagged += 1;
            }
        }
    }

    /// `tlb` as it would stand with no masking: each window entry's kept write in place while masked.
    pub(super) fn plain(&self, tlb: &[TlbEntry]) -> Vec<TlbEntry> {
        let mut v = tlb.to_vec();
        if self.masked {
            for &i in &self.list {
                v[usize::from(i)].write = self.kept[usize::from(i)];
            }
        }
        v
    }

    /// The TLB emptied: no window entry left (the masking as it was: a lead's runs go on masked, the next run outside
    /// it puts back nothing).
    pub(super) fn clear(&mut self) {
        for &i in &self.list {
            self.slot[usize::from(i)] = 0;
        }
        self.list.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A writable entry of page `p` (its tag `p << 12`) at addend `a`.
    fn entry(p: u64, a: u64) -> TlbEntry {
        TlbEntry {
            read: p << 12,
            write: p << 12,
            addend: a,
        }
    }

    /// The model: the TLB with no masking, the entries that write into the window by the rule (here: an addend of 1),
    /// and what a run sees: inside the lead, those writing nothing; outside it, every one as filled.
    struct Model {
        plain: Vec<TlbEntry>,
    }

    impl Model {
        fn new() -> Model {
            Model {
                plain: vec![TlbEntry::EMPTY; TLB_N],
            }
        }

        fn window(e: &TlbEntry) -> bool {
            e.write != TlbEntry::NONE && e.addend == 1
        }

        fn seen(&self, lead: bool) -> Vec<TlbEntry> {
            self.plain
                .iter()
                .map(|e| {
                    let mut e = *e;
                    if lead && Model::window(&e) {
                        e.write = TlbEntry::NONE;
                    }
                    e
                })
                .collect()
        }
    }

    /// A fill at `i` of `e` in both, the window bookkeeping told as `source::fill` tells it.
    fn fill(m: &mut Model, w: &mut WindowMask, tlb: &mut [TlbEntry], i: usize, e: TlbEntry) {
        m.plain[i] = e;
        tlb[i] = e;
        w.filled(tlb, i, Model::window(&e));
    }

    /// A run starting: inside the lead masked, outside it put back (lazily); the TLB the run sees the model's.
    fn run(m: &Model, w: &mut WindowMask, tlb: &mut [TlbEntry], lead: bool) {
        if lead {
            w.mask(tlb);
        } else {
            w.unmask(tlb);
        }
        assert_eq!(
            tlb,
            m.seen(lead).as_slice(),
            "a {} run's TLB",
            if lead { "lead" } else { "plain" }
        );
    }

    /// Each change while masked keeps its meaning: a window entry's fill writes nothing and is kept; a fill of another
    /// entry at a window entry's index is no window entry's; a refused fill leaves the window entry where it was;
    /// pages newly code clear a kept write as a written one; an empty TLB forgets them. Each run sees the model's TLB.
    #[test]
    fn each_change_while_masked_keeps_its_meaning() {
        let (mut m, mut w, mut tlb) = (Model::new(), WindowMask::new(), vec![TlbEntry::EMPTY; TLB_N]);
        fill(&mut m, &mut w, &mut tlb, 3, entry(3, 1));
        fill(&mut m, &mut w, &mut tlb, 4, entry(4, 1));
        fill(&mut m, &mut w, &mut tlb, 5, entry(5, 0));
        run(&m, &mut w, &mut tlb, true);
        assert!(w.masked() && tlb[3].write == TlbEntry::NONE && tlb[5].write == 5 << 12);
        // a window entry filled while masked: writes nothing, its write kept
        fill(&mut m, &mut w, &mut tlb, 6, entry(6, 1));
        assert_eq!(tlb[6].write, TlbEntry::NONE);
        run(&m, &mut w, &mut tlb, true);
        // another entry at a window entry's index: no window entry's, writing as filled
        fill(&mut m, &mut w, &mut tlb, 4, entry(1028, 0));
        assert_eq!(tlb[4].write, 1028 << 12);
        // a refused fill at a window entry's index changes nothing: the entry there stays masked
        run(&m, &mut w, &mut tlb, true);
        assert_eq!(w.indexes().collect::<Vec<_>>(), [3, 6]);
        // put back for a plain run: each window entry writes as filled, the replaced one as its own
        run(&m, &mut w, &mut tlb, false);
        assert_eq!(
            (tlb[3].write, tlb[4].write, tlb[6].write),
            (3 << 12, 1028 << 12, 6 << 12)
        );
        // masked again; page 3 turns code: its kept write cleared, as the retag clears a written one in the model
        run(&m, &mut w, &mut tlb, true);
        let code = |write: u64, _addend: u64| write == 3 << 12;
        w.retag_kept(&tlb, code);
        for e in m.plain.iter_mut() {
            if e.write != TlbEntry::NONE && code(e.write, e.addend) {
                e.write = TlbEntry::NONE;
            }
        }
        run(&m, &mut w, &mut tlb, false);
        assert_eq!(tlb[3].write, TlbEntry::NONE, "put back, it writes nothing");
        // emptied while masked: nothing kept, nothing put back
        run(&m, &mut w, &mut tlb, true);
        tlb.fill(TlbEntry::EMPTY);
        m.plain.fill(TlbEntry::EMPTY);
        w.clear();
        run(&m, &mut w, &mut tlb, true);
        fill(&mut m, &mut w, &mut tlb, 9, entry(9, 1));
        run(&m, &mut w, &mut tlb, false);
        assert_eq!(w.indexes().collect::<Vec<_>>(), [9]);
        assert_eq!((w.stats.masks, w.stats.unmasks), (3, 3));
    }

    /// Masked and put back at random among random fills (window entries or not, refused or not), retags and empties,
    /// runs inside the lead and outside it in random runs: every run's TLB is the model's, the bookkeeping's slots in
    /// step with its list.
    #[test]
    fn random_changes_and_runs_see_the_models_tlb() {
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let (mut m, mut w, mut tlb) = (Model::new(), WindowMask::new(), vec![TlbEntry::EMPTY; TLB_N]);
        let mut runs = 0;
        for _ in 0..200_000 {
            match next(100) {
                0..=59 => {
                    // a fill: of 64 indexes and their aliases a page apart by the TLB's size, a third into the window
                    let i = next(64) as usize;
                    let p = i as u64 + TLB_N as u64 * next(3);
                    match next(10) {
                        0 => {} // refused: the entry there stays as it is
                        k => fill(&mut m, &mut w, &mut tlb, i, entry(p, u64::from(k % 3 == 0))),
                    }
                }
                60..=61 => {
                    // pages turn code: one of 64
                    let page = next(64) << 12;
                    let code = |write: u64, _a: u64| write & ((TLB_N as u64) << 12).wrapping_sub(1) == page;
                    for e in tlb.iter_mut() {
                        if e.write != TlbEntry::NONE && code(e.write, e.addend) {
                            e.write = TlbEntry::NONE;
                        }
                    }
                    w.retag_kept(&tlb, code);
                    for e in m.plain.iter_mut() {
                        if e.write != TlbEntry::NONE && code(e.write, e.addend) {
                            e.write = TlbEntry::NONE;
                        }
                    }
                }
                62 => {
                    tlb.fill(TlbEntry::EMPTY);
                    m.plain.fill(TlbEntry::EMPTY);
                    w.clear();
                }
                _ => {
                    run(&m, &mut w, &mut tlb, next(8) != 0);
                    runs += 1;
                }
            }
            for (k, &i) in w.list.iter().enumerate() {
                assert_eq!(usize::from(w.slot[usize::from(i)]), k + 1);
            }
        }
        assert!(
            runs > 50_000 && w.stats.masks > 1_000 && w.stats.masked_fills > 1_000,
            "{runs} {:?}",
            w.stats
        );
    }
}
