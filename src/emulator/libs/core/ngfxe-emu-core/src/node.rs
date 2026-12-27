// SPDX-License-Identifier: MPL-2.0

//! Nodes, agents, processors and timed models.
//!
//! A node is one fabric (stores, views, devices, nets) and the processors on it; an agent is the node's bookkeeping
//! around a [`Processor`]: its domain, local time and gate. The machine (`ngfxe-emu-machine`) runs the step
//! (`docs/architecture/machine.md#the-step`) on the node that carries the step clock ([`StepNode`]); several nodes form
//! a layout it saves and shows (`docs/architecture/machine.md#nodes-agents-and-links`), and a node beside the step node
//! runs to a horizon the machine gives ([`NodeRun`]), the nodes sharing nothing but their links' items
//! ([`Node::take_sends`], [`Node::deliver`]). The CPU-to-bus path inside a node stays monomorphic.
//!
//! # Why the traits look like this
//!
//! * [`RunOn<B>`] runs a [`Processor`] over bus `B`, a trait parameter: a node's bus is a per-quantum split borrow with
//!   a lifetime, and the parameter keeps cores generic over their ISA's bus trait (`ArmBus`) and calls monomorphic.
//! * [`DmaEngine`] takes its port as a type parameter for the same reason, and no separate `&mut Effects`: the port
//!   holds the machine context, and two `&mut` to one context cannot coexist. The port applies the engine's raises
//!   before each access and drains the access's deferred effects after it, which keeps the order.
//! * [`Timed::advance`] gets the whole [`Ctx`]: outside a device callback a model posts to and cancels from the
//!   scheduler (the UEM watchdog collapses its events with a cancel and a post).
//! * [`Node`] visits section by section: D4SN is a list of named, versioned sections, one per model, with no framing
//!   for a single `visit`.
//! * The visitor is this crate's [`Visitor`], which `ngfxe-emu-state` implements, because that crate depends on this
//!   one.
//!
//! # What a machine needs from a node
//!
//! The machine keeps no simulation state: the node owns its time and re-derives what is not state after a load
//! ([`Node::loaded`]). The exception is the runner (item 17): its cadence countdowns (sound, frame, screenshots, the
//! key position) are saved in the `runner` section, because a runner action reaches models at those phases.

use crate::access::{AddrRange, MasterId, ResetKind};
use crate::ctx::Ctx;
use crate::diag::DiagEvent;
use crate::link::{LinkItem, PortId};
use crate::net::IrqInputs;
use crate::result::ResultCode;
use crate::section::{Leaf, SectionDecl};
use crate::time::{ClockDomain, GateReasons, Time};
use crate::visit::Visitor;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// A timed model: it states when it next may act, and acts when it is due.
///
/// The quiet-window contract (`docs/architecture/machine.md#timed-models-and-events`): all timed behaviour is in
/// [`Timed::next_due`], so a tick at a time it does not name may be skipped. An idle tick changes nothing, not even a
/// timestamp, and `next_due` has no side effects.
pub trait Timed {
    /// The earliest time [`Timed::advance`] may change anything, from the model's state alone; [`Time::NEVER`] until
    /// something reaches the model.
    fn next_due(&self) -> Time;

    /// Brings the model to `now`, outside any device callback, so it acts at once: the scheduler is `cx.sched`, and
    /// the node applies net changes queued on `cx.fx` right after it returns.
    fn advance(&mut self, now: Time, cx: &mut Ctx);
}

/// A node's agent (processor) index.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct AgentId(pub u8);

/// A node's index in the machine.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct NodeId(pub u8);

/// An agent's bookkeeping, as the node reports it to the machine.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct AgentInfo {
    /// Its index.
    pub id: AgentId,
    /// Its bus master.
    pub master: MasterId,
    /// Its clock domain (with the gate).
    pub domain: ClockDomain,
    /// How far it has run, in master ticks.
    pub local: Time,
}

impl AgentInfo {
    /// Why it is stopped, if it is.
    #[must_use]
    pub const fn gate(&self) -> GateReasons {
        self.domain.gate
    }
}

