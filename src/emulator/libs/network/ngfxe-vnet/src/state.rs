// SPDX-License-Identifier: MPL-2.0

//! The `net` section, version 5: the network ([`Vnet`]), its packet side ([`Gprs`]), the SGSN ([`Sgsn`]) and the LAPDm
//! links, primitive for primitive. This codec is the section's specification, and a change to it takes a new version
//! and moves the schema goldens (`tests/golden/schema/`). Hand-written, because the layout is not a field list: live
//! counts decide how much of a queue is saved, a load is checked at fixed points of the stream (its refusals' words
//! kept; an enum field's are `visit_enum`'s, naming the field), and the host script's position is derived.
//!
//! **The layout.** The cell as build facts (the A3/A8 skipped as wiring), of which a load takes the timeslots of packet
//! data from the snapshot and keeps the network's own names, the machine clock and ticks per frame as facts; the access grants (`agch_n`, then that many 23-octet blocks and their frames); mark `NET\x01`; the nine
//! dedicated channels, each with its two LAPDm links; mark `NET\x02`; the subscriber; the call; the short messages held
//! (`mt_n`, then that many); paging; the service centre's waiting (the subscriber marked not reachable, its next try,
//! its tries); mark `NET\x03`; the packet side (the uplink TBF with its LLC frame's live octets; the downlink TBF with
//! its acknowledged mode's V(A), the blocks acknowledged and missing, the final block's tries, and its blocks from V(A)
//! to V(S), each its scheme and octets; the control blocks and frames queued, the poll, the SGSN, the counters); mark
//! `NET\x04`; `host_through`; `now`; the counters. The host's script is the restored run's input, `host_i` is derived
//! from `host_through`, and the two line switches are wiring. A text the phone is sending in parts is kept only for its
//! line, and is gone after a load.
//!
//! **Checks beyond the layout.** A few fields index an array or bound a copy, so a load refuses them before use: an
//! enum value that names no state, a `moving_to` outside the channels, more unacknowledged downlink blocks than the
//! window or a scheme past CS-4, and a LAPDm link that would overrun its buffers
//! ([`ngfxe_gsm::lapdm::Lapdm::unusable`]). No snapshot a run writes trips them.

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::visit_enum;
use ngfxe_emu_state::{Fact, Visit, Visitor, Wire};

use crate::gprs::multislot::Multi;
use crate::gprs::sgsn::{GmmState, Sgsn};
use crate::gprs::{CS, CTLQ, DLQ, DlState, Gprs, LLC_MAX, SENT, whole_octets};
use crate::smsc::FromPhone;
use crate::{AGCH_Q, DED, Dedicated, SMS_Q, Vnet, VnetCell};

/// The section's leaf, from which the node holding the network composes the name (`net` on the UPP node, a flat name
/// its format froze).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net", STATE_VERSION);
/// The section's version (2: GPRS; 3: its TBFs' RLC, the downlink queue and the SGSN; 4: the service centre's waiting
/// after an unanswered page; 5: the downlink TBF's acknowledged mode).
pub const STATE_VERSION: u32 = 5;

/// The cell, as build facts (the A3/A8 skipped as wiring).
fn cell_facts(c: &VnetCell, v: &mut dyn Visitor) {
    v.field("c->arfcn");
    v.fact(c.arfcn.fact_bits(), "the cell's ARFCN (--net)");
    v.field("c->bsic");
    v.fact(c.bsic.fact_bits(), "the cell's BSIC (--net)");
    v.field("c->mcc");
    v.fact(c.mcc.fact_bits(), "the cell's MCC (--net)");
    v.field("c->mnc");
    v.fact(c.mnc.fact_bits(), "the cell's MNC (--net)");
    v.field("c->mnc3");
    v.fact(c.mnc3.fact_bits(), "the cell's MNC width (--net)");
    v.field("c->lac");
    v.fact(c.lac.fact_bits(), "the cell's LAC (--net)");
    v.field("c->ci");
    v.fact(c.ci.fact_bits(), "the cell's CI (--net)");
    v.field("c->rxlev_dbm");
    v.fact(c.rxlev_dbm.fact_bits(), "the cell's level (--net)");
    v.field("c->sdcch_tn");
    v.fact(c.sdcch_tn.fact_bits(), "the cell's SDCCH timeslot");
    v.field("c->t3212");
    v.fact(c.t3212.fact_bits(), "the cell's T3212");
    v.field("c->name_long");
    v.fact_bytes_own(&c.name_long, "the network's name (--net)");
    v.field("c->name_short");
    v.fact_bytes_own(&c.name_short, "the network's short name");
    v.field("c->smsc");
    v.fact_bytes(&c.smsc, "the service centre's number");
    v.field("c->epoch");
    v.fact(c.epoch.fact_bits(), "the network's clock");
    v.field("c->tch_tn");
    v.fact(c.tch_tn.fact_bits(), "the cell's TCH timeslot");
    v.field("c->answer_ms");
    v.fact(c.answer_ms.fact_bits(), "how soon a called party answers (--net)");
    v.skip(ngfxe_emu_state::Skip::Wiring); // auth
    v.field("c->gprs");
    v.fact(c.gprs.fact_bits(), "whether the cell offers GPRS (--net)");
    v.field("c->rac");
    v.fact(c.rac.fact_bits(), "the cell's routing area code (--net)");
}

