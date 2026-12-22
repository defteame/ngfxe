// SPDX-License-Identifier: MPL-2.0

//! The idle gate: the MCU's clock stopped from the cellular software's sleeps until an interrupt (known-limitations row
//! `ngfxe-node-wd2::idle-gate`).
//!
//! The stop is a store to the system controller's `CCR.CLEAR` naming bit 25 (`ngfxe_ip_wd2::sysctl::CCR_MCU_STOP`, where
//! the reasoning is). The core yields after the storing instruction and the node puts it in its wait
//! (`Arm::wait_for_interrupt`) before it runs on, as on TIKU's node.
//!
//! The wake is an interrupt either controller would deliver: ICV's or FICV's line up, whatever the CPSR masks \[D: the
//! kernel masks both in the core before it calls the sleep and unmasks them after it, and the deep sleep itself looks for
//! a request at the controllers' six `SOURCE` words before its store\]. An interrupt already up ends the stop at once.
//! So the timer the software set, a key, the power chip, the DSP's mailbox and the CTSI's sleep clock all end it, each
//! through its source at the controllers.
//!
//! What else the deep sleep switches off is not modelled: its `CCR` bits 20 and 29 and its `SCR` bits are latches, and
//! the clocks' stop and restart take no time \[S\].
//!
//! While the core waits, agent 0's gate holds [`GateReasons::CLOCK_CONTROL`], which the machine reads for the sleeping
//! loop (`StepNode::step_agent_runs`); it follows the core's wait, which the core's section saves. A waiting core's runs
//! are gated runs: each takes its count to the step's end and runs nothing.
//!
//! The sleep skip jumps from a step's end while the core waits, no line is up, nothing was touched since the device phase
//! and no stop is pending; the machine adds that the DSP is gated. The quiet window bounds the jump
//! ([`ngfxe_emu_core::Node::next_due`]): every interrupt that can end the wait comes from a device phase.

use ngfxe_emu_core::{GateReasons, Time};

use crate::fabric::ticks;
use crate::node::Wd2Node;

impl Wd2Node {
    /// After an instruction the core yielded at: a store that stopped the MCU's clock puts the core in its wait.
    #[inline]
    pub(crate) fn take_idle_stop(&mut self) {
        if self.fab.d.sysctl.take_mcu_stop() {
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

    /// Whether the sleep skip may jump from here: the core waits, its lines are down, nothing was touched since the
    /// device phase that set them, and no stop is pending.
    pub(crate) fn idle_may_sleep(&self) -> bool {
        let f = &self.fab;
        self.cpu.waiting() && self.cpu.irq_lines().0 == 0 && !f.cx.fx.touched() && f.stop.is_none()
    }

    /// The sleep skip's jump, after the count and time moved: the core's count to the edges by the node's time, as the
    /// skipped steps' gated runs leave it, then the agents.
    pub(crate) fn idle_jump(&mut self) {
        self.cpu.wait_to(Time(ticks(self.fab.cx.now)));
        self.refresh_agents();
    }
}
