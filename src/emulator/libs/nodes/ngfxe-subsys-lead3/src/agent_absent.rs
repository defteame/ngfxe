// SPDX-License-Identifier: MPL-2.0

//! The agent in a build without LLE mode: the items a node names of [`agent`](crate::agent), each type with no value
//! and each constructor stopping; [`Inputs`] and [`AgentStats`] are compiled in every build. None of it is reached: the
//! node holds its agent as an LLE-mode part (`None` in such a build), and the session refuses `--dsp lle` before any
//! node is built (`ngfxe_emu_core::lle::DSP_LLE`). A new agent item that a node names needs its stand-in here.

use core::convert::Infallible;
use core::fmt;
use core::marker::PhantomData;

use ngfxe_cpu_c55x::{C55xBus, Config, Lead3, StopReport};
use ngfxe_emu_core::lle::NoLle;
use ngfxe_emu_core::{AddrRange, GateReasons, IrqInputs, RunExit, Time};
use ngfxe_emu_state::{Visit, Visitor};

pub use crate::agent_types::{AgentStats, Inputs};

/// No section: a build without LLE mode registers none.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("", 0);
/// No section's version.
pub const STATE_VERSION: u32 = 0;

/// Agent 1 in a build without LLE mode: no value.
pub struct Agent<B: C55xBus>(Infallible, PhantomData<B>);

impl<B: C55xBus> Agent<B> {
    /// Stops: a build without LLE mode makes no agent.
    ///
    /// # Panics
    ///
    /// Always: the session refuses `--dsp lle` in such a build before any node is built.
    #[must_use]
    pub fn new(cfg: Config) -> Agent<B> {
        let _ = cfg;
        panic!("{}", NoLle)
    }
    /// The core.
    #[must_use]
    pub fn core(&self) -> &Lead3<B> {
        match self.0 {}
    }
    /// The core, mutably.
    pub fn core_mut(&mut self) -> &mut Lead3<B> {
        match self.0 {}
    }
    /// Why the agent is stopped.
    #[must_use]
    pub fn gate(&self) -> GateReasons {
        match self.0 {}
    }
    /// Whether the agent waits on its bus.
    #[must_use]
    pub fn stalled(&self) -> bool {
        match self.0 {}
    }
    /// The reset pulses applied so far.
    #[must_use]
    pub fn resets_seen(&self) -> u64 {
        match self.0 {}
    }
    /// The lines last sampled.
    #[must_use]
    pub fn lines(&self) -> IrqInputs {
        match self.0 {}
    }
    /// The counts.
    #[must_use]
    pub fn stats(&self) -> &AgentStats {
        match self.0 {}
    }
    /// A stall let go of; whether it was in an interrupt's entry.
    pub fn unstall(&mut self) -> bool {
        match self.0 {}
    }
    /// The local time.
    #[must_use]
    pub fn local(&self) -> Time {
        match self.0 {}
    }
    /// The DSP domain's rate.
    pub fn set_rate(&mut self, num: u64, den: u64) {
        let _ = (num, den);
        match self.0 {}
    }
    /// Drops pre-decoded code.
    pub fn invalidate_code(&mut self, range: AddrRange) {
        let _ = range;
        match self.0 {}
    }
    /// The latched stop report.
    pub fn take_stop(&mut self) -> Option<StopReport> {
        match self.0 {}
    }
    /// The node's inputs.
    pub fn sample(&mut self, i: &Inputs, now: Time) -> bool {
        let _ = (i, now);
        match self.0 {}
    }
    /// A run to `limit`.
    pub fn run(&mut self, bus: &mut B, limit: Time) -> RunExit {
        let _ = (bus, limit);
        match self.0 {}
    }
    /// A run to `limit` across the machine's steps.
    pub fn run_ahead(&mut self, bus: &mut B, limit: Time, edge: Time) -> RunExit {
        let _ = (bus, limit, edge);
        match self.0 {}
    }
    /// A run across the machine's steps with translated code.
    pub fn run_ahead_with(
        &mut self,
        bus: &mut B,
        limit: Time,
        edge: Time,
        blocks: Option<&mut dyn ngfxe_cpu_c55x::xlat::Blocks<B>>,
    ) -> RunExit {
        let _ = (bus, limit, edge, blocks);
        match self.0 {}
    }
    /// After a restore.
    pub fn loaded(&mut self) {
        match self.0 {}
    }
    /// A run apart from another master.
    pub fn run_apart(
        &mut self,
        bus: &mut B,
        limit: Time,
        edge: Time,
        blocks: Option<&mut dyn ngfxe_cpu_c55x::xlat::Blocks<B>>,
    ) -> RunExit {
        let _ = (bus, limit, edge, blocks);
        match self.0 {}
    }
    /// The agent's state now.
    #[must_use]
    pub fn save(&self) -> AgentSave {
        match self.0 {}
    }
    /// The agent put back.
    pub fn restore(&mut self, s: &AgentSave) {
        let _ = s;
        match self.0 {}
    }
    /// Its counts.
    pub fn visit_stats(&mut self, v: &mut dyn Visitor) {
        let _ = v;
        match self.0 {}
    }
}

/// An agent's state in a build without LLE mode: no value.
#[derive(Clone, Debug)]
pub struct AgentSave(Infallible);

impl<B: C55xBus> Visit for Agent<B> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let _ = v;
        match self.0 {}
    }
}

impl<B: C55xBus> fmt::Debug for Agent<B> {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {}
    }
}
