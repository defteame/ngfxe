// SPDX-License-Identifier: MPL-2.0

//! The translated run, from the refusals at a step's top to the core's landing, and a check set pending.

use super::source::{NodeSrc, fill, get, put};
use super::*;
use ngfxe_subsys_lead3::instance::MCU_SPACE;

impl UppNode {
    /// Why no translated run may start at this step's top (an index into [`NO`]); `wait`: the waiting loop's
    /// recognition runs in this batch.
    fn xlat_refused(&mut self, wait: bool) -> Option<usize> {
        if self.lle.is_some() && self.agents[1].domain.gate.is_open() {
            return Some(0);
        }
        if (wait && self.mcu_wait.recording()) || self.fab.watch.on {
            return Some(1);
        }
        self.xlat_refused_by(Fab::lines)
    }

    /// Reasons 2–9 of [`UppNode::xlat_refused`]. `lines` reads the interrupt lines: the cache's reader at a run's top,
    /// one that leaves the cache alone at a hop's check.
    #[inline(always)]
    pub(super) fn xlat_refused_by(&mut self, lines: impl FnOnce(&mut Fab) -> (bool, bool)) -> Option<usize> {
        // 2-6: the lead's reasons too
        if let Err(why) = self.mcu_may_run_alone(false, lines) {
            return Some(why);
        }
        let cpsr = self.cpu.cpsr();
        let b = self.cpu.binding();
        if b.trip.c_taint {
            return Some(7);
        }
        let c = self.cpu.core();
        if c.cycles >= c.next_event || c.cycles < 0 {
            return Some(8);
        }
        if cpsr & 0x0FFF_FF00 != 0 || cpsr & (psr::N | psr::Z) == psr::N | psr::Z {
            return Some(9);
        }
        None
    }

    /// Whether the core's fetch window at `pc` is the view's region with its wait states as they stand, and its two
    /// prefetched words are memory's. mGBA keeps a window's wait states from when it was entered and executes a word it
    /// fetched before a store changed it; a block uses the view's.
    pub(super) fn xlat_window_ok(&self, pc: u32, src: &NodeSrc<'_>) -> bool {
        let Some(w) = self.cpu.fetch_region() else { return false };
        let f = &*self.fab;
        let Some(i) = f.view.fetch_region(pc) else { return false };
        let Some(r) = f.view.region(i) else { return false };
        if w.id != u32::from(i) || w.waits != WaitStates::from_ws(r.ws) {
            return false;
        }
        let c = self.cpu.core();
        if self.cpu.is_thumb() {
            c.prefetch[0] == u32::from(src.code16(pc)) && c.prefetch[1] == u32::from(src.code16(pc.wrapping_add(2)))
        } else {
            c.prefetch[0] == src.code32(pc) && c.prefetch[1] == src.code32(pc.wrapping_add(4))
        }
    }

    /// A translated run from this step's top, within `until_step`; `n` counts the steps. `false` when none may start or
    /// is ready, and the batch runs the step. `WAIT`: the waiting loop's recognition runs in this batch.
    pub(crate) fn mcu_xlat_step<const WAIT: bool>(&mut self, until_step: u64, n: &mut u64) -> bool {
        // a key counted but not yet hot: count the meeting only (most tries)
        if let Some(x) = self.mcu_xlat.as_deref_mut()
            && !x.paused
            && x.pending.is_none()
        {
            let (pc, thumb) = (self.cpu.exec_pc(), self.cpu.is_thumb());
            if x.dispatcher.cold_meet(pc, thumb) {
                x.stats.cold += 1;
                // a store's records come in meanwhile
                x.dispatcher.take_in();
                return false;
            }
            // a declined key (its runs short): the interpreter runs it
            if x.dispatcher.declined(pc, thumb) {
                x.stats.declined += 1;
                return false;
            }
        }
        let Some(mut x) = self.mcu_xlat.take() else {
            return false;
        };
        let r = if x.paused {
            false
        } else {
            self.xlat_run::<WAIT>(&mut x, until_step, n)
        };
        self.mcu_xlat = Some(x);
        r
    }

