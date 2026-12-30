// SPDX-License-Identifier: MPL-2.0

//! The device phase (item 18, `docs/architecture/machine.md#the-step`) and the models' dues ([`Fab::each_due`],
//! [`DueModel`]).

use super::*;
use crate::census::{DueModel, RunWhy};

/// What a device phase may have moved, for the runner's looks after it.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Moved {
    /// Anything.
    Any,
    /// Input edges the CTSI took, none of its outputs.
    Edges,
    /// One unit of the screen refresh: BRAIN's channel, the UIF's data register and the panel, nothing the DSP's inputs
    /// or a line hangs on.
    Unit,
}

impl Fab {
    /// The device phase at the context's `now`: nothing inside the quiet window with nothing touched (unless `forced`,
    /// audit mode). Returns what it may have moved.
    pub(crate) fn device_phase(&mut self, forced: bool) -> Moved {
        let now = self.cx.now;
        if !forced && now < self.st.quiet_until && !self.cx.fx.touched() {
            return Moved::Any;
        }
        self.device_phases += 1;
        if !forced && let Some(moved) = self.ctsi_only_phase(now).or_else(|| self.lcd_only_phase(now)) {
            return moved;
        }
        // the run census: the model whose due this phase served
        self.runs.phase = if self.runs.on && !self.cx.fx.touched() {
            self.due_model(now)
        } else {
            RunWhy::Cut
        };
        self.chipset_tick(now);
        self.lle_phase(now);
        self.phase_end();
        Moved::Any
    }

    /// The DSP's tick (in LLE mode the DSP runs in item 16b), then LLE mode's blocks.
    fn lle_phase(&mut self, now: u64) {
        self.dsp_tick(now);
        // LLE mode's blocks: the MDI state machines, the MFI's receive path, the codec interface, the megacell's DMA
        self.radio_phase(now);
        if let Some(l) = self.d.lle.as_deref_mut() {
            // the codec control in AudioCtrlR's layout (the UEM's register, a UEMEK's device 2)
            let uem_audio = self.d.uem.codec_control();
            let level = crate::sounds::level_q16(self.d.speaker_amp, &self.d.pup);
            // the volume the phone's writes set, against its defaults
            let gain = ngfxe_pmic_uem::level::volume_q16(&self.d.volume, self.d.uem.sound_out());
            let wave = self.d.wave.as_deref_mut();
            l.codec_tick(
                now,
                uem_audio,
                gain,
                level,
                &self.d.mic,
                &mut self.d.audio,
                wave,
                &mut self.cx.fx,
            );
            // the voice bus, on a board with one
            if let (Some(p), Some(x)) = (l.voice.as_deref_mut(), self.d.xbus.as_deref_mut()) {
                x.voice_frames(p, now);
            }
            self.drain();
            // the megacell's DMA: the transfers that ended
            self.dma_tick(now);
            self.drain();
        }
    }

    /// The MDI's state machines and the radio's blocks at `now`: the scheduled frames, the receive and transmit paths,
    /// the network. All of them go with the DSP where it runs on a core of its own ([`crate::second`]).
    #[inline(always)]
    pub(crate) fn radio_phase(&mut self, now: u64) {
        if let Some(l) = self.d.lle.as_deref_mut() {
            // the SCU's scheduled frame at each SCSBFTCR match this step, before the DSP's handler loads the next
            for _ in 0..self.d.ctsi.take_scsb_matches() {
                l.scheduled_frame(now, &mut self.cx.fx);
            }
            l.look(self.stores.bytes(self.ids.mdi), &mut self.cx.fx);
            let c = &self.d.ctsi;
            let enabled = c.dsp_half().is_some_and(|h| h.rtc & ctsi::dsp::RTC_RX != 0);
            let strobes = c
                .tdma_outputs()
                .map_or(0, |(_, p)| p[usize::from(ctsi::tdma::PULSE_RX)]);
            // the CTSI's TX line: the TX FSM sees its edges before the FSMs' entries due by now run
            let tx = c
                .tdma_outputs()
                .is_some_and(|(lines, _)| lines & (1 << ctsi::tdma::LINE_TX) != 0);
            let tx_enabled = c.dsp_half().is_some_and(|h| h.rtc & ctsi::dsp::RTC_TX != 0);
            l.tx_line(now, tx);
            // with the network on, the cell's frames at the network's due time
            let net = l.cell.is_some().then_some(&mut *self.d.net);
            l.rx(now, enabled, strobes, net, &mut self.cx.fx);
            // the MFI's transmit side: a closed window's burst goes to the network
            let net = l.cell.is_some().then_some((&mut *self.d.net, &mut self.cx.fx));
            l.tx(now, tx, tx_enabled, net);
            // the CTSI's TX window into the UEM's burst sample (crate::lle::rf)
            l.rf.tx(tx, now, &mut self.d.uem);
        }
    }

