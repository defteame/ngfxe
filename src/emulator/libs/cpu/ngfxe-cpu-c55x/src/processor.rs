// SPDX-License-Identifier: MPL-2.0

//! The machine-facing surface: `ngfxe-emu-core`'s [`Processor`] and [`RunOn`], the [`DebugPort`], and the interrupt
//! inputs' bit map.
//!
//! [`RunOn::run`] runs every bundle that starts before the limit and returns [`RunExit::Limit`] there,
//! [`RunExit::Gated`] when the core idles (`IDLE`) or the bus stalls a bundle ([`Lead3::stalled`]; the node gates the
//! agent until the bus lets the access through), [`RunExit::Stop`] at a stop ([`Lead3::take_stop`]),
//! [`RunExit::Breakpoint`] before an instruction at a breakpoint, and [`RunExit::Yield`] when the bus asks after a
//! bundle. [`Lead3::run_ahead`] runs across the machine's steps.
//!
//! Resets: [`ResetKind::PowerOn`] and [`ResetKind::Purx`] are the DSP hardware reset, [`ResetKind::Software`] the
//! software reset (SPRU371F §5.5: a hardware reset loads IVPD with `0xFFFF`, a software reset keeps it) \[C:doc\];
//! [`ResetKind::Block`] is not the core's. Either reset's vector fetch waits for the next run.
//!
//! The interrupt inputs ([`IrqInputs`]; by the chip-names rule the bit map is this crate's): bit `n` is the hardware
//! request of vector `n`: [`NMI_LINE`] (1), the maskable INT2–INT23 ([`int_line`]), BERRINT (24), DLOGINT (25),
//! RTOSINT (26) (SPRU371F Table 5-1) \[C:doc\]. Which UPP source drives which line is the node's. Bit `32 + n` is the
//! strobe of vector `n`'s request ([`strobe`]): a source that asks again while its line is high still moves it.

use ngfxe_emu_core::{AddrRange, DebugPort, IrqInputs, Processor, ResetKind, RunExit, RunOn, Time};
use ngfxe_emu_state::{Visit, Visitor};

use crate::bus::C55xBus;
use crate::cpu::{Boundary, Lead3, Pending, Step};
use crate::movepass::Moved;
use crate::regs::{AC_MASK, PAGE_MASK, PROG_MASK, REG_NAMES};

/// The NMI request line.
pub const NMI_LINE: IrqInputs = IrqInputs(1 << 1);

/// The hardware request line of vector `n` (1–26); `None` otherwise.
#[must_use]
pub const fn int_line(n: u8) -> Option<IrqInputs> {
    if n >= 1 && n <= 26 { IrqInputs::line(n) } else { None }
}

/// Where the strobes start among the interrupt inputs.
const STROBES: u32 = 32;

/// The strobe of the request line `line` ([`int_line`]). A line that is high before and after a node's
/// [`Processor::set_irq_inputs`] and whose strobe has moved has fallen and risen between: an edge, so a request of its
/// own (the die's core sees every fall: [`crate::facts::LineFall::AtOnce`]). Which way it moves says nothing.
#[must_use]
pub const fn strobe(line: IrqInputs) -> IrqInputs {
    IrqInputs(line.0 << STROBES)
}

impl<B: C55xBus> RunOn<B> for Lead3<B> {
    fn run(&mut self, bus: &mut B, limit: Time) -> RunExit {
        self.run_ahead(bus, limit, limit)
    }
}

impl<B: C55xBus> Lead3<B> {
    /// Run-ahead (`docs/architecture/machine.md#run-ahead`): [`RunOn::run`] to `limit` across the machine's steps,
    /// `edge` the end of the node's current step (taken as `limit` when later). At an edge before the limit the bus
    /// either crosses into the step holding the local time
    /// ([`StepCrossing::cross_step`](ngfxe_emu_core::StepCrossing::cross_step)) or the run returns [`RunExit::Limit`]
    /// there. A last bundle longer than a step may pass the edge and the limit at once; the run then ends in the last
    /// step before the limit if the bus crosses to it, as a translated run does, so where the machine stands does not
    /// depend on which ran.
    ///
    /// The wait-loop skip ([`crate::spin`]) runs when the run may cross steps, the bus counts its quiet accesses
    /// ([`C55xBus::quiet`]) and no breakpoint is set: a confirmed waiting loop is fast-forwarded toward the limit.
    #[inline]
    pub fn run_ahead(&mut self, bus: &mut B, limit: Time, edge: Time) -> RunExit {
        self.run_ahead_with(bus, limit, edge, None)
    }

