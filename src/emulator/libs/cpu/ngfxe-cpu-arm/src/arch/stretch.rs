// SPDX-License-Identifier: MPL-2.0

//! The core run over a stretch: many of the node's steps at once, for a node whose step's end has nothing to do, and
//! the landing of a translated run in one.
//!
//! A stretch is bounded by the core's count (eighths of a cycle), not by a time ([`Arm::count_by`] turns the node's one
//! into the other). It ends where the node must look: after an instruction the bus wants the node after
//! ([`StepCrossing::yield_after_step`](ngfxe_emu_core::StepCrossing::yield_after_step)), at a wait, at a breakpoint.
//! The node's clock stands still meanwhile, so the bus is told the instruction's time before a full access and before a
//! refused fetch ([`ArmBus::instruction_ends`]): the end of its first eighth, in the step its run is a step's.

use ngfxe_emu_core::Time;

use crate::arch::Arm;
use crate::bus::ArmBus;
use crate::cache::{Caches, Use};
use crate::cp::{Coprocessor, CpReg};
use crate::mmu::{Access, Mmu};
use crate::regs::{FIQ_LINE, IRQ_LINE, PC, psr};
use crate::variant::CoreVariant;

/// How [`Arm::run_stretch`] ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stretch {
    /// The count reached the bound.
    Count,
    /// After an instruction that branched (or whose exception or interrupt did), where asked.
    Head,
    /// After an instruction the bus wants the node after.
    Yield,
    /// The core waits for an interrupt.
    Waits,
}

