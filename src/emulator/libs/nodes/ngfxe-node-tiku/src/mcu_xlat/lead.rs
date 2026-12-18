// SPDX-License-Identifier: MPL-2.0

//! A translated run inside the MCU's lead (`crate::mcu_lead`, the switch `mcu-lead.xlat`): its blocks journal every
//! write (`ngfxe_xlat_arm::ti925t::guest::Regs::lead`), the lead's set-back's need; the node drains the journal into the
//! lead's before the TLB's next fill, as the lockstep reads its own (`check`): a write's place through the TLB entry
//! the run found, which no run changes.
//!
//! The journal's pages are in the TLB for the run only; the entries that write into the SDRAM the DSPs' window shows
//! write nothing for it (`super::mask`), so such a store leaves to the interpreter, whose watch refuses it.

use ngfxe_cpu_arm::arch::stretch::Landing;
use ngfxe_xlat::frame::CYCLES;
use ngfxe_xlat_arm::dispatch::Probe;
use ngfxe_xlat_arm::ti925t::guest::{FOLDS, JENTRY, JHOP, READS, WRITES};

use super::source::{NodeSrc, window_range};
use super::*;

/// What a lead run did.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct LeadRun {
    /// Its instructions.
    pub(crate) insns: u64,
    /// It left at a side exit: the next instruction is the interpreter's.
    pub(crate) side: bool,
}

impl TikuNode {
    /// A translated run in the lead from here, within the count `end`: its writes go to the lead's journal. `None`: no
    /// run (no block ready, refused or too short), the interpreter goes on.
    pub(crate) fn xlat_lead_run(&mut self, x: &mut McuXlat, end: u64) -> Option<LeadRun> {
        let (pc, thumb) = (self.cpu.pc(), self.cpu.is_thumb());
        if x.dispatcher.cold_meet(pc, thumb) {
            x.stats.cold += 1;
            return None;
        }
        if x.dispatcher.declined(pc, thumb) {
            x.stats.declined += 1;
            return None;
        }
        if let Some(why) = self.xlat_refused() {
            x.stats.no[why] += 1;
            return None;
        }
        self.xlat_follow(x);
        let hot = match x.dispatcher.probe(pc, thumb) {
            Probe::Cold => {
                if !x.dispatcher.meet(pc, thumb) {
                    x.stats.cold += 1;
                    return None;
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
            return None;
        };
        let k = end.saturating_sub(self.cpu.count());
        if k == 0 || x.dispatcher.need(r) > k {
            x.stats.no[4] += 1;
            return None;
        }
        {
            let c = self.cpu.regs();
            let g = &mut *x.dispatcher.regs;
            g.r = c.r;
            let _ = g.set_flags(c.cpsr);
            g.pc = pc;
            g.thumb = thumb;
            g.jidx = 0;
            g.lead = 1;
        }
        let levers = &self.fab.levers;
        let (lazy, check) = (levers.lazy_mask, levers.mask_check);
        let window = window_range(&self.fab);
        x.lead_tlb(true, lazy, (check, window));
        let ran = x.dispatcher.run_at(r, entry, self.fab.stores.arena_mut(x.owner), k);
        x.lead_tlb(false, lazy, (check, window));
        if check != 0 {
            x.shuffle_mask(check);
        }
        x.dispatcher.regs.lead = 0;
        let n = ran.counters[0];
        x.dispatcher.ran_from(pc, thumb, n);
        self.lead_drain(x);
        if n != 0 {
            self.cpu.land(&Landing {
                r: core::array::from_fn(|i| x.dispatcher.regs.r[i]),
                pc: ran.pc,
                thumb: ran.thumb,
                nzcv: x.dispatcher.regs.flags(),
                n,
                units: ran.counters[CYCLES],
                fold: ran.counters[FOLDS],
            });
            let v = self.fab.view.counters_mut();
            v.n_reads += ran.counters[READS];
            v.n_writes += ran.counters[WRITES];
        }
        let side = ran.side();
        if side {
            x.stats.first_side += u64::from(n == 0);
            self.xlat_fill(x);
        }
        let s = &mut self.mcu_lead.stats;
        s.xlat_runs += 1;
        s.xlat_insns += n;
        Some(LeadRun { insns: n, side })
    }

    /// The lead run's journal, oldest first: each write into the lead's journal at its store's place, the hop records a
    /// check's blocks write passed over.
    fn lead_drain(&mut self, x: &mut McuXlat) {
        let j = core::mem::take(&mut x.dispatcher.regs.jidx);
        let f = &mut *self.fab;
        let (stores, journal) = (&f.stores, &mut f.watch.journal);
        let Some(parts) = stores.arena_of(x.owner).map(|a| &a.parts) else {
            return;
        };
        let a = stores.arena(x.owner);
        let word = |o: usize| {
            a.get(o..o + 4)
                .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let (mut k, mut writes) = (0u32, 0u64);
        while k < j {
            let e = JPHYS + (JENTRY * k) as usize;
            let w = word(e + 8);
            if w == 0 {
                k += JHOP;
                continue;
            }
            let va = word(e);
            let at = x.dispatcher.regs.tlb[tlb_index(va)].addend.wrapping_add(u64::from(va)) as usize;
            if let Some(&(store, base, _)) = parts.iter().find(|p| at.wrapping_sub(p.1) < p.2) {
                journal.push(crate::mcu_lead::Undo::of(
                    store,
                    (at - base) as u32,
                    w as u8,
                    word(e + 4),
                ));
                writes += 1;
            }
            k += 1;
        }
        self.mcu_lead.stats.xlat_writes += writes;
    }
}

impl McuXlat {
    /// A lead run's TLB (`on`), and the TLB after it: the entries that write into the DSPs' window writing nothing
    /// (masked where they are not, `super::mask`), and left so after the run with `lazy` (`mcu-lead.lazy-mask`; else
    /// put back as it ends); the journal's pages there for the run alone, over the masked TLB. With `check`
    /// (`mcu-lead.mask-check`'s seed, 0: off), the masking turned at random first and the TLB the run sees checked
    /// against the TLB with no masking, the window being the arena's `check.1`.
    fn lead_tlb(&mut self, on: bool, lazy: bool, check: (u64, (u64, u64))) {
        if on {
            if check.0 != 0 {
                self.shuffle_mask(check.0);
            }
            self.mask.mask(&mut self.dispatcher.regs.tlb);
            if check.0 != 0 {
                self.check_mask(true, check.1);
            }
            self.lead_journal(true);
        } else {
            self.lead_journal(false);
            if !lazy {
                self.mask.unmask(&mut self.dispatcher.regs.tlb);
            }
        }
    }
}
