// SPDX-License-Identifier: MPL-2.0

//! The stretch with the translator on: the runs, the instructions between them, and what a run leaves the core.

use ngfxe_cpu_arm::arch::stretch::Landing;
use ngfxe_cpu_arm::{PageMmu, mode, psr};
use ngfxe_xlat::blocks::Ref;
use ngfxe_xlat::frame::CYCLES;
use ngfxe_xlat_arm::dispatch::Probe;
use ngfxe_xlat_arm::ti925t::guest::{FOLDS, READS, WRITES};

use super::check::Left;
use super::look::{NodeSrc, entry, gone, is_code, look, shape, stops};
use super::*;
use crate::node::stretch::End;

/// What a try did.
enum Tried {
    /// No run: the interpreter goes on to the next branch's target.
    No,
    /// A run, or none, to an instruction that is the interpreter's.
    Side,
    /// A run to its budget or to a place with no block ready.
    Ran,
    /// As `Side`, at an access whose page the TLB does not hold; with `true` the page is looked at again after the
    /// instruction.
    Miss(u32, bool),
}

/// What became of the TLB's entry for an access ([`Wd2Node::xlat_fill`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    /// It is there now.
    Made,
    /// None is to be made while the context stands: a device's page, met before.
    Never,
    /// None now.
    No,
}

impl Wd2Node {
    /// The MCU's instructions to count `last`, as [`Wd2Node::run_long`] runs them, translated where they can be: no block
    /// holds an instruction at a breakpoint. While a die that holds blocks programs or erases they are the interpreter's:
    /// it answers its reads itself then, not with the array, until an access or its time ends that, and either ends the
    /// stretch.
    pub(crate) fn mcu_code(&mut self, last: u64) -> End {
        let fab = &self.fab;
        let take = |x: &mut Box<McuXlat>| {
            let answers = x.dies_answer(fab);
            x.stats.no[5] += u64::from(!answers);
            answers
        };
        if fab.lead.busy && !fab.levers.lead_blocks {
            return self.run_long(last, false);
        }
        let Some(mut x) = self.mcu_xlat.take_if(take) else {
            return self.run_long(last, false);
        };
        let how = loop {
            let tried = self.xlat_run(&mut x, last);
            if let Some(m) = &mut x.sites {
                let at = match tried {
                    Tried::No => Some((x.why, last.wrapping_sub(self.cpu.count()).min(99) as u32)),
                    Tried::Side => Some((2, 0)),
                    Tried::Miss(va, _) => Some((0, va)),
                    Tried::Ran => None,
                };
                if let Some((k, va)) = at {
                    let pc = self.cpu.pc() | u32::from(self.cpu.is_thumb());
                    *m.entry((k, pc, va)).or_insert(0) += 1;
                }
            }
            let one = last.min(self.cpu.count() + 1);
            let (to, heads, miss) = match tried {
                Tried::No => (last, true, None),
                Tried::Side => (one, false, None),
                Tried::Miss(va, ask) => (one, false, ask.then_some(va)),
                Tried::Ran if self.cpu.count() < last => continue,
                Tried::Ran => break End::Steps,
            };
            let how = self.run_long(to, heads);
            if let Some(va) = miss {
                self.xlat_fill(&mut x, va);
            }
            self.fab.note_code();
            match how {
                End::Head => {}
                End::Steps if self.cpu.count() < last => {}
                how => break how,
            }
        };
        self.mcu_xlat = Some(x);
        how
    }

    /// Which side's code runs now: User's (0) or the privileged modes' (1).
    #[inline]
    fn xlat_side(&self) -> usize {
        usize::from(self.cpu.cpsr() & psr::MODE != mode::USER)
    }

    /// Why no run may start here ([`NO`]).
    pub(super) fn xlat_refused(&self) -> Option<usize> {
        if self.cpu.takes_interrupt() {
            Some(0)
        } else if self.cpu.lagging() {
            Some(1)
        } else {
            None
        }
    }