    /// Takes in code writes, view changes and the waiting loop's stops before a run, dropping the blocks they reach.
    ///
    /// Where code may have changed with no write to show where -- a load or a power-on (everything owed: a write over
    /// the whole space), the pages dropped whole (a switch, an instrument's bus, more ranges than they keep), a region
    /// changed (the NOR's burst wait states as the boot sets them, a load of another view) -- the code epoch moves: the
    /// blocks stay, each checked by content, windows and seen instructions at its next entry
    /// (`ngfxe_xlat_arm::dispatch::Dispatcher::revalidate`), their pages marked again where the marks went, and the TLB
    /// empties.
    fn xlat_follow(&mut self, x: &mut McuXlat) {
        // before a block runs, the code pages take the DSP's writes to MCU code that agent 1's last run still owes
        if self.fab.dsp.is_some() {
            self.fab.hand_arm_code(&mut self.cpu);
        }
        // the view moved: the blocks are checked again only if a region changed (the NOR window's round trip to MMIO
        // around a program or erase keeps them, as no run starts while the die is busy)
        let mut moved = false;
        if self.fab.view.generation() != x.view_gen {
            x.view_gen = self.fab.view.generation();
            if self.fab.view.regions() != x.shape.as_slice() {
                x.shape = self.fab.view.regions().to_vec();
                moved = true;
            }
        }
        let d = &mut x.dispatcher;
        let mut n = 0u64;
        let whole = self.cpu.take_code_writes(|r| {
            // everything owed (a load, a power-on): no write, the whole space
            if r.start == MCU_SPACE.start && r.end >= MCU_SPACE.end {
                moved = true;
                return;
            }
            let hi = r.end.min(u64::from(u32::MAX)) as u32;
            d.invalidate(r.start as u32, hi);
            n += 1;
        });
        x.stats.code_writes += n;
        if whole {
            // the marks went with the pages: every live block's are marked again (`xlat_mark`)
            x.dispatcher.remark();
        }
        if whole || moved {
            x.dispatcher.revalidate();
            x.clear_tlb();
            x.stats.revalidations += 1;
            // blocks kept across a load run before the start too
            x.carried |= !x.dispatcher.is_empty();
        }
        // a bank changed hands: the pages the TLB maps of it are the MCU's own no longer, or are now
        let banks = self.fab.held_banks();
        if banks != x.banks {
            x.banks = banks;
            x.clear_tlb();
        }
        x.retag(&self.cpu);
        let g = self.mcu_wait.stops_gen();
        if g != x.stops_gen {
            x.stops_gen = g;
            self.mcu_wait.stops(&mut x.stop_buf);
            x.dispatcher.set_stops(&x.stop_buf);
            x.stats.stop_sets += 1;
        }
    }

    /// Marks the new blocks' pages as code, so no TLB entry writes there: each span plus the two prefetched words after
    /// it (a store there falls to the interpreter, which then executes what it prefetched).
    fn xlat_mark(&mut self, x: &mut McuXlat) {
        for (lo, hi) in x.dispatcher.take_fresh_spans() {
            self.cpu.mark_code(ngfxe_emu_core::AddrRange {
                start: u64::from(lo),
                end: u64::from(hi) + 8,
            });
        }
        x.retag(&self.cpu);
    }