/// Why a processor (or an agent) returned from a run.
///
/// The machine treats `Limit`, `Yield` and `Gated` alike (it runs the device phase if due and schedules again) and
/// ends the run on the others.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum RunExit {
    /// It reached the limit.
    Limit,
    /// It returned early for a reason the machine need not know (a touched device may be due, an instrument or a sync
    /// point).
    Yield,
    /// Its gate closed (a clock stop, an idle instruction).
    Gated,
    /// A breakpoint at `pc`.
    Breakpoint {
        /// Where.
        pc: u64,
    },
    /// A watchpoint on `addr`.
    Watchpoint {
        /// What.
        addr: u64,
    },
    /// A model stopped the run (a fault, an assert, a reset); the node holds the reason.
    Stop,
}

/// A processor's debug surface: registers and breakpoints (physical and virtual).
pub trait DebugPort {
    /// How many registers it names.
    fn reg_count(&self) -> usize;
    /// Register `i`'s name.
    fn reg_name(&self, i: usize) -> &str;
    /// Register `i`'s value.
    fn reg(&self, i: usize) -> Option<u64>;
    /// Sets register `i`; `false` when it cannot be written.
    fn set_reg(&mut self, i: usize, v: u64) -> bool;
    /// The architectural program counter.
    fn pc(&self) -> u64;
    /// Adds an execution breakpoint (`virt`: a virtual address, through the core's MMU); `false` when full.
    fn add_breakpoint(&mut self, addr: u64, virt: bool) -> bool;
    /// Removes one; `false` when there was none.
    fn remove_breakpoint(&mut self, addr: u64, virt: bool) -> bool;
}

/// A core's execution breakpoints: up to `N` addresses, and the one just reported, whose instruction the next run
/// executes instead of stopping again. Debugger state, not machine state: a load keeps the set and forgets the one just
/// reported ([`Breakpoints::clear_resume`]).
#[derive(Clone, Copy, Debug)]
pub struct Breakpoints<const N: usize> {
    /// The first `n` are set.
    at: [u32; N],
    n: usize,
    /// The one just reported.
    resume: Option<u32>,
}

impl<const N: usize> Default for Breakpoints<N> {
    fn default() -> Self {
        Self {
            at: [0; N],
            n: 0,
            resume: None,
        }
    }
}

impl<const N: usize> Breakpoints<N> {
    /// None is set. A run loop tests this before the pc, so a run without breakpoints pays one test a step.
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Whether one stops the instruction at `pc`: set there and not the one just reported (which runs now and is
    /// forgotten).
    #[cold]
    #[inline(never)]
    pub fn stops_at(&mut self, pc: u32) -> bool {
        if self.resume == Some(pc) {
            self.resume = None;
            return false;
        }
        self.resume = None;
        if self.at[..self.n].contains(&pc) {
            self.resume = Some(pc);
            return true;
        }
        false
    }

    /// Sets one at `addr`; `false` only when all `N` are taken and none is at `addr`.
    pub fn add(&mut self, addr: u32) -> bool {
        let n = self.n;
        if self.at[..n].contains(&addr) {
            return true;
        }
        if n == N {
            return false;
        }
        self.at[n] = addr;
        self.n = n + 1;
        true
    }

    /// Removes the one at `addr` (and forgets it as the one just reported); `false` when none was there.
    pub fn remove(&mut self, addr: u32) -> bool {
        let n = self.n;
        match self.at[..n].iter().position(|&x| x == addr) {
            Some(i) => {
                self.at.copy_within(i + 1..n, i);
                self.n = n - 1;
                if self.resume == Some(addr) {
                    self.resume = None;
                }
                true
            }
            None => false,
        }
    }

    /// Forgets the one just reported, so the next run stops there again (the pc moved, or a state loaded).
    pub fn clear_resume(&mut self) {
        self.resume = None;
    }
}

/// A processor's machine-facing surface, independent of its bus; [`RunOn`] runs it over one.
pub trait Processor {
    /// The interrupt nets reaching it changed; it samples them at its instruction boundaries.
    fn set_irq_inputs(&mut self, lines: IrqInputs);
    /// Resets it; hardware and software resets may differ (a C55x's `IVPD`).
    fn reset(&mut self, kind: ResetKind);
    /// Code in `range` changed: drop what a decode cache or a soft TLB holds for it.
    fn invalidate_code(&mut self, range: AddrRange);
    /// Its state (one section: `cpu` on a UPP node).
    fn visit(&mut self, v: &mut dyn Visitor);
    /// Its debug surface.
    fn debug(&mut self) -> &mut dyn DebugPort;
}

/// A processor over a bus `B`: the hot path, monomorphic per (core variant, node bus).
pub trait RunOn<B: ?Sized>: Processor {
    /// Runs until `limit`, a yield, a gate or a trap; the node keeps the processor's local time.
    fn run(&mut self, bus: &mut B, limit: Time) -> RunExit;
}

/// A DMA engine, advanced in the node's device phase in the composition's order (BRAIN between UIF and ACCIF on a UPP
/// node). Port `P` is a split-borrowed view without the engine; its accesses carry the engine's [`MasterId`]. Request
/// lines are nets.
pub trait DmaEngine<P: ?Sized> {
    /// The earliest time it may move anything ([`Time::NEVER`] when idle); side-effect free.
    fn next_due(&self) -> Time;
    /// Moves what is due by `now` through `port`, raising its nets through the port's context.
    fn advance(&mut self, now: Time, port: &mut P);
}

/// A node as the machine drives it, through these calls only: it runs the agents ([`Node::run_agent`]) and brings the
/// devices to the node's time ([`Node::device_phase`]).
///
/// The node owns its time: each agent's local time, the devices' time and, on the step-clock node, the step count
/// ([`StepNode::clock`]). The machine only says how far global time has come.
pub trait Node {
    /// Its agents.
    fn agents(&self) -> &[AgentInfo];

