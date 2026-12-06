// SPDX-License-Identifier: MPL-2.0

//! **The machine-facing surface**: what the machine calls ([`MailboxModel`]) — DSPMIF's write, the CTSI's
//! registered event, silence, the device phase's tick and its due time — and each record from the MCU to its
//! handler.

use super::*;

impl HleDsp {
    /// One record from the MCU, to its handler (the (resource, message id) pairs are unique, so a match is the table's
    /// first hit).
    fn dispatch<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        use msg::{alive, audio, ctrl, gprs, midi, speech};
        if m.len() < 10 {
            return;
        }
        let (resource, id) = (m[isi::OFF_RESOURCE], m[isi::OFF_MSG_ID]);
        self.last_res = u32::from(resource);
        self.last_msg = u32::from(id);
        if resource == res::GSM_DSP_CS {
            self.l1_obj_mcu = m[isi::OFF_SEND_OBJ];
            self.l1_obj_dsp = m[isi::OFF_RECV_OBJ];
        }
        match (resource, id) {
            (res::PN_ALIVE, alive::REQ) => self.on_alive(m, now),
            (res::GSM_DSP_CS, l1::SCAN_CHANNELS | l1::SCAN_CHANNELS_2) => self.on_scan(p, m, now),
            (res::GSM_DSP_CS, l1::SEARCH_LIST) => self.on_search(m),
            (res::GSM_DSP_CS, l1::CHANNEL_CONFIGURE) => self.on_configure(p, m, now),
            (res::GSM_DSP_CS, l1::IDLE_RA) => self.on_idle_ra(m),
            (res::GSM_DSP_CS, l1::SEND_BLOCK) => self.on_send_block(m),
            (res::GSM_DSP_CS, l1::OWN_BCCH) => self.on_own_bcch(m),
            (res::GSM_DSP_CS, l1::DEACTIVATE) => self.on_deactivate(),
            (res::GSM_DSP_CS, l1::PD_CANCEL_CONFIG_REQ) => self.on_cancel_config(now),
            (res::GSM_DSP_CS, l1::PD_QUAL_MEAS_REQ) => self.on_qual_meas(p, now),
            // settings for measurement and transmission this layer 1 does not model
            (res::GSM_DSP_CS, l1::NMEAS_INSTRUCTIONS) => self.on_nmeas(m),
            (
                res::GSM_DSP_CS,
                l1::NEIGHBOUR_LIST | l1::MSI | l1::TX_CONTROL | l1::DTX_CONTROL | l1::NEXT_BCCH,
            )
            // the MTC's device-sync product configuration (F2/0A) and state broadcasts (15/C0)
            | (res::DSP_CTRL, 0x0A)
            | (0x15, 0xC0)
            // DSP_GPRS: the type test and the EGPRS messages, taken and not modelled
            | (res::DSP_GPRS, gprs::TYPE_TEST | gprs::EGPRS_DL_IR_SYNC | gprs::EGPRS_DL_TBF_END_IND) => {
                self.consumed = self.consumed.wrapping_add(1);
            }
            (res::DSP_CTRL, ctrl::CAL_REQ) => self.on_calibrate(m, now),
            (res::DSP_AUDIO, audio::TONE) => self.on_tone(p, m, now),
            (res::DSP_AUDIO, audio::SETUP) => self.on_audio_setup(p, m, now),
            (res::DSP_AUDIO, audio::PROFILE) => self.on_audio_profile(p, m),
            (res::DSP_MIDI, midi::OPEN) => self.on_midi_open(p, m, now),
            (res::DSP_MIDI, midi::LOAD) => self.on_midi_load(p, m, now),
            (res::DSP_MIDI, midi::PLAY) => self.on_midi_play(p, m, now),
            (res::DSP_MIDI, midi::STOP) => self.on_midi_stop(p, m, now),
            (res::DSP_MIDI, midi::PAUSE | midi::RESUME | midi::CLOSE) => self.on_midi_other(p, m, now),
            (res::DSP_GPRS, gprs::SEND_BLOCK) => self.on_gprs_send_block(m),
            (
                res::DSP_SPEECH,
                speech::TRAIN
                | speech::TRAIN_LISTEN
                | speech::MODEL_INFO
                | speech::MODEL_GET
                | speech::ABORT
                | speech::LOAD_MODELS
                | speech::RECOGNISE
                | speech::RESULT
                | speech::RECOGNISE_END
                | speech::PROMPT
                | speech::RECORD
                | speech::RECORD_GO
                | speech::RECORD_END
                | speech::PLAY
                | speech::PLAY_GO
                | speech::PLAY_DATA
                | speech::PLAY_END,
            ) => self.on_speech(p, m, now),
            _ => self.unhandled = self.unhandled.wrapping_add(1),
        }
    }

    /// A DSPMIF write, from inside the register callback: `DSP_DMIfCtrlR2` ([`dspmif::CTRL2`]) records the bank word;
    /// [`dspmif::START`] at `DSP_DMIfCtrlR1` ([`dspmif::CTRL1`]) is a DSP (re)start: what was queued is dropped, the
    /// frame counter starts at 0 in the frame it is released in, and a tone stops (the DSPMIF-hook back door: the mixer
    /// and the network clock reached from inside the MCU's register access). True when taken.
    pub fn dspmif_write<W: Wiring + ?Sized>(&mut self, off: u32, val: u32, now: u64, p: &mut DspPorts<'_, W>) -> bool {
        if off == dspmif::CTRL2 {
            self.bank = val as u16;
            self.bank_written = true;
            return true;
        }
        if off != dspmif::CTRL1 || val as u16 != dspmif::START {
            return false;
        }
        self.armed = true;
        self.booted = false;
        self.announced = false;
        self.armed_at = now;
        self.arms = self.arms.wrapping_add(1);
        self.tone_stop(p, now); // a restarted DSP plays nothing
        self.speech.reset();
        self.out = [Out::default(); OUTBOX];
        self.mode = Mode::Idle;
        self.rx_bcch = false;
        self.own_bcch = false;
        self.si13_read = false;
        self.rx_ccch_all = false;
        self.rx_ccch_blk = -1;
        self.rach_pending = false;
        self.qb_pos = 0;
        let (air, _) = self.air_fn(p, now);
        self.fn_k = tdma::fn_sub(0, air);
        self.ev_armed = false;
        self.ev_due = false;
        self.recompute_next_due();
        true
    }

    /// The CTSI's `on_regevent`: SCC reached RET `ret`. Before the DSP runs, an event is RET's reset value coming
    /// round on the SCC lap: nobody registered it, so nobody re-registers.
    pub fn regevent(&mut self, ret: u32) {
        if !self.booted || !self.ev_armed || ret != self.ev_ret {
            return;
        }
        self.ev_due = true;
        self.n_ev_arrived = self.n_ev_arrived.wrapping_add(1);
    }

    /// The DSP stops at `now` (its reset, or the power going): what it was playing falls silent.
    pub fn silence<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        self.tone_stop(p, now);
        self.midi_stop(p, now, true);
    }

    /// Takes every m2d record: each counted, logged, dispatched; the window raises `0x406` per record (the interrupt
    /// back door).
    fn drain_m2d<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, now: u64) {
        let mut rec = [0u8; mdi::RECORD_BYTES];
        loop {
            let (r, got) = p.mdi.m2d_take(p.fx, &mut rec);
            if r != MdiResult::Sent {
                break;
            }
            self.drained = self.drained.wrapping_add(1);
            self.log_rec(p.fx, ngfxe_mdi::Dir::M2d, &rec[..got], now);
            self.dispatch(p, &rec[..got], now);
        }
    }

    /// The tick's early return, less its time test: nothing in the rings, the d2m head where the DSP left it, and
    /// nothing to announce (the rings read directly, the API-RAM back door; the latch through its value, the
    /// SSSR-latch back door).
    fn idle_rings<M: MdiPort + ?Sized>(&self, mdi: &M, sys_select: Option<u16>) -> bool {
        let ready = sys_select.is_none_or(|s| s & SS_MDI_READY != 0);
        let (ram, mask) = (mdi.ram(), mdi.mask());
        mdi.m2d().empty(ram, mask)
            && mdi.d2m().head(ram, mask) == self.expect_head
            && (self.announced || !self.booted || !ready)
    }

    /// The earliest `now` at which [`HleDsp::tick`] does anything: its next due time while the rings and the
    /// system-select line give it nothing to do, 0 when they do, never before its release.
    pub fn tick_due<M: MdiPort + ?Sized>(&self, mdi: &M, sys_select: Option<u16>) -> u64 {
        if !self.armed {
            return u64::MAX;
        }
        if self.idle_rings(mdi, sys_select) {
            self.next_due
        } else {
            0
        }
    }

    /// Advances the DSP to `now`: drain m2d, run ended frames, post what is ready.
    ///
    /// The early returns are inline and the work out of line: every device phase asks, and the work's stack frame
    /// (over 4 KB, probed page by page) would otherwise be set up on each call.
    #[inline]
    pub fn tick<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        if !self.armed {
            return;
        }
        if now < self.next_due && self.idle_rings(&*p.mdi, p.sys_select) {
            return;
        }
        self.tick_work(now, p);
    }

    /// [`HleDsp::tick`] past its early returns.
    #[inline(never)]
    fn tick_work<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        let ready = p.sys_select.is_none_or(|s| s & SS_MDI_READY != 0);
        if !self.booted && now >= self.boot_at() {
            self.booted = true;
            self.frames_on(p, now);
        }
        if !self.booted {
            self.recompute_next_due();
            return;
        }
        // the ring wipe: hw_mdi_reset zeroes all four cursors -- the DSP's own producer cursor included
        let head = p.mdi.d2m().head(p.mdi.ram(), p.mdi.mask());
        if head != self.expect_head {
            self.expect_head = head;
            self.announced = false;
        }
        // the announcement: the first record from device 0x7C installs the MCU's route to the DSP; PN_ALIVE_RESP
        // is the model's [S]
        if !self.announced && ready {
            self.announced = true;
            self.post_at(now, res::PN_ALIVE, 0x00, 0x00, 0x00, msg::alive::RESP, &[]);
            self.hellos = self.hellos.wrapping_add(1);
        }
        // the MIDI synthesiser's slices due by now, before the records that came meanwhile (a stop ends the song at
        // its answer, with no slice after the ones rendered by now)
        self.midi_service(p, now);
        self.drain_m2d(p, now);

        // the speech server's answers that come later: a recording's frames, the word's end, the player's
        self.speech_service(p, now);

        // frames that have ended
        while now >= self.frame_next {
            let end = self.frame_next;
            self.frame_next = self.frame_next.wrapping_add(self.ticks_per_frame);
            self.run_frame(p, end, now);
        }

        // post what is due, oldest first; a full ring keeps it for next time
        loop {
            let mut o: Option<usize> = None;
            for (i, c) in self.out.iter().enumerate() {
                if c.len != 0 && c.due <= now {
                    let better = match o {
                        None => true,
                        Some(j) => {
                            let b = &self.out[j];
                            c.due < b.due || (c.due == b.due && c.seq < b.seq)
                        }
                    };
                    if better {
                        o = Some(i);
                    }
                }
            }
            let Some(i) = o else { break };
            let len = self.out[i].len as usize;
            if p.mdi.d2m_post(p.fx, &self.out[i].msg[..len]) != MdiResult::Sent {
                break;
            }
            self.expect_head = p.mdi.d2m().head(p.mdi.ram(), p.mdi.mask());
            self.log_rec(p.fx, ngfxe_mdi::Dir::D2m, &self.out[i].msg[..len], now);
            self.posted = self.posted.wrapping_add(1);
            self.out[i].len = 0;
        }
        self.recompute_next_due();
    }
}

/// The contract's hooks, each the model's own method, inline: a slot that dispatches through the contract
/// (`ngfxe-dsp`'s `DspSlot`) reaches the model's methods directly.
impl MailboxModel for HleDsp {
    #[inline]
    fn kind(&self) -> DspImpl {
        DspImpl::Hle
    }
    fn dspmif_write<W: Wiring + ?Sized>(&mut self, off: u32, value: u32, now: u64, p: &mut DspPorts<'_, W>) -> bool {
        HleDsp::dspmif_write(self, off, value, now, p)
    }
    #[inline]
    fn regevent(&mut self, ret: u32) {
        HleDsp::regevent(self, ret);
    }
    fn silence<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        HleDsp::silence(self, now, p);
    }
    fn reset<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        self.power_reset(now, p);
    }
    fn tick<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        HleDsp::tick(self, now, p);
    }
    fn tick_due<M: MdiPort + ?Sized>(&self, mdi: &M, sys_select: Option<u16>) -> u64 {
        HleDsp::tick_due(self, mdi, sys_select)
    }
    #[inline]
    fn section(&self) -> Option<Leaf> {
        Some(Self::SECTION)
    }
    #[inline]
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.visit_state(v);
    }
}
