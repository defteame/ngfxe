// SPDX-License-Identifier: MPL-2.0

//! [`Node`] and [`StepNode`] for [`UppNode`].

use ngfxe_subsys_lead3::beside::NearNode as _;

use super::*;

impl Node for UppNode {
    fn agents(&self) -> &[AgentInfo] {
        &self.agents[..self.n_agents]
    }

    fn kind(&self) -> &'static str {
        "upp"
    }

    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        if a.0 != 0 {
            // item 16b: the Lead3 in LLE mode; any other second agent is always gated
            return self.run_lle(limit);
        }
        // one step per call: the machine runs items 17-21 between steps
        let exit = if Time(ticks(self.fab.cx.steps.saturating_add(1))) <= limit.max(Time(TPS)) {
            self.step()
        } else {
            RunExit::Limit
        };
        self.refresh_agents();
        exit
    }

    fn device_phase(&mut self, now: Time) {
        self.fab.cx.now = now.0 / TPS;
        let by = self.step_phase();
        self.refresh_after(by);
    }

    fn next_due(&self) -> Time {
        let f = &self.fab;
        if f.cx.fx.touched() {
            return Time(ticks(f.cx.now));
        }
        if f.st.quiet_until == u64::MAX {
            Time::NEVER
        } else {
            Time(ticks(f.st.quiet_until))
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &self.decls
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        let Some(&s) = self.secs.get(index) else {
            v.fail(ngfxe_emu_core::ResultCode::ErrInval, format!("no section {index}"));
            return;
        };
        // a save sees agent 1 as the interpreter leaves it, so settle the repeated-NOP wait first
        if !v.loading() {
            if self.fab.away {
                v.fail(
                    ngfxe_emu_core::ResultCode::ErrState,
                    // on a processor core of its own (`crate::beside`), where it was
                    format!("section {index}: the DSP is not at home"),
                );
                return;
            }
            self.settle_nops();
        } else if index == 0 {
            // a load begins; whether it holds the optional parts' sections is known at its end
            if let Some(a) = self.fab.d.accline.as_deref_mut() {
                a.loading(false);
            }
            if let Some(s) = self.fab.d.stereo.as_deref_mut() {
                s.loading();
            }
            if let Some(x) = self.fab.d.xbus.as_deref_mut() {
                x.loading(false);
            }
        }
        let f = &mut self.fab;
        match s {
            Sec::Ctx => f.cx.visit(v),
            Sec::Space => SpaceState {
                view: &mut f.view,
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::Upp => UppSection {
                have_uem: true,
                stwire_on: f.d.stwire.is_some(),
                nscratch: f.d.scratch.len() as u32,
                c: &mut f.upp,
            }
            .visit(v),
            Sec::Ctsi => f.d.ctsi.visit(v),
            Sec::CtsiDsp => {
                if let Some(h) = f.d.ctsi.dsp_half_mut() {
                    h.visit(v);
                }
            }
            Sec::Pll(i) => f.d.pll[usize::from(i)].visit(v),
            Sec::Bootrom => BootRomState {
                rom: &mut f.rom,
                image: f.stores.bytes(f.ids.rom),
            }
            .visit(v),
            Sec::Cbus => f.d.uif.cbus.visit(v),
            Sec::Uem => f.d.uem.visit(v),
            Sec::Uemek => {
                if let Some(ek) = f.d.uem.uemek_mut() {
                    ek.visit(v);
                }
            }
            Sec::Uif => f.d.uif.visit(v),
            Sec::UifLines => {
                if let Some(l) = f.d.uif.lines_mut() {
                    l.visit(v);
                }
            }
            Sec::UifWave => {
                if let Some(w) = f.d.wave.as_deref_mut() {
                    w.visit(v);
                }
            }
            Sec::Pup => f.d.pup.visit(v),
            Sec::Stwire => {
                if let Some(w) = f.d.stwire.as_mut() {
                    w.visit(v);
                }
            }
            Sec::Simif => f.d.simif.visit(v),
            Sec::Brain => f.brain.visit(v),
            Sec::Resetpath => f.d.resetpath.visit(v),
            Sec::Accif => f.d.accif.visit(v),
            Sec::AccifLport => {
                if let Some(p) = f.d.accif.wired.as_deref_mut() {
                    p.visit(v);
                }
            }
            Sec::Xbus => {
                if let Some(x) = f.d.xbus.as_deref_mut() {
                    x.visit(v);
                }
            }
            Sec::Ebusc => f.d.ebusc.visit(v),
            Sec::Lead3mmi => f.d.mmi.visit(v),
            Sec::Dspmif => f.d.dspmif.visit(v),
            Sec::Scratch => ScratchSection(&mut f.d.scratch).visit(v),
            Sec::Rhea => {
                if let Some(r) = f.d.rhea.as_deref_mut() {
                    r.latch.visit(v);
                }
            }
            Sec::PllLle(i) => {
                if let Some(l) = f.d.pll[usize::from(i)].lle.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::TestifLle => {
                if let Some(l) = testif_lle_mut(f) {
                    l.visit(v);
                }
            }
            Sec::StiLle => {
                if let Some(l) = f.d.resetpath.sti.lle.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::AccifLle => {
                if let Some(l) = f.d.accif.lle.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::MmiLle => {
                if let Some(l) = f.d.mmi.lle.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::DspmifLle => {
                if let Some(l) = f.d.dspmif.lle.as_deref_mut() {
                    l.visit(v);
                }
            }
            Sec::LleBlock(k) => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    match k {
                        0 => l.coder.visit(v),
                        1 => l.rxm.visit(v),
                        2 => l.scu.visit(v),
                        3 => l.mfi.visit(v),
                        4 => l.cdma.visit(v),
                        5 => l.rhea.visit(v),
                        6 => l.pages[0].visit(v),
                        7 => l.dma.visit(v),
                        k => {
                            if let Some(p) = l.pages.get_mut(usize::from(k - 7)) {
                                p.visit(v);
                            }
                        }
                    }
                }
            }
            Sec::Voice => {
                if let Some(p) = f.d.lle.as_deref_mut().and_then(|l| l.voice.as_deref_mut()) {
                    p.visit(v);
                }
                if let (true, Some(x)) = (v.loading(), f.d.xbus.as_deref_mut()) {
                    x.loading(true);
                }
            }
            #[cfg(feature = "dsp-lle")]
            Sec::CoderUnit => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.coder.unit.visit(v);
                }
            }
            Sec::MfiRx => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.mfi.rx.visit(v);
                }
            }
            Sec::MfiAir => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.air.visit(v);
                }
            }
            Sec::MfiFsm => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.mfi.fsm.visit(v);
                }
            }
            #[cfg(feature = "dsp-lle")]
            Sec::MfiTx => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.mfi.tx.visit(v);
                }
            }
            Sec::MfiCell => {
                if let Some(c) = f.d.lle.as_deref_mut().and_then(|l| l.cell.as_deref_mut()) {
                    c.rx.visit(v);
                    c.tx.visit(v);
                }
            }
            Sec::MfiDelay => {
                if let Some(d) = f.d.lle.as_deref_mut().and_then(|l| l.rx_delay.as_deref_mut()) {
                    d.visit(v);
                    if v.loading() {
                        d.loading();
                    }
                }
            }
            Sec::NetAir => {
                let d = &mut f.d;
                if let Some(c) = d.lle.as_deref_mut().and_then(|l| l.cell.as_deref_mut()) {
                    c.bts.visit_with(&mut *d.net, v);
                }
            }
            Sec::RfDie => {
                if let Some(d) = f.d.lle.as_deref_mut().and_then(|l| l.rf.die.as_deref_mut()) {
                    d.visit(v);
                }
            }
            Sec::UemDbus => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.rf.dbus.visit(v);
                }
            }
            Sec::RfNet => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.rf.net.visit(v);
                }
            }
            Sec::UifCodec => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.codec.visit(v);
                }
            }
            Sec::MdiSm => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.sm.visit(v);
                }
            }
            Sec::MdiIrq => {
                if let Some(l) = f.d.lle.as_deref_mut() {
                    l.irq.visit(v);
                }
            }
            Sec::Lead3 => {
                if let Some(a) = self.lle.as_deref_mut() {
                    Visit::visit(a.agent.core_mut(), v);
                }
            }
            Sec::Lead3Agent => {
                if let Some(a) = self.lle.as_deref_mut() {
                    a.agent.visit(v);
                }
            }
            Sec::Nor => NorSection {
                att: &mut f.d.nor,
                stores: &mut f.stores,
            }
            .visit(v),
            Sec::DspSpace => match f.dsp.as_deref_mut() {
                Some(d) => one_fabric::DspSpaceSection {
                    dsp: d,
                    banks: f.d.banks.as_deref_mut(),
                    stores: &mut f.stores,
                }
                .visit(v),
                None => v.fail(
                    ngfxe_emu_core::ResultCode::ErrState,
                    format!("{}: no one fabric", v.section()),
                ),
            },
            Sec::DspIo => match f.dsp.as_deref_mut() {
                Some(d) => one_fabric::DspIoSection {
                    dsp: d,
                    stores: &mut f.stores,
                }
                .visit(v),
                None => v.fail(
                    ngfxe_emu_core::ResultCode::ErrState,
                    format!("{}: no one fabric", v.section()),
                ),
            },
            Sec::Lcd => {
                if let Some(l) = f.d.lcd.as_mut() {
                    l.visit(v);
                }
            }
            Sec::Camera => {
                if let Some(c) = f.d.cam.as_mut() {
                    c.visit(v);
                }
            }
            Sec::Battery => {
                if let Some(b) = f.d.battery.as_mut() {
                    b.visit(v);
                }
            }
            Sec::SimCard => {
                if let Some(c) = f.d.card.as_mut() {
                    c.engine_mut().visit(v);
                }
            }
            Sec::MiniSim => {
                if let Some(c) = f.d.card.as_mut() {
                    c.backend_mut().visit(v);
                }
            }
            Sec::Cover => {
                if let Some(c) = f.d.cover.as_mut() {
                    c.visit(v);
                }
            }
            Sec::AccLine => {
                if let Some(a) = f.d.accline.as_mut() {
                    a.visit(v);
                    if v.loading() {
                        a.loading(true);
                    }
                }
            }
            Sec::HeadsetAmp => {
                if let Some(a) = f.d.stereo.as_deref_mut().and_then(|s| s.amp.as_mut()) {
                    a.visit(v);
                }
            }
            Sec::Magic => {
                if let Some(m) = f.d.magic.as_mut() {
                    m.visit(v);
                }
            }
            Sec::Zocus => {
                if let Some(z) = f.d.gauge.as_mut() {
                    z.visit(v);
                }
            }
            Sec::Tuner => match f.d.tuner.as_mut().map(|part| &mut part.tuner) {
                Some(crate::ports::FmTuner::Tea5757 { tuner, .. }) => tuner.visit(v),
                Some(crate::ports::FmTuner::Tea5767(tuner)) => tuner.chip.visit(v),
                None => {}
            },
            Sec::TunerBus => {
                if let Some(crate::ports::FmTuner::Tea5767(tuner)) = f.d.tuner.as_mut().map(|part| &mut part.tuner) {
                    tuner.bus.visit(v);
                }
            }
            Sec::Mdi => f.d.mdi.visit(v),
            Sec::Dsp => MailboxModel::visit(&mut f.d.dsp, v),
            Sec::Net(key) => f.d.net.visit_section(key, v),
            Sec::Osmo => {
                if let Some(o) = f.d.osmo.as_mut() {
                    o.visit(v);
                }
            }
            Sec::Polldet => f.obs.poll.visit(v),
            Sec::Panic => f.panic.visit(v),
            Sec::Audio => f.d.audio.visit(v),
            Sec::AudioSide => {
                if let Some(s) = f.d.stereo.as_deref_mut() {
                    s.side.visit(v);
                }
            }
            Sec::Outputs => f.d.outputs.visit(v),
            Sec::Power => f.power.visit(v),
            Sec::Cpu => Processor::visit(&mut self.cpu, v),
        }
    }

    fn gone_sections(&self) -> Vec<(u8, Leaf)> {
        let mut out = Vec::new();
        self.fab.d.net.gone_sections(&mut out);
        out
    }

    fn visit_gone(&mut self, key: u8, v: &mut dyn Visitor) {
        self.fab.d.net.visit_gone(key, v);
    }

    fn settle(&mut self) {
        self.beside_home();
    }

    fn keep_whole(&mut self, on: bool) {
        self.beside_stays(on);
    }

    fn loaded(&mut self) {
        self.beside_forget();
        // a restore starts the step's caches from zero
        self.fab.st = StepCache::default();
        // no waiting loop parked: its record belongs to the run before the restore
        self.mcu_wait_end();
        // no repeated-NOP gate: the saved core was settled
        if let Some(a) = self.lle.as_deref_mut() {
            a.park = None;
            a.poll = None;
        }
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.nop_park = u64::MAX;
            // the poll hint restarts: the translator drops the poll rule until the polled port is read again
            d.poll = one_fabric::PollHint::default();
        }
        if let Some(x) = self.lle.as_deref_mut().and_then(|a| a.xlat.as_deref_mut()) {
            x.poll_port(None, 0);
        }
        // one fabric: any store may have changed under the pre-decoded code
        self.fab.owe_all_code();
        // the MCU translator's blocks kept across it run before its start (`crate::mcu_xlat`)
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.loaded();
        }
        self.fab.panic.restarts.forget();
        self.cpu.set_steps(self.fab.cx.steps);
        self.cpu.settle(&mut self.fab);
        // LLE mode: the lines back to the core; the tap stands at the restored cursors
        if let Some(a) = self.lle.as_deref_mut() {
            a.agent.loaded();
        }
        {
            let f = &mut *self.fab;
            if let Some(t) = f.tap.as_deref_mut() {
                t.restand(f.stores.bytes(f.ids.mdi));
            }
        }
        // the lights, recomputed from the GenIO latches and the UEM's registers
        {
            let d = &mut self.fab.d;
            d.outputs.loaded(&d.pup, &d.uem);
        }
        // a snapshot without the receive delay line's section: the line empty (`crate::lle::air::RxDelay::loaded`)
        if let Some(d) = self.fab.d.lle.as_deref_mut().and_then(|l| l.rx_delay.as_deref_mut()) {
            d.loaded();
        }
        // a snapshot without the accessory line's section: set the line up empty (`crate::accline`)
        {
            let now = self.fab.cx.now;
            let d = &mut self.fab.d;
            if let Some(a) = d.accline.as_deref_mut()
                && !a.take_loaded()
            {
                let on = a.vout().on(&d.pup, &d.uem);
                a.restored_without(&mut d.pup.reg, on, now);
            }
        }
        // a snapshot without a stereo headset's amplifier or second mixer (`crate::headset`)
        {
            let d = &mut self.fab.d;
            if let Some(s) = d.stereo.as_deref_mut() {
                s.loaded(&d.pup, &d.audio);
            }
        }
        // a snapshot from before the voice bus: its serial port goes on from its page's latches (`crate::xbus`)
        {
            let now = self.fab.cx.now;
            let d = &mut self.fab.d;
            if let (Some(x), Some(l)) = (d.xbus.as_deref_mut(), d.lle.as_deref_mut()) {
                x.loaded(l, now);
            }
        }
        // the probes count from the restored clock; --swi-log restarts at the CPU's SWI count
        let (now, steps) = (self.fab.cx.now, self.fab.cx.steps);
        self.fab.obs.probe.set_clock(now, steps);
        if self.fab.swi.is_some() {
            self.fab.swi = Some(SwiLog::new(self.cpu.binding().n_swi));
        }
        self.refresh_agents();
    }

    // drained several times a step, almost always empty: the test inline, the drain out of line (inlined whole, its
    // frame saved eight registers per call)
    #[inline]
    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        if !self.fab.d.lines.is_empty() || self.fab.cx.fx.has_diags() {
            self.take_diags_out(out);
        }
    }

    fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        crate::xbus::sends(&mut self.fab.d, out);
    }

    fn deliver(&mut self, port: PortId, item: LinkItem) {
        self.link_in(port, item);
    }

    fn machine_sections_at(&self) -> usize {
        self.secs.iter().position(|s| *s == Sec::Cpu).unwrap_or(self.secs.len())
    }
}

