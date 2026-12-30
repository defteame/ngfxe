// SPDX-License-Identifier: MPL-2.0

//! The node's side of the waiting loop (`crate::mcu_wait`).

use super::*;

/// What a virtual step left the batch to do.
pub(crate) enum Virt {
    /// The batch goes on (the MCU still virtual).
    Continue,
    /// The MCU runs again from the next step's top.
    Woken,
    /// The batch ends after the step, with its tail when `true`; the MCU is set at the batch's end.
    End(bool),
}

impl UppNode {
    /// Turns LLE mode's waiting-loop skip (`crate::mcu_wait`) on (the default) or off; off, the interleaved batch
    /// interprets every iteration. A run-time switch, not state.
    pub fn set_mcu_wait(&mut self, on: bool) {
        self.mcu_wait_on = on;
        self.mcu_wait_end();
    }

    /// Takes counting loops in closed form (the default) or interprets them; a run-time switch under
    /// [`UppNode::set_mcu_wait`], not state.
    pub fn set_mcu_count(&mut self, on: bool) {
        self.mcu_wait_end();
        self.mcu_wait.count_off = !on;
    }

    /// The waiting-loop skip's counts since the node was built (not state).
    #[must_use]
    pub fn mcu_wait_stats(&self) -> McuWaitStats {
        self.mcu_wait.stats
    }

    /// At a batch's end with the MCU virtual: sets the MCU where its virtual steps leave it and parks the record for
    /// [`UppNode::mcu_wait_resume`], so a general step between batches (the network pump's every 4,096 steps) costs no
    /// new recording. Any other end: [`UppNode::mcu_wait_end`].
    pub(crate) fn mcu_wait_park(&mut self) {
        if !self.mcu_wait.parkable() {
            self.mcu_wait_end();
            return;
        }
        let Some(n) = self.mcu_wait.virt else { return };
        let f = &mut *self.fab;
        self.mcu_wait.set_to(&mut self.cpu, f, n);
        self.cpu.set_steps(f.cx.steps);
        let w = &mut self.mcu_wait;
        w.virt = None;
        w.parked = Some(n);
        w.parked_moved = false;
        w.stats.parked += 1;
        w.head = None;
        f.watch.restart(false);
    }

    /// At a batch's start: makes a parked loop virtual again `m` steps from its confirming visit, when
    /// [`McuWait::resumable`] holds and nothing waits at the step's end (as in [`UppNode::mcu_wait_enter`]); else drops
    /// the record. The steps since the park ran on the bus and are counted already. `true` when the MCU is virtual.
    pub(crate) fn mcu_wait_resume(&mut self, events: &[u16]) -> bool {
        let Some(n) = self.mcu_wait.parked else {
            return false;
        };
        let f = &mut *self.fab;
        let m = f.cx.steps.wrapping_sub(self.mcu_wait.at_steps);
        let calm = f.nothing_waits();
        // not while the MCU translator's lockstep waits on a check or the recognition is blind
        let ok = calm
            && m >= n
            && !self.xlat_pending()
            && !self.mcu_wait.blind
            && self.mcu_wait.resumable(&self.cpu, &mut self.fab, m)
            && !events.iter().any(|&e| StepNode::event_now(&*self, e));
        let w = &mut self.mcu_wait;
        if !ok {
            w.stats.dropped += 1;
            let f = &mut *self.fab;
            w.reset(f);
            return false;
        }
        let f = &mut *self.fab;
        let (p, d) = (w.phases.len() as u64, w.dlog.len() as u64);
        w.polled = (m / p) * d + w.phases[(m % p) as usize].dlog as u64;
        w.counted = m;
        w.parked = None;
        w.virt = Some(m);
        w.seen = false;
        w.head = None;
        w.stats.resumed += 1;
        f.watch.on = false;
        true
    }

    /// At a batch's end: wakes the MCU and forgets the recognition.
    pub(crate) fn mcu_wait_end(&mut self) {
        self.mcu_wake();
        let f = &mut *self.fab;
        self.mcu_wait.reset(f);
    }

    /// Sets a virtual MCU where its virtual steps leave it.
    fn mcu_wake(&mut self) {
        if let Some(n) = self.mcu_wait.virt {
            let f = &mut *self.fab;
            self.mcu_wait.materialise(&mut self.cpu, f, n);
            self.cpu.set_steps(f.cx.steps);
        }
    }

