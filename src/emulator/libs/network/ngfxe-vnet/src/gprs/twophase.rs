// SPDX-License-Identifier: MPL-2.0

//! Two-phase packet access (3GPP TS 44.018 §3.5.2.1.3.3, 44.060 §7.1.3), which RM-37's builds use for a PDP context's
//! data (\[C\]: after the ACTIVATE PDP CONTEXT ACCEPT every packet access of family B is a CHANNEL REQUEST `01110xxx`,
//! "single block packet access"; answered as a circuit-switched request, each took an SDCCH the MS never used, until
//! the SDCCHs ran out).
//!
//! The burst gets an IMMEDIATE ASSIGNMENT of a single block, at the first uplink radio block [`SINGLE_BLOCK_AFTER`]
//! frames after it. In that block the MS sends a PACKET RESOURCE REQUEST with its TLLI, and the network answers on the
//! PDCH with a PACKET UPLINK ASSIGNMENT addressed by that TLLI: dynamic allocation with the one-phase access's TFI and
//! USF (44.060 §7.1.3.2). The uplink TBF then runs as a one-phase one, contention resolved (the MS sends no TLLI in its
//! data blocks).
//!
//! An MS asking this way has no uplink TBF (with one it would name its Global TFI, §11.2.16), so one the network still
//! holds for it was left in an abnormal release (§8.7; the 7250i's T3190 ran out mid-MMS \[C\]) and ends.

use ngfxe_gsm::csn1::CsnWriter;
use ngfxe_gsm::rlcmac;
use ngfxe_um::{BLOCK_BYTES, L2Block};

use crate::bss::{b4, ia_head};
use crate::gprs::{GPRS_TFI, GPRS_USF, UlTbf};
use crate::{Effects, Vnet, inc, vlog};

/// \[S\] Frames from the access burst to the single block: the BSC's reaction time, the AGCH, the MS's.
pub const SINGLE_BLOCK_AFTER: u32 = 60;
/// \[S\] Downlink blocks from a PACKET RESOURCE REQUEST to its PACKET UPLINK ASSIGNMENT: the BSC's reaction time. The
/// MS's MAC takes the assignment only after its layer 1 reports the request sent (`PD_CTRL_SENT_STATUS`).
pub const PUA_AFTER_BLOCKS: u8 = 4;
impl Vnet {
    /// A CHANNEL REQUEST for single block packet access (`01110xxx`) on a GPRS cell: queues the single block's
    /// IMMEDIATE ASSIGNMENT on the AGCH. False when `ra` is not one.
    pub(crate) fn gprs_single_block(&mut self, fx: &mut Effects, fn_: u32, ra: u8) -> bool {
        if !self.cell.gprs || ra & 0xF8 != 0x70 {
            return false;
        }
        let mut at = ngfxe_gsm::tdma::fn_add(fn_, i64::from(SINGLE_BLOCK_AFTER));
        while !ngfxe_gsm::tdma::pdch_block_start(at) {
            at = ngfxe_gsm::tdma::fn_add(at, 1);
        }
        let mut l2 = [0u8; BLOCK_BYTES];
        ia_single_block(self, fn_, ra, at, &mut l2);
        inc(&mut self.gprs.n_access);
        if self.agch_push(&l2, fn_) {
            inc(&mut self.user_plane.n_single_block);
            vlog!(
                self,
                fx,
                "VNET gprs: single block packet access ra=0x{ra:02X} fn={fn_} -> the block at fn={at} on TN {}",
                self.cell.pdch_tn
            );
        }
        true
    }

    /// A PACKET RESOURCE REQUEST with the MS's TLLI: an uplink TBF, assigned on the PDCH by that TLLI.
    pub(crate) fn gprs_resource_request(&mut self, fx: &mut Effects, tlli: u32) {
        if self.user_plane.pua_wait != 0 {
            return;
        }
        if self.gprs.ul.active {
            self.release_ul(fx, "the MS asks for another");
        }
        self.gprs_dl_not_heard(fx);
        self.user_plane.pua_wait = PUA_AFTER_BLOCKS;
        self.user_plane.pua_tlli = tlli;
        vlog!(self, fx, "VNET gprs: PACKET RESOURCE REQUEST tlli={tlli:08X}");
    }

    /// Sends the PACKET UPLINK ASSIGNMENT a PACKET RESOURCE REQUEST waits for when its delay is up (in PDCH downlink
    /// blocks).
    pub(crate) fn gprs_pua_tick(&mut self, fx: &mut Effects) {
        if self.user_plane.pua_wait == 0 {
            return;
        }
        self.user_plane.pua_wait -= 1;
        if self.user_plane.pua_wait != 0 {
            return;
        }
        let tlli = self.user_plane.pua_tlli;
        let g = &mut self.gprs;
        if g.ul.active {
            return;
        }
        let mut blk = [0u8; BLOCK_BYTES];
        rlcmac::pua_tlli(&mut blk, 0, tlli, self.cell.pdch_tn, GPRS_TFI, GPRS_USF);
        if !g.ctl_push(&blk) {
            return;
        }
        g.ul = UlTbf {
            active: true,
            tfi: GPRS_TFI,
            usf: GPRS_USF,
            has_tlli: true,
            tlli,
            ..UlTbf::default()
        };
        g.sgsn.tlli = tlli;
        inc(&mut g.n_pua);
        self.user_plane.ul_resolved = true; // 44.060 §7.1.3.3: the assignment by the TLLI resolves the contention
        vlog!(
            self,
            fx,
            "VNET gprs: uplink TBF {GPRS_TFI} USF {GPRS_USF} assigned by the TLLI {tlli:08X}"
        );
    }
}

/// IMMEDIATE ASSIGNMENT of a single block (44.018 §9.1.18): the one-phase access's head (`gprs.rs`'s `ia_uplink`), then
/// IA Rest Octets (§10.5.2.16) with a Single Block Allocation starting at `at` (§10.5.2.38's T1' T3 T2), field by field
/// below.
fn ia_single_block(v: &Vnet, rach_fn: u32, ra: u8, at: u32, l2: &mut L2Block) {
    let mut m = [0u8; 22];
    ia_head(&mut m, 0x10, 0x08 | (v.cell.pdch_tn & 7), &v.cell, ra, rach_fn);
    let (s1, s3, s2) = ((at / 1326) % 32, at % 51, at % 26);
    let mut c = CsnWriter::new(&mut m[11..22], true);
    c.H();
    c.H();
    c.put(0, 2); // Packet Uplink Assignment
    c.put(0, 1); // Single Block Allocation
    c.put(0, 1); // no ALPHA
    c.put(0, 5); // GAMMA
    c.put(1, 2); // 01
    c.put(s1, 5); // TBF_STARTING_TIME: T1'
    c.put(s3, 6); //   T3
    c.put(s2, 5); //   T2
    c.L(); // no P0
    c.L(); // no R99 additions
    b4(l2, &m, 11);
}
