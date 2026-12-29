// SPDX-License-Identifier: MPL-2.0

//! Run census (diagnostic, not state): why each of agent 1's run-ahead runs began, for the dispatcher's chain-start
//! census (`ngfxe_xlat_c55x::dispatch::Ram::run_start`). A chain that begins a run counts under the run's cause; one
//! inside a run, under how the chain before it ended. Reasons are noted where the machine already decides. The machine
//! reads only [`RunCensus::phase`], which `Fab::take_phases` and the MCU translator's landing check against the
//! predicted quiet phase.

/// The census's state ([`crate::fabric::Fab::runs`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunCensus {
    /// Look up again which model a full device phase served: the bench's census (`NGFXE_XLAT_ENDS`), never the
    /// machine's own runs.
    pub(crate) on: bool,
    /// Agent 1's run-ahead runs so far.
    pub(crate) seq: u64,
    /// Why the current run began.
    pub(crate) why: RunWhy,
    /// Why the next run will begin, as far as known.
    pub(crate) next: RunWhy,
    /// What the last device phase was ([`RunWhy::CtsiQuiet`] and its siblings).
    pub(crate) phase: RunWhy,
}

impl Default for RunCensus {
    fn default() -> Self {
        RunCensus {
            on: false,
            seq: 0,
            why: RunWhy::Unknown,
            next: RunWhy::Unknown,
            phase: RunWhy::Unknown,
        }
    }
}

/// Why a run began: how the run before ended, or the MCU awake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunWhy {
    /// No reason noted (the first run, a run after a load).
    Unknown,
    /// At an event: the step that met it was touched, and its device phase ran.
    Cut,
    /// At `IDLE`.
    Idle,
    /// At a stall (the rings' gate).
    Stall,
    /// At the batch's bound: a runner's cadence, a snapshot point, the run's end.
    Bound,
    /// With no run-ahead horizon (an event point holding, a busy die, the switch off).
    NoAhead,
    /// Short of its horizon for another reason (a yield with nothing touched, a stop, a line).
    Short,
    /// At a due device phase where only the CTSI ticked, moving no output.
    CtsiQuiet,
    /// At a due device phase where only the CTSI ticked, moving an output.
    CtsiMoved,
    /// At a full device phase, by the first model whose due had come.
    Phase(DueModel),
    /// The MCU awake: a run in a waiting loop's virtual steps (`crate::mcu_wait`).
    McuWait,
    /// The MCU awake: a run after the MCU's lead (`crate::mcu_lead`).
    McuLead,
}

impl RunWhy {
    /// The reason as the census prints it.
    #[must_use]
    pub(crate) const fn text(self) -> &'static str {
        match self {
            RunWhy::Unknown => "no reason noted (the first run, a run the machine started elsewhere)",
            RunWhy::Cut => "the run before ended at an event (the cut): the step's device phase",
            RunWhy::Idle => "the run before ended at IDLE: the DSP gated, woken by a line",
            RunWhy::Stall => "the run before ended at a stall (the rings' gate)",
            RunWhy::Bound => "the run before ended at the batch's bound (a cadence, a point, the budget)",
            RunWhy::NoAhead => "the run before ran to its step's end alone (no run-ahead: a point, a busy die)",
            RunWhy::Short => "the run before ended short of its horizon (a yield with nothing touched, a stop)",
            RunWhy::CtsiQuiet => "the run before ended at a due device phase: the CTSI's alone, quiet",
            RunWhy::CtsiMoved => "the run before ended at a due device phase: the CTSI's alone, an output moved",
            RunWhy::Phase(m) => m.text(),
            RunWhy::McuWait => "the MCU awake: a run beside its waiting loop (virtual)",
            RunWhy::McuLead => "the MCU awake: a run after its lead",
        }
    }
}

impl core::fmt::Display for RunWhy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.text())
    }
}

/// A model whose due a device phase may serve, in the order `Fab::each_due` asks them; [`DueModel::None`] when none
/// had come.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DueModel {
    /// The PLLs.
    Pll,
    /// The CTSI (with others: the CTSI alone is [`RunWhy::CtsiQuiet`] or [`RunWhy::CtsiMoved`]).
    Ctsi,
    /// The UEM.
    Uem,
    /// The CBUS.
    Cbus,
    /// The UIF.
    Uif,
    /// The codec interface fed by the MCU, on a die whose main processor sends sound.
    Wave,
    /// BRAIN.
    Brain,
    /// The ACCIF.
    Accif,
    /// LLE mode's receive path (the MFI's).
    Rx,
    /// LLE mode's codec interface.
    Codec,
    /// LLE mode's megacell DMA.
    Dma,
    /// The voice bus to another node.
    Voice,
    /// The DSP slot (the MDI's).
    Slot,
    /// The scheduler.
    Sched,
    /// The end of the repeated-NOP wait (agent 1 idled by the node).
    NopPark,
    /// The accessory line's engine.
    AccLine,
    /// None due (the quiet window ended).
    None,
}

impl DueModel {
    /// The census line for a full device phase that served this model's due.
    #[must_use]
    pub(crate) const fn text(self) -> &'static str {
        match self {
            DueModel::Pll => "the run before ended at a due device phase: the PLLs'",
            DueModel::Ctsi => "the run before ended at a due device phase: the CTSI's with others",
            DueModel::Uem => "the run before ended at a due device phase: the UEM's",
            DueModel::Cbus => "the run before ended at a due device phase: the CBUS's",
            DueModel::Uif => "the run before ended at a due device phase: the UIF's",
            DueModel::Wave => "the run before ended at a due device phase: the MCU's sound's",
            DueModel::Brain => "the run before ended at a due device phase: BRAIN's",
            DueModel::Accif => "the run before ended at a due device phase: the ACCIF's",
            DueModel::Rx => "the run before ended at a due device phase: the receive path's (the MFI's)",
            DueModel::Codec => "the run before ended at a due device phase: the codec interface's",
            DueModel::Dma => "the run before ended at a due device phase: the megacell's DMA's",
            DueModel::Voice => "the run before ended at a due device phase: the voice bus's",
            DueModel::Slot => "the run before ended at a due device phase: the DSP slot's (the MDI's)",
            DueModel::Sched => "the run before ended at a due device phase: the scheduler's",
            DueModel::NopPark => {
                "the run before ended at a due device phase: the repeated-NOP wait's end (agent 1 idled by the node)"
            }
            DueModel::AccLine => "the run before ended at a due device phase: the accessory line's engine's",
            DueModel::None => "the run before ended at a due device phase: none due (the quiet window ended)",
        }
    }
}