    /// The device phase's end: the scheduler's events due, the quiet window found again.
    fn phase_end(&mut self) {
        self.run_due();
        let _ = self.cx.fx.take_touched();
        self.st.lines_fresh = false;
        self.st.quiet_until = self.tick_due();
        self.take_trace();
    }

    /// A device phase only the CTSI is due at (LLE mode; in a call, mostly the sleep clock's 32 kHz edge): nothing
    /// touched and every other model's due past `now` ([`StepCache::others_due`]). A model ticked before its due
    /// changes nothing while its inputs are unchanged (the contract's rules 1 and 2), so the CTSI ticks alone. If it
    /// changed no output another model or an agent reads and raised, printed or traced nothing, the phase ends there;
    /// otherwise the rest of the phase runs. `None` when this is no such phase.
    fn ctsi_only_phase(&mut self, now: u64) -> Option<Moved> {
        if self.cx.fx.touched()
            || now < self.st.quiet_until
            || self.st.others_due <= now
            || self.d.lle.is_none()
            || !matches!(self.d.dsp, crate::slot::DspSlot::Lle)
        {
            return None;
        }
        let before = self.d.ctsi.ticked();
        self.ctsi_tick(now);
        if self.d.ctsi.ticked() != before || self.cx.fx.touched() || !self.nothing_pending() {
            // the rest of the order after the CTSI's tick
            self.runs.phase = RunWhy::CtsiMoved;
            self.chipset_after_ctsi(now);
            self.lle_phase(now);
            self.phase_end();
            return Some(Moved::Any);
        }
        // no scheduler event is due (the others' due includes it) and nothing else ran, so only the CTSI's due is
        // found again
        self.runs.phase = RunWhy::CtsiQuiet;
        self.st.lines_fresh = false;
        self.st.quiet_until = self
            .st
            .others_due
            .min(self.d.ctsi.tick_due().saturating_add(self.ctsi_due_late));
        self.take_trace();
        Some(Moved::Edges)
    }