impl StepNode for UppNode {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.fab.cx.steps,
            now: Time(ticks(self.fab.cx.now)),
        }
    }

    fn run_plain(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        match a.0 {
            0 => self.plain_batch(until_step, events),
            // LLE mode's DSP-only batch, MCU gated (crate::dsp_batch)
            1 if self.dsp_batch => self.dsp_batch(until_step, events),
            _ => Plain::default(),
        }
    }

    /// In LLE mode, unless [`UppNode::set_interleave`] turned it off, the plain batch runs agent 1's item 16b each step
    /// (`crate::plain`); otherwise the machine keeps the general step while another agent runs.
    fn plain_interleaves(&self) -> bool {
        self.interleave && self.lle.is_some()
    }

    fn end_quiet(&mut self, lines_stale: bool) {
        self.fab.st.quiet_until = 0;
        self.fab.st.others_due = 0;
        if lines_stale {
            self.fab.st.lines_fresh = false;
        }
    }

    fn may_sleep(&self) -> bool {
        let f = &self.fab;
        // --lstrace looks at every step
        if f.lst1.is_some() {
            return false;
        }
        let c = &f.d.ctsi;
        if c.mcu_clock_on() || f.cx.fx.touched() || c.irq_active() || c.fiq_active() {
            return false;
        }
        let zpc = self.cpu.exec_pc();
        let i = i32::from(self.cpu.cpsr() & ngfxe_cpu_arm::psr::I != 0);
        !(f.obs.poll.awake()
            || f.panic.at(zpc)
            || in_rom(zpc)
            || (f.sw.watch_pc != 0 && !f.run.watch_hit && zpc == f.sw.watch_pc)
            || (f.sw.irq_deliver && f.run.i_prev >= 0 && f.run.i_prev != i))
    }

    fn jump(&mut self, k: u64, why: Jump) {
        let f = &mut self.fab;
        f.cx.steps = f.cx.steps.wrapping_add(k);
        f.cx.now = f.cx.now.wrapping_add(k);
        self.cpu.set_steps(f.cx.steps);
        if why == Jump::Sleep && f.sw.irq_deliver {
            f.run.i_prev = i32::from(self.cpu.cpsr() & ngfxe_cpu_arm::psr::I != 0);
        }
        // only the time moved
        self.refresh_after(Moved::Edges);
    }

    fn next_general_step(&self, from: u64) -> Option<u64> {
        self.fab.run.guard.next(from)
    }

    fn event_names(&self) -> &[&'static str] {
        &EVENTS
    }

    fn event_now(&self, ev: u16) -> bool {
        let f = &self.fab;
        match ev {
            1 => f.d.nor.nor.op == nor::die::op::ERASE,
            2 => f.d.nor.nor.op == nor::die::op::PROGRAM,
            3 => f.brain.dma[0].active || f.brain.dma[1].active,
            4 => !f.power.on,
            5 => f.d.net.call_active(),
            _ => true,
        }
    }

    fn powered(&self) -> bool {
        self.fab.power.on
    }

    fn power_mode(&self) -> PowerMode {
        self.fab.d.uem.power_state()
    }

    fn power_wake(&self) -> PowerWake {
        self.fab.d.uem.power_wake(self.fab.cx.now, ticks)
    }

    fn off_tick(&mut self) -> Option<&'static str> {
        self.beside_home();
        let f = &mut self.fab;
        f.d.uem.tick_rtc(&mut f.cx);
        f.drain();
        let released = {
            let d = &mut f.d;
            let mut peers = uem_peers!(d, None);
            d.uem.power_tick(&mut f.cx, &mut peers)
        };
        f.drain();
        let cause = f.d.uem.on_cause_str();
        let out = if released {
            self.power_on();
            self.lst1_event(b'Q');
            Some(cause)
        } else {
            None
        };
        self.refresh_agents();
        out
    }

    fn power_off(&mut self) -> PowerNote {
        self.beside_home();
        let f = &mut self.fab;
        f.power.on = false;
        f.power.off_since = f.cx.now;
        f.power.n_power_offs += 1;
        if let Some(l) = f.d.lcd.as_mut() {
            l.reset(ResetKind::PowerOn);
        }
        if let Some(c) = f.d.cam.as_mut() {
            c.ce(false);
        }
        f.dsp_silence();
        let note = PowerNote {
            off_cause: f.d.uem.off_cause_str(),
            on_cause: f.d.uem.on_cause_str(),
        };
        self.refresh_agents();
        note
    }

    fn watchdog_starvations(&self) -> u64 {
        self.fab.d.uem.n_wd_starvations
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        if !self.fab.d.resetpath.latch.pending {
            return None;
        }
        self.beside_home();
        let ev = self.fab.d.resetpath.latch.take()?;
        self.power_upp_reset(ev.code);
        self.lst1_event(b'Q');
        self.fab.power.n_sw_resets += 1;
        self.refresh_agents();
        Some(ResetNote {
            what: reset_latch::code_str(ev.code),
            pc: u64::from(ev.pc),
            reason: ev.reason_known.then(|| (ev.reason, panic::ftd_reason_str(ev.reason))),
        })
    }

    fn tail_observe(&mut self) {
        let pc = self.cpu.exec_pc();
        if in_rom(pc) {
            let f = &mut self.fab;
            let _ = f.rom.observe(pc, &mut f.cx.fx);
        }
    }

    fn take_stop(&mut self) -> Option<String> {
        let f = &mut self.fab;
        let a = *f.cx.fx.pending_abort()?;
        let _ = f.cx.fx.take_abort();
        Some(a.stop_line(f.cx.steps))
    }

    fn visit_runner_part(&mut self, v: &mut dyn Visitor) {
        self.fab.run.visit(v);
    }

    fn device_phase_forced(&mut self, now: Time) {
        // restore the step's caches: a forced phase that changes nothing (the audit checks this) leaves the quiet
        // window and cached lines as they were
        let st = self.fab.st;
        self.fab.cx.now = now.0 / TPS;
        self.fab.device_phase(true);
        self.fab.st = st;
        self.refresh_agents();
    }
}
