// SPDX-License-Identifier: MPL-2.0

//! The radio boundary served by this network (`impl AirL2 for Vnet`), and what the burst front end also reads (`impl
//! Engine for Vnet`).

use super::*;
use ngfxe_bts::{Engine, FarFrame, Layout};

/// The radio boundary, served by this network.
impl AirL2 for Vnet {
    fn rxlev(&self, arfcn: u16) -> i32 {
        if arfcn == self.cell.arfcn {
            self.cell.rxlev_dbm
        } else {
            NOISE_DBM
        }
    }

    fn sync(&self, arfcn: u16) -> Option<u8> {
        (arfcn == self.cell.arfcn).then_some(self.cell.bsic)
    }

    fn clock(&mut self, now: u64) -> AirClock {
        let k = now / self.ticks_per_frame;
        if self.run_from.is_none() {
            self.run_from = Some(self.now); // the run's first reading: 0, or the clock a snapshot restored
        }
        if now > self.now {
            self.now = now; // the network's own clock
        }
        AirClock {
            frame: (k % u64::from(tdma::HYPERFRAME)) as u32,
            start: k.wrapping_mul(self.ticks_per_frame),
        }
    }

    fn dl(&mut self, fx: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        if b.arfcn != self.cell.arfcn {
            return false;
        }
        match b.chan {
            UmChan::Bcch => {
                if b.tn != 0 {
                    return false;
                }
                self.bcch_block(b.frame, l2);
                inc(&mut self.n_bcch);
                true
            }
            UmChan::Ccch => {
                if b.tn != 0 {
                    return false;
                }
                // A page goes out in the subscriber's paging block while the network pages; an access grant in the
                // first CCCH block after the BSC's reaction time (44.018 §3.3.1.1.3: any CCCH block not used for
                // paging); every other block is the paging fill.
                if self.page_left != 0 && is_paging_block(cstr(&self.sub.imsi), b.frame, b.sub) {
                    paging_imsi(cstr(&self.sub.imsi), l2);
                    self.page_left -= 1;
                    inc(&mut self.n_page);
                    self.log_hex(fx, "pch", l2);
                    if self.page_left == 0 {
                        vout!(self, fx, "NET  paging unanswered: the phone is not reachable");
                        if self.call.state == CallState::MtPaging {
                            if !self.goes_on(fx, ngfxe_gsm::ss::code::CFNRC) {
                                inc(&mut self.calls_lost);
                            }
                            self.call.state = CallState::Null;
                        }
                        self.sc_unreachable(fx);
                        self.services_unreachable(fx);
                    }
                } else if self.gprs_ccch_ia(fx, b, l2) {
                    // a downlink TBF for the MS in packet idle, in its paging block (`dlassign.rs`)
                    self.log_hex(fx, "agch", l2);
                } else if self.agch_n != 0 && tdma::fn_sub(b.frame, self.agch_not_before[0]) < 0x0010_0000 {
                    *l2 = self.agch[0];
                    let n = self.agch_n as usize;
                    self.agch.copy_within(1..n, 0);
                    self.agch_not_before.copy_within(1..n, 0);
                    self.agch_n -= 1;
                    self.log_hex(fx, "agch", l2);
                } else {
                    paging_fill(l2);
                }
                inc(&mut self.n_ccch);
                true
            }
            UmChan::Sdcch | UmChan::Facch => {
                let Some(di) = self.ded_of_block(b) else {
                    return self.cbch_dl(b, l2);
                };
                if !self.ded_dl(fx, di, l2) {
                    return false;
                }
                if b.chan == UmChan::Facch {
                    inc(&mut self.n_facch_dl);
                }
                inc(&mut self.n_dl_ded);
                true
            }
            UmChan::Sacch => {
                let Some(di) = self.ded_of_block(b) else { return false };
                let k = self.ded[di].sacch_n;
                self.ded[di].sacch_n = k.wrapping_add(1);
                self.sacch_block(k, l2);
                true
            }
            UmChan::Pdch => self.gprs_pdch_dl(fx, b, l2),
            UmChan::None => false,
        }
    }

