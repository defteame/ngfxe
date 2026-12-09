// SPDX-License-Identifier: MPL-2.0

//! The idle gate: the MCU's clock stopped from the firmware's idle store until an interrupt (known-limitations row
//! `ngfxe-node-tiku::idle-gate`).
//!
//! The stop is a store to BRAIN's `CCR.CLEAR` naming bit 23 (`ngfxe_ip_wd2::brain::CCR_MCU_STOP`, where the reasoning
//! is). The core takes it at the end of the storing instruction: the store leaves the lines stale, so the core yields,
//! and the node's run puts it in its wait (`Arm::wait_for_interrupt`) before it runs on.
//!
//! The wake is an interrupt either controller would deliver: ICV's or FICV's line up, whatever the CPSR masks. That is
//! how the core's wait ends (`Arm::deliver`), and how the UPP's MCU clock restarts, on an interrupt CTSI would deliver
//! \[D: the idle routine unmasks CTSI's two cascades in the controllers before its stop and unmasks the core only after
//! it, so only an interrupt the controllers deliver while the core masks them can end the stop\]. An interrupt already
//! up at the stop ends it at once. The wake does not set `CCR` bit 23 again; the routine's next store does.
//!
//! While the core waits, agent 0's gate holds [`GateReasons::CLOCK_CONTROL`], which the machine reads for the plain
//! batch and the sleeping loop (`StepNode::step_agent_runs`); both follow the core's wait, which its section saves. A
//! waiting core's runs are gated runs: each takes its count to the step's end and runs nothing.
//!
//! The sleep skip (item 21) jumps from a step's end while the core waits, no line is up, nothing was touched since
//! the device phase, and no per-instruction observer or fold point is armed; the machine adds that both DSPs are
//! gated. The quiet window bounds the jump ([`ngfxe_emu_core::Node::next_due`]): every interrupt that can end the
//! wait, and every DSP release, comes from a device phase. The jump leaves the core's count where the skipped gated
//! runs would ([`TikuNode::idle_jump`]).

use ngfxe_emu_core::{GateReasons, Time};

use crate::fabric::ticks;
use crate::node::TikuNode;

impl TikuNode {
    /// After an MCU access, with the lines stale: a store that stopped the MCU's clock puts the core in its wait.
    #[inline]
    pub(crate) fn take_idle_stop(&mut self) {
        if self.fab.d.brain.take_mcu_stop() {
            self.cpu.wait_for_interrupt();
        }
    }

    /// Agent 0's gate: clock control held while the core waits. Written only when it changes.
    #[inline]
    pub(crate) fn gate_mcu(&mut self) {
        let hold = self.cpu.waiting();
        let g = &mut self.agents[0].domain.gate;
        if g.holds(GateReasons::CLOCK_CONTROL) != hold {
            if hold {
                g.hold(GateReasons::CLOCK_CONTROL);
            } else {
                g.release(GateReasons::CLOCK_CONTROL);
            }
        }
    }

    /// Whether the sleep skip may jump from here: the core waits, its lines are current and down, nothing was touched
    /// since the device phase, no stop is pending, and no per-instruction observer or fold point is armed.
    pub(crate) fn idle_may_sleep(&self) -> bool {
        let f = &self.fab;
        self.cpu.waiting()
            && !f.lines_stale
            && self.cpu.irq_lines().0 == 0
            && !f.cx.fx.touched()
            && f.stop.is_none()
            && !f.run.per_insn
            && !f.run.guard.armed()
    }

    /// The sleep skip's jump, after the count and time moved: the core's count to the edges by the node's time, as the
    /// skipped steps' gated runs leave it, then the agents.
    pub(crate) fn idle_jump(&mut self) {
        self.cpu.wait_to(Time(ticks(self.fab.cx.now)));
        self.refresh_agents();
    }
}
