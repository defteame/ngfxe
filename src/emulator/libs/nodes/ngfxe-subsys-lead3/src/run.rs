// SPDX-License-Identifier: MPL-2.0

//! A Lead3 as a node runs it ([`Lead3Agent`]): the agent on the node's bus `B`, with a step observer ([`DspObserver`]),
//! the DSP's translator ([`DspXlat`]), the waits' parks ([`PollPark`]), the clock's memo ([`ClockInputs`]) and what the
//! report says. None of it is state but the agent's section. A node with two DSPs runs one per DSP.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::fmt::{self, Write};

use ngfxe_cpu_c55x::{C55xBus, Config, Lead3};
use ngfxe_emu_core::{AgentInfo, ClockDomain, RunExit, Time};

use crate::agent::Agent;
use crate::bus::Lead3Host;
use crate::instance::DspAccess;

/// How one step of a DSP core ended, for a [`DspObserver`].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum DspStep {
    /// A bundle ran (with an interrupt taken at its boundary, or the reset vector fetched there).
    Ran,
    /// The core idled at the boundary (`IDLE`): nothing ran.
    Idle,
    /// The bus stalled an access and the core undid its bundle (the rings' gate's reading (b)): nothing ran.
    Stalled,
    /// The core stopped, its report latched.
    Stopped,
}

/// An observer of a DSP agent's steps (the machine's DSP trace), never state. While one is set, the node's bus yields
/// after every step and item 16b hands the observer the core, the bus (to read only) and the step's accesses. The
/// machine runs the same: between two steps item 16b does only what it does at any yield, and a run stops where it
/// would have.
pub trait DspObserver<B: C55xBus>: Send {
    /// After one step of `core`, which ended as `how`: `accesses`, its data and I/O accesses in the bus's order.
    fn step(&mut self, core: &Lead3<B>, fab: &B, accesses: &[DspAccess], how: DspStep);
}

/// The DSP's translator as a node holds it (`ngfxe-xlat-c55x`'s `Dispatcher` over an executor), offered the core's
/// bundles in run-ahead runs; never state. `Send` natively, where the node moves to a session thread; on wasm32 the
/// browser's executor holds the engine's handles in the worker's single thread, so the bound is native only (no
/// `unsafe impl`).
#[cfg(not(target_arch = "wasm32"))]
pub type DspXlat<B> = Box<dyn ngfxe_cpu_c55x::xlat::Blocks<B> + Send>;
/// The DSP's translator as a node holds it; on wasm32 not `Send` (the worker's single thread).
#[cfg(target_arch = "wasm32")]
pub type DspXlat<B> = Box<dyn ngfxe_cpu_c55x::xlat::Blocks<B>>;

/// What a translator's executor must be to be held as a [`DspXlat`]: `Send` natively.
#[cfg(not(target_arch = "wasm32"))]
pub trait XlatSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> XlatSend for T {}
/// What a translator's executor must be to be held as a [`DspXlat`]: anything on wasm32.
#[cfg(target_arch = "wasm32")]
pub trait XlatSend {}
#[cfg(target_arch = "wasm32")]
impl<T> XlatSend for T {}

/// The poll the poll wait's gate idles agent 1 in (`ngfxe_cpu_c55x::pollwait`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollPark {
    /// The port.
    pub port: u16,
    /// The answer its confirmed iteration read.
    pub answer: u16,
    /// The master tick until which the bus holds that answer steady (`u64::MAX`: no time limit).
    pub until: u64,
}