    fn ul(&mut self, fx: &mut Effects, b: &UmBlock, l2: &L2Block) {
        inc(&mut self.n_ul);
        self.log_ul(fx, b, l2);
        if b.chan == UmChan::Pdch {
            self.gprs_pdch_ul_block(fx, b, l2);
            return;
        }
        let Some(di) = self.ded_of_block(b) else { return };
        match b.chan {
            UmChan::Sdcch | UmChan::Facch => {
                if b.chan == UmChan::Facch {
                    inc(&mut self.n_facch_ul);
                }
                self.ded_ul(fx, di, l2);
            }
            UmChan::Sacch => self.ded_ul(fx, di, &l2[2..]), // past the L1 header
            _ => {}
        }
    }

    fn rach(&mut self, fx: &mut Effects, arfcn: u16, fn_: u32, ra: u8) {
        inc(&mut self.n_rach);
        if arfcn == self.cell.arfcn {
            self.on_rach(fx, fn_, ra);
        }
    }

    /// The PDCH's block in its scheme: the data blocks in [`Vnet::pdch_cs`]'s, the rest as [`AirL2::dl`] gives them.
    fn pdch_dl(&mut self, fx: &mut Effects, b: &UmBlock, blk: &mut PdchBlock) -> bool {
        if b.arfcn != self.cell.arfcn || b.chan != UmChan::Pdch {
            let mut l2 = [0u8; BLOCK_BYTES];
            let got = self.dl(fx, b, &mut l2);
            *blk = PdchBlock::cs1(&l2);
            return got;
        }
        let cs = self.pdch_cs;
        self.gprs_pdch_block(fx, b, blk, cs)
    }

    /// Takes the PDCH's block in its scheme, as [`AirL2::ul`] takes a CS-1 block.
    fn pdch_ul(&mut self, fx: &mut Effects, b: &UmBlock, blk: &PdchBlock) {
        if b.chan != UmChan::Pdch {
            if let Some(l2) = blk.l2() {
                self.ul(fx, b, &l2);
            }
            return;
        }
        inc(&mut self.n_ul);
        let octets = &blk.octets[..crate::gprs::whole_octets(blk.cs)];
        self.log_ul(fx, b, octets);
        self.gprs_pdch_ul_block(fx, b, octets);
    }
}

impl Vnet {
    /// `VNET ul fn= tn= ch= sub=:<octets>`: an uplink block, a CS-1 block or a PDCH block in its scheme.
    fn log_ul(&self, fx: &mut Effects, b: &UmBlock, octets: &[u8]) {
        vlog!(
            self,
            fx,
            "VNET ul fn={} tn={} ch={} sub={}:{}",
            b.frame,
            b.tn,
            b.chan as u8,
            b.sub,
            Hex(octets)
        );
    }
}

/// The burst front end's engine: the cell, and the dedicated channels read only.
impl Engine for Vnet {
    fn layout(&self) -> Layout {
        let c = &self.cell;
        Layout {
            arfcn: c.arfcn,
            bsic: c.bsic,
            sdcch_tn: c.sdcch_tn,
            tch_tn: c.tch_tn,
            pdch_tn: c.gprs.then_some(c.pdch_tn),
            pdch_more: if c.gprs {
                c.pdch_mask() & !(1 << (c.pdch_tn & 7))
            } else {
                0
            },
            rxlev_dbm: c.rxlev_dbm,
            ticks_per_frame: self.ticks_per_frame,
        }
    }

    fn tch_active(&self) -> bool {
        self.ded
            .iter()
            .any(|d| d.active && d.chan == CHAN_TCHF && d.tn == self.cell.tch_tn)
    }

    fn far_frame(&mut self, fx: &mut Effects, codec: Codec) -> FarFrame {
        Vnet::far_frame(self, fx, codec)
    }
}