    /// A device phase only a unit of the screen refresh is due at (one a byte-time while a frame goes to the panel):
    /// BRAIN's channel 0 sends the LCD's data register its next byte or halfword, channel 1 is idle, nothing is touched
    /// and every other model's due is past `now` ([`StepCache::rest_due`]; the CTSI's and agent 1's wait's are asked
    /// here). As in [`Fab::ctsi_only_phase`] the others' ticks would change nothing, the HLE's in its mode too, so BRAIN
    /// ticks alone, and only its due is found again: the unit moves the channel, the data register and the panel, which
    /// no other due asks. If it raised, printed or noted anything, the rest of the phase runs. `None` when this is no
    /// such phase; the transfer's last unit, whose completion raises the channel's line, is none. Nor is any while
    /// `Shadow`'s predictor follows every phase, or the HLE's transcript (LLE mode's tap brackets agent 1 alone). Behind
    /// the quiet phases' switch (`crate::phases`).
    fn lcd_only_phase(&mut self, now: u64) -> Option<Moved> {
        let c0 = &self.brain.dma[0];
        if !(c0.active && c0.to_io && c0.io == LCDTDR)
            || self.brain.dma[1].active
            || c0.total.saturating_sub(c0.done) <= 1
            || !self.qp.on
            || self.cx.fx.touched()
            || !self.nothing_pending()
            || self.st.others_due == 0
            || self.st.rest_due <= now
            || self.d.uif.byte_ticks == 0
            || self.d.uif.lcd_dreq_due(c0.start) > now
            || matches!(self.d.dsp, crate::slot::DspSlot::Shadow(_))
            || (self.tap.is_some() && !matches!(self.d.dsp, crate::slot::DspSlot::Lle))
        {
            return None;
        }
        let ctsi = self.d.ctsi.tick_due().saturating_add(self.ctsi_due_late);
        let wait = self.dsp.as_deref().map_or(u64::MAX, |d| d.nop_park);
        if ctsi.min(wait) <= now {
            return None;
        }
        let (done, irqs) = (c0.done, self.d.ctsi.commands());
        self.runs.phase = if self.runs.on {
            RunWhy::Phase(DueModel::Brain)
        } else {
            RunWhy::Cut
        };
        self.brain_tick(now);
        self.drain();
        let c0 = &self.brain.dma[0];
        if !c0.active || c0.done != done.wrapping_add(1) || self.d.ctsi.commands() != irqs || !self.nothing_pending() {
            // the rest of the order after BRAIN's tick
            self.chipset_after_brain(now);
            self.lle_phase(now);
            self.phase_end();
            return Some(Moved::Any);
        }
        self.qp.stats.lcd_alone += 1;
        // the mark of the unit's own access
        let _ = self.cx.fx.take_touched();
        let others = self.st.rest_due.min(wait).min(self.brain_due());
        self.st.others_due = others;
        self.st.quiet_until = others.min(ctsi);
        self.take_trace();
        Some(Moved::Unit)
    }

    /// The CTSI's tick at `now` (only the DSP's registered event bound), then a drain.
    #[inline(always)]
    pub(crate) fn ctsi_tick(&mut self, now: u64) {
        let serial_compares = self.d.ctsi.serial_compares();
        {
            let mut ports = ctsi::Ports {
                ack: (),
                sim_clock: (),
                regevent: DspEvent(&mut self.d.dsp),
                resetpath: (),
            };
            self.d.ctsi.tick(now, &mut self.cx.fx, &mut ports);
        }
        self.d.after_ctsi_serial_compare(serial_compares, now, &mut self.cx.fx);
        self.drain();
    }

    /// The SoC blocks' tick in the documented order. Every raise is applied before the next model, except inside the
    /// CBUS retirement's and the DMA units' brackets.
    fn chipset_tick(&mut self, now: u64) {
        for p in &mut self.d.pll {
            p.tick(now);
        }
        self.ctsi_tick(now);
        self.chipset_after_ctsi(now);
    }

    /// [`Fab::chipset_tick`] after the CTSI's tick.
    fn chipset_after_ctsi(&mut self, now: u64) {
        self.d.uem.tick_rtc(&mut self.cx);
        self.drain();
        self.d.uem.tick_charger(&mut self.cx);
        self.drain();
        self.d.uem.tick_adc(&mut self.cx);
        self.drain();
        let line_taken = self.d.line_taken();
        {
            let d = &mut self.d;
            let mut target = UemOnCbus {
                uem: &mut d.uem,
                ports: uem_peers!(d, self.obs.probe.get_mut()),
                magic: d.magic.as_deref_mut(),
                gauge: d.gauge.as_deref_mut(),
            };
            let mut sink = Fabric {
                ctsi: &mut d.ctsi,
                view: &mut self.view,
                lines: &mut d.lines,
            };
            d.uif.cbus.tick(&mut self.cx, &mut sink, now, &mut target);
        }
        if let Some(a) = self.d.accline.as_deref()
            && a.given_back(line_taken, &self.d.uem)
        {
            self.d.uem.accessory_line_event(&mut self.cx);
        }
        // a retired read's `--uem-log` line: nothing prints between the UEM's observer and here
        self.obs.probe.flush(&mut self.cx.fx);
        self.drain();
        {
            let mut cam = self.d.cam.as_mut().map(Camera);
            self.d.uif.tick(&mut self.cx.fx, now, cam.as_mut());
        }
        self.drain();
        // before BRAIN, whose units answer the frame's request
        self.wave_tick(now);
        self.brain_tick(now);
        self.drain();
        self.chipset_after_brain(now);
    }