/// The cell's timeslots of packet data, and what the downlink has of them. A load takes the snapshot's, whatever a new
/// network has: the handset sends on the timeslot it was given, so it goes on in the cell it was in. A cell with one
/// saves no count, and one with two has its uplink on the same timeslot, so these two refuse each other's.
fn pdchs(c: &mut VnetCell, multi: &mut Option<Multi>, v: &mut dyn Visitor) {
    v.field("c->pdch_tn");
    let known = |tn| VnetCell::pdchs_at(tn).is_some();
    let tn = v.fact_or(c.pdch_tn.fact_bits(), "the cell's PDCH timeslot", known);
    let n = if tn == c.pdch_tn.fact_bits() {
        c.pdchs
    } else {
        VnetCell::pdchs_at(tn).unwrap_or(c.pdchs)
    };
    if n > 1 {
        v.field("c->pdchs");
        v.fact(n.fact_bits(), "the cell's PDCH timeslots (--net slots)");
    }
    if v.loading() && v.ok() && n != c.pdchs {
        *c = c.with_pdchs(n);
        *multi = (n > 1).then(Multi::default);
    }
}

/// One dedicated channel with its two LAPDm links; a `moving_to` outside the channels refuses.
fn ded_state(d: &mut Dedicated, v: &mut dyn Visitor) {
    v.field("d->active");
    v.bool(&mut d.active);
    v.field("d->chan");
    v.u8(&mut d.chan);
    v.field("d->tn");
    v.u8(&mut d.tn);
    v.field("d->sub");
    v.u8(&mut d.sub);
    v.field("d->moving_to");
    v.int(&mut d.moving_to);
    v.field("d->ra");
    v.u8(&mut d.ra);
    v.field("d->rach_fn");
    v.u32(&mut d.rach_fn);
    v.field("d->idle_blocks");
    v.u32(&mut d.idle_blocks);
    v.field("d->sacch_n");
    v.u32(&mut d.sacch_n);
    for l in &mut d.l2 {
        l.visit(v);
    }
    v.field("d->wait");
    visit_enum(v, &mut d.wait, 4, "d->wait");
    v.field("d->disconnected");
    v.bool(&mut d.disconnected);
    v.field("d->rand");
    v.bytes(&mut d.rand);
    v.field("d->sres");
    v.bytes(&mut d.sres);
    v.field("d->has_imsi");
    v.bool(&mut d.has_imsi);
    v.field("d->imsi");
    v.bytes(&mut d.imsi);
    v.field("d->purpose");
    visit_enum(v, &mut d.purpose, 4, "d->purpose");
    v.field("d->sms");
    visit_enum(v, &mut d.sms, 4, "d->sms");
    v.field("d->sms_ti");
    v.u8(&mut d.sms_ti);
    v.field("d->sms_mr");
    v.u8(&mut d.sms_mr);
    if v.loading() && v.ok() && !(-1..DED as i32).contains(&d.moving_to) {
        let why = format!("section {}: a channel moves to channel {}", v.section(), d.moving_to);
        v.fail(ResultCode::ErrFormat, why);
    }
}

