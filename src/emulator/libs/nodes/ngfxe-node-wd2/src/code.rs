// SPDX-License-Identifier: MPL-2.0

//! The MCU's code pages: where in the MCU's memories the translated blocks' code and the tables that map it lie, and
//! which of it was written.
//!
//! The NOR dies, the SDRAM and the on-chip RAM lie in one arena ([`ngfxe_emu_bus::Stores::make_arena`], the first die
//! its owner), so a place in any of them is one offset. A block's code marks its 4 KiB pages, and the stores watch the
//! marked pages ([`ngfxe_emu_bus::Stores::set_watches`]): every write there is noted, the MCU's, the SDMA's, the
//! DSP's and a die's own. A write counts only where it meets a block's code itself, to the halfword, since code and data
//! share pages.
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
/// The writes into a counted page ([`CodePages::count`]) that make it one of data.
const MANY: u32 = 64;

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
    /// More than `written` keeps, or a change no write showed (a load, a power-on).
    all: bool,
    /// The pages whose writes are counted, by number, and the writes there since ([`CodePages::count`]).
    counted: Vec<(u32, u32)>,
    /// One of them has [`MANY`].
    many: bool,
}

/// Whether bit `i` of `bits` is set.
fn bit(bits: &[u64], i: u32) -> bool {
    bits.get((i / 64) as usize).is_some_and(|w| w & (1 << (i % 64)) != 0)
}

/// Sets bit `i` of `bits`; whether it was clear.
fn set(bits: &mut [u64], i: u32) -> bool {
    let Some(w) = bits.get_mut((i / 64) as usize) else {
        return false;
    };
    let was = *w;
    *w |= 1 << (i % 64);
    *w != was
}

/// Clears bit `i` of `bits`.
fn clear(bits: &mut [u64], i: u32) {
    if let Some(w) = bits.get_mut((i / 64) as usize) {
        *w &= !(1 << (i % 64));
    }
}

