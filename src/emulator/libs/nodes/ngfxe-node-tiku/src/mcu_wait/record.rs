// SPDX-License-Identifier: MPL-2.0

//! The candidate, the pass recorded and confirmed, the core set from it, and the stretch's side (rules 1–5 in
//! `crate::mcu_wait`).

use ngfxe_cpu_arm::arch::stretch::Stretch;
use ngfxe_cpu_arm::arch::{ArchCountLoop, ArchMark};
use ngfxe_cpu_arm::{Arm, FIQ_LINE, IRQ_LINE, Mmu, PC, Ti925tLe, psr};
use ngfxe_emu_core::{IrqInputs, StepCrossing};

use super::pass::{replay, transients};
use super::*;
use crate::node::TikuNode;
use crate::watch::WatchMode;

/// How a recording ended.
enum End {
    /// Back at the head.
    Back,
    /// At the stretch's end, unfinished.
    Bound,
    /// After an instruction the bus wants the node after.
    Yield,
    /// The core waits.
    Waits,
    /// An instruction no pass may hold.
    Fail,
}

/// A head's bit in [`McuWait`]'s `known_bits`: its address bits 1–6.
#[inline(always)]
const fn bit_of(key: u32) -> u64 {
    1 << ((key >> 1) & 63)
}

/// Whether the pc lies in the boot ROM.
fn in_rom(pc: u32) -> bool {
    pc.wrapping_sub(crate::map::ROM_BASE) < crate::build::ROM_BYTES
}

/// The key of the core's next instruction: its address, Thumb in bit 0.
pub(super) fn key_of(cpu: &Arm<Ti925tLe, Fab>) -> u32 {
    cpu.pc() | u32::from(cpu.is_thumb())
}

/// The regime the core runs under now.
pub(super) fn regime_of(cpu: &Arm<Ti925tLe, Fab>, f: &Fab) -> Regime {
    let m = cpu.mmu();
    Regime {
        mmu: [m.control(), m.ttb(), m.dacr(), m.fsr(), m.far(), m.fcse()],
        generation: m.generation(),
        cp15: cpu.cp15().regs(),
        view: f.view.generation(),
        clock: cpu.clock(),
    }
}

/// Whether lines `l` leave a loop alone whose masks are `masks` (IRQ, FIQ): each low, or masked at every boundary.
pub(super) fn lines_leave(l: IrqInputs, masks: (bool, bool)) -> bool {
    (!l.any(IRQ_LINE) || masks.0) && (!l.any(FIQ_LINE) || masks.1)
}

impl McuWait {
    /// After an interpreted instruction at `last` that branched to `now` (Thumb state `thumb`): a move back by at most
    /// [`MAX_BACK`] bytes makes `now` the candidate head.
    #[inline(always)]
    pub(crate) fn after(&mut self, last: u32, now: u32, thumb: bool) {
        if last.wrapping_sub(now) <= MAX_BACK {
            self.head = Some(now | u32::from(thumb));
        }
    }

    /// Whether `key` is a head confirmed or counted (a translator's stop).
    #[inline(always)]
    fn known_at(&self, key: u32) -> bool {
        self.known_bits & bit_of(key) != 0 && self.known.contains(&key)
    }

    /// Remembers a confirmed or counted head, replacing the oldest when every slot is taken.
    fn know(&mut self, key: u32) {
        if self.known.contains(&key) {
            return;
        }
        self.known[self.known_next] = key;
        self.known_next = (self.known_next + 1) % KNOWN;
        self.known_gen += 1;
        self.known_bits = self
            .known
            .iter()
            .filter(|&&k| k != u32::MAX)
            .fold(0, |b, &k| b | bit_of(k));
    }

    /// Forgets the candidate and the loop held (a load, the lever switched); failing heads and stops stay. A virtual MCU
    /// must have been set first.
    pub(crate) fn reset(&mut self) {
        self.head = None;
        self.virt = None;
        self.drop_held();
    }