    /// [`Fab::chipset_after_ctsi`] after BRAIN's tick.
    fn chipset_after_brain(&mut self, now: u64) {
        self.d.accif.tick(&mut self.cx.fx, now);
        self.drain();
        // the accessory line's engine, where an identified accessory is fitted
        if let Some(a) = self.d.accline.as_deref_mut() {
            a.tick(now, &mut self.cx.fx);
            self.drain();
        }
    }

    /// The frames of the MCU's sound that ended by `now`, on a die whose main processor sends it: a full clip goes to
    /// the mixer's `dsp` source, as the DSP's words do ([`crate::lle::LleDevs::codec_tick`]).
    fn wave_tick(&mut self, now: u64) {
        let level = crate::sounds::level_q16(self.d.speaker_amp, &self.d.pup);
        let d = &mut *self.d;
        let Some(w) = d.wave.as_deref_mut() else { return };
        // the volume the phone's writes set, against its defaults
        let gain = ngfxe_pmic_uem::level::volume_q16(&d.volume, d.uem.sound_out());
        while w.due() <= now {
            let at = w.due();
            if let Some(mut clip) = w.end_frame(d.uem.codec_control() & ngfxe_pmic_uem::audio::CODEC_ON != 0) {
                ngfxe_pmic_uem::level::scale(&mut clip, gain);
                crate::sounds::louder(&mut clip, level);
                // a full queue refuses and counts the clip
                let _ = d.audio.pcm(
                    crate::build::DSP_SOURCE,
                    at,
                    ngfxe_ip_upp::uif::codec::OUT_RATE_HZ,
                    &clip,
                );
            }
        }
    }

    /// BRAIN's units through the space, pc 0, DMA.
    fn brain_tick(&mut self, now: u64) {
        let ac = AccessCtx {
            master: crate::masters::BRAIN_DMA,
            origin: Origin::default(),
            attrs: AccessAttrs::DMA,
            time: Time(crate::node::ticks(now)),
        };
        let mut devs = DmaDevs { d: &mut self.d };
        let mut bus = Bus {
            views: slice::from_mut(&mut self.view),
            view: 0,
            stores: &mut self.stores,
            devs: &mut devs,
            ctx: &mut self.cx,
            obs: &mut self.obs,
        };
        let mut port = DmaPort {
            port: MasterPort { bus: &mut bus, ac },
            now,
            wrote: (0, 0),
        };
        self.brain.tick(&mut port);
        let (lo, hi) = port.wrote;
        self.code_wrote(lo, hi);
    }

    /// The DSP's tick, bracketed by the MDI tap while a transcript is written. LLE mode's DSP runs in item 16b;
    /// `Shadow`'s predictor is brought to `now` here ([`crate::lle::shadow`]).
    fn dsp_tick(&mut self, now: u64) {
        match self.d.dsp {
            crate::slot::DspSlot::Lle => return,
            crate::slot::DspSlot::Shadow(_) => {
                self.shadow_dspmif(now);
                self.dsp_tick_ports(now);
                return;
            }
            _ => {}
        }
        if let Some(t) = self.tap.as_deref_mut() {
            t.before(self.stores.bytes(self.ids.mdi), now, &mut self.cx.fx, None);
        }
        self.dsp_tick_ports(now);
        if let Some(t) = self.tap.as_deref_mut() {
            t.after(self.stores.bytes(self.ids.mdi), now, &mut self.cx.fx, None);
        }
    }

    /// The MDI tap around agent 1's run at `at` (item 16b): before it, the rings the MCU reset; after it (`after`), the
    /// records the DSP took and posted. Behind `Shadow` each also feeds the predictor and the comparator.
    pub(crate) fn tap_bracket(&mut self, at: u64, after: bool) {
        if !after {
            self.shadow_dspmif(at);
        }
        let Some(t) = self.tap.as_deref_mut() else { return };
        let d = &mut *self.d;
        let sssr = d.ctsi.sssr;
        let Some((ram, others)) = self.stores.split_mut(self.ids.mdi) else {
            return;
        };
        let ram: &[u8] = ram;
        let lend = ShadowLend::new(sssr, &self.view, others, &d.mic, at);
        let reads = lend.reads();
        // the slot as an LLE-mode part (nothing of it is compiled in a build without LLE mode)
        let mut feed = match &mut d.dsp {
            crate::slot::DspSlot::Shadow(slot) => Some(crate::lle::ShadowFeed { slot, reads: &reads }),
            _ => None,
        };
        if after {
            t.after(ram, at, &mut self.cx.fx, feed.as_mut());
        } else {
            t.before(ram, at, &mut self.cx.fx, feed.as_mut());
        }
    }

