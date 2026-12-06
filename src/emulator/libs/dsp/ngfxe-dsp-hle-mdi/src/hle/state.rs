// SPDX-License-Identifier: MPL-2.0

//! **The `dsp` section** ([`HleDsp::SECTION`]): the model's state saved and restored, every count and index a reader
//! would trust checked on load.

use super::*;

/// The `dsp` section: the facts, the boot state, the outbox whole (stale tails included), the timebase, layer 1 (marks
/// `0x44535001..02`, `si13_read` after `own_bcch`), the packet queues to their live counts (`..04`), the wake-up, the
/// servers, the MIDI synthesiser (`..03`, [`Midi::visit_state`]), the speech server (`..05`, [`Speech::visit_state`]),
/// the audio chain (`..06`) and the counters. The MIDI player's clock is a fact, held to the machine's. Load checks
/// every count and index a reader would trust and refuses an impossible value.
impl HleDsp {
    /// The section's leaf, `hle`: the node holding the slot composes its name under the DSP's agent (`dsp.hle`).
    pub const SECTION: Leaf = ngfxe_emu_core::leaf!("hle", 10);

    fn refuse(v: &mut dyn Visitor, what: fmt::Arguments<'_>) {
        let why = alloc::format!("section {}: {what}", v.section());
        v.fail(ResultCode::ErrFormat, why);
    }

