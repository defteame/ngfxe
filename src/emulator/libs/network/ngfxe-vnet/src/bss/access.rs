// SPDX-License-Identifier: MPL-2.0

//! Access: an access burst answered with an IMMEDIATE ASSIGNMENT of an SDCCH/8 subchannel; the dedicated channels
//! found, allocated and freed; the access grants queued for the CCCH.

use super::*;

impl Vnet {
    pub(super) fn ded_find(&self, chan: u8, tn: u8, sub: u8) -> Option<usize> {
        self.ded
            .iter()
            .position(|d| d.active && d.chan == chan && d.tn == tn && d.sub == sub)
    }

    /// The channel a block of the air interface belongs to, if it is in use.
    pub(super) fn ded_of_block(&self, b: &UmBlock) -> Option<usize> {
        if b.arfcn != self.cell.arfcn {
            return None;
        }
        match b.chan {
            UmChan::Sdcch if b.tn == self.cell.sdcch_tn => self.ded_find(CHAN_SDCCH8, b.tn, b.sub),
            UmChan::Facch if b.tn == self.cell.tch_tn => self.ded_find(CHAN_TCHF, b.tn, 0),
            UmChan::Sacch if b.tn == self.cell.sdcch_tn => self.ded_find(CHAN_SDCCH8, b.tn, b.sub),
            UmChan::Sacch if b.tn == self.cell.tch_tn => self.ded_find(CHAN_TCHF, b.tn, 0),
            _ => None,
        }
    }

    /// Frees the channel: a connection being assigned lives on in its TCH/F, any other carrying the call ends it, unless
    /// the phone hasn't confirmed a call set up beside something else there, and anything held for the phone is paged.
    pub(crate) fn ded_free(&mut self, fx: &mut Effects, di: usize) {
        let i = di as i32;
        let d = &self.ded[di];
        let tch = d.chan == CHAN_TCHF;
        vlog!(
            self,
            fx,
            "VNET {} {} released",
            if tch { "tch/f on tn" } else { "sdcch" },
            if tch { d.tn } else { d.sub }
        );
        if self.call.ded == i && self.ded[di].moving_to < 0 {
            if self.call.state == CallState::MtPresent && self.call_shares(di) {
                self.call_waits_again(fx);
            } else {
                self.cc_lost(fx);
            }
        }
        for o in self.ded.iter_mut() {
            if o.active && o.moving_to == i {
                o.moving_to = -1;
            }
        }
        self.ded[di].clear();
        self.ota_freed(di);
        self.services_lost(di);
        self.page(fx);
    }

    /// The IMMEDIATE ASSIGNMENT of `d`'s SDCCH/8 subchannel (44.018 §9.1.18; head as [`ia_head`] writes it).
    fn imm_ass(&self, d: &Dedicated, out: &mut L2Block) {
        let mut m = [0u8; 11];
        // page mode normal, dedicated mode; SDCCH/8, its subchannel and timeslot
        let chan = (0x40 | (u32::from(d.sub) << 3) | u32::from(self.cell.sdcch_tn & 7)) as u8;
        ia_head(&mut m, 0x00, chan, &self.cell, d.ra, d.rach_fn);
        b4(out, &m, 11);
    }

    pub(super) fn ded_alloc(&self) -> Option<usize> {
        self.ded.iter().position(|d| !d.active)
    }

    /// Queues an access grant for the first CCCH block after the BSC's reaction time from frame `fn_`. False when the
    /// AGCH queue is full.
    pub(crate) fn agch_push(&mut self, l2: &L2Block, fn_: u32) -> bool {
        if self.agch_n as usize >= AGCH_Q {
            return false;
        }
        let k = self.agch_n as usize;
        self.agch[k] = *l2;
        self.agch_not_before[k] = tdma::fn_add(fn_, BSC_ASSIGN_DELAY_FRAMES);
        self.agch_n += 1;
        true
    }

    pub(super) fn on_rach(&mut self, fx: &mut Effects, fn_: u32, ra: u8) {
        if self.gprs_rach(fx, fn_, ra) {
            return; // packet access
        }
        // a channel to hold it and the first subchannel free
        let tn = self.cell.sdcch_tn;
        let found = self
            .ded_alloc()
            .zip((0..SUBCH as u8).find(|&s| !self.is_cbch(s) && self.ded_find(CHAN_SDCCH8, tn, s).is_none()));
        let Some((di, sub)) = found.filter(|_| (self.agch_n as usize) < AGCH_Q) else {
            vlog!(self, fx, "VNET rach ra=0x{ra:02X} fn={fn_}: no channel");
            return;
        };
        let d = &mut self.ded[di];
        d.clear();
        d.active = true;
        d.chan = CHAN_SDCCH8;
        d.tn = tn;
        d.sub = sub;
        d.ra = ra;
        d.rach_fn = fn_;
        d.l2 = [Lapdm::new(0, 20), Lapdm::new(3, 20)];
        let mut blk = [0u8; BLOCK_BYTES];
        self.imm_ass(&self.ded[di], &mut blk);
        let _ = self.agch_push(&blk, fn_); // cannot fail: room checked above
        inc(&mut self.n_assign);
        vlog!(
            self,
            fx,
            "VNET rach ra=0x{ra:02X} fn={fn_} -> SDCCH/8 sub {sub} on TN {tn}"
        );
    }
}