    /// Forgets everything, the stops too (the lever off).
    pub(crate) fn forget(&mut self) {
        let stats = self.stats;
        let gen_ = self.known_gen;
        *self = McuWait::default();
        self.stats = stats;
        // the stops change: the translator takes the empty list
        self.known_gen = gen_.wrapping_add(1);
    }

    /// Drops the loop held, keeping its buffers.
    pub(super) fn drop_held(&mut self) {
        if let Some(l) = self.held.take() {
            self.spare = l;
        }
    }

    /// The slot of a failing head.
    fn slot(&self, head: u32) -> Option<usize> {
        self.failing.iter().position(|e| e.fails != 0 && e.head == head)
    }

    /// Whether `head` is passed over this visit (counted).
    fn passed_over(&mut self, head: u32) -> bool {
        match self.slot(head) {
            Some(i) if self.failing[i].pass != 0 => {
                self.failing[i].pass -= 1;
                true
            }
            _ => false,
        }
    }

    /// A recording of `head` failed: the head is passed over for `2^n` visits after its `n`-th failure (`n` ≤
    /// [`MAX_FAILS`]); a new head takes the least recently used slot.
    fn fail(&mut self, head: u32) {
        self.stats.failed += 1;
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let i = self.slot(head).unwrap_or_else(|| {
            (0..HEADS)
                .max_by_key(|&i| {
                    let e = &self.failing[i];
                    if e.fails == 0 {
                        u64::MAX
                    } else {
                        u64::from(tick.wrapping_sub(e.used))
                    }
                })
                .unwrap_or(0)
        });
        let e = &mut self.failing[i];
        let n = if e.head == head && e.fails != 0 {
            (e.fails + 1).min(MAX_FAILS)
        } else {
            1
        };
        *e = Failing {
            head,
            fails: n,
            pass: 1 << n,
            used: tick,
        };
    }
}

// the MCU translator's side (`crate::mcu_xlat`), built only with the translator (`build.rs`)
#[cfg(mcu_xlat)]
impl McuWait {
    /// The known heads' keys, for the MCU translator's stops.
    pub(crate) fn stops(&self, out: &mut Vec<u32>) {
        out.clear();
        out.extend(self.known.iter().copied().filter(|&k| k != u32::MAX));
    }

    /// Moves whenever the stops do.
    #[inline(always)]
    pub(crate) const fn stops_gen(&self) -> u64 {
        self.known_gen
    }
}

impl Loop {
    /// Whether the registers at the head match the ones this pass was recorded with.
    #[inline]
    pub(super) fn head_registers_match(&self, cpu: &Arm<Ti925tLe, Fab>) -> bool {
        let (c, h) = (cpu.regs(), &self.phases[0].mark);
        c.r == h.r && c.cpsr == h.cpsr && c.spsr == h.spsr
    }

    /// The memory's fold from the head to the pass's boundary `r`.
    pub(super) fn fold_at(&self, r: usize) -> u64 {
        self.phases[r].mark.fold.wrapping_sub(self.phases[0].mark.fold)
    }

    /// The boundary a run from the head at clock count `from` stops at, its count `last` or more: `q` passes on, the
    /// pass's boundary `r`.
    pub(super) fn boundary(&self, from: u64, last: u64) -> (u64, usize) {
        let d = last.saturating_sub(from);
        let (q, rem) = (d / self.count, d % self.count);
        match self.phases.iter().position(|p| p.at >= rem) {
            Some(r) => (q, r),
            None => (q + 1, 0),
        }
    }