    /// Feeds `Shadow`'s slot the MCU's DSPMIF control writes since it last looked, from DSPMIF's per-register write
    /// counts (in LLE mode DSPMIF calls no hook).
    fn shadow_dspmif(&mut self, now: u64) {
        let d = &mut *self.d;
        if !matches!(d.dsp, crate::slot::DspSlot::Shadow(_)) {
            return;
        }
        let sssr = d.ctsi.sssr;
        let Some((_, others)) = self.stores.split_mut(self.ids.mdi) else {
            return;
        };
        let lend = ShadowLend::new(sssr, &self.view, others, &d.mic, now);
        let reads = lend.reads();
        let (n_wr, reg) = (d.dspmif.n_wr, d.dspmif.reg);
        if let crate::slot::DspSlot::Shadow(s) = &mut d.dsp {
            s.hear_dspmif(&n_wr, &reg, now, &reads);
        }
    }

    /// [`Fab::dsp_tick`]'s tick itself.
    fn dsp_tick_ports(&mut self, now: u64) {
        self.with_dsp_ports(now, |dsp, p| dsp.tick(now, p));
    }

    /// The scheduler's due events, with the machine's callbacks.
    fn run_due(&mut self) {
        let d = &mut self.d;
        let _ = self.cx.run_due(|cx, e| {
            if e.cb == crate::wiring::CB_UEM_WDOG {
                if e.ctx_id == 0 {
                    let mut peers = uem_peers!(d, None);
                    d.uem.wdog_service(cx, &mut peers);
                }
            } else if e.cb == crate::wiring::CB_SIMIF {
                let mut k = d.card.as_deref_mut().map(Contacts);
                d.simif.event(cx, e.ctx_id, k.as_mut());
            } else {
                // the CBUS master's completion: a time barrier whose callback is empty
                debug_assert_eq!(e.cb, crate::wiring::CB_CBUS);
            }
        });
        self.drain();
    }

    /// Hands `f` each model's due ([`DueModel`]) in a fixed order until it breaks; the CTSI's includes its lateness.
    /// Only asks; nothing moves.
    #[inline(always)]
    fn each_due(&mut self, mut f: impl FnMut(DueModel, u64) -> ControlFlow<()>) -> ControlFlow<()> {
        let d = &self.d;
        for p in &d.pll {
            f(DueModel::Pll, p.tick_due())?;
        }
        f(DueModel::Ctsi, d.ctsi.tick_due().saturating_add(self.ctsi_due_late))?;
        f(DueModel::Uem, d.uem.tick_due())?;
        f(DueModel::Cbus, d.uif.cbus.tick_due(self.cx.fx.in_callback()))?;
        {
            let cam = d.cam.as_ref().map(CamDue);
            f(DueModel::Uif, d.uif.tick_due(cam.as_ref()))?;
        }
        // the MCU's sound, on a die whose main processor sends it
        if let Some(w) = d.wave.as_deref() {
            f(DueModel::Wave, w.due())?;
        }
        f(DueModel::Brain, self.brain.tick_due(Some(&Lines { d })))?;
        f(DueModel::Accif, d.accif.tick_due())?;
        // LLE mode's receive path, codec interface and megacell DMA
        if let Some(l) = d.lle.as_deref() {
            f(DueModel::Rx, l.rx_due())?;
            f(DueModel::Codec, l.codec_due())?;
            f(DueModel::Dma, l.dma_due())?;
            if let Some(p) = l.voice.as_deref() {
                f(DueModel::Voice, p.due())?;
            }
            // agent 1 parked by the repeated-NOP wait (`crate::lle`)
            f(DueModel::NopPark, self.dsp.as_deref().map_or(u64::MAX, |d| d.nop_park))?;
        }
        let sys = self.d.ctsi.sssr;
        if let Some((ram, _)) = self.stores.split_mut(self.d.mdi_store) {
            let mdi = MdiRam {
                win: &mut self.d.mdi,
                ram,
            };
            f(DueModel::Slot, self.d.dsp.tick_due(&mdi, Some(sys)))?;
        }
        f(DueModel::Sched, self.cx.sched.next())?;
        // the accessory line's engine, where an identified accessory is fitted
        f(
            DueModel::AccLine,
            self.d
                .accline
                .as_deref()
                .map_or(u64::MAX, crate::accline::AccLineFit::due),
        )
    }

