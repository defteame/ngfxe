// SPDX-License-Identifier: MPL-2.0

//! The node: its variants (another SoC id, part of the surface), what the tests read, a key pressed, the
//! device phase's models, power-on and the lights' changes; `impl Node` (the step's items 6-18) and
//! `impl StepNode` (the clock, the sleep, the power).

use super::*;

impl ToyPhone {
    /// The same node answering another SoC id: a snapshot of one is refused by the other, by the node table.
    #[must_use]
    pub fn with_soc(mut self, soc: &'static str) -> ToyPhone {
        self.soc = soc;
        self
    }

    /// The same node with only `surfaces` of the user's surface: a headless modem with the board's power chip, an
    /// application engine with no supply and no outputs of its own (a two-node phone's nodes, as the product catalog
    /// has them).
    #[must_use]
    pub fn with_surfaces(mut self, surfaces: Surfaces) -> ToyPhone {
        self.surfaces = surfaces;
        self
    }

    /// Its controls beyond the keypad, as its inputs left them.
    #[must_use]
    pub const fn controls(&self) -> Controls {
        self.controls
    }

    /// The display controller, as a test checks its glass (the runner reads it as a frame source: [`PhoneIo`]).
    // The cover's display is the second beside it, each a frame source this node owns.
    #[must_use]
    pub fn lcd(&self) -> &Lcd {
        &self.devs.lcdif.lcd
    }

    /// Key events the keypad queued, and those it lost.
    #[must_use]
    pub fn key_events(&self) -> (u32, u32) {
        (self.devs.keypad.n_events, self.devs.keypad.n_lost)
    }

    /// Times it was switched off and on (the first on is the construction's).
    #[must_use]
    pub fn power_cycles(&self) -> (u32, u32) {
        (self.devs.power.n_off, self.devs.power.n_on)
    }

    /// The timer's ticks.
    #[must_use]
    pub fn timer_ticks(&self) -> u32 {
        self.devs.timer.fired
    }

    /// The key log the program keeps in RAM: one big-endian word a key it handled.
    #[must_use]
    pub fn ram(&self) -> &[u8] {
        self.stores.bytes(self.ram)
    }

    /// A key pressed or released (the step's item 17, through [`PhoneIo::input`]; `code` is a [`key`] code). While on,
    /// the event goes to the keypad; while off, a power-key press starts the power-up sequence.
    pub fn press(&mut self, code: u32, down: bool) {
        let p = &mut self.devs.power;
        if p.mode == MODE_OFF {
            if code == key::POWER && down {
                p.mode = MODE_UP;
                p.until = self.ctx.now + POWER_UP_STEPS;
            }
            return;
        }
        if !p.on || p.mode != MODE_ON {
            return;
        }
        if self.devs.keypad.push(code, down) {
            DeviceSet::raise(&mut self.devs, NET_KEY);
        }
        self.touched = true;
        self.sync();
    }

    /// The agent's interrupt inputs and the bookkeeping the machine reads.
    pub(super) fn sync(&mut self) {
        self.cpu.set_irq_inputs(IrqInputs(u64::from(self.devs.intc.pending)));
        self.infos[0].local = Time(self.ctx.steps * TICKS_PER_STEP);
        self.infos[0].domain.gate = GateReasons(self.cpu.gate);
    }

    /// When the device phase next may change anything, in steps: the timer's tick, the power-up sequence's end, or now
    /// when a switch-off is pending.
    fn due(&self) -> u64 {
        let p = &self.devs.power;
        let mut due = self.devs.timer.next;
        if p.off_pending {
            due = due.min(self.ctx.now);
        }
        if p.mode == MODE_UP {
            due = due.min(p.until);
        }
        due
    }

    /// The device phase's models, in order: the timer, then the supervisor's switch-off.
    fn tick(&mut self) {
        let now = Time(self.ctx.now * TICKS_PER_STEP);
        if self.devs.timer.next_due() <= now {
            self.devs.timer.advance(now, &mut self.ctx);
        }
        let p = &mut self.devs.power;
        if p.off_pending {
            p.off_pending = false;
            p.mode = MODE_OFF;
        }
        self.ctx.drain(&mut self.devs);
        self.touched = false;
        self.quiet_until = self.due();
        self.sync();
    }

    /// Power on (the sequence's end): the processor from its reset, the display's controller reset by its line, the
    /// devices cleared, the timer started.
    fn power_on(&mut self) {
        self.cpu = Cpu::power_on();
        self.devs.keypad = Keypad::default();
        self.devs.intc = Intc::default();
        self.devs.lcdif.lcd.reset_pin(true);
        self.devs.timer.next = self.ctx.now + TIMER_STEPS;
        let p = &mut self.devs.power;
        p.on = true;
        p.mode = MODE_ON;
        p.n_on += 1;
        self.quiet_until = 0;
        self.light_edge(DISPLAY_LIGHT, self.surfaces.outputs, 100);
        self.sync();
    }

    /// Records a change of the light `light` to `level` for the drain ([`PhoneIo::light_edges`]) when the toy `has`
    /// the light: the newest [`LIGHT_EDGES`] are kept, the oldest going first.
    pub(super) fn light_edge(&mut self, light: &'static str, has: bool, level: u8) {
        if !has {
            return;
        }
        if self.light_edges.len() == LIGHT_EDGES {
            self.light_edges.remove(0);
        }
        self.light_edges.push(LightEdge {
            step: self.ctx.steps,
            light,
            level,
        });
    }
}

