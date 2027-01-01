// SPDX-License-Identifier: MPL-2.0

//! [`Lead3`]: the core and the step.
//!
//! A step is one bundle at one boundary: [`Lead3::boundary`], then [`Lead3::bundle`]. A stop latches its report and
//! the core stays at the bundle; every later step stops at once until [`Lead3::take_stop`] takes the report.
//!
//! A stall is not a stop. On a bus that may stall, the core keeps the registers and tripwires each bundle starts from;
//! an access the bus holds ([`crate::BusFault::Stall`]) undoes the bundle, the next step runs it again with no
//! boundary before it, and the node charges the wait ([`Lead3::wait_until`]).
//!
//! From the same registers and tripwires a node may have the core go past a bundle that stopped
//! ([`Lead3::leave_out`]): its instructions are left out, what follows them runs.
//!
//! Time: the core counts cycles by the cost model and turns them into master ticks at its clock's rate (`num / den`
//! ticks a cycle, exact, the remainder carried). The node sets the rate from its DSPPLL model; where the model gives
//! none (before the PLL locks, on the untimed machine) [`Clock::DEFAULT`] holds: 130 MHz, 18 master ticks a cycle at
//! 2.34 GHz \[D: DSPPLL (10,0)\]. The bus's waits ([`crate::cost`]) are whole cycles at the rate of the moment.

use alloc::boxed::Box;

use ngfxe_emu_core::{Breakpoints, IrqInputs, Time};

use crate::bus::{BusFault, C55xBus};
use crate::clock::Clock;
use crate::config::Config;
use crate::exec::{self, Core, Exec};
use crate::icache::{ICache, ICacheModel};
use crate::predecode::{Bundle, Cache};
use crate::regs::{PROG_MASK, Regs, loop_ctx};
use crate::status::{self, Mode};
use crate::stop::{Stop, StopReport};
use crate::tripwire::{Trip, Tripwires};
use crate::unit::{Table, p};

/// What a step did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// A bundle ran.
    Ran,
    /// Nothing ran: the core idles (`IDLE`), or the bus stalled the bundle ([`Lead3::stalled`]).
    Idle,
    /// The core stopped ([`Lead3::take_stop`]).
    Stopped,
}

/// What a boundary did ([`Lead3::boundary`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// No interrupt was taken: the bundle at the pc runs next.
    Open,
    /// The interrupt of vector `n` was taken: the context is saved and the pc is at its handler.
    Taken(u8),
    /// The core idles (`IDLE`).
    Idle,
    /// The core stopped ([`Lead3::take_stop`]).
    Stopped,
}

/// Work that waits for the bus: a reset's vector fetch, a debugger's pc write, a stalled bundle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum Pending {
    /// Nothing.
    #[default]
    None,
    /// Fetch vector 0 through IVPD (a hardware or a software reset).
    ResetVector,
    /// A debugger's pc write.
    Branch(u32),
    /// The bundle at the pc stalled and was undone; it runs again with no boundary before it, since the stall held the
    /// pipeline inside it \[S\].
    Stalled,
}

/// How many execution breakpoints the debug port holds.
pub(crate) const BREAKPOINTS: usize = 8;

/// What the last step did at its boundary and where its bundle ran, for a trace (the `trace` feature's LSD1 writer).
/// Not state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Last {
    /// The vector entered at the boundary (0 for the reset vector, else the interrupt taken) and the pc it left (an
    /// interrupt's return address).
    pub entry: Option<(u8, u32)>,
    /// The bundle the step ran or stopped at, if it got that far.
    pub bundle: Option<u32>,
}

/// The machine-facing state outside the core. Only [`RunState::pending`] is state (the section's hidden group `L3H1`,
/// [`crate::state`]); the node sets the interrupt inputs again after a load.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunState {
    /// The interrupt inputs the node set last.
    pub(crate) lines: IrqInputs,
    /// Work waiting for the bus (the section's `run.pending`).
    pub(crate) pending: Pending,
    /// The latched stop.
    pub(crate) stop: Option<StopReport>,
    /// Breakpoints (program addresses).
    pub(crate) bps: Breakpoints<BREAKPOINTS>,
    /// What the last step did.
    pub(crate) last: Last,
    /// Whether bundles come from the pre-decode cache ([`Lead3::set_predecode`]).
    pub(crate) predecode: bool,
    /// The wait-loop skip's counts ([`crate::spin`]).
    pub(crate) spun: crate::spin::Spun,
    /// The repeated-NOP wait's counts ([`crate::nopwait`]).
    pub(crate) nops: crate::nopwait::NopWaits,
    /// Where the last repeated-NOP wait pass left the core (local time, instructions retired) after a boundary that
    /// took and changed nothing ([`crate::Lead3::nop_steady`]).
    pub(crate) nop_at: Option<(u64, u64)>,
    /// The poll wait's counts ([`crate::pollwait`]).
    pub(crate) polls: crate::pollwait::PollWaits,
    /// The repeated moves' counts ([`crate::movepass`]).
    pub(crate) moves: crate::movepass::MovePasses,
}

