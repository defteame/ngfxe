// SPDX-License-Identifier: MPL-2.0

//! The stretch with the translator on: the runs, the instructions between them, and what a run leaves the core.

use ngfxe_cpu_arm::arch::stretch::{Landing, Stretch};
use ngfxe_cpu_arm::{Mmu, mode, psr};
use ngfxe_xlat::frame::CYCLES;
use ngfxe_xlat_arm::dispatch::Probe;
use ngfxe_xlat_arm::ti925t::guest::{FOLDS, READS, WRITES};

use super::source::{NodeSrc, addresses, fill, place, window_range, windows};
use super::*;

/// What a try did.
enum Tried {
    /// No run: the interpreter goes on to the next branch's target.
    No,
    /// A run, or none, to an instruction that is the interpreter's.
    Side,
    /// A run to its budget or to a place with no block ready.
    Ran,
}

impl TikuNode {
    /// The MCU's instructions to count `last`, in the stretch's terms, translated where they can be. With the waiting
    /// loops' rule on, each place a run or an interpreted branch ends at is looked at for a loop's head
    /// (`crate::mcu_wait`).
    pub(crate) fn mcu_code(&mut self, last: u64) -> Stretch {
        let Some(mut x) = self.mcu_xlat.take() else {
            return self.mcu_interpret(last);
        };
        let wait = self.mcu_wait_on();
        let how = loop {
            if wait && let Some(how) = self.wait_top(last) {
                break how;
            }
            let (to, heads) = match self.xlat_run(&mut x, last) {
                Tried::No => (last, true),
                Tried::Side => (last.min(self.cpu.count() + 1), false),
                Tried::Ran => (self.cpu.count(), false),
            };
            match self.cpu.run_stretch(&mut self.fab, to, heads) {
                Stretch::Count if self.cpu.count() < last => {}
                Stretch::Head => {
                    if wait {
                        let (at, pc, thumb) = (self.cpu.last_pc(), self.cpu.pc(), self.cpu.is_thumb());
                        self.mcu_wait.after(at, pc, thumb);
                    }
                }
                how => break how,
            }
        };
        self.mcu_xlat = Some(x);
        how
    }

    /// Why no run may start here ([`NO`]).
    pub(super) fn xlat_refused(&self) -> Option<usize> {
        let cpsr = self.cpu.cpsr();
        if self.cpu.takes_interrupt() {
            Some(0)
        } else if cpsr & psr::MODE == mode::USER {
            Some(1)
        } else if !self.fab.d.nor.transparent() {
            Some(2)
        } else if cpsr & (psr::N | psr::Z) == psr::N | psr::Z {
            Some(3)
        } else {
            None
        }
    }

    /// Takes in what changed under the blocks: the view, the MMU's regime, the code written, the waiting loops' stops.
    /// The whole code changed with no write to show where (a load, a power-on, more writes than the pages keep) moves
    /// the code epoch: every block stays, its pages marked, and is checked by content at its next entry
    /// (`ngfxe_xlat_arm::dispatch::Dispatcher::revalidate`); the TLB and the windows are read again.
    pub(super) fn xlat_follow(&mut self, x: &mut McuXlat) {
        let g = self.mcu_wait.stops_gen();
        if g != x.stops_gen {
            x.stops_gen = g;
            self.mcu_wait.stops(&mut x.stops);
            x.dispatcher.set_stops(&x.stops);
        }
        let f = &mut *self.fab;
        f.note_code();
        let mut flush = false;
        if f.view.generation() != x.view_gen {
            x.view_gen = f.view.generation();
            if f.view.regions() != x.shape.as_slice() {
                x.shape = f.view.regions().to_vec();
                x.regime = None;
                flush = true;
            }
        }
        let mmu = self.cpu.mmu();
        let table = |f: &Fab| mmu.table().and_then(|t| place(f, t)).map(|t| (t, t + 0x4000));
        let (d, st, regime) = (&mut x.dispatcher, &mut x.stats, &mut x.regime);
        let mut met: Vec<(u32, u32)> = Vec::new();
        if f.code.take_written(|lo, hi| met.push((lo, hi))) {
            d.revalidate();
            st.revalidations += 1;
            *regime = None;
        }
        for (lo, hi) in met {
            if table(f).is_some_and(|t| lo < t.1 && t.0 < hi) {
                *regime = None;
                continue;
            }
            st.code_writes += 1;
            addresses(f, lo, hi, |a, z| d.invalidate(a, z));
        }
        if x.regime != Some(mmu.generation()) {
            x.regime = Some(mmu.generation());
            x.stats.regimes += 1;
            x.clear_tlb();
            let w = windows(f, mmu);
            // a block rests on its own window alone, so more of them changes none
            flush |= !x
                .windows
                .iter()
                .all(|o| w.iter().any(|n| n.base <= o.base && o.end <= n.end));
            x.windows = w;
            if let Some((lo, hi)) = table(f) {
                f.code.mark(&mut f.stores, lo, hi);
            }
        }
        if flush {
            x.stats.flushes += 1;
            x.dispatcher.flush();
            x.clear_tlb();
            f.code.clear(&mut f.stores);
            if let Some((lo, hi)) = table(f) {
                f.code.mark(&mut f.stores, lo, hi);
            }
        }
        self.xlat_retag(x);
    }

    /// Marks the new blocks' code, so no TLB entry writes there.
    pub(super) fn xlat_mark(&mut self, x: &mut McuXlat) {
        let f = &mut *self.fab;
        for (lo, hi) in x.dispatcher.take_fresh_spans() {
            if let Some(at) = place(f, lo) {
                f.code.mark(&mut f.stores, at, at + (hi - lo));
            }
        }
        self.xlat_retag(x);
    }