    /// Visits the section.
    pub fn visit_state(&mut self, v: &mut dyn Visitor) {
        // win, ctx, um: wiring
        v.field("d->machine_hz");
        v.fact(self.machine_hz, "the machine clock");
        v.field("d->ticks_per_ms");
        v.fact(self.ticks_per_ms, "ticks per millisecond");
        v.field("d->ticks_per_frame");
        v.fact(self.ticks_per_frame, "ticks per TDMA frame");
        // sys_select: wiring
        v.field("d->armed");
        v.bool(&mut self.armed);
        v.field("d->booted");
        v.bool(&mut self.booted);
        v.field("d->announced");
        v.bool(&mut self.announced);
        v.field("d->armed_at");
        v.u64(&mut self.armed_at);
        v.field("d->expect_head");
        v.u16(&mut self.expect_head);
        v.field("d->bank");
        v.u16(&mut self.bank);
        v.field("d->bank_written");
        v.bool(&mut self.bank_written);
        for o in &mut self.out {
            v.field("o->due");
            v.u64(&mut o.due);
            v.field("o->len");
            v.u32(&mut o.len);
            v.field("o->seq");
            v.u32(&mut o.seq);
            v.field("o->msg");
            v.bytes(&mut o.msg);
        }
        v.field("d->out_seq");
        v.u32(&mut self.out_seq);
        v.field("d->next_due");
        v.u64(&mut self.next_due);
        v.field("d->fn_k");
        v.u32(&mut self.fn_k);
        v.field("d->qb_pos");
        v.u32(&mut self.qb_pos);
        v.field("d->frame_next");
        v.u64(&mut self.frame_next);
        v.mark(0x4453_5001);

        v.field("d->mode");
        ngfxe_emu_core::visit::visit_enum(v, &mut self.mode, 4, "mode");
        v.field("d->l1_obj_mcu");
        v.u8(&mut self.l1_obj_mcu);
        v.field("d->l1_obj_dsp");
        v.u8(&mut self.l1_obj_dsp);
        v.field("d->search");
        v.u16s(&mut self.search);
        v.field("d->search_n");
        v.u32(&mut self.search_n);
        v.field("d->search_i");
        v.u32(&mut self.search_i);
        v.field("d->search_frames");
        v.u32(&mut self.search_frames);
        v.field("d->serv_arfcn");
        v.u16(&mut self.serv_arfcn);
        v.field("d->serv_bsic");
        v.u8(&mut self.serv_bsic);
        v.field("d->rx_bcch");
        v.bool(&mut self.rx_bcch);
        v.field("d->own_bcch");
        v.bool(&mut self.own_bcch);
        v.field("si13_read");
        v.bool(&mut self.si13_read);
        v.field("d->rx_ccch_all");
        v.bool(&mut self.rx_ccch_all);
        v.field("d->rx_ccch_blk");
        v.i8(&mut self.rx_ccch_blk);
        v.field("d->pag_period");
        v.u8(&mut self.pag_period);
        v.field("d->pag_phase");
        v.u8(&mut self.pag_phase);
        v.field("d->rach_pending");
        v.bool(&mut self.rach_pending);
        v.field("d->rach_from_fn");
        v.bool(&mut self.rach_from_fn);
        v.field("d->rach_ra");
        v.u8(&mut self.rach_ra);
        v.field("d->rach_fn16");
        v.u16(&mut self.rach_fn16);
        v.field("d->rach_wait");
        v.u32(&mut self.rach_wait);
        v.field("d->ded_type");
        v.u8(&mut self.ded_type);
        v.field("d->ded_tn");
        v.u8(&mut self.ded_tn);
        v.field("d->ded_sub");
        v.u8(&mut self.ded_sub);
        v.field("d->ul_buf");
        v.bytes(self.ul_buf.as_flattened_mut());
        v.field("d->ul_valid");
        v.bools(&mut self.ul_valid);
        v.field("d->facch_q");
        v.bytes(self.facch_q.as_flattened_mut());
        v.field("d->facch_n");
        v.u32(&mut self.facch_n);
        v.field("d->cfg");
        v.bytes(&mut self.cfg);
        v.mark(0x4453_5002);
        if v.loading() && v.ok() {
            if self.out.iter().any(|o| o.len as usize > MSG_MAX) {
                Self::refuse(v, format_args!("an outbox record longer than {MSG_MAX} bytes"));
                return;
            }
            // the model reads search[search_i] while searching: past the list's 80 slots is past the array
            let (n, i) = (self.search_n as usize, self.search_i as usize);
            if n > SEARCH_MAX || (self.mode == Mode::Search && i >= SEARCH_MAX) {
                Self::refuse(
                    v,
                    format_args!("the search list stands at {i} of {n} (at most {SEARCH_MAX})"),
                );
                return;
            }
            if self.facch_n as usize > FACCH_Q {
                Self::refuse(
                    v,
                    format_args!("{} FACCH frames queued (at most {FACCH_Q})", self.facch_n),
                );
                return;
            }
            if self.rx_ccch_blk >= 0 && self.pag_period == 0 {
                Self::refuse(v, format_args!("a paging block with a paging period of 0"));
                return;
            }
        }

        // packet transfer: the PDCH, the blocks PH and the RLC handed down for it, the configurations waiting
        v.field("d->pdch_tn");
        v.u8(&mut self.pdch_tn);
        v.field("d->pdch_tfi");
        v.u8(&mut self.pdch_tfi);
        v.field("d->pdch_dl_tbf");
        v.u8(&mut self.pdch_dl_tbf);
        let (mut pdch_n, mut gprs_n, mut pend_n) = (self.pdch_n, self.gprs_n, self.cfg_pend_n);
        v.field("pdch_n");
        v.u32(&mut pdch_n);
        v.field("gprs_n");
        v.u32(&mut gprs_n);
        v.field("pend_n");
        v.u32(&mut pend_n);
        if !v.ok() {
            return;
        }
        if pdch_n as usize > PDCH_Q || gprs_n as usize > GPRS_Q || pend_n as usize > CFG_PEND {
            let why = alloc::format!("{pdch_n}/{gprs_n} packet blocks, {pend_n} configurations queued");
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        for b in &mut self.pdch_q[..pdch_n as usize] {
            v.field("d->pdch_q[i]");
            v.bytes(b);
        }
        for b in &mut self.gprs_q[..gprs_n as usize] {
            v.field("d->gprs_q[i]");
            v.bytes(b);
        }
        for b in &mut self.cfg_pend[..pend_n as usize] {
            v.field("d->cfg_pend[i]");
            v.bytes(b);
        }
        if v.loading() && v.ok() {
            self.pdch_n = pdch_n;
            self.gprs_n = gprs_n;
            self.cfg_pend_n = pend_n;
        }
        v.field("d->pdch_grant");
        v.bool(&mut self.pdch_grant);
        v.field("d->pdch_primed");
        v.bool(&mut self.pdch_primed);
        v.field("d->pdch_dl");
        v.u32(&mut self.pdch_dl);
        v.field("d->pdch_ul");
        v.u32(&mut self.pdch_ul);
        v.field("d->pdch_usf");
        v.u32(&mut self.pdch_usf);
        v.field("d->gprs_dl");
        v.u32(&mut self.gprs_dl);
        v.field("d->gprs_down");
        v.u32(&mut self.gprs_down);
        v.field("d->gprs_req");
        v.u32(&mut self.gprs_req);
        v.field("d->gprs_dl_notes");
        v.u32(&mut self.gprs_dl_notes);
        v.field("d->cfg_deferred");
        v.u32(&mut self.cfg_deferred);
        v.mark(0x4453_5004);

        // sleep.ctsi, read_scc, write_ret: wiring
        v.field("d->sleep.sc_ticks_num");
        v.fact(self.sleep.sc_ticks_num, "the sleep clock ratio (machine side)");
        v.field("d->sleep.sc_ticks_den");
        v.fact(u64::from(self.sleep.sc_ticks_den), "the sleep clock ratio (clock side)");
        // tx: wiring
        v.field("d->ev_armed");
        v.bool(&mut self.ev_armed);
        v.field("d->ev_due");
        v.bool(&mut self.ev_due);
        v.field("d->ev_at");
        v.u64(&mut self.ev_at);
        v.field("d->ev_ret");
        v.u32(&mut self.ev_ret);
        v.field("d->n_ev_registered");
        v.u64(&mut self.n_ev_registered);
        v.field("d->n_ev_arrived");
        v.u64(&mut self.n_ev_arrived);
        v.field("d->cal_value");
        v.u32(&mut self.cal_value);
        v.field("d->cals");
        v.u32(&mut self.cals);
        v.field("d->cals_stalled");
        v.u32(&mut self.cals_stalled);
        v.field("d->audio_setups");
        v.u32(&mut self.audio_setups);
        v.field("d->midi_opens");
        v.u32(&mut self.midi_opens);
        // the sound: the mixer is wiring (its own section); whether a tone is sounding is the DSP's
        v.field("d->audio_src");
        visit_fact(v, &self.audio_src, "the DSP's sound source");
        v.field("d->tone_on");
        v.bool(&mut self.tone_on);
        v.field("d->tones");
        v.u32(&mut self.tones);
        v.field("d->tone_offs");
        v.u32(&mut self.tone_offs);
        // the MIDI synthesiser: its source is the runner's and the bank the space's; the song's place is the DSP's
        v.mark(0x4453_5003);
        v.field("d->midi_src");
        visit_fact(v, &self.midi_src, "the DSP's MIDI source");
        self.midi.visit_state(v);
        v.field("d->midi_handle");
        v.u16(&mut self.midi_handle);
        v.field("d->midi_robj");
        v.u8(&mut self.midi_robj);
        v.field("d->midi_sobj");
        v.u8(&mut self.midi_sobj);
        v.field("d->midi_loads");
        v.u32(&mut self.midi_loads);
        v.field("d->midi_plays");
        v.u32(&mut self.midi_plays);
        v.field("d->midi_stops");
        v.u32(&mut self.midi_stops);
        v.field("d->midi_ends");
        v.u32(&mut self.midi_ends);
        v.field("d->midi_other");
        v.u32(&mut self.midi_other);
        // the speech server: the recorder's, the player's and the recogniser's places
        v.mark(0x4453_5005);
        self.speech.visit_state(v);
        // the sound after the synthesiser: the audio server's set-up and stages, v4's music path
        v.mark(0x4453_5006);
        self.audio_server.visit_state(v);
        // log: wiring
        for (name, c) in [
            ("d->arms", &mut self.arms),
            ("d->hellos", &mut self.hellos),
            ("d->drained", &mut self.drained),
            ("d->posted", &mut self.posted),
            ("d->dropped", &mut self.dropped),
            ("d->unhandled", &mut self.unhandled),
            ("d->consumed", &mut self.consumed),
            ("d->probes", &mut self.probes),
            ("d->scans", &mut self.scans),
            ("d->searches", &mut self.searches),
            ("d->sch_found", &mut self.sch_found),
            ("d->no_psw", &mut self.no_psw),
            ("d->configures", &mut self.configures),
            ("d->blocks_up", &mut self.blocks_up),
            ("d->meas", &mut self.meas),
            ("d->rachs", &mut self.rachs),
            ("d->block_reqs", &mut self.block_reqs),
            ("d->sends", &mut self.sends),
            ("d->blocks_down", &mut self.blocks_down),
            ("d->facch_up", &mut self.facch_up),
            ("d->facch_down", &mut self.facch_down),
            ("d->last_res", &mut self.last_res),
            ("d->last_msg", &mut self.last_msg),
        ] {
            v.field(name);
            v.u32(c);
        }
    }
}

impl ngfxe_emu_state::Visit for HleDsp {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.visit_state(v);
    }
}