    /// Runs agent `a` from its local time: every instruction that starts before `limit`, so it stops at its first
    /// instruction boundary at or after `limit`. It samples its interrupt inputs at its own boundaries (the ARM: FIQ
    /// then IRQ, item 16) and may return early ([`RunExit::Yield`]). A shared device it reaches ahead of the device's
    /// time is brought to the agent's time inside the node, never backwards.
    ///
    /// On a [`StepNode`], the step agent with a limit one step ahead runs one step, items 6–16
    /// (`docs/architecture/machine.md#the-step`), gated or not; the node adds 1 to the step count at item 16, because
    /// the delivery reads the new count. Any other agent runs item 16b: after the step agent's items 6–16, with the
    /// step's boundary as `limit` and the node's time still the step's, from its own local time (kept across steps).
    /// Its device accesses carry the step's time (an error of at most one step). Its writes to stores another master
    /// shares, and all its device accesses, set the touched flag, which ends the quiet window and re-reads the cached
    /// interrupt lines. There the machine takes [`RunExit::Yield`] as the limit, and a breakpoint, watchpoint or stop
    /// as a halt reported at the next step's top.
    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit;

    /// The node's kind (`"upp"`), stored in the D4SN v3 node table and compared on load; empty by default.
    fn kind(&self) -> &'static str {
        ""
    }

    /// The device phase as the node's time reaches `now`: the quiet window, the timed models in the node's fixed order,
    /// then the due events (item 18, `docs/architecture/machine.md#timed-models-and-events`).
    ///
    /// With several agents, `now` is the node's time (the least local time of its running agents), not global time, or
    /// a processor would outrun its devices by the quantum. The step calls it at every step boundary the general step
    /// crosses, and the node moves its time there whether or not anything is due. `now` never goes back.
    fn device_phase(&mut self, now: Time);

    /// The earliest time the device phase can change anything (the quiet window's end): the minimum over its timed
    /// models and event queue, or the node's time when something touched it since.
    fn next_due(&self) -> Time;

    /// Its snapshot sections, in registration (load) order.
    fn sections(&self) -> &[SectionDecl];

