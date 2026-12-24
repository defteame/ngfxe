// SPDX-License-Identifier: MPL-2.0

//! The recording node's behaviour: its program, timer, supervisor and DSP, and its `Node` and `StepNode` impls.

use super::*;

impl Rec {
    pub(super) fn sync(&mut self) {
        self.infos[0].local = Time(self.steps * TPS);
        self.infos[0].domain.gate = if self.gated {
            GateReasons::CLOCK_CONTROL
        } else {
            GateReasons::OPEN
        };
        let now = self.now * TPS;
        if let Some(d) = &self.dsp {
            // running, its local time is its own; gated, it stands at the node's time (where a release starts it)
            self.infos[1].domain.gate = GateReasons(d.gate);
            self.infos[1].local = Time(if d.gate == 0 { d.local } else { now });
        }
    }

    /// Whether the second agent runs (its gate open).
    fn dsp_runs(&self) -> bool {
        self.dsp.as_ref().is_some_and(|d| d.gate == 0)
    }

    /// Item 16b: from the agent's local time, runs every instruction that starts before `limit`. A breakpoint or a
    /// model's stop comes before an instruction, `IDLE` after one.
    fn run_dsp(&mut self, limit: Time) -> RunExit {
        let Some(d) = self.dsp.as_ref() else {
            return RunExit::Gated;
        };
        if d.stopped {
            return RunExit::Stop;
        }
        if d.gate != 0 {
            return RunExit::Gated;
        }
        if self.gated {
            self.dsp_runs_mcu_gated += 1;
            if self.lie_dsp_stands_while_gated {
                return RunExit::Limit;
            }
        }
        loop {
            let Some(d) = self.dsp.as_mut() else {
                return RunExit::Gated;
            };
            if d.local >= limit.0 {
                return RunExit::Limit;
            }
            let k = d.retired;
            let acts: Vec<DspAct> = d.script.iter().filter(|s| s.0 == k).map(|s| s.1).collect();
            if acts.contains(&DspAct::Break) && !d.bp_resume {
                d.bp_resume = true;
                return RunExit::Breakpoint { pc: k };
            }
            d.bp_resume = false;
            if acts.contains(&DspAct::Stop) {
                d.stopped = true;
                return RunExit::Stop;
            }
            d.retired += 1;
            d.local += d.period;
            let mut idle = false;
            for a in acts {
                match a {
                    DspAct::Touch => self.touched = true,
                    DspAct::Raise => {
                        self.irq = true;
                        self.touched = true;
                    }
                    DspAct::Print => self.diags.push(DiagEvent {
                        machine: "rec",
                        step: self.steps,
                        diag: Diag::Line {
                            stream: Stream::Stdout,
                            text: format!("dsp print at {k}"),
                        },
                    }),
                    DspAct::Idle => idle = true,
                    DspAct::Break | DspAct::Stop => {}
                }
            }
            if idle {
                if let Some(d) = self.dsp.as_mut() {
                    d.gate |= GateReasons::IDLE.0;
                }
                return RunExit::Gated;
            }
        }
    }

    fn at(&mut self, call: Call) {
        self.log.push(e(self.steps, self.now, call));
    }

    /// The DSP-only batch (`StepNode::run_plain` for agent 1): runs the gated MCU's steps with the second agent
    /// running, each as the general step does (items 6–16 with no fold, item 16b, `now + 1`, and the device phase when
    /// the due says so or something touched the node), while the count is below `until_step`. It stops before a step
    /// with the MCU's line up, the second agent gated or a reached event holding, and after a step that needs the tail,
    /// printed, closed the agent's gate or raised a stop. With [`Rec::lie`] the device phases trust a due that hides
    /// the timer (the audit's control).
    fn dsp_batch(&mut self, until_step: u64, events: &[u16]) -> Plain {
        let (from, now) = (self.steps, self.now);
        let (mut n, mut tail) = (0, false);
        let mut halt = None;
        let starved = self.starved;
        while self.steps < until_step {
            if n > 0 && events.iter().any(|&ev| self.event_now(ev)) {
                break;
            }
            if !self.gated || self.irq || !self.dsp_runs() {
                break;
            }
            self.step();
            let t = Time((self.now + 1) * TPS);
            let exit = self.run_dsp(t);
            self.sync();
            if matches!(
                exit,
                RunExit::Breakpoint { .. } | RunExit::Watchpoint { .. } | RunExit::Stop
            ) {
                halt = Some((AgentId(1), exit));
            }
            let moved = self.next_due() <= t;
            if moved {
                self.phase(t);
            } else {
                self.now = t.0 / TPS;
                self.sync();
            }
            n += 1;
            if self.stop || (moved && (self.starved != starved || self.mode != MODE_ON || self.reset)) {
                tail = true;
                break;
            }
            if halt.is_some() || !self.diags.is_empty() || !self.dsp_runs() {
                break;
            }
        }
        if n > 0 {
            self.log.push(e(from, now, Call::DspBatch(n, tail)));
        }
        Plain { steps: n, tail, halt }
    }