/// The uplink TBF, its LLC frame's live octets only.
fn ul_tbf_state(g: &mut Gprs, v: &mut dyn Visitor) {
    let t = &mut g.ul;
    v.field("t->active");
    v.bool(&mut t.active);
    v.field("t->tfi");
    v.u8(&mut t.tfi);
    v.field("t->usf");
    v.u8(&mut t.usf);
    v.field("t->ra");
    v.u8(&mut t.ra);
    v.field("t->rach_fn");
    v.u32(&mut t.rach_fn);
    v.field("t->has_tlli");
    v.bool(&mut t.has_tlli);
    v.field("t->tlli");
    v.u32(&mut t.tlli);
    v.field("t->v_r");
    v.u8(&mut t.v_r);
    v.field("t->resolving");
    v.bool(&mut t.resolving);
    v.field("t->ack_due");
    v.bool(&mut t.ack_due);
    v.field("t->last");
    v.bool(&mut t.last);
    v.field("t->final");
    v.bool(&mut t.fin);
    v.field("t->unacked");
    v.u32(&mut t.unacked);
    v.field("t->wait");
    v.u32(&mut t.wait);
    let mut llc_n = t.llc_n;
    v.field("llc_n");
    v.u32(&mut llc_n);
    if v.ok() && llc_n as usize > LLC_MAX {
        v.fail(ResultCode::ErrFormat, format!("an LLC frame of {llc_n} octets"));
        return;
    }
    v.field("t->llc");
    v.bytes(&mut t.llc[..llc_n as usize]);
    if v.loading() && v.ok() {
        t.llc_n = llc_n;
    }
    v.field("t->llc_over");
    v.bool(&mut t.llc_over);
}

/// The SGSN; its caller checks the GMM state after it, in the saved order.
fn sgsn_state(s: &mut Sgsn, gmm: &mut u32, v: &mut dyn Visitor) {
    v.field("g->gmm");
    v.enum_bits(gmm, 4);
    v.field("g->imsi");
    v.bytes(&mut s.imsi);
    v.field("g->ptmsi");
    v.u32(&mut s.ptmsi);
    v.field("g->tlli");
    v.u32(&mut s.tlli);
    v.field("g->vu");
    v.u16s(&mut s.vu);
    v.field("g->n_llc_ul");
    v.u32(&mut s.n_llc_ul);
    v.field("g->n_llc_bad");
    v.u32(&mut s.n_llc_bad);
    v.field("g->n_llc_dl");
    v.u32(&mut s.n_llc_dl);
    v.field("g->n_attach");
    v.u32(&mut s.n_attach);
    v.field("g->n_attach_complete");
    v.u32(&mut s.n_attach_complete);
    v.field("g->n_detach");
    v.u32(&mut s.n_detach);
    v.field("g->n_rau");
    v.u32(&mut s.n_rau);
    v.field("g->n_gmm_other");
    v.u32(&mut s.n_gmm_other);
}

