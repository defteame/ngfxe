// SPDX-License-Identifier: MPL-2.0

//! The machine-facing surface: `ngfxe-emu-core`'s [`Processor`] and [`RunOn`], and the [`DebugPort`].
//!
//! The runner's CPU work of one step (items 14 and 16, `docs/architecture/machine.md#the-step`) is
//! [`Arm7tdmi::traced_step`] then [`Arm7tdmi::deliver`]. The UPP node calls them with its own items between;
//! [`RunOn::run`] repeats them with the step count between.
//!
//! Time: a step is `step_ticks` master ticks ([`Arm7tdmi::set_step_ticks`]), so the local time is
//! `steps × step_ticks` and the step count is the machine's (`ctx.steps`, stamped on tripwire hits and abort records).
//! A step the clock gate stops runs nothing; the node moves the count ([`Arm7tdmi::set_steps`]).
//!
//! Work that needs the bus waits for [`Arm7tdmi::settle`], which every `run` calls first, even one whose limit is
//! already reached: a reset's pipeline refill ([`Processor::reset`] resets the registers at once) and a loaded
//! section's fetch window. A node with the bus at hand may call `settle`, or [`Arm7tdmi::reset`] (all at once), itself.

use ngfxe_emu_core::{AddrRange, Breakpoints, DebugPort, IrqInputs, Processor, ResetKind, RunExit, RunOn, Time};
use ngfxe_emu_state::{Visit, Visitor};

use crate::mgba::MgbaBus;
use crate::mgba::cpu::Arm7tdmi;
use crate::regs::{BREAKPOINTS, FIQ_LINE, IRQ_LINE, PC, REG_NAMES, StepResult, psr};
use crate::variant::CoreVariant;

/// Work that waits for the bus, done before the next instruction.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub(crate) enum Pending {
    /// Nothing.
    #[default]
    None,
    /// [`Processor::reset`]: the pipeline refill (`ARMReset`'s `ARMWritePC` at 0, then the entry's).
    Reset,
    /// A debugger's PC write: the refill at the new PC in the current state.
    Branch(u32),
}

/// The processor's machine-facing state, none of it saved (the node restores the step count from its context).
#[derive(Clone, Debug)]
pub(crate) struct RunState {
    /// The inputs last given through [`Processor::set_irq_inputs`].
    pub(crate) lines: IrqInputs,
    /// The machine step the next instruction runs at.
    pub(crate) steps: u64,
    /// Master ticks per step.
    pub(crate) step_ticks: u64,
    /// Where [`Processor::reset`] enters.
    pub(crate) reset_entry: u32,
    /// Work waiting for the bus.
    pub(crate) pending: Pending,
    /// The fetch window follows the pc at the next settle (a load).
    pub(crate) window_stale: bool,
    /// Execution breakpoints (physical addresses; the ARM7TDMI has no MMU).
    pub(crate) bps: Breakpoints<BREAKPOINTS>,
}

impl Default for RunState {
    fn default() -> Self {
        Self {
            lines: IrqInputs::NONE,
            steps: 0,
            step_ticks: 1,
            reset_entry: 0,
            pending: Pending::None,
            window_stale: false,
            bps: Breakpoints::default(),
        }
    }
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// The machine step the next instruction runs at.
    #[must_use]
    pub fn steps(&self) -> u64 {
        self.run.steps
    }

    /// Sets it, for a node that loaded its context or moved time over steps the clock gate stopped.
    pub fn set_steps(&mut self, steps: u64) {
        self.run.steps = steps;
    }

    /// Sets the master ticks per step, at least 1 (the board's `ngfxe_emu_core::TimeBase::ticks_per_step`).
    pub fn set_step_ticks(&mut self, ticks: u64) {
        self.run.step_ticks = ticks.max(1);
    }

    /// The processor's local time: `steps × step_ticks`.
    #[must_use]
    pub fn local(&self) -> Time {
        Time(self.run.steps.saturating_mul(self.run.step_ticks))
    }

    /// Where [`Processor::reset`] enters (the decoded entry of the image).
    #[must_use]
    pub fn reset_entry(&self) -> u32 {
        self.run.reset_entry
    }

