// SPDX-License-Identifier: MPL-2.0

//! The batch with the translator on: the runs, the instructions between them, and what a run leaves the core.

use ngfxe_cpu_arm::arch::stretch::{Landing, Stretch};
use ngfxe_cpu_arm::{Caches as _, FIQ_LINE, IRQ_LINE, PageMmu, mode, psr};
use ngfxe_emu_core::{RunExit, RunOn, StepCrossing as _, Time};
use ngfxe_xlat::blocks::Ref;
use ngfxe_xlat::frame::{CYCLES, STEPS};
use ngfxe_xlat_arm::dispatch::Probe;
use ngfxe_xlat_arm::ti925t::guest::{FOLDS, READS, WRITES};

use crate::fabric::Needs;

use super::check::Before;
use super::look::{ANYWHERE, Met, NodeSrc, SIZE, entry, entry_at, gone, look, met, open, windows};
use super::port::{Port, Tables};
use super::*;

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

/// The reason ([`MpuXlat::why`]) that the key is one still cold.
const COLD: u8 = 10;

/// What became of the TLB's entry for an access ([`Omap1Node::xlat_fill`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    /// It is there now.
    Made,
    /// None is to be made while the context stands: a device's page, met before.
    Never,
    /// None now.
    No,
}

impl Omap1Node {
    /// The MPU's instructions that start before `limit`, as the core runs them alone, translated where they can be. With
    /// a breakpoint set, or while an instrument wants to see each access, they are the interpreter's.
    pub(crate) fn mpu_code(&mut self, limit: Time) -> RunExit {
        let alone = self.cpu.has_breakpoints() || !self.fab.plain();
        let Some(mut x) = self.mpu_xlat.take_if(|_| !alone) else {
            return RunOn::run(&mut *self.cpu, &mut *self.fab, limit);
        };
        // written by the DMA, the DSP or a debugger since the last batch
        self.fab.note_code();
        let last = self.cpu.count_by(limit);
        // the last try met a key still cold: where it goes on is likely one too, so that is asked first
        let mut cold = false;
        let exit = loop {
            if self.cpu.waiting() {
                break RunOn::run(&mut *self.cpu, &mut *self.fab, limit);
            }
            if self.cpu.count() >= last {
                break RunExit::Limit;
            }
            let tried = if cold && self.xlat_cold(&mut x) {
                Tried::No
            } else {
                self.xlat_run(&mut x, last)
            };
            cold = x.quick && x.why == COLD && matches!(tried, Tried::No);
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
                // a transfer of the run's may have moved what a device phase looks at
                Tried::Ran if self.fab.yield_after_step() => break RunExit::Yield,
                Tried::Ran => continue,
            };
            let from = (self.cpu.pc(), self.xlat_side());
            let how = self.cpu.run_stretch(&mut *self.fab, to, heads);
            if let Tried::Miss(va, ask) = tried {
                // the DSP brought to the access is no phase of the devices'
                let quiet = how != Stretch::Yield || self.fab.needs == Needs::Dsp;
                self.xlat_left(&mut x, from, va, !ask && quiet);
            }
            if let Some(va) = miss {
                self.xlat_fill(&mut x, va);
            }
            self.fab.note_code();
            if how == Stretch::Yield {
                break RunExit::Yield;
            }
        };
        self.mpu_xlat = Some(x);
        exit
    }

    /// The transfer at `pc` of side `i` left a run at `va`, and the interpreter made it: `quiet`, on a page of devices with
    /// nothing left to do for a phase. The blocks that hold it are made again where that settles how it is to be made
    /// ([`Places`]).
    fn xlat_left(&mut self, x: &mut MpuXlat, (pc, i): (u32, usize), va: u32, quiet: bool) {
        if x.mode == MpuXlatMode::Check {
            return;
        }
        let side = &mut x.sides[i];
        let d = &mut side.dispatcher;
        let far = d.is_far(pc);
        let speaks = if far {
            d.regs.tlb[tlb_index(va)].read == u64::from(va & !(SIZE - 1))
        } else {
            quiet
        };
        if speaks && side.places.left(pc, far) {
            d.set_far(pc, !far);
            x.stats.places += u64::from(!far);
            x.stats.given_up += u64::from(far);
        }
    }

    /// Which side's code runs now: User's (0) or the privileged modes' (1).
    #[inline]
    fn xlat_side(&self) -> usize {
        usize::from(self.cpu.cpsr() & psr::MODE != mode::USER)
    }

    /// Whether the key here is one still cold, its meeting counted: no run.
    #[inline]
    fn xlat_cold(&self, x: &mut MpuXlat) -> bool {
        let d = &mut x.sides[self.xlat_side()].dispatcher;
        let cold = d.cold_meet(self.cpu.pc(), self.cpu.is_thumb());
        if cold {
            x.why = COLD;
            x.stats.cold += 1;
        }
        cold
    }

    /// Why no run may start here ([`NO`]).
    #[inline]
    fn xlat_refused(&self) -> Option<usize> {
        if self.cpu.takes_interrupt() {
            Some(0)
        } else if self.cpu.lagging() {
            Some(1)
        } else {
            None
        }
    }

    /// Takes in what changed under the blocks: the MMU's tables and regime, the code written; then takes up side `i`'s
    /// context. `false`: no run may start.
    fn xlat_follow(&mut self, x: &mut MpuXlat, i: usize) -> bool {
        // what this finds may be the other side's end too
        let passed = core::mem::take(&mut x.passed);
        let f = &mut *self.fab;
        let mmu = self.cpu.mmu();
        if f.code.any_written() {
            xlat_written(f, x, self.cpu.count());
            // a page of data beside code: the interpreter's from now on
            let worn = f.code.take_worn();
            if !worn.is_empty() {
                x.ran
                    .retain(|&va| x.sides.iter().all(|s| s.place(va).is_none_or(|at| !worn.contains(&at))));
                x.worn.extend(worn);
                x.regime = None;
            }
        }
        // a block asks for a line's fetch once, by its own address
        if !self.cpu.caches().fetches_lines() || mmu.fcse() != 0 {
            x.stats.no[3] += 1;
            return false;
        }
        if let Some(at) = x.changed {
            if self.cpu.count().wrapping_sub(at) < SETTLE {
                x.stats.no[4] += 1;
                return false;
            }
            x.changed = None;
            x.regime = None;
        }
        let counts = mmu.counts();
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
        // a page of code in a domain that is closed now is code no longer
        let open = open(mmu.dacr());
        let shut = x.domains & !open;
        if shut != 0 {
            for (d, n) in x.closed.iter_mut().enumerate() {
                *n = n.saturating_add((shut >> d & 1) as u8);
            }
            x.regime = None;
        }
        if x.regime != Some(regime) {
            x.regime = Some(regime);
            x.open &= open;
            // other software: what ran before is met no more
            if x.tables != regime.1 {
                x.tables = regime.1;
                x.open = open;
                x.closed = [0; 16];
                x.ran.clear();
                x.worn.clear();
                f.code.count_none();
            }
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
            view: f.view.generation(),
            look: x.look,
        };
        let check = x.mode == MpuXlatMode::Check;
        let empty = x.sides[i].take_up(mmu.dacr(), stamp, check, &mut x.stats);
        if !check && (empty || x.quick) {
            self.xlat_bring(x, i, stamp);
        }
        let now = self.xlat_standing();
        let others = if passed.0 == now { passed.1 } else { 0 };
        x.passed = (now, others | 1 << i);
        true
    }

    /// What the checks before a run rest on, now.
    #[inline]
    fn xlat_standing(&self) -> Standing {
        Standing {
            mmu: self.cpu.mmu().standing(),
            view: self.fab.view.generation(),
            lines: self.cpu.caches().fetches_lines(),
        }
    }

    /// The block to run from here, and its entry, where the checks' last word for side `i` stands and the dispatcher's
    /// jump cache has one: what [`Omap1Node::xlat_try`] would find.
    #[inline]
    fn xlat_again(&self, x: &mut MpuXlat, i: usize, pc: u32, thumb: bool) -> Option<(Ref, u16)> {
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

    /// Whether the page of `pc`, in no window, holds code by the tables as they are now, or is code from now on because
    /// the core runs in it; asked once a page while the core's TLB stands.
    #[cold]
    fn xlat_new_code(&mut self, x: &mut MpuXlat, pc: u32) -> bool {
        let mmu = self.cpu.mmu();
        let c = mmu.counts();
        let asked = (pc >> PAGE, c.flushes + c.invalidations + c.replaced);
        let was = &mut x.asked[(pc >> PAGE) as usize % ASKED];
        if *was == asked {
            return false;
        }
        *was = asked;
        let steady = |d: usize| x.closed.get(d).is_some_and(|n| *n < CLOSINGS);
        let domains = (0..16).filter(|&d| steady(d)).fold(0, |o, d| o | 1 << d) & open(mmu.dacr());
        match met(&self.fab, mmu, domains, pc) {
            Met::Code(domain) => {
                x.open |= 1 << domain;
                true
            }
            Met::Ran(at, domain) if x.ran.len() < RAN && !x.worn.contains(&at) => {
                let va = pc & !(SIZE - 1);
                if let Err(i) = x.ran.binary_search(&va) {
                    x.ran.insert(i, va);
                }
                self.fab.code.count_writes(at);
                x.open |= 1 << domain;
                true
            }
            Met::Ran(..) | Met::None => false,
        }
    }

    /// The block to run from here on side `i`, and its entry, after every check: the key's heat, the core, what changed
    /// under the blocks, the code's pages; made where the key has just turned hot.
    fn xlat_try(&mut self, x: &mut MpuXlat, i: usize, pc: u32, thumb: bool) -> Result<(Ref, u16), Tried> {
        if self.xlat_cold(x) {
            return Err(Tried::No);
        }
        if x.sides[i].dispatcher.refused(pc, thumb) {
            x.stats.refused += 1;
            return Err(Tried::Side);
        }
        if let Some(why) = self.xlat_refused() {
            x.stats.no[why] += 1;
            return Err(Tried::Side);
        }
        x.why = 15;
        if !self.xlat_follow(x, i) {
            return Err(Tried::No);
        }
        let side = &mut x.sides[i];
        if side.place(pc).is_none() {
            x.why = 14;
            x.stats.outside += 1;
            // code the tables gained since the last look, as a program does when it is loaded: looked at before the next try,
            // which takes the other side's leave to write there too
            if self.xlat_new_code(x, pc) {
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
                arena: self.fab.stores.arena(x.owner),
                segs: &side.segs,
                windows: &side.windows,
                ran: &x.ran,
            };
            d.collect(&src);
            // the turn of the kept list's next: put off while as many are away, over whether or not one is made
            let now = self.cpu.count();
            if now.wrapping_sub(x.ahead_at) >= AHEAD_EVERY && d.in_flight() < x.ahead {
                x.ahead_at = now;
                d.ahead(&src, x.ahead);
            }
            if hot {
                d.make_hot(pc, thumb, &src).map(|r| (r, 0))
            } else {
                let windows = &ANYWHERE;
                d.enter(pc, thumb, &NodeSrc { windows, ..src })
            }
        };
        // the new blocks' code marked, so that a write there is seen
        for (lo, hi) in d.take_fresh_spans() {
            mark(&mut self.fab, &side.segs, lo, hi);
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
    fn xlat_run(&mut self, x: &mut MpuXlat, last: u64) -> Tried {
        let (pc, thumb) = (self.cpu.pc(), self.cpu.is_thumb());
        let i = self.xlat_side();
        let (r, entry) = match self.xlat_again(x, i, pc, thumb) {
            Some(b) => b,
            None => match self.xlat_try(x, i, pc, thumb) {
                Ok(b) => b,
                Err(t) => return t,
            },
        };
        let k = last.saturating_sub(self.cpu.count());
        if k == 0 || x.sides[i].dispatcher.need(r) > k {
            x.why = 13;
            x.stats.no[2] += 1;
            return Tried::No;
        }
        x.ready(&mut self.cpu);
        let before = (x.mode == MpuXlatMode::Check).then(|| Before::of(&self.cpu, &self.fab));
        let d = &mut x.sides[i].dispatcher;
        {
            let lines = self.cpu.irq_lines();
            let held = if lines.any(IRQ_LINE) { psr::I } else { 0 } | if lines.any(FIQ_LINE) { psr::F } else { 0 };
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
            g.lead = 0;
        }
        // the memories are the blocks' for the run
        let mut stores = core::mem::take(&mut self.fab.stores);
        let mut port = Port {
            cpu: &mut self.cpu,
            bus: Tables {
                fab: &mut self.fab,
                words: &x.words,
                lost: 0,
            },
            before: 0,
            moved: &mut x.moved,
            asked: 0,
            devices: x.mode == MpuXlatMode::On,
            page: &mut x.reachable,
            reached: (0, 0),
        };
        let ran = d.run_with(r, entry, stores.arena_mut(x.owner), &mut port, k);
        x.stats.waits += port.asked;
        x.stats.lost += port.bus.lost;
        x.stats.reached += port.reached.0;
        x.stats.unreached += port.reached.1;
        self.fab.stores = stores;
        x.shared(i);
        let d = &x.sides[i].dispatcher;
        let n = ran.counters[STEPS];
        let land = Landing {
            r: core::array::from_fn(|i| d.regs.r[i]),
            pc: ran.pc,
            thumb: ran.thumb,
            nzcv: d.regs.flags_x(),
            n,
            units: ran.counters[CYCLES],
            fold: ran.counters[FOLDS],
        };
        let (va, status) = (d.regs.va, (d.regs.psr, d.regs.caches));
        let touched = (ran.counters[READS], ran.counters[WRITES]);
        if let Some(before) = before {
            self.xlat_check(x, i, before, &land, status, touched);
        } else if n != 0 {
            self.cpu.land(&land);
            self.cpu.land_status(status.0, status.1);
            let v = self.fab.view.counters_mut();
            v.n_reads += touched.0;
            v.n_writes += touched.1;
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

    /// Side `i`'s context stands as of `stamp`: the entries it lacks of the pages the core's TLB is known to hold
    /// ([`Held`]), as [`Omap1Node::xlat_fill`] makes them.
    fn xlat_bring(&self, x: &mut MpuXlat, i: usize, stamp: Stamp) {
        if x.held.stamp != stamp {
            x.held.stamp = stamp;
            x.held.pages.clear();
        }
        let side = &mut x.sides[i];
        let Some(c) = side.contexts.get_mut(side.at) else {
            return;
        };
        for p in x.held.pages.iter().skip(c.brought) {
            if let Some(h) = self.cpu.mmu().lets(&p.page, i == 1).filter(|h| h.read) {
                let k = tlb_index(p.va);
                side.dispatcher.regs.tlb[k] = entry_at(&self.fab, p.va, p.at, h.write);
                c.filled.push(k as u16);
                x.stats.brought += 1;
            }
        }
        c.brought = x.held.pages.len();
    }

    /// The TLB's entry for the access at `va` a run left at, from what the core's TLB holds. A page found to have none (a
    /// device's) is kept as such while the context stands.
    fn xlat_fill(&mut self, x: &mut MpuXlat, va: u32) -> Fill {
        let i = self.xlat_side();
        let mmu = self.cpu.mmu();
        let side = &mut x.sides[i];
        let Some(c) = side.contexts.get_mut(side.at) else {
            return Fill::No;
        };
        let k = tlb_index(va);
        let page = va & !(SIZE - 1);
        // the interpreter's instruction between may have moved the regime: the next run takes up its context first
        if c.dacr != mmu.dacr() || (x.mode == MpuXlatMode::Check && journal_index(k)) {
            return Fill::No;
        }
        let none = &mut c.none[k & 63];
        if *none == (page, c.clears) {
            return Fill::Never;
        }
        let Some(held) = mmu.held_page(va, i == 1) else {
            return Fill::No;
        };
        let Some(e) = entry(&self.fab, va, held) else {
            x.stats.unmapped += 1;
            *none = (page, c.clears);
            return Fill::No;
        };
        let was = &mut side.dispatcher.regs.tlb[k];
        if *was == e {
            return Fill::No;
        }
        *was = e;
        c.filled.push(k as u16);
        x.stats.fills += 1;
        let known = x.held.pages.len();
        if known < HELD
            && x.held.pages.iter().all(|p| p.va != page)
            && let Some(p) = mmu.held_entry(va)
        {
            x.held.pages.push(HeldAt {
                va: page,
                at: e.addend.wrapping_add(e.read) as u32,
                page: p,
            });
            // this context has it
            if c.brought == known {
                c.brought += 1;
            }
        }
        Fill::Made
    }
}

impl MpuXlat {
    /// Brings both frames' words of what is ready up to date with the core's, which the interpreter moved since.
    #[inline]
    fn ready(&mut self, cpu: &mut crate::node::Mpu) {
        let [a, b] = &mut self.sides;
        let (a, b) = (&mut a.dispatcher.frame.guest.words, &mut b.dispatcher.frame.guest.words);
        if core::mem::take(&mut self.unready) {
            cpu.ready_changes(&mut |_, _| {});
            for w in [a, b] {
                for (to, from) in w.iter_mut().zip(cpu.caches().ready_words()) {
                    *to = *from;
                }
            }
            return;
        }
        cpu.ready_changes(&mut |at, word| {
            if let (Some(a), Some(b)) = (a.get_mut(at), b.get_mut(at)) {
                (*a, *b) = (word, word);
            }
        });
    }

    /// The words side `i`'s run changed, copied to the other side's frame.
    fn shared(&mut self, i: usize) {
        let [a, b] = &mut self.sides;
        let (from, to) = if i == 0 { (a, b) } else { (b, a) };
        let (from, to) = (&from.dispatcher.frame.guest.words, &mut to.dispatcher.frame.guest.words);
        for at in self.moved.drain(..).map(usize::from) {
            if let (Some(from), Some(to)) = (from.get(at), to.get_mut(at)) {
                *to = *from;
            }
        }
    }
}

/// Marks virtual `[lo, hi)`, a block's code or literals, in the arena.
pub(super) fn mark(f: &mut Fab, segs: &[Seg], lo: u32, hi: u32) {
    let mut a = lo;
    while a < hi {
        let i = segs.partition_point(|s| s.va <= a);
        let Some(s) = i.checked_sub(1).and_then(|i| segs.get(i)).filter(|s| a < s.end) else {
            return;
        };
        let z = hi.min(s.end);
        let at = s.at + (a - s.va);
        f.code.mark(&mut f.stores, at, at + (z - a));
        a = z;
    }
}

/// The code pages' writes: a block's code there dropped; the tables' words for the code compared, and with one changed
/// they are to be looked at again (`now`, the core's count).
#[cold]
fn xlat_written(f: &mut Fab, x: &mut MpuXlat, now: u64) {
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
    let arena = f.stores.arena(x.owner);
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
/// dropped. Nothing of it where the core's TLB holds a page of code otherwise ([`look::Look::stale`]).
#[cold]
fn xlat_look(f: &mut Fab, mmu: &PageMmu, x: &mut MpuXlat) {
    let mut l = look(f, mmu, x.open, &x.ran);
    x.look += 1;
    x.stats.looks += 1;
    x.stale = core::mem::take(&mut l.stale);
    if !x.stale.is_empty() {
        return;
    }
    let arena = f.stores.arena(x.owner);
    for w in &mut l.words {
        w.1 = word_at(arena, w.0);
    }
    // the pages of code watched whole, so that no block keeps a leave to write there; those that hold none any more let
    // go, before the words and the pages that stay are watched
    for &at in x.pages.iter().filter(|a| l.pages.binary_search(a).is_err()) {
        f.code.unwatch_pages(&mut f.stores, at, at + SIZE);
    }
    for r in l.pages.chunk_by(|a, b| a + SIZE == *b) {
        f.code.watch_pages(&mut f.stores, r[0], r[0] + r.len() as u32 * SIZE);
    }
    x.pages = core::mem::take(&mut l.pages);
    x.domains = l.domains;
    for &(at, _) in &l.words {
        f.code.mark(&mut f.stores, at, at + 4);
    }
    x.words = core::mem::take(&mut l.words);
    for (s, segs) in x.sides.iter_mut().zip(l.segs) {
        let gone = gone(&s.segs, &segs);
        x.stats.gone += gone.iter().map(|g| u64::from((g.1 - g.0) >> PAGE)).sum::<u64>();
        s.dispatcher.remapped(&gone);
        s.windows = windows(&segs);
        s.segs = segs;
        s.forget();
        if x.brought {
            // those in the pages that are new have no marks yet
            s.dispatcher.remark();
        }
    }
}