    /// At the head of a confirmed waiting loop: makes the MCU virtual when nothing waits at the step's end (nothing
    /// touched, printed, traced, latched or deferred, no watch hit; each interrupt line low or masked; no event point
    /// holding) and the cycles leave room. A busy die ([`McuWait::world_ok`]) and owed code do not refuse it: the DSP's
    /// is handed at its next run's start, and the ARM's fetch reads the backing each time.
    pub(crate) fn mcu_wait_enter(&mut self, events: &[u16]) -> bool {
        let f = &mut *self.fab;
        let calm = f.nothing_waits();
        let lines = calm && self.mcu_wait.lines_ok(f);
        let room = self.mcu_wait.room != 0;
        let event = lines && room && events.iter().any(|&e| StepNode::event_now(&*self, e));
        if !lines || !room || event {
            let why = if !calm {
                0
            } else if !lines {
                1
            } else if !room {
                2
            } else {
                3
            };
            self.mcu_wait.stats.refused[why] += 1;
            let f = &mut *self.fab;
            self.mcu_wait.drop_record(f);
            return false;
        }
        self.mcu_wait.virt = Some(0);
        self.mcu_wait.seen = false;
        self.mcu_wait.stats.entered += 1;
        true
    }

    /// A virtual step (rule 4 in `crate::mcu_wait`) within the batch's bound `until_step`: with the DSP gated, every
    /// step up to the next device phase at once; else the DSP runs ahead. Its last step ends as in the interleaved
    /// batch. `n` counts the steps, `halt` takes the DSP's stop; `wd0` is the watchdog's starvations at the batch's
    /// start.
    pub(crate) fn mcu_virtual_step(
        &mut self,
        until_step: u64,
        wd0: u64,
        n: &mut u64,
        halt: &mut Option<(AgentId, RunExit)>,
    ) -> Virt {
        let Some(v) = self.mcu_wait.virt else {
            return Virt::Woken;
        };
        let room = self.mcu_wait.room.saturating_sub(v);
        if room == 0 {
            self.mcu_wake();
            return Virt::Woken;
        }
        let gated = !self
            .lle
            .as_deref()
            .is_some_and(|a| a.agent.gate().is_open() && a.park.is_none());
        if gated {
            let f = &mut *self.fab;
            // skip the steps with nothing at their ends
            let k = until_step
                .saturating_sub(f.cx.steps)
                .min(f.st.quiet_until.saturating_sub(f.cx.now.saturating_add(1)))
                .min(room);
            if k != 0 {
                f.cx.steps = f.cx.steps.wrapping_add(k);
                f.cx.now = f.cx.now.wrapping_add(k);
                self.mcu_wait.virt = Some(v + k);
                self.mcu_wait.stats.jumps += 1;
                *n += k;
                return Virt::Continue;
            }
            // a device phase at this step's end: the MCU's items 6–16 only move the count (the I bit unmoved, the lines
            // low or masked), and agent 1's item 16b does nothing (gated)
            f.cx.steps = f.cx.steps.wrapping_add(1);
            self.mcu_wait.virt = Some(v + 1);
        } else {
            // the DSP running: the count, then agent 1 runs ahead as in the DSP-only batch
            let s1 = {
                let f = &mut *self.fab;
                f.cx.steps = f.cx.steps.wrapping_add(1);
                f.cx.steps
            };
            let b = self.step_boundary();
            // the steps the run may cross: as in `UppNode::ahead_horizon` (none with run-ahead off), within the MCU's
            // room
            let steady = self.die_steady();
            let f = &*self.fab;
            let j = if self.run_ahead {
                until_step
                    .saturating_sub(s1)
                    .min(f.st.quiet_until.saturating_sub(f.cx.now.saturating_add(1)))
                    .min(room - 1)
                    .min(steady)
            } else {
                0
            };
            let h = Time(b.0.saturating_add(ticks(j)));
            let crossed = self.run_lle_ahead(b, h, crate::census::RunWhy::McuWait, halt);
            *n += crossed;
            self.mcu_wait.virt = Some(v + crossed + 1);
            self.mcu_wait.seen = false;
            self.mcu_wait.stats.joint += 1;
        }
        // the step's end as in `crate::plain`; the MCU's pc is in its loop, in the boot ROM only
        // where it counts its time after a reset (`Fab::rom_due`)
        let f = &mut *self.fab;
        f.cx.now = f.cx.now.wrapping_add(1);
        let moved = f.cx.fx.touched() || f.cx.now >= f.st.quiet_until;
        let (mut kept, mut by) = (true, Moved::Any);
        if moved {
            self.mcu_wait.show(f);
            by = f.device_phase(false);
            kept = self.mcu_wait.unshow(f);
        }
        *n += 1;
        if f.tail_due(moved, wd0, true) {
            return Virt::End(true);
        }
        if f.cx.fx.has_diags() || !f.d.lines.is_empty() {
            return Virt::End(false);
        }
        if moved {
            self.refresh_after(by);
        }
        if halt.is_some() {
            return Virt::End(false);
        }
        // a device phase may have moved the loop's world, unless it moved nothing the look at it reads
        if moved && !(kept && self.mcu_wait.untouched_by(by)) {
            if !(kept && self.mcu_wait.world_ok(&self.cpu, &mut self.fab)) {
                self.mcu_wait.stats.woken += 1;
                self.mcu_wake();
                return Virt::Woken;
            }
            self.mcu_wait.seen = gated;
        }
        Virt::Continue
    }
}
