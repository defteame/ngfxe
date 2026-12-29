// SPDX-License-Identifier: MPL-2.0

//! The MPU's code pages: where in the memories of its arena the translated blocks' code and the tables that map it lie,
//! and which of it was written.
//!
//! The SDRAM and the internal SRAM lie in one arena ([`ngfxe_emu_bus::Stores::make_arena`], the SDRAM its owner), so a
//! place in any of them is one offset. A block's code marks its 4 KiB pages, and the stores watch the marked pages
//! ([`ngfxe_emu_bus::Stores::set_watches`]): every write there is noted, the MPU's, the DMA's and the DSP's. A write
//! counts only where it meets a block's code itself, to the halfword, since code and data share pages.
//!
//! Off, nothing is marked or watched and a write costs what it did. Not state.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::StoreId;

/// A code page, as a power of two.
pub(crate) const PAGE: u32 = 12;
/// The writes kept apart before the whole code counts as written.
const KEPT: usize = 64;
/// The writes a page the core runs in and the software may write takes before it is code no longer: each is the
/// interpreter's, and data that lies beside code is written again and again.
const WORN: u32 = 256;

/// The code pages.
#[derive(Clone, Debug, Default)]
pub(crate) struct CodePages {
    /// The arena's parts: each store, its offset in the arena, its length. Empty while off.
    parts: Vec<(StoreId, u32, u32)>,
    /// A bit a halfword of the arena: a block holds it.
    held: Box<[u64]>,
    /// A bit a page of the arena: marked.
    pages: Box<[u64]>,
    /// The code written since [`CodePages::take_written`], as ranges of the arena.
    written: Vec<(u32, u32)>,
    /// More than `written` keeps, or a change no write showed (a load, a start laid again).
    all: bool,
    /// The pages the core runs in and the software may write, by place, with the writes each has met.
    ran: Vec<(u32, u32)>,
    /// One of them has met [`WORN`].
    worn: bool,
}

/// Whether bit `i` of `bits` is set.
fn bit(bits: &[u64], i: u32) -> bool {
    bits.get((i / 64) as usize).is_some_and(|w| w & (1 << (i % 64)) != 0)
}

/// Sets bit `i` of `bits` to `on`; whether it was the other.
fn put(bits: &mut [u64], i: u32, on: bool) -> bool {
    let Some(w) = bits.get_mut((i / 64) as usize) else {
        return false;
    };
    let was = *w;
    *w = (was & !(1 << (i % 64))) | (u64::from(on) << (i % 64));
    *w != was
}

impl CodePages {
    /// On over the arena `owner` owns, nothing marked; off where it owns none.
    pub(crate) fn on(&mut self, stores: &mut Stores, owner: StoreId) {
        self.off(stores);
        let Some(a) = stores.arena_of(owner) else { return };
        let span = a.span as u32;
        self.parts = a.parts.iter().map(|p| (p.0, p.1 as u32, p.2 as u32)).collect();
        self.held = vec![0; (span / 2 / 64) as usize].into_boxed_slice();
        self.pages = vec![0; (span >> PAGE).div_ceil(64) as usize].into_boxed_slice();
    }

    /// Off: nothing watched.
    pub(crate) fn off(&mut self, stores: &mut Stores) {
        for p in &self.parts {
            stores.set_watches(p.0, &[]);
        }
        *self = CodePages::default();
    }

    /// Where store `id` lies in the arena.
    #[must_use]
    pub(crate) fn place(&self, id: StoreId) -> Option<u32> {
        self.parts.iter().find(|p| p.0 == id).map(|p| p.1)
    }

    /// Whether the page of the arena's place `at` is watched.
    #[must_use]
    pub(crate) fn watched(&self, at: u32) -> bool {
        bit(&self.pages, at >> PAGE)
    }

    /// The page at the arena's place `at` is one the core runs in and the software may write: its writes are counted.
    pub(crate) fn count_writes(&mut self, at: u32) {
        if let Err(i) = self.ran.binary_search_by_key(&at, |r| r.0) {
            self.ran.insert(i, (at, 0));
        }
    }

    /// Takes the pages written too often to be code ([`WORN`]), by place.
    pub(crate) fn take_worn(&mut self) -> Vec<u32> {
        self.worn = false;
        let worn = self.ran.extract_if(.., |r| r.1 >= WORN);
        worn.map(|r| r.0).collect()
    }

    /// Counts no page's writes any more.
    pub(crate) fn count_none(&mut self) {
        self.ran.clear();
        self.worn = false;
    }