    /// Items 6–16 of one step: the gate and its wake, the instruction, the count, the delivery.
    fn step(&mut self) {
        if self.gated && self.irq {
            self.gated = false; // item 6: the line wakes the MCU clock
        }
        // item 11: a fold before the instruction, whether the MCU clock runs or not
        if self.fold_at.contains(&self.steps) && !self.folds.iter().any(|f| f.0 == self.steps) {
            self.folds.push((self.steps, self.pc));
        }
        if !self.gated {
            match &mut self.aside {
                Some(n) => *n += 1,
                None => self.pc += 1,
            }
            let acts: Vec<Act> = self.script.iter().filter(|s| s.0 == self.steps).map(|s| s.1).collect();
            for a in acts {
                self.act(a);
            }
        }
        self.steps += 1; // item 16: the count, between the I-bit observer and the delivery
        if !self.gated && self.irq {
            self.irq = false;
            self.n_irq += 1;
        }
        self.sync();
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Touch => self.touched = true,
            Act::Gate => {
                self.gated = true;
                self.touched = true;
            }
            Act::Reset => {
                self.reset = true;
                self.touched = true;
            }
            Act::SwitchOff(alarm) => {
                self.off_pending = true;
                if let Some(t) = alarm {
                    self.alarm = t;
                }
                self.touched = true;
            }
            Act::Starve => {
                self.starve_pending = true;
                self.touched = true;
            }
            Act::Stop => self.stop = true,
            Act::Busy(k) => {
                self.busy_until = self.steps + k;
                self.touched = true;
            }
            Act::Print => self.diags.push(DiagEvent {
                machine: "rec",
                step: self.steps,
                diag: Diag::Line {
                    stream: Stream::Stdout,
                    text: format!("print at {}", self.steps),
                },
            }),
            Act::Release => {
                let t = self.now * TPS;
                if let Some(d) = self.dsp.as_mut()
                    && d.gate & GateReasons::HOLD.0 != 0
                {
                    d.gate &= !GateReasons::HOLD.0;
                    d.local = t; // released at the step's time: its first instructions are this step's item 16b
                }
                self.touched = true;
            }
            Act::Hold => {
                if let Some(d) = self.dsp.as_mut() {
                    d.gate |= GateReasons::HOLD.0;
                }
                self.touched = true;
            }
        }
    }

    /// The device phase's models, in order, when they run.
    fn tick(&mut self) {
        self.ticks += 1;
        while self.timer_next <= self.now {
            self.timer_next += self.period;
            self.fired += 1;
            self.irq = true;
            // the timer's edge ends the second agent's IDLE: it goes on from the edge or its own later time
            let t = self.now * TPS;
            if let Some(d) = self.dsp.as_mut()
                && d.gate & GateReasons::IDLE.0 != 0
            {
                d.gate &= !GateReasons::IDLE.0;
                d.local = d.local.max(t);
            }
        }
        if self.off_pending {
            self.off_pending = false;
            self.mode = MODE_OFF;
        }
        if self.starve_pending {
            self.starve_pending = false;
            self.starved += 1;
        }
        self.touched = false;
        self.lines_fresh = false;
        self.quiet_until = self.timer_next;
    }

    /// Item 18: nothing runs inside the quiet window if nothing touched the node. The agents' info is re-synced after
    /// (an edge may have woken the second agent).
    fn phase(&mut self, t: Time) {
        self.now = t.0 / TPS;
        if self.now < self.quiet_until && !self.touched {
            self.sync();
            return;
        }
        self.tick();
        self.sync();
    }

    /// The runner pressing a key: the power key starts the power-up sequence while off.
    pub(super) fn press(&mut self, k: &InputEvent) {
        match k.input {
            Input::Key {
                id: KEY_POWER,
                down: true,
            } if self.mode == MODE_OFF => {
                self.mode = MODE_UP;
                self.purx_at = self.now + PURX;
            }
            Input::Key {
                id: KEY_PAD,
                down: true,
            } => self.irq = true,
            _ => {}
        }
    }
}

