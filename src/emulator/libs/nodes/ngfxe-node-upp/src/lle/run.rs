// SPDX-License-Identifier: MPL-2.0

//! Item 16b: agent 1's input sampling, its runs and their bracket, and the entries for the plain and interleaved
//! batches.

use ngfxe_subsys_lead3::beside::NearNode as _;

use super::*;

impl UppNode {
    /// The poll wait: whether the bus still answers the idled poll's port as when the core was idled; true in no such
    /// wait.
    pub(crate) fn poll_stands(&mut self) -> bool {
        match self.lle.as_deref().and_then(|a| a.poll) {
            Some(p) => ngfxe_cpu_c55x::C55xBus::port_steady(&mut *self.fab, p.port) == Some((p.answer, p.until)),
            None => true,
        }
    }

    /// Samples agent 1's inputs at the node's time `t` (`crate::lle`) and updates its [`ngfxe_emu_core::AgentInfo`]:
    /// its gate and local time. Nothing outside LLE mode.
    pub(crate) fn sample_lle(&mut self, t: Time) {
        // on a processor core of its own it is sampled there ([`crate::beside`])
        if self.fab.split {
            self.beside_in();
            if self.fab.away {
                self.beside_sample();
            }
            if self.fab.away {
                self.agents[1].local = t;
                return;
            }
        }
        let poll_same = self.poll_stands();
        let Some(a) = self.lle.as_deref_mut() else { return };
        let f = &*self.fab;
        // the DSP's clock: DSPPLL's rate at its rated lock, else its reference with the timing's bypass, else the
        // core's default (the untimed machine)
        let bypass = f.dsp.as_deref().is_some_and(|d| d.timing.bypass);
        let pll = &f.d.pll[0];
        // the clock depends on these alone (`Pll::dsp_clock`, `Pll::dsp_domain`): recomputed only when one moves
        let inputs: ClockInputs = (
            bypass,
            pll.locked,
            pll.pllcr,
            pll.lle.as_deref().map(|l| (l.rate_num, l.rate_den, l.ref_hz)),
        );
        let clock = a.clock(inputs, || {
            if bypass {
                pll.dsp_clock(MASTER_HZ)
            } else {
                or_default_clock(pll.dsp_domain(MASTER_HZ))
            }
        });
        let (hold, resets) = f.d.dspmif.dsp_nets().map_or((true, 0), |n| (n.hold, n.resets));
        // the rings' gate: SSSR bit 0 as the MCU leaves it
        let sssr = f.d.ctsi.system_select();
        if sssr & RINGS_READY != 0 {
            a.rings_ready_at.get_or_insert(f.cx.steps);
        }
        let (rings_hold, rings_stall) = f
            .dsp
            .as_deref()
            .map_or((false, false), |d| (d.rings_hold(sssr), d.rings_stall(sssr)));
        let lines = dsp_lines(f);
        let inputs = Inputs {
            // DSPMIF's net, or the rings' gate's reading (a)
            hold: hold || rings_hold,
            resets,
            // never true: the CTSI's clock control stops no clock of the Lead3's
            clock_stopped: f.d.ctsi.dsp_clock_stopped(),
            powered: f.power.on,
            lines,
            // the rings' gate's reading (b)
            bus_held: rings_stall,
        };
        // a wait (`crate::lle`): bring the core to `t` and keep it gated while nothing it would see moved and the
        // wait's end is still ahead
        if let Some(end) = a.park {
            let rate = clock.is_none_or(|d| {
                let c = a.agent.core().clock();
                d.ratio() == (c.num, c.den)
            });
            let owed = f.dsp.as_deref().is_some_and(|d| d.code_owed());
            let same = rate
                && !owed
                && poll_same
                && f.cx.now < end
                && inputs.lines == a.agent.lines()
                && inputs.resets == a.agent.resets_seen()
                && !inputs.hold
                && !inputs.clock_stopped
                && inputs.powered;
            let early = f.cx.now < end;
            if let Some((port, n)) = settle(a, t) {
                ngfxe_cpu_c55x::C55xBus::pass_port_reads(&mut *self.fab, port, n);
            }
            if same {
                let info = &mut self.agents[1];
                info.domain.gate = NOP_WAIT;
                info.local = t;
                return;
            }
            if early {
                if a.poll.is_some() {
                    a.poll_parks.1 += 1;
                } else {
                    a.parks.1 += 1;
                }
            }
            a.park = None;
            a.poll = None;
            self.fab.drop_nop_due();
        }
        a.apply_clock(clock);
        let f = &*self.fab;
        let stalled = a.agent.stalled();
        a.agent.sample(&inputs, t);
        if stalled && !a.agent.stalled() {
            a.stall_through.get_or_insert(f.cx.steps);
        }
        if a.agent.stats().releases != 0 {
            a.released_at.get_or_insert(f.cx.steps);
        }
        // the agent's clock domain: the core's rate and its gate
        a.follow(&mut self.agents[1], t);
    }