    /// The core and memory where `q` passes and `r` instructions from the head leave the loop, the core standing at its
    /// boundary `from` of the pass from the head at `base`: the pass's boundary `r`, the instructions' count and the
    /// clock's moved by the passes' and its own, the view's reads and writes by the passes' own since `from`, the bytes a
    /// pass changes and puts back as that boundary finds them (written as a store would, so the code pages see them). The
    /// instructions from the head.
    pub(super) fn set_to(
        &self,
        cpu: &mut Arm<Ti925tLe, Fab>,
        f: &mut Fab,
        base: &ArchMark,
        from: usize,
        q: u64,
        r: usize,
    ) -> u64 {
        let p = self.phases.len() as u64;
        let n = q.wrapping_mul(p).wrapping_add(r as u64);
        let (ph, was) = (&self.phases[r], &self.phases[from]);
        cpu.set_mark(&ArchMark {
            r: ph.mark.r,
            cpsr: ph.mark.cpsr,
            spsr: ph.mark.spsr,
            steps: base.steps.wrapping_add(n),
            since: base.since.wrapping_add(q.wrapping_mul(self.count)).wrapping_add(ph.at),
            fold: base
                .fold
                .wrapping_add(q.wrapping_mul(self.fold))
                .wrapping_add(self.fold_at(r)),
        });
        let c = f.view.counters_mut();
        c.n_reads = c
            .n_reads
            .wrapping_add(q.wrapping_mul(self.per_pass.0).wrapping_add(ph.reads))
            .wrapping_sub(was.reads);
        c.n_writes = c
            .n_writes
            .wrapping_add(q.wrapping_mul(self.per_pass.1).wrapping_add(ph.writes))
            .wrapping_sub(was.writes);
        let m = self.trans.len();
        if m != 0 {
            for (&(s, off), &b) in self.trans.iter().zip(&self.rows[r * m..(r + 1) * m]) {
                if let Some(x) = f.stores.bytes_mut(s).get_mut(off as usize) {
                    *x = b;
                }
                f.stores.mark_dirty(s, off, 1);
            }
        }
        n
    }
}

impl TikuNode {
    /// Whether the rule runs ([`crate::levers::MCU_WAIT`], any row on).
    #[inline(always)]
    pub(crate) fn mcu_wait_on(&self) -> bool {
        self.fab.levers.mcu_wait != 0
    }

    /// What the rule did since the node was built (not state).
    #[must_use]
    pub fn mcu_wait_stats(&self) -> McuWaitStats {
        self.mcu_wait.stats
    }

    /// The lever or one of its rows switched: the loop held goes; off, the translator's stops too.
    pub(crate) fn mcu_wait_switched(&mut self) {
        if self.mcu_wait_on() {
            self.mcu_wait.reset();
        } else {
            self.mcu_wait.forget();
        }
    }

    /// At a boundary of the stretch, below its count `last`: the rule at a candidate or known head. `Some` ends the
    /// stretch as that end says (passed over to its count, or a recording met its end, a device access or a wait); `None`
    /// goes on.
    #[inline(always)]
    pub(crate) fn wait_top(&mut self, last: u64) -> Option<Stretch> {
        let key = key_of(&self.cpu);
        let w = &mut *self.mcu_wait;
        if w.head != Some(key) {
            if !w.known_at(key) {
                return None;
            }
            w.head = Some(key);
        }
        if self.cpu.count() >= last {
            return None;
        }
        self.wait_head(last, key)
    }

    /// [`TikuNode::wait_top`] at the head `key`: a counting loop, the loop held, or a pass recorded.
    #[inline(never)]
    fn wait_head(&mut self, last: u64, key: u32) -> Option<Stretch> {
        let rows = self.fab.levers.mcu_wait;
        if in_rom(self.cpu.pc()) {
            return None;
        }
        if let Some(l) = self.cpu.count_loop(&mut self.fab) {
            return self.wait_count(last, &l, rows);
        }
        if self.mcu_wait.held.as_ref().is_some_and(|l| l.head == key) {
            if self.wait_same(rows) {
                return self.wait_jump(last, rows);
            }
            // not as recorded: dropped, and recorded again
            self.mcu_wait.stats.dropped += 1;
            self.mcu_wait.drop_held();
        }
        if self.mcu_wait.passed_over(key) {
            return None;
        }
        self.wait_record(last, key, rows)
    }