impl Node for Rec {
    fn agents(&self) -> &[AgentInfo] {
        &self.infos[..if self.dsp.is_some() { 2 } else { 1 }]
    }

    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        if a.0 == 1 {
            // item 16b: at the step's count and time (the MCU's items 6-16 moved the count, not `now`)
            self.at(Call::RunDsp);
            let exit = self.run_dsp(limit);
            self.sync();
            return exit;
        }
        self.at(Call::RunAgent);
        self.step();
        RunExit::Limit
    }

    fn device_phase(&mut self, now: Time) {
        self.at(Call::DevicePhase);
        self.phase(now);
    }

    fn next_due(&self) -> Time {
        if self.touched {
            Time(self.now * TPS)
        } else {
            Time((self.quiet_until + self.lie) * TPS)
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        if self.dsp.is_some() { &SECTIONS_DSP } else { &SECTIONS }
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        if v.loading() && self.refuse_loads {
            v.fail(
                ngfxe_emu_core::ResultCode::ErrState,
                "this node refuses every load".into(),
            );
            return;
        }
        match index {
            0 => {
                v.u64(&mut self.steps);
                v.u64(&mut self.now);
            }
            1 => {
                v.u64(&mut self.timer_next);
                v.u32(&mut self.fired);
                v.bool(&mut self.irq);
                v.u64(&mut self.busy_until);
            }
            2 => {
                v.bool(&mut self.on);
                v.u8(&mut self.mode);
                v.u64(&mut self.purx_at);
                v.u64(&mut self.alarm);
                v.bool(&mut self.off_pending);
                v.bool(&mut self.starve_pending);
                v.u64(&mut self.starved);
                v.bool(&mut self.reset);
                v.bool(&mut self.stop);
                v.u32(&mut self.n_off);
                v.u32(&mut self.n_on);
            }
            3 => {
                v.u64(&mut self.pc);
                v.bool(&mut self.gated);
            }
            4 if self.dsp.is_some() => {
                if let Some(d) = self.dsp.as_mut() {
                    v.u64(&mut d.local);
                    v.u64(&mut d.retired);
                    v.u16(&mut d.gate);
                    v.bool(&mut d.bp_resume);
                    v.bool(&mut d.stopped);
                }
            }
            _ => v.fail(ngfxe_emu_core::ResultCode::ErrInval, "no such section".into()),
        }
    }

    fn settle(&mut self) {
        if let Some(n) = &mut self.aside {
            self.pc += core::mem::take(n);
        }
    }

    fn keep_whole(&mut self, on: bool) {
        self.settle();
        if on {
            self.aside = None;
        }
    }

    fn loaded(&mut self) {
        self.at(Call::Loaded);
        // what is kept aside is of the state before the load
        self.aside = self.aside.map(|_| 0);
        // what --snapshot-in starts from zero: the quiet window and the cached lines
        self.quiet_until = 0;
        self.lines_fresh = false;
        self.touched = false;
        self.sync();
    }

    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        out.append(&mut self.diags);
    }

    fn machine_sections_at(&self) -> usize {
        3 // before `cpu`, where the flat layout puts `runner`
    }
}