    /// Marks the arena's `[lo, hi)` as a block's code, its pages watched.
    pub(crate) fn mark(&mut self, stores: &mut Stores, lo: u32, hi: u32) {
        if self.parts.is_empty() {
            return;
        }
        for h in lo / 2..hi.div_ceil(2) {
            put(&mut self.held, h, true);
        }
        self.watch_pages(stores, lo, hi);
    }

    /// Watches the pages of the arena's `[lo, hi)`, a block's code in them or not.
    pub(crate) fn watch_pages(&mut self, stores: &mut Stores, lo: u32, hi: u32) {
        let fresh = (lo >> PAGE..hi.div_ceil(1 << PAGE)).fold(false, |f, p| f | put(&mut self.pages, p, true));
        if fresh {
            self.watch(stores, lo, hi);
        }
    }

    /// Lets the pages of the arena's `[lo, hi)` go: no block has code there any more, and a write costs what it did.
    pub(crate) fn unwatch_pages(&mut self, stores: &mut Stores, lo: u32, hi: u32) {
        let (from, to) = (lo >> PAGE, hi.div_ceil(1 << PAGE));
        for h in from << (PAGE - 1)..to << (PAGE - 1) {
            put(&mut self.held, h, false);
        }
        for p in from..to {
            put(&mut self.pages, p, false);
        }
        self.watch(stores, lo, hi);
    }

    /// Has the stores `[lo, hi)` meets watch their marked pages, neighbours as one range.
    fn watch(&self, stores: &mut Stores, lo: u32, hi: u32) {
        for &(id, at, len) in self.parts.iter().filter(|p| p.1 < hi && lo < p.1 + p.2) {
            let mut ranges: Vec<(u32, u32)> = Vec::new();
            for p in (0..len.div_ceil(1 << PAGE)).filter(|p| bit(&self.pages, (at >> PAGE) + p)) {
                let off = p << PAGE;
                match ranges.last_mut() {
                    Some(r) if r.0 + r.1 == off => r.1 += 1 << PAGE,
                    _ => ranges.push((off, 1 << PAGE)),
                }
            }
            stores.set_watches(id, &ranges);
        }
    }

    /// Whether code was written since [`CodePages::take_written`], or a page is worn ([`CodePages::take_worn`]).
    #[inline]
    #[must_use]
    pub(crate) fn any_written(&self) -> bool {
        self.all || self.worn || !self.written.is_empty()
    }

    /// Takes the writes the stores noted: those that meet a block's code or a table's word are kept for
    /// [`CodePages::take_written`].
    #[cold]
    pub(crate) fn note(&mut self, stores: &mut Stores) {
        let CodePages {
            parts,
            held,
            written,
            all,
            ran,
            worn,
            ..
        } = self;
        stores.take_hits(|(id, off, len)| {
            let Some(p) = parts.iter().find(|p| p.0 == id) else {
                return;
            };
            let (lo, hi) = (p.1 + off, p.1 + off + len);
            if !ran.is_empty()
                && let Ok(i) = ran.binary_search_by_key(&(lo >> PAGE << PAGE), |r| r.0)
                && let Some(r) = ran.get_mut(i)
            {
                r.1 += 1;
                *worn |= r.1 >= WORN;
            }
            if *all || !(lo / 2..hi.div_ceil(2)).any(|h| bit(held, h)) {
                return;
            }
            let kept = written.len();
            match written.last_mut() {
                Some(w) if w.0 <= hi && lo <= w.1 => *w = (w.0.min(lo), w.1.max(hi)),
                _ if kept < KEPT => written.push((lo, hi)),
                _ => *all = true,
            }
        });
    }

    /// The whole code counts as written: the memories changed with no write (a load, a start laid again).
    pub(crate) fn changed(&mut self) {
        self.all = !self.parts.is_empty();
    }