    /// A counting loop at its head: in closed form to the stretch's count or its exit.
    fn wait_count(&mut self, last: u64, l: &ArchCountLoop, rows: u8) -> Option<Stretch> {
        let w = &mut *self.mcu_wait;
        if rows & Row::Lines.bit() != 0 && self.cpu.takes_interrupt() {
            w.stats.refused += 1;
            return None;
        }
        let n = l.boundary(last.saturating_sub(self.cpu.count()));
        self.cpu.set_mark(&l.mark_after(n));
        w.stats.counted += 1;
        w.stats.count_insns += n;
        w.know(l.head | u32::from(l.thumb));
        (self.cpu.count() >= last).then_some(Stretch::Count)
    }

    /// Whether the core stands at the held loop's head as recorded, its world as recorded (by the rows on).
    fn wait_same(&self, rows: u8) -> bool {
        let Some(l) = self.mcu_wait.held.as_ref() else {
            return false;
        };
        let f = &*self.fab;
        l.head_registers_match(&self.cpu)
            && (rows & Row::Regime.bit() == 0 || l.regime == Some(regime_of(&self.cpu, f)))
            && (rows & Row::Cells.bit() == 0 || l.cells.iter().all(|x| x.same(f)))
    }

    /// The held loop passed over from its head to the stretch's count, where the lines leave it alone.
    fn wait_jump(&mut self, last: u64, rows: u8) -> Option<Stretch> {
        let w = &mut *self.mcu_wait;
        let l = w.held.as_ref()?;
        if rows & Row::Lines.bit() != 0 && !lines_leave(self.cpu.irq_lines(), l.masks) {
            w.stats.refused += 1;
            return None;
        }
        let base = self.cpu.mark();
        let (q, r) = l.boundary(base.since, last);
        let n = l.set_to(&mut self.cpu, &mut self.fab, &base, 0, q, r);
        w.stats.jumps += 1;
        w.stats.jumped += n;
        Some(Stretch::Count)
    }

    /// One pass from the head `key` recorded, interpreted instruction by instruction within the stretch's count `last`;
    /// confirmed, the loop is held and passed over at once.
    fn wait_record(&mut self, last: u64, key: u32, rows: u8) -> Option<Stretch> {
        let e0 = self.cpu.events();
        let regime = regime_of(&self.cpu, &self.fab);
        self.mcu_wait.stats.recorded += 1;
        self.mcu_wait.rec.clear();
        self.fab.watch.start(WatchMode::Pass);
        let end = loop {
            if self.cpu.waiting() {
                break End::Waits;
            }
            if self.cpu.count() >= last {
                break End::Bound;
            }
            if self.mcu_wait.rec.len() >= MAX_PERIOD || in_rom(self.cpu.pc()) {
                break End::Fail;
            }
            self.mcu_wait.rec.push(Phase {
                mark: self.cpu.mark(),
                at: 0,
                log: self.fab.watch.log.len(),
                reads: 0,
                writes: 0,
            });
            self.cpu.run_step(&mut self.fab);
            if self.fab.yield_after_step() {
                break End::Yield;
            }
            if self.fab.watch.foul || self.cpu.events() != e0 {
                break End::Fail;
            }
            if key_of(&self.cpu) == key {
                break End::Back;
            }
        };
        self.fab.watch.stop();
        let fouled = self.fab.watch.foul;
        let w = &mut *self.mcu_wait;
        match end {
            End::Back => {
                if self.wait_confirm(key, regime) {
                    if self.cpu.count() < last {
                        return self.wait_jump(last, rows);
                    }
                    return Some(Stretch::Count);
                }
                None
            }
            End::Bound => {
                w.stats.cut += 1;
                Some(Stretch::Count)
            }
            End::Yield | End::Waits | End::Fail => {
                w.stats.fouled += u64::from(fouled);
                w.fail(key);
                match end {
                    End::Yield => Some(Stretch::Yield),
                    End::Waits => Some(Stretch::Waits),
                    _ => None,
                }
            }
        }
    }