    /// [`Lead3::run_ahead`] with translated code (`docs/architecture/processors-and-dsp.md#the-code-translator`):
    /// before each bundle it would interpret, the core offers `blocks` the run up to the limit, or up to the step's
    /// edge when the bus would not cross it ([`StepCrossing::may_cross`](ngfxe_emu_core::StepCrossing::may_cross)).
    /// It makes no offer when the bus already asks for the core back after any bundle
    /// ([`StepCrossing::yield_after_step`](ngfxe_emu_core::StepCrossing::yield_after_step): a step observer, a step
    /// that met an event), and asks the bus after a translated run as after a bundle. `None` is [`Lead3::run_ahead`];
    /// a filter the translator lends ([`crate::xlat::Blocks::lend_filter`]) refuses offers here without a call.
    #[inline]
    pub fn run_ahead_with(
        &mut self,
        bus: &mut B,
        limit: Time,
        edge: Time,
        mut blocks: Option<&mut dyn crate::xlat::Blocks<B>>,
    ) -> RunExit {
        let mut filter = blocks.as_deref_mut().and_then(|x| x.lend_filter());
        // at the run's rate (fixed for the run)
        if let Some(f) = filter.as_mut() {
            f.at_rate(&self.clock);
        }
        let exit = self.run_ahead_loop(bus, limit, edge, blocks.as_deref_mut(), filter.as_mut());
        if let (Some(x), Some(f)) = (blocks, filter) {
            x.return_filter(f);
        }
        exit
    }

    /// [`Lead3::run_ahead_with`]'s loop, with the translator's `filter` when it lent one.
    #[inline]
    fn run_ahead_loop<'o>(
        &mut self,
        bus: &mut B,
        limit: Time,
        edge: Time,
        mut blocks: Option<&mut (dyn crate::xlat::Blocks<B> + 'o)>,
        mut filter: Option<&mut alloc::boxed::Box<crate::xlat::OfferFilter>>,
    ) -> RunExit {
        let mut edge = edge.0.min(limit.0);
        let mut spin = (edge < limit.0 && self.run.bps.is_empty() && bus.quiet().is_some())
            .then(|| crate::spin::Spin::new(self.core.regs));
        let nops = bus.pass_nops();
        let moves = nops && bus.pass_moves();
        // the step's frame on its fast path: the bus said no to yielding after the last bundle (or block) and nothing
        // since can change that (a crossing changes nothing it answers; a poll's visit asks only `port_steady`; no wait
        // passed, no loop skipped), so the next offer need not ask again
        let mut said_no = false;
        loop {
            if self.run.stop.is_some() {
                return RunExit::Stop;
            }
            if self.clock.local >= edge {
                if self.clock.local >= limit.0 {
                    // a last bundle longer than a step (a fill's or a port's wait, a single repeat) may have passed the
                    // step's end and the limit at once: cross into the last step before the limit, as a translated run
                    // that reaches the limit does (below); a step that met an event is not crossed
                    if edge < limit.0 {
                        let _ = bus.cross_step(limit.0 - 1);
                    }
                    return RunExit::Limit;
                }
                match bus.cross_step(self.clock.local) {
                    Some(e) => edge = e.min(limit.0),
                    None => return RunExit::Limit,
                }
            }
            if !self.run.bps.is_empty() && self.run.pending == Pending::None {
                let pc = self.core.regs.pc;
                if self.run.bps.stops_at(pc) {
                    return RunExit::Breakpoint { pc: u64::from(pc) };
                }
            }
            // the repeated-NOP wait (`crate::nopwait`): when the boundary before an iteration, taken as the step takes
            // it, changed nothing, the iterations that start before the run's end pass as time
            let mut bounded = false;
            if nops
                && self.core.regs.loop_ctx & crate::regs::loop_ctx::SINGLE != 0
                && let Some(w) = self.nop_wait()
            {
                said_no = false;
                match self.wait_boundary(bus) {
                    Err(exit) => return exit,
                    Ok(false) => bounded = true,
                    Ok(true) => {
                        // to the run's limit, crossing into the step the core lands in (`cross_landing`); when the
                        // bus will not cross, to this step's end (`spin_at`'s rule)
                        let (mut m, land) = self.nop_landing(w, limit.0);
                        if !Self::cross_landing(bus, land, limit.0, &mut edge) {
                            m = self.nop_landing(w, edge).0;
                        }
                        if m != 0 {
                            self.nop_apply(w, m);
                            continue;
                        }
                        bounded = true;
                    }
                }
            }
            // the poll wait (`crate::pollwait`): in a confirmed poll whose read the bus holds steady, with the confirmed
            // answer or one the poll goes on alike with, when the boundary changed nothing, the bundles that start
            // before the run's end and the read's steady end pass as time (landing as the repeated-NOP wait does)
            if nops
                && !bounded
                && let Some(w) = self.poll_wait()
                && let Some((answer, until)) = bus.port_steady(w.port)
                && (answer == w.answer || self.poll_answers(w, answer))
            {
                said_no = false;
                match self.wait_boundary(bus) {
                    Err(exit) => return exit,
                    Ok(false) => bounded = true,
                    Ok(true) => {
                        let t = limit.0.min(until);
                        let (mut m, land) = self.poll_landing(w, t);
                        if m != 0 && !Self::cross_landing(bus, land, limit.0, &mut edge) {
                            m = self.poll_landing(w, edge.min(t)).0;
                        }
                        if m != 0 {
                            let from = self.clock;
                            let reads = self.poll_apply(w, m);
                            let at = |i: u64| Self::poll_read_at(&from, w, i);
                            bus.pass_port_reads_at(w.port, self.poll_pcs[0], reads, &at);
                            continue;
                        }
                        bounded = true;
                    }
                }
            }
            if !bounded
                && let Some(x) = blocks.as_deref_mut()
                && (said_no || !bus.yield_after_step())
            {
                let to = if edge < limit.0 && bus.may_cross() {
                    limit.0
                } else {
                    edge
                };
                let (pc0, n0) = (self.core.regs.pc, self.core.instret);
                let ran = if let Some(f) = filter.as_deref_mut() {
                    if f.refuse(&self.clock, to, pc0) {
                        0
                    } else {
                        x.run_offered(self, bus, to, edge, f)
                    }
                } else {
                    x.run_blocks(self, bus, to, edge)
                };
                if ran != 0 {
                    if bus.yield_after_step() {
                        return RunExit::Yield;
                    }
                    said_no = true;
                    // the poll wait: a poll's branch run as a block is its visit of the head
                    if nops {
                        self.poll_after_block(bus, pc0, n0);
                    }
                    // a run that passed the edge and reached the limit: cross into the last step before the limit, as
                    // the interpreter does (above)
                    if self.clock.local >= limit.0
                        && edge < limit.0
                        && let Some(e) = bus.cross_step(limit.0 - 1)
                    {
                        edge = e.min(limit.0);
                    }
                    continue;
                }
            }
            // the repeated move (`crate::movepass`): a copy or a fill the translator declined
            if moves && !bounded && self.core.regs.loop_ctx & crate::regs::loop_ctx::SINGLE != 0 {
                match self.try_move(bus, limit.0, edge) {
                    Moved::No => {}
                    Moved::Bounded => bounded = true,
                    Moved::On(e) => {
                        edge = e;
                        said_no = true;
                        continue;
                    }
                    Moved::Exit(exit) => return exit,
                }
            }
            let ran = if bounded { self.bundle(bus) } else { self.step(bus) };
            match ran {
                Step::Ran => {}
                Step::Idle => return RunExit::Gated,
                Step::Stopped => return RunExit::Stop,
            }
            if bus.yield_after_step() {
                return RunExit::Yield;
            }
            said_no = true;
            if nops && let Some(from) = self.run.last.bundle {
                self.poll_visit(bus, from);
            }
            if let Some(s) = spin.as_mut()
                && let Some(from) = self.run.last.bundle
                && self.core.regs.pc < from
                && from - self.core.regs.pc <= crate::spin::REACH
                && self.core.regs.loop_ctx == 0
            {
                said_no = false;
                self.spin_at(bus, s, limit.0, &mut edge);
            }
        }
    }