    /// Takes in what changed under the blocks: the breakpoints, the view, the MMU's tables and regime, the code written;
    /// then takes up side `i`'s context. `false`: no run may start.
    fn xlat_follow(&mut self, x: &mut McuXlat, i: usize) -> bool {
        // what this finds may be the other side's end too
        let passed = core::mem::take(&mut x.passed);
        let d = &mut x.sides[i].dispatcher;
        if d.stops().len() != 2 * self.stops.len() || !d.stops().iter().step_by(2).eq(&self.stops) {
            d.set_stops(&stops(&self.stops));
        }
        let f = &mut *self.fab;
        let mmu = self.cpu.mmu();
        let counts = mmu.counts();
        if f.code.any_written() {
            xlat_written(f, x, self.cpu.count());
        }
        if f.view.generation() != x.view_gen {
            x.view_gen = f.view.generation();
            x.moves += u64::from(x.dies.follow(f));
            if !shape(f).eq(x.shape.iter().copied()) {
                x.shape = shape(f).collect();
                x.regime = None;
            }
        }
        if let Some(at) = x.changed {
            if self.cpu.count().wrapping_sub(at) < SETTLE {
                x.stats.no[4] += 1;
                return false;
            }
            x.changed = None;
            x.regime = None;
        }
        let regime = (mmu.control(), mmu.ttb(), mmu.fcse());
        let dropped = counts.invalidations + counts.replaced;
        if !x.stale.is_empty() {
            let at = (counts.flushes + dropped, regime);
            if x.stale_at != at {
                x.stale_at = at;
                x.stale.retain(|(va, p)| mmu.holds_other(*va, p));
            }
            if !x.stale.is_empty() {
                x.stats.no[4] += 1;
                return false;
            }
            x.regime = None;
        }
        if x.regime != Some(regime) {
            x.regime = Some(regime);
            xlat_look(f, mmu, x);
            if !x.stale.is_empty() {
                x.stale_at = (counts.flushes + dropped, regime);
                x.stats.no[4] += 1;
                return false;
            }
        }
        let stamp = Stamp {
            flushes: counts.flushes,
            dropped,
            view: x.moves,
            look: x.look,
            fcse: regime.2,
        };
        let ok = x.sides[i].take_up(mmu.dacr(), stamp, &x.dies, x.mode == McuXlatMode::Check, &mut x.stats);
        if !ok {
            x.stats.no[3] += 1;
        } else {
            let now = self.xlat_standing();
            let others = if passed.0 == now { passed.1 } else { 0 };
            x.passed = (now, others | 1 << i);
        }
        ok
    }

    /// What the checks before a run rest on, now.
    #[inline]
    fn xlat_standing(&self) -> Standing {
        Standing {
            mmu: self.cpu.mmu().standing(),
            view: self.fab.view.generation(),
        }
    }

    /// The block to run from here, and its entry, where the checks' last word for side `i` stands and the dispatcher's
    /// jump cache has one: what [`Wd2Node::xlat_try`] would find. The cache has none at a breakpoint.
    #[inline]
    fn xlat_again(&self, x: &mut McuXlat, i: usize, pc: u32, thumb: bool) -> Option<(Ref, u16)> {
        if x.passed.1 >> i & 1 == 0
            || self.fab.code.any_written()
            || x.passed.0 != self.xlat_standing()
            || self.xlat_refused().is_some()
        {
            return None;
        }
        let r = x.sides[i].dispatcher.again(pc, thumb)?;
        x.stats.again += 1;
        Some(r)
    }

    /// Whether the page of `pc`, in no window, holds code by the tables as they are now; asked once a page while the
    /// core's TLB stands.
    #[cold]
    fn xlat_new_code(&self, x: &mut McuXlat, i: usize, pc: u32) -> bool {
        let mmu = self.cpu.mmu();
        let c = mmu.counts();
        let asked = (pc >> PAGE, c.flushes + c.invalidations + c.replaced);
        let was = &mut x.asked[(pc >> PAGE) as usize % ASKED];
        *was != asked && {
            *was = asked;
            is_code(&self.fab, mmu, x.nor_domains, i, pc)
        }
    }