    /// Back at the head after a recorded pass: the core and the regime as at its start, the pass checked whole, its cells
    /// taken. Then the loop is held and its head known.
    fn wait_confirm(&mut self, key: u32, regime: Regime) -> bool {
        let f = &*self.fab;
        let w = &mut *self.mcu_wait;
        let (c, h) = (self.cpu.regs(), w.rec[0].mark);
        let mut l = core::mem::take(&mut w.spare);
        l.head = key;
        core::mem::swap(&mut l.phases, &mut w.rec);
        let log = &f.watch.log;
        let ok = c.r == h.r
            && c.cpsr == h.cpsr
            && c.spsr == h.spsr
            && self.cpu.count() != h.since
            && regime_of(&self.cpu, f) == regime
            && replay(log, f, &mut w.keys, &mut w.vals)
            && {
                transients(
                    log,
                    l.phases.iter().map(|p| p.log),
                    f,
                    &w.keys,
                    &mut w.vals,
                    &mut l.trans,
                    &mut l.rows,
                );
                take_cells(&self.cpu, f, &l.phases, log, &mut w.at_buf, &mut l.cells)
            };
        if !ok {
            core::mem::swap(&mut l.phases, &mut w.rec);
            w.spare = l;
            w.fail(key);
            return false;
        }
        let from = h.since;
        for p in &mut l.phases {
            (p.reads, p.writes) = counts_of(&log[..p.log]);
            p.at = p.mark.since.wrapping_sub(from);
        }
        l.count = self.cpu.count().wrapping_sub(from);
        l.fold = self.cpu.census().fold.wrapping_sub(h.fold);
        l.per_pass = counts_of(log);
        let all = |bit: u32| l.phases.iter().all(|p| p.mark.cpsr & bit != 0);
        l.masks = (all(psr::I), all(psr::F));
        l.regime = Some(regime);
        if let Some(i) = w.slot(key) {
            w.failing[i] = Failing::default();
        }
        w.drop_held();
        w.held = Some(l);
        w.know(key);
        w.stats.confirmed += 1;
        true
    }

    /// The interpreted stretch with the rule ([`crate::stretch`]): the core to count `last`, ending at each back edge to
    /// look for a loop there.
    pub(crate) fn mcu_interpret(&mut self, last: u64) -> Stretch {
        if !self.mcu_wait_on() {
            return self.cpu.run_stretch(&mut self.fab, last, false);
        }
        loop {
            if let Some(how) = self.wait_top(last) {
                return how;
            }
            match self.cpu.run_stretch_back(&mut self.fab, last, MAX_BACK) {
                Stretch::Head => {
                    let (at, pc, thumb) = (self.cpu.last_pc(), self.cpu.pc(), self.cpu.is_thumb());
                    self.mcu_wait.after(at, pc, thumb);
                }
                how => return how,
            }
        }
    }
}

/// Takes the pass's cells into `out`: the addresses its log reads and writes, and each instruction's and the two after
/// it (their physical addresses, through the MMU's table). `false` when there are too many or one is not memory a region
/// backs.
fn take_cells(
    cpu: &Arm<Ti925tLe, Fab>,
    f: &Fab,
    phases: &[Phase],
    log: &[Access],
    at: &mut Vec<(u32, u8)>,
    out: &mut Vec<Cell>,
) -> bool {
    at.clear();
    at.extend(log.iter().map(|e| (e.pa, e.n)));
    let mmu = cpu.mmu();
    let word = |a: u32| {
        let b = f.peek(a, 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    // each instruction and the two after it in memory, which a load's timing may look at
    for p in phases {
        let w: u8 = if p.mark.cpsr & psr::T != 0 { 2 } else { 4 };
        for k in 0..3u32 {
            let Some(pa) = mmu.peek_pa(p.mark.r[PC].wrapping_add(k * u32::from(w)), word) else {
                return false;
            };
            at.push((pa, w));
        }
    }
    at.sort_unstable();
    at.dedup();
    out.clear();
    if at.len() > MAX_CELLS {
        return false;
    }
    for &(a, n) in at.iter() {
        match Cell::at(f, a, n) {
            Some(c) => out.push(c),
            None => return false,
        }
    }
    true
}
