// SPDX-License-Identifier: MPL-2.0

//! The step (`docs/architecture/machine.md#the-step`): the machine's run loop over the node that carries the step
//! clock, item by item.
//!
//! Items 1–3 are the caller's, at the stops [`Machine::run`] returns. Items 6–16 and 18 are the node's
//! ([`Node::run_agent`], [`Node::device_phase`]), item 17's cadences the runner's ([`Runner::fire`]). The machine does
//! the rest through [`StepNode`]: the off branch (4), the plain batch (5), when each cadence falls due and the
//! quiet-window rule (17), the horizon (19), the tail's order (20) and the sleep skip (21).
//!
//! [`Node::run_agent`]: ngfxe_emu_core::Node::run_agent
//! [`Node::device_phase`]: ngfxe_emu_core::Node::device_phase
//!
//! Three variants share this loop: the *general* step (items 6–21, one step), the *plain* batch (item 5, many steps
//! inside the node) and the *sleeping* skip (item 21, a jump to the step before the first at which anything can
//! happen). All three stop exactly at the horizon ([`crate::horizon`]); [`Machine::set_general_only`] turns the fast
//! ones off.
//!
//! **Item 16b**: after items 6–16 and before item 17, every other running agent of the step node runs, in index order,
//! to the step's boundary `b` (every instruction that starts before `b`). Its device accesses carry the step's time
//! (off by at most one step). The sleeping loop's gated steps run it too, or a DSP would freeze while the MCU sleeps.
//! With every other agent gated, item 16b is one test and the step is the HLE machine's, byte for byte. Hence the
//! plain batch runs only while every other agent is gated, unless the node interleaves
//! ([`StepNode::plain_interleaves`]); the sleep skip jumps only when every agent is gated; and a stop inside item 16b
//! freezes that agent, lets the step finish and stops the run at the next step's top ([`RunStop::AgentHalted`]).
//!
//! **The DSP-only batch**: the sleeping loop's gated steps with other agents running and nothing at their tops run many
//! in one node call ([`StepNode::run_plain`] for the first running agent), up to item 19's horizon; a step the node
//! declines runs alone. Its bookkeeping is the plain batch's; [`crate::audit`] covers its audit.
//!
//! **A joined machine** ([`crate::joined`]): at every top the step node's sends leave, and where its window ends the
//! other nodes run; the batches, the sleep skip and the sleeping loop stop at the window too. Every cadence brings the
//! other nodes to the step node's time first, and so does every stop of the run.

use ngfxe_emu_core::{AgentId, Jump, NodeClock, PowerMode, PowerWake, RunExit, StepNode, Time};

use crate::config::{Audit, FBUS_SCRIPT_MASK, NETWORK_MASK, SCN_POLL};
use crate::horizon::{Entries, PointId};
use crate::machine::{Machine, RunStop, Top};
use crate::runner::{Cadence, Fire, Flow, MachineEvent, OffThen, Runner};

/// The step agent: agent 0 of node 0.
const STEP_AGENT: AgentId = AgentId(0);

/// How item 20 left the step.
enum Tail {
    /// Go on to item 21.
    On,
    /// `continue`: the next iteration (a power-off or a software reset), item 21 skipped.
    Next,
    /// The run ends.
    Stop(RunStop),
}

impl<N: StepNode> Machine<N> {
    /// The step node (node 0): its clock is the step clock and its power the phone's.
    #[must_use]
    pub fn step_node(&self) -> &N {
        &self.nodes[0]
    }

    /// The step node, mutably, between runs.
    pub fn step_node_mut(&mut self) -> &mut N {
        &mut self.nodes[0]
    }

    /// The step node's count and time.
    #[must_use]
    pub fn clock(&self) -> NodeClock {
        self.nodes[0].clock()
    }

    /// The step count.
    #[must_use]
    pub fn steps(&self) -> u64 {
        self.nodes[0].clock().steps
    }

    /// Whether the phone has power.
    #[must_use]
    pub fn powered(&self) -> bool {
        self.nodes[0].powered()
    }

    /// Master ticks a step: at least 1; 1 without a step clock.
    pub(crate) fn tps(&self) -> u64 {
        self.step.map_or(1, |s| s.ticks_per_step.max(1))
    }