    /// Visits section `index` of [`Node::sections`].
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor);

    /// The sections a snapshot may hold though this node has none: each of an option it was built without, by the key
    /// [`Node::visit_gone`] takes, and its leaf. None by default: a section the node hasn't refuses the snapshot.
    fn gone_sections(&self) -> Vec<(u8, Leaf)> {
        Vec::new()
    }

    /// A load gives the node section `key` of [`Node::gone_sections`], after every section it has: it reads the state to
    /// its end, and ends what of it still waits for the option.
    fn visit_gone(&mut self, key: u8, v: &mut dyn Visitor) {
        v.fail(ResultCode::ErrInval, format!("no section {key} of an option"));
    }

    /// Called once every section is loaded: re-derive what is not state (interrupt inputs, cached lines, quiet windows,
    /// fetch windows). A [`StepNode`] resets the quiet window and the cached interrupt lines here, as a run from a
    /// snapshot starts them from zero.
    fn loaded(&mut self) {}

    /// Called before a save visits any section and before a load: what the node keeps elsewhere for speed comes home, so
    /// its agents and sections are whole. A node with something elsewhere refuses a visit that saves.
    fn settle(&mut self) {}

    /// With `on`, nothing is kept elsewhere from here on: the machine's audit saves and restores the sections at every
    /// skip it checks, between two parts of a step too, where nothing may come home any more.
    fn keep_whole(&mut self, on: bool) {
        let _ = on;
    }

    /// The node's diagnostics since the last call, oldest first. The machine takes them after every call into the
    /// node, so a model's lines keep their place among the runner's.
    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        let _ = out;
    }

    /// Where the machine's sections go in a flat (one-node) snapshot: before the node's section at this index (the UPP
    /// node: before `cpu`). By default after all of them.
    fn machine_sections_at(&self) -> usize {
        self.sections().len()
    }

    /// What its link ports sent since the last call, oldest first, each with its port ([`crate::link`]). The machine
    /// takes them after every return from the node and stamps them with the node's time then (C1: an item carries no
    /// time), so a node returns at a send ([`RunExit::Yield`], or the end of its step). What waits to be taken is the
    /// node's state, saved in its sections: a run may stop between a delivery and the step node's next top. A node with
    /// no ports sends nothing (the default).
    fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        let _ = out;
    }

    /// An item arriving at `port` at the node's time: the machine calls it once the node's time has reached the item's
    /// due time and before the node runs on; items due at one time come in the order they were sent. The node acts on
    /// it at once (a character into a receive buffer, a level onto an input net), and anything due from it goes into
    /// [`Node::next_due`]. What it sends at once (a flow-control line the character moved) the machine takes after the
    /// deliveries: a node beside the step node sends it at the delivery's time, the step node at its next step's top,
    /// as what a step sends. A step node switched off is given what is due once per off-branch iteration, so what a
    /// delivery does to it then may not depend on the time: a character is lost, a line's level is kept. Ignored by
    /// default (a node with no ports).
    fn deliver(&mut self, port: PortId, item: LinkItem) {
        let _ = (port, item);
    }
}

/// A node beside the step node (an application engine), as the machine runs it: its own fast loop — its agents, device
/// phases, batches and sleep skip — up to a horizon the machine gives
/// (`docs/architecture/machine.md#nodes-agents-and-links`).
///
/// The machine takes the horizon from every other node's earliest possible send plus the least latency of the links
/// from that node, the next item due to this one, and the sync points (every runner cadence, input, snapshot, rewind
/// capture and scenario stop). So whatever reaches the node arrives at or after its time, and the state at a sync point
/// does not depend on the horizons that reached it (C4). A node whose agents are all gated can send nothing before its
/// [`Node::next_due`] or the next item due to it, which is what lets the other nodes run far ahead of it.
pub trait NodeRun: Node {
    /// The node's time: its devices' time (the device phase's `now`), at or behind every running agent's local time
    /// (C3). Its sends are stamped with it ([`Node::take_sends`]) and items delivered at it ([`Node::deliver`]).
    fn now(&self) -> Time;

    /// Runs the node towards `h`, later than [`NodeRun::now`]: each agent runs the instructions that start before `h`
    /// (C2), the device phases run at the node's time up to `h`, and while every agent is gated the node's time moves
    /// over the times where nothing is due ([`Timed`]'s quiet window).
    ///
    /// [`RunExit::Limit`]: the node's time is `h`, or past it by what was left of an instruction that started before
    /// `h` and reached a device after it: the device phase runs at the access's time, so the horizon moves neither the
    /// state nor a send. [`RunExit::Yield`]: it returned at its time, after a send or for a reason of its own (C6). It
    /// never returns [`RunExit::Gated`]: a gated node's time moves on to `h`. A breakpoint, watchpoint or stop ends the
    /// machine's run, with the node at its time.
    fn run_to(&mut self, h: Time) -> RunExit;

    /// Why the node returned [`RunExit::Stop`], in words, taken: the machine reports it as a model's stop. `None`: it
    /// has nothing to say, and the machine reports the exit.
    fn take_halt(&mut self) -> Option<String> {
        None
    }
}

/// The step-clock node's step count and time ([`StepNode::clock`]): the context's `steps` and `now`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NodeClock {
    /// The public step count.
    pub steps: u64,
    /// The node's time in master ticks (the context's `now` times the ticks per step); the device phase's time.
    pub now: Time,
}

