// SPDX-License-Identifier: MPL-2.0

//! The code pages, the ARM translator's first layer: which 4 KiB pages of the MCU's 32-bit space hold code that a user
//! keeps blocks made from (a translator, [`Arm7tdmi::mark_code`]; the decoded block cache, `crate::mgba::blocks`), and
//! what was written into them since the user last looked ([`Arm7tdmi::take_code_writes`]). A hand-written bitmap, not
//! a bitset crate: the store path's test is panic-free and allocates nothing.
//!
//! What reaches them: the MCU's own stores (`STR`, `STRH`, `STRB`, each word of a block transfer, `SWP`'s write) at
//! the address the store names, aligned as the bus aligns it, and every write by another master, a device or a runner
//! ([`Processor::invalidate_code`]). Writes to unmarked pages are not kept.
//!
//! The pages do not follow the view: a remapped region (the die's window in MMIO kind and back around each program and
//! erase, a bank switched) is not a write and is not reported; a user watches the regions its code rests on itself.
//!
//! Not state: a run is the same with the pages on or off.
//!
//! [`Processor::invalidate_code`]: ngfxe_emu_core::Processor::invalidate_code

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::AddrRange;

use crate::mgba::MgbaBus;
use crate::mgba::cpu::Arm7tdmi;
use crate::variant::CoreVariant;

/// A code page: 4 KiB.
pub const PAGE_SHIFT: u32 = 12;
/// The ranges kept between two takes, past which the pages drop whole (a user that takes rarely loses only precision).
pub const MAX_WRITES: usize = 64;
/// The bitmap's words: one bit per page of the 32-bit space.
const WORDS: usize = 1 << (32 - PAGE_SHIFT - 6);
/// The 32-bit space's end.
const SPACE: u64 = 1 << 32;

/// What the code pages saw (this process's work, not state).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeStats {
    /// Pages newly marked ([`Arm7tdmi::code_marks`]).
    pub marks: u64,
    /// The MCU's own stores into a marked page.
    pub stores: u64,
    /// Others' writes ([`Processor::invalidate_code`](ngfxe_emu_core::Processor::invalidate_code)) that reached one.
    pub writes: u64,
    /// Whole drops: a load, a reset, [`Arm7tdmi::drop_code`], a switch, too many ranges.
    pub wholes: u64,
}

/// The code pages: what a store reads inline, the rest boxed (the core is built on its node's stack).
#[derive(Debug, Default)]
pub(crate) struct CodePages {
    /// A user is on: stores test the bitmap. Off, a store tests only this flag.
    pub(crate) on: bool,
    /// The translator's switch ([`Arm7tdmi::set_code_pages`]).
    pub(crate) by_user: bool,
    /// One bit per page (allocated when first on).
    bits: Box<[u64]>,
    cold: Box<Cold>,
}

/// The code pages' parts a hit reads, not every store.
#[derive(Debug, Default)]
struct Cold {
    /// The words of `bits` with a bit set, to clear.
    marked: Vec<u32>,
    /// The ranges written into marked pages since the last take, `[start, end)`, in the order written.
    writes: Vec<(u64, u64)>,
    /// Dropped whole since the last take.
    whole: bool,
    stats: CodeStats,
}

impl CodePages {
    /// On or off; each change drops the pages whole (on, the bitmap is allocated once).
    pub(crate) fn set_on(&mut self, on: bool) {
        if on && self.bits.is_empty() {
            self.bits = vec![0u64; WORDS].into_boxed_slice();
        }
        if on != self.on {
            self.on = on;
            self.drop_whole();
        }
    }

    /// Whether the page of `addr` is marked.
    #[inline(always)]
    pub(crate) fn page(&self, addr: u32) -> bool {
        let p = addr >> PAGE_SHIFT;
        self.bits
            .get((p >> 6) as usize)
            .is_some_and(|w| (w >> (p & 63)) & 1 != 0)
    }

    /// Whether the pages are on and an aligned access at `addr` (1, 2 or 4 bytes, never across a page) reaches a marked
    /// one.
    #[inline(always)]
    pub(crate) fn hit(&self, addr: u32) -> bool {
        self.on && self.page(addr)
    }

    /// Marks the pages `[lo, hi)` reaches; `true` if one was newly marked.
    pub(crate) fn mark(&mut self, lo: u64, hi: u64) -> bool {
        let hi = hi.min(SPACE);
        if !self.on || hi <= lo {
            return false;
        }
        let mut new = false;
        for p in lo >> PAGE_SHIFT..=(hi - 1) >> PAGE_SHIFT {
            let (w, b) = ((p >> 6) as usize, 1u64 << (p & 63));
            let Some(x) = self.bits.get_mut(w) else { break };
            if *x & b == 0 {
                if *x == 0 {
                    self.cold.marked.push(w as u32);
                }
                *x |= b;
                self.cold.stats.marks += 1;
                new = true;
            }
        }
        new
    }

