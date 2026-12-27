// SPDX-License-Identifier: MPL-2.0

//! The agent ([`Agent`]): a Lead3 core (`ngfxe-cpu-c55x`) over a [`C55xBus`] as one of a node's DSP agents, with its
//! gate, interrupt inputs and reset. The machine runs it in item 16b; the MCU meets it through the hardware, not
//! through `ngfxe_dsp::MailboxModel`. A node holds one per DSP and runs each past a step's end only while the others
//! are gated (`ngfxe_emu_core::StepNode::run_plain`).
//!
//! The gate ([`GateReasons`]) stops the agent while any reason holds. On the UPP node:
//!
//! | Reason | Held while | From |
//! |---|---|---|
//! | `HOLD` | DSPMIF's hold net is up: from power-on and each UPP reset until the MCU's start (`DSP_DMIfCtrlR1 ← 0x0AA9`) | \[C the write; D that it releases\]; `ngfxe_ip_upp::dspmif::DspNets` |
//! | `CLOCK_CONTROL` | the CTSI stops the DSP's clock | the CTSI's DSP half |
//! | `IDLE` | the core executed `IDLE` with ICR's CPU domain set, until its interrupt lines change | the core |
//! | `POWER` | the UPP's power domain is off | the node's power state |
//! | [`STALL`] | the bus holds an access until the node lets it through ([`Inputs::bus_held`]); a reset abandons it | the node's gate on the shared MDI RAM, SSSR bit 0 \[S\] |
//!
//! Each DSPMIF reset pulse not yet applied ([`Inputs::resets`]) is a hardware reset of the core: IVPD = `0xFFFF`, the
//! reset vector fetched at program byte `0xFFFF00`, where the memory view maps the boot window \[U\]
//! (`crate::instance`).
//!
//! Time: the core counts cycles and bus waits at the DSP domain's rate ([`Agent::set_rate`]). Gated, it stands still;
//! when the gate opens it takes the node's time, except after a stall, which is charged as whole cycles of waiting
//! (`ngfxe_cpu_c55x::Lead3::wait_until`).
//!
//! Wake \[D\]: an idle core leaves `IDLE` at a boundary when an NMI or an enabled maskable request is pending, even
//! with INTM set (the P unit of `ngfxe-cpu-c55x`); a line's request latches into IFR on its rising edge. So any line
//! change releases `IDLE`, and the core wakes or idles again at once; with no change it stays gated.
//!
//! Its section ([`SECTION`]) holds what neither the node's devices nor the core's `lead3` section carry, so a restore
//! continues exactly as the run would have. The counts ([`AgentStats`]) are not state.
//!
//! No host access, no global state, no floating point, no `usize` in state.

use alloc::format;
use core::fmt;

use ngfxe_cpu_c55x::{C55xBus, C55xSave, Config, Lead3, StopReport};
use ngfxe_emu_core::{AddrRange, GateReasons, IrqInputs, Processor, ResultCode, RunExit, Time};
use ngfxe_emu_state::{Visit, Visitor};

/// The agent's section, `agent` under the core's leaf `c55x` (`cdsp.c55x.agent`; `lead3.agent` in the UPP node's flat
/// layout).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("c55x", "agent", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;

/// The stall: the core waits on its bus with its bundle undone (`ngfxe_cpu_c55x::BusFault::Stall`) until
/// [`Inputs::bus_held`] clears. Node reason 0 ([`GateReasons::node`], bit 8).
pub const STALL: GateReasons = GateReasons(1 << 8);

/// The reasons [`Agent::sample`] sets from the node's inputs.
const INPUT_REASONS: GateReasons =
    GateReasons(GateReasons::HOLD.0 | GateReasons::CLOCK_CONTROL.0 | GateReasons::POWER.0);

/// The reasons this agent ever holds: a restore refuses any other bit.
const REASONS: GateReasons = GateReasons(INPUT_REASONS.0 | GateReasons::IDLE.0 | STALL.0);

pub use crate::agent_types::{AgentStats, Inputs};

/// A Lead3 as a node's DSP agent.
pub struct Agent<B: C55xBus> {
    core: Lead3<B>,
    gate: GateReasons,
    resets_seen: u64,
    lines: IrqInputs,
    stats: AgentStats,
}

