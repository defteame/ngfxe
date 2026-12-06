// SPDX-License-Identifier: MPL-2.0

//! What a core's run asks its bus at a step of the machine (`docs/architecture/machine.md#run-ahead`):
//! [`StepCrossing`], the part of a core's bus that no instruction set owns.
//!
//! A core runs from its local time to a limit ([`RunOn::run`], whole instructions). After each of its own steps (an
//! instruction, a bundle) it asks whether to return to the node ([`StepCrossing::yield_after_step`]); at the end of the
//! machine's step, before its limit, whether to cross it ([`StepCrossing::cross_step`]); and before a translated run
//! past that end, whether it would cross ([`StepCrossing::may_cross`]). Each core's bus trait has this as a supertrait
//! (`ngfxe-cpu-arm`'s `ArmBus`, the physical bus; `ngfxe-cpu-c55x`'s `C55xBus`). The defaults are those of a bus with
//! no steps, so such a bus is `impl StepCrossing for X {}`.
//!
//! A node whose one fabric is the bus of two processors answers for the agent that runs; the node chooses how the bus
//! knows it (a type per agent or a selector).
//!
//! [`RunOn::run`]: crate::RunOn::run

/// The run's questions at the machine's steps. Every default is that of a bus with no steps.
pub trait StepCrossing {
    /// After a step of the core (an instruction, a bundle) and its delivery: whether the run returns to the node now
    /// ([`RunExit::Yield`](crate::RunExit::Yield)), because a device the step touched is due, an instrument wants the
    /// machine, or a run-ahead run met an event in the machine's step (the cut). Default `false`.
    fn yield_after_step(&mut self) -> bool {
        false
    }

    /// **Run-ahead** (`docs/architecture/machine.md#run-ahead`): the core's local time reached the end of the machine's
    /// step it runs in (the edge its run was given, or the end this returned last) before the run's limit; `local` is
    /// when its next step starts. `Some(end)`: the step ended with nothing the machine must see, the bus has moved the
    /// machine to the step holding `local` (every step between passed with nothing run), and `end` is that step's end;
    /// the core runs on. `None` (the default): the run returns there ([`RunExit::Limit`](crate::RunExit::Limit)), as a
    /// run given that edge as its limit would.
    ///
    /// **A crossing changes no answer of [`StepCrossing::yield_after_step`]** (a run asks it once per step across
    /// crossings): it crosses only a pure step, and what runs at the steps it passes changes nothing the core or
    /// another model reads. With more than one agent besides the node's step agent, a node crosses only while the
    /// others are gated ([`StepNode::run_plain`](crate::StepNode::run_plain)).
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        let _ = local;
        None
    }

    /// **Translated runs across steps**: whether [`StepCrossing::cross_step`] would cross the current step's end if the
    /// core reached it with no event met from here. Asked, changing nothing, before a translated run that would pass
    /// the edge; such a run makes no event before the edge, so the answer then equals the answer now. Default `false`:
    /// a translated run stops before the edge.
    fn may_cross(&mut self) -> bool {
        false
    }
}