impl Default for RunState {
    fn default() -> RunState {
        RunState {
            lines: IrqInputs::NONE,
            pending: Pending::None,
            stop: None,
            bps: Breakpoints::default(),
            last: Last::default(),
            predecode: true,
            spun: crate::spin::Spun::default(),
            nops: crate::nopwait::NopWaits::default(),
            nop_at: None,
            polls: crate::pollwait::PollWaits::default(),
            moves: crate::movepass::MovePasses::default(),
        }
    }
}

/// The Lead3: TI's early C55x core as the UPP carries it, generic over the bus it runs on.
pub struct Lead3<B: C55xBus> {
    pub(crate) core: Core,
    pub(crate) clock: Clock,
    pub(crate) run: RunState,
    /// The instruction cache, for time only ([`crate::icache`]); state (`L3C1`). Boxed: only cacheable fetches touch
    /// it.
    pub(crate) icache: Box<ICache>,
    pub(crate) cache: Box<Cache<B>>,
    pub(crate) table: Box<Table<B>>,
    /// The semantics monomorphised for a parallel pair's context.
    pub(crate) pairs: Box<Table<B, true>>,
    /// The poll wait's record ([`crate::pollwait`]); not state.
    pub(crate) poll: Box<crate::pollwait::PollNote>,
    /// The poll wait candidate's H and J pcs (`u32::MAX`: none); not state. Kept out of the boxed record so the check
    /// after every bundle is two compares.
    pub(crate) poll_pcs: [u32; 2],
    /// What the bundle of the latched stop began with, for [`Lead3::leave_out`]; not state.
    began: Option<Box<(Regs, Tripwires)>>,
}

impl<B: C55xBus> Lead3<B> {
    /// A core with `cfg`'s knobs, in the hardware-reset register state; the first run fetches the reset vector
    /// (IVPD = `0xFFFF`: program byte `0xFFFF00`, SPRU371F §5.5) \[C:doc\].
    #[must_use]
    pub fn new(cfg: Config) -> Lead3<B> {
        Lead3 {
            core: Core::new(cfg),
            clock: Clock::DEFAULT,
            run: RunState {
                pending: Pending::ResetVector,
                ..RunState::default()
            },
            icache: Box::new(ICache::new()),
            cache: Box::new(Cache::new()),
            table: Box::new(Table::new()),
            pairs: Box::new(Table::new()),
            poll: Box::new(crate::pollwait::PollNote::new()),
            poll_pcs: [u32::MAX; 2],
            began: None,
        }
    }

    // ---- state -----------------------------------------------------------------------------------------------------

    /// The registers.
    #[must_use]
    pub fn regs(&self) -> &Regs {
        &self.core.regs
    }

    /// The registers, for a test or the debugger (the pre-decoded code stays valid: registers are not code).
    pub fn regs_mut(&mut self) -> &mut Regs {
        &mut self.core.regs
    }