/// A Lead3 as a node runs it.
pub struct Lead3Agent<B: C55xBus> {
    /// The core behind its gate.
    pub agent: Agent<B>,
    /// The step observer, while one is set ([`DspObserver`]; not state).
    pub observer: Option<Box<dyn DspObserver<B> + Send>>,
    /// The DSP's translator, while one is set. Not state: a restore drops the core's decoded code and the translator's
    /// blocks with it.
    pub xlat: Option<DspXlat<B>>,
    /// The step of its first `IDLE`, for the report (not state).
    pub first_idle: Option<u64>,
    /// The step of its last `IDLE` (not state).
    pub last_idle: Option<u64>,
    /// DSP-domain rates applied from DSPPLL (not state).
    pub rate_changes: u64,
    /// While the node idles the core inside a repeated NOP, the step at whose top its last iteration falls due. Not
    /// state: a save settles the core first, and a load starts with none.
    pub park: Option<u64>,
    /// Whether the repeated-NOP wait's gate may idle the DSP now: only inside the UPP node's plain batch, whose steps
    /// nothing outside the node sees. The machine's view of agent 1's gate is state (the D4SN node table), so the gate
    /// never outlives one call into the node. Not state.
    pub parking: bool,
    /// What the repeated-NOP wait's gate did (not state): the times it idled the DSP, the times a sampling released it
    /// before its repeat's end, the steps it idled the DSP for.
    pub parks: (u64, u64, u64),
    /// The poll the node idles the core in, while it does; [`Lead3Agent::park`] then holds the step of the read's
    /// steady end. Not state.
    pub poll: Option<PollPark>,
    /// What the poll wait's gate did (not state): the times it idled the DSP, the times a sampling released it before
    /// its read's steady end.
    pub poll_parks: (u64, u64),
    /// The last stop's report, as printed (not state).
    pub last_stop: Option<String>,
    /// The step and the pc of the first stall the rings' gate caused (not state).
    pub first_stall: Option<(u64, u32)>,
    /// The step the first stall ended at: the sampling that saw SSSR bit 0 set (not state).
    pub stall_through: Option<u64>,
    /// The step of the DSP's first release: the sampling that dropped its hold (not state).
    pub released_at: Option<u64>,
    /// The step at which a sampling first saw SSSR bit 0 set, the MCU's "rings ready" (not state).
    pub rings_ready_at: Option<u64>,
    /// The DSP clock the node's sampling computed last, with its inputs ([`Lead3Agent::clock`]; not state). Reusing it
    /// saves a gcd at every sampling, about 4 % of LLE mode's busy time.
    pub clock_memo: Option<(ClockInputs, Option<ClockDomain>)>,
}

/// What the DSP's clock depends on: the timing's bypass, DSPPLL's lock, PLLCR, and its DSP side's rate and reference
/// (`None` for a PLL with no DSP side).
pub type ClockInputs = (bool, bool, u16, Option<(u64, u64, u32)>);

/// The DSP clock `d` a node's PLL gives at its rated lock, or before the first lock the core's default
/// (`ngfxe_cpu_c55x::Clock::DEFAULT`).
#[must_use]
#[inline]
pub fn or_default_clock(d: Option<ClockDomain>) -> Option<ClockDomain> {
    let c = ngfxe_cpu_c55x::Clock::DEFAULT;
    d.or_else(|| ClockDomain::new(c.num, c.den))
}

impl<B: C55xBus> fmt::Debug for Lead3Agent<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lead3Agent")
            .field("agent", &self.agent)
            .field("first_idle", &self.first_idle)
            .finish_non_exhaustive()
    }
}

impl<B: C55xBus> Lead3Agent<B> {
    /// The agent at power-on ([`Agent::new`]), with nothing beside it.
    ///
    /// # Panics
    ///
    /// In a build without LLE mode, as the stand-in's `Agent::new` (the session refuses `--dsp lle` there first).
    #[must_use]
    pub fn new(cfg: Config) -> Lead3Agent<B> {
        Lead3Agent {
            agent: Agent::new(cfg),
            observer: None,
            xlat: None,
            first_idle: None,
            last_idle: None,
            rate_changes: 0,
            park: None,
            parking: false,
            parks: (0, 0, 0),
            poll: None,
            poll_parks: (0, 0),
            last_stop: None,
            first_stall: None,
            stall_through: None,
            released_at: None,
            rings_ready_at: None,
            clock_memo: None,
        }
    }

    /// The DSP's clock at a node's sampling: `compute`'s answer, computed again only when `inputs` changed. Applies
    /// nothing ([`Lead3Agent::apply_clock`] does).
    #[inline]
    pub fn clock(&mut self, inputs: ClockInputs, compute: impl FnOnce() -> Option<ClockDomain>) -> Option<ClockDomain> {
        match self.clock_memo {
            Some((was, c)) if was == inputs => c,
            _ => {
                let c = compute();
                self.clock_memo = Some((inputs, c));
                c
            }
        }
    }

    /// Applies a sampling's clock ([`Lead3Agent::clock`]) to the core: sets its rate and counts the change when it
    /// differs from the core's. Nothing for `None`.
    #[inline]
    pub fn apply_clock(&mut self, clock: Option<ClockDomain>) {
        if let Some(d) = clock {
            let (num, den) = d.ratio();
            let c = self.agent.core().clock();
            if (c.num, c.den) != (num, den) {
                self.agent.set_rate(num, den);
                self.rate_changes += 1;
            }
        }
    }

    /// Updates the node's record of this agent, `info`, after a sampling at node time `t`: its clock domain, its gate,
    /// and its local time (the core's while it runs, `t` while it is gated).
    #[inline]
    pub fn follow(&self, info: &mut AgentInfo, t: Time) {
        let clk = self.agent.core().clock();
        // the record's ratio is reduced: when it equals the core's, skip making the same domain again
        if info.domain.ratio() != (clk.num, clk.den)
            && let Some(d) = ClockDomain::new(clk.num, clk.den)
        {
            info.domain = d;
        }
        info.domain.gate = self.agent.gate();
        info.local = if info.domain.gate.is_open() {
            self.agent.local()
        } else {
            t
        };
    }

