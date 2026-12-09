// SPDX-License-Identifier: MPL-2.0

//! The plain batch (item 5; `docs/architecture/machine.md#the-fast-variants`): the MCU's whole steps in the node's own
//! loop while both DSPs are gated, each the general step's own pieces — the MCU's run to the step's end
//! (`Node::run_agent`), the device phase (`Node::device_phase`, which returns at its first test inside the quiet window)
//! — with none of the machine's work between them. The horizon (item 19) keeps item 17's cadences, the points and the
//! folds out of the batch.
//!
//! The batch stops before a step that is not plain: an instrument that looks at every instruction is armed, or (after
//! the batch's first step) a `--snapshot-at` event point already reached holds. It stops after a step
//!
//! - whose end needs the tail (item 20, [`Plain::tail`]): an abort pending, a model's stop, a latched reset, the power
//!   supervisor not on, a new watchdog starvation (the node does not know the rewind ring; a tail with nothing to do is
//!   a no-op), the MCU's clock stopped (`crate::idle`: the sleep skip follows the tail);
//! - that printed, so the machine takes its lines at that step's count (`DiagEvent::step`);
//! - that opened a DSP's gate: one its MCU run opened runs in the step's item 16b before the device phase, as in the
//!   general step; one the device phase opened runs from the next step, which the machine takes. A stop the DSP's run
//!   raised is the machine's to report ([`Plain::halt`]).
//!
//! The DSP-only batch (a DSP as the batch's agent) is not built: the machine runs those steps itself.

use ngfxe_emu_core::{AgentId, Node, Plain, PowerMode, RunExit, StepNode, Time};

use crate::fabric::{TPS, ticks};
use crate::node::TikuNode;

/// The step agent: the MCU.
const MCU: AgentId = AgentId(0);

impl TikuNode {
    /// The plain batch for `a`: the MCU's whole steps while the count is below `until_step` ([`crate::plain`]); none
    /// for a DSP.
    pub(crate) fn plain_batch(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        // an instrument that looks at every instruction keeps every step general
        if a != MCU || self.fab.run.per_insn {
            return Plain::default();
        }
        let wd0 = self.fab.d.uem.n_wd_starvations;
        let mut p = Plain::default();
        while self.fab.cx.steps < until_step {
            // after the first step, an event point already reached that holds now goes to the general step
            if p.steps != 0 && events.iter().any(|&e| StepNode::event_now(&*self, e)) {
                break;
            }
            // the step's boundary, as the machine's general step takes it
            let b = Time(ticks(self.fab.cx.now).saturating_add(TPS));
            let _ = Node::run_agent(self, MCU, b);
            p.steps += 1;
            // item 16b for a DSP the MCU's run released, by index, before the device phase
            let mut opened = false;
            for k in 1..self.agents.len() {
                if !self.agents[k].gate().is_open() {
                    continue;
                }
                opened = true;
                let id = AgentId(k as u8);
                match Node::run_agent(self, id, b) {
                    RunExit::Limit | RunExit::Yield | RunExit::Gated => {}
                    exit => {
                        p.halt.get_or_insert((id, exit));
                    }
                }
            }
            Node::device_phase(self, b);
            let f = &self.fab;
            if f.cx.fx.pending_abort().is_some()
                || f.stop.is_some()
                || f.d.latch.pending
                || f.d.uem.power_state() != PowerMode::On
                || f.d.uem.n_wd_starvations != wd0
                || self.cpu.waiting()
            {
                p.tail = true;
                break;
            }
            // a step that printed, released a DSP or let a device phase release one ends the batch
            if opened
                || f.cx.fx.has_diags()
                || !f.d.lines.is_empty()
                || self.agents[1..].iter().any(|g| g.gate().is_open())
            {
                break;
            }
        }
        p
    }
}