    /// Takes a wait's boundary as the step does. The run's exit when the core stops or idles there; `true` when it
    /// changed nothing (registers, tripwires) and the bus, asked only then, does not want the core back, so the wait
    /// may pass; `false` when it took an interrupt or changed something, the bundle at the pc running next with no
    /// boundary before it.
    #[inline(always)]
    pub(crate) fn wait_boundary(&mut self, bus: &mut B) -> Result<bool, RunExit> {
        let before = (self.core.regs, self.core.trips);
        match self.boundary(bus) {
            Boundary::Stopped => Err(RunExit::Stop),
            Boundary::Idle => Err(RunExit::Gated),
            Boundary::Open => Ok((self.core.regs, self.core.trips) == before && !bus.yield_after_step()),
            Boundary::Taken(_) => Ok(false),
        }
    }

    /// For a wait landing at `land`, at or past an `edge` before the run's `limit`: asks the bus to cross to the step
    /// it lands in (at most the last step before the limit) and moves `edge` to that step's end. `false` when the bus
    /// will not cross, so the wait lands at this step's end (`spin_at`'s rule).
    #[inline(always)]
    fn cross_landing(bus: &mut B, land: u64, limit: u64, edge: &mut u64) -> bool {
        if land >= *edge && *edge < limit {
            match bus.cross_step(land.min(limit - 1)) {
                Some(e) => *edge = e.min(limit),
                None => return false,
            }
        }
        true
    }

    /// The interrupt inputs the node set last.
    #[must_use]
    pub fn irq_lines(&self) -> IrqInputs {
        self.run.lines
    }
}

impl<B: C55xBus> Processor for Lead3<B> {
    /// The lines the next boundary samples, unless the bus drives its own ([`C55xBus::irq_inputs`]). Where the bus's
    /// core sees a fall at once ([`crate::facts::LineFall`]), a line low now is low to the edge detector, whatever the
    /// line does before that boundary, and so is one whose strobe moved since the core last looked ([`strobe`]).
    fn set_irq_inputs(&mut self, lines: IrqInputs) {
        self.run.lines = lines;
        if matches!(B::CORE.line_fall, crate::facts::LineFall::AtOnce) {
            let strobed = (self.core.regs.lines ^ lines.0) >> STROBES;
            self.core.regs.lines &= lines.0 & !strobed;
        }
    }