    /// Whether a page of `[lo, hi)` is marked.
    pub(crate) fn any(&self, lo: u64, hi: u64) -> bool {
        let hi = hi.min(SPACE);
        if !self.on || hi <= lo || self.cold.marked.is_empty() {
            return false;
        }
        let (first, last) = (lo >> PAGE_SHIFT, (hi - 1) >> PAGE_SHIFT);
        if last - first < (self.cold.marked.len() as u64) * 64 {
            (first..=last).any(|p| self.page((p << PAGE_SHIFT) as u32))
        } else {
            // a long range: the marked words, each against it
            self.cold.marked.iter().any(|&w| {
                let x = self.bits.get(w as usize).copied().unwrap_or(0);
                (0..64u64).any(|b| x >> b & 1 != 0 && (first..=last).contains(&(u64::from(w) * 64 + b)))
            })
        }
    }

    /// `[lo, hi)` was written and reaches a marked page: kept for the next take, merged with the last range where they
    /// meet; past [`MAX_WRITES`], the pages drop whole.
    pub(crate) fn wrote(&mut self, lo: u64, hi: u64) {
        if self.cold.whole {
            return;
        }
        if let Some(last) = self.cold.writes.last_mut()
            && lo <= last.1
            && last.0 <= hi
        {
            *last = (last.0.min(lo), last.1.max(hi));
            return;
        }
        if self.cold.writes.len() == MAX_WRITES {
            self.drop_whole();
            return;
        }
        self.cold.writes.push((lo, hi));
    }

    /// Drops every mark and the kept ranges; the next take reports a whole drop.
    pub(crate) fn drop_whole(&mut self) {
        for &w in &self.cold.marked {
            if let Some(x) = self.bits.get_mut(w as usize) {
                *x = 0;
            }
        }
        self.cold.marked.clear();
        self.cold.writes.clear();
        self.cold.whole = true;
        self.cold.stats.wholes += 1;
    }

    /// The ranges kept since the last take, each to `f`, or `true` (and none given) where the pages dropped whole.
    pub(crate) fn take(&mut self, mut f: impl FnMut(AddrRange)) -> bool {
        if core::mem::take(&mut self.cold.whole) {
            self.cold.writes.clear();
            return true;
        }
        for &(start, end) in &self.cold.writes {
            f(AddrRange { start, end });
        }
        self.cold.writes.clear();
        false
    }
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// The translator's switch for the code pages, which are on while it or the decoded block cache is. Each change of
    /// their state drops them whole.
    pub fn set_code_pages(&mut self, on: bool) {
        self.code.by_user = on;
        self.code_users();
    }

    /// Turns the code pages on while a user is: the outside user's switch or the decoded block cache.
    pub(crate) fn code_users(&mut self) {
        let on = self.code.by_user || self.blocks.on;
        if on != self.code.on {
            self.code.set_on(on);
            self.blocks.heard();
        }
    }

    /// Whether the code pages are on.
    #[must_use]
    #[inline]
    pub fn code_pages_on(&self) -> bool {
        self.code.on
    }

    /// Marks the pages `range` reaches (code a block was made from, the literals it read, the branches it followed);
    /// writes into them are kept from now on. Does nothing while the pages are off.
    pub fn mark_code(&mut self, range: AddrRange) {
        self.code.mark(range.start, range.end);
    }

    /// Whether the page of `addr` is marked.
    #[must_use]
    #[inline]
    pub fn code_page(&self, addr: u32) -> bool {
        self.code.page(addr)
    }

    /// The count of pages newly marked so far; a soft TLB that maps no marked page writable rechecks its mappings when
    /// it moves.
    #[must_use]
    pub fn code_marks(&self) -> u64 {
        self.code.cold.stats.marks
    }

    /// Gives each range written into marked pages since the last call to `f`, merged where they meet. Returns `true`,
    /// giving none, where the pages dropped whole since (a load, a reset, [`Arm7tdmi::drop_code`], a switch, more than
    /// [`MAX_WRITES`] ranges): every mark is gone, and everything made from the pages must go too.
    pub fn take_code_writes(&mut self, f: impl FnMut(AddrRange)) -> bool {
        self.code.take(f)
    }

    /// Drops the pages whole (a write the caller cannot place).
    pub fn drop_code(&mut self) {
        if self.code.on {
            self.code.drop_whole();
            self.blocks.heard();
        }
    }

    /// What the code pages saw.
    #[must_use]
    pub fn code_stats(&self) -> CodeStats {
        self.code.cold.stats
    }