/// What a plain batch ran ([`StepNode::run_plain`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Plain {
    /// Whole steps run (0: none was plain; the machine runs the general step).
    pub steps: u64,
    /// The last step's end needs the step's tail (item 20).
    pub tail: bool,
    /// A stop another agent raised in the item 16b run for the batch's last step (the step that released it). The
    /// machine reports it at the next step's top, like its own item 16b stops. `None` in HLE mode, where no batch step
    /// releases an agent.
    pub halt: Option<(AgentId, RunExit)>,
}

/// Why steps pass with nothing run ([`StepNode::jump`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Jump {
    /// Item 21, the sleep skip: the observers re-derive what they look at (the I-bit observer's last look).
    Sleep,
    /// Item 4, the switched-off jump: nothing else moves.
    Off,
}

/// The power supervisor's mode.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum PowerMode {
    /// The rails are up.
    On,
    /// Switched off: only the always-on part (the RTC, the power-on triggers) runs.
    Off,
    /// The power-up sequence runs until PURX is released.
    PowerUp,
}

/// The model's half of the next wake: what can switch the node on while it is off.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum PowerWake {
    /// The power-up sequence ends (PURX released) at this time.
    Sequence(Time),
    /// An armed RTC alarm at this time (the machine takes the earlier of it and a scripted power-key or charger press).
    Alarm(Time),
    /// Nothing in the node (a scripted press still can).
    Never,
}

/// The texts a power-off line names.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct PowerNote {
    /// Why it went off.
    pub off_cause: &'static str,
    /// What starts the power-up sequence, when one starts at once.
    pub on_cause: &'static str,
}

/// A software reset taken at the step's tail.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ResetNote {
    /// The reset code's name.
    pub what: &'static str,
    /// The program counter of the access that requested it.
    pub pc: u64,
    /// The reason byte the panic path noted, if known, and its name.
    pub reason: Option<(u32, Option<&'static str>)>,
}

/// The node that carries the board's step clock (the UPP or TIKU node), as the machine's step drives it
/// (`docs/architecture/machine.md#the-step`). Agent 0 is the step agent (the MCU). Every other agent runs in item 16b,
/// by index (one or two DSPs beside the MCU in LLE mode), or is gated: HLE mode's `NullDsp` is always gated, which
/// leaves item 16b empty.
///
/// Each step item, the machine's work in it, and the node's methods:
///
/// | Item | The machine | The node |
/// |---|---|---|
/// | 1–3 | stops at a step's top: the budget, `--snapshot-at` points, the rewind capture, a stop another agent raised in the step before (item 16b) | [`StepNode::event_now`] for event points |
/// | 4 | the off branch: the jump, keys, scenario, cadences, the quiet window reset | [`StepNode::powered`], [`StepNode::power_wake`], [`StepNode::jump`], [`StepNode::off_tick`], [`StepNode::power_mode`], [`StepNode::end_quiet`] |
/// | 5 | the plain batch's budget and bookkeeping, only while every other agent is gated or the node interleaves | [`StepNode::run_plain`] |
/// | 6–16 | — | [`Node::run_agent`] (step count + 1 inside) |
/// | 16b | every other running agent, by index, to the step's boundary; a stop latched for the next top | [`Node::run_agent`] of each |
/// | 17 | the runner's cadences, `now` not yet advanced | [`StepNode::clock`], [`StepNode::end_quiet`] |
/// | 18 | — | [`Node::device_phase`] one step on |
/// | 19 | the plain horizon | [`StepNode::next_general_step`] |
/// | 20a | the rewind's failure capture | [`StepNode::watchdog_starvations`] |
/// | 20b | power off: the wake, the line, wait or end | [`StepNode::power_mode`], [`StepNode::power_off`] |
/// | 20c | the quiet window reset | [`StepNode::sw_reset`] |
/// | 20d | — | [`StepNode::tail_observe`] |
/// | 20e | the rewind, the end of the run | [`StepNode::take_stop`] |
/// | 21 | the sleep skip's bound and bookkeeping, only when every agent is gated; while another agent runs, the gated steps run item 16b many at once (the DSP-only batch) | [`StepNode::may_sleep`], [`Node::next_due`], [`StepNode::jump`], [`StepNode::run_plain`] for the running agents |
///
/// The step agent keeps its [`AgentInfo`] gate current ([`GateReasons::CLOCK_CONTROL`] while the MCU clock is stopped:
/// CC1 bit 4 clear on the UPP). The machine reads it through [`StepNode::step_agent_runs`] (items 5, 20 and 21).
pub trait StepNode: Node {
    /// The step count and the node's time. At a step's top `now` is `steps` steps of master time from the run's start
    /// (`T = N`). After [`Node::run_agent`] the count is one more and `now` stays (item 17's `(N+1, T)`) until
    /// [`Node::device_phase`] one step on.
    fn clock(&self) -> NodeClock;