    fn xlat_run<const WAIT: bool>(&mut self, x: &mut McuXlat, until_step: u64, n: &mut u64) -> bool {
        // the census (when on): the device phase that followed a run using its whole budget
        if x.stats.budget_end {
            x.stats.budget_end = false;
            let ph = self.fab.runs.phase;
            match x.stats.after_budget.iter_mut().find(|e| e.0 == ph) {
                Some(e) => e.1 += 1,
                None => x.stats.after_budget.push((ph, 1)),
            }
        }
        if x.pending.is_some() {
            x.stats.no[12] += 1;
            return false;
        }
        if let Some(why) = self.xlat_refused(WAIT) {
            x.stats.no[why] += 1;
            return false;
        }
        let pc = self.cpu.exec_pc();
        let thumb = self.cpu.is_thumb();
        // a cold key (no block, none being made) only has its meeting counted, from the start on (before it only
        // carried blocks run)
        let hot = match x.dispatcher.probe(pc, thumb) {
            Probe::Cold => {
                if self.fab.cx.steps < x.start || !x.dispatcher.meet(pc, thumb) {
                    x.stats.cold += 1;
                    x.dispatcher.take_in();
                    return false;
                }
                true
            }
            Probe::Ready(..) | Probe::Unchecked(..) | Probe::Busy => false,
        };
        self.xlat_follow(x);
        let (r, ok) = {
            // the waiting loop's stops, as the dispatcher last took them
            let stops = core::mem::take(&mut x.stop_buf);
            let src = NodeSrc {
                f: &self.fab,
                stops: &stops,
            };
            x.dispatcher.collect(&src);
            // the block this meeting makes, or the key's ready one
            let r = if hot {
                x.dispatcher.make_hot(pc, thumb, &src).map(|r| (r, 0))
            } else {
                x.dispatcher.enter(pc, thumb, &src)
            };
            let ok = r.is_some() && self.xlat_window_ok(pc, &src);
            x.stop_buf = stops;
            (r, ok)
        };
        self.xlat_mark(x);
        let Some((r, entry)) = r else {
            x.stats.cold += 1;
            return false;
        };
        if !ok {
            x.stats.no[11] += 1;
            return false;
        }
        let s = self.fab.cx.steps;
        let now = self.fab.cx.now;
        // the horizon: the next device phase's due, or past the quiet ones (a check's interpreter runs those itself)
        let horizon = if x.phases {
            let h = self.fab.arm_mcu_phases(now.wrapping_add(until_step.saturating_sub(s)));
            if self.fab.qp.armed() {
                h
            } else {
                self.fab.st.quiet_until
            }
        } else {
            self.fab.st.quiet_until
        };
        let k = until_step
            .saturating_sub(s)
            .min(horizon.saturating_sub(now).saturating_sub(1));
        let refused = if k == 0 || x.dispatcher.need(r) > k {
            Some(10)
        } else if i64::from(self.cpu.core().cycles) + (k as i64).saturating_mul(1_100) >= i64::from(CYCLE_REBASE_AT) {
            // no rebase of the cycles inside the run (an instruction costs at most ~1,100 at any wait states)
            Some(8)
        } else {
            None
        };
        if let Some(why) = refused {
            self.fab.qp.disarm();
            x.stats.no[why] += 1;
            return false;
        }
        // screen refresh units the run goes past read their bytes when due: the run may not write them
        if self.fab.qp.lcd {
            x.refuse_writes(self.fab.qp.src);
        }
        {
            let c = self.cpu.core();
            let g = &mut *x.dispatcher.regs;
            g.r = c.gprs;
            let _ = g.set_flags(c.cpsr);
            g.so = c.shifter_operand;
            g.sco = c.shifter_carry_out as u32;
            g.thumb = c.thumb;
            g.pc = pc;
            g.jidx = 0;
        }
        let owner = x.owner;
        let ran = {
            let arena = self.fab.stores.arena_mut(owner);
            x.dispatcher.run_at(r, entry, arena, k)
        };
        let steps = ran.counters[0];
        // the run weighed: a key whose runs are short is declined
        x.dispatcher.ran_from(pc, thumb, steps);
        if ran.side() {
            let va = x.dispatcher.regs.va;
            if !x.journal_entry(tlb_index(va)) {
                let code = self.cpu.code_page(va);
                fill(
                    &self.fab,
                    code,
                    &mut x.dispatcher.regs.tlb,
                    va,
                    &mut x.stats,
                    &mut x.held,
                );
            }
        }
        if x.mode == McuXlatMode::Check {
            self.fab.qp.disarm();
            let j = core::mem::take(&mut x.dispatcher.regs.jidx);
            if steps != 0 {
                self.xlat_pend(x, &ran, j, (pc, thumb), k);
            } else {
                self.xlat_undo(x, j);
            }
            return false;
        }
        if steps == 0 {
            self.fab.qp.disarm();
            x.stats.first_side += 1;
            return false;
        }
        // the census: what bounded the run and how it ended
        x.stats.bounds[if k == until_step.saturating_sub(s) {
            0
        } else if self.fab.qp.armed() {
            2
        } else {
            1
        }] += 1;
        x.stats.back_to_back += u64::from(x.stats.last_end == s);
        x.stats.last_end = s + steps;
        x.stats.budget_end = self.fab.runs.on && ran.kind != ngfxe_xlat::build::ExitKind::Side && steps >= k;
        x.stats.ended[match ran.kind {
            ngfxe_xlat::build::ExitKind::Side => 4,
            _ if steps >= k => 1,
            _ if x.dispatcher.stops().contains(&key(ran.pc, ran.thumb)) => 2,
            ngfxe_xlat::build::ExitKind::Recheck => 3,
            _ => 0,
        }] += 1;
        self.xlat_land(x, &ran, s);
        // a run ended at a waiting-loop head, for any reason: note the head as the back edge would have
        if x.dispatcher.stops().contains(&key(ran.pc, ran.thumb)) {
            self.mcu_wait.note_head(ran.pc);
        }
        *n += steps;
        true
    }