    /// Notes a run that ended gated at the node's step `steps`, for the report: the first stall (step and pc), else the
    /// first and last `IDLE`.
    pub fn note_gated(&mut self, steps: u64) {
        if self.agent.stalled() {
            let pc = self.agent.core().regs().pc;
            self.first_stall.get_or_insert((steps, pc));
        } else {
            self.first_idle.get_or_insert(steps);
            self.last_idle = Some(steps);
        }
    }

    /// Takes the core's latched stop report as text (the core runs again at its next run), as a node prints it and
    /// keeps it in [`Lead3Agent::last_stop`].
    pub fn take_stop_text(&mut self) -> String {
        self.agent
            .take_stop()
            .map_or_else(|| String::from("a stop with no report"), |r| format!("{r}"))
    }

    /// The agent's report lines: the gate, the core's pc and counts, then the instruction cache, the last stop, the
    /// release and the stalls where they apply.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn Write) -> fmt::Result {
        let c = self.agent.core();
        let s = self.agent.stats();
        let clk = c.clock();
        writeln!(
            f,
            "lead3     pc 0x{:06X}, gate {:?}; {} instruction(s), {} cycle(s) at {}/{} master tick(s) a cycle ({} rate \
             change(s)); {} release(s), {} hold(s), {} reset pulse(s), {} idle(s) (first at step {}, last at step {}), \
             {} wake(s), {} stop(s)",
            c.regs().pc,
            self.agent.gate(),
            c.instret(),
            c.cycles(),
            clk.num,
            clk.den,
            self.rate_changes,
            s.releases,
            s.holds,
            s.resets,
            s.idles,
            self.first_idle.map_or_else(|| String::from("-"), |n| format!("{n}")),
            self.last_idle.map_or_else(|| String::from("-"), |n| format!("{n}")),
            s.wakes,
            s.stops
        )?;
        let ic = c.icache();
        if ic.hits + ic.misses != 0 {
            let (on, frozen) = c.icache_on();
            writeln!(
                f,
                "lead3     instruction cache: {} line(s) hit, {} missed ({} line(s) filled in {} master tick(s)), {} \
                 valid; {}{}",
                ic.hits,
                ic.misses,
                ic.filled,
                ic.fill_ticks,
                ic.valid_lines(),
                if on { "enabled" } else { "disabled" },
                if frozen { ", frozen" } else { "" }
            )?;
        }
        if let Some(r) = &self.last_stop {
            writeln!(f, "lead3     stopped: {r}")?;
        }
        if self.released_at.is_some() || self.rings_ready_at.is_some() {
            writeln!(
                f,
                "lead3     released at step {}; the rings ready (SSSR bit 0) at step {}",
                self.released_at.map_or_else(|| String::from("-"), |n| format!("{n}")),
                self.rings_ready_at
                    .map_or_else(|| String::from("-"), |n| format!("{n}"))
            )?;
        }
        if let Some((step, pc)) = self.first_stall {
            writeln!(
                f,
                "lead3     {} stall(s) on the rings' gate: the first at step {step} (pc 0x{pc:06X}), through at step {}",
                s.stalls,
                self.stall_through.map_or_else(|| String::from("-"), |n| format!("{n}"))
            )?;
        }
        Ok(())
    }
}

/// Hands observer `o` the step the agent's run just made, if any, with its accesses. The bus yields after every step,
/// so the exit gives the step: [`RunExit::Yield`] a bundle that ran, [`RunExit::Gated`] an `IDLE` or a stall,
/// [`RunExit::Stop`] a stop; the limit and a breakpoint end a run before any step.
pub fn observe<B: C55xBus + Lead3Host>(o: &mut dyn DspObserver<B>, agent: &Agent<B>, f: &mut B, e: RunExit) {
    let how = match e {
        RunExit::Yield => DspStep::Ran,
        RunExit::Gated if agent.stalled() => DspStep::Stalled,
        RunExit::Gated => DspStep::Idle,
        RunExit::Stop => DspStep::Stopped,
        _ => return,
    };
    let acc = f
        .parts()
        .and_then(|p| p.dsp.steps.as_mut().map(core::mem::take))
        .unwrap_or_default();
    o.step(agent.core(), f, &acc, how);
    if let Some(s) = f.parts().and_then(|p| p.dsp.steps.as_mut()) {
        // the buffer back, emptied, for the next step
        *s = acc;
        s.clear();
    }
}
