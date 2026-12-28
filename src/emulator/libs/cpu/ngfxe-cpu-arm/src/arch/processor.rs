// SPDX-License-Identifier: MPL-2.0

//! The architecture core as the machine sees it: `ngfxe-emu-core`'s [`Processor`] and [`RunOn`], and the
//! [`DebugPort`].
//!
//! Time is a ratio. The core's clock is a [`ClockDomain`] of the master and the core counts eighths of its cycles
//! ([`UNITS`]): eighth `n` since the clock's origin ends at `t0 + ceil(n · num / (8 · den))` master
//! ticks ([`ClockDomain::edge_time`]). At 123.5 MHz of a 2.34 GHz master a cycle is 360/19 ticks, an eighth 45/19, and
//! a 26 MHz step 38 eighths. Each instruction takes its eighths ([`Arm::took`]: its cycles by the ARM9TDMI's table and
//! the memory's fold); an interrupt's entry adds `arm9::ENTRY` cycles. A node that changes the clock (a PLL relocked, a
//! switch of the clock's source) calls [`Arm::set_clock`]; a load that restores a clock other than the build's,
//! [`Arm::set_rate`].
//!
//! A run ([`RunOn::run`]) executes instructions while the next one's first eighth ends by the limit (an instruction
//! runs in the step it starts in, and may end in a later one), delivering interrupts after each from the lines the node
//! last set ([`Arm::deliver`]). It returns [`RunExit::Yield`] when the bus asks after a step, [`RunExit::Breakpoint`]
//! before an instruction at a breakpoint, and [`RunExit::Gated`] while the core waits for an interrupt no input
//! asserts (it idles to the limit).

use ngfxe_emu_core::{
    AddrRange, Breakpoints, ClockDomain, DebugPort, IrqInputs, Processor, ResetKind, RunExit, RunOn, Time,
};
use ngfxe_emu_state::{Visit, Visitor};

use ngfxe_isa_arm::arm9;

use crate::arch::{Arm, UNITS};
use crate::bus::ArmBus;
use crate::regs::{BREAKPOINTS, FIQ_LINE, IRQ_LINE, PC, REG_NAMES, StepResult};
use crate::variant::CoreVariant;

/// The machine-facing state; the state section saves only the clock's origin and count.
#[derive(Clone, Debug)]
pub(crate) struct RunState {
    /// The inputs last given through [`Processor::set_irq_inputs`].
    pub(crate) lines: IrqInputs,
    /// The core's clock: master ticks per cycle.
    pub(crate) cycle: ClockDomain,
    /// Master ticks per eighth of a cycle, the core's count's unit.
    pub(crate) eighth: ClockDomain,
    /// The clock's origin.
    pub(crate) t0: Time,
    /// Eighths of a cycle run (or idled) since the origin.
    pub(crate) since: u64,
    /// The eighth since the origin at which the memory is done with what the core asked of it, with caches: the write
    /// buffer is empty then.
    pub(crate) outside: u64,
    /// Where [`Processor::reset`] enters.
    pub(crate) reset_entry: u32,
    /// Execution breakpoints (virtual addresses).
    pub(crate) bps: Breakpoints<BREAKPOINTS>,
}

/// The domain of the eighths of a cycle of `cycle` (the same domain where the ratio cannot hold them).
fn eighths(cycle: ClockDomain) -> ClockDomain {
    let (num, den) = cycle.ratio();
    let mut d = den
        .checked_mul(u64::from(UNITS))
        .and_then(|den| ClockDomain::new(num, den))
        .unwrap_or(cycle);
    d.gate = cycle.gate;
    d
}

impl Default for RunState {
    fn default() -> Self {
        let cycle = ClockDomain::new(1, 1).unwrap_or_else(|| unreachable!("1/1 is a ratio"));
        Self {
            lines: IrqInputs::NONE,
            cycle,
            eighth: eighths(cycle),
            t0: Time(0),
            since: 0,
            outside: 0,
            reset_entry: 0,
            bps: Breakpoints::default(),
        }
    }
}

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// The core's clock: master ticks per cycle (its count is in eighths of them, [`Arm::count`]).
    #[must_use]
    pub fn clock(&self) -> ClockDomain {
        self.run.cycle
    }

    /// Sets the core's clock (master ticks per cycle) from now on, moving the origin to the end of the last instruction
    /// so time already run keeps its length.
    pub fn set_clock(&mut self, clock: ClockDomain) {
        self.run.t0 = self.local();
        self.run.outside = self.run.outside.saturating_sub(self.run.since);
        self.run.since = 0;
        self.set_rate(clock);
    }

    /// Sets the core's clock with the origin and the count kept: for a loaded core whose clock is not the one it was
    /// built with (the origin and the count are the section's, at the rate that saved them).
    pub fn set_rate(&mut self, clock: ClockDomain) {
        self.run.cycle = clock;
        self.run.eighth = eighths(clock);
    }

    /// The core's local time: the end of its last instruction.
    #[must_use]
    pub fn local(&self) -> Time {
        self.run.eighth.edge_time(self.run.t0, self.run.since)
    }

    /// Moves the local time and the clock's origin to `t`, with no instruction run (for a core held in reset or gated).
    pub fn set_local(&mut self, t: Time) {
        self.run.t0 = t;
        self.run.since = 0;
        self.run.outside = 0;
    }

    /// A waiting core's count moved to the edges by `limit`, where its runs to `limit` would leave it while no input
    /// is asserted ([`RunOn::run`] returns [`RunExit::Gated`]): a node's jump over steps the core waits through. A
    /// core that runs is left as it is.
    pub fn wait_to(&mut self, limit: Time) {
        if self.waiting {
            let last = self.run.eighth.edges_by(self.run.t0, limit);
            if self.run.since < last {
                self.run.since = last;
            }
        }
    }

    /// Where [`Processor::reset`] enters.
    #[must_use]
    pub fn reset_entry(&self) -> u32 {
        self.run.reset_entry
    }

    /// Sets it.
    pub fn set_reset_entry(&mut self, entry: u32) {
        self.run.reset_entry = entry;
    }

    /// The interrupt inputs last given.
    #[must_use]
    pub fn irq_lines(&self) -> IrqInputs {
        self.run.lines
    }

    /// Delivers interrupts at a boundary: FIQ when its line is up and CPSR.F clear, then IRQ when its line is up and
    /// CPSR.I clear (as the FIQ entry left it). Returns (FIQ taken, IRQ taken). Any asserted input ends a wait.
    pub fn deliver(&mut self, lines: IrqInputs) -> (bool, bool) {
        if lines.0 != 0 {
            self.waiting = false;
        }
        let fiq = lines.any(FIQ_LINE) && self.take_fiq();
        let irq = lines.any(IRQ_LINE) && self.take_irq();
        (fiq, irq)
    }

    /// One instruction and the delivery after it, the count moved by what both took: what [`RunOn::run`] does per
    /// instruction.
    #[inline]
    pub fn run_step(&mut self, bus: &mut B) -> StepResult {
        let r = self.step(bus);
        let mut took = u64::from(self.took);
        let lines = self.run.lines;
        if lines.0 != 0 {
            let (fiq, irq) = self.deliver(lines);
            if fiq || irq {
                let entry = u64::from(arm9::ENTRY * UNITS);
                took += entry;
                self.census.units = self.census.units.wrapping_add(entry);
            }
        }
        self.run.since = self.run.since.wrapping_add(took);
        r
    }
}