    /// The plain batch (item 5): whole steps of the step agent while the count is below `until_step`, each with the
    /// poll detector, the tripwire, the instruction, the I-bit observer, the count, the delivery, `now + 1` and the
    /// device phase. The default runs nothing, and the machine runs the general step.
    ///
    /// It stops before a step that is not plain: the MCU clock stopped, the pc on a panic landmark, a prefetch abort
    /// due, the flash in command mode, or (from its second step on) one of `events` holding ([`StepNode::event_now`]).
    /// It stops after a step whose end needs the tail ([`Plain::tail`]): an abort pending, the pc in the boot ROM, or,
    /// only when a model moved, a new watchdog starvation, the power supervisor not on, a latched reset or the MCU
    /// clock stopped. The machine keeps every runner cadence, snapshot point, rewind capture and observed step out of
    /// the batch (item 19). In a machine of several nodes it also stops after a step that sent on a link
    /// ([`Node::take_sends`]): the machine stamps a send with the time of the next step's top.
    ///
    /// The machine asks for a batch only while every other agent is gated, unless the node interleaves
    /// ([`StepNode::plain_interleaves`]). Without interleaving, a step whose instruction opens another agent's gate
    /// ends the batch, and the node runs item 16b for it before the device phase, so the step equals the general step;
    /// a gate a device phase opens ends the batch after that phase. With interleaving, each step runs item 16b for
    /// every other running agent (after the step agent's instruction, before the device phase, inputs sampled as in the
    /// general step), and an opening gate does not end the batch.
    ///
    /// The DSP-only batch (`a` not the step agent) runs every running agent but the step agent, `a` first. The machine
    /// asks for it in the sleeping loop while the step agent is gated and nothing falls at the steps' tops before
    /// `until_step`. Each step is the general step: the gated step agent's items 6–16 (the count and the delivery's
    /// look), item 16b for every running agent by index, `now + 1`, and the device phase when due or touched. It stops
    /// before a step where the step agent is about to run (its clock, or a line that wakes it), no other agent runs, or
    /// (from its second step on) one of `events` holds. It stops after a step that needs the tail, printed, sent on a
    /// link, closed the last running agent's gate (the sleep skip may follow), or raised a stop in item 16b
    /// ([`Plain::halt`]). Other gates opening or closing do not end it. A node that cannot batch a step (an instrument
    /// that looks at every step) runs none, and the machine runs that step itself.
    ///
    /// Audit mode compares every batch with as many general steps, which run item 16b; for a DSP-only batch their quiet
    /// device phases are forced.
    ///
    /// Run-ahead (`docs/architecture/machine.md#run-ahead`): an agent's run may cross its step's end into the pure
    /// steps after it ([`StepCrossing::cross_step`](crate::StepCrossing::cross_step)) only while every other agent but
    /// the step agent is gated. While two or more run, each stops at every step's boundary, by index. A write another
    /// master can read is an event (the node's sharing map says which stores).
    fn run_plain(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        let _ = (a, until_step, events);
        Plain::default()
    }

    /// Whether each plain batch step runs item 16b for the other running agents. If not (the default), the machine
    /// takes the general step while another agent runs.
    fn plain_interleaves(&self) -> bool {
        false
    }

    /// Whether the step agent runs (the MCU not gated), for items 5 and 21: a plain batch only while it runs; the
    /// sleeping loop's gated steps and the DSP-only batch only while it does not. A node composes it from what its
    /// firmware idles through (a clock-control register, a core's wait-for-interrupt gate) and keeps the step agent's
    /// [`AgentInfo`] gate equal to it wherever the machine reads either (a snapshot's node table saves the gate). It
    /// must depend on saved state alone, so a restored machine answers as the uninterrupted one at every step. The
    /// default reads the step agent's gate.
    fn step_agent_runs(&self) -> bool {
        self.agents().first().is_some_and(|a| a.gate().is_open())
    }

    /// The runner ended the quiet window. Only these end it: a runner event that reaches a model (an item-17 cadence,
    /// never the screenshot), a link's delivery ([`Node::deliver`]), the end of each off-branch iteration, and a
    /// software reset. `lines_stale` also drops the cached interrupt lines (the off branch and the software reset).
    fn end_quiet(&mut self, lines_stale: bool);