    /// Item 16b for agent 1 (`crate::lle`): the run to `limit`, bracketed by the tap and the MDI's interrupt logic,
    /// then the inputs sampled again. [`RunExit::Gated`] when there is no agent 1 or its gate is closed.
    ///
    /// The inputs are device outputs, so they are sampled again only when the step was touched (a device access or a
    /// notifying store's write); otherwise only the core's gate and time are followed ([`UppNode::follow_lle`]). Owed
    /// code is handed on either way (the DSP's at its next run, the ARM's at the device phase's sampling).
    pub(crate) fn run_lle(&mut self, limit: Time) -> RunExit {
        match self.run_lle_bracketed(limit, limit) {
            Some(exit) => {
                if self.fab.cx.fx.touched() {
                    self.refresh_agents();
                } else {
                    self.follow_lle();
                }
                exit
            }
            None => RunExit::Gated,
        }
    }

    /// Runs agent 1 ahead beside the MCU (the MCU wait's and the MCU lead's DSP part) from the boundary `b` to the
    /// horizon `h` ([`UppNode::run_lle_bracketed`]), with `why` in the runs' census and its stop in `halt` unless one
    /// is there; then samples or follows as [`UppNode::run_lle`] does. Returns the steps the run crossed.
    pub(crate) fn run_lle_ahead(
        &mut self,
        b: Time,
        h: Time,
        why: crate::census::RunWhy,
        halt: &mut Option<(AgentId, RunExit)>,
    ) -> u64 {
        let s1 = self.fab.cx.steps;
        self.fab.runs.next = why;
        if let Some(stop) = self.run_lle_bracketed(b, h).and_then(agent1_stop) {
            *halt = halt.or(Some(stop));
        }
        let crossed = self.fab.cx.steps.wrapping_sub(s1);
        if self.fab.cx.fx.touched() {
            self.refresh_agents();
        } else {
            self.follow_lle();
        }
        crossed
    }