    /// Sets it.
    pub fn set_reset_entry(&mut self, entry: u32) {
        self.run.reset_entry = entry;
    }

    /// The interrupt inputs last given through [`Processor::set_irq_inputs`].
    #[must_use]
    pub fn irq_lines(&self) -> IrqInputs {
        self.run.lines
    }

    /// Does the work that waited for the bus: a loaded state's fetch window, then a reset's pipeline refill or a
    /// debugger's PC write.
    pub fn settle(&mut self, bus: &mut B) {
        if self.run.window_stale {
            self.run.window_stale = false;
            self.rederive_fetch_window(bus);
        }
        match core::mem::take(&mut self.run.pending) {
            Pending::None => {}
            Pending::Reset => {
                let entry = self.run.reset_entry;
                self.reset_refill(bus, entry);
            }
            Pending::Branch(pc) => {
                // a debugger's write: the refill charges no cycles (nothing in a run writes the PC this way)
                self.core.gprs[PC] = pc;
                let _ = self.write_pc(bus);
            }
        }
    }

    /// The runner's CPU work of one step: [`Arm7tdmi::traced_step`], the step count + 1, then the delivery with the
    /// lines last given ([`Processor::set_irq_inputs`]).
    #[inline]
    pub fn run_step(&mut self, bus: &mut B) -> StepResult {
        let n = self.run.steps;
        let r = self.traced_step(bus, n);
        self.run.steps = n.wrapping_add(1);
        let lines = self.run.lines;
        if lines.0 != 0 {
            self.deliver(bus, lines);
        }
        r
    }

    /// Item 14 at machine step `n`: unless a prefetch abort is due, [`Arm7tdmi::trip_insn`] and the LST1 `S` record;
    /// then [`Arm7tdmi::step`] and an abort's `A` (with the banked registers) or `P`. Records only while the bus keeps
    /// them ([`MgbaBus::lst1_open`]).
    #[inline]
    pub fn traced_step(&mut self, bus: &mut B, n: u64) -> StepResult {
        if !self.pabt_due(n) {
            self.trip_insn(bus, n);
            if B::LST1 && bus.lst1_open() {
                let rec = self.lst1_step_record(self.lst1_pc_t());
                bus.lst1(&rec);
            }
        }
        let r = self.step(bus, n);
        if B::LST1 && r != StepResult::Ran {
            self.lst1_abort(bus, r);
        }
        r
    }

    /// An abort's records, while the bus keeps them: `A` and the banked registers, or `P`.
    #[cold]
    #[inline(never)]
    fn lst1_abort(&mut self, bus: &mut B, r: StepResult) {
        if !bus.lst1_open() {
            return;
        }
        if r == StepResult::DataAbort {
            bus.lst1(&self.lst1_state_record(b'A'));
            bus.lst1(&self.lst1_banked_record());
        } else {
            bus.lst1(&self.lst1_state_record(b'P'));
        }
    }

    /// Item 16, the delivery at a boundary: FIQ when its line is up and CPSR.F is clear, then IRQ when its line is up
    /// and CPSR.I is clear in the CPSR the FIQ entry left. Returns what was taken, (FIQ, IRQ).
    pub fn deliver(&mut self, bus: &mut B, lines: IrqInputs) -> (bool, bool) {
        let mut taken = (false, false);
        if lines.any(FIQ_LINE) && self.core.cpsr & psr::F == 0 {
            bus.irq_entry(true);
            self.take_fiq(bus);
            if B::LST1 && bus.lst1_open() {
                bus.lst1(&self.lst1_state_record(b'F'));
            }
            taken.0 = true;
        }
        if lines.any(IRQ_LINE) && self.core.cpsr & psr::I == 0 {
            bus.irq_entry(false);
            self.take_irq(bus);
            if B::LST1 && bus.lst1_open() {
                bus.lst1(&self.lst1_state_record(b'I'));
            }
            taken.1 = true;
        }
        taken
    }
}