/// The packet side: the two TBFs, the queues, the poll, the SGSN and the counters.
fn gprs_state(g: &mut Gprs, v: &mut dyn Visitor) {
    ul_tbf_state(g, v);
    if !v.ok() {
        return;
    }
    // In the saved order: the enum, four more fields, and only then a state past FINAL refuses.
    let mut dl_state = g.dl.state as u32;
    v.field("g->dl.state");
    v.enum_bits(&mut dl_state, 4);
    v.field("g->dl.tfi");
    v.u8(&mut g.dl.tfi);
    v.field("g->dl.v_s");
    v.u8(&mut g.dl.v_s);
    v.field("g->dl.wait");
    v.u32(&mut g.dl.wait);
    v.field("g->dl.off");
    v.u32(&mut g.dl.off);
    v.field("g->dl.v_a");
    v.u8(&mut g.dl.v_a);
    v.field("g->dl.acked");
    v.u64(&mut g.dl.acked);
    v.field("g->dl.nacked");
    v.u64(&mut g.dl.nacked);
    v.field("g->dl.tries");
    v.u8(&mut g.dl.tries);
    if v.loading() && v.ok() {
        match DlState::from_wire(dl_state) {
            Some(s) => g.dl.state = s,
            None => {
                v.fail(ResultCode::ErrFormat, format!("downlink TBF state {dl_state}"));
                return;
            }
        }
    }
    let sent = g.dl.outstanding();
    if v.ok() && sent as usize > SENT {
        v.fail(ResultCode::ErrFormat, format!("{sent} downlink blocks unacknowledged"));
        return;
    }
    for i in 0..sent {
        let slot = ((u32::from(g.dl.v_a) + i) as usize) % SENT;
        v.field("g->sent_cs[i]");
        v.u8(&mut g.sent_cs[slot]);
        let Some(&cs) = CS.get(usize::from(g.sent_cs[slot])) else {
            v.fail(ResultCode::ErrFormat, format!("coding scheme {}", g.sent_cs[slot]));
            return;
        };
        v.field("g->sent[i]");
        v.bytes(&mut g.sent[slot][..whole_octets(cs)]);
    }

    let (mut ctl_n, mut dlq_n) = (g.ctl_n, g.dlq_n);
    v.field("ctl_n");
    v.u32(&mut ctl_n);
    v.field("dlq_n");
    v.u32(&mut dlq_n);
    if v.ok() && (ctl_n as usize > CTLQ || dlq_n as usize > DLQ) {
        v.fail(
            ResultCode::ErrFormat,
            format!("{ctl_n} control blocks, {dlq_n} frames queued"),
        );
        return;
    }
    for c in &mut g.ctl[..ctl_n as usize] {
        v.field("g->ctl[i]");
        v.bytes(c);
    }
    for i in 0..dlq_n as usize {
        let mut len = g.dlq_len[i];
        v.field("len");
        v.u16(&mut len);
        if v.ok() && usize::from(len) > LLC_MAX {
            v.fail(ResultCode::ErrFormat, format!("an LLC frame of {len} octets"));
            return;
        }
        v.field("g->dlq[i]");
        v.bytes(&mut g.dlq[i][..usize::from(len)]);
        if v.loading() && v.ok() {
            g.dlq_len[i] = len;
        }
    }
    if v.loading() && v.ok() {
        g.ctl_n = ctl_n;
        g.dlq_n = dlq_n;
    }
    let head = if dlq_n != 0 { u32::from(g.dlq_len[0]) } else { 0 };
    if v.ok() && g.dl.off > head {
        v.fail(ResultCode::ErrFormat, format!("{} octets of a frame sent", g.dl.off));
        return;
    }
    v.field("g->poll");
    visit_enum(v, &mut g.poll, 4, "g->poll");
    v.field("g->poll_fn");
    v.u32(&mut g.poll_fn);
    let mut gmm = g.sgsn.gmm as u32;
    sgsn_state(&mut g.sgsn, &mut gmm, v);
    if v.loading() && v.ok() {
        match GmmState::from_wire(gmm) {
            Some(s) => g.sgsn.gmm = s,
            None => {
                v.fail(ResultCode::ErrFormat, format!("GMM state {gmm}"));
                return;
            }
        }
    }
    for (name, c) in [
        ("g->n_access", &mut g.n_access),
        ("g->n_ia", &mut g.n_ia),
        ("g->n_dl", &mut g.n_dl),
        ("g->n_ul", &mut g.n_ul),
        ("g->n_ul_data", &mut g.n_ul_data),
        ("g->n_llc_ul", &mut g.n_llc_ul),
        ("g->n_puan", &mut g.n_puan),
        ("g->n_pda", &mut g.n_pda),
        ("g->n_pua", &mut g.n_pua),
        ("g->n_dl_data", &mut g.n_dl_data),
        ("g->n_dl_again", &mut g.n_dl_again),
        ("g->n_llc_dl", &mut g.n_llc_dl),
        ("g->n_dlq_full", &mut g.n_dlq_full),
        ("g->n_pca", &mut g.n_pca),
        ("g->n_pdan", &mut g.n_pdan),
        ("g->n_ul_tbf", &mut g.n_ul_tbf),
        ("g->n_dl_tbf", &mut g.n_dl_tbf),
    ] {
        v.field(name);
        v.u32(c);
    }
}