    /// Sets the core, the clock and the counts as the interpreter's `ran.counters[0]` steps from step `s` would, the
    /// quiet device phases passed each in its place.
    fn xlat_land(&mut self, x: &mut McuXlat, ran: &Ran, s: u64) {
        let steps = ran.counters[0];
        let g: &Regs = &x.dispatcher.regs;
        let landing = Landing {
            r: core::array::from_fn(|i| g.r[i]),
            nzcv: g.flags(),
            shifter_operand: g.so,
            shifter_carry_out: g.sco as i32,
            cycles: ran.counters[2] as i32,
            arm_insns: ran.counters[ngfxe_xlat_arm::guest::ARM_N],
            thumb_insns: ran.counters[ngfxe_xlat_arm::guest::THUMB_N],
            pc: ran.pc,
            thumb: ran.thumb,
        };
        self.cpu.land(&mut self.fab, &landing);
        // what it may have written in a bank the DSP can execute from
        if let HeldPages(Some((store, lo, hi))) = x.held {
            self.fab.owe_dsp_code(store, lo, hi - lo);
        }
        let f = &mut *self.fab;
        let v = f.view.counters_mut();
        v.n_reads += ran.counters[3];
        v.n_writes += ran.counters[4];
        let p = &mut f.obs.poll;
        if p.enabled {
            p.n_blocks_seen = p.n_blocks_seen.wrapping_add(steps);
            p.asleep = false;
        }
        let now0 = f.cx.now;
        // the quiet phases passed (`crate::phases`), each at the end of the step reaching its due, as in the plain
        // batch, the waiting loop told; each moves nothing, as a translated run reaches no device
        let lcd = self.fab.qp.lcd;
        while let Some(d) = self.fab.next_phase_by(now0.wrapping_add(steps)) {
            let j = d.wrapping_sub(now0);
            self.fab.cx.steps = s + j;
            self.fab.cx.now = d;
            let before = lcd.then(|| (self.fab.brain.dma[0].done, self.fab.d.ctsi.commands()));
            self.fab.device_phase(false);
            self.mcu_wait.external();
            x.stats.phases += 1;
            let held = match before {
                Some((done, irqs)) => {
                    x.stats.lcd_units += 1;
                    self.fab.lcd_unit_held(done, irqs)
                }
                None => self.fab.runs.phase == crate::census::RunWhy::CtsiQuiet,
            };
            if !held {
                self.fab
                    .cx
                    .fx
                    .invariant("a quiet device phase predicted for the MCU's run that moved something");
            }
        }
        let f = &mut *self.fab;
        f.qp.disarm();
        f.cx.steps = s + steps;
        f.cx.now = now0.wrapping_add(steps);
        self.cpu.set_steps(f.cx.steps);
    }