    /// The block to run from here on side `i`, and its entry, after every check: the key's heat, the core, what changed
    /// under the blocks, the code's pages; made where the key has just turned hot.
    fn xlat_try(&mut self, x: &mut McuXlat, i: usize, pc: u32, thumb: bool) -> Result<(Ref, u16), Tried> {
        {
            let d = &mut x.sides[i].dispatcher;
            if d.cold_meet(pc, thumb) {
                x.why = 10;
                x.stats.cold += 1;
                return Err(Tried::No);
            }
            if d.refused(pc, thumb) {
                x.stats.refused += 1;
                return Err(Tried::Side);
            }
        }
        if let Some(why) = self.xlat_refused() {
            x.stats.no[why] += 1;
            return Err(Tried::Side);
        }
        // the dispatcher keeps a stop out of a block's middle; a block may start there, and none is entered
        if self.stops.contains(&pc) {
            x.why = 18;
            return Err(Tried::No);
        }
        x.why = 15;
        let ok = self.xlat_follow(x, i);
        if !ok {
            return Err(Tried::No);
        }
        let side = &mut x.sides[i];
        if side.place(pc).is_none() {
            x.why = 14;
            x.stats.outside += 1;
            // code the tables gained since the last look, as a program does when it is loaded: looked at before the next try,
            // which takes the other side's leave to write there too
            if self.xlat_new_code(x, i, pc) {
                x.passed = Default::default();
                x.regime = None;
            }
            return Err(Tried::No);
        }
        let d = &mut side.dispatcher;
        let hot = match d.probe(pc, thumb) {
            Probe::Cold => {
                if !d.meet(pc, thumb) {
                    x.why = 11;
                    x.stats.cold += 1;
                    return Err(Tried::No);
                }
                true
            }
            Probe::Ready(..) | Probe::Unchecked(..) | Probe::Busy => false,
        };
        let r = {
            let src = NodeSrc {
                arena: self.fab.mem.stores.arena(x.owner),
                segs: &side.segs,
                stops: &self.stops,
                windows: &side.windows,
                ram: &x.ram,
            };
            d.collect(&src);
            // the turn of the kept list's next: put off while as many are away, over whether or not one is made
            let now = self.cpu.count();
            if now.wrapping_sub(x.ahead_at) >= AHEAD_EVERY && d.in_flight() < AHEAD {
                x.ahead_at = now;
                d.ahead(&src, AHEAD);
            }
            if hot {
                d.make_hot(pc, thumb, &src).map(|r| (r, 0))
            } else {
                d.enter(pc, thumb, &src)
            }
        };
        // the new blocks' code marked, so that a write there is seen
        let mut dies = x.coded;
        for (lo, hi) in d.take_fresh_spans() {
            dies |= mark(&mut self.fab, &side.segs, lo, hi);
        }
        if dies != x.coded {
            x.coded = dies;
            if !x.dies_answer(&self.fab) {
                x.why = 17;
                return Err(Tried::No);
            }
        }
        r.ok_or_else(|| {
            x.why = 12;
            x.stats.cold += 1;
            if x.sides[i].dispatcher.refused(pc, thumb) {
                Tried::Side
            } else {
                Tried::No
            }
        })
    }

    /// A translated run from here within the count `last` (eighths of a cycle: the blocks' budget counts them).
    fn xlat_run(&mut self, x: &mut McuXlat, last: u64) -> Tried {
        let (pc, thumb) = (self.cpu.pc(), self.cpu.is_thumb());
        let i = self.xlat_side();
        let (r, entry) = match self.xlat_again(x, i, pc, thumb) {
            Some(b) => b,
            None => match self.xlat_try(x, i, pc, thumb) {
                Ok(b) => b,
                Err(t) => return t,
            },
        };
        let d = &mut x.sides[i].dispatcher;
        let lines = self.cpu.irq_lines();
        let held = if lines.any(ngfxe_cpu_arm::IRQ_LINE) { psr::I } else { 0 }
            | if lines.any(ngfxe_cpu_arm::FIQ_LINE) { psr::F } else { 0 };
        let k = last.saturating_sub(self.cpu.count());
        if k == 0 || d.need(r) > k {
            x.why = 13;
            x.stats.no[2] += 1;
            return Tried::No;
        }
        // ahead of the DSP the blocks note what they write; the lockstep's runs are undone, and the interpreter notes it
        // ([`crate::lead`])
        debug_assert!(!self.fab.lead.dead, "nothing runs once the MCU has to be set back");
        let led = self.fab.lead.on && x.mode != McuXlatMode::Check;
        {
            let c = self.cpu.regs();
            let g = &mut *d.regs;
            g.r = c.r;
            g.set_flags_x(c.cpsr);
            g.psr = c.cpsr & 0x0FFF_FFFF & !psr::T;
            g.held = held;
            g.caches = 0;
            g.pc = pc;
            g.thumb = thumb;
            g.jidx = 0;
            g.lead = u32::from(led);
        }
        let ran = d.run_at(r, entry, self.fab.mem.stores.arena_mut(x.owner), k);
        let n = ran.counters[0];
        if led {
            x.noted(&mut self.fab, i, n);
        }
        let d = &x.sides[i].dispatcher;
        let land = Landing {
            r: core::array::from_fn(|i| d.regs.r[i]),
            pc: ran.pc,
            thumb: ran.thumb,
            nzcv: d.regs.flags_x(),
            n,
            units: ran.counters[CYCLES],
            fold: ran.counters[FOLDS],
        };
        let va = d.regs.va;
        let left = Left {
            land,
            status: (d.regs.psr, d.regs.caches),
            touched: (ran.counters[READS], ran.counters[WRITES]),
        };
        if x.mode == McuXlatMode::Check {
            self.xlat_check(x, i, &ran, &left, k);
        } else if n != 0 {
            self.cpu.land(&left.land);
            self.cpu.land_status(left.status.0, left.status.1);
            let v = self.fab.view.counters_mut();
            v.n_reads += left.touched.0;
            v.n_writes += left.touched.1;
        }
        if ran.side() {
            x.stats.first_side += u64::from(n == 0);
            match self.xlat_fill(x, va) {
                Fill::Made => {
                    x.stats.retried += 1;
                    Tried::Ran
                }
                f => Tried::Miss(va, f == Fill::No),
            }
        } else if n == 0 {
            x.why = 16;
            Tried::No
        } else {
            Tried::Ran
        }
    }