    fn reset(&mut self, kind: ResetKind) {
        match kind {
            ResetKind::PowerOn | ResetKind::Purx => self.hardware_reset(),
            ResetKind::Software => self.software_reset(),
            ResetKind::Block => {}
        }
    }

    /// Drops the pre-decoded code of the program bytes in `range` (another master's writes, a device's own).
    fn invalidate_code(&mut self, range: AddrRange) {
        let lo = u32::try_from(range.start.min(u64::from(PROG_MASK) + 1)).unwrap_or(u32::MAX);
        let hi = u32::try_from(range.end.min(u64::from(PROG_MASK) + 1)).unwrap_or(u32::MAX);
        self.invalidate(lo, hi);
    }

    /// The `lead3` section ([`crate::state`]).
    fn visit(&mut self, v: &mut dyn Visitor) {
        Visit::visit(self, v);
    }

    fn debug(&mut self) -> &mut dyn DebugPort {
        self
    }
}

/// The debug port's registers: the register file by number to CFCT ([`crate::regs`]' numbering, LSD1's), then
/// DBIER0:DBIER1 as one.
const DEBUG_REGS: usize = 67;

/// The debug port's index of DBIER0:DBIER1, read and written as one 32-bit value.
const DBIER: usize = DEBUG_REGS - 1;

impl<B: C55xBus> DebugPort for Lead3<B> {
    fn reg_count(&self) -> usize {
        DEBUG_REGS
    }

    fn reg_name(&self, i: usize) -> &str {
        match i {
            DBIER => "DBIER0:DBIER1",
            _ if i < DBIER => REG_NAMES[i],
            _ => "",
        }
    }

    /// The register file by number ([`crate::regs`]' numbering), except PC (the next bundle's address, a debugger's
    /// pending pc write included) and DBIER0:DBIER1 as one.
    fn reg(&self, i: usize) -> Option<u64> {
        let r = &self.core.regs;
        match i {
            63 => Some(u64::from(self.pc_now())),
            DBIER => Some(u64::from(r.dbier[0]) << 16 | u64::from(r.dbier[1])),
            _ if i < DBIER => r.by_id(i),
            _ => None,
        }
    }

    /// Writes a register, cut to its width; a status register goes in whole with the DP view and no layout effects (a
    /// debugger's write is not an instruction). The next run enters at a written PC. `false` for a value too wide or
    /// no such register.
    fn set_reg(&mut self, i: usize, v: u64) -> bool {
        let fits = |bits: u32| v >> bits == 0;
        let r = &mut self.core.regs;
        match i {
            0..=3 if v <= AC_MASK => r.ac[i] = v,
            4..=7 if fits(16) => r.t[i - 4] = v as u16,
            8..=15 if fits(16) => r.ar[i - 8] = v as u16,
            16..=23 if v <= u64::from(PAGE_MASK) => r.arh[i - 16] = v as u8,
            24 if fits(16) => r.cdp = v as u16,
            25 if v <= u64::from(PAGE_MASK) => r.cdph = v as u8,
            26 if fits(16) => r.dp = v as u16,
            27 if v <= u64::from(PAGE_MASK) => r.dph = v as u8,
            28 if v <= u64::from(PAGE_MASK) => r.mdp05 = v as u8,
            29 if v <= u64::from(PAGE_MASK) => r.mdp67 = v as u8,
            30 if fits(9) => r.pdp = v as u16,
            31 if fits(16) => r.sp = v as u16,
            32 if fits(16) => r.ssp = v as u16,
            33 if v <= u64::from(PAGE_MASK) => r.sph = v as u8,
            34..=36 if fits(16) => r.bk[i - 34] = v as u16,
            37..=41 if fits(16) => r.bsa[i - 37] = v as u16,
            42..=43 if fits(16) => r.trn[i - 42] = v as u16,
            44..=45 if fits(16) => r.brc[i - 44] = v as u16,
            46 if fits(16) => r.brs1 = v as u16,
            47..=48 if fits(24) => r.rsa[i - 47] = v as u32,
            49..=50 if fits(24) => r.rea[i - 49] = v as u32,
            51 if fits(16) => r.csr = v as u16,
            52 if fits(16) => r.rptc = v as u16,
            53..=54 if fits(16) => r.ier[i - 53] = v as u16,
            55..=56 if fits(16) => r.ifr[i - 55] = v as u16,
            57 if fits(16) => r.ivpd = v as u16,
            58 if fits(16) => r.ivph = v as u16,
            59 if fits(16) => r.set_st0(v as u16),
            60..=62 if fits(16) => r.st[i - 59] = v as u16,
            63 if fits(24) => {
                self.run.pending = Pending::Branch(v as u32);
                self.run.bps.clear_resume();
            }
            64 if fits(24) => r.reta = v as u32,
            65 if fits(8) => r.cfct = v as u8,
            66 if fits(32) => r.dbier = [(v >> 16) as u16, v as u16],
            _ => return false,
        }
        self.core.regs.mask();
        true
    }

    fn pc(&self) -> u64 {
        u64::from(self.pc_now())
    }