    /// The step clock's tick: the step node's time over its master ticks a step.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.nodes[0].clock().now.0 / self.tps()
    }

    /// Runs until the top of step `until` (batches and skips stop exactly there), a stop at a step's top (items 2, 3)
    /// or the run's end. Returns only at a step's top, where [`Machine::save`] equals a `--snapshot-at` point, except
    /// [`RunStop::Ended`]. With a run end set ([`Machine::set_run_end`]), the off jump and the sleep skip may pass
    /// `until`, never the end. In a joined machine every other node is at the step node's time at each stop but
    /// [`RunStop::NodeHalted`] ([`crate::joined`]).
    pub fn run<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> RunStop {
        if self.broken.is_some() {
            return RunStop::Broken;
        }
        if self.step.is_none() {
            return RunStop::WrongRun;
        }
        if let Some(s) = &self.finished {
            return s.clone();
        }
        self.resync_inputs();
        // a joined machine hands off at the first top: anything may have changed between runs
        if self.joined.is_some() {
            self.window = 0;
        }
        loop {
            let s = self.nodes[0].clock().steps;
            // a joined machine: the step node's sends leave at this top, and where its window ends the others run
            if self.joined.is_some()
                && let Some(stop) = self.joined_top(runner, until)
            {
                return self.finish(runner, stop);
            }
            // a stop another agent raised inside item 16b stops the run at this top
            if let Some((agent, exit)) = self.halt.take() {
                return self.at_stop(runner, RunStop::AgentHalted { agent, exit });
            }
            if s >= until {
                return self.at_stop(runner, RunStop::Reached);
            }
            // --- items 1-3: the top of the step; item 1 is the caller's, at this stop ------------------------------
            if self.top.steps != s {
                self.top = Top { steps: s, phase: 0 };
            }
            if self.top.phase == 0 {
                self.top.phase = 1;
                if let Some(p) = self.due_point(s) {
                    self.points[p].done = true; // one per boundary
                    return self.at_stop(runner, RunStop::Point(PointId(p as u16)));
                }
            }
            if self.top.phase == 1 {
                self.top.phase = 2;
                if self.rewind_due.is_some_and(|d| s >= d) {
                    return self.at_stop(runner, RunStop::Rewind);
                }
            }
            // --- item 4: off, or inside the power-up sequence --------------------------------------------------------
            if !self.nodes[0].powered() {
                if let Some(stop) = self.off_iteration(runner, until) {
                    return self.finish(runner, stop);
                }
                continue;
            }
            // --- item 5: the plain batch, while every other agent is gated or the node interleaves --------------
            if !self.general_only
                && s < self.plain_until
                && self.step_agent_runs()
                && (!self.other_agent_runs() || self.nodes[0].plain_interleaves())
            {
                match self.plain(runner, until, STEP_AGENT) {
                    Batch::None => {}
                    Batch::Ran { tail: false } => continue,
                    Batch::Ran { tail: true } => {
                        // item 20 for the batch's last step, then item 21
                        if let Some(stop) = self.tail_then_sleep(runner, until) {
                            return self.finish(runner, stop);
                        }
                        continue;
                    }
                    Batch::Stop(stop) => return self.finish(runner, stop),
                }
            }
            // --- items 6-21: the general step --------------------------------------------------------------------
            if let Some(stop) = self.general(runner, until) {
                return self.finish(runner, stop);
            }
        }
    }

    fn finish<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, stop: RunStop) -> RunStop {
        if matches!(
            stop,
            RunStop::PoweredOff | RunStop::Ended | RunStop::ModelStop | RunStop::Audit(_)
        ) {
            self.finished = Some(stop.clone());
        }
        self.at_stop(runner, stop)
    }

    /// A stop of the run. In a joined machine every other node is brought to the step node's time first, but at a
    /// node's halt, which leaves the node where it stopped.
    fn at_stop<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, stop: RunStop) -> RunStop {
        if self.joined.is_some() && !matches!(stop, RunStop::NodeHalted { .. }) {
            self.sync_beside(runner);
        }
        stop
    }

    /// What a load or a new ring leaves to re-derive.
    fn resync_inputs(&mut self) {
        if !self.resync {
            return;
        }
        self.resync = false;
        let s = self.nodes[0].clock().steps;
        if self.reloaded {
            self.reloaded = false;
            self.inputs.rewind(self.rs.keys_through);
            for p in self.points.iter_mut().filter(|p| p.event.is_none() && p.at <= s) {
                p.done = true;
            }
        }
        self.wd_seen = self.nodes[0].watchdog_starvations();
    }

    fn step_agent_runs(&self) -> bool {
        self.nodes[0].step_agent_runs()
    }

    /// Whether another agent of the step node runs (its gate open).
    #[inline]
    pub(crate) fn other_agent_runs(&self) -> bool {
        self.nodes[0]
            .agents()
            .iter()
            .any(|a| a.id != STEP_AGENT && a.gate().is_open())
    }

    /// The first other running agent: it names a DSP-only batch, which covers every running agent.
    fn other_running(&self) -> Option<AgentId> {
        self.nodes[0]
            .agents()
            .iter()
            .find(|a| a.id != STEP_AGENT && a.gate().is_open())
            .map(|a| a.id)
    }

    /// Item 16b to the boundary `b`. The first stop is latched for the next step's top. With one agent, it is one test.
    #[inline]
    fn item_16b(&mut self, b: Time) {
        if self.nodes[0].agents().len() > 1 {
            let (runs, stop) = self.run_others(b);
            self.stats.item16b += runs;
            if self.halt.is_none() {
                self.halt = stop;
            }
        }
    }

    /// Runs every other running agent of the step node to `b` (item 16b; also the audit's long ways). Returns how many
    /// ran and the first stop. A [`RunExit::Yield`] counts as the limit: nothing of the machine's may run mid-step, so
    /// the agent goes on in the next step's item 16b.
    #[inline(never)]
    pub(crate) fn run_others(&mut self, b: Time) -> (u64, Option<(AgentId, RunExit)>) {
        let mut runs = 0;
        let mut stop = None;
        let mut i = 0;
        // indexed, not iterated: an agent's run may open or close a later agent's gate
        while let Some(a) = self.nodes[0].agents().get(i).copied() {
            i += 1;
            if a.id == STEP_AGENT || !a.gate().is_open() {
                continue;
            }
            runs += 1;
            match self.nodes[0].run_agent(a.id, b) {
                RunExit::Limit | RunExit::Yield | RunExit::Gated => {}
                exit => {
                    if stop.is_none() {
                        stop = Some((a.id, exit));
                    }
                }
            }
        }
        (runs, stop)
    }

    /// Item 2's first point that holds now, in the order given.
    fn due_point(&self, s: u64) -> Option<usize> {
        let n = &self.nodes[0];
        self.points
            .iter()
            .position(|p| !p.done && s >= p.at && p.event.is_none_or(|e| n.event_now(e)))
    }

    pub(crate) fn entries(&self, fold: Option<u64>) -> Entries<'_> {
        Entries {
            rs: &self.rs,
            cad: &self.cad,
            key_at: self.inputs.next_at(),
            points: &self.points,
            rewind_due: self.rewind_due,
            fold,
        }
    }

    /// Calls the runner for `cadence` with the machine's nodes, then hands on what the step node printed meanwhile.
    fn fire<R: Runner<N> + ?Sized>(
        &mut self,
        runner: &mut R,
        cadence: Cadence,
        due: core::ops::Range<usize>,
        off: bool,
    ) -> Flow {
        // what the node printed before this cadence reaches the runner first
        self.drain_diags(0, runner);
        // a joined machine: the runner sees every node at the step node's time
        if self.joined.is_some() {
            self.sync_beside(runner);
        }
        let tick = self.tick();
        let c = self.nodes[0].clock();
        let Machine {
            nodes, inputs: q, rs, ..
        } = self;
        let mut f = Fire {
            cadence,
            steps: c.steps,
            now: c.now,
            tick,
            off,
            inputs: q.events(due),
            shot_gen: &mut rs.shot_gen,
        };
        let flow = runner.fire(nodes, &mut f);
        self.drain_diags(0, runner);
        if self.joined.is_some() {
            self.after_fire(runner);
        }
        flow
    }

    // --- item 4 -----------------------------------------------------------------------------------------------------

    /// The next wake as a step count and its name: the power-up sequence's end, the RTC alarm, or the first scripted
    /// press that can switch the phone on.
    fn next_wake(&self) -> Option<(u64, &'static str)> {
        let n = &self.nodes[0];
        let c = n.clock();
        let tps = self.tps();
        let steps_to = |t: Time| c.steps.saturating_add(t.0.saturating_sub(c.now.0).div_ceil(tps));
        match n.power_wake() {
            PowerWake::Sequence(t) => Some((steps_to(t), "the end of the power-up sequence")),
            w => {
                let mut at = self.inputs.first_wake();
                if let PowerWake::Alarm(t) = w {
                    let a = steps_to(t);
                    if at.is_none_or(|(k, _)| a < k) {
                        at = Some((a, "the RTC alarm"));
                    }
                }
                at
            }
        }
    }

    /// One iteration of the off branch. No fold, no scheduler event, CTSI, CBUS, DSP or network tick runs;
    /// `audio_left`, `win_left` and `link_left` do not move.
    fn off_iteration<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> Option<RunStop> {
        let s = self.nodes[0].clock().steps;
        // `run` refuses a machine without a step clock before its first step
        let Some(clock) = self.step else {
            return Some(RunStop::WrongRun);
        };
        // the next thing that can happen
        let mut next = self.next_wake().map_or(u64::MAX, |(w, _)| w);
        if let Some(at) = self.inputs.next_at()
            && at < next
        {
            next = at;
        }
        // the other nodes' run is looked at a frame at a time: it may end
        if self.cad.window || self.others_live() {
            next = next.min(s.saturating_add(clock.frame_steps()));
        }
        if runner.scenario_running() {
            next = next.min((s / SCN_POLL + 1) * SCN_POLL);
        }
        // the jump is capped by what is left of --steps, not by where a slice of it ends
        let d = (if next > s { next - s } else { 1 }).min(self.run_end_or(until) - s);
        self.nodes[0].jump(d, Jump::Off);
        self.stats.off_iterations += 1;
        self.stats.off_jumped += d;
        // a joined machine: what reached the node meanwhile reached it off
        if self.joined.is_some() {
            self.deliver_off(runner);
        }
        let s = self.nodes[0].clock().steps;
        // keys due now
        if self.inputs.next_at().is_some_and(|at| at <= s) {
            let r = self.inputs.take_due(s);
            if self.fire(runner, Cadence::Keys, r, true) == Flow::End {
                return Some(RunStop::Ended);
            }
        }
        self.rs.keys_through = s + 1;
        // the scenario's poll
        if self.cad.scenario
            && s.is_multiple_of(SCN_POLL)
            && self.fire(runner, Cadence::Scenario, 0..0, true) == Flow::End
        {
            return Some(RunStop::Ended);
        }
        // the always-on part: the RTC, then the power supervisor; power on at PURX
        let on = self.nodes[0].off_tick();
        self.drain_diags(0, runner);
        match on {
            Some(cause) => {
                runner.event(&MachineEvent::PowerOn { step: s, cause });
                self.rs.win_left = i64::try_from(clock.frame_steps()).unwrap_or(i64::MAX);
            }
            None => {
                if !self.cad.window
                    && !runner.scenario_running()
                    && self.nodes[0].power_mode() == PowerMode::Off
                    && self.next_wake().is_none()
                    && !self.others_live()
                {
                    runner.event(&MachineEvent::NothingWakes { step: s });
                    return Some(RunStop::PoweredOff);
                }
            }
        }
        // the outputs and the sound, the host links, the frame, every iteration
        if self.fire(runner, Cadence::Outputs, 0..0, true) == Flow::End {
            return Some(RunStop::Ended);
        }
        if self.cad.links && self.fire(runner, Cadence::Links, 0..0, true) == Flow::End {
            return Some(RunStop::Ended);
        }
        if self.cad.window && self.fire(runner, Cadence::Window, 0..0, true) == Flow::End {
            return Some(RunStop::Ended);
        }
        // the screenshots keep their cadence while off
        if self.cad.shots_on() {
            self.rs.shot_left = self.rs.shot_left.saturating_sub(i64::try_from(d).unwrap_or(i64::MAX));
            if self.rs.shot_left <= 0 {
                self.rs.shot_left = i64::try_from(self.cad.shot_every).unwrap_or(i64::MAX);
                if self.fire(runner, Cadence::Screenshot, 0..0, true) == Flow::End {
                    return Some(RunStop::Ended);
                }
            }
        }
        // the first step on runs every tick; the countdowns kept no step with it
        self.nodes[0].end_quiet(true);
        self.plain_until = 0;
        None
    }

    // --- item 5 -----------------------------------------------------------------------------------------------------

    /// A plain batch (`a` is [`STEP_AGENT`]) or a DSP-only batch of agent `a`, and its bookkeeping, once per batch.
    fn plain<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64, a: AgentId) -> Batch {
        let s = self.nodes[0].clock().steps;
        let mut lim = self.plain_until.min(until).min(self.window);
        // the points already reached: an event point stops the batch before its second step whose event holds; a step
        // point is due at the next top
        self.scratch.events.clear();
        for p in self.points.iter().filter(|p| !p.done && p.at <= s) {
            match p.event {
                Some(e) => self.scratch.events.push(e),
                None => lim = lim.min(s + 1),
            }
        }
        let events = core::mem::take(&mut self.scratch.events);
        let whole = match self.audit {
            Audit::Full => true,
            Audit::Sampled(s) => self.sampled_batch_whole(s),
            Audit::Off => false,
        };
        let ran = if whole {
            match self.audited_plain(lim, &events, a) {
                Ok(p) => p,
                Err(f) => {
                    self.scratch.events = events;
                    return Batch::Stop(RunStop::Audit(f));
                }
            }
        } else {
            self.nodes[0].run_plain(a, lim, &events)
        };
        self.scratch.events = events;
        // a stop the node's item 16b met in the batch's last step (the step that released another agent)
        if ran.halt.is_some() && self.halt.is_none() {
            self.halt = ran.halt;
        }
        if ran.steps != 0
            && let Some(s) = self.sampling()
            && let Err(f) = self.sampled_after_batch(s, a)
        {
            return Batch::Stop(RunStop::Audit(f));
        }
        self.drain_diags(0, runner);
        if ran.steps == 0 {
            return Batch::None;
        }
        if a == STEP_AGENT {
            self.stats.plain_batches += 1;
            self.stats.plain_steps += ran.steps;
        } else {
            self.stats.dsp_batches += 1;
            self.stats.dsp_batch_steps += ran.steps;
        }
        self.rs.keys_through = self.nodes[0].clock().steps + 1;
        self.rs.count_down(ran.steps, &self.cad);
        Batch::Ran { tail: ran.tail }
    }

    // --- items 6-21 ----------------------------------------------------------------------------------------------

    /// One general step, items 6–21.
    fn general<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> Option<RunStop> {
        let tps = self.tps();
        let c0 = self.nodes[0].clock();
        let b = Time(c0.now.0.saturating_add(tps));
        // items 6-16: the gate, the observers, the instruction, the I bit, steps + 1, the delivery. The node's lines
        // are handed on before the runner's next call and at the step's end, never later: a line takes the count when
        // it is taken (`DiagEvent::step`).
        let exit = self.nodes[0].run_agent(STEP_AGENT, b);
        if self.nodes[0].clock().steps == c0.steps {
            // the count did not move (item 12's halt before the instruction, a debugger's stop, or a node that broke
            // `run_agent`'s contract): stop rather than spin
            self.drain_diags(0, runner);
            return Some(RunStop::Halted(exit));
        }
        // item 16b: the other running agents to the step's boundary, `now` not advanced
        self.item_16b(b);
        self.stats.general_steps += 1;
        // item 17: the runner's cadences, `now` not yet advanced
        if let Some(stop) = self.runner_events(runner) {
            return Some(stop);
        }
        // item 18: now + 1, then the device phase
        if let Some(stop) = self.device_phase(runner, b) {
            return Some(stop);
        }
        // item 19: the plain horizon
        let s0 = self.nodes[0].clock().steps;
        let fold = self.nodes[0].next_general_step(s0);
        self.plain_until = self.entries(fold).horizon(s0);
        // items 20 and 21
        self.tail_then_sleep(runner, until)
    }

    /// Item 17 in a step no cadence falls in (item 19 bounds them): the key position and the countdowns move, nothing
    /// fires.
    fn runner_bookkeeping(&mut self) {
        let n1 = self.nodes[0].clock().steps;
        self.rs.keys_through = n1 + 1;
        self.rs.count_down(1, &self.cad);
    }

    /// Item 17, in the order a–h; each cadence that reaches a model ends the quiet window.
    fn runner_events<R: Runner<N> + ?Sized>(&mut self, runner: &mut R) -> Option<RunStop> {
        // the board's step clock, required (as in the off branch)
        let Some(clock) = self.step else {
            return Some(RunStop::WrongRun);
        };
        let n1 = self.nodes[0].clock().steps;
        let reload = |p: u64| i64::try_from(p).unwrap_or(i64::MAX);
        // a. keys
        if self.inputs.next_at().is_some_and(|at| n1 >= at) {
            let r = self.inputs.take_due(n1);
            let flow = self.fire(runner, Cadence::Keys, r, false);
            self.nodes[0].end_quiet(false);
            if flow == Flow::End {
                return Some(RunStop::Ended);
            }
        }
        self.rs.keys_through = n1 + 1;
        // b. the host links, every 1 ms
        if self.cad.links {
            self.rs.link_left -= 1;
            if self.rs.link_left <= 0 {
                self.rs.link_left = reload(clock.link_step());
                self.nodes[0].end_quiet(false);
                if self.fire(runner, Cadence::Links, 0..0, false) == Flow::End {
                    return Some(RunStop::Ended);
                }
            }
        }
        // c. the outputs and the sound, every 10 ms
        self.rs.audio_left -= 1;
        if self.rs.audio_left <= 0 {
            self.rs.audio_left = reload(clock.audio_step());
            let flow = self.fire(runner, Cadence::Outputs, 0..0, false);
            self.nodes[0].end_quiet(false);
            if flow == Flow::End {
                return Some(RunStop::Ended);
            }
        }
        // d. the scenario's poll
        if self.cad.scenario && n1.is_multiple_of(SCN_POLL) {
            self.nodes[0].end_quiet(false);
            if self.fire(runner, Cadence::Scenario, 0..0, false) == Flow::End {
                return Some(RunStop::Ended);
            }
        }
        // e. the interactive frame's countdown, on its 1/60 s grid: while on it stops and fires nothing (no runner
        //    takes it but the off branch's iterations), so no batch ends for it
        if self.cad.window {
            self.rs.frame_down(1);
        }
        // f. the FBUS script, every 256 steps
        if self.cad.fbus_script && n1 & FBUS_SCRIPT_MASK == 0 {
            self.nodes[0].end_quiet(false);
            if self.fire(runner, Cadence::FbusScript, 0..0, false) == Flow::End {
                return Some(RunStop::Ended);
            }
        }
        // g. the network's host script and the speed report, every 4,096 steps
        if n1 & NETWORK_MASK == 0 {
            self.nodes[0].end_quiet(false);
            if self.fire(runner, Cadence::Network, 0..0, false) == Flow::End {
                return Some(RunStop::Ended);
            }
        }
        // h. the screenshots; they do not end the quiet window
        if self.cad.shots_on() {
            self.rs.shot_left -= 1;
            if self.rs.shot_left <= 0 {
                self.rs.shot_left = reload(self.cad.shot_every);
                if self.fire(runner, Cadence::Screenshot, 0..0, false) == Flow::End {
                    return Some(RunStop::Ended);
                }
            }
        }
        None
    }

    /// Item 18: the node's time one step on, then its device phase; under audit, checked against a forced one when
    /// the node says nothing is due.
    fn device_phase<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, b: Time) -> Option<RunStop> {
        let checked = match self.audit {
            Audit::Full if self.nodes[0].next_due() > b => self.audited_device_phase(b),
            Audit::Sampled(s) => self.sampled_device_phase(s, b),
            _ => {
                self.nodes[0].device_phase(b);
                Ok(())
            }
        };
        let _ = runner;
        checked.err().map(RunStop::Audit)
    }

    fn tail_then_sleep<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> Option<RunStop> {
        match self.tail(runner, until) {
            Tail::Stop(s) => Some(s),
            Tail::Next => None,
            Tail::On => {
                // the step's end: what the node printed is taken before the count moves again
                self.drain_diags(0, runner);
                // no skip or further step before a halted agent is reported at the next top; the general-only run
                // takes no fast variant
                if self.halt.is_some() || self.general_only {
                    return None;
                }
                self.sleeping(runner, until)
            }
        }
    }

    /// Item 20, the step's tail, a–e.
    fn tail<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> Tail {
        let s = self.nodes[0].clock().steps;
        // a. a new watchdog starvation: the rewind's failure capture
        if self.rewind_due.is_some() {
            let w = self.nodes[0].watchdog_starvations();
            if w != self.wd_seen {
                self.wd_seen = w;
                runner.rewind_failure("watchdog starved", s);
            }
        }
        // b. the phone switched off
        if self.nodes[0].power_mode() != PowerMode::On {
            self.stats.power_offs += 1;
            let wake = self.next_wake();
            let note = self.nodes[0].power_off();
            self.drain_diags(0, runner);
            let then = if self.nodes[0].power_mode() == PowerMode::PowerUp {
                OffThen::PowerUpAtOnce {
                    on_cause: note.on_cause,
                }
            } else if let Some((w, what)) = wake.filter(|&(w, _)| w <= self.run_end_or(until)) {
                OffThen::Until { step: w, what }
            } else if self.cad.window {
                OffThen::Window
            } else if runner.scenario_running() {
                OffThen::Scenario
            } else if self.others_live() {
                OffThen::Others
            } else {
                OffThen::RunEnds {
                    what: wake.map(|(_, w)| w),
                }
            };
            runner.event(&MachineEvent::PowerOff {
                step: s,
                off_cause: note.off_cause,
                then,
            });
            if matches!(then, OffThen::RunEnds { .. }) {
                return Tail::Stop(RunStop::PoweredOff);
            }
            return Tail::Next;
        }
        // c. the software reset, latched by the reset path
        if let Some(note) = self.nodes[0].sw_reset() {
            self.stats.resets += 1;
            self.nodes[0].end_quiet(true);
            self.drain_diags(0, runner);
            runner.event(&MachineEvent::Reset { step: s, note });
            return Tail::Next;
        }
        // d. the boot-ROM observer; its lines are taken with the next drain, still before any runner line
        self.nodes[0].tail_observe();
        // e. a model's own stop ends the run
        if let Some(report) = self.nodes[0].take_stop() {
            self.drain_diags(0, runner);
            runner.event(&MachineEvent::ModelStop {
                step: s,
                report: &report,
            });
            runner.rewind_failure("model stop", s);
            return Tail::Stop(RunStop::ModelStop);
        }
        Tail::On
    }

    /// The sleeping variant: item 21's skip, then, while the MCU stays gated inside the horizon (and a joined machine's
    /// window), each next step without the runner work, and the next skip. Exact by construction: at such a step's top,
    /// items 1–3 find nothing (the horizon bounds every point ahead, the rewind and every fold; a reached point is
    /// checked), item 4 finds the power on (a power-off leaves at the tail), item 5 finds the clock stopped (checked),
    /// item 17 fires nothing and item 19's bound holds. Item 16b runs in each step, so while another agent runs the
    /// skip does not jump and the loop steps the gated MCU beside it, as a DSP-only batch where the node can.
    fn sleeping<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> Option<RunStop> {
        loop {
            // a joined machine: what the step that just ended sent leaves at this top
            if self.joined.is_some()
                && let Err(f) = self.take_step_sends()
            {
                return Some(self.link_stop(runner, &f));
            }
            // item 21 for the step that just ended
            if let Some(stop) = self.sleep(until) {
                return Some(stop);
            }
            // the next step, when it is a gated step inside the horizon with nothing at its top
            let s = self.nodes[0].clock().steps;
            if s >= self.plain_until.min(until).min(self.window)
                || self.step_agent_runs()
                || !self.nodes[0].powered()
                || self.rewind_due.is_some_and(|d| s >= d)
                || self.due_point(s).is_some()
            {
                return None;
            }
            // the DSP-only batch: with another agent running, these gated steps many at once (declined: one below)
            if let Some(a) = self.other_running() {
                match self.plain(runner, until, a) {
                    Batch::None => {}
                    Batch::Ran { tail } => {
                        // item 20 for the batch's last step when its end needs it; item 21 at the loop's top
                        if tail {
                            match self.tail(runner, until) {
                                Tail::Stop(s) => return Some(s),
                                Tail::Next => return None,
                                Tail::On => self.drain_diags(0, runner),
                            }
                        }
                        // an agent that stopped inside the batch's last item 16b: the run stops at the next top
                        if self.halt.is_some() {
                            return None;
                        }
                        continue;
                    }
                    Batch::Stop(stop) => return Some(stop),
                }
            }
            let tps = self.tps();
            let c0 = self.nodes[0].clock();
            let b = Time(c0.now.0.saturating_add(tps));
            // items 6-16
            let exit = self.nodes[0].run_agent(STEP_AGENT, b);
            if self.nodes[0].clock().steps == c0.steps {
                self.drain_diags(0, runner);
                return Some(RunStop::Halted(exit));
            }
            // item 16b: the other running agents to the step's boundary
            self.item_16b(b);
            self.stats.general_steps += 1;
            self.stats.sleeping_steps += 1;
            // item 17: nothing falls due; the bookkeeping
            self.runner_bookkeeping();
            // item 18
            if let Some(stop) = self.device_phase(runner, b) {
                return Some(stop);
            }
            // item 20; item 21 at the loop's top, unless an agent stopped inside item 16b (the run loop reports it
            // at the next top)
            match self.tail(runner, until) {
                Tail::Stop(s) => return Some(s),
                Tail::Next => return None,
                Tail::On => {
                    self.drain_diags(0, runner);
                    if self.halt.is_some() {
                        return None;
                    }
                }
            }
        }
    }

    /// Item 21, the sleep skip: with the MCU gated, nothing touched and no line up, jump to the step before the first
    /// at which anything can happen, advancing every counter and countdown together. Only when every agent is gated:
    /// an agent that runs is something that happens at every step.
    fn sleep(&mut self, until: u64) -> Option<RunStop> {
        if !self.nodes[0].may_sleep() || self.other_agent_runs() {
            return None;
        }
        let tps = self.tps();
        let c = self.nodes[0].clock();
        let s0 = c.steps;
        // --steps: what is left of the budget, not of a slice; a skip that crosses a slice's end is taken whole
        let mut k = self.run_end_or(until).saturating_sub(s0);
        // a joined machine's window: the step node hands off at its end
        k = k.min(self.window.saturating_sub(s0));
        // the quiet window: the next step's device phase is the first to reach it
        let q = self.nodes[0].next_due();
        let q_steps = if q.is_never() { u64::MAX } else { q.0.div_ceil(tps) };
        let now_steps = c.now.0 / tps;
        k = k.min(if q_steps > now_steps + 1 {
            q_steps - now_steps - 1
        } else {
            0
        });
        // the horizon
        let fold = self.nodes[0].next_general_step(s0);
        let n = &self.nodes[0];
        k = k.min(self.entries(fold).sleep_bound(s0, |e| n.event_now(e)));
        if k == 0 {
            return None;
        }
        let checked = match self.audit {
            Audit::Full => self.audited_sleep(k),
            Audit::Sampled(s) => self.sampled_sleep(s, k),
            Audit::Off => {
                self.nodes[0].jump(k, Jump::Sleep);
                Ok(())
            }
        };
        if let Err(f) = checked {
            return Some(RunStop::Audit(f));
        }
        self.rs.count_down(k, &self.cad);
        self.rs.keys_through = self.nodes[0].clock().steps + 1;
        self.stats.sleep_skips += 1;
        self.stats.sleep_skipped += k;
        None
    }
}

/// What item 5 did.
enum Batch {
    /// Nothing was plain: the general step runs.
    None,
    /// A batch ran; with `tail`, item 20 runs for its last step.
    Ran { tail: bool },
    /// The run stops (audit).
    Stop(RunStop),
}