/// What a translated run leaves ([`Arm::land`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    /// r0–r14 of the current mode.
    pub r: [u32; 15],
    /// The next instruction's address.
    pub pc: u32,
    /// Its state.
    pub thumb: bool,
    /// N, Z, C and V as the CPSR's bits 31–28.
    pub nzcv: u32,
    /// The instructions run.
    pub n: u64,
    /// The eighths of a cycle they took.
    pub units: u64,
    /// The eighths of them that are the memory's fold (the census's).
    pub fold: u64,
}

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// The core's count: eighths of a cycle run (or idled) since the clock's origin, at the end of the last
    /// instruction.
    #[must_use]
    #[inline]
    pub fn count(&self) -> u64 {
        self.run.since
    }

    /// The eighths that end by `t`, counted from the clock's origin: the instructions that start before `t` (whose first
    /// eighth ends by it) are those a run to `t` runs.
    #[must_use]
    pub fn count_by(&self, t: Time) -> u64 {
        self.run.eighth.edges_by(self.run.t0, t)
    }

    /// When the `n`-th eighth since the clock's origin ends.
    #[must_use]
    pub fn end_of(&self, n: u64) -> Time {
        self.run.eighth.edge_time(self.run.t0, n)
    }

    /// Whether a run would stop at a breakpoint somewhere: one is set.
    #[must_use]
    pub fn has_breakpoints(&self) -> bool {
        !self.run.bps.is_empty()
    }

    /// Whether the next instruction is one the regime lag keeps
    /// ([`CoreVariant::REGIME_LAG`]).
    #[must_use]
    #[inline]
    pub fn lagging(&self) -> bool {
        self.prefetched.count != 0
    }

    /// Whether the core takes an interrupt after the next instruction if that instruction masks nothing: a line is up
    /// and not masked.
    #[must_use]
    #[inline]
    pub fn takes_interrupt(&self) -> bool {
        let l = self.run.lines;
        l.0 != 0
            && ((l.any(FIQ_LINE) && self.regs.cpsr & psr::F == 0) || (l.any(IRQ_LINE) && self.regs.cpsr & psr::I == 0))
    }

    /// Runs while the count is below `last` (each instruction that starts before it), until one of the [`Stretch`] ends,
    /// or (`heads`) an instruction that branched. The caller has no breakpoint set.
    pub fn run_stretch(&mut self, bus: &mut B, last: u64, heads: bool) -> Stretch {
        while self.run.since < last {
            if self.waiting {
                return Stretch::Waits;
            }
            self.branched = false;
            self.run_step(bus);
            if bus.yield_after_step() {
                return Stretch::Yield;
            }
            if heads && self.branched {
                return Stretch::Head;
            }
        }
        if self.waiting { Stretch::Waits } else { Stretch::Count }
    }

    /// [`Arm::run_stretch`] that ends ([`Stretch::Head`]) after an instruction that moved the pc back by at most `back`
    /// bytes: a loop's back edge, for a node that looks for loops in interpreted code. An exception's entry counts where
    /// its vector lies that close behind the instruction.
    pub fn run_stretch_back(&mut self, bus: &mut B, last: u64, back: u32) -> Stretch {
        while self.run.since < last {
            if self.waiting {
                return Stretch::Waits;
            }
            self.branched = false;
            self.run_step(bus);
            if bus.yield_after_step() {
                return Stretch::Yield;
            }
            if self.branched && self.exec_pc.wrapping_sub(self.regs.r[PC]) <= back {
                return Stretch::Head;
            }
        }
        if self.waiting { Stretch::Waits } else { Stretch::Count }
    }

    /// The address of the instruction the interpreter ran last (a translated run's landing leaves it as it was).
    #[must_use]
    #[inline]
    pub fn last_pc(&self) -> u32 {
        self.exec_pc
    }

    /// Leaves the core as the interpreter's `l.n` instructions would that a translated run took in its place: the
    /// registers, the flags, the state, the instructions and the count (`l.units`).
    pub fn land(&mut self, l: &Landing) {
        let r = &mut self.regs;
        r.r[..15].copy_from_slice(&l.r);
        r.r[PC] = l.pc;
        r.cpsr = (r.cpsr & !(0xF000_0000 | psr::T)) | (l.nzcv & 0xF000_0000) | if l.thumb { psr::T } else { 0 };
        self.counts.steps = self.counts.steps.wrapping_add(l.n);
        self.run.since = self.run.since.wrapping_add(l.units);
        let c = &mut self.census;
        c.insns = c.insns.wrapping_add(l.n);
        c.units = c.units.wrapping_add(l.units);
        c.fold = c.fold.wrapping_add(l.fold);
        // the next instruction asks for its line, which costs nothing where it is the last one's
        self.code_line = crate::arch::NO_LINE;
    }

    /// Tells `f` each word of what is ready in the caches that changed since the last call ([`Caches::changes`]).
    #[inline]
    pub fn ready_changes(&mut self, f: &mut dyn FnMut(usize, u32)) {
        if self.caches.changed() {
            self.caches.changes(f);
        }
    }

    /// What [`Arm::waits_in_run`] moves: the caches, and the count at which the memory outside is done.
    #[must_use]
    pub fn memory(&self) -> (V::Caches, u64) {
        (self.caches.clone(), self.run.outside)
    }

    /// Puts that back ([`Arm::memory`]), for a check that has a run's instructions interpreted after it.
    pub fn set_memory(&mut self, (caches, outside): (V::Caches, u64)) {
        self.caches = caches;
        self.run.outside = outside;
        self.code_line = crate::arch::NO_LINE;
    }

    /// The eighths that the accesses `what` at the `words` words from `va` on wait (a fetch's: the line of `va`), made
    /// as the interpreter makes them for an instruction that has come `now` eighths past the count. A translated run asks
    /// it for what is not ready, in the program's order, of addresses its regime lets it reach; its landing counts the
    /// time. `bus` is asked for the translation tables' words and for what lies outside alone: a node whose memory the
    /// run has in hand gives one of its own.
    pub fn waits_in_run<W: ArmBus>(&mut self, bus: &mut W, what: Use, va: u32, words: u32, now: u64) -> u32 {
        self.stall = 0;
        if what == Use::Fetch && self.caches.turned(what, self.mmu.modified(va)) {
            return 0;
        }
        let since = self.run.since;
        self.run.since = since.wrapping_add(now);
        let privileged = self.privileged();
        if what == Use::Fetch {
            // the walk, where the MMU holds no entry yet, as the window's would have made it
            if let Ok(page) = self.mmu.fetch(bus, va, privileged) {
                self.code_waits(bus, va, page.pa_of(va).wrapping_sub(va));
            }
        } else {
            let write = what == Use::Store;
            let access = Access {
                write,
                privileged,
                size: 1,
            };
            let mut k = 0;
            while k < words {
                let va = va.wrapping_add(4 * k);
                let mva = self.mmu.modified(va);
                k += 1;
                // the other words of a line just asked for: its page is held too
                if self.caches.ready(what, mva) || self.caches.turned(what, mva) {
                    continue;
                }
                let Ok(pa) = self.mmu.data(bus, va, access) else {
                    continue;
                };
                let line = V::Caches::LINE;
                let more = (words - k).min((line - 1 - va % line) / 4);
                k += if write {
                    self.store_asks(bus, va, mva, pa, more)
                } else {
                    self.load_asks(bus, va, mva, pa, more)
                };
            }
        }
        self.run.since = since;
        core::mem::take(&mut self.stall)
    }

    /// The eighths that the cache operation `reg` (`MCR p15, 0, Rd, c7, …`) of `value` waits, made in the caches as
    /// [`Arm::waits_in_run`] makes an access. [`Arm::land_status`] counts it and leaves what the coprocessor keeps of it.
    pub fn order_in_run<W: ArmBus>(&mut self, bus: &mut W, reg: CpReg, value: u32, now: u64) -> u32 {
        let since = self.run.since;
        self.run.since = since.wrapping_add(now);
        self.stall = 0;
        self.cache_order(bus, reg, value);
        self.run.since = since;
        core::mem::take(&mut self.stall)
    }

    /// [`Arm::land`]'s rest where the run moved the interrupt masks (`psr`, the CPSR's bits 7-0 with the mode as it is)
    /// or ran `caches` cache operations, which leave what the last one does.
    pub fn land_status(&mut self, psr: u32, caches: u32) {
        const MASKS: u32 = psr::I | psr::F;
        self.regs.cpsr = (self.regs.cpsr & !MASKS) | (psr & MASKS);
        if caches != 0 {
            self.cp_writes = self.cp_writes.wrapping_add(u64::from(caches));
            // MCR p15, 0, r0, c7, c10, 2
            let _ = self.cp15.write(&mut self.mmu, CpReg::of(0xEE07_0F5A), 0, true);
        }
    }

    /// When the instruction being run makes its accesses: the end of its first eighth, which a run's limit bounds.
    #[inline]
    pub(crate) fn ends(&self) -> Time {
        self.end_of(self.run.since.wrapping_add(1))
    }
}