impl StepNode for Rec {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.steps,
            now: Time(self.now * TPS),
        }
    }

    fn run_plain(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        if a.0 == 1 {
            return if self.dsp_batch_ok {
                self.dsp_batch(until_step, events)
            } else {
                Plain::default()
            };
        }
        if !self.plain_ok {
            return Plain::default();
        }
        let (from, now) = (self.steps, self.now);
        let (mut n, mut tail) = (0, false);
        let mut halt = None;
        let starved = self.starved;
        while self.steps < until_step {
            if n > 0 && events.iter().any(|&ev| self.event_now(ev)) {
                break;
            }
            if self.gated || self.dsp_runs() {
                break;
            }
            self.step();
            let t = Time((self.now + 1) * TPS);
            // the instruction released the second agent: the batch's last step, whose item 16b the node runs before the
            // device phase (StepNode::run_plain's contract)
            let released = self.dsp_runs();
            if released && !self.lie_batch_skips_16b {
                let exit = self.run_dsp(t);
                self.sync();
                if matches!(
                    exit,
                    RunExit::Breakpoint { .. } | RunExit::Watchpoint { .. } | RunExit::Stop
                ) {
                    halt = Some((AgentId(1), exit));
                }
            }
            let moved = self.touched || self.now + 1 >= self.quiet_until;
            self.phase(t);
            n += 1;
            if self.stop || (moved && (self.starved != starved || self.mode != MODE_ON || self.reset || self.gated)) {
                tail = true;
                break;
            }
            // a gate the step or its device phase opened ends the batch
            if self.dsp_runs() {
                break;
            }
        }
        if n > 0 {
            self.log.push(e(from, now, Call::Plain(n, tail)));
        }
        Plain { steps: n, tail, halt }
    }

    fn end_quiet(&mut self, lines_stale: bool) {
        self.at(Call::EndQuiet(lines_stale));
        self.quiet_until = 0;
        if lines_stale {
            self.lines_fresh = false;
        }
    }

    fn may_sleep(&self) -> bool {
        self.sleep_ok && self.gated && !self.touched && !self.irq
    }

    fn jump(&mut self, k: u64, why: Jump) {
        self.at(Call::Jump(k, why));
        self.steps += k;
        self.now += k;
        self.sync();
    }

    fn next_general_step(&self, from: u64) -> Option<u64> {
        self.fold_at.iter().copied().filter(|&f| f >= from).min()
    }

    fn event_names(&self) -> &[&'static str] {
        &["busy", "off"]
    }

    fn event_now(&self, ev: u16) -> bool {
        match ev {
            EV_BUSY => self.busy_until > self.steps,
            EV_OFF => !self.on,
            _ => false,
        }
    }

    fn powered(&self) -> bool {
        self.on
    }

    fn power_mode(&self) -> PowerMode {
        match self.mode {
            MODE_ON => PowerMode::On,
            MODE_OFF => PowerMode::Off,
            _ => PowerMode::PowerUp,
        }
    }

    fn power_wake(&self) -> PowerWake {
        if self.mode == MODE_UP {
            PowerWake::Sequence(Time(self.purx_at * TPS))
        } else if self.alarm != u64::MAX {
            PowerWake::Alarm(Time(self.alarm * TPS))
        } else {
            PowerWake::Never
        }
    }

    fn off_tick(&mut self) -> Option<&'static str> {
        self.at(Call::OffTick);
        // the RTC: while off an alarm starts the power-up sequence
        if self.mode == MODE_OFF && self.alarm <= self.now {
            self.alarm = u64::MAX;
            self.mode = MODE_UP;
            self.purx_at = self.now + PURX;
        }
        // the supervisor: PURX released at the sequence's end, the processors powered on
        if self.mode == MODE_UP && self.now >= self.purx_at {
            self.mode = MODE_ON;
            self.on = true;
            self.n_on += 1;
            self.pc = 0;
            self.gated = false;
            self.irq = false;
            self.sync();
            return Some("the power-up sequence ended");
        }
        None
    }

    fn power_off(&mut self) -> PowerNote {
        self.at(Call::PowerOff);
        self.on = false;
        self.n_off += 1;
        PowerNote {
            off_cause: "switched off by its program",
            on_cause: "the alarm",
        }
    }

    fn watchdog_starvations(&self) -> u64 {
        self.starved
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        if !self.reset {
            return None;
        }
        self.at(Call::SwReset);
        self.reset = false;
        self.pc = 0;
        self.gated = false;
        self.sync();
        Some(ResetNote {
            what: "a test reset",
            pc: 0x100,
            reason: None,
        })
    }

    fn tail_observe(&mut self) {
        self.at(Call::TailObserve);
    }

    fn take_stop(&mut self) -> Option<String> {
        if !self.stop {
            return None;
        }
        self.at(Call::Stop);
        self.stop = false;
        Some("a model stopped".into())
    }

    fn visit_runner_part(&mut self, v: &mut dyn Visitor) {
        v.u64(&mut self.n_irq);
        let mut n = self.folds.len() as u32;
        v.u32(&mut n);
        if v.loading() {
            self.folds = vec![(0, 0); n as usize];
        }
        for f in &mut self.folds {
            v.u64(&mut f.0);
            v.u64(&mut f.1);
        }
    }

    fn device_phase_forced(&mut self, now: Time) {
        self.at(Call::Forced);
        self.now = now.0 / TPS;
        self.tick();
        self.sync();
    }
}