    /// [`UppNode::run_lle`] without the sampling after it. `None` when nothing ran (no agent 1, its gate closed, or a
    /// wait idles it).
    ///
    /// Runs ahead (`docs/architecture/machine.md#run-ahead`) when `horizon` is past `limit`, the step's boundary: the
    /// core crosses the steps' ends while each step is pure (`StepCrossing::cross_step`), up to the horizon. The
    /// bracket's second half then belongs to the step the run ended in.
    pub(crate) fn run_lle_bracketed(&mut self, limit: Time, mut horizon: Time) -> Option<RunExit> {
        let spin = self.spin_skip;
        let (Some(a), f, cpu) = (self.lle.as_deref_mut(), &mut *self.fab, &mut self.cpu) else {
            return None;
        };
        if f.away || !a.agent.gate().is_open() || a.park.is_some() {
            return None;
        }
        let at = f.cx.now;
        let before = f.d.mdi.dsp_cursors(f.stores.bytes(f.ids.mdi));
        f.tap_bracket(at, false);
        // run-ahead: the fabric crosses the steps' ends for the core while the run lasts
        let ahead = horizon > limit;
        // the runs' census: a run-ahead run (the translator's) gets a new number and the cause noted at the last run's
        // end
        if ahead {
            f.runs.seq += 1;
            f.runs.why = f.runs.next;
            f.runs.next = crate::census::RunWhy::Short;
        }
        if ahead && let Some(d) = f.dsp.as_deref_mut() {
            d.ahead = Some(Ahead {
                events: d.events,
                cut: false,
                spin,
            });
        }
        let exit = loop {
            // the code other masters and devices wrote where the processors execute (the one fabric's watches)
            f.hand_arm_code(cpu);
            if let Some(d) = f.dsp.as_deref_mut()
                && d.code_owed()
            {
                // the second node ([`crate::beside`]) has the flash as it was given it
                let (lo, hi) = (u64::from(d.flash.0), u64::from(d.flash.0) + u64::from(d.flash.2));
                let mut stale = false;
                d.dsp_code.take(PROGRAM_SPACE, |r| {
                    stale |= r.start < hi && lo < r.end;
                    a.agent.invalidate_code(r);
                });
                f.flash_stale |= stale;
            }
            // the current step's end: `limit`, or the first edge when running ahead; a step that met an event ends
            // the run there
            let edge = if ahead {
                Time(crate::node::ticks(f.cx.now.saturating_add(1)))
            } else {
                limit
            };
            if let Some(d) = f.dsp.as_deref_mut()
                && let Some(x) = d.ahead.as_mut()
                && x.events != d.events
            {
                x.cut = true;
                horizon = edge;
            }
            // the translator only in run-ahead runs: a step-bounded run leaves a block no room
            let blocks = if ahead {
                a.xlat
                    .as_deref_mut()
                    .map(|x| x as &mut dyn ngfxe_cpu_c55x::xlat::Blocks<Fab>)
            } else {
                None
            };
            let e = a.agent.run_ahead_with(f, horizon, edge, blocks);
            if let Some(o) = a.observer.as_deref_mut() {
                observe(o, &a.agent, f, e);
            }
            match e {
                RunExit::Yield if a.agent.local() < horizon => {}
                RunExit::Yield => break RunExit::Limit,
                e => break e,
            }
        };
        if ahead && let Some(d) = f.dsp.as_deref_mut() {
            d.ahead = None;
        }
        // the bracket's second half, in the step the run ended in
        let at = f.cx.now;
        // the DSP's writes of the registers the MCU sees, for the transcript (a logged write leaves its step impure,
        // so they all fall in the step the run ended in)
        if let Some(d) = f.dsp.as_deref_mut()
            && let Some(regs) = d.reg_log.as_mut()
            && !regs.is_empty()
        {
            if let Some(file) = f.tap.as_deref_mut().and_then(|t| t.file.as_mut()) {
                for &(tick, addr, value) in regs.iter() {
                    file.reg_write(tick, addr, value);
                }
            }
            regs.clear();
        }
        f.tap_bracket(at, true);
        f.mdi_after(before, at);
        match exit {
            // the rings' gate held an access (its bundle undone), or the core idles
            RunExit::Gated => a.note_gated(f.cx.steps),
            RunExit::Stop => {
                let pc = a.agent.core().regs().pc;
                let text = a.take_stop_text();
                f.cx.fx.print(
                    Stream::Stderr,
                    format_args!(
                        "lead3     STOP at step {} (pc 0x{pc:06X}): {text} -- the DSP stops and reports; \
                         the run stops at the next step's top",
                        f.cx.steps
                    ),
                );
                a.last_stop = Some(text);
            }
            _ => {}
        }
        f.drain();
        f.take_trace();
        // the poll wait's hint to the translator: a read of `UIFCSTR` in this run
        if f.dsp.as_deref().is_some_and(|d| d.poll.seen.is_some()) {
            hand_poll(a, f);
        }
        // the repeated-NOP wait: idle the DSP until the repeat's last iteration when that is a step or more ahead
        if exit == RunExit::Limit
            && a.parking
            && a.observer.is_none()
            && a.agent.gate().is_open()
            && let Some(d) = f.dsp.as_deref_mut()
            && d.nop_wait.gate
            && !d.code_owed()
            && let Some(w) = a.agent.core().nop_steady()
        {
            let end = a.agent.core().nop_wait_until(w) / TPS;
            if end >= f.cx.now.saturating_add(2) {
                a.parks.0 += 1;
                a.parks.2 += end - f.cx.now - 1;
                a.park = Some(end);
                d.nop_park = end;
                f.nop_due(end);
            }
        }
        // the poll wait: idle the DSP until the read's steady end when the bus holds it a step or more
        if exit == RunExit::Limit
            && a.parking
            && a.observer.is_none()
            && a.park.is_none()
            && a.agent.gate().is_open()
            && f.dsp.as_deref().is_some_and(|d| d.nop_wait.gate && !d.code_owed())
            && let Some(w) = a.agent.core().poll_wait()
            && let Some((answer, until)) = ngfxe_cpu_c55x::C55xBus::port_steady(f, w.port)
            && answer == w.answer
        {
            let end = if until == u64::MAX { u64::MAX } else { until / TPS };
            if end >= f.cx.now.saturating_add(2)
                && let Some(d) = f.dsp.as_deref_mut()
            {
                a.poll_parks.0 += 1;
                a.park = Some(end);
                a.poll = Some(PollPark {
                    port: w.port,
                    answer,
                    until,
                });
                d.nop_park = end;
                f.nop_due(end);
            }
        }
        Some(exit)
    }

