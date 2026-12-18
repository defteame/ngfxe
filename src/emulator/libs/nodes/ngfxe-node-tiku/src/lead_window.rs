// SPDX-License-Identifier: MPL-2.0

//! The MCU's writes into the SDRAM the DSPs' window shows, kept in a lead (`mcu-lead.window-writes`, on as built):
//! instead of refusing such a write, a lead beside one DSP journals it as any plain write and
//! stamps it with the step it was made in ([`crate::fabric::Fab::lead_now`], the node's step numbering), so the lead's
//! DSP part can tell an access to what the MCU wrote at a later step from one to what it wrote before: such an access
//! puts the later writes back first ([`LeadWindow::undo_after`]) and ends the DSP's part in its step. A set-back puts
//! the MCU's writes back beneath the DSP's (`Fab::lead_undo_beneath`, `TikuNode::lead_rerun`). A lead over both DSPs
//! refuses them as before. The window's entries stay masked in the lead's translated runs (`crate::mcu_xlat::mask`), so
//! every kept write is an interpreted step's, whose step is known. Not state: cleared at every lead's end.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_bus::Stores;

use crate::dsp_views::{SDRAM_WINDOW_AT, SDRAM_WINDOW_BYTES};
use crate::mcu_lead::Undo;

/// A page's size, as a shift: 4 KiB.
const PAGE_SHIFT: u32 = 12;
/// The window's pages.
const PAGES: usize = (SDRAM_WINDOW_BYTES >> PAGE_SHIFT) as usize;
/// A page's latest step where no kept write lies in it.
const NONE: u64 = u64::MAX;

/// A write a lead kept.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptWrite {
    /// Its index in the lead's journal, whose entry holds the bytes it replaced.
    pub(crate) journal: u32,
    /// Its byte offset in the SDRAM store.
    pub(crate) off: u32,
    /// Its width in bytes.
    pub(crate) n: u8,
    /// The step it was made in.
    pub(crate) step: u64,
    /// Put back already, by a read of the lead's DSP part ([`LeadWindow::undo_after`]).
    pub(crate) undone: bool,
}

/// The writes a lead kept, by page and in order.
#[derive(Clone, Debug)]
pub(crate) struct LeadWindow {
    /// Per page: the latest step a kept write in it was made in ([`NONE`]: none).
    latest: Box<[u64; PAGES]>,
    /// The pages written in this lead.
    touched: Vec<u16>,
    /// The kept writes, in the journal's order.
    pub(crate) writes: Vec<KeptWrite>,
}

impl Default for LeadWindow {
    fn default() -> LeadWindow {
        LeadWindow {
            latest: Box::new([NONE; PAGES]),
            touched: Vec::new(),
            writes: Vec::new(),
        }
    }
}

impl LeadWindow {
    /// The page of byte `off` of the SDRAM store, where it lies in the window.
    fn page(off: u32) -> Option<usize> {
        let o = off.wrapping_sub(SDRAM_WINDOW_AT);
        (o < SDRAM_WINDOW_BYTES).then_some((o >> PAGE_SHIFT) as usize)
    }

    /// No write kept.
    #[must_use]
    pub(crate) fn empty(&self) -> bool {
        self.touched.is_empty()
    }

    /// The latest step a kept write in the page holding byte `off` of the SDRAM store was made in; `None` where none is
    /// (or `off` lies outside the window).
    #[must_use]
    pub(crate) fn latest_at(&self, off: u32) -> Option<u64> {
        let s = self.latest[Self::page(off)?];
        (s != NONE).then_some(s)
    }

    /// The pages written, how many.
    #[must_use]
    pub(crate) fn pages(&self) -> usize {
        self.touched.len()
    }

    /// A write kept: its journal index, its offset in the SDRAM store, its width and its step.
    pub(crate) fn keep(&mut self, journal: u32, off: u32, n: u8, step: u64) {
        let Some(p) = Self::page(off) else { return };
        let l = &mut self.latest[p];
        if *l == NONE {
            self.touched.push(p as u16);
            *l = step;
        } else {
            *l = (*l).max(step);
        }
        self.writes.push(KeptWrite {
            journal,
            off,
            n,
            step,
            undone: false,
        });
    }

    /// Every kept write made after step `d` put back, newest first, from `journal`'s entries, and marked undone; their
    /// entries left with nothing to put back ([`Undo::take_back`]), so the journal's undoing at a set-back leaves what
    /// the DSP wrote over them since; each page they lay in left with the latest step of a write still in it, [`NONE`]
    /// where none is, so a later access in step `d` meets no conflict there.
    pub(crate) fn undo_after(&mut self, d: u64, stores: &mut Stores, journal: &mut [Undo]) {
        let mut any = false;
        for w in self.writes.iter_mut().rev() {
            if w.undone || w.step <= d {
                continue;
            }
            if let Some(u) = journal.get_mut(w.journal as usize) {
                u.take_back(stores);
            }
            w.undone = true;
            any = true;
        }
        if any {
            self.relatest();
        }
    }

    /// The writes the journal no longer holds forgotten (those at index `len` or more, undone by a set-back past
    /// them), and their pages' latest steps worked out again from those left.
    pub(crate) fn truncate(&mut self, len: usize) {
        let before = self.writes.len();
        self.writes.retain(|w| (w.journal as usize) < len);
        if self.writes.len() != before {
            self.relatest();
        }
    }

