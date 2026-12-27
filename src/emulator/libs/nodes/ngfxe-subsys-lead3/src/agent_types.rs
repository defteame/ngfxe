// SPDX-License-Identifier: MPL-2.0

//! What a node hands the agent and what the agent counts ([`Inputs`], [`AgentStats`]): plain values compiled in every
//! build, re-exported by [`crate::agent`] and by its stand-in without LLE mode.

use ngfxe_emu_core::IrqInputs;

/// What the node samples for the agent.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Inputs {
    /// DSPMIF's hold net.
    pub hold: bool,
    /// DSPMIF's reset pulses so far (a count; each one not yet applied is a hardware reset of the core).
    pub resets: u64,
    /// The CTSI stops the DSP's clock.
    pub clock_stopped: bool,
    /// The UPP's power domain is on.
    pub powered: bool,
    /// The interrupt inputs: bit `n` the request of vector `n` (`ngfxe_cpu_c55x::int_line`, `NMI_LINE`).
    pub lines: IrqInputs,
    /// The bus still holds the access the core stalled on (the node's gate on the shared MDI RAM, while SSSR bit 0 is
    /// clear); a stalled agent stays gated until this drops. Ignored while the core is not stalled.
    pub bus_held: bool,
}

impl Inputs {
    /// Power-on: held, powered, no reset pulse, no line, no stall.
    pub const POWER_ON: Inputs = Inputs {
        hold: true,
        resets: 0,
        clock_stopped: false,
        powered: true,
        lines: IrqInputs::NONE,
        bus_held: false,
    };
}

/// What the agent did: the process's counts, not state. Nothing the phone reads, a snapshot holds or a recording checks
/// depends on them. They go along where a node sets the agent back or hands it to another node (`Agent::restore`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct AgentStats {
    /// The hold dropped (a start).
    pub releases: u64,
    /// The hold raised again.
    pub holds: u64,
    /// Reset pulses applied.
    pub resets: u64,
    /// `IDLE` entered.
    pub idles: u64,
    /// `IDLE` released by a line change.
    pub wakes: u64,
    /// Runs the gate let through.
    pub runs: u64,
    /// Runs that ended in a stop.
    pub stops: u64,
    /// Stalls: the bus held an access and the core waited for it.
    pub stalls: u64,
}