    /// The knobs.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.core.cfg
    }

    /// Mode `m` as the configured layout places it.
    #[must_use]
    pub fn mode(&self, m: Mode) -> bool {
        self.core.mode_in(&self.core.regs, m)
    }

    /// INTM, wherever the layout puts it (the Lead3's `ST1_55` bit 10).
    #[must_use]
    pub fn intm(&self) -> bool {
        self.mode(Mode::Intm)
    }

    /// Sets mode `m`, for a test or the debugger ([`crate::status::set`]); `false`, writing nothing, where the layout
    /// has no place for it.
    pub fn set_mode(&mut self, m: Mode, v: bool) -> bool {
        status::set(self.core.cfg.status, &mut self.core.regs, m, v)
    }

    /// The tripwires' counters.
    #[must_use]
    pub fn tripwires(&self) -> &Tripwires {
        &self.core.trips
    }

    /// Instructions retired.
    #[must_use]
    pub fn instret(&self) -> u64 {
        self.core.instret
    }

    /// Cycles by the cost model.
    #[must_use]
    pub fn cycles(&self) -> u64 {
        self.core.cycles
    }

    /// The instruction cache: its lines and counts.
    #[must_use]
    pub fn icache(&self) -> &ICache {
        &self.icache
    }

    /// Whether the instruction cache serves fetches (the core has one, [`Config::icache`], and CAEN is set) and whether
    /// it is frozen (CAFRZ) (SPRU371F §2.10.4; on the Lead3's layout CAEN \[S\], CAFRZ \[U\]).
    #[must_use]
    pub fn icache_on(&self) -> (bool, bool) {
        icache_state(&self.core)
    }

    /// The clock.
    #[must_use]
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// The local time.
    #[must_use]
    pub fn local(&self) -> Time {
        Time(self.clock.local)
    }

    /// Sets the local time (the node's, at attach or after a gate).
    pub fn set_local(&mut self, t: Time) {
        self.clock.local = t.0;
        self.clock.frac = 0;
    }

    /// Whether the bundle at the pc stalled on the bus and waits to run again ([`crate::BusFault::Stall`]).
    #[must_use]
    pub fn stalled(&self) -> bool {
        self.run.pending == Pending::Stalled
    }

    /// Charges a stall's wait until `t`: the master ticks from the local time to `t`, as whole cycles at the clock's
    /// rate ([`Clock::cycles_of`]). Nothing when `t` is not ahead.
    pub fn wait_until(&mut self, t: Time) {
        let c = self.clock.cycles_of(t.0.saturating_sub(self.clock.local));
        self.core.cycles += c;
        self.clock.advance(c);
    }

    /// Sets the rate: `num / den` master ticks a cycle (`den` at least 1); the remainder restarts.
    pub fn set_rate(&mut self, num: u64, den: u64) {
        self.clock.num = num;
        self.clock.den = den.max(1);
        self.clock.frac = 0;
    }

    /// The semantics table (which rows have semantics, and whose).
    #[must_use]
    pub fn table(&self) -> &Table<B> {
        &self.table
    }

    /// Bundles decoded since the core was made (a pre-decode miss each).
    #[must_use]
    pub fn decodes(&self) -> u64 {
        self.cache.misses
    }

    /// Plants the mutation tests' defects (tests and the `faults` feature only).
    #[cfg(any(test, feature = "faults"))]
    pub fn set_faults(&mut self, f: crate::fault::Faults) {
        self.core.faults = f;
        self.cache.flush();
    }

    /// Whether a defect is planted (never without the `faults` feature); the waits then pass nothing and no translated
    /// block runs, so every bundle meets it.
    pub(crate) fn planted(&self) -> bool {
        #[cfg(any(test, feature = "faults"))]
        {
            self.core.faults != crate::fault::Faults::NONE
        }
        #[cfg(not(any(test, feature = "faults")))]
        {
            false
        }
    }

    /// Sets the pc and drops any pending reset (tests, the bare harness).
    pub fn force_pc(&mut self, pc: u32) {
        self.core.regs.pc = pc & PROG_MASK;
        self.run.pending = Pending::None;
    }

    /// Takes the latched stop report; the next step runs again.
    pub fn take_stop(&mut self) -> Option<StopReport> {
        self.run.stop.take()
    }

    /// Goes past the bundle the latched stop names as though its instructions were not there, and gives the report: no
    /// register, flag or pointer is changed by them, no memory written. What the bundle's place decides stands: a
    /// pending condition is spent, a repeat's count and a loop's turn go on, the next bundle follows. It counts as run
    /// and takes a cycle.
    ///
    /// `None`, with the stop still latched, where that can't be: the stop is not of such a kind
    /// ([`Stop::leaves_out`]); the bundle had already written memory or reached a port; the bus had not said that the
    /// bundle may stall ([`C55xBus::may_stall`]), so what it began with is gone; its place refuses it too.
    #[cold]
    pub fn leave_out(&mut self, bus: &mut B) -> Option<StopReport> {
        let report = self.run.stop.filter(|r| r.insn.is_some() && r.stop.leaves_out())?;
        let (regs, trips) = *self.began.take()?;
        let stopped = (self.core.regs, self.core.trips);
        (self.core.regs, self.core.trips) = (regs, trips);
        let pc = regs.pc;
        let bundle = crate::predecode::decode_bundle(bus, &self.table, self.core.cfg.page, pc);
        let (gone, cost) = if bundle.b().is_some() {
            let mut x = Exec::new_pair(&mut self.core, bus, pc, bundle.next, &self.pairs);
            (pass(&mut x, &bundle), x.cost())
        } else {
            let mut x = Exec::new(&mut self.core, bus, pc, bundle.next);
            (pass(&mut x, &bundle), x.cost())
        };
        if gone.is_err() {
            (self.core.regs, self.core.trips) = stopped;
            return None;
        }
        self.run.stop = None;
        self.core.instret += 1 + u64::from(bundle.b().is_some());
        let c = u64::from(self.core.cfg.cost.of(cost)) + self.clock.cycles_of(bus.take_wait());
        self.core.cycles += c;
        self.clock.advance(c);
        Some(report)
    }

    /// The latched stop report, if any.
    #[must_use]
    pub fn stopped(&self) -> Option<&StopReport> {
        self.run.stop.as_ref()
    }

    /// What the last step did ([`Last`]).
    #[must_use]
    pub fn last(&self) -> Last {
        self.run.last
    }

    // ---- code invalidation ---------------------------------------------------------------------------------------

    /// Drops the pre-decoded code overlapping program bytes `[lo, hi)`.
    pub fn invalidate(&mut self, lo: u32, hi: u32) {
        self.cache.invalidate(lo, hi);
        self.poll_code(lo, hi);
    }

    /// Drops all pre-decoded code.
    pub fn flush_code(&mut self) {
        self.cache.flush();
        self.poll_forget();
    }

    /// Turns the pre-decode cache on (the default) or off, to measure the core's speed without it. Not state: results
    /// match as long as every write to code reaches the core (its own, and
    /// [`ngfxe_emu_core::Processor::invalidate_code`] for the others); code changed behind its back runs stale only
    /// with the cache. Turning it off drops the cache.
    pub fn set_predecode(&mut self, on: bool) {
        self.run.predecode = on;
        if !on {
            self.cache.flush();
        }
    }

    /// Whether bundles come from the pre-decode cache ([`Lead3::set_predecode`]).
    #[must_use]
    pub fn predecode(&self) -> bool {
        self.run.predecode
    }

    // ---- resets ----------------------------------------------------------------------------------------------------

    /// A hardware reset: every register to its reset value (SPRU371F Table 5-6), IVPD = IVPH = `0xFFFF`; the vector
    /// fetch waits for the next step. The counts and the clock carry on.
    pub fn hardware_reset(&mut self) {
        let lines = self.core.regs.lines;
        self.core.regs = Regs::hardware_reset(self.core.cfg.status);
        self.core.regs.lines = lines;
        self.run.pending = Pending::ResetVector;
        self.run.stop = None;
    }

    /// A software reset: IFR0/IFR1 and ST0_55–ST2_55 only (SPRU371F §5.5.2), then vector 0 through the current IVPD.
    pub fn software_reset(&mut self) {
        let lay = self.core.cfg.status;
        self.core.regs.software_reset(lay);
        self.run.pending = Pending::ResetVector;
        self.run.stop = None;
    }

    /// Fetches vector 0 at IVPD from the bus, as the `RESET` row does ([`p::reset_record`]): bits 29–28 of its first
    /// word choose the stack configuration (Table 4-2; the Lead3 reads them by the bus's [`crate::VectorReturn`]), and
    /// bytes 1–3 are the reset handler's address (SPRU371F §5.2) \[C:doc\].
    #[cold]
    #[inline(never)]
    fn reset_vector(&mut self, bus: &mut B) -> Result<(), Stop> {
        let (ivpd, page) = (self.core.regs.ivpd, self.core.cfg.page);
        let ret = bus.vector_return();
        let (mode, pc) = p::reset_record(ivpd, page, ret, |at, v| bus.fetch(at, v))?;
        let r = &mut self.core.regs;
        r.stack = mode;
        r.pc = pc;
        Ok(())
    }

    /// Runs vector `n`'s slot, bytes 4–7, after the entry's context save, on a core that runs it
    /// ([`crate::facts::VectorSlot::Executed`]): each instruction as a lone bundle, its cycles charged; the handler's
    /// first instruction comes after. An instruction that does not end inside the slot stops. `INTR` and `TRAP` leave
    /// the slot unrun \[U: no reached code of a die whose core runs the slot uses either\].
    ///
    /// # Errors
    /// The slot's fetch, its decode, its instructions' stops, each with its address.
    #[cold]
    #[inline(never)]
    fn vector_slot(&mut self, bus: &mut B, n: u8) -> Result<(), (u32, Stop)> {
        let r = &self.core.regs;
        let at = p::vector_address(r.ivpd, r.ivph, n) + 4;
        let v = p::vector_record(at, |a, b| bus.fetch(a, b)).map_err(|s| (at, s))?;
        let page = self.core.cfg.page;
        let mut i = 0usize;
        while i < v.len() {
            let pc = at + i as u32;
            let o = crate::predecode::op(&v[i..], pc, &self.table, page);
            if let Some(s) = crate::predecode::op_stop(&o, page) {
                return Err((pc, s));
            }
            // a reserved bit a later manual gives a meaning, as the gate asks of a bundle
            if o.insn.later_bits() != 0 {
                let f = crate::LaterForm {
                    pc,
                    row: o.row,
                    instret: self.core.instret,
                    at_entry: true,
                };
                if !matches!(bus.reads_on(&f), Ok(true)) {
                    return Err((pc, Stop::Later(o.row)));
                }
            }
            let len = usize::from(o.insn.len.max(1));
            if i + len > v.len() {
                return Err((
                    pc,
                    Stop::Invalid("an instruction of a vector's slot past its bytes 4-7"),
                ));
            }
            let cost = {
                let mut x = Exec::new(&mut self.core, bus, pc, pc + len as u32);
                op(&mut x, &o)?;
                x.cost()
            };
            self.core.scratch.drop_code(&mut self.cache);
            let c = u64::from(self.core.cfg.cost.of(cost)) + self.clock.cycles_of(bus.take_wait());
            self.core.cycles += c;
            self.clock.advance(c);
            i += len;
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn latch(&mut self, pc: u32, stop: Stop, insn: Option<ngfxe_isa_c55x::Insn>) -> Step {
        self.run.stop = Some(StopReport {
            pc,
            stop,
            insn,
            instret: self.core.instret,
        });
        Step::Stopped
    }

    // ---- the step --------------------------------------------------------------------------------------------------

    /// Runs one bundle (or settles a reset, or idles): [`Lead3::boundary`], then [`Lead3::bundle`]. An interrupt taken
    /// at the boundary and its handler's first bundle are one step.
    pub fn step(&mut self, bus: &mut B) -> Step {
        match self.boundary(bus) {
            Boundary::Stopped => Step::Stopped,
            Boundary::Idle => Step::Idle,
            Boundary::Open | Boundary::Taken(_) => self.bundle(bus),
        }
    }

    /// The boundary before a bundle: a pending reset's vector fetch, interrupt acceptance
    /// ([`crate::unit::p::boundary`]), the `IDLE` gate. A caller that counts an interrupt's entry as a separate step
    /// (the N-version differential) calls this, then [`Lead3::bundle`].
    pub fn boundary(&mut self, bus: &mut B) -> Boundary {
        self.run.last = Last::default();
        if self.run.stop.is_some() {
            return Boundary::Stopped;
        }
        match core::mem::take(&mut self.run.pending) {
            Pending::None => {}
            // a stalled bundle runs again with no boundary before it: no interrupt, no `IDLE` ahead of it
            Pending::Stalled => return Boundary::Open,
            Pending::ResetVector => {
                let from = self.core.regs.pc;
                if let Err(s) = self.reset_vector(bus) {
                    self.run.pending = Pending::ResetVector;
                    let at = u32::from(self.core.regs.ivpd) << 8;
                    self.latch(at, s, None);
                    return Boundary::Stopped;
                }
                self.run.last.entry = Some((0, from));
            }
            Pending::Branch(pc) => self.core.regs.pc = pc & PROG_MASK,
        }
        // the interrupt inputs, when the P unit has something to do
        let lines = bus.irq_inputs().unwrap_or(self.run.lines);
        let mut taken = None;
        if p::boundary_due(exec::Seen::of(&self.core.regs), lines.0) {
            let pc = self.core.regs.pc;
            // a bus that may stall the entry's writes: what the boundary starts from, to undo it
            let undo = bus.entry_may_stall().then_some((self.core.regs, self.core.trips));
            let (res, cost) = {
                let mut x = Exec::new(&mut self.core, bus, pc, pc);
                (p::boundary(&mut x, lines.0), x.cost())
            };
            self.core.scratch.drop_code(&mut self.cache);
            match res {
                Err(s) => {
                    if let Some((regs, trips)) = undo
                        && matches!(
                            s,
                            Stop::Unmapped {
                                fault: BusFault::Stall,
                                ..
                            }
                        )
                    {
                        self.core.regs = regs;
                        self.core.trips = trips;
                        let _ = bus.take_wait();
                    }
                    self.latch(pc, s, None);
                    return Boundary::Stopped;
                }
                // an interrupt taken: its entry's cycles and its context save's waits
                Ok(Some(n)) => {
                    self.run.last.entry = Some((n, pc));
                    let c = u64::from(self.core.cfg.cost.of(cost)) + self.clock.cycles_of(bus.take_wait());
                    self.core.cycles += c;
                    self.clock.advance(c);
                    taken = Some(n);
                    // the vector's slot, where the bus's core runs it (`crate::facts::VectorSlot`)
                    if matches!(B::CORE.vector_slot, crate::facts::VectorSlot::Executed)
                        && let Err((at, s)) = self.vector_slot(bus, n)
                    {
                        self.latch(at, s, None);
                        return Boundary::Stopped;
                    }
                }
                Ok(None) => {}
            }
        }
        if self.core.regs.idle {
            return Boundary::Idle;
        }
        taken.map_or(Boundary::Open, Boundary::Taken)
    }

    /// Runs the bundle at the pc, after [`Lead3::boundary`]: [`Step::Ran`], [`Step::Idle`] when the bus stalled it, or
    /// [`Step::Stopped`] with the report latched.
    pub fn bundle(&mut self, bus: &mut B) -> Step {
        if self.run.stop.is_some() {
            return Step::Stopped;
        }
        // the bundle at the pc the boundary left, borrowed from the cache while it runs
        let pc = self.core.regs.pc;
        self.run.last.bundle = Some(pc);
        // program addresses 000000h-0000BFh are the MMR block's, and "it is recommended that you do not store program
        // code to these addresses" (SPRU371F §3.1) \[C:doc\]: a fetch there stops, as in the N-version reference
        if pc < 0xC0 {
            return self.latch(
                pc,
                Stop::Invalid("an instruction fetch from the MMR block's program addresses (SPRU371F §3.1)"),
                None,
            );
        }
        // the memory's side of the cost model: does this execution fetch the bundle? Not a single repeat's iteration
        // (fetched once, charged when the repeat is set up), and not a bundle of a local loop's body, which the
        // instruction buffer queue holds (`FlowState::ibq`), charged once when the loop is set up \[S: SPRU371F §1.2,
        // the queue; SPRU374G p. 5-399, the local loop\]. A fetch sees the instruction cache as it stood before the
        // bundle's own status writes
        let single_before = self.core.regs.loop_ctx & loop_ctx::SINGLE != 0;
        let ibq_before = self.core.regs.flow.ibq;
        let queued = ibq_before[0] <= pc && pc < ibq_before[1];
        // a bus that may stall an access of this bundle: what the bundle starts from, to undo it
        let undo = bus.may_stall().then_some((self.core.regs, self.core.trips));
        let fresh;
        let (res, cost, pair, (fetch, cacheable, next), cache_before) = {
            // the pre-decode cache's hit in line
            let bundle = if self.run.predecode {
                self.cache.get_inline(bus, &self.table, self.core.cfg.page, pc)
            } else {
                fresh = crate::predecode::decode_bundle(bus, &self.table, self.core.cfg.page, pc);
                &fresh
            };
            if let Some((at, s)) = bundle.stop() {
                let insn = bundle.insn_at(at);
                self.began = undo.map(Box::new);
                return self.latch(at, s, Some(insn));
            }
            if bundle.second_alone {
                self.core.trips.hit(Trip::PairSecondAlone, pc);
            }
            let fetch = (u64::from(bundle.fetch_wait), bundle.cacheable, bundle.next);
            // the cache as it stood when the bundle was fetched, asked only for memory it may serve
            let cache_before = if bundle.cacheable || bundle.fetch_wait != 0 {
                icache_state(&self.core)
            } else {
                (false, false)
            };
            // a lone bundle in a lone context, a pair in a pair's
            let (res, cost) = if bundle.b().is_some() {
                let mut x = Exec::new_pair(&mut self.core, bus, pc, bundle.next, &self.pairs);
                (run_bundle(&mut x, bundle).map_err(|e| (e, x.is_committed())), x.cost())
            } else {
                let mut x = Exec::new(&mut self.core, bus, pc, bundle.next);
                (run_bundle(&mut x, bundle).map_err(|e| (e, x.is_committed())), x.cost())
            };
            let res = res.map_err(|((at, s), wrote)| (at, s, bundle.insn_at(at), wrote));
            (res, cost, bundle.b().is_some(), fetch, cache_before)
        };
        self.core.scratch.drop_code(&mut self.cache);
        match res {
            // a stall the core can undo (`Exec::stalled`): back to the registers and tripwires the bundle began with,
            // no count, cycle or wait; the node charges the wait (`Lead3::wait_until`)
            Err((
                _,
                Stop::Unmapped {
                    fault: BusFault::Stall, ..
                },
                ..,
            )) if undo.is_some() => {
                if let Some((regs, trips)) = undo {
                    self.core.regs = regs;
                    self.core.trips = trips;
                }
                let _ = bus.take_wait();
                self.core.cache_clear = false;
                self.run.pending = Pending::Stalled;
                Step::Idle
            }
            Err((at, s, insn, wrote)) => {
                self.core.cache_clear = false;
                self.began = undo.filter(|_| !wrote).map(Box::new);
                self.latch(at, s, Some(insn))
            }
            Ok(()) => {
                self.core.instret += 1 + u64::from(pair);
                // the waits: the bundle's data and port accesses', its fetch, and what a repeat it set up fetches once
                let mut wait = bus.take_wait();
                let mut extra = 0;
                // memory with no wait and no cache (the internal RAM, the bare harness) fetches at no cost
                if fetch != 0 || cacheable {
                    if !single_before && !queued {
                        let end = pc + (next.wrapping_sub(pc) & PROG_MASK);
                        // a fetch whose every line the instruction cache holds counted in line
                        let (t, c) = self.fetch_cost_found(bus, (pc, end), fetch, cacheable, cache_before);
                        wait += t;
                        extra += c;
                    }
                    if fetch != 0 && self.setup_due(single_before, ibq_before) {
                        let (t, c) = self.setup_fetches(bus, single_before, ibq_before, cache_before);
                        wait += t;
                        extra += c;
                    }
                }
                // a cache clear the bundle asked for (CACLR), once its own fetch is counted
                if self.core.cache_clear {
                    self.core.cache_clear = false;
                    self.icache.clear();
                    // the cache clear is how a program sees code another master wrote (SPRU890A §4.6.2) \[C:doc\]; a
                    // core with no model of the cache has only its decoded code to drop
                    if self.core.cfg.icache == ICacheModel::None {
                        self.flush_code();
                    }
                }
                // the clock's whole ticks a cycle, and its waits, without its general arithmetic
                let waited = self.clock.cycles_of_whole(wait);
                let c = u64::from(self.core.cfg.cost.of(cost)) + waited + extra;
                self.core.cycles += c;
                self.clock.advance_whole(c);
                Step::Ran
            }
        }
    }

    /// What fetching program bytes `[lo, hi)` costs, as master ticks and the cycles cache misses add: through the
    /// instruction cache when it is on (`on`, `frozen`: CAEN, CAFRZ) and the memory is `cacheable`, else `uncached`,
    /// with the access told to the bus ([`C55xBus::fetched`]) at the point the cost model counts it.
    #[inline(never)]
    fn fetch_cost(
        &mut self,
        bus: &mut B,
        (lo, hi): (u32, u32),
        uncached: u64,
        cacheable: bool,
        (on, frozen): (bool, bool),
    ) -> (u64, u64) {
        if on && cacheable {
            self.icache.fetch(bus, lo, hi, frozen)
        } else {
            bus.fetched(lo, hi.wrapping_sub(lo));
            (uncached, 0)
        }
    }

    /// [`Lead3::fetch_cost`], with a fetch the cache holds whole counted in line ([`ICache::fetch_found`]).
    #[inline(always)]
    fn fetch_cost_found(
        &mut self,
        bus: &mut B,
        (lo, hi): (u32, u32),
        uncached: u64,
        cacheable: bool,
        (on, frozen): (bool, bool),
    ) -> (u64, u64) {
        if on && cacheable {
            self.icache.fetch_found(bus, lo, hi, frozen)
        } else {
            self.fetch_cost(bus, (lo, hi), uncached, cacheable, (on, frozen))
        }
    }

    /// Whether the bundle just run may owe [`Lead3::setup_fetches`] anything: it set a single repeat up, or moved the
    /// local loop's queue to a running loop's. Asked in line, so a bundle that set nothing up makes no call (the call
    /// cost ~2 % of the core's time over memory that waits).
    #[inline(always)]
    fn setup_due(&self, single_before: bool, ibq_before: [u32; 2]) -> bool {
        let r = &self.core.regs;
        let q = r.flow.ibq;
        (!single_before && r.loop_ctx & loop_ctx::SINGLE != 0) || (q[0] < q[1] && q != ibq_before)
    }

    /// The fetches a bundle that set a repeat up owes the cost model, once for all iterations: a single repeat's
    /// instruction (unless the queue already holds it), and a local loop's body, `[RSA, the end of the bundle at REA)`,
    /// which enters the instruction buffer queue when the loop starts or is returned into. Asked only when the bundle's
    /// own fetch waits, so on a bus with no waits (the bare harness) steps and traces are those of a core without these
    /// fetches.
    #[inline(never)]
    fn setup_fetches(
        &mut self,
        bus: &mut B,
        single_before: bool,
        ibq_before: [u32; 2],
        cache: (bool, bool),
    ) -> (u64, u64) {
        let page = self.core.cfg.page;
        let r = &self.core.regs;
        let (next, q) = (r.pc, r.flow.ibq);
        let single_set = !single_before && r.loop_ctx & loop_ctx::SINGLE != 0 && !(q[0] <= next && next < q[1]);
        let body = if q[0] < q[1] && q != ibq_before {
            p::local_body(exec::Seen::of(r), self.core.mode_in(r, Mode::C54cm))
        } else {
            None
        };
        let (mut wait, mut extra) = (0, 0);
        if single_set {
            let b = self.cache.get(bus, &self.table, page, next);
            let (fetch, cacheable, end) = (
                u64::from(b.fetch_wait),
                b.cacheable,
                next + (b.next.wrapping_sub(next) & PROG_MASK),
            );
            let (t, c) = self.fetch_cost(bus, (next, end), fetch, cacheable, cache);
            wait += t;
            extra += c;
        }
        if let Some((rsa, rea)) = body {
            let len = self.cache.get(bus, &self.table, page, rea).next.wrapping_sub(rsa) & PROG_MASK;
            let (uncached, cacheable) = (bus.fetch_wait(rsa, len), cache.0 && bus.cacheable(rsa));
            let (t, c) = self.fetch_cost(bus, (rsa, rsa + len), uncached, cacheable, cache);
            wait += t;
            extra += c;
        }
        (wait, extra)
    }

    // ---- the harness's memory (feature `harness`) ------------------------------------------------------------------

    /// Reads data word `word` as the core would (an MMR from the registers); a fault is reported, never raised as BERR,
    /// and no tripwire counts.
    ///
    /// # Errors
    /// The stop the access would raise.
    #[cfg(any(test, feature = "harness"))]
    pub fn peek(&mut self, bus: &mut B, word: u32) -> Result<u16, Stop> {
        let page = self.core.cfg.page;
        self.debug_access(bus, |x| x.read16(crate::exec::data_ea!(B, word, page)))
    }

    /// Writes data word `word` as the core would (an MMR into the registers), and drops the pre-decoded code there. A
    /// fault is reported, never raised as BERR.
    ///
    /// # Errors
    /// The stop the access would raise.
    #[cfg(any(test, feature = "harness"))]
    pub fn poke(&mut self, bus: &mut B, word: u32, v: u16) -> Result<(), Stop> {
        let page = self.core.cfg.page;
        let r = self.debug_access(bus, |x| x.write16(crate::exec::data_ea!(B, word, page), v));
        self.cache.invalidate(word << 1, (word << 1) + 2);
        r
    }

    #[cfg(any(test, feature = "harness"))]
    fn debug_access<T>(&mut self, bus: &mut B, f: impl FnOnce(&mut Exec<'_, B>) -> Result<T, Stop>) -> Result<T, Stop> {
        let (policy, trips) = (self.core.cfg.unmapped, self.core.trips);
        self.core.cfg.unmapped = crate::config::Unmapped::Stop;
        let pc = self.core.regs.pc;
        let r = f(&mut Exec::new(&mut self.core, bus, pc, pc));
        (self.core.cfg.unmapped, self.core.trips) = (policy, trips);
        // the debugger's access waits for nobody: its wait states are not the next bundle's
        let _ = bus.take_wait();
        r
    }
}

/// [`Lead3::icache_on`] for `core`.
fn icache_state(core: &Core) -> (bool, bool) {
    if core.cfg.icache == ICacheModel::None {
        return (false, false);
    }
    let lay = core.cfg.status;
    (
        status::get(lay, &core.regs, Mode::Caen),
        status::get(lay, &core.regs, Mode::Cafrz),
    )
}

/// Runs a bundle's semantics; a stop comes with the failing instruction's address. The P unit decides first
/// ([`p::gate`]: a repeat's end, a conditional execution's verdict on each half) and last ([`p::after`]: the next pc).
fn run_bundle<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), (u32, Stop)>
where
    for<'x> Exec<'x, B, P>: exec::RunOp<B>,
{
    let (run_a, run_b) = p::gate(x, bundle).map_err(|s| (bundle.a.pc, s))?;
    let a = &bundle.a;
    let soft = bundle.soft_dual().is_some();
    match bundle.b() {
        // a pair of the hardware extensions' operation: each member its part ([`crate::copr`]), a stop the bundle's (the
        // operation is the pair's); a lone one is its instruction's semantics (the pre-decode installs it)
        Some(b) => match bundle.copr() {
            None => exec::run_pair(x, a, b, (run_a, run_b), soft, |x, o, _| op(x, o))?,
            Some(c) => exec::run_pair(x, a, b, (run_a, run_b), soft, |x, o, i| {
                crate::copr::member(x, o, i, c).map_err(|s| (a.pc, s))
            })?,
        },
        None if run_a => op(x, a)?,
        None => {}
    }
    p::after(x, bundle).map_err(|s| (a.pc, s))
}

/// What a bundle's place decides, with its instructions left out ([`Lead3::leave_out`]).
fn pass<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), Stop>
where
    for<'x> Exec<'x, B, P>: exec::RunOp<B>,
{
    let _ = p::begins(x, bundle)?;
    p::after(x, bundle)
}

/// Runs one instruction's semantics.
pub(crate) fn op<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &crate::predecode::Op<B>,
) -> Result<(), (u32, Stop)>
where
    for<'x> Exec<'x, B, P>: exec::RunOp<B>,
{
    exec::RunOp::run_op(x, o).map_err(|s| (o.pc, s))
}