    /// Hands the code written since the last call to `f`, each a range of the arena; `true`, nothing handed, where it is
    /// the whole.
    pub(crate) fn take_written(&mut self, mut f: impl FnMut(u32, u32)) -> bool {
        if core::mem::take(&mut self.all) {
            self.written.clear();
            return true;
        }
        for (lo, hi) in self.written.drain(..) {
            f(lo, hi);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stores() -> (Stores, StoreId, StoreId) {
        let mut s = Stores::new();
        let sdram = s.add_zeroed("sdram", 0x2_0000);
        let sram = s.add_zeroed("sram", 0x1_0000);
        assert_eq!(s.make_arena_zeroed(sdram, &[sram]).map(|a| a.span), Ok(0x4_0000));
        (s, sdram, sram)
    }

    fn written(c: &mut CodePages, s: &mut Stores) -> (bool, Vec<(u32, u32)>) {
        c.note(s);
        let mut v = Vec::new();
        let all = c.take_written(|lo, hi| v.push((lo, hi)));
        (all, v)
    }

    /// A write in a marked page counts where it meets the code itself; elsewhere in the page, in another page and in
    /// another store's it does not. A device's own write counts as a bus write does.
    #[test]
    fn a_write_counts_where_it_meets_a_blocks_code() {
        let (mut s, sdram, sram) = stores();
        let mut c = CodePages::default();
        c.mark(&mut s, 0, 4);
        assert!(!s.any_watched(), "off: nothing marked");
        c.on(&mut s, sdram);
        assert_eq!(c.place(sram), Some(0x2_0000));
        c.mark(&mut s, 0x2_1010, 0x2_1020);
        c.mark(&mut s, 0x1FFE, 0x2002);
        assert_eq!(s.watches(sram), [(0x1000, 0x1000)]);
        assert_eq!(
            s.watches(sdram),
            [(0x1000, 0x2000)],
            "two pages side by side are one range"
        );
        assert!(c.watched(0x2FFF) && !c.watched(0x3000));
        for at in [0x100C, 0x1020, 0x3010] {
            s.mark_dirty(sram, at, 4);
        }
        assert_eq!(written(&mut c, &mut s), (false, vec![]));
        s.mark_dirty(sram, 0x1012, 2);
        s.mark_dirty(sdram, 0x1000, 0x1000);
        assert_eq!(
            written(&mut c, &mut s),
            (false, vec![(0x2_1012, 0x2_1014), (0x1000, 0x2000)])
        );
        assert_eq!(written(&mut c, &mut s), (false, vec![]), "taken once");
        c.changed();
        assert_eq!(written(&mut c, &mut s), (true, vec![]));
    }

    /// Pages watched whole tell of a write only where a block has its code by then, and once let go of none.
    #[test]
    fn watched_pages_are_let_go_again() {
        let (mut s, sdram, sram) = stores();
        let mut c = CodePages::default();
        c.on(&mut s, sdram);
        c.watch_pages(&mut s, 0x2_1000, 0x2_4000);
        c.mark(&mut s, 0x2_2010, 0x2_2020);
        c.mark(&mut s, 0x2_8000, 0x2_8004);
        assert_eq!(s.watches(sram), [(0x1000, 0x3000), (0x8000, 0x1000)], "one range");
        s.mark_dirty(sram, 0x1010, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![]));
        s.mark_dirty(sram, 0x2010, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![(0x2_2010, 0x2_2014)]));
        c.unwatch_pages(&mut s, 0x2_2000, 0x2_4000);
        assert_eq!(s.watches(sram), [(0x1000, 0x1000), (0x8000, 0x1000)]);
        // another block's code there: the old one's is forgotten
        c.mark(&mut s, 0x2_2100, 0x2_2104);
        s.mark_dirty(sram, 0x2010, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![]));
    }

    /// A page whose writes are counted is told of once it is worn, whether they met code or not; another's are not.
    #[test]
    fn a_page_written_often_is_worn() {
        let (mut s, sdram, _) = stores();
        let mut c = CodePages::default();
        c.on(&mut s, sdram);
        c.watch_pages(&mut s, 0, 0x2000);
        c.count_writes(0x1000);
        for k in 0..WORN {
            assert!(!c.any_written(), "{k} writes");
            s.mark_dirty(sdram, 0x800, 4);
            s.mark_dirty(sdram, 0x1800, 4);
            c.note(&mut s);
        }
        assert!(c.any_written());
        assert_eq!((c.take_worn(), c.any_written()), (vec![0x1000], false));
        assert!(c.take_worn().is_empty());
    }

    /// More writes than are kept apart count as the whole.
    #[test]
    fn many_writes_are_the_whole_code() {
        let (mut s, sdram, _) = stores();
        let mut c = CodePages::default();
        c.on(&mut s, sdram);
        c.mark(&mut s, 0, 0x1000);
        for k in 0..=KEPT as u32 {
            s.mark_dirty(sdram, 8 * k, 2);
        }
        assert_eq!(written(&mut c, &mut s), (true, vec![]));
    }
}