    /// The journal's `j` entries: the writes (each address, width and old value, in order) and the hops' records.
    pub(super) fn journal(&self, x: &McuXlat, j: u32) -> (Vec<(u32, u8, u32)>, Vec<Hop>) {
        let a = self.fab.stores.arena(x.owner);
        let word = |o: usize| {
            a.get(o..o + 4)
                .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        };
        let (mut writes, mut hops) = (Vec::new(), Vec::new());
        let mut k = 0usize;
        while k < j as usize {
            let e = JPHYS + JENTRY as usize * k;
            match word(e + 8) {
                // a hop's record: its width 0
                0 => {
                    let at = |i: usize| word(e + 4 * i);
                    hops.push(Hop {
                        steps: u64::from(at(1)),
                        key: at(0),
                        r: core::array::from_fn(|i| at(4 + i)),
                        nz: at(19),
                        cv: at(20),
                        so: at(21),
                        sco: at(22),
                    });
                    k += JHOP as usize;
                }
                w => {
                    writes.push((word(e), w as u8, word(e + 4)));
                    k += 1;
                }
            }
        }
        (writes, hops)
    }

    /// Undoes a check's run: the journal's old values put back, newest first.
    fn xlat_undo(&mut self, x: &McuXlat, j: u32) {
        for &(a, w, old) in self.journal(x, j).0.iter().rev() {
            put(&mut self.fab, a, w, old);
        }
    }

    /// Sets a check pending for a run from `from` within `budget` steps: records what it left, its hops included (each
    /// held to the dispatcher's entry rules now, to the interpreter's state later), puts its writes back, and leaves the
    /// steps to the interpreter.
    fn xlat_pend(&mut self, x: &mut McuXlat, ran: &Ran, j: u32, from: (u32, bool), budget: u64) {
        let (pc, thumb) = from;
        let (e, mut hops) = self.journal(x, j);
        // the records count steps from the first block's start; rebase them on the run's entry
        for h in &mut hops {
            h.steps = h.steps.wrapping_sub(ran.owed);
        }
        let mut mem: Vec<(u32, u8, u32)> = Vec::new();
        for &(a, w, _) in &e {
            if !mem.iter().any(|m| m.0 == a && m.1 == w) {
                mem.push((a, w, get(&self.fab, a, w).unwrap_or(0)));
            }
        }
        self.xlat_undo(x, j);
        let steps = ran.counters[0];
        let mut diff = String::new();
        if steps > budget {
            diff.push_str(&alloc::format!(" the budget {budget}/{steps} step(s)"));
        }
        if hops.first().is_none_or(|h| h.steps != 0 || h.key != key(pc, thumb)) {
            diff.push_str(" the first block's record");
        }
        hops.retain(|h| h.steps != 0);
        for h in &hops {
            // a link or the lookup into a stop, or into a block with no room: the dispatcher's entry would refuse it
            if x.dispatcher.stops().contains(&h.key) {
                diff.push_str(&alloc::format!(
                    " a hop into the stop {:#x} at step +{}",
                    h.key,
                    h.steps
                ));
            }
            if h.steps >= budget {
                diff.push_str(&alloc::format!(" a hop at step +{} past the budget", h.steps));
            }
        }
        let g = &*x.dispatcher.regs;
        let c = self.cpu.core();
        let mut gprs = [0u32; 15];
        gprs.copy_from_slice(&g.r[..15]);
        let t = &self.cpu.binding().trip;
        let v = self.fab.view.counters();
        x.pending = Some(Box::new(Check {
            start: self.fab.cx.steps,
            hops,
            next: 0,
            diff,
            target: self.fab.cx.steps + steps,
            pc,
            thumb,
            steps,
            gprs,
            cpsr: (c.cpsr & 0x0FFF_FFDF) | g.flags() | if ran.thumb { psr::T } else { 0 },
            so: g.so,
            sco: g.sco as i32,
            cycles: c.cycles.wrapping_add(ran.counters[2] as i32),
            land: (ran.pc, ran.thumb),
            trip: (
                t.n_arm + ran.counters[ngfxe_xlat_arm::guest::ARM_N],
                t.n_thumb + ran.counters[ngfxe_xlat_arm::guest::THUMB_N],
            ),
            view: (v.n_reads + ran.counters[3], v.n_writes + ran.counters[4]),
            units: brain_units(&self.fab),
            seen: self.fab.obs.poll.n_blocks_seen.wrapping_add(steps),
            mem,
        }));
        self.fab.xlat_ilog = Some(Vec::new());
        // the interpreter runs the same steps for real, taking no waiting loop
        self.mcu_wait.set_blind(true);
    }
}