    /// The TLB's entry for the access at `va` a run left at, from what the core's TLB holds. A page found to have none (a
    /// device's) is kept as such while the context stands.
    fn xlat_fill(&mut self, x: &mut McuXlat, va: u32) -> Fill {
        let i = self.xlat_side();
        let check = x.mode == McuXlatMode::Check;
        let mmu = self.cpu.mmu();
        let side = &mut x.sides[i];
        let Some(c) = side.contexts.get_mut(side.at) else {
            return Fill::No;
        };
        let k = tlb_index(va);
        let tag = va & !0xFFF;
        let none = &mut c.none[k & 63];
        // the interpreter's instruction between may have moved the regime: the next run takes up its context first
        if c.dacr != mmu.dacr() || (check && journal_index(k)) {
            return Fill::No;
        }
        if *none == (tag, c.clears) {
            return Fill::Never;
        }
        let Some(held) = mmu.held_page(va, i == 1) else {
            return Fill::No;
        };
        let Some(e) = entry(&self.fab, va, held) else {
            x.stats.unmapped += 1;
            *none = (tag, c.clears);
            return Fill::No;
        };
        let die = x.dies.of(e.read.wrapping_add(e.addend) as u32);
        // a die that was busy when the context was taken up and answers with the array since: its entries wait for the
        // next run, as one made now would stay if the die were busy again by then (nothing would have changed for it)
        if die.is_some_and(|d| c.direct >> d & 1 == 0) {
            return Fill::No;
        }
        let was = &mut side.dispatcher.regs.tlb[k];
        if *was == e {
            return Fill::No;
        }
        *was = e;
        let bit = 1 << (k % 64);
        if die.is_some() {
            c.nor[k / 64] |= bit;
        } else {
            c.nor[k / 64] &= !bit;
        }
        x.stats.fills += 1;
        Fill::Made
    }
}

impl McuXlat {
    /// What side `i`'s run of `insns` instructions wrote ahead of the DSP, oldest first, into the lead's journal
    /// ([`crate::lead`]). A write's place is its TLB entry's, which no run changes; the one it left at is filled after this.
    /// One to a page that reads alone was not made.
    fn noted(&mut self, f: &mut Fab, i: usize, insns: u64) {
        let regs = &mut *self.sides[i].dispatcher.regs;
        let n = core::mem::take(&mut regs.jidx) as usize * JENTRY as usize;
        let l = &mut *f.lead;
        l.stats.blocks += 1;
        l.stats.insns += insns;
        debug_assert_eq!(self.owner, f.mem.owner(), "the lead's journal is of the MCU's arena");
        let Some(entries) = f.mem.stores.arena(self.owner).get(JPHYS..JPHYS + n) else {
            return;
        };
        for e in entries.chunks_exact(JENTRY as usize) {
            let &[a, b, c, d, o0, o1, o2, o3, w, ..] = e else {
                return;
            };
            let va = u32::from_le_bytes([a, b, c, d]);
            let t = &regs.tlb[tlb_index(va)];
            if t.write == u64::from(va & !0xFFF) {
                l.journal
                    .made(t.addend.wrapping_add(u64::from(va)) as u32, w, [o0, o1, o2, o3]);
                l.stats.noted += 1;
            }
        }
    }
}