    /// The MCU stores `n` bytes (1, 2 or 4) at `addr`: the bus's aligned bytes kept when they reach a marked page.
    #[inline(always)]
    pub(crate) fn code_store(&mut self, addr: u32, n: u32) {
        let a = addr & !(n - 1);
        if self.code.hit(a) {
            self.code_stored(a, n);
        }
    }

    /// [`Arm7tdmi::code_store`]'s hit, out of line.
    #[cold]
    #[inline(never)]
    fn code_stored(&mut self, a: u32, n: u32) {
        self.code.cold.stats.stores += 1;
        let lo = u64::from(a);
        self.code.wrote(lo, lo + u64::from(n));
        self.blocks.heard();
    }

    /// `range` was written by another master, a device or a runner ([`Processor::invalidate_code`]): kept when it
    /// reaches a marked page.
    ///
    /// [`Processor::invalidate_code`]: ngfxe_emu_core::Processor::invalidate_code
    pub(crate) fn code_written(&mut self, range: AddrRange) {
        if self.code.any(range.start, range.end) {
            self.code.cold.stats.writes += 1;
            self.code.wrote(range.start, range.end.min(SPACE));
            self.blocks.heard();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CodePages, MAX_WRITES};
    use alloc::vec;
    use alloc::vec::Vec;

    fn taken(c: &mut CodePages) -> (bool, Vec<(u64, u64)>) {
        let mut v = Vec::new();
        let whole = c.take(|r| v.push((r.start, r.end)));
        (whole, v)
    }

    /// Marks, the counter, a page's test; off, nothing is marked.
    #[test]
    fn marks_count_new_pages_only() {
        let mut c = CodePages::default();
        assert!(!c.mark(0, 0x1000));
        c.set_on(true);
        assert!(taken(&mut c).0, "the switch drops whole");
        assert!(c.mark(0x1FFC, 0x2004));
        assert_eq!(c.cold.stats.marks, 2);
        assert!(c.page(0x1000) && c.page(0x2FFF) && !c.page(0x3000) && !c.page(0x0FFF));
        assert!(!c.mark(0x1000, 0x1001));
        assert_eq!(c.cold.stats.marks, 2);
        assert!(c.mark(0xFFFF_F000, 1 << 33));
        assert!(c.page(0xFFFF_FFFF));
        assert_eq!(c.cold.stats.marks, 3);
    }

    /// Writes merge where they meet and a gap starts a new range; past the bound the pages drop whole.
    #[test]
    fn writes_merge_and_overflow_whole() {
        let mut c = CodePages::default();
        c.set_on(true);
        let _ = taken(&mut c);
        c.mark(0x4000, 0x5000);
        c.wrote(0x4000, 0x4004);
        c.wrote(0x4004, 0x4008);
        c.wrote(0x4002, 0x4003);
        c.wrote(0x4010, 0x4011);
        assert_eq!(taken(&mut c), (false, vec![(0x4000, 0x4008), (0x4010, 0x4011)]));
        assert_eq!(taken(&mut c), (false, vec![]));
        for i in 0..=MAX_WRITES as u64 {
            c.wrote(0x4000 + 8 * i, 0x4001 + 8 * i);
        }
        assert_eq!(taken(&mut c), (true, vec![]));
        assert!(!c.page(0x4000), "a whole drop clears the marks");
    }

    /// A long range against few marks, a short one against many; the edges of the space.
    #[test]
    fn any_finds_a_mark_in_long_and_short_ranges() {
        let mut c = CodePages::default();
        c.set_on(true);
        assert!(!c.any(0, 1 << 32));
        c.mark(0x8000_0000, 0x8000_0001);
        assert!(c.any(0, 1 << 32));
        assert!(c.any(0x7FFF_FFFF, 0x8000_0001));
        assert!(!c.any(0, 0x8000_0000));
        assert!(!c.any(0x8000_1000, 1 << 40));
        assert!(c.any(0x8000_0FFF, 0x8000_1000));
        assert!(!c.any(5, 5));
    }

    /// The switch drops whole each time it changes, not when it stays; off, nothing is kept.
    #[test]
    fn the_switch_drops_whole_and_off_keeps_nothing() {
        let mut c = CodePages::default();
        c.set_on(true);
        let _ = taken(&mut c);
        c.set_on(true);
        assert_eq!(taken(&mut c), (false, vec![]));
        c.mark(0, 0x1000);
        c.set_on(false);
        assert_eq!(taken(&mut c), (true, vec![]));
        assert!(!c.page(0) && !c.hit(0) && !c.any(0, 1 << 32));
        assert!(!c.mark(0, 0x1000));
        c.set_on(true);
        assert!(taken(&mut c).0);
        assert!(!c.page(0), "on again, nothing marked");
    }
}