/// The `net` section (version [`STATE_VERSION`]).
impl Visit for Vnet {
    fn visit(&mut self, v: &mut dyn Visitor) {
        // a snapshot may lack the sections of the internet port, push-to-talk and the relay, of the services, of the
        // broadcast texts, of the mail and Sync services and of the position requests (`Network::may_lack`), which follow
        // this one: a new network's then
        if v.loading() {
            self.user_plane.ip.ports_new();
            if let Some(s) = self.services.as_deref_mut() {
                *s = crate::services::Services::default();
            }
            if let Some(b) = self.broadcast.as_deref_mut() {
                *b = crate::broadcast::Broadcast::default();
            }
            if let Some(m) = self.user_plane.ip.mail_mut() {
                *m = ngfxe_ipnet::mail::Service::default();
            }
            if let Some(s) = self.user_plane.ip.sync_mut() {
                *s = ngfxe_ipnet::sync::Sync::default();
            }
        }
        cell_facts(&self.cell, v);
        pdchs(&mut self.cell, &mut self.user_plane.multi, v);
        v.field("n->machine_hz");
        v.fact(self.machine_hz, "the machine clock");
        v.field("n->ticks_per_frame");
        v.fact(self.ticks_per_frame, "ticks per TDMA frame");

        let mut agch_n = self.agch_n;
        v.field("agch_n");
        v.u32(&mut agch_n);
        if v.ok() && agch_n as usize > AGCH_Q {
            v.fail(ResultCode::ErrFormat, format!("{agch_n} access grants queued"));
            return;
        }
        for i in 0..agch_n as usize {
            v.field("n->agch[i]");
            v.bytes(&mut self.agch[i]);
            v.field("n->agch_not_before[i]");
            v.u32(&mut self.agch_not_before[i]);
        }
        if v.loading() && v.ok() {
            self.agch_n = agch_n;
        }
        v.mark(0x4E45_5401);

        for d in self.ded.iter_mut() {
            ded_state(d, v);
        }
        v.mark(0x4E45_5402);
        v.field("n->sub.registered");
        v.bool(&mut self.sub.registered);
        v.field("n->sub.imsi");
        v.bytes(&mut self.sub.imsi);
        v.field("n->sub.lu_count");
        v.u32(&mut self.sub.lu_count);
        let c = &mut self.call;
        v.field("n->call.state");
        visit_enum(v, &mut c.state, 4, "n->call.state");
        v.field("n->call.mt");
        v.bool(&mut c.mt);
        v.field("n->call.ti");
        v.u8(&mut c.ti);
        v.field("n->call.peer");
        v.bytes(&mut c.peer);
        v.field("n->call.ded");
        v.int(&mut c.ded);
        v.field("n->call.answer_at");
        v.u64(&mut c.answer_at);
        v.field("n->call.active_at");
        v.u64(&mut c.active_at);
        v.field("n->call.hangup_pending");
        v.bool(&mut c.hangup_pending);

        let mut mt_n = self.mt_n;
        v.field("mt_n");
        v.u32(&mut mt_n);
        if v.ok() && mt_n as usize > SMS_Q {
            v.fail(ResultCode::ErrFormat, format!("{mt_n} short messages held"));
            return;
        }
        for s in &mut self.mt[..mt_n as usize] {
            v.field("n->mt[i].from");
            v.bytes(&mut s.from);
            v.field("n->mt[i].text");
            v.bytes(&mut s.text);
        }
        if v.loading() && v.ok() {
            self.mt_n = mt_n;
            self.mo = FromPhone::default();
            self.registered_at = None;
        }
        v.field("n->page_left");
        v.u32(&mut self.page_left);
        v.field("n->rp_ref");
        v.u8(&mut self.rp_ref);
        v.field("n->mnrf");
        v.bool(&mut self.mnrf);
        v.field("n->sc_retry_at");
        v.u64(&mut self.sc_retry_at);
        v.field("n->sc_tries");
        v.u32(&mut self.sc_tries);
        v.mark(0x4E45_5403);
        gprs_state(&mut self.gprs, v);
        v.mark(0x4E45_5404);

        // The host's script is the restored run's input; its position derives from the step last pumped.
        v.skip(ngfxe_emu_state::Skip::Input); // host
        v.skip(ngfxe_emu_state::Skip::Input); // host_n
        v.skip(ngfxe_emu_state::Skip::Derived); // host_i
        v.field("n->host_through");
        v.u64(&mut self.host_through);
        if v.loading() && v.ok() {
            self.host_i = 0;
            while self.host_i < self.host_n && self.host[self.host_i as usize].at < self.host_through {
                self.host_i += 1;
            }
        }
        v.skip(ngfxe_emu_state::Skip::Input); // given
        v.field("n->now");
        v.u64(&mut self.now);
        for (name, c) in [
            ("n->n_bcch", &mut self.n_bcch),
            ("n->n_ccch", &mut self.n_ccch),
            ("n->n_rach", &mut self.n_rach),
            ("n->n_ul", &mut self.n_ul),
            ("n->n_dl_ded", &mut self.n_dl_ded),
            ("n->n_assign", &mut self.n_assign),
            ("n->n_lu_accept", &mut self.n_lu_accept),
            ("n->n_release", &mut self.n_release),
            ("n->n_page", &mut self.n_page),
            ("n->n_sms_mt", &mut self.n_sms_mt),
            ("n->n_sms_mo", &mut self.n_sms_mo),
            ("n->n_tch_assign", &mut self.n_tch_assign),
            ("n->n_facch_dl", &mut self.n_facch_dl),
            ("n->n_facch_ul", &mut self.n_facch_ul),
            ("n->n_calls_active", &mut self.n_calls_active),
        ] {
            v.field(name);
            v.u32(c);
        }
        v.skip(ngfxe_emu_state::Skip::Wiring); // log
        v.skip(ngfxe_emu_state::Skip::Wiring); // out
    }
}
