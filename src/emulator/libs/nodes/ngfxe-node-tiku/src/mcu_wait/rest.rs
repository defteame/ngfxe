// SPDX-License-Identifier: MPL-2.0

//! The MCU virtual beside an awake DSP (rule 6 in `crate::mcu_wait`): the DSP batch's rest (`crate::dsp_batch`) with
//! the MCU in a held waiting loop instead of its wait.

use ngfxe_emu_core::Time;

use super::record::{key_of, lines_leave, regime_of};
use super::*;
use crate::fabric::ticks;
use crate::node::TikuNode;

impl McuWait {
    /// Whether a loop is held that the MCU may stand virtual in beside an awake DSP: one that puts no byte back and
    /// polls no device.
    #[inline]
    pub(crate) fn holds(&self) -> bool {
        self.held.as_ref().is_some_and(Loop::keeps_to_itself)
    }
}

impl Loop {
    /// Whether nothing of the loop's shows outside the core.
    fn keeps_to_itself(&self) -> bool {
        self.trans.is_empty() && self.polls.is_empty()
    }
}

impl TikuNode {
    /// At a step's top with a DSP awake: whether the MCU goes virtual here. It must stand at a boundary of the held loop
    /// (its registers, CPSR and SPSR as recorded there), the loop's world as recorded, and no interrupt up that the loop
    /// leaves unmasked.
    pub(crate) fn wait_enter(&mut self) -> bool {
        let rows = self.fab.levers.mcu_wait;
        if rows == 0 || self.mcu_wait.virt.is_some() || !self.mcu_wait.holds() {
            return false;
        }
        let Some(l) = self.mcu_wait.held.as_ref() else {
            return false;
        };
        let c = self.cpu.regs();
        let Some(r) = l
            .phases
            .iter()
            .position(|p| p.mark.r == c.r && p.mark.cpsr == c.cpsr && p.mark.spsr == c.spsr)
        else {
            return false;
        };
        if !self.wait_world_ok() || !self.wait_lines_ok() {
            return false;
        }
        let ph = &l.phases[r];
        let mut base = self.cpu.mark();
        base.steps = base.steps.wrapping_sub(r as u64);
        base.since = base.since.wrapping_sub(ph.at);
        base.fold = base.fold.wrapping_sub(l.fold_at(r));
        let w = &mut *self.mcu_wait;
        w.virt = Some((base, r));
        w.stats.entered += 1;
        true
    }

    /// Whether the lines the core would have at this step's top leave the held loop alone; where they are stale, worked
    /// out on copies of the controllers, which stay as they are.
    pub(crate) fn wait_lines_ok(&self) -> bool {
        if self.fab.levers.mcu_wait & Row::Lines.bit() == 0 {
            return true;
        }
        let Some(l) = self.mcu_wait.held.as_ref() else {
            return false;
        };
        let lines = if self.fab.lines_stale {
            self.fab.lines_peek()
        } else {
            self.cpu.irq_lines()
        };
        lines_leave(lines, l.masks)
    }

    /// Whether the held loop's world is as recorded (by the rows on): its regime and its cells.
    pub(crate) fn wait_world_ok(&self) -> bool {
        let rows = self.fab.levers.mcu_wait;
        let Some(l) = self.mcu_wait.held.as_ref() else {
            return false;
        };
        let f = &*self.fab;
        (rows & Row::Regime.bit() == 0 || l.regime == Some(regime_of(&self.cpu, f)))
            && (rows & Row::Cells.bit() == 0 || l.cells.iter().all(|x| x.same(f)))
    }

    /// After a step's end with the MCU virtual: whether its loop's world is still as recorded; counted as a wake if not.
    pub(crate) fn wait_world_holds(&mut self) -> bool {
        let ok = self.wait_world_ok();
        self.mcu_wait.stats.woken += u64::from(!ok);
        ok
    }

    /// Sets a virtual MCU where the steps passed leave it: at the first boundary of its loop at or past the clock's count
    /// by this step's top, the eighths that end by it (with the row `edge` off, before it). The MCU runs again.
    pub(crate) fn wait_set(&mut self) {
        let Some((base, from)) = self.mcu_wait.virt.take() else {
            return;
        };
        let rows = self.fab.levers.mcu_wait;
        let w = &mut *self.mcu_wait;
        let Some(l) = w.held.as_ref() else {
            return;
        };
        let t = ticks(self.fab.cx.now);
        let t = if rows & Row::Edge.bit() != 0 {
            t
        } else {
            t.saturating_sub(1)
        };
        let last = self.cpu.count_by(Time(t));
        let (q, r) = l.boundary(base.since, last);
        let n = l.set_to(&mut self.cpu, &mut self.fab, &base, from, q, r);
        w.stats.virtual_insns += n.wrapping_sub(from as u64);
    }

    /// Stop the lead at the head of a held loop so the DSP batch can take over with the MCU virtual. A register
    /// changed since the recording can leave the same head unusable on every pass. With `mcu-lead.wait-check`
    /// the MCU then runs on under the lead's usual checks. Only [`Self::wait_enter`] can make the MCU virtual,
    /// with the full checks at the top of a step.
    #[must_use]
    pub(crate) fn wait_lead_stop(&self) -> bool {
        self.mcu_wait_on()
            && self.mcu_wait.held.as_ref().is_some_and(|l| {
                l.keeps_to_itself()
                    && l.head == key_of(&self.cpu)
                    && (!self.fab.levers.lead_wait_check || l.head_registers_match(&self.cpu))
            })
    }
}
