// SPDX-License-Identifier: MPL-2.0

//! **Layer 1's requests** (resource `0xF0`, and the RLC's `DSP_GPRS` blocks): the scan, the search list, a channel's
//! configuration — at once or at its starting time — the access burst, the blocks PH and the RLC hand down, the
//! serving cell's BCCH and SI 13, the packet channel's cancel and quality measurements, the stop.

use super::*;

impl HleDsp {
    /// `SCAN_CHANNELS` (0x55, and 0x57 camped): every carrier of the bands measured, the strongest 40 reported,
    /// strongest first, in `ALL_RSSI_RESULTS`.
    pub(super) fn on_scan<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        let mut arfcn = [0u16; SCAN_CAP];
        let mut lev = [0i32; SCAN_CAP];
        let mut used = [false; SCAN_CAP];
        let mask = if m.len() > 10 { m[10] } else { 0x01 };
        let k = band_arfcns(mask, &mut arfcn);
        for i in 0..k {
            lev[i] = Self::rxlev(p, arfcn[i]);
        }
        let mut pl = [0u8; 2 + 4 * RSSI_RECORDS];
        for r in 0..RSSI_RECORDS {
            let mut best: Option<usize> = None;
            for i in 0..k {
                if !used[i] && best.is_none_or(|b| lev[i] > lev[b]) {
                    best = Some(i);
                }
            }
            let rec = &mut pl[2 + 4 * r..6 + 4 * r];
            let Some(b) = best else {
                rec[3] = 0x80;
                continue;
            };
            used[b] = true;
            rec[0] = (arfcn[b] >> 8) as u8;
            rec[1] = arfcn[b] as u8;
            rec[3] = s8(lev[b]);
        }
        let frames = (k as u64).div_ceil(MEAS_PER_FRAME); // (k + 6 - 1) / 6
        let due = now.wrapping_add(frames.wrapping_mul(self.ticks_per_frame));
        self.post_l1(due, l1::ALL_RSSI_RESULTS, &pl);
        self.scans = self.scans.wrapping_add(1);
    }

    /// `SEARCH_LIST` (0x56): up to 80 ARFCNs, 0xFFFF-filled, searched in order.
    pub(super) fn on_search(&mut self, m: &[u8]) {
        self.search_n = 0;
        self.search_i = 0;
        self.search_frames = 0;
        let mut o = 12usize;
        while o + 1 < m.len() && (self.search_n as usize) < SEARCH_MAX {
            let a = u16::from_be_bytes([m[o], m[o + 1]]);
            if a == 0xFFFF {
                break;
            }
            self.search[self.search_n as usize] = a;
            self.search_n += 1;
            o += 2;
        }
        self.searches = self.searches.wrapping_add(1);
        if self.search_n == 0 {
            return;
        }
        self.mode = Mode::Search;
    }

    /// `CHANNEL_CONFIGURE` (0x02), 50 payload octets: confirmed with its toggle and applied, or, with a starting time
    /// ahead, kept until it.
    ///
    /// **A configuration applied at once drops those still waiting for their starting time** (a golden move). \[C\] LLE
    /// mode, RM-37 04.40 (`--internet-late 104M`): the packet idle SI 13 read (a BCCH read, block type `0x50`, with a
    /// starting time) issued on the PDCH was followed by the paging block's configuration applied at once, and the
    /// DSP's code never applied the read (no confirmation at its starting time, the paging block read on); the MCU
    /// sends the read again after every configuration it makes at once while the read waits (RM-37 04.40 three times,
    /// LLE mode) and, back in packet idle, does not. A read applied minutes after the MCU has moved on leaves the phone
    /// in packet idle reading the BCCH alone, never its paging block (RM-37 04.40, RH-20 04.08: 123 s, a downlink
    /// assignment waiting on the CCCH), and on the PDCH leaving a downlink TBF it has just taken (RH-20 04.08's lost
    /// SYN-ACK). \[D\] That every configuration applied at once drops them (the DSP's rule as seen; the MCU's own
    /// resending supposes it).
    pub(super) fn on_configure<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        let pl = m.len().saturating_sub(10);
        let mut c = [0u8; 50];
        let n = pl.min(c.len());
        c[..n].copy_from_slice(&m[10..10 + n]);
        self.configures = self.configures.wrapping_add(1);
        if pl >= 20 && c[12] & 0x04 != 0 {
            let st = (u32::from(c[14]) << 8 | u32::from(c[15])) % ST_MODULUS;
            let (air, _) = self.air_fn(p, now);
            let cur = self.ctr_of(air) % ST_MODULUS;
            let ahead = (st + ST_MODULUS - cur) % ST_MODULUS;
            if ahead != 0 && ahead < ST_AHEAD_MAX {
                if c[7] == l1::ch::PDCH {
                    // a packet assignment answers the access: its retry ends (see `single_block`)
                    self.rach_pending = false;
                }
                if (self.cfg_pend_n as usize) < CFG_PEND {
                    self.cfg_pend[self.cfg_pend_n as usize] = c;
                    self.cfg_pend_n += 1;
                    self.cfg_deferred = self.cfg_deferred.wrapping_add(1);
                } else {
                    self.dropped = self.dropped.wrapping_add(1);
                }
                return;
            }
        }
        let cnf = (c[12] >> 6) & 1;
        let due = now.wrapping_add(self.ticks_per_frame);
        self.post_l1(due, l1::CHANNEL_CHANGED_CNF, &[cnf]);
        self.cfg = c;
        if pl >= 20 {
            // applied at once: the configurations waiting for their starting time are dropped (see above)
            self.cfg_pend_n = 0;
            let cfg = self.cfg;
            self.apply_configure(p, &cfg, now);
        }
    }

    /// The configurations whose starting time is the frame now starting, counter `c`, apply now, in the order they
    /// came, each confirmed as it applies.
    pub(super) fn apply_pending<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, c: u32, now: u64) {
        let mut k = 0usize;
        while k < self.cfg_pend_n as usize {
            let pc = self.cfg_pend[k];
            let st = (u32::from(pc[14]) << 8 | u32::from(pc[15])) % ST_MODULUS;
            if st != c % ST_MODULUS {
                k += 1;
                continue;
            }
            self.cfg = pc;
            let n = self.cfg_pend_n as usize;
            self.cfg_pend.copy_within(k + 1..n, k);
            self.cfg_pend_n -= 1;
            if self.cfg[7] == l1::ch::PDCH && self.single_block() {
                // the single block's request, once, as its configuration applies and before the confirmation (see
                // `single_block`): the frame number three before the starting time's
                let [f2, f1, f0] = fn24(tdma::fn_add(c, -3));
                let rq = [0x00, f2, f1, f0];
                self.post_l1(now, l1::PD_BLOCK_REQUEST, &rq);
                self.pdch_usf = self.pdch_usf.wrapping_add(1);
            }
            let cnf = (self.cfg[12] >> 6) & 1;
            self.post_l1(now, l1::CHANNEL_CHANGED_CNF, &[cnf]);
            let cfg = self.cfg;
            self.apply_configure(p, &cfg, now);
        }
    }

    /// The DSP adopts the new timing — the counter re-bases by the frame offset less the frame a timeslot shift
    /// carries into — and receives what bytes 7 and 8 name.
    ///
    /// **The timeslot shift** (a golden move): a shift of whole timeslots (bytes 4..5, a multiple of 625 quarter bits)
    /// is the move to the configuration's timeslot (byte 6); when layer 1 is not where that move starts — the move was
    /// made since the configuration was issued — neither the shift nor its frame offset (bytes 17..19) is applied
    /// again. \[C\] Every shift the MCU sends is the move between the timeslots of its configurations as it issues them
    /// (TS 0 → 1 `0x0271`, 1 → 0 `0x1117`, 0 → 3 `0x0753`, 3 → 0 `0x0C35`, RH-20 and RM-37, HLE and LLE mode); but a
    /// configuration held for its starting time applies after later ones: the packet idle SI 13 read issued on the PDCH
    /// (3 → 0) applied once layer 1 was back on TS 0, and a relative shift moved it five timeslots on and its frame
    /// offset one frame — a frame off the network's, every access burst's `RA_INFO` then naming the frame after the
    /// burst's, every IMMEDIATE ASSIGNMENT refused. \[D\] That the DSP positions itself by the timeslot (the same as
    /// the relative shift in every sequence without such a late configuration).
    fn apply_configure<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, c: &[u8; 50], now: u64) {
        let dt = u32::from(c[4]) << 8 | u32::from(c[5]);
        let df = (u32::from(c[17]) << 16 | u32::from(c[18]) << 8 | u32::from(c[19])) % tdma::HYPERFRAME;
        let made = dt != 0
            && dt.is_multiple_of(QB_PER_TS)
            && self.qb_pos.is_multiple_of(QB_PER_TS)
            && (u32::from(c[6] & 7) * QB_PER_TS + QB_PER_FRAME - self.qb_pos) % QB_PER_FRAME != dt % QB_PER_FRAME;
        // `made`: the move this configuration names was made after it was issued — layer 1 is on its timeslot's timing
        // already, and the frame offset that went with the move went with it
        if !made {
            self.qb_pos = self.qb_pos.wrapping_add(dt % QB_PER_FRAME);
            let carry = self.qb_pos >= QB_PER_FRAME;
            self.qb_pos %= QB_PER_FRAME;
            self.fn_k = tdma::fn_add(self.fn_k, i64::from(df) - i64::from(carry));
        }

        self.serv_arfcn = u16::from(c[10]) << 8 | u16::from(c[11]);
        self.serv_bsic = c[1];
        self.rx_bcch = c[8] == lc::BCCH;
        self.rx_ccch_all = false;
        self.rx_ccch_blk = -1;
        if c[8] == lc::CCCH {
            if c[7] == l1::ch::CCCH_EVERY || c[12] & 0x10 != 0 {
                self.rx_ccch_all = true;
            } else if c[7] >= l1::ch::CCCH_BLOCK0 && c[7] < l1::ch::CCCH_BLOCK0 + 9 {
                self.rx_ccch_blk = (c[7] - l1::ch::CCCH_BLOCK0) as i8;
            }
            self.pag_period = if c[3] != 0 { c[3] } else { 1 };
            self.pag_phase = c[16];
        }
        if c[8] == lc::CCCH {
            // back to packet idle: the last TBF's queued blocks are dropped
            self.pdch_n = 0;
            self.gprs_n = 0;
            self.pdch_primed = false;
            self.pdch_grant = false;
            self.pdch_dl_tbf = 0;
        }
        if c[7] == l1::ch::PDCH {
            // packet transfer supersedes idle mode, the packet access included; the same TBF back from a BCCH read
            // keeps its queued blocks
            let same = self.pdch_primed && self.pdch_tn == c[6] && self.pdch_tfi == c[32];
            self.mode = Mode::Packet;
            self.pdch_tn = c[6];
            self.pdch_tfi = c[32];
            self.rach_pending = false;
            self.pdch_grant = false;
            if !same {
                self.pdch_n = 0;
                self.gprs_n = 0;
                self.pdch_primed = false;
            }
            let dl = if c[29] & 0x20 != 0 { c[29] } else { 0 };
            if dl != 0 && dl != self.pdch_dl_tbf {
                self.dl_conf_change_note(p, c, now);
            }
            self.pdch_dl_tbf = dl;
        } else if c[7] == l1::ch::SDCCH8 || c[7] == l1::ch::TCHF {
            // a dedicated channel supersedes idle mode, an access burst included
            self.mode = Mode::Dedicated;
            self.ded_type = c[7];
            self.ded_tn = c[6];
            self.ded_sub = if c[7] == l1::ch::TCHF { 0 } else { c[3] };
            self.rach_pending = false;
            self.ul_valid = [false; 2];
            self.facch_n = 0;
        } else {
            self.mode = Mode::Camp;
        }
    }

    /// `IDLE_RA` (0x0C): `[?][mode][RA][delay]` and in mode 1 `[FN u16]`.
    pub(super) fn on_idle_ra(&mut self, m: &[u8]) {
        let n = m.len();
        if n < 14 {
            return;
        }
        self.rach_ra = m[12];
        self.rach_wait = u32::from(m[13]);
        self.rach_from_fn = m[11] == 1 && n >= 16;
        self.rach_fn16 = if n >= 16 {
            u16::from(m[14]) << 8 | u16::from(m[15])
        } else {
            0
        };
        self.rach_pending = true;
    }

    /// `DSP_GPRS SEND_BLOCK` (0xFD/0x01) from the RLC: `[flags][block type][block][0]`; a CS-1 block waits for an
    /// uplink block the MS is given, anything else is dropped.
    pub(super) fn on_gprs_send_block(&mut self, m: &[u8]) {
        self.gprs_down = self.gprs_down.wrapping_add(1);
        if m.len() < 12 + BLOCK_BYTES || m[11] != lc::PDTCH || self.gprs_n as usize >= GPRS_Q {
            self.dropped = self.dropped.wrapping_add(1);
            return;
        }
        let i = self.gprs_n as usize;
        self.gprs_q[i].copy_from_slice(&m[12..12 + BLOCK_BYTES]);
        self.gprs_n += 1;
    }

    /// `SEND_BLOCK` (0x1B), 28 payload octets `[?][LC][hdr 2][23-octet block][?]`.
    pub(super) fn on_send_block(&mut self, m: &[u8]) {
        if m.len() < 14 + BLOCK_BYTES {
            return;
        }
        let code = m[11];
        let blk = &m[14..14 + BLOCK_BYTES];
        self.sends = self.sends.wrapping_add(1);
        if code == lc::PDTCH {
            if (self.pdch_n as usize) < PDCH_Q {
                self.pdch_q[self.pdch_n as usize].copy_from_slice(blk);
                self.pdch_n += 1;
            }
            return;
        }
        if code == lc::FACCH || code == lc::FACCH_H {
            if is_fill(blk) || self.facch_n as usize >= FACCH_Q {
                return;
            }
            self.facch_q[self.facch_n as usize].copy_from_slice(blk);
            self.facch_n += 1;
        } else if code == lc::SACCH_TCH {
            // the TCH/F's code only: a quirk kept
            self.ul_buf[1][0] = m[12];
            self.ul_buf[1][1] = m[13];
            self.ul_buf[1][2..].copy_from_slice(&blk[..BLOCK_BYTES - 2]);
            self.ul_valid[1] = true;
        } else {
            self.ul_buf[0].copy_from_slice(blk);
            self.ul_valid[0] = true;
        }
    }

    /// `OWN_BCCH` (0x45): bit 0 of byte 0 is "read the serving cell's BCCH" \[D\].
    pub(super) fn on_own_bcch(&mut self, m: &[u8]) {
        if m.len() < 11 {
            return;
        }
        self.own_bcch = m[10] & 0x01 != 0;
    }

    /// `NMEAS_INSTRUCTIONS` (0x11) naming the serving cell (payload bytes 6..7 its ARFCN, byte 1 its BSIC, as the
    /// configuration's): the serving cell's SYSTEM INFORMATION 13 is read, the next BCCH norm block of TC 4 posted (a
    /// golden move). \[C\] LLE mode, RH-20 04.08: on a cell with GPRS the MCU sends it after its return to idle only
    /// when the BCCH blocks it read held no SI 13 (never on a cell without GPRS), and the DSP's code then posts the
    /// next TC 4 block (seen twice, the next BCCH norm block both times); without it the phone has no GPRS ("GPRS
    /// connection not available"). \[D\] That TC 4, SI 13's place, is what is read; the other octets' meaning \[U\].
    /// \[S\] A neighbour named: nothing (this cell has none).
    pub(super) fn on_nmeas(&mut self, m: &[u8]) {
        self.consumed = self.consumed.wrapping_add(1);
        if m.len() >= 18 && (u16::from(m[16]) << 8 | u16::from(m[17])) == self.serv_arfcn {
            self.si13_read = true;
        }
    }

    /// `PD_CANCEL_CONFIG_REQ` (0x26, no payload): every configuration waiting for its starting time is dropped and
    /// `PD_CANCEL_CONFIG_CONF` (0xA3, no payload) answers at once (a golden move). \[C\] RH-20 04.08's MAC sends it
    /// when a TBF's T3192 ends while an SI 13 read with a starting time is pending (it configures the CCCH, sends the
    /// read again, then the cancel) and does nothing more until the answer: without one the attach's ATTACH COMPLETE
    /// never goes, and the superseded read switches layer 1 off the next TBF's PDCH when its starting time comes. \[D\]
    /// What it cancels: the reads it has just superseded, the only configurations waiting. \[U\] The DSP's own answer's
    /// payload (LLE mode never took this path in the runs; the request carries none, so neither does the answer \[S\]).
    pub(super) fn on_cancel_config(&mut self, now: u64) {
        self.cfg_pend_n = 0;
        self.post_l1(now, l1::PD_CANCEL_CONFIG_CONF, &[]);
    }

    /// `PD_QUAL_MEAS_REQ` (0x24): the packet channel's quality measurements, answered at once with `0x82` `[0x70][0]
    /// [level][0 × 9]` (a golden move). \[C\] LLE mode, RH-20 04.08: the DSP's own code answers every `0x24` within 400
    /// steps with exactly these twelve octets, the third its serving level as its `RSSI_RESULTS` of the same run gives
    /// it, the rest as shown in every answer; RM-37 03.10's MAC asks it after a downlink TBF's final block and builds
    /// its PACKET DOWNLINK ACK/NACK only on the answer: without one no downlink TBF of family B ends acknowledged, and
    /// the PDP context's first N-PDU never goes. \[U\] What the first octet and the zeros mean; the level here is this
    /// layer 1's own encoding (its `RSSI_RESULTS`').
    pub(super) fn on_qual_meas<W: Wiring + ?Sized>(&mut self, p: &DspPorts<'_, W>, now: u64) {
        let lev = s8(Self::rxlev(p, self.serv_arfcn));
        self.post_l1(
            now,
            l1::PD_QUAL_MEAS_RESULT,
            &[0x70, 0x00, lev, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        );
    }

    /// `DEACTIVATE` (0x03): layer 1 stops.
    pub(super) fn on_deactivate(&mut self) {
        self.mode = Mode::Idle;
        self.rx_bcch = false;
        self.own_bcch = false;
        self.si13_read = false;
        self.rx_ccch_all = false;
        self.rx_ccch_blk = -1;
        self.rach_pending = false;
        self.search_n = 0;
        self.search_i = 0;
        self.cfg_pend_n = 0;
        self.pdch_n = 0;
        self.gprs_n = 0;
        self.pdch_primed = false;
        self.pdch_grant = false;
        self.pdch_dl_tbf = 0;
    }
}

/// The carriers a band mask names (\[D\] b0 GSM 900, b1 DCS 1800, b2 PCS 1900): what a power scan sweeps, band by
/// band in the mask's order, each band's carriers in [`band`]'s order (the scan's ties go to the first).
fn band_arfcns(mask: u8, out: &mut [u16; SCAN_CAP]) -> usize {
    let mut k = 0usize;
    for (bit, arfcns) in [(0x01, band::GSM900), (0x02, band::DCS1800), (0x04, band::PCS1900)] {
        if mask & bit == 0 {
            continue;
        }
        for a in arfcns.iter() {
            if k < SCAN_CAP {
                out[k] = a;
                k += 1;
            }
        }
    }
    k
}

/// PH's L2 fill frame (its template `0x015B6B14`: UI, SAPI 0, no information, 44.006 §5.4.2.3): the answer to a
/// block request it has nothing for.
fn is_fill(b: &[u8]) -> bool {
    b[0] == 0x01 && b[1] == 0x03 && b[2] == 0x01
}