    /// The earliest of [`Fab::each_due`]'s dues; the earliest but the CTSI's goes to [`StepCache::others_due`], and
    /// but BRAIN's and agent 1's wait's too to [`StepCache::rest_due`]. Always inlined: with two callers it would
    /// otherwise be a call at every device phase.
    #[inline(always)]
    pub(crate) fn tick_due(&mut self) -> u64 {
        let (mut rest, mut own, mut ctsi) = (u64::MAX, u64::MAX, u64::MAX);
        let _ = self.each_due(|model, due| {
            match model {
                DueModel::Ctsi => ctsi = due,
                DueModel::Brain | DueModel::NopPark => own = own.min(due),
                _ => rest = rest.min(due),
            }
            ControlFlow::Continue(())
        });
        let others = rest.min(own);
        self.st.rest_due = rest;
        self.st.others_due = others;
        others.min(ctsi)
    }

    /// BRAIN's due. Nothing moves.
    pub(crate) fn brain_due(&self) -> u64 {
        self.brain.tick_due(Some(&Lines { d: &self.d }))
    }

    /// The repeated-NOP wait's end `end` (`crate::lle`) is a due too: the quiet window, and its end without the DSP's
    /// due where that cut it ([`Fab::cut`]), and the others' due end there at the latest.
    pub(crate) fn nop_due(&mut self, end: u64) {
        if self.split && self.st.quiet_until == self.cut.0 {
            self.cut.1 = self.cut.1.min(end);
        }
        self.st.quiet_until = self.st.quiet_until.min(end);
        self.st.others_due = self.st.others_due.min(end);
    }

    /// Drops the repeated-NOP wait's due (`crate::lle`) as agent 1 is released. A quiet window or others' due the park
    /// lowered is found again from the models' dues, so the horizon is what it would be without the park; a window a
    /// runner ended (0) stays ended.
    pub(crate) fn drop_nop_due(&mut self) {
        let Some(end) = self
            .dsp
            .as_deref_mut()
            .map(|d| core::mem::replace(&mut d.nop_park, u64::MAX))
        else {
            return;
        };
        if end == u64::MAX || (self.st.quiet_until != end && self.st.others_due != end) {
            return;
        }
        let (quiet, others) = (self.st.quiet_until, self.st.others_due);
        let due = self.tick_due();
        if quiet == end {
            self.st.quiet_until = due;
            self.cut = (u64::MAX, u64::MAX);
        }
        if others != end {
            self.st.others_due = others;
        }
    }

    /// The model whose due a device phase at `now` serves (the run census); [`DueModel::None`] when none has come.
    fn due_model(&mut self, now: u64) -> RunWhy {
        let mut first = DueModel::None;
        let _ = self.each_due(|model, due| {
            if due <= now {
                first = model;
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        RunWhy::Phase(first)
    }
}

// the dues the screen refresh's prediction asks for a translated MCU run (`crate::phases`), with the translator built
#[cfg(mcu_xlat)]
impl Fab {
    /// The earliest due of every model but BRAIN ([`Fab::each_due`]'s). Nothing moves.
    pub(crate) fn due_but_brain(&mut self) -> u64 {
        let mut due = u64::MAX;
        let _ = self.each_due(|model, d| {
            if model != DueModel::Brain {
                due = due.min(d);
            }
            ControlFlow::Continue(())
        });
        due
    }
}