impl Node for ToyPhone {
    fn agents(&self) -> &[AgentInfo] {
        &self.infos
    }

    /// The step's items 6–16 for the step agent: its clock wakes when a line is up; one instruction at the step's time;
    /// the step count + 1.
    fn run_agent(&mut self, _: AgentId, _: Time) -> RunExit {
        if self.cpu.gate & GateReasons::CLOCK_CONTROL.0 != 0 && self.devs.intc.pending != 0 && self.cpu.task != TASK_OFF
        {
            self.cpu.gate &= !GateReasons::CLOCK_CONTROL.0;
        }
        self.cpu.next = self.ctx.steps;
        let t = Time(self.ctx.steps * TICKS_PER_STEP);
        let mut exit = RunExit::Gated;
        if self.devs.power.on && self.cpu.gate == 0 {
            let mut bus = Bus {
                views: &mut self.views,
                view: 0,
                stores: &mut self.stores,
                devs: &mut self.devs,
                ctx: &mut self.ctx,
                obs: &mut self.obs,
            };
            exit = RunOn::run(&mut self.cpu, &mut bus, Time(t.0 + TICKS_PER_STEP));
            self.touched |= bus.ctx.fx.take_touched();
        }
        self.ctx.steps += 1;
        self.sync();
        if matches!(
            exit,
            RunExit::Breakpoint { .. } | RunExit::Watchpoint { .. } | RunExit::Stop
        ) {
            exit
        } else {
            RunExit::Limit
        }
    }

    fn kind(&self) -> &'static str {
        self.soc
    }

    /// The step's item 18: the node's time one step on; the models only when due or touched (the quiet window).
    fn device_phase(&mut self, now: Time) {
        self.ctx.now = now.0 / TICKS_PER_STEP;
        if self.ctx.now < self.quiet_until && !self.touched {
            self.sync();
            return;
        }
        self.tick();
    }

    fn next_due(&self) -> Time {
        if self.touched {
            Time(self.ctx.now * TICKS_PER_STEP)
        } else {
            Time(self.quiet_until.saturating_mul(TICKS_PER_STEP))
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &self.sections
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match index {
            0 => self.ctx.visit(v),
            1 => SpaceState {
                view: &mut self.views[0],
                stores: &mut self.stores,
            }
            .visit(v),
            2 => self.devs.keypad.visit(v),
            3 => Visit::visit(&mut self.devs.lcdif.lcd, v),
            4 => self.devs.intc.visit(v),
            5 => self.devs.power.visit(v),
            6 => self.devs.timer.visit(v),
            7 => Visit::visit(&mut self.cpu, v),
            _ => v.fail(ngfxe_emu_core::ResultCode::ErrInval, "no such section".into()),
        }
    }

    /// Re-derives what is not state: the agent's lines, the quiet window (ended), the touched flag; the lights'
    /// changes recorded before the load are another run's, and go.
    fn loaded(&mut self) {
        self.quiet_until = 0;
        self.touched = false;
        self.light_edges.clear();
        self.sync();
    }
}

impl StepNode for ToyPhone {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.ctx.steps,
            now: Time(self.ctx.now * TICKS_PER_STEP),
        }
    }

    fn end_quiet(&mut self, _: bool) {
        self.quiet_until = 0;
    }

    fn may_sleep(&self) -> bool {
        self.cpu.gate & GateReasons::CLOCK_CONTROL.0 != 0
            && self.devs.intc.pending == 0
            && !self.touched
            && !self.devs.power.off_pending
    }

    fn jump(&mut self, k: u64, _: Jump) {
        self.ctx.steps += k;
        self.ctx.now += k;
        self.sync();
    }

    fn powered(&self) -> bool {
        self.devs.power.on
    }

    fn power_mode(&self) -> PowerMode {
        match self.devs.power.mode {
            MODE_ON => PowerMode::On,
            MODE_OFF => PowerMode::Off,
            _ => PowerMode::PowerUp,
        }
    }

    fn power_wake(&self) -> PowerWake {
        let p = &self.devs.power;
        if p.mode == MODE_UP {
            PowerWake::Sequence(Time(p.until * TICKS_PER_STEP))
        } else {
            PowerWake::Never
        }
    }

    fn off_tick(&mut self) -> Option<&'static str> {
        let p = &self.devs.power;
        if p.mode == MODE_UP && self.ctx.now >= p.until {
            self.power_on();
            return Some("the power key");
        }
        None
    }

    /// Item 20b: the processor loses power, the display goes dark (its reset line held), the timer stops; the
    /// processor keeps its state until power-on resets it.
    fn power_off(&mut self) -> PowerNote {
        let p = &mut self.devs.power;
        p.on = false;
        p.n_off += 1;
        self.devs.lcdif.lcd.reset_pin(false);
        self.devs.timer.next = u64::MAX;
        self.light_edge(DISPLAY_LIGHT, self.surfaces.outputs, 0);
        self.sync();
        PowerNote {
            off_cause: "switched off by its program",
            on_cause: "",
        }
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }

    fn take_stop(&mut self) -> Option<String> {
        None
    }

    fn device_phase_forced(&mut self, now: Time) {
        self.ctx.now = now.0 / TICKS_PER_STEP;
        self.tick();
    }
}