impl<B: C55xBus> fmt::Debug for Agent<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Agent")
            .field("gate", &self.gate)
            .field("resets_seen", &self.resets_seen)
            .field("lines", &self.lines)
            .field("pc", &self.core.regs().pc)
            .field("local", &self.core.local())
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl<B: C55xBus> Agent<B> {
    /// The agent at power-on with core config `cfg` (`Config::lead3()`): held ([`Inputs::POWER_ON`]), its reset
    /// vector's fetch pending.
    #[must_use]
    pub fn new(cfg: Config) -> Agent<B> {
        Agent {
            core: Lead3::new(cfg),
            gate: GateReasons::HOLD,
            resets_seen: 0,
            lines: IrqInputs::NONE,
            stats: AgentStats::default(),
        }
    }

    /// The core.
    #[must_use]
    pub fn core(&self) -> &Lead3<B> {
        &self.core
    }

    /// The core, for a debugger or a test.
    pub fn core_mut(&mut self) -> &mut Lead3<B> {
        &mut self.core
    }

    /// Why the agent is stopped ([`GateReasons::OPEN`] when it runs).
    #[must_use]
    pub const fn gate(&self) -> GateReasons {
        self.gate
    }

    /// The reset pulses applied so far.
    #[must_use]
    pub const fn resets_seen(&self) -> u64 {
        self.resets_seen
    }

    /// Whether [`STALL`] holds the gate.
    #[must_use]
    pub const fn stalled(&self) -> bool {
        self.gate.holds(STALL)
    }

    /// The lines last sampled.
    #[must_use]
    pub const fn lines(&self) -> IrqInputs {
        self.lines
    }

    /// The counts.
    #[must_use]
    pub const fn stats(&self) -> &AgentStats {
        &self.stats
    }

    /// Lets go of a stall its bus made for the node's own ends, not the hardware's: the gate open, the stall uncounted.
    /// In an interrupt's entry the core stopped with it ([`C55xBus::entry_may_stall`]): its report taken, the stop
    /// uncounted, and `true`.
    pub fn unstall(&mut self) -> bool {
        if self.gate.holds(STALL) {
            self.gate.release(STALL);
            self.stats.stalls = self.stats.stalls.wrapping_sub(1);
            return false;
        }
        let entry = self.core.take_stop().is_some();
        self.stats.stops = self.stats.stops.wrapping_sub(u64::from(entry));
        entry
    }

    /// The core's local time.
    #[must_use]
    pub fn local(&self) -> Time {
        self.core.local()
    }

    /// Sets the DSP domain's rate: `num / den` master ticks a cycle (DSPPLL's at lock).
    pub fn set_rate(&mut self, num: u64, den: u64) {
        self.core.set_rate(num, den);
    }

    /// Drops the core's pre-decoded code over program bytes `range`, after a write the core did not make.
    pub fn invalidate_code(&mut self, range: AddrRange) {
        self.core.invalidate_code(range);
    }

    /// Takes the core's latched stop report; the core runs again at its next run.
    pub fn take_stop(&mut self) -> Option<StopReport> {
        self.core.take_stop()
    }

    fn set_reason(&mut self, reason: GateReasons, held: bool) {
        if held {
            self.gate.hold(reason);
        } else {
            self.gate.release(reason);
        }
    }

    /// Applies the node's inputs at node time `now`, reset pulses first; returns whether the gate changed. A node calls
    /// it wherever its inputs can have moved.
    pub fn sample(&mut self, i: &Inputs, now: Time) -> bool {
        let was = self.gate;
        if i.resets != self.resets_seen {
            self.stats.resets = self.stats.resets.wrapping_add(i.resets.wrapping_sub(self.resets_seen));
            self.resets_seen = i.resets;
            self.core.hardware_reset();
            // a reset ends IDLE and abandons a stalled access
            self.gate.release(GateReasons::IDLE);
            self.gate.release(STALL);
        }
        // once the bus lets the access through, the core reruns the undone bundle
        let stall_ends = self.gate.holds(STALL) && !i.bus_held;
        if stall_ends {
            self.gate.release(STALL);
        }
        if i.hold != self.gate.holds(GateReasons::HOLD) {
            if i.hold {
                self.stats.holds = self.stats.holds.wrapping_add(1);
            } else {
                self.stats.releases = self.stats.releases.wrapping_add(1);
            }
        }
        self.set_reason(GateReasons::HOLD, i.hold);
        self.set_reason(GateReasons::CLOCK_CONTROL, i.clock_stopped);
        self.set_reason(GateReasons::POWER, !i.powered);
        if i.lines != self.lines {
            self.lines = i.lines;
            self.core.set_irq_inputs(i.lines);
            if self.gate.holds(GateReasons::IDLE) {
                self.gate.release(GateReasons::IDLE);
                self.stats.wakes = self.stats.wakes.wrapping_add(1);
            }
        }
        if !was.is_open() && self.gate.is_open() {
            if stall_ends {
                // charged as whole cycles of waiting
                self.core.wait_until(now);
            } else {
                self.core.set_local(now);
            }
        }
        self.gate != was
    }

    /// Runs every instruction that starts before `limit` (item 16b). [`RunExit::Gated`] means the core idled or
    /// stalled a bundle (`IDLE` or [`STALL`] now held); after [`RunExit::Stop`], see [`Agent::take_stop`]. A gated
    /// agent does not run.
    pub fn run(&mut self, bus: &mut B, limit: Time) -> RunExit {
        self.run_ahead(bus, limit, limit)
    }

    /// [`Agent::run`] across steps (`ngfxe_cpu_c55x::Lead3::run_ahead`): `edge` is the end of the node's current step;
    /// at each step end before `limit` the bus decides whether to go on (`ngfxe_emu_core::StepCrossing::cross_step`) or
    /// return [`RunExit::Limit`].
    pub fn run_ahead(&mut self, bus: &mut B, limit: Time, edge: Time) -> RunExit {
        self.run_ahead_with(bus, limit, edge, None)
    }

    /// [`Agent::run_ahead`] with translated code `blocks` (`ngfxe_cpu_c55x::Lead3::run_ahead_with`); the core
    /// interprets the rest.
    pub fn run_ahead_with(
        &mut self,
        bus: &mut B,
        limit: Time,
        edge: Time,
        blocks: Option<&mut dyn ngfxe_cpu_c55x::xlat::Blocks<B>>,
    ) -> RunExit {
        if !self.gate.is_open() {
            return RunExit::Gated;
        }
        self.stats.runs = self.stats.runs.wrapping_add(1);
        let exit = self.core.run_ahead_with(bus, limit, edge, blocks);
        match exit {
            RunExit::Gated if self.core.stalled() => {
                self.gate.hold(STALL);
                self.stats.stalls = self.stats.stalls.wrapping_add(1);
            }
            RunExit::Gated => {
                self.gate.hold(GateReasons::IDLE);
                self.stats.idles = self.stats.idles.wrapping_add(1);
            }
            RunExit::Stop => self.stats.stops = self.stats.stops.wrapping_add(1),
            _ => {}
        }
        exit
    }

    /// After a restore, gives the core back its lines, which its own section does not save.
    pub fn loaded(&mut self) {
        self.core.set_irq_inputs(self.lines);
    }

    /// [`Agent::run_ahead_with`] for a run apart from another master that may see what it does (a node's DSPs run
    /// apart): its bus stalls the first access the other could see ([`ngfxe_cpu_c55x::BusFault::Stall`]), and that ends
    /// the run before the access, the bundle undone to run again at the next run, the gate open (no [`STALL`], no stall
    /// counted). [`RunExit::Gated`] then means that stop ([`Lead3::stalled`]) or an `IDLE` (the gate holding it, as in
    /// any run). A stop is left latched and uncounted, for the run that takes it.
    pub fn run_apart(
        &mut self,
        bus: &mut B,
        limit: Time,
        edge: Time,
        blocks: Option<&mut dyn ngfxe_cpu_c55x::xlat::Blocks<B>>,
    ) -> RunExit {
        if !self.gate.is_open() {
            return RunExit::Gated;
        }
        self.stats.runs = self.stats.runs.wrapping_add(1);
        let exit = self.core.run_ahead_with(bus, limit, edge, blocks);
        if exit == RunExit::Gated && !self.core.stalled() {
            self.gate.hold(GateReasons::IDLE);
            self.stats.idles = self.stats.idles.wrapping_add(1);
        }
        exit
    }

    /// The agent's state now, for [`Agent::restore`]: its core's ([`Lead3::save`]), its gate and its lines.
    #[must_use]
    pub fn save(&self) -> AgentSave {
        AgentSave {
            core: self.core.save(),
            gate: self.gate,
            lines: self.lines,
            stats: self.stats,
        }
    }

    /// Puts the agent back to `s` ([`Lead3::restore`] for its core), its counts too: what it does again from there counts
    /// once, and what it did in another node counts where it comes back to.
    pub fn restore(&mut self, s: &AgentSave) {
        self.core.restore(&s.core);
        self.gate = s.gate;
        self.lines = s.lines;
        self.stats = s.stats;
    }

    /// Its counts, on the way to the same agent in another node or back. No part of a snapshot, which starts them anew.
    pub fn visit_stats(&mut self, v: &mut dyn Visitor) {
        let s = &mut self.stats;
        for n in [
            &mut s.releases,
            &mut s.holds,
            &mut s.resets,
            &mut s.idles,
            &mut s.wakes,
            &mut s.runs,
            &mut s.stops,
            &mut s.stalls,
        ] {
            v.u64(n);
        }
    }
}

/// An agent's state at one point ([`Agent::save`]).
#[derive(Clone, Debug)]
pub struct AgentSave {
    core: C55xSave,
    gate: GateReasons,
    lines: IrqInputs,
    stats: AgentStats,
}

impl<B: C55xBus> Visit for Agent<B> {
    /// The reset pulses applied, the gate's bits and the lines last sampled. A load refuses a gate bit this agent never
    /// holds (FORMAT).
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("resets_seen");
        v.u64(&mut self.resets_seen);
        let mut g = self.gate.0;
        v.field("gate");
        v.u16(&mut g);
        if v.ok() && g & !REASONS.0 != 0 {
            let why = format!(
                "{}: the gate holds 0x{g:04X}, a reason this agent never holds",
                v.section()
            );
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        self.gate = GateReasons(g);
        let mut l = self.lines.0;
        v.field("lines");
        v.u64(&mut l);
        self.lines = IrqInputs(l);
    }
}
