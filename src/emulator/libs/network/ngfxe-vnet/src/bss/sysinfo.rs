// SPDX-License-Identifier: MPL-2.0

//! System Information (44.018 §9.1.31 ff.): SI1, SI2, SI3, SI4 and SI13 in the BCCH norm block as 45.002 §6.3.1.3
//! schedules them by TC, and SI5 and SI6 on the SACCH.

use super::*;
use ngfxe_gsm::cbs;

/// A downlink SACCH block's layer-1 header: ordered power level 5, timing advance 0 (44.004 §7.1).
pub(super) const SACCH_L1: [u8; 2] = [0x05, 0x00];

impl Vnet {
    fn si1(&self, out: &mut L2Block) {
        let mut m = [0u8; 22];
        m[0] = 0x06; // RR, SI type 1
        m[1] = 0x19;
        ie::bitmap0(self.cell.arfcn, &mut m[2..18]); // Cell Channel Description
        ie::rach_ctl(&mut m[18..21]);
        m[21] = 0x2B; // SI1 rest octets: none
        b4(out, &m, 21);
    }

    fn si2(out: &mut L2Block) {
        let mut m = [0u8; 22];
        m[0] = 0x06; // SI type 2
        m[1] = 0x1A;
        // m[2..18]: no neighbours
        m[18] = 0xFF; // NCC permitted: all
        ie::rach_ctl(&mut m[19..22]);
        b4(out, &m, 22);
    }

    fn si3(&self, out: &mut L2Block) {
        let mut m = [0u8; 22];
        m[0] = 0x06; // SI type 3
        m[1] = 0x1B;
        m[2] = (self.cell.ci >> 8) as u8;
        m[3] = self.cell.ci as u8;
        let c = &self.cell;
        ie::lai(c.mcc, c.mnc, c.mnc3, c.lac, &mut m[4..9]);
        // Control Channel Description, 44.018 10.5.2.11: ATT = 1 (IMSI attach and detach), BS_AG_BLKS_RES,
        // CCCH_CONF 000 (one non-combined CCCH); BS_PA_MFRMS (the field is the count - 2); T3212.
        m[9] = ((1 << 6) | (CELL_AG_BLKS << 3)) as u8;
        m[10] = (CELL_PA_MFRMS - 2) as u8;
        m[11] = c.t3212;
        // Cell Options (BCCH), 10.5.2.3: DTX not used by the MS (10b), radio link timeout 64 SACCH blocks (15).
        m[12] = (2 << 4) | 0x0F;
        ie::cell_sel(&mut m[13..15]);
        ie::rach_ctl(&mut m[15..18]);
        // SI 3 Rest Octets, 10.5.2.34: no optional selection parameters, power offset, SI2ter, early classmark
        // sending or scheduling (L each); with GPRS the GPRS Indicator (H, RA COLOUR 0, SI13 POSITION 0 = BCCH
        // norm); then padding.
        let mut w = CsnWriter::new(&mut m[18..22], true);
        for _ in 0..5 {
            w.L();
        }
        if c.gprs {
            w.H();
            w.put(0, 3);
            w.put(0, 1);
        }
        b4(out, &m, 18);
    }

    fn si4(&self, out: &mut L2Block) {
        let mut m = [0u8; 22];
        m[0] = 0x06; // SI type 4
        m[1] = 0x1C;
        let c = &self.cell;
        ie::lai(c.mcc, c.mnc, c.mnc3, c.lac, &mut m[2..7]);
        ie::cell_sel(&mut m[7..9]);
        ie::rach_ctl(&mut m[9..12]);
        let mut len = 12;
        if self.broadcast.is_some() {
            // CBCH Channel Description, 10.5.2.5: the SDCCH/8 subchannel, the carrier, no hopping
            m[12] = 0x64;
            m[13] = 0x40 | (cbs::SUBCHANNEL << 3) | (c.sdcch_tn & 7);
            m[14] = ((c.bsic & 7) << 5) | ((c.arfcn >> 8) & 3) as u8;
            m[15] = c.arfcn as u8;
            len = 16;
        }
        // SI 4 Rest Octets, 10.5.2.35: SI4 rest octets_O (no selection parameters, no power offset: L, L; the GPRS
        // Indicator as in SI3); the L and Break Indicator L after it are padding.
        let mut w = CsnWriter::new(&mut m[len..22], true);
        w.L();
        w.L();
        if c.gprs {
            w.H();
            w.put(0, 3);
            w.put(0, 1);
        }
        b4(out, &m, len as u32);
    }

