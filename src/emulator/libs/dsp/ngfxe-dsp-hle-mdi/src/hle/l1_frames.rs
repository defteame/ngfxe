// SPDX-License-Identifier: MPL-2.0

//! **The frame engine**: at every TDMA frame's end, layer 1's work in its mode — the search, the camped cell's
//! blocks and access burst, the dedicated channel (SDCCH/8, TCH/F and its FACCH, the SACCH), packet transfer on the
//! PDCH — the frame counter published, the configurations whose starting time came, the next wake-up registered.

use super::*;

impl HleDsp {
    /// Searching: an FCCH within the window, then the SCH in the frame after it; a carrier with no FCCH in the window
    /// gets `NO_PSW_FOUND [ARFCN u16][00 00]`.
    fn search_frame<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, fn_: u32, end: u64) {
        let a = self.search[self.search_i as usize];
        self.search_frames = self.search_frames.wrapping_add(1);
        let bsic = p.air.as_deref().and_then(|air| air.sync(a));
        if let Some(bsic) = bsic
            && tdma::mf51_v_slot(fn_).0 == Mf51Slot::Sch
            && self.search_frames >= 2
        {
            self.serv_arfcn = a;
            self.serv_bsic = bsic;
            let (t1, t2, t3p) = (fn_ / 1326, fn_ % 26, u32::from(tdma::t3p(fn_)));
            let sch = [
                (u32::from(bsic) << 2 | (t1 >> 9)) as u8,
                (t1 >> 1) as u8,
                ((t1 & 1) << 7 | t2 << 2 | t3p >> 1) as u8,
                (t3p & 1) as u8,
            ];
            self.post_block(end, lc::SCH, fn_, &sch);
            self.sch_found = self.sch_found.wrapping_add(1);
        } else if self.search_frames < FCCH_WINDOW_FRAMES {
            return; // keep listening
        } else {
            let pl = [(a >> 8) as u8, a as u8, 0x00, 0x00];
            self.post_l1(end, l1::NO_PSW_FOUND, &pl);
            self.no_psw = self.no_psw.wrapping_add(1);
        }
        self.search_frames = 0;
        self.search_i += 1;
        if self.search_i >= self.search_n {
            self.mode = Mode::Idle;
        }
    }

    /// Camped on TS0: the BCCH norm block and the CCCH blocks the configuration names; each paging block read is also
    /// a measurement.
    fn camp_frame<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, fn_: u32, end: u64) {
        let (s, blk, pos) = tdma::mf51_v_slot(fn_);
        if pos != 3 || p.air.is_none() {
            return;
        }
        let first = tdma::fn_add(fn_, -3);
        let mut b = self.um(0, UmChan::None, 0, first);
        let code;
        let mut paging = false;
        // 45.002 §6.3.1.3: the BCCH norm block's TC, (FN div 51) mod 8 — SYSTEM INFORMATION 13's is 4
        let tc = (first / 51) % 8;
        let si13 = self.si13_read && tc == 4;
        if s == Mf51Slot::Bcch && (self.rx_bcch || self.own_bcch || si13) {
            if si13 {
                self.si13_read = false;
            }
            b.chan = UmChan::Bcch;
            code = lc::BCCH;
        } else if s == Mf51Slot::Ccch
            && (self.rx_ccch_all
                || (self.rx_ccch_blk == blk as i8
                    && (self.ctr_of(first) / 51) % u32::from(self.pag_period) == u32::from(self.pag_phase)))
        {
            b.chan = UmChan::Ccch;
            b.sub = blk;
            code = lc::CCCH;
            paging = !self.rx_ccch_all || blk == 0;
        } else {
            return;
        }
        if let Some(l2) = Self::dl(p, &b) {
            self.post_block(end, code, b.frame, &l2);
        }
        if paging {
            self.post_meas(p, end);
        }
    }

    /// The access burst: sent in its RACH slot, then reported with the frame it went out in — `RA_INFO [RA][FN u24]`.
    fn rach_frame<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, fn_: u32, end: u64) {
        if self.rach_from_fn {
            if self.ctr_of(fn_) as u16 != self.rach_fn16 {
                return;
            }
            self.rach_from_fn = false;
        }
        if self.rach_wait != 0 {
            self.rach_wait -= 1;
            return;
        }
        self.rach_pending = false;
        if let Some(air) = p.air.as_deref_mut() {
            air.rach(p.fx, self.serv_arfcn, fn_, self.rach_ra);
        }
        let [f2, f1, f0] = fn24(self.ctr_of(fn_));
        let pl = [self.rach_ra, f2, f1, f0];
        self.post_l1(end, l1::RA_INFO, &pl);
        self.rachs = self.rachs.wrapping_add(1);
    }

    /// A SACCH block on the air, downlink, and a measurement for it.
    fn sacch_dl<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, tn: u8, sub: u8, first: u32, end: u64) {
        let b = self.um(tn, UmChan::Sacch, sub, first);
        if let Some(l2) = Self::dl(p, &b) {
            // the TCH/F's code on an SDCCH too: a quirk kept
            self.post_block(end, lc::SACCH_TCH, first, &l2);
        }
        self.post_meas(p, end);
    }

    /// The SACCH uplink: never empty — what PH handed for it, or an idle block (the layer-1 header of the power level
    /// and timing advance in use, and a fill frame) **\[S\]**.
    fn sacch_ul<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, tn: u8, sub: u8, first: u32) {
        const IDLE: L2Block = [
            0x05, 0x00, 0x01, 0x03, 0x01, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
            0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
        ];
        let b = self.um(tn, UmChan::Sacch, sub, first);
        if !self.ul_valid[1] {
            self.ul_buf[1] = IDLE;
        }
        if let Some(air) = p.air.as_deref_mut() {
            air.ul(p.fx, &b, &self.ul_buf[1]);
        }
        self.ul_valid[1] = false;
        self.blocks_down = self.blocks_down.wrapping_add(1);
    }

    /// Dedicated on a TCH/F: six traffic blocks a 26-multiframe, each speech unless a FACCH block steals it; the
    /// SACCH/TF every 104 frames.
    fn tch_frame<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, fn_: u32, end: u64) {
        if let Some(first) = tdma::tchf_block_end(fn_) {
            let b = self.um(self.ded_tn, UmChan::Facch, 0, first);
            if let Some(l2) = Self::dl(p, &b) {
                self.post_block(end, lc::FACCH, first, &l2);
                self.facch_down = self.facch_down.wrapping_add(1);
            }
            if self.facch_n != 0 {
                if let Some(air) = p.air.as_deref_mut() {
                    air.ul(p.fx, &b, &self.facch_q[0]);
                }
                pop_block(&mut self.facch_q, &mut self.facch_n);
                self.facch_up = self.facch_up.wrapping_add(1);
                self.blocks_down = self.blocks_down.wrapping_add(1);
            }
        }
        if let Some(first) = tdma::tchf_sacch_end(fn_, self.ded_tn) {
            let tn = self.ded_tn;
            self.sacch_dl(p, tn, 0, first, end);
            self.sacch_ul(p, tn, 0, first);
        }
    }

    /// `DSP_GPRS DL_CONF_CHANGE_NOTE` (0x82) to the MCU's object 0x25, when a configuration with a downlink TBF
    /// applies: `[flags][FN u24][0][the downlink slots]`.
    pub(super) fn dl_conf_change_note<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, c: &[u8; 50], now: u64) {
        let (air, _) = self.air_fn(p, now);
        let [f2, f1, f0] = fn24(self.ctr_of(air));
        let pl = [0x00, f2, f1, f0, 0x00, slot_count(c[20])];
        self.post_at(
            now,
            res::DSP_GPRS,
            msg::gprs::OBJ_MCU,
            msg::gprs::OBJ_DSP,
            0x00,
            msg::gprs::DL_CONF_CHANGE_NOTE,
            &pl,
        );
        self.gprs_dl_notes = self.gprs_dl_notes.wrapping_add(1);
    }

    /// Whether the configuration is a single block on the PDCH (two-phase access, 44.018 §3.5.2.1.3.3): byte 30 names
    /// the configuration's base timeslot (bit 7, as the masks of bytes 20..21 name it) and there is no uplink TBF (byte
    /// 32 bit 7 clear, no USF in byte 24) (a golden move). \[C\] RM-37 03.10 configures its single block so (bytes
    /// 20..21 `80 00`, byte 24 0, byte 30 `0x80`, byte 32 0), its starting time two frames before the block the
    /// IMMEDIATE ASSIGNMENT names; LLE mode's DSP code then posts one `PD_BLOCK_REQUEST` as the configuration applies,
    /// its frame number three before the starting time's, and PH hands down the PACKET RESOURCE REQUEST it holds,
    /// stamped that frame number + 5 (the single block), which the DSP sends there (seen on family B in LLE mode). HLE
    /// mode sends it in the next uplink block, as PH's control blocks. Without the request PH hands down
    /// nothing (a request for any other frame number is not taken \[C\]). \[S\] Byte 30's reading.
    pub(super) const fn single_block(&self) -> bool {
        self.cfg[30] & 0x80 != 0 && self.cfg[32] & 0x80 == 0 && self.cfg[24] & 0x80 == 0
    }

    /// `DSP_GPRS DATA_SENT_STATUS` (0x81): `n` uplink data blocks asked for, Eb once one went.
    fn data_sent_status(&mut self, due: u64, fn_: u32, n: u32, sent: bool) {
        let [f2, f1, f0] = fn24(self.ctr_of(fn_));
        let pl = [
            ((if sent { 0x10u32 } else { 0 }) | (n & 15)) as u8,
            f2,
            f1,
            f0,
            0x00,
            slot_count(self.cfg[21]),
        ];
        self.post_at(
            due,
            res::DSP_GPRS,
            msg::gprs::OBJ_MCU,
            msg::gprs::OBJ_DSP,
            0x00,
            msg::gprs::DATA_SENT_STATUS,
            &pl,
        );
        self.gprs_req = self.gprs_req.wrapping_add(1);
    }

    /// Packet transfer on a PDCH: the 52-multiframe's radio blocks on the configure's timeslot, dynamic allocation.
    fn packet_frame<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, fn_: u32, end: u64) {
        if p.air.is_none() {
            return;
        }
        let uplink_tbf = self.cfg[32] & 0x80 != 0;
        if uplink_tbf && !self.pdch_primed {
            self.data_sent_status(end, fn_, 1, false);
            self.pdch_primed = true;
        }
        let Some((blk, first)) = tdma::pdch_block_end(fn_) else {
            return;
        };
        let b = self.um(self.pdch_tn, UmChan::Pdch, blk, first);
        if self.pdch_n != 0 {
            if let Some(air) = p.air.as_deref_mut() {
                air.ul(p.fx, &b, &self.pdch_q[0]);
            }
            // PD_CTRL_SENT_STATUS `[1][0][FN u16][octets 0..1]`: the block went (a golden move). [C] LLE mode's DSP
            // code posts it for every PH control block it sends, the FN the block's (PH's stamp); RM-37 03.10's MAC
            // takes the PACKET UPLINK ASSIGNMENT that answers its PACKET RESOURCE REQUEST only once it has. [S] The FN
            // of the block it goes in here, the next uplink block (the model's timing, not the stamp's).
            let f = self.ctr_of(first);
            let st = [
                0x01,
                0x00,
                (f >> 8) as u8,
                f as u8,
                self.pdch_q[0][0],
                self.pdch_q[0][1],
            ];
            self.post_l1(end, l1::PD_CTRL_SENT_STATUS, &st);
            pop_block(&mut self.pdch_q, &mut self.pdch_n);
            self.pdch_ul = self.pdch_ul.wrapping_add(1);
        } else if self.pdch_grant && self.gprs_n != 0 {
            if let Some(air) = p.air.as_deref_mut() {
                air.ul(p.fx, &b, &self.gprs_q[0]);
            }
            pop_block(&mut self.gprs_q, &mut self.gprs_n);
            self.pdch_ul = self.pdch_ul.wrapping_add(1);
            self.data_sent_status(end, fn_, 1, true);
        }
        self.pdch_grant = false;
        if let Some(l2) = Self::dl(p, &b) {
            if l2[0] >> 6 == 0 {
                let mut pl = [0u8; 10 + BLOCK_BYTES];
                pl[0] = lc::PDTCH;
                pl[1] = self.serv_bsic;
                pl[3..6].copy_from_slice(&fn24(self.ctr_of(first)));
                pl[6] = (self.serv_arfcn >> 8) as u8;
                pl[7] = self.serv_arfcn as u8;
                pl[10..].copy_from_slice(&l2);
                self.post_at(
                    end,
                    res::DSP_GPRS,
                    msg::gprs::OBJ_MCU,
                    msg::gprs::OBJ_DSP,
                    0x00,
                    msg::gprs::RECEIVED_BLOCK,
                    &pl,
                );
                self.gprs_dl = self.gprs_dl.wrapping_add(1);
            } else {
                self.post_block(end, lc::PDTCH, first, &l2);
            }
            self.pdch_dl = self.pdch_dl.wrapping_add(1);
            let v_usf = self.cfg[24];
            if v_usf & 0x80 != 0 && l2[0] & 7 == (v_usf >> 4) & 7 {
                let [f2, f1, f0] = fn24(self.ctr_of(first));
                let rq = [0x00, f2, f1, f0];
                self.post_l1(end, l1::PD_BLOCK_REQUEST, &rq);
                self.pdch_usf = self.pdch_usf.wrapping_add(1);
                self.pdch_grant = uplink_tbf;
            }
        }
    }

    /// Dedicated on an SDCCH/8: downlink blocks as they complete; ahead of each SDCCH uplink block a `BLOCK_REQUEST
    /// 0x80`, and the block on the air when it comes; the SACCH/8.
    fn dedicated_frame<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, fn_: u32, end: u64) {
        if p.air.is_none() {
            return;
        }
        if self.ded_type == l1::ch::TCHF {
            self.tch_frame(p, fn_, end);
            return;
        }
        let (dl, dl_sub) = tdma::sdcch8_dl_block_end(fn_);
        if dl == DedKind::Sdcch && dl_sub == self.ded_sub {
            let b = self.um(self.ded_tn, UmChan::Sdcch, dl_sub, tdma::fn_add(fn_, -3));
            if let Some(l2) = Self::dl(p, &b) {
                self.post_block(end, lc::SDCCH, b.frame, &l2);
            }
        }
        let (ahead, ahead_sub) = tdma::sdcch8_ul_block_start(tdma::fn_add(fn_, UL_REQ_LEAD_FRAMES + 1));
        if ahead == DedKind::Sdcch && ahead_sub == self.ded_sub {
            self.post_l1(end, l1::BLOCK_REQUEST, &[lc::SDCCH]);
            self.block_reqs = self.block_reqs.wrapping_add(1);
        }
        let start = tdma::fn_add(fn_, -3);
        let (ul, ul_sub) = tdma::sdcch8_ul_block_start(start);
        if ul == DedKind::Sdcch && ul_sub == self.ded_sub && self.ul_valid[0] {
            let b = self.um(self.ded_tn, UmChan::Sdcch, ul_sub, start);
            if let Some(air) = p.air.as_deref_mut() {
                air.ul(p.fx, &b, &self.ul_buf[0]);
            }
            self.ul_valid[0] = false;
            self.blocks_down = self.blocks_down.wrapping_add(1);
        }
        let tn = self.ded_tn;
        if dl == DedKind::Sacch && dl_sub == self.ded_sub {
            self.sacch_dl(p, tn, dl_sub, tdma::fn_add(fn_, -3), end);
        }
        if ul == DedKind::Sacch && ul_sub == self.ded_sub {
            self.sacch_ul(p, tn, ul_sub, start);
        }
    }

    /// The DSP's TDMA timer: at every frame boundary it publishes its frame counter in the API RAM, high half first
    /// (the API-RAM back door: written directly, not through the bus).
    fn publish_fn<W: Wiring + ?Sized>(&self, p: &mut DspPorts<'_, W>, fn_starting: u32) {
        let c = self.ctr_of(fn_starting);
        let mask = p.mdi.mask();
        let ram = p.mdi.ram_mut();
        mdi::wr16(ram, mask, mdi::DSP_FN_HI, (c >> 16) as u16);
        mdi::wr16(ram, mask, mdi::DSP_FN_LO, c as u16);
    }

    /// Layer 1's next activity, in frames from the frame whose counter is `c`: camped on a paging group, its paging
    /// block a frame ahead \[D\]; busy every frame, its next multiframe \[S\]; nothing asked, the longest paging cycle
    /// \[S\].
    fn next_wake_frames(&self, c: u32) -> u32 {
        let drx = self.mode == Mode::Camp
            && self.rx_ccch_blk >= 0
            && !self.rx_ccch_all
            && !self.rx_bcch
            && !self.own_bcch
            && !self.rach_pending;
        if drx {
            let p = if self.pag_period != 0 {
                u32::from(self.pag_period)
            } else {
                1
            };
            let start = u32::from(tdma::mf51_v_ccch_start(self.rx_ccch_blk as u8));
            let m = c / 51;
            for k in 0..=p + 1 {
                if (m + k) % p != u32::from(self.pag_phase) % p {
                    continue;
                }
                let f = (m + k)
                    .wrapping_mul(51)
                    .wrapping_add(start)
                    .wrapping_sub(WAKE_LEAD_FRAMES);
                if f > c {
                    return f - c;
                }
            }
        }
        if self.mode != Mode::Idle || self.rach_pending {
            return BUSY_WAKE_FRAMES - c % BUSY_WAKE_FRAMES;
        }
        IDLE_WAKE_FRAMES - c % IDLE_WAKE_FRAMES
    }

    /// Registers the wake-up for the frame starting at `t_start` (counter `c`), if it moved or the last one arrived:
    /// RET = SCC + the sleep clocks to it, through the CTSI's sleep controller (the sleep-port back door). Arrivals a
    /// controller sync finds are applied at the sync's point: `read_scc`'s before `ev_ret` is reassigned, `write_ret`'s
    /// after.
    fn schedule_wake<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, c: u32, t_start: u64, now: u64) {
        let s = self.sleep;
        if !s.attached || s.sc_ticks_num == 0 || s.sc_ticks_den == 0 {
            return;
        }
        let Some(port) = p.sleep.as_deref_mut() else { return };
        let at = t_start.wrapping_add(u64::from(self.next_wake_frames(c)).wrapping_mul(self.ticks_per_frame));
        if self.ev_armed && !self.ev_due && at == self.ev_at {
            return;
        }
        let sc = if at > now {
            (at - now).wrapping_mul(u64::from(s.sc_ticks_den)) / s.sc_ticks_num
        } else {
            0
        };
        let read = port.read_scc(now, p.fx);
        for _ in 0..read.arrivals.count {
            self.regevent(read.arrivals.ret);
        }
        let add = if sc != 0 { sc as u32 } else { 1 };
        self.ev_ret = read.scc.wrapping_add(add) & SCC_MASK;
        let arr = port.write_ret(now, p.fx, self.ev_ret);
        for _ in 0..arr.count {
            self.regevent(arr.ret);
        }
        self.ev_at = at;
        self.ev_armed = true;
        self.ev_due = false;
        self.n_ev_registered = self.n_ev_registered.wrapping_add(1);
    }

    /// Every frame that ended at `end`; `now` is the tick's.
    pub(super) fn run_frame<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, end: u64, now: u64) {
        let (fn_, _) = self.air_fn(p, end.wrapping_sub(1)); // the frame that ended
        self.publish_fn(p, tdma::fn_add(fn_, 1));
        match self.mode {
            Mode::Search => self.search_frame(p, fn_, end),
            Mode::Camp => self.camp_frame(p, fn_, end),
            Mode::Dedicated => self.dedicated_frame(p, fn_, end),
            Mode::Packet => self.packet_frame(p, fn_, end),
            Mode::Idle => {}
        }
        if self.rach_pending && self.mode == Mode::Camp {
            self.rach_frame(p, fn_, end);
        }
        if self.cfg_pend_n != 0 {
            let c = self.ctr_of(tdma::fn_add(fn_, 1));
            self.apply_pending(p, c, end);
        }
        let c = self.ctr_of(tdma::fn_add(fn_, 1));
        self.schedule_wake(p, c, end, now);
    }
}

/// The oldest block out of a queue; the last row keeps its old bytes (moved, not cleared).
fn pop_block<const N: usize>(q: &mut [L2Block; N], n: &mut u32) {
    q.copy_within(1..*n as usize, 0);
    *n -= 1;
}