/// Marks virtual `[lo, hi)`, a block's code or literals, in the arena; the dies it lies in, a bit each.
fn mark(f: &mut Fab, segs: &[Seg], lo: u32, hi: u32) -> u8 {
    let mut dies = 0;
    let mut a = lo;
    while a < hi {
        let Some(s) = segs
            .partition_point(|s| s.va <= a)
            .checked_sub(1)
            .and_then(|i| segs.get(i))
            .filter(|s| a < s.end)
        else {
            return dies;
        };
        let z = hi.min(s.end);
        let at = s.at + (a - s.va);
        for (k, n) in f.d.nor.iter().enumerate() {
            if f.code
                .place(n.nor.store())
                .is_some_and(|(o, len)| at.wrapping_sub(o) < len)
            {
                dies |= 1 << k;
            }
        }
        f.code.mark(&mut f.mem.stores, at, at + (z - a));
        a = z;
    }
    dies
}

/// The code pages' writes: a block's code there dropped; the tables' words for the code compared, and with one changed
/// they are to be looked at again (`now`, the core's count).
#[cold]
fn xlat_written(f: &mut Fab, x: &mut McuXlat, now: u64) {
    let mut met: Vec<(u32, u32)> = Vec::new();
    if f.code.take_written(|lo, hi| met.push((lo, hi))) {
        for s in &mut x.sides {
            s.dispatcher.revalidate();
        }
        x.stats.revalidations += 1;
        met.push((0, ARENA as u32));
    } else {
        for &(lo, hi) in &met {
            let mut code = false;
            for s in &mut x.sides {
                for g in &s.segs {
                    let (a, z) = (lo.max(g.at), hi.min(g.at + (g.end - g.va)));
                    if a < z {
                        s.dispatcher.invalidate(g.va + (a - g.at), g.va + (z - g.at));
                        code = true;
                    }
                }
            }
            x.stats.code_writes += u64::from(code);
        }
    }
    let arena = f.mem.stores.arena(x.owner);
    for (lo, hi) in met {
        let from = x.words.partition_point(|w| w.0 + 4 <= lo);
        for w in x.words[from..].iter().take_while(|w| w.0 < hi) {
            x.stats.table_writes += 1;
            if word_at(arena, w.0) != w.1 {
                x.stats.remaps += 1;
                x.changed = Some(now);
            }
        }
    }
}

fn word_at(arena: &[u8], at: u32) -> u32 {
    arena
        .get(at as usize..at as usize + 4)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

/// Looks at the tables again: the windows, the words that make them, and the blocks of pages no longer mapped alike
/// dropped. Nothing of it where the core's TLB holds a page of code otherwise ([`Look::stale`]).
#[cold]
fn xlat_look(f: &mut Fab, mmu: &PageMmu, x: &mut McuXlat) {
    let mut l = look(f, mmu);
    x.look += 1;
    x.stats.looks += 1;
    x.stale = core::mem::take(&mut l.stale);
    if !x.stale.is_empty() {
        return;
    }
    let arena = f.mem.stores.arena(x.owner);
    for w in &mut l.words {
        w.1 = word_at(arena, w.0);
    }
    // the RAM's pages of code watched whole, so that no block keeps a leave to write there; those that hold none any more
    // let go, before the words and the pages that stay are watched
    let size = 1 << PAGE;
    for &at in x.ram.iter().filter(|a| l.ram.binary_search(a).is_err()) {
        f.code.unwatch_pages(&mut f.mem.stores, at, at + size);
    }
    for r in l.ram.chunk_by(|a, b| a + size == *b) {
        f.code.watch_pages(&mut f.mem.stores, r[0], r[r.len() - 1] + size);
    }
    x.ram = core::mem::take(&mut l.ram);
    x.nor_domains = l.nor_domains;
    for &(at, _) in &l.words {
        f.code.mark(&mut f.mem.stores, at, at + 4);
    }
    x.words = core::mem::take(&mut l.words);
    for i in 0..2 {
        let windows = l.windows(i);
        let s = &mut x.sides[i];
        let gone = gone(&s.segs, &l.segs[i]);
        x.stats.gone += gone.iter().map(|g| u64::from((g.1 - g.0) >> PAGE)).sum::<u64>();
        s.dispatcher.remapped(&gone);
        s.segs = core::mem::take(&mut l.segs[i]);
        s.windows = windows;
        s.domains = l.domains[i];
        s.forget();
    }
}