    /// Pages newly marked: no TLB entry writes there, a window entry's write kept aside while masked neither
    /// (`super::mask`), nor the TLB with no masking's where it is kept (`mcu-lead.mask-check`).
    fn xlat_retag(&mut self, x: &mut McuXlat) {
        let code = &self.fab.code;
        if code.marks() != x.marks {
            x.marks = code.marks();
            let check = x.mode == McuXlatMode::Check;
            let into_code =
                |e: &TlbEntry| e.write != TlbEntry::NONE && code.page(e.write.wrapping_add(e.addend) as u32);
            for (i, e) in x.dispatcher.regs.tlb.iter_mut().enumerate() {
                if !(check && journal_index(i)) && into_code(e) {
                    e.write = TlbEntry::NONE;
                }
            }
            x.mask.retag_kept(&x.dispatcher.regs.tlb, |write, addend| {
                code.page(write.wrapping_add(addend) as u32)
            });
            if let Some(sh) = x.shadow.as_deref_mut() {
                for (i, e) in sh.iter_mut().enumerate() {
                    if !(check && journal_index(i)) && into_code(e) {
                        e.write = TlbEntry::NONE;
                    }
                }
            }
        }
    }

    /// A translated run from here within the count `last` (eighths of a cycle: the blocks' budget counts them).
    fn xlat_run(&mut self, x: &mut McuXlat, last: u64) -> Tried {
        let (pc, thumb) = (self.cpu.pc(), self.cpu.is_thumb());
        if x.dispatcher.cold_meet(pc, thumb) {
            x.stats.cold += 1;
            // a store's records come in meanwhile
            x.dispatcher.take_in();
            return Tried::No;
        }
        if x.dispatcher.declined(pc, thumb) {
            x.stats.declined += 1;
            return Tried::No;
        }
        if let Some(why) = self.xlat_refused() {
            x.stats.no[why] += 1;
            return Tried::No;
        }
        self.xlat_follow(x);
        let hot = match x.dispatcher.probe(pc, thumb) {
            Probe::Cold => {
                if !x.dispatcher.meet(pc, thumb) {
                    x.stats.cold += 1;
                    x.dispatcher.take_in();
                    return Tried::No;
                }
                true
            }
            Probe::Ready(..) | Probe::Unchecked(..) | Probe::Busy => false,
        };
        let r = {
            let src = NodeSrc {
                f: &self.fab,
                windows: &x.windows,
                stops: &x.stops,
            };
            x.dispatcher.collect(&src);
            if hot {
                x.dispatcher.make_hot(pc, thumb, &src).map(|r| (r, 0))
            } else {
                x.dispatcher.enter(pc, thumb, &src)
            }
        };
        self.xlat_mark(x);
        let Some((r, entry)) = r else {
            x.stats.cold += 1;
            return Tried::No;
        };
        let k = last.saturating_sub(self.cpu.count());
        if k == 0 || x.dispatcher.need(r) > k {
            x.stats.no[4] += 1;
            return Tried::No;
        }
        {
            let c = self.cpu.regs();
            let g = &mut *x.dispatcher.regs;
            g.r = c.r;
            let _ = g.set_flags(c.cpsr);
            g.pc = pc;
            g.thumb = thumb;
            g.jidx = 0;
        }
        // a run outside the lead writes through every entry as filled: the window's writes put back where a lead's
        // runs left them masked (`super::mask`)
        let check = self.fab.levers.mask_check;
        if check != 0 {
            x.shuffle_mask(check);
        }
        x.mask.unmask(&mut x.dispatcher.regs.tlb);
        if check != 0 {
            x.check_mask(false, window_range(&self.fab));
        }
        let ran = x.dispatcher.run_at(r, entry, self.fab.stores.arena_mut(x.owner), k);
        if check != 0 {
            x.shuffle_mask(check);
        }
        let n = ran.counters[0];
        x.dispatcher.ran_from(pc, thumb, n);
        let land = Landing {
            r: core::array::from_fn(|i| x.dispatcher.regs.r[i]),
            pc: ran.pc,
            thumb: ran.thumb,
            nzcv: x.dispatcher.regs.flags(),
            n,
            units: ran.counters[CYCLES],
            fold: ran.counters[FOLDS],
        };
        let touched = (ran.counters[READS], ran.counters[WRITES]);
        if x.mode == McuXlatMode::Check {
            self.xlat_check(x, &ran, &land, touched, k);
        } else if n != 0 {
            self.cpu.land(&land);
            let v = self.fab.view.counters_mut();
            v.n_reads += touched.0;
            v.n_writes += touched.1;
        }
        if ran.side() {
            x.stats.first_side += u64::from(n == 0);
            self.xlat_fill(x);
            Tried::Side
        } else if n == 0 {
            Tried::No
        } else {
            Tried::Ran
        }
    }

    /// The TLB's entry for the access a run left at; one that writes into the DSPs' window kept track of, and while
    /// masked writing nothing (`super::mask`). A fill refused changes no entry, so the window's bookkeeping stays as
    /// it is: the entry there, a window entry or not, is the same.
    pub(super) fn xlat_fill(&mut self, x: &mut McuXlat) {
        let va = x.dispatcher.regs.va;
        let i = tlb_index(va);
        if x.journal_entry(i) {
            return;
        }
        let f = &mut *self.fab;
        let mmu = self.cpu.mmu_mut();
        let read = mmu.ask(f, va, false, true);
        let write = mmu.ask(f, va, true, true);
        let Some(window) = fill(f, &mut x.dispatcher.regs.tlb, va, read, write, &mut x.stats) else {
            return;
        };
        x.shadow_fill(i);
        x.mask.filled(&mut x.dispatcher.regs.tlb, i, window);
    }
}