    /// Updates agent 1's [`ngfxe_emu_core::AgentInfo`] (gate, local time) from the core after a run whose inputs did
    /// not move. Nothing outside LLE mode.
    pub(crate) fn follow_lle(&mut self) {
        if self.fab.away {
            self.agents[1].local = Time(crate::node::ticks(self.fab.cx.now));
            return;
        }
        let Some(a) = self.lle.as_deref() else { return };
        let info = &mut self.agents[1];
        info.domain.gate = if a.park.is_some() { NOP_WAIT } else { a.agent.gate() };
        info.local = if info.domain.gate.is_open() {
            a.agent.local()
        } else {
            Time(crate::node::ticks(self.fab.cx.now))
        };
    }

    /// After a step of the plain batch in LLE mode (`crate::plain`): samples agent 1's inputs when the step reached a
    /// device, and when that opened its gate, runs item 16b to the boundary `b`. `Some(stop)` when it ran, with the
    /// halt it raised.
    pub(crate) fn plain_lle_after_step(&mut self, b: Time) -> Option<Option<(AgentId, RunExit)>> {
        self.lle.as_ref()?;
        if !self.fab.cx.fx.touched() {
            return None;
        }
        self.refresh_agents();
        if !self.agents[1].domain.gate.is_open() {
            return None;
        }
        Some(agent1_stop(self.run_lle(b)))
    }

    /// Item 16b in a step of the interleaved batch (`crate::plain`), after the MCU's instruction: samples agent 1's
    /// inputs when the step touched a model, then runs agent 1 to the step's boundary when its gate is open. `gate` is
    /// the batch's record of that gate, which only a sampling or a run moves. Returns the stop the run raised, if any.
    #[inline(always)]
    pub(crate) fn interleaved_16b(&mut self, gate: &mut bool) -> Option<(AgentId, RunExit)> {
        if self.fab.cx.fx.touched() {
            self.refresh_agents();
            *gate = self.agents[1].domain.gate.is_open();
        }
        if !*gate {
            return None;
        }
        let stop = self.interleaved_run(self.step_boundary());
        *gate = self.agents[1].domain.gate.is_open();
        stop
    }

    /// [`UppNode::interleaved_16b`]'s run, out of line so the check at every step stays small enough for a wasm engine
    /// to inline into the batch.
    #[inline(never)]
    fn interleaved_run(&mut self, b: Time) -> Option<(AgentId, RunExit)> {
        agent1_stop(self.run_lle(b))
    }

    /// After a device phase of a plain batch in LLE mode: whether it opened agent 1's gate (the batch ends there).
    pub(crate) fn plain_lle_after_phase(&mut self) -> bool {
        if self.lle.is_none() {
            return false;
        }
        self.refresh_agents();
        self.agents[1].domain.gate.is_open()
    }

    /// The step boundary of the step at the node's time (`now + 1` node ticks, in master ticks).
    pub(crate) fn step_boundary(&self) -> Time {
        Time(crate::node::ticks(self.fab.cx.now.saturating_add(1)))
    }

    /// Brings an idled agent 1 to the node's time, before a save, which must see the core as the interpreter leaves it.
    pub(crate) fn settle_nops(&mut self) {
        let t = Time(crate::node::ticks(self.fab.cx.now));
        if let Some(a) = self.lle.as_deref_mut()
            && let Some((port, n)) = settle(a, t)
        {
            ngfxe_cpu_c55x::C55xBus::pass_port_reads(&mut *self.fab, port, n);
        }
    }