impl<V: CoreVariant, B: ArmBus> RunOn<B> for Arm<V, B>
where
    V::Mmu: Visit,
    V::Cp15: Visit,
{
    fn run(&mut self, bus: &mut B, limit: Time) -> RunExit {
        // the eighths that end by the limit, counted from the clock's origin: an instruction runs if its first does
        let last = self.run.eighth.edges_by(self.run.t0, limit);
        loop {
            if self.run.since >= last {
                return RunExit::Limit;
            }
            if self.waiting {
                if self.run.lines.0 == 0 {
                    self.run.since = last;
                    return RunExit::Gated;
                }
                self.waiting = false;
            }
            if !self.run.bps.is_empty() && self.run.bps.stops_at(self.regs.r[PC]) {
                return RunExit::Breakpoint {
                    pc: u64::from(self.regs.r[PC]),
                };
            }
            self.run_step(bus);
            if bus.yield_after_step() {
                return RunExit::Yield;
            }
        }
    }
}

impl<V: CoreVariant, B: ArmBus> Processor for Arm<V, B>
where
    V::Mmu: Visit,
    V::Cp15: Visit,
{
    fn set_irq_inputs(&mut self, lines: IrqInputs) {
        self.run.lines = lines;
    }

    /// A power-on, PURX or software reset is the part's reset ([`Arm::reset`]) at [`Arm::reset_entry`]. A block reset
    /// is not the core's.
    fn reset(&mut self, kind: ResetKind) {
        if kind == ResetKind::Block {
            return;
        }
        let entry = self.run.reset_entry;
        Arm::reset(self, entry);
    }

    /// Nothing to drop: each instruction is fetched as it executes, and what a regime lag keeps is the pipeline's,
    /// which a write to memory does not reach.
    fn invalidate_code(&mut self, range: AddrRange) {
        let _ = range;
    }

    fn visit(&mut self, v: &mut dyn Visitor) {
        Visit::visit(self, v);
    }

    fn debug(&mut self) -> &mut dyn DebugPort {
        self
    }
}

/// The debug port's registers: r0–r15 of the current mode, CPSR, SPSR.
impl<V: CoreVariant, B: ArmBus> DebugPort for Arm<V, B> {
    fn reg_count(&self) -> usize {
        REG_NAMES.len()
    }

    fn reg_name(&self, i: usize) -> &str {
        REG_NAMES.get(i).copied().unwrap_or("")
    }

    /// r15 is the next instruction's address.
    fn reg(&self, i: usize) -> Option<u64> {
        let v = match i {
            0..=15 => self.regs.r[i],
            16 => self.regs.cpsr,
            17 => self.regs.spsr,
            _ => return None,
        };
        Some(u64::from(v))
    }

    /// r15: the next instruction. CPSR: its mode's registers banked in. `false` for a value past 32 bits.
    fn set_reg(&mut self, i: usize, v: u64) -> bool {
        let Ok(v) = u32::try_from(v) else {
            return false;
        };
        match i {
            0..=14 => self.regs.r[i] = v,
            15 => {
                self.regs.r[PC] = v;
                self.run.bps.clear_resume();
            }
            16 => self.set_cpsr(v),
            17 => self.regs.spsr = v,
            _ => return false,
        }
        true
    }

    fn pc(&self) -> u64 {
        u64::from(self.regs.r[PC])
    }

    /// A breakpoint at a virtual address (`virt` is how the core sees every address). `false` when all eight are set
    /// or the address is past 32 bits.
    fn add_breakpoint(&mut self, addr: u64, virt: bool) -> bool {
        let _ = virt;
        let Ok(a) = u32::try_from(addr) else {
            return false;
        };
        self.run.bps.add(a)
    }

    fn remove_breakpoint(&mut self, addr: u64, virt: bool) -> bool {
        let _ = virt;
        let Ok(a) = u32::try_from(addr) else {
            return false;
        };
        self.run.bps.remove(a)
    }
}
