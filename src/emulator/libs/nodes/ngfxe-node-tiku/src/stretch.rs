// SPDX-License-Identifier: MPL-2.0

//! The MCU's stretch: in the plain batch ([`crate::plain`]), the MCU's instructions of many steps in one run of the core,
//! the steps then counted together.
//!
//! A step of the batch is the MCU's run to the step's end and a device phase, which returns at its first test inside the
//! quiet window while nothing was touched. While the MCU reaches no device nothing is touched, the interrupt lines and
//! the DSPs' inputs stand, and the steps' ends have nothing to do: the stretch counts them after it, up to the step the
//! next instruction starts in (an instruction runs in the step its first eighth of a cycle ends in, and may end steps
//! later). The last step of the window is the batch's own.
//!
//! The first access that is not the view's plain memory ends the stretch after its instruction. The core tells the bus
//! that instruction's time before it ([`ngfxe_cpu_arm::ArmBus::instruction_ends`]), so the node's clock is the step's
//! when a device reads it, and the batch runs the rest of that step as any.
//!
//! With the MCU's translator on ([`crate::mcu_xlat`]) its blocks run the instructions they can. With the waiting loops'
//! rule on ([`crate::mcu_wait`]) a waiting loop's passes and a delay loop's turns are passed over to the stretch's end.
//!
//! No stretch while a step's end may have something to do or an instrument looks at a step: stale lines, a device
//! touched, a trace, a fold point, a breakpoint, the MCU waiting. The switch [`crate::levers::MCU_STRETCH`]; not state.

use ngfxe_cpu_arm::arch::stretch::Stretch;
use ngfxe_emu_core::Time;

use crate::fabric::{Fab, TPS, ticks};
use crate::node::TikuNode;

impl Fab {
    /// The core's instruction in a stretch ends at `end`: the node's clock goes to its step.
    #[cold]
    pub(crate) fn step_of(&mut self, end: Time) {
        let now = end.0.saturating_sub(1) / TPS;
        let k = now.saturating_sub(self.cx.now);
        self.cx.steps = self.cx.steps.wrapping_add(k);
        self.cx.now = self.cx.now.wrapping_add(k);
    }

    /// Whether the MCU may run past its step's end from here: nothing waits at a step's end and no instrument looks at
    /// one.
    fn may_stretch(&self) -> bool {
        !self.lines_stale
            && self.stop.is_none()
            && !self.cx.fx.touched()
            && !self.cx.fx.tracing()
            && self.dr4t.is_none()
            && !self.run.per_insn
            && !self.run.guard.armed()
    }
}

impl TikuNode {
    /// The MCU's steps from here as one stretch, below `until_step` and the quiet window's end; the steps counted.
    pub(crate) fn mcu_stretch(&mut self, until_step: u64) -> u64 {
        let f = &*self.fab;
        if !f.levers.mcu_stretch || !f.may_stretch() || self.cpu.waiting() || self.cpu.has_breakpoints() {
            return 0;
        }
        let (steps, now) = (f.cx.steps, f.cx.now);
        let k = until_step.saturating_sub(steps).min(f.quiet_until.saturating_sub(now));
        if k < 2 {
            return 0;
        }
        let end = now.saturating_add(k);
        let last = self.cpu.count_by(Time(ticks(end)));
        self.fab.long = true;
        let how = self.mcu_code(last);
        self.fab.long = false;
        match how {
            // the step the next instruction starts in, the last one left to the batch
            Stretch::Count | Stretch::Head => {
                let next = self.cpu.end_of(self.cpu.count().saturating_add(1));
                self.fab.step_of(next.min(Time(ticks(end))));
            }
            // the step the instruction that waits ends in, where a step's run first finds the core waiting
            Stretch::Waits => {
                let at = self.cpu.end_of(self.cpu.count());
                self.fab.step_of(at);
            }
            // the bus took the clock to the instruction's step
            Stretch::Yield => {}
        }
        self.fab.note_code();
        self.fab.cx.steps.wrapping_sub(steps)
    }
}
