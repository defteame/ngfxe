// SPDX-License-Identifier: MPL-2.0

//! The dedicated channel: its next downlink block (SAPI 0, SAPI 3, the fill), the TCH/F assignment (44.018 §3.4.3),
//! and the uplink's frames to the link layer and the MSC.

use super::*;

impl Vnet {
    /// The main signalling channel's next downlink block: on an SDCCH SAPI 0, else SAPI 3 (short messages), else the
    /// fill frame; on a TCH/F SAPI 0 only, stealing a speech block (FACCH). Frees the channel once the MS has
    /// disconnected and our UA is out, or a released MS stays quiet past the guard. A request that waits for a text is
    /// answered after [`REQUEST_WAIT_BLOCKS`] of them at the latest. Returns whether a block went out.
    pub(super) fn ded_dl(&mut self, fx: &mut Effects, di: usize, out: &mut L2Block) -> bool {
        let d = &mut self.ded[di];
        let tch = d.chan == CHAN_TCHF;
        let mut sent = d.l2[0].tx(out);
        if !sent && !tch {
            if !d.l2[1].tx(out) {
                lapdm::fill(out);
            }
            sent = true;
        }
        // freed if disconnected, else if released and idle past the guard: the count moves only when the first fails
        if (d.disconnected && d.l2[0].idle())
            || (d.wait == Wait::Release && d.l2[0].idle() && {
                d.idle_blocks = d.idle_blocks.wrapping_add(1);
                d.idle_blocks > RELEASE_GUARD_BLOCKS
            })
        {
            self.ded_free(fx, di);
        }
        let d = &mut self.ded[di];
        if d.request_waits() {
            d.idle_blocks = d.idle_blocks.wrapping_add(1);
            if d.idle_blocks >= REQUEST_WAIT_BLOCKS {
                self.request_answered(fx, di); // the text isn't over yet: it stays held, and is sent again
            }
        }
        sent
    }

    /// Assigns the cell's TCH/F to the connection on `di` (44.018 §3.4.3) with an ASSIGNMENT COMMAND on its main
    /// signalling link; the connection moves once the MS reports completion on the TCH/F. False if the TCH/F is taken.
    pub(crate) fn assign_tch(&mut self, fx: &mut Effects, di: usize) -> bool {
        if self.ded_find(CHAN_TCHF, self.cell.tch_tn, 0).is_some() {
            return false;
        }
        let Some(ti) = self.ded_alloc() else { return false };
        // The connection (the MS's identity and purpose) continues on the TCH/F; the link layer restarts there with
        // the MS's SABM.
        let tch_tn = self.cell.tch_tn;
        let (src, dst) = if ti < di {
            let (lo, hi) = self.ded.split_at_mut(di);
            (&hi[0], &mut lo[ti])
        } else {
            let (lo, hi) = self.ded.split_at_mut(ti);
            (&lo[di], &mut hi[0])
        };
        dst.clone_from(src); // then the TCH/F's fields
        dst.chan = CHAN_TCHF;
        dst.tn = tch_tn;
        dst.sub = 0;
        dst.moving_to = -1;
        dst.idle_blocks = 0;
        dst.sacch_n = 0;
        dst.wait = Wait::None;
        dst.disconnected = false;
        dst.l2 = [Lapdm::new(0, 20), Lapdm::new(3, 18)];
        self.ded[di].moving_to = ti as i32;
        // ASSIGNMENT COMMAND, 44.018 §9.1.2: the description of the first channel after time (10.5.2.5a: TCH/F +
        // ACCHs, the timeslot; TSC = BCC, no hopping, the BCCH carrier), the power command (10.5.2.28: level 5), and
        // the channel mode (10.5.2.6, IEI 0x63: speech full rate version 1, or the version `codec` names).
        let a = self.cell.arfcn & 0x3FF;
        let m: [u8; 8] = [
            PD_RR,
            rr::ASSIGNMENT_COMMAND,
            0x08 | (self.cell.tch_tn & 7),
            ((self.cell.bsic & 7) << 5) | (a >> 8) as u8,
            a as u8,
            0x05,
            0x63,
            self.codec.channel_mode(),
        ];
        // with the adaptive multi-rate, its MultiRate configuration (10.5.2.21aa, IEI 0x03): multirate speech version
        // 1, noise suppression on, the implicit initial codec mode, one codec mode in the set (no thresholds)
        if let Some(set) = self.codec.amr_set() {
            let mut with = [0u8; 12];
            with[..8].copy_from_slice(&m);
            with[8..].copy_from_slice(&[0x03, 0x02, 0x20, set]);
            let _ = self.ded[di].l2[0].send(&with);
        } else {
            let _ = self.ded[di].l2[0].send(&m);
        }
        inc(&mut self.n_tch_assign);
        vlog!(
            self,
            fx,
            "VNET msc: ASSIGNMENT COMMAND (TCH/F on TN {})",
            self.cell.tch_tn
        );
        true
    }

    pub(super) fn ded_ul(&mut self, fx: &mut Effects, di: usize, f: &[u8]) {
        let mut l3 = [0u8; L3_MAX];
        let sapi = (f[0] >> 2) & 7;
        if sapi != 0 && sapi != 3 {
            return;
        }
        let l = &mut self.ded[di].l2[usize::from(sapi == 3)];
        let (ev, n) = l.rx(f, &mut l3);
        let l3 = &l3[..n];
        match ev {
            LapdmEvent::EstInd => {
                self.log_hex(fx, "l3 up (SABM)", l3);
                self.msc_l3(fx, di, sapi, l3);
            }
            LapdmEvent::DataInd | LapdmEvent::UnitInd => {
                self.log_hex(fx, "l3 up", l3);
                self.msc_l3(fx, di, sapi, l3);
            }
            LapdmEvent::EstConf => {
                vlog!(self, fx, "VNET sapi {sapi} up (UA)");
                self.msc_link(fx, di, sapi, true);
            }
            LapdmEvent::RelInd => {
                if sapi == 0 {
                    self.msc_released(fx, di);
                } else {
                    self.msc_link(fx, di, sapi, false);
                }
            }
            LapdmEvent::None => {}
        }
    }
}