    /// Every page's latest step again, from the writes not undone; the pages with none left not touched any more.
    fn relatest(&mut self) {
        for &p in &self.touched {
            self.latest[usize::from(p)] = NONE;
        }
        self.touched.clear();
        for w in &self.writes {
            if w.undone {
                continue;
            }
            let Some(p) = Self::page(w.off) else { continue };
            let l = &mut self.latest[p];
            if *l == NONE {
                self.touched.push(p as u16);
                *l = w.step;
            } else {
                *l = (*l).max(w.step);
            }
        }
    }

    /// Nothing kept.
    pub(crate) fn clear(&mut self) {
        for &p in &self.touched {
            self.latest[usize::from(p)] = NONE;
        }
        self.touched.clear();
        self.writes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An SDRAM store as long as the window's end.
    fn store() -> (Stores, ngfxe_emu_core::StoreId) {
        let mut s = Stores::default();
        let id = s.add_zeroed("sdram", (SDRAM_WINDOW_AT + SDRAM_WINDOW_BYTES) as usize);
        (s, id)
    }

    /// The kept writes give each page its latest step; a write outside the window is not kept.
    #[test]
    fn each_page_holds_its_latest_step() {
        let mut w = LeadWindow::default();
        assert!(w.empty() && w.latest_at(SDRAM_WINDOW_AT).is_none());
        w.keep(0, SDRAM_WINDOW_AT + 4, 4, 10);
        w.keep(1, SDRAM_WINDOW_AT + 8, 2, 12);
        w.keep(2, SDRAM_WINDOW_AT + 0x1000, 1, 11);
        w.keep(3, SDRAM_WINDOW_AT - 4, 4, 13);
        assert_eq!(w.latest_at(SDRAM_WINDOW_AT + 0xFFF), Some(12));
        assert_eq!(w.latest_at(SDRAM_WINDOW_AT + 0x1000), Some(11));
        assert_eq!(w.latest_at(SDRAM_WINDOW_AT + 0x2000), None);
        assert_eq!(
            (w.pages(), w.writes.len()),
            (2, 3),
            "the write before the window is not kept"
        );
        w.clear();
        assert!(w.empty() && w.writes.is_empty() && w.latest_at(SDRAM_WINDOW_AT + 4).is_none());
    }

    /// The writes after a step put back newest first: the bytes as they were at that step, the pages' latest steps
    /// lowered to what is left, and the writes kept as undone; again, nothing more is put back.
    #[test]
    fn the_writes_after_a_step_are_put_back_newest_first() {
        let (mut s, id) = store();
        let a = SDRAM_WINDOW_AT + 0x10;
        let mut j = Vec::new();
        let mut w = LeadWindow::default();
        // step 5 writes 0x11, step 7 writes 0x22 and step 9 writes 0x33 over it, step 8 writes another page
        for (step, v, at) in [(5u64, 0x11u8, a), (7, 0x22, a), (8, 0x44, a + 0x1000), (9, 0x33, a)] {
            let old = s.bytes(id)[at as usize];
            j.push(Undo::of(id, at, 1, u32::from(old)));
            s.bytes_mut(id)[at as usize] = v;
            w.keep((j.len() - 1) as u32, at, 1, step);
        }
        w.undo_after(6, &mut s, &mut j);
        assert_eq!(s.bytes(id)[a as usize], 0x11, "as step 6 left it");
        assert_eq!(
            s.bytes(id)[(a + 0x1000) as usize],
            0,
            "the other page as step 6 left it"
        );
        assert_eq!(w.latest_at(a), Some(5));
        assert_eq!(w.latest_at(a + 0x1000), None);
        assert_eq!(w.writes.iter().filter(|k| k.undone).count(), 3);
        w.undo_after(6, &mut s, &mut j);
        assert_eq!(s.bytes(id)[a as usize], 0x11, "nothing put back twice");
        // a set-back to step 6 puts back nothing of theirs: the byte as a write after them (the DSP's) left it
        s.bytes_mut(id)[a as usize] = 0x55;
        for u in j[1..].iter().rev() {
            u.put_back(&mut s);
        }
        assert_eq!(s.bytes(id)[a as usize], 0x55, "the later writes not put back again");
    }

    /// A set-back past some writes forgets them: the pages' latest steps from the writes left.
    #[test]
    fn a_set_back_forgets_the_writes_past_it() {
        let mut w = LeadWindow::default();
        w.keep(0, SDRAM_WINDOW_AT, 4, 3);
        w.keep(4, SDRAM_WINDOW_AT + 0x1000, 4, 6);
        w.keep(7, SDRAM_WINDOW_AT + 8, 4, 8);
        w.truncate(5);
        assert_eq!(w.writes.len(), 2);
        assert_eq!(w.latest_at(SDRAM_WINDOW_AT), Some(3));
        assert_eq!(w.latest_at(SDRAM_WINDOW_AT + 0x1000), Some(6));
        w.truncate(1);
        assert_eq!((w.pages(), w.latest_at(SDRAM_WINDOW_AT + 0x1000)), (1, None));
    }
}