    /// SI 13 (44.018 §9.1.43a): the cell's GPRS parameters, on the BCCH norm at TC 4 (45.002 §6.3.1.3, SI13 POSITION
    /// 0). The L2 pseudo length is 0: the message is the header and its rest octets (10.5.2.37b): no SI13 change mark
    /// or GPRS mobile allocation, no PBCCH, the GPRS Cell Options (44.060 §12.24) and the GPRS Power Control Parameters
    /// (44.060 §12.9a, all 0); no release-99 additions (padding).
    fn si13(&self, out: &mut L2Block) {
        let mut m = [0u8; 22];
        m[0] = 0x06; // SI type 13
        m[1] = 0x00;
        let mut w = CsnWriter::new(&mut m[2..22], true);
        w.H();
        w.put(0, 3); // BCCH_CHANGE_MARK
        w.put(0, 4); // SI_CHANGE_FIELD
        w.put(0, 1); // no SI13_CHANGE_MARK
        w.put(0, 1); // PBCCH not present
        w.put(u32::from(self.cell.rac), 8);
        w.put(0, 1); // SPGC_CCCH_SUP
        w.put(6, 3); // PRIORITY_ACCESS_THR
        w.put(0, 2); // NETWORK_CONTROL_ORDER
        w.put(1, 2); // NMO II
        w.put(3, 3); // T3168: (3+1) x 500 ms
        w.put(0, 3); // T3192: 500 ms
        w.put(0, 3); // DRX_TIMER_MAX
        w.put(0, 1); // ACCESS_BURST_TYPE 8-bit
        w.put(1, 1); // CONTROL_ACK_TYPE block
        w.put(6, 4); // BS_CV_MAX
        w.put(0, 1); // no PAN
        w.put(0, 1); // no extension
        w.put(0, 4); // ALPHA
        w.put(0, 5); // T_AVG_W
        w.put(0, 5); // T_AVG_T
        w.put(0, 1); // PC_MEAS_CHAN
        w.put(0, 4); // N_AVG_I
        b4(out, &m, 0);
    }

    /// The SI type 45.002 §6.3.1.3 schedules by TC in the BCCH norm block: 0 SI1, 1 SI2, 2 and 6 SI3, 3 and 7 SI4; 4
    /// and 5, for optional types this cell does not send, repeat SI2 and SI1 (SI13 on TC 4 with GPRS).
    pub(super) fn bcch_block(&self, fn_: u32, out: &mut L2Block) {
        match tdma::bcch_tc(fn_) {
            4 => {
                if self.cell.gprs {
                    self.si13(out);
                } else {
                    Vnet::si2(out);
                }
            }
            0 | 5 => self.si1(out),
            1 => Vnet::si2(out),
            2 | 6 => self.si3(out),
            _ => self.si4(out),
        }
    }

    /// SI5 and SI6 (44.018 §9.1.37, §9.1.40) on the downlink SACCH, in UI frames behind [`SACCH_L1`].
    pub(super) fn sacch_block(&self, k: u32, out: &mut L2Block) {
        let mut m = [0u8; 18];
        out[..2].copy_from_slice(&SACCH_L1);
        let len = if k.is_multiple_of(2) {
            m[0] = 0x06; // SI type 5
            m[1] = 0x1D;
            // m[2..18]: no neighbours
            18
        } else {
            m[0] = 0x06; // SI type 6
            m[1] = 0x1E;
            m[2] = (self.cell.ci >> 8) as u8;
            m[3] = self.cell.ci as u8;
            let c = &self.cell;
            ie::lai(c.mcc, c.mnc, c.mnc3, c.lac, &mut m[4..9]);
            m[9] = (2 << 4) | 0x0F; // Cell Options (SACCH)
            m[10] = 0xFF; // NCC permitted
            11
        };
        lapdm::ui(0, &m[..len], &mut out[2..]);
    }
}