    /// Whether the step agent may be skipped from here (item 21): the sleep skip allowed (no every-step observer such
    /// as `--lstrace`), the MCU clock stopped, nothing touched since the device phase, no interrupt line up, and none
    /// of the `k = 0` cases (the poll detector awake, the pc on a panic landmark or in the boot ROM, a watched pc
    /// pending there, the I bit moved since the observer's last look). The machine adds that every other agent is
    /// gated ([`Node::agents`]). Whatever can open such an agent's gate while it sleeps (an interrupt that ends a DSP's
    /// `IDLE`, a release) must be in [`Node::next_due`], which bounds the skip.
    fn may_sleep(&self) -> bool;

    /// `k` steps pass with nothing run (items 4 and 21): the step count and `now` advance by `k` together, and no hook,
    /// tick or observer runs (each would be a no-op).
    fn jump(&mut self, k: u64, why: Jump);

    /// The next step count at or after `from` where an observer must see the general step (a `--fold-at` point, taken
    /// before the instruction at item 11); the plain horizon and the sleep skip stop before it.
    fn next_general_step(&self, from: u64) -> Option<u64> {
        let _ = from;
        None
    }

    /// The snapshot event names, indexed by id, that `--snapshot-at KIND@STEP` resolves against.
    fn event_names(&self) -> &[&'static str] {
        &[]
    }

    /// Whether event `ev` holds now.
    fn event_now(&self, ev: u16) -> bool {
        let _ = ev;
        false
    }

    /// Whether the processors have power: false when switched off and during the power-up sequence (item 4 takes the
    /// off branch then).
    fn powered(&self) -> bool;

    /// The power supervisor's mode (items 4 and 20b).
    fn power_mode(&self) -> PowerMode;

    /// The model's part of the next wake (items 4 and 20b).
    fn power_wake(&self) -> PowerWake;

    /// One off-branch iteration at the step the jump landed on: the always-on RTC's tick, then the power supervisor's.
    /// When PURX is released the node powers on and returns the cause.
    fn off_tick(&mut self) -> Option<&'static str>;

    /// Item 20b: the supervisor left its on mode, so switch the processors off ([`StepNode::powered`] false, the panel
    /// dark, the camera unpowered, the DSP silenced; the CPU keeps its state).
    fn power_off(&mut self) -> PowerNote;

    /// The watchdog's starvation count (item 20a: a new one is a rewind trigger).
    fn watchdog_starvations(&self) -> u64 {
        0
    }

    /// Item 20c: performs a latched software reset (the UPP reset alone; RAM, the supervisor and the panel keep going).
    /// The machine then ends the quiet window with the lines stale.
    fn sw_reset(&mut self) -> Option<ResetNote>;

    /// Item 20d: the tail's observers (the boot-ROM observer when the pc is inside the ROM).
    fn tail_observe(&mut self) {}

    /// Item 20e: a model's pending stop (an abort under the ABORT policy, a register contract) as its report line; the
    /// run then ends.
    fn take_stop(&mut self) -> Option<String>;

    /// The node's part of the `runner` section (v2), after the machine's countdowns: the counters of the delivery, the
    /// I-bit observer, the NOR tripwire, `--watch-pc` and the folds.
    fn visit_runner_part(&mut self, v: &mut dyn Visitor) {
        let _ = v;
    }

    /// The device phase with the quiet window ignored, every timed model ticked (audit mode). An idle tick changes
    /// nothing but the node's time ([`Timed`]), so this and [`Node::device_phase`] must leave the same state whenever
    /// [`Node::next_due`] is after `now`.
    fn device_phase_forced(&mut self, now: Time) {
        self.device_phase(now);
    }
}

#[cfg(test)]
mod tests {
    use super::{AgentId, AgentInfo, Breakpoints, Node, NodeRun, RunExit};
    use crate::link::{LinkItem, PortId};
    use crate::section::SectionDecl;
    use crate::time::Time;
    use crate::visit::Visitor;
    use alloc::vec;
    use alloc::vec::Vec;

    /// A node beside the step node at its smallest: it raises a level at each 1,000 ticks it reaches, and returns
    /// there (C1); it keeps what is delivered, with its time.
    struct Pulse {
        now: u64,
        out: Vec<(PortId, LinkItem)>,
        got: Vec<(u64, PortId, LinkItem)>,
    }