    /// Releases a wait's gate: agent 1 settles at the node's time and its gate and time are its own again. Samples
    /// nothing. Nothing when agent 1 is not idled.
    pub(crate) fn unpark_nops(&mut self) {
        if !self.lle.as_deref().is_some_and(|a| a.park.is_some()) {
            return;
        }
        self.settle_nops();
        if let Some(a) = self.lle.as_deref_mut() {
            a.park = None;
            a.poll = None;
        }
        self.fab.drop_nop_due();
        self.follow_lle();
    }
}

impl Fab {
    /// After the DSP's accesses in the step `at`, the MDI's cursors `before` them: the MCU's `0x405`/`0x406` from the
    /// cursors the DSP moved \[S\].
    pub(crate) fn mdi_after(&mut self, before: (u16, u16), at: u64) {
        let f = self;
        let ram = f.stores.bytes(f.ids.mdi);
        let after = f.d.mdi.dsp_cursors(ram);
        let (took, posted) = (after.0 != before.0, after.1 != before.1);
        if (took || posted)
            && let Some(l) = f.d.lle.as_deref_mut()
        {
            let raised = l.irq.after_dsp(took, posted, ram, &mut f.cx.fx);
            if let Some(file) = f.tap.as_deref_mut().and_then(|t| t.file.as_mut()) {
                let nets = crate::wiring::MDI;
                for (k, net) in [nets.d2m, nets.m2d].into_iter().enumerate() {
                    if raised[k] {
                        file.irq(at, net.0);
                    }
                }
            }
        }
    }
}

/// The interrupt lines the blocks of `f` give agent 1: the CTSI's requests, and the MFI's receive and transmit requests
/// on their own lines to vectors 2 and 3 (`ngfxe_ip_upp::mfi`).
#[inline]
pub(crate) fn dsp_lines(f: &Fab) -> ngfxe_emu_core::IrqInputs {
    let mut lines = rhea::dsp_lines(&f.d.ctsi.dsp_requests(), int_line);
    if let Some(l) = f.d.lle.as_deref() {
        if l.mfi.rx_request()
            && let Some(v) = int_line(crate::wiring::MFI_RX_VECTOR)
        {
            lines.set(v, true);
        }
        if l.mfi.tx_request()
            && let Some(v) = int_line(crate::wiring::MFI_TX_VECTOR)
        {
            lines.set(v, true);
        }
    }
    lines
}

/// Brings an idled agent 1 to local time `t`: the repeat's iterations (`ngfxe_cpu_c55x::nopwait`) or the poll's bundles
/// (`ngfxe_cpu_c55x::pollwait`, up to the read's steady end) that start before `t` pass, as its skipped runs would have
/// run them. Returns the poll's port reads for the bus to count.
fn settle(a: &mut LleAgent, t: Time) -> Option<(u16, u64)> {
    a.park?;
    if let Some(p) = a.poll {
        let w = a.agent.core().poll_wait()?;
        let n = a.agent.core_mut().poll_pass(w, t.0.min(p.until));
        return (n != 0).then_some((p.port, n));
    }
    if let Some(w) = a.agent.core().nop_wait() {
        let _ = a.agent.core_mut().nop_pass(w, t.0);
    }
    None
}

/// Hands on the poll wait's hint (`crate::lle::one_fabric::PollHint`) at a run's end: where the machine read `UIFCSTR`
/// (the poll's head), the translator in `a` is told the port (when the codec interface is fitted) and drops its blocks
/// over the head, leaving the poll to the core. Translator state, not machine state.
fn hand_poll(a: &mut LleAgent, f: &mut Fab) {
    let Some(d) = f.dsp.as_deref_mut() else { return };
    let Some(head) = d.poll.seen.take() else { return };
    d.poll.on = true;
    let fitted = f.d.lle.as_deref().is_some_and(|l| !l.codec_unfitted);
    let Some(port) = one_fabric::poll_port(d).filter(|_| fitted) else {
        return;
    };
    if let Some(x) = a.xlat.as_deref_mut() {
        x.poll_port(Some(port), head);
    }
}

/// A stop agent 1's run raised, for the batch to report: any exit but reaching its limit, yielding or its gate
/// closing.
#[inline]
pub(crate) fn agent1_stop(exit: RunExit) -> Option<(AgentId, RunExit)> {
    match exit {
        RunExit::Limit | RunExit::Yield | RunExit::Gated => None,
        e => Some((AgentId(1), e)),
    }
}