    /// `virt` is the same address: the C55x has no MMU. `false` when all eight are set or the address is past 24
    /// bits.
    fn add_breakpoint(&mut self, addr: u64, virt: bool) -> bool {
        let _ = virt;
        let Ok(a) = u32::try_from(addr) else {
            return false;
        };
        if a > PROG_MASK {
            return false;
        }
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

impl<B: C55xBus> Lead3<B> {
    /// The next bundle's address, a debugger's pending pc write included (a pending reset vector: the pc as it
    /// stands).
    fn pc_now(&self) -> u32 {
        match self.run.pending {
            Pending::Branch(pc) => pc,
            _ => self.core.regs.pc,
        }
    }
}

#[cfg(test)]
mod tests {
    //! Run-ahead against plain runs to the limit or to a refused step's end, and the wait-loop skip ([`crate::spin`])
    //! against the interpreted run.

    use alloc::boxed::Box;
    use alloc::vec::Vec;

    use ngfxe_emu_core::{Origin, RunExit, RunOn, Time};
    use ngfxe_isa_c55x::encode::encode_bits;

    use crate::bus::{BusFault, C55xBus, Quiet};
    use crate::config::Config;
    use crate::harness::BareBus;
    use crate::xlat::{Blocks, OfferFilter};
    use crate::{Lead3, Tripwires};

    fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)]) {
        let e = encode_bits(bits, fields, false, None, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
        out.extend_from_slice(e.bytes());
    }

    /// A bus with steps of `step` master ticks, the machine at step `now`: it crosses every step's end but `refuse`'s,
    /// counts what the tests compare, allows the wait-loop skip when `quiet`, and makes each plain read wait `wait`.
    struct Steps {
        bus: BareBus,
        step: u64,
        now: u64,
        refuse: Option<u64>,
        crossed: u64,
        quiet: bool,
        reads: u64,
        other: u64,
        bundles: u64,
        wait: u64,
        waited: u64,
    }

    impl Steps {
        fn new(bus: BareBus, refuse: Option<u64>, quiet: bool) -> Steps {
            Steps {
                bus,
                step: 90,
                now: 0,
                refuse,
                crossed: 0,
                quiet,
                reads: 0,
                other: 0,
                bundles: 0,
                wait: 0,
                waited: 0,
            }
        }
    }

    impl C55xBus for Steps {
        fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
            self.bus.fetch(addr, buf)
        }
        fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
            self.reads += 1;
            self.waited += self.wait;
            self.bus.read(word, at)
        }
        fn take_wait(&mut self) -> u64 {
            core::mem::take(&mut self.waited)
        }
        fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
            self.other += 1;
            self.bus.write(word, value, at)
        }
        fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
            self.other += 1;
            self.bus.io_read(port, at)
        }
        fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
            self.other += 1;
            self.bus.io_write(port, value, at)
        }

        fn quiet(&mut self) -> Option<Quiet> {
            self.quiet.then_some(Quiet {
                reads: self.reads,
                other: self.other,
            })
        }
        fn skip_quiet(&mut self, reads: u64) {
            self.reads += reads;
        }
    }

    impl ngfxe_emu_core::StepCrossing for Steps {
        fn yield_after_step(&mut self) -> bool {
            self.bundles += 1;
            false
        }

        fn cross_step(&mut self, local: u64) -> Option<u64> {
            let to = local / self.step;
            assert!(to > self.now, "a crossing moves the machine on");
            if self.refuse.is_some_and(|r| self.now <= r && r < to) {
                return None;
            }
            self.crossed += to - self.now;
            self.now = to;
            Some((to + 1) * self.step)
        }
    }

    /// A RAM holding `code` at program byte 0x1000, data word 0x4000 holding 0x1234.
    fn bus_with(code: &[u8]) -> BareBus {
        let mut b = BareBus::new();
        b.map_ram("ram", 0, 0x2_0000);
        b.load(0x1000, code);
        b.put_words(0x4000, &[0x1234]);
        b
    }

    /// A loop at 0x1000: `MOV #40h, MDP05` (3 bytes) and `B` back to it.
    fn bus() -> BareBus {
        let mut code = Vec::new();
        asm(&mut code, "0001011E xxxxxkkk kkkk0001", &[(b'k', 0x40)]);
        asm(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x7B)]); // B -5: to 0x1000
        bus_with(&code)
    }

    /// The operand byte of `*AR0` (no modification).
    const STAR_AR0: u32 = 1;

    /// A waiting loop at 0x1000: `MOV *AR0, AC0` (a read of data word 0x4000) and `B` back to it.
    fn waiting() -> BareBus {
        let mut code = Vec::new();
        asm(&mut code, "1010DDDD MMMMMMMM", &[(b'D', 0), (b'M', STAR_AR0)]);
        asm(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x7C)]); // B -4: to 0x1000
        bus_with(&code)
    }

    /// A counting loop at 0x1000: `ADD AC1, AC0` (AC1 = 1: AC0 counts) and `B` back to it.
    fn counting() -> BareBus {
        let mut code = Vec::new();
        asm(&mut code, "0010010E SSSSDDDD", &[(b'S', 1), (b'D', 0)]);
        asm(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x7C)]); // B -4: to 0x1000
        bus_with(&code)
    }

    /// A writing loop at 0x1000: `MOV AC0, *AR0` (the same value each time) and `B` back to it.
    fn writing() -> BareBus {
        let mut code = Vec::new();
        asm(&mut code, "1100SSSS MMMMMMMM", &[(b'S', 0), (b'M', STAR_AR0)]); // not-a-model-name: an opcode bit pattern
        asm(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x7C)]); // B -4: to 0x1000
        bus_with(&code)
    }

    fn core<B: C55xBus>() -> Lead3<B> {
        let mut c = Lead3::new(Config::lead3());
        c.force_pc(0x1000);
        c.regs_mut().ar[0] = 0x4000;
        c.regs_mut().ac[1] = 1;
        c
    }

    /// Where a core stands: its registers, counts and time.
    fn at<B: C55xBus>(c: &Lead3<B>) -> (crate::Regs, u64, u64, u64) {
        (*c.regs(), c.instret(), c.cycles(), c.local().0)
    }

    /// Where a core stands, its tripwires and its instruction cache's counts too.
    fn whole<B: C55xBus>(c: &Lead3<B>) -> (crate::Regs, u64, u64, u64, Tripwires, [u64; 4]) {
        let (r, i, y, l) = at(c);
        (r, i, y, l, *c.tripwires(), c.icache().counts())
    }

    /// A translator that counts its offers and takes none.
    struct Refuses(u64);

    impl<B: C55xBus> Blocks<B> for Refuses {
        fn run_blocks(&mut self, _: &mut Lead3<B>, _: &mut B, _: u64, _: u64) -> u64 {
            self.0 += 1;
            0
        }
    }

    /// A run ahead offered to a translator that refuses every offer asks the bus whether to yield once a bundle, plus
    /// once before the first offer (a crossing changes nothing the bus answers); the waiting loop's skip asks again.
    #[test]
    fn the_run_asks_the_bus_once_a_bundle() {
        for (name, make, quiet) in [
            ("plain", bus as fn() -> BareBus, false),
            ("waiting", waiting, false),
            ("waiting, skipped", waiting, true),
            ("counting", counting, false),
            ("writing", writing, false),
        ] {
            let mut c = core::<Steps>();
            let mut b = Steps::new(make(), None, quiet);
            let mut x = Refuses(0);
            assert_eq!(
                c.run_ahead_with(&mut b, Time(90 * 2_000), Time(90), Some(&mut x)),
                RunExit::Limit,
                "{name}"
            );
            assert!(b.crossed > 0, "{name}: no step crossed");
            if !quiet {
                assert!(x.0 > 1_000, "{name}: {} offers", x.0);
                assert_eq!(b.bundles, x.0 + 1, "{name}: one ask a bundle");
            }
        }
    }

    /// A translator that takes no run but keeps the offers' filter as `ngfxe-xlat-c55x`'s does: it lends it, refuses
    /// through it when called, and counts the offers past it, its own look marking the pc's counter (a block being made
    /// at 0x1000, a hot pc elsewhere) and taking the makings' poll at its turn.
    struct Filters {
        filter: Option<Box<OfferFilter>>,
        /// Whether it lends its filter.
        lend: bool,
        /// `run_blocks`' calls, the offers past the filter, the lendings.
        calls: u64,
        offered: u64,
        lent: u64,
    }

    impl Filters {
        fn new(lend: bool) -> Filters {
            let mut f = OfferFilter::new(20, true, true, 8, 5);
            f.away = true;
            Filters {
                filter: Some(Box::new(f)),
                lend,
                calls: 0,
                offered: 0,
                lent: 0,
            }
        }

        /// The translator's own look at an offer past the filter `f`, at `pc`.
        fn look(offered: &mut u64, f: &mut OfferFilter, pc: u32) -> u64 {
            *offered += 1;
            if f.away && f.poll <= 1 {
                f.poll = 5;
            }
            if let Some(c) = f.cold.get_mut(OfferFilter::slot(pc))
                && *c < OfferFilter::COUNTS_BELOW
            {
                *c = if pc == 0x1000 {
                    OfferFilter::MAKING
                } else {
                    OfferFilter::HOT
                };
            }
            0
        }
    }

    impl<B: C55xBus> Blocks<B> for Filters {
        fn run_blocks(&mut self, core: &mut Lead3<B>, _: &mut B, limit: u64, _: u64) -> u64 {
            self.calls += 1;
            let Some(f) = self.filter.as_mut() else {
                panic!("the translator called with its filter lent");
            };
            f.at_rate(core.clock());
            if f.refuse(core.clock(), limit, core.regs().pc) {
                return 0;
            }
            Self::look(&mut self.offered, f, core.regs().pc)
        }

        fn lend_filter(&mut self) -> Option<Box<OfferFilter>> {
            if !self.lend {
                return None;
            }
            self.lent += 1;
            Some(self.filter.take().unwrap_or_else(|| panic!("the filter lent twice")))
        }

        fn return_filter(&mut self, filter: Box<OfferFilter>) {
            assert!(self.filter.is_none(), "a filter given back that was not lent");
            self.filter = Some(filter);
        }

        fn run_offered(&mut self, core: &mut Lead3<B>, _: &mut B, _: u64, _: u64, f: &mut Box<OfferFilter>) -> u64 {
            assert!(
                self.filter.is_none(),
                "an offer past the lent filter with a filter at home"
            );
            Self::look(&mut self.offered, f, core.regs().pc)
        }
    }

    /// Runs ahead with a lent filter end where runs whose every offer is the translator's call end (the core, the bus,
    /// the filter, the offers past it); every offer is refused in the loop or is the translator's, never a call while
    /// the filter is lent.
    #[test]
    fn the_offers_refused_in_the_loop_are_the_translators() {
        for (name, make) in [
            ("plain", bus as fn() -> BareBus),
            ("waiting", waiting),
            ("counting", counting),
            ("writing", writing),
        ] {
            let mut runs = Vec::new();
            for lend in [false, true] {
                let mut c = core::<Steps>();
                let mut b = Steps::new(make(), None, false);
                // steps of 100 cycles: an offer's run to the step's edge mostly long enough for a chain's start
                b.step = 1_800;
                let mut x = Filters::new(lend);
                let mut exits = Vec::new();
                for _ in 0..60 {
                    let (limit, edge) = (c.local().0 + 1_800 * 3, (b.now + 1) * b.step);
                    exits.push(c.run_ahead_with(&mut b, Time(limit), Time(edge), Some(&mut x)));
                    assert!(x.filter.is_some(), "{name}: the filter home after the run");
                }
                let f = x.filter.take().map(|f| *f).unwrap_or_default();
                runs.push((
                    exits,
                    whole(&c),
                    b.crossed,
                    b.reads,
                    b.other,
                    f,
                    x.offered,
                    x.calls,
                    x.lent,
                ));
            }
            let (old, new) = (&runs[0], &runs[1]);
            assert_eq!(
                (&old.0, old.1, old.2, old.3, old.4, old.6),
                (&new.0, new.1, new.2, new.3, new.4, new.6),
                "{name}"
            );
            let (fo, fnew) = (&old.5, &new.5);
            assert_eq!(
                (&fo.cold, fo.quick, fo.short, fo.poll),
                (&fnew.cold, fnew.quick, fnew.short, fnew.poll),
                "{name}: the filter"
            );
            // the baseline lends nothing (every offer a call); the lent filter: no call
            assert_eq!(old.8, 0, "{name}");
            assert_eq!(new.7, 0, "{name}: the translator called with its filter lent");
            assert_eq!(
                old.7,
                new.6 + fnew.quick[0] + fnew.quick[1] + fnew.short,
                "{name}: the offers"
            );
            assert_eq!(new.8, 60, "{name}: lent once a run");
            assert!(
                fnew.quick[0] > 0 && fnew.quick[1] > 1_000 && fnew.short > 60 && new.6 > 100,
                "{name}: {:?} {} {} past",
                fnew.quick,
                fnew.short,
                new.6
            );
        }
    }

    #[test]
    fn a_run_ahead_crossing_every_step_is_the_run_to_its_limit() {
        // steps of 90 master ticks (the UPP's), the core's default clock (18 ticks a cycle): bundles straddle steps
        let (step, limit) = (90, 90 * 1_000);
        let mut a = core::<BareBus>();
        let mut ab = bus();
        assert_eq!(a.run(&mut ab, Time(limit)), RunExit::Limit);
        let mut b = core::<Steps>();
        let mut bb = Steps::new(bus(), None, false);
        assert_eq!(b.run_ahead(&mut bb, Time(limit), Time(step)), RunExit::Limit);
        assert_eq!(at(&a), at(&b));
        assert!(a.instret() > 100, "{}", a.instret());
        // the machine stands at the step its last bundle started in: before the limit's
        assert_eq!(bb.crossed, bb.now);
        assert!(
            bb.now < limit / step && bb.now * step < b.local().0,
            "{} {}",
            bb.now,
            b.local().0
        );
    }

    /// With reads that wait 200 master ticks (each read bundle spans more than two steps), a run whose last bundle
    /// passes the limit crosses into the last step before it, wherever that bundle started; a refused step is not
    /// crossed.
    #[test]
    fn a_run_whose_last_bundle_passes_its_limit_crosses_into_the_last_step_before_it() {
        let step = 90;
        let mut behind = 0;
        for k in 300..340 {
            let limit = k * step;
            let mut a = core::<Steps>();
            let mut ab = Steps::new(waiting(), None, false);
            ab.wait = 200;
            assert_eq!(a.run_ahead(&mut ab, Time(limit), Time(step)), RunExit::Limit);
            assert!(a.local().0 >= limit);
            assert_eq!(
                ab.now,
                k - 1,
                "the limit {limit}: the machine at the last step before it"
            );
            assert_eq!(ab.crossed, ab.now);
            // count the cases where a bundle that starts before the last step passes the limit
            let mut b = core::<Steps>();
            let mut bb = Steps::new(waiting(), None, false);
            bb.wait = 200;
            b.run_ahead(&mut bb, Time(limit - step), Time(step));
            if b.local().0 >= limit {
                behind += 1;
            }
            // the same run with that last step refused: the machine stays where the run's last crossing left it
            let mut c = core::<Steps>();
            let mut cb = Steps::new(waiting(), Some(k - 2), false);
            cb.wait = 200;
            assert_eq!(c.run_ahead(&mut cb, Time(limit), Time(step)), RunExit::Limit);
            assert!(cb.now <= k - 2, "{} {k}", cb.now);
        }
        assert!(behind > 0, "no last bundle started before the last step");
    }

    #[test]
    fn a_run_ahead_returns_at_the_end_of_a_step_the_bus_refuses() {
        let (step, limit) = (90, 90 * 1_000);
        for refuse in [0, 1, 7, 500] {
            let edge = (refuse + 1) * step;
            let mut a = core::<BareBus>();
            let mut ab = bus();
            assert_eq!(a.run(&mut ab, Time(edge)), RunExit::Limit);
            let mut b = core::<Steps>();
            let mut bb = Steps::new(bus(), Some(refuse), false);
            assert_eq!(b.run_ahead(&mut bb, Time(limit), Time(step)), RunExit::Limit);
            assert_eq!(at(&a), at(&b), "refused at step {refuse}");
            assert_eq!(bb.now, refuse, "the machine at the refused step");
        }
    }

    #[test]
    fn a_run_with_an_edge_past_its_limit_is_the_run() {
        let mut a = core::<BareBus>();
        let mut ab = bus();
        a.run(&mut ab, Time(9_000));
        let mut b = core::<BareBus>();
        let mut bb = bus();
        // a bus with no steps (the default `cross_step`) and an edge past the limit: no crossing is asked
        assert_eq!(b.run_ahead(&mut bb, Time(9_000), Time(u64::MAX)), RunExit::Limit);
        assert_eq!(at(&a), at(&b));
        // an edge before the limit with a bus with no steps: the run to the edge
        let mut c = core::<BareBus>();
        let mut cb = bus();
        c.run(&mut cb, Time(900));
        let mut d = core::<BareBus>();
        let mut db = bus();
        assert_eq!(d.run_ahead(&mut db, Time(9_000), Time(900)), RunExit::Limit);
        assert_eq!(at(&c), at(&d));
    }

    /// Runs a loop ahead to `limit` interpreted and with the skip (`refuse` refused), checks both end alike, and
    /// returns the bundles each ran.
    fn interpreted_and_skipped(loop_: fn() -> BareBus, limit: u64, refuse: Option<u64>) -> (u64, u64) {
        let mut a = core::<Steps>();
        let mut ab = Steps::new(loop_(), refuse, false);
        let ea = a.run_ahead(&mut ab, Time(limit), Time(90));
        let mut b = core::<Steps>();
        let mut bb = Steps::new(loop_(), refuse, true);
        let eb = b.run_ahead(&mut bb, Time(limit), Time(90));
        assert_eq!(ea, eb);
        assert_eq!(whole(&a), whole(&b));
        assert_eq!(
            (ab.reads, ab.other, ab.now, ab.crossed),
            (bb.reads, bb.other, bb.now, bb.crossed)
        );
        (ab.bundles, bb.bundles)
    }

    #[test]
    fn a_waiting_loop_is_skipped_to_the_limit_exactly() {
        for limit in [90 * 1_000, 90 * 1_000 + 7, 90 * 777 + 45, 1_234_567] {
            let (interpreted, skipped) = interpreted_and_skipped(waiting, limit, None);
            assert!(interpreted > 1_000 && skipped < 12, "{interpreted} {skipped}");
            // a loop with no memory access at all is a waiting loop too
            let (interpreted, skipped) = interpreted_and_skipped(bus, limit, None);
            assert!(interpreted > 1_000 && skipped < 12, "{interpreted} {skipped}");
        }
    }

    #[test]
    fn the_skip_stops_at_a_step_the_bus_will_not_cross() {
        for refuse in [0, 3, 40, 900] {
            let (interpreted, skipped) = interpreted_and_skipped(waiting, 90 * 1_000, Some(refuse));
            assert!(skipped <= interpreted, "{interpreted} {skipped}");
        }
    }

    #[test]
    fn a_loop_that_counts_or_writes_is_interpreted() {
        for loop_ in [counting as fn() -> BareBus, writing] {
            let (interpreted, skipped) = interpreted_and_skipped(loop_, 90 * 1_000, None);
            assert_eq!(interpreted, skipped);
        }
    }

    #[test]
    fn a_breakpoint_turns_the_skip_off() {
        use ngfxe_emu_core::DebugPort;
        let mut b = core::<Steps>();
        let mut bb = Steps::new(waiting(), None, true);
        assert!(b.add_breakpoint(0x3000, false));
        assert_eq!(b.run_ahead(&mut bb, Time(90 * 1_000), Time(90)), RunExit::Limit);
        assert!(bb.bundles > 1_000, "{}", bb.bundles);
    }
}