    impl Node for Pulse {
        fn agents(&self) -> &[AgentInfo] {
            &[]
        }
        fn run_agent(&mut self, _a: AgentId, _limit: Time) -> RunExit {
            RunExit::Gated
        }
        fn device_phase(&mut self, now: Time) {
            self.now = now.0;
        }
        fn next_due(&self) -> Time {
            Time((self.now / 1000 + 1) * 1000)
        }
        fn sections(&self) -> &[SectionDecl] {
            &[]
        }
        fn visit_section(&mut self, _index: usize, _v: &mut dyn Visitor) {}
        fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
            out.append(&mut self.out);
        }
        fn deliver(&mut self, port: PortId, item: LinkItem) {
            self.got.push((self.now, port, item));
        }
    }

    impl NodeRun for Pulse {
        fn now(&self) -> Time {
            Time(self.now)
        }
        fn run_to(&mut self, h: Time) -> RunExit {
            let due = self.next_due();
            if due < h {
                self.device_phase(due);
                self.out.push((PortId(0), LinkItem::Level(true)));
                RunExit::Yield
            } else {
                self.now = h.0;
                RunExit::Limit
            }
        }
    }

    /// A node with no ports sends nothing and ignores a delivery (the defaults).
    struct Silent;

    impl Node for Silent {
        fn agents(&self) -> &[AgentInfo] {
            &[]
        }
        fn run_agent(&mut self, _a: AgentId, _limit: Time) -> RunExit {
            RunExit::Gated
        }
        fn device_phase(&mut self, _now: Time) {}
        fn next_due(&self) -> Time {
            Time::NEVER
        }
        fn sections(&self) -> &[SectionDecl] {
            &[]
        }
        fn visit_section(&mut self, _index: usize, _v: &mut dyn Visitor) {}
    }

    /// The run node returns at each send with its time the send's, reaches the horizon otherwise, and takes a delivery
    /// at its time; the machine drives it through `dyn NodeRun`. A node without ports sends nothing.
    #[test]
    fn a_run_node_returns_at_its_sends_and_takes_deliveries_at_its_time() {
        let mut p = Pulse {
            now: 0,
            out: Vec::new(),
            got: Vec::new(),
        };
        let n: &mut dyn NodeRun = &mut p;
        let mut sent = Vec::new();
        let mut stamps = Vec::new();
        while n.now() < Time(2_500) {
            let exit = n.run_to(Time(2_500));
            let before = sent.len();
            n.take_sends(&mut sent);
            stamps.extend(core::iter::repeat_n(n.now(), sent.len() - before));
            assert_eq!(
                exit == RunExit::Yield,
                sent.len() > before,
                "a return at each send, and only there"
            );
        }
        assert_eq!(n.now(), Time(2_500));
        assert_eq!(stamps, [Time(1_000), Time(2_000)]);
        assert_eq!(sent, [(PortId(0), LinkItem::Level(true)); 2]);
        n.deliver(PortId(1), LinkItem::Word(7));
        assert_eq!(p.got, [(2_500, PortId(1), LinkItem::Word(7))]);

        let mut q = Silent;
        let mut none = vec![(PortId(9), LinkItem::Level(false))];
        q.take_sends(&mut none);
        q.deliver(PortId(0), LinkItem::char(0x55, 23_400));
        assert_eq!(none.len(), 1, "nothing added");
    }

    /// A breakpoint stops once, its instruction runs on the next look, and it stops again after that; a full set
    /// refuses a new address but not one it holds; removing the one just reported forgets it.
    #[test]
    fn a_breakpoint_stops_once_then_lets_its_instruction_run() {
        let mut b = Breakpoints::<2>::default();
        assert!(b.is_empty());
        assert!(b.add(0x100) && b.add(0x100) && b.add(0x200));
        assert!(!b.add(0x300), "full");
        assert!(!b.is_empty());
        assert!(b.stops_at(0x100));
        assert!(!b.stops_at(0x100), "the one just reported runs");
        assert!(b.stops_at(0x100), "and stops again");
        b.clear_resume();
        assert!(b.stops_at(0x100), "a moved pc stops there again");
        assert!(b.remove(0x100));
        assert!(!b.stops_at(0x100));
        assert!(!b.remove(0x100));
        assert!(b.stops_at(0x200));
        assert!(b.add(0x300));
        assert!(!b.stops_at(0x200), "the one just reported runs");
    }
}