impl<V: CoreVariant, B: MgbaBus> RunOn<B> for Arm7tdmi<V, B> {
    /// Settles, then runs steps while the next one ends by `limit` (a step ends at `(steps + 1) × step_ticks`):
    /// [`RunExit::Limit`] there, [`RunExit::Yield`] when the bus asks after a step, [`RunExit::Breakpoint`] before
    /// an instruction at a breakpoint.
    fn run(&mut self, bus: &mut B, limit: Time) -> RunExit {
        self.settle(bus);
        loop {
            let end = self.run.steps.saturating_add(1).saturating_mul(self.run.step_ticks);
            if end > limit.0 {
                return RunExit::Limit;
            }
            if !self.run.bps.is_empty() {
                let pc = self.exec_pc();
                if self.run.bps.stops_at(pc) {
                    return RunExit::Breakpoint { pc: u64::from(pc) };
                }
            }
            self.run_step(bus);
            if bus.yield_after_step() {
                return RunExit::Yield;
            }
        }
    }
}

impl<V: CoreVariant, B: MgbaBus> Processor for Arm7tdmi<V, B> {
    /// The lines [`Arm7tdmi::run_step`] delivers from.
    fn set_irq_inputs(&mut self, lines: IrqInputs) {
        self.run.lines = lines;
    }

    /// A power-on, PURX or software reset is the binding's reset ([`Arm7tdmi::reset`]) at [`Arm7tdmi::reset_entry`]:
    /// the registers now, the pipeline refill at the next `run`. A block reset (a PLL re-lock) is not the CPU's.
    fn reset(&mut self, kind: ResetKind) {
        if kind == ResetKind::Block {
            return;
        }
        self.reset_registers();
        self.run.pending = Pending::Reset;
    }

    /// Noted for the code pages (`crate::mgba::code`). Nothing else drops: fetches read the backing each time, and the
    /// two prefetched words stay as fetched (mGBA runs them stale too).
    fn invalidate_code(&mut self, range: AddrRange) {
        self.code_written(range);
    }

    /// The `cpu` section.
    fn visit(&mut self, v: &mut dyn Visitor) {
        Visit::visit(self, v);
    }

    fn debug(&mut self) -> &mut dyn DebugPort {
        self
    }
}

/// The debug port's registers: r0–r15 of the current mode, CPSR, SPSR.
impl<V: CoreVariant, B: MgbaBus> DebugPort for Arm7tdmi<V, B> {
    fn reg_count(&self) -> usize {
        REG_NAMES.len()
    }

    fn reg_name(&self, i: usize) -> &str {
        REG_NAMES.get(i).copied().unwrap_or("")
    }

    /// r15 is the next instruction's address (a pending PC write's target), not mGBA's leading `gprs[15]`.
    fn reg(&self, i: usize) -> Option<u64> {
        let v = match i {
            0..=14 => self.core.gprs[i],
            15 => self.pc_now(),
            16 => self.core.cpsr,
            17 => self.core.spsr,
            _ => return None,
        };
        Some(u64::from(v))
    }

    /// r15: the next run enters there, in the current state. CPSR: the state and mode follow it (`_ARMReadCPSR`),
    /// and a state change refills the pipeline at the same address. `false` for a value past 32 bits.
    fn set_reg(&mut self, i: usize, v: u64) -> bool {
        let Ok(v) = u32::try_from(v) else {
            return false;
        };
        match i {
            0..=14 => self.core.gprs[i] = v,
            15 => {
                self.run.pending = Pending::Branch(v);
                self.run.bps.clear_resume();
            }
            16 => {
                let pc = self.pc_now();
                let was = self.core.thumb;
                self.core.cpsr = v;
                self.read_cpsr();
                if self.core.thumb != was {
                    self.run.pending = Pending::Branch(pc);
                }
            }
            17 => self.core.spsr = v,
            _ => return false,
        }
        true
    }

    fn pc(&self) -> u64 {
        u64::from(self.pc_now())
    }

    /// `virt` is the same address: the ARM7TDMI has no MMU. `false` when all eight breakpoints are set or the address
    /// is past 32 bits.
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

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// The next instruction's address, a pending PC write's included.
    fn pc_now(&self) -> u32 {
        match self.run.pending {
            Pending::Branch(pc) => pc,
            Pending::Reset => self.run.reset_entry,
            Pending::None => self.exec_pc(),
        }
    }
}
