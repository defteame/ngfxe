// SPDX-License-Identifier: MPL-2.0

//! **The radio and the timebase**: the level of a carrier, the cell frame on the air and when it began, the DSP's
//! frame counter; a block or a measurement off the air, posted.

use super::*;

impl HleDsp {
    pub(super) fn rxlev<W: Wiring + ?Sized>(p: &DspPorts<'_, W>, arfcn: u16) -> i32 {
        p.air.as_deref().map_or(NOISE_DBM, |a| a.rxlev(arfcn))
    }

    /// A block on the serving carrier: timeslot `tn`, its channel, subchannel and first frame.
    pub(super) const fn um(&self, tn: u8, chan: UmChan, sub: u8, frame: u32) -> UmBlock {
        UmBlock {
            arfcn: self.serv_arfcn,
            tn,
            chan,
            sub,
            frame,
        }
    }

    /// A downlink block off the air: its octets, when the radio has the block `b`.
    pub(super) fn dl<W: Wiring + ?Sized>(p: &mut DspPorts<'_, W>, b: &UmBlock) -> Option<L2Block> {
        let air = p.air.as_deref_mut()?;
        let mut l2 = [0u8; BLOCK_BYTES];
        air.dl(p.fx, b, &mut l2).then_some(l2)
    }

    /// The cell frame on the air at `now`, and when it began: the network's clock, or without one the frames counted
    /// from tick 0.
    pub(super) fn air_fn<W: Wiring + ?Sized>(&self, p: &mut DspPorts<'_, W>, now: u64) -> (u32, u64) {
        if let Some(a) = p.air.as_deref_mut() {
            let c = a.clock(now);
            return (c.frame, c.start);
        }
        let start = now - now % self.ticks_per_frame;
        (
            ((now / self.ticks_per_frame) % u64::from(tdma::HYPERFRAME)) as u32,
            start,
        )
    }

    pub(super) fn frames_on<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, now: u64) {
        let (_, start) = self.air_fn(p, now);
        self.frame_next = start.wrapping_add(self.ticks_per_frame);
    }

    /// The DSP's counter for cell frame `fn_`.
    pub(super) fn ctr_of(&self, fn_: u32) -> u32 {
        tdma::fn_add(fn_, i64::from(self.fn_k))
    }

    /// `RECEIVED_BLOCK` (0x80): `[LC][BSIC][status][FN u24][ARFCN u16][timing s16][23-octet block]`.
    pub(super) fn post_block(&mut self, due: u64, code: u8, fn_: u32, blk: &[u8]) {
        let mut pl = [0u8; 10 + BLOCK_BYTES];
        let f = self.ctr_of(fn_);
        pl[0] = code;
        pl[1] = self.serv_bsic;
        pl[2] = 0x00;
        pl[3..6].copy_from_slice(&fn24(f));
        pl[6] = (self.serv_arfcn >> 8) as u8;
        pl[7] = self.serv_arfcn as u8;
        let n = blk.len().min(BLOCK_BYTES);
        pl[10..10 + n].copy_from_slice(&blk[..n]);
        self.post_l1(due, l1::RECEIVED_BLOCK, &pl);
        self.blocks_up = self.blocks_up.wrapping_add(1);
    }

    /// `RSSI_RESULTS` (0x83): `[flags][n][level s8][level s8][ARFCN u16]` — one measurement of the serving carrier.
    pub(super) fn post_meas<W: Wiring + ?Sized>(&mut self, p: &DspPorts<'_, W>, due: u64) {
        let lev = s8(Self::rxlev(p, self.serv_arfcn));
        let pl = [
            0x00,
            0x01,
            lev,
            lev,
            (self.serv_arfcn >> 8) as u8,
            self.serv_arfcn as u8,
        ];
        self.post_l1(due, l1::RSSI_RESULTS, &pl);
        self.meas = self.meas.wrapping_add(1);
    }
}