/// Keeps the write of `[lo, hi)` in `written` where it meets a block's code (`held`); `all` once there is no room.
fn keep(held: &[u64], written: &mut Vec<(u32, u32)>, all: &mut bool, lo: u32, hi: u32) {
    if *all || !(lo / 2..hi.div_ceil(2)).any(|h| bit(held, h)) {
        return;
    }
    let kept = written.len();
    match written.last_mut() {
        Some(w) if w.0 <= hi && lo <= w.1 => *w = (w.0.min(lo), w.1.max(hi)),
        _ if kept < KEPT => written.push((lo, hi)),
        _ => *all = true,
    }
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
    pub(crate) fn place(&self, id: StoreId) -> Option<(u32, u32)> {
        self.parts.iter().find(|p| p.0 == id).map(|p| (p.1, p.2))
    }

    /// Marks the arena's `[lo, hi)` as a block's code.
    pub(crate) fn mark(&mut self, stores: &mut Stores, lo: u32, hi: u32) {
        if hi <= lo || self.parts.is_empty() {
            return;
        }
        for h in lo / 2..hi.div_ceil(2) {
            set(&mut self.held, h);
        }
        let mut fresh = false;
        for p in lo >> PAGE..=(hi - 1) >> PAGE {
            fresh |= set(&mut self.pages, p);
        }
        if fresh {
            self.watch(stores, lo, hi);
        }
    }

    /// Watches the pages of the arena's `[lo, hi)`, no code of a block in them yet.
    pub(crate) fn watch_pages(&mut self, stores: &mut Stores, lo: u32, hi: u32) {
        if hi <= lo || self.parts.is_empty() {
            return;
        }
        let mut fresh = false;
        for p in lo >> PAGE..=(hi - 1) >> PAGE {
            fresh |= set(&mut self.pages, p);
        }
        if fresh {
            self.watch(stores, lo, hi);
        }
    }

    /// Lets the pages of the arena's `[lo, hi)` go: no block has code there any more, and a write costs what it did.
    pub(crate) fn unwatch_pages(&mut self, stores: &mut Stores, lo: u32, hi: u32) {
        if hi <= lo || self.parts.is_empty() {
            return;
        }
        let (lo, hi) = (lo >> PAGE << PAGE, hi.div_ceil(1 << PAGE) << PAGE);
        for h in lo / 2..hi / 2 {
            clear(&mut self.held, h);
        }
        for p in lo >> PAGE..hi >> PAGE {
            clear(&mut self.pages, p);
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

    /// Whether code was written since [`CodePages::take_written`], or a counted page often ([`CodePages::take_many`]).
    #[inline]
    #[must_use]
    pub(crate) fn any_written(&self) -> bool {
        self.all || self.many || !self.written.is_empty()
    }

    /// Takes the writes the stores noted: those that meet a block's code are kept for [`CodePages::take_written`], those
    /// to a store outside the arena go to `other`, as (store, offset, bytes).
    #[cold]
    pub(crate) fn note(&mut self, stores: &mut Stores, mut other: impl FnMut(StoreId, u32, u32)) {
        let (parts, held) = (&self.parts, &self.held);
        let (written, all) = (&mut self.written, &mut self.all);
        let (counted, many) = (&mut self.counted, &mut self.many);
        stores.take_hits(|(id, off, len)| {
            let Some(p) = parts.iter().find(|p| p.0 == id) else {
                other(id, off, len);
                return;
            };
            let (lo, hi) = (p.1 + off, p.1 + off + len);
            keep(held, written, all, lo, hi);
            if !counted.is_empty() {
                let from = counted.partition_point(|c| c.0 < lo >> PAGE);
                for c in counted[from..].iter_mut().take_while(|c| c.0 << PAGE < hi) {
                    c.1 += 1;
                    *many |= c.1 == MANY;
                }
            }
        });
    }

    /// Counts the writes into `pages` from here on, by their places in the arena, ascending; into no other.
    pub(crate) fn count(&mut self, pages: impl Iterator<Item = u32>) {
        self.many = false;
        self.counted.clear();
        self.counted.extend(pages.map(|at| (at >> PAGE, 0)));
    }

    /// The places of the counted pages that [`MANY`] writes have met, each told once.
    pub(crate) fn take_many(&mut self) -> Vec<u32> {
        let mut out = Vec::new();
        if core::mem::take(&mut self.many) {
            self.counted.retain(|c| {
                let stays = c.1 < MANY;
                if !stays {
                    out.push(c.0 << PAGE);
                }
                stays
            });
        }
        out
    }

    /// A write of the arena's `[lo, hi)` that no store noted, taken in as [`CodePages::note`] does the others.
    pub(crate) fn wrote(&mut self, lo: u32, hi: u32) {
        keep(&self.held, &mut self.written, &mut self.all, lo, hi);
    }

    /// The whole code counts as written: the memories changed with no write (a load, a power-on).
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

    const SPAN: usize = 0x4_0000;

    fn stores() -> (Stores, StoreId, StoreId) {
        let mut s = Stores::new();
        let nor = s.add_zeroed("nor", 0x2_0000);
        let ram = s.add_zeroed("ram", 0x1_0000);
        assert_eq!(s.make_arena_zeroed(nor, &[ram]).map(|a| a.span), Ok(SPAN));
        (s, nor, ram)
    }

    fn written(c: &mut CodePages, s: &mut Stores) -> (bool, Vec<(u32, u32)>) {
        c.note(s, |_, _, _| {});
        let mut v = Vec::new();
        let all = c.take_written(|lo, hi| v.push((lo, hi)));
        (all, v)
    }

    /// A write in a marked page counts where it meets the code itself; elsewhere in the page, in another page and in
    /// another store's it does not. A device's own write counts as a bus write does.
    #[test]
    fn a_write_counts_where_it_meets_a_blocks_code() {
        let (mut s, nor, ram) = stores();
        let mut c = CodePages::default();
        c.mark(&mut s, 0, 4);
        assert!(!s.any_watched(), "off: nothing marked");
        c.on(&mut s, nor);
        assert_eq!(c.place(ram), Some((0x2_0000, 0x1_0000)));
        c.mark(&mut s, 0x2_1010, 0x2_1020);
        c.mark(&mut s, 0x1FFE, 0x2002);
        assert_eq!(s.watches(ram), [(0x1000, 0x1000)]);
        assert_eq!(
            s.watches(nor),
            [(0x1000, 0x2000)],
            "two pages side by side are one range"
        );
        s.mark_dirty(ram, 0x100C, 4);
        s.mark_dirty(ram, 0x1020, 4);
        s.mark_dirty(ram, 0x3010, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![]));
        s.mark_dirty(ram, 0x1012, 2);
        s.mark_dirty(nor, 0x1000, 0x1000);
        assert_eq!(
            written(&mut c, &mut s),
            (false, vec![(0x2_1012, 0x2_1014), (0x1000, 0x2000)])
        );
        assert_eq!(written(&mut c, &mut s), (false, vec![]), "taken once");
        // one that no store noted, by its place in the arena
        c.wrote(0x2_100C, 0x2_1010);
        c.wrote(0x2_101E, 0x2_1022);
        assert_eq!(written(&mut c, &mut s), (false, vec![(0x2_101E, 0x2_1022)]));
    }

    /// Pages watched whole tell of a write only where a block has its code by then, and once let go of none.
    #[test]
    fn watched_pages_are_let_go_again() {
        let (mut s, nor, ram) = stores();
        let mut c = CodePages::default();
        c.on(&mut s, nor);
        c.watch_pages(&mut s, 0x2_1000, 0x2_4000);
        c.mark(&mut s, 0x2_2010, 0x2_2020);
        c.mark(&mut s, 0x2_8000, 0x2_8004);
        assert_eq!(s.watches(ram), [(0x1000, 0x3000), (0x8000, 0x1000)], "one range");
        s.mark_dirty(ram, 0x1010, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![]));
        s.mark_dirty(ram, 0x2010, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![(0x2_2010, 0x2_2014)]));
        c.unwatch_pages(&mut s, 0x2_2000, 0x2_4000);
        assert_eq!(s.watches(ram), [(0x1000, 0x1000), (0x8000, 0x1000)]);
        // another block's code there: the old one's is forgotten
        c.mark(&mut s, 0x2_2100, 0x2_2104);
        s.mark_dirty(ram, 0x2010, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![]));
    }

    /// The writes into counted pages, a block's code met or not: each page is told of once, at its [`MANY`]th.
    #[test]
    fn a_page_written_often_is_told_of() {
        let (mut s, nor, ram) = stores();
        let mut c = CodePages::default();
        c.on(&mut s, nor);
        c.watch_pages(&mut s, 0x2_1000, 0x2_5000);
        c.count([0x2_1000, 0x2_2000, 0x2_4000].into_iter());
        let mut write = |c: &mut CodePages, at: u32, len: u32, times: u32| {
            for _ in 0..times {
                s.mark_dirty(ram, at, len);
            }
            c.note(&mut s, |_, _, _| {});
        };
        write(&mut c, 0x1000, 4, MANY - 1);
        write(&mut c, 0x3000, 4, MANY);
        assert!(!c.any_written(), "one short, and one not counted");
        // one write over the end of a page is one into each
        write(&mut c, 0x1FFC, 8, 1);
        assert!(c.any_written());
        assert_eq!(c.take_many(), [0x2_1000]);
        write(&mut c, 0x1000, 4, MANY);
        assert!(!c.any_written() && c.take_many().is_empty(), "told once");
        write(&mut c, 0x2000, 4, MANY - 1);
        assert_eq!(c.take_many(), [0x2_2000]);
        c.count([0x2_4000].into_iter());
        write(&mut c, 0x4000, 4, MANY - 1);
        c.count([0x2_4000].into_iter());
        write(&mut c, 0x4000, 4, 1);
        assert!(!c.any_written(), "counted anew");
    }

    /// Neighbouring writes are one range; more than it keeps, and a change with no write, are the whole code.
    #[test]
    fn many_writes_are_the_whole_code() {
        let (mut s, nor, ram) = stores();
        let mut c = CodePages::default();
        c.changed();
        assert!(!written(&mut c, &mut s).0, "off: nothing to tell");
        c.on(&mut s, nor);
        c.mark(&mut s, 0x2_0000, 0x2_1000);
        for k in 0..8 {
            s.mark_dirty(ram, 4 * k, 4);
        }
        assert_eq!(written(&mut c, &mut s), (false, vec![(0x2_0000, 0x2_0020)]));
        for k in 0..=KEPT as u32 {
            s.mark_dirty(ram, 8 * k, 4);
        }
        assert_eq!(written(&mut c, &mut s), (true, vec![]));
        c.changed();
        assert_eq!(written(&mut c, &mut s), (true, vec![]));
        c.off(&mut s);
        assert!(!s.any_watched());
        s.mark_dirty(ram, 0, 4);
        assert_eq!(written(&mut c, &mut s), (false, vec![]), "forgotten");
    }

    /// A watched store outside the arena: its writes go to the caller, on or off, also those noted before a switch.
    #[test]
    fn another_stores_writes_are_handed_on() {
        let (mut s, nor, ram) = stores();
        let other = s.add_zeroed("other", 0x1000);
        s.watch(other, 0x800, 0x800);
        let mut c = CodePages::default();
        let took = |c: &mut CodePages, s: &mut Stores| {
            let mut v = Vec::new();
            c.note(s, |id, off, len| v.push((id, off, len)));
            v
        };
        s.mark_dirty(other, 0x900, 2);
        c.on(&mut s, nor);
        assert_eq!(took(&mut c, &mut s), [(other, 0x900, 2)]);
        c.mark(&mut s, 0x2_0000, 0x2_1000);
        s.mark_dirty(ram, 0, 4);
        s.mark_dirty(other, 0x7FE, 4);
        c.off(&mut s);
        assert_eq!(took(&mut c, &mut s), [(ram, 0, 4), (other, 0x7FE, 4)]);
        assert!(!c.any_written() && !s.has_hits() && s.any_watched());
    }
}
