// SPDX-License-Identifier: MPL-2.0

//! A downlink TBF for an MS in packet idle mode (3GPP TS 44.018 §3.5.3.1.2), for the GGSN's answers after the
//! handset's uplink TBF has ended.
//!
//! The network sends an IMMEDIATE ASSIGNMENT with a packet downlink assignment in a CCCH block of the MS's paging group
//! (45.002 §6.5.2: the block the MS reads in DRX, and in non-DRX too), no sooner than [`T3192_GUARD_MS`] after its last
//! downlink TBF ended (the MS stays on the PDCH for T3192 and reads no CCCH then), and no sooner than [`BACK_FRAMES`]
//! after it answered its uplink TBF's final PACKET UPLINK ACK/NACK (it reads the CCCH only once that answer is sent;
//! the 7610 missed an assignment sent just before it, and the frame waited for the watch \[C\]). The TBF is then
//! `Assigned`, as on the PACCH.
//!
//! **The watch.** A downlink TBF, assigned on the CCCH or a PACCH, that the MS leaves unanswered for [`ANSWER_MS`] (no
//! PACKET DOWNLINK ACK/NACK to the polls) ends, and its frames get a new one (44.060 §9.3.2.6, §13: the network's N3105
//! and T3195, with its own values). One assigned on the CCCH is assigned there again up to [`TRIES`] times, then the
//! frames wait for the MS's next uplink TBF; one assigned on a PACCH goes on the uplink TBF's PACCH while it lasts,
//! else on the CCCH. Every TBF is watched: RM-37 04.40 took no downlink TBF assigned on a PACCH during its contention
//! resolution, and such a TBF, unwatched, stayed "assigned" with nobody on it for minutes \[C\].
//!
//! **An assignment not heard.** An MS that begins an access of its own as its paging block goes out misses the
//! assignment in it. Its first uplink block tells: an MS that takes a downlink assignment gives its access up (44.018
//! §3.5.2.1.2), so the unanswered TBF ends there and another is assigned on the uplink TBF's PACCH. The blocks sent
//! to nobody are kept and go first on the next TBF, after the watch too. (The 7610's first name lookup in CS-4 lost two
//! answers that way and took 6 s \[C\].) In CS-1 only the watch ends the TBF and what was sent on it is lost, as in the
//! runs recorded in it.

use ngfxe_gsm::csn1::CsnWriter;
use ngfxe_gsm::ie::cstr;
use ngfxe_gsm::tdma;
use ngfxe_um::{Cs, L2Block, UmBlock};

use crate::bss::{b4, ia_head};
use crate::gprs::{DlState, DlTbf, GPRS_DL_TFI, WS};
use crate::{Effects, Vnet, inc, vlog};

/// \[S\] How long after a downlink TBF ends before a new one is assigned on the CCCH: the cell's T3192 (500 ms,
/// SI 13) and a margin.
pub const T3192_GUARD_MS: u64 = 700;
/// \[S\] Frames from the uplink block an MS answers a poll in to the first paging block that may assign it a downlink
/// TBF: the answer's own block and the MS's way back to the CCCH, half a 52-multiframe (0.12 s). In CS-1 the assignment
/// does not wait for the answer, as in the runs recorded in it.
pub const BACK_FRAMES: u32 = 26;
/// \[S\] How long a downlink TBF may go unanswered (since its assignment or the MS's last PACKET DOWNLINK ACK/NACK)
/// before the network ends and reassigns it. The MS answers a poll every eighth data block, a few hundred milliseconds
/// apart; its own T3190 is 5 s.
pub const ANSWER_MS: u64 = 2_000;
/// \[S\] Assignments sent for one TBF before the frames wait for the MS's next uplink TBF.
pub const TRIES: u8 = 5;

/// The state of a downlink assignment on the CCCH.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct DlAssign {
    /// Frames wait for a downlink TBF the CCCH must assign.
    pub want: bool,
    /// When the last downlink TBF ended, ticks.
    pub ended_at: u64,
    /// When the CCCH assignment was sent, ticks (0: none, or the TBF was assigned on a PACCH).
    pub ia_at: u64,
    /// When the MS last answered the downlink TBF, or it was assigned, ticks (the watch).
    pub heard_at: u64,
    /// Assignments sent for this TBF.
    pub tries: u8,
    /// Assignments sent.
    pub n_ia: u32,
    /// Downlink TBFs ended unanswered.
    pub n_unanswered: u32,
    /// When the downlink TBF's delayed release began, all its frames sent, ticks ([`crate::gprs::DELAYED_RELEASE_MS`];
    /// 0: none).
    pub idle_at: u64,
}

impl Vnet {
    /// Writes the downlink assignment into `l2` for CCCH block `b`, if one is due and `b` is the MS's paging block.
    pub(crate) fn gprs_ccch_ia(&mut self, fx: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        let d = self.user_plane.dl;
        if !self.cell.gprs || !d.want || self.gprs.dl.state != DlState::None || !self.gprs_dl_waits() {
            return false;
        }
        if self.gprs.ul.active && !self.gprs.ul.fin {
            return false; // on an uplink TBF the MS reads no CCCH: its PACCH carries the assignment
        }
        let since = tdma::fn_sub(b.frame, self.gprs.poll_fn);
        if self.pdch_cs != Cs::Cs1 && (self.gprs.ul.active || since < BACK_FRAMES) {
            return false; // it answers the final ack's poll first
        }
        if self.now < d.ended_at.saturating_add(self.ms_ticks(T3192_GUARD_MS)) {
            return false;
        }
        if !crate::bss::is_paging_block(cstr(&self.sub.imsi), b.frame, b.sub) {
            return false;
        }
        ia_downlink(self, b.frame, l2);
        self.gprs_dl_begin();
        // the CCCH's assignment names one timeslot; the rest follow on the TBF's own PACCH if it needs them
        // (`multislot`)
        self.begin_dl_slots(false);
        let u = &mut self.user_plane.dl;
        u.want = false;
        u.ia_at = self.now.max(1);
        u.heard_at = u.ia_at;
        u.tries = u.tries.saturating_add(1);
        inc(&mut u.n_ia);
        vlog!(
            self,
            fx,
            "VNET gprs: downlink TBF {GPRS_DL_TFI} assigned on the CCCH (tlli {:08X}, try {})",
            self.gprs.sgsn.tlli,
            self.user_plane.dl.tries
        );
        true
    }

    /// Whether anything waits for a downlink TBF: frames, or blocks put back ([`Vnet::gprs_dl_put_back`]).
    pub(crate) fn gprs_dl_waits(&self) -> bool {
        let g = &self.gprs;
        g.dlq_n != 0 || self.pdch_cs != Cs::Cs1 && g.dl.state == DlState::None && g.dl.nacked != 0
    }

    /// The downlink TBF just assigned: a new one, which begins with the last one's blocks where they were put back.
    pub(crate) fn gprs_dl_begin(&mut self) {
        let mut t = DlTbf::default();
        if self.pdch_cs != Cs::Cs1 && self.gprs.dl.nacked != 0 {
            t = self.gprs.dl;
            t.wait = 0;
            if self.gprs.dlq_n == 0 {
                self.user_plane.dl.idle_at = self.now.max(1); // no frame follows them: the delayed release's start
            }
        }
        t.state = DlState::Assigned;
        t.tfi = GPRS_DL_TFI;
        self.gprs.dl = t;
    }

    /// Ends the downlink TBF the MS leaves unanswered. In CS-2 to CS-4 its blocks are put back, marked as missing: all
    /// are still kept, from BSN 0 on, where the next TBF begins too. One the MS had answered before (V(A) past 0), and
    /// any in CS-1, loses what was sent, and the first waiting frame goes whole on the next.
    fn gprs_dl_put_back(&mut self) {
        let cs1 = self.pdch_cs == Cs::Cs1;
        let t = &mut self.gprs.dl;
        if !cs1 && t.state != DlState::Final && t.v_a == 0 && t.acked == 0 {
            t.nacked = (0..t.outstanding().min(WS)).fold(0, |m, bsn| m | 1 << bsn);
        } else {
            t.off = 0;
            if !cs1 {
                t.nacked = 0;
            }
        }
        t.state = DlState::None;
        let u = &mut self.user_plane.dl;
        u.ia_at = 0;
        u.idle_at = 0;
        inc(&mut u.n_unanswered);
    }

    /// The MS speaks on an uplink TBF of its own access: a downlink TBF assigned on the CCCH that it has not answered
    /// is one it never heard of, so its frames go on another, on this uplink TBF's PACCH. The MS was not on the TBF, so
    /// no T3193 runs.
    pub(crate) fn gprs_dl_not_heard(&mut self, fx: &mut Effects) {
        let d = self.user_plane.dl;
        if self.pdch_cs == Cs::Cs1 || self.gprs.dl.state == DlState::None || d.ia_at == 0 || d.heard_at != d.ia_at {
            return;
        }
        let tfi = self.gprs.dl.tfi;
        self.gprs_dl_put_back();
        self.user_plane.dl.tries = 0;
        vlog!(
            self,
            fx,
            "VNET gprs: downlink TBF {tfi} not heard, the MS accesses: ends, the frames assigned on its PACCH"
        );
    }

    /// The MS answered its downlink TBF (a PACKET DOWNLINK ACK/NACK): the watch and the CCCH's tries restart.
    pub(crate) fn gprs_dl_heard(&mut self) {
        let u = &mut self.user_plane.dl;
        u.heard_at = self.now.max(1);
        u.tries = 0;
    }

    /// The watch: a downlink TBF unanswered for [`ANSWER_MS`] ends and its frames get another.
    pub(crate) fn gprs_dl_watchdog(&mut self, fx: &mut Effects) {
        let d = self.user_plane.dl;
        if self.gprs.dl.state == DlState::None || self.now < d.heard_at.saturating_add(self.ms_ticks(ANSWER_MS)) {
            return;
        }
        let tfi = self.gprs.dl.tfi;
        self.gprs_dl_put_back();
        self.user_plane.dl.ended_at = self.now;
        if d.ia_at == 0 {
            vlog!(
                self,
                fx,
                "VNET gprs: downlink TBF {tfi} unanswered: ends, the frames assigned again"
            );
            self.establish_dl(fx);
        } else if d.tries < TRIES {
            self.user_plane.dl.want = true;
            vlog!(
                self,
                fx,
                "VNET gprs: downlink TBF {tfi} unanswered: the assignment on the CCCH again"
            );
        } else {
            self.user_plane.dl.tries = 0;
            vlog!(
                self,
                fx,
                "VNET gprs: downlink TBF {tfi} unanswered: the frames wait for the MS's uplink"
            );
        }
    }
}

/// IMMEDIATE ASSIGNMENT for a downlink TBF (44.018 §9.1.18): "Dedicated mode or TBF" = TBF, downlink (0x30); the Packet
/// Channel Description as the uplink's; a Request Reference no access burst of the MS can match (§9.1.18.0d: RA 0x7F
/// \[S\] on a frame 1,024 frames past, as T1' T3 T2); IA Rest Octets (§10.5.2.16) with a Packet Downlink Assignment to
/// the TLLI, field by field below.
fn ia_downlink(v: &Vnet, fn_: u32, l2: &mut L2Block) {
    let past = tdma::fn_add(fn_, -1024);
    let mut m = [0u8; 22];
    ia_head(&mut m, 0x30, 0x08 | (v.cell.pdch_tn & 7), &v.cell, 0x7F, past);
    let mut c = CsnWriter::new(&mut m[11..22], true);
    c.H();
    c.H();
    c.put(1, 2); // Packet Downlink Assignment
    c.put(v.gprs.sgsn.tlli, 32);
    c.put(1, 1); // TFI follows
    c.put(u32::from(GPRS_DL_TFI), 5);
    c.put(0, 1); // RLC_MODE acknowledged
    c.put(0, 1); // no ALPHA
    c.put(0, 5); // GAMMA
    c.put(0, 1); // POLLING
    c.put(1, 1); // TA_VALID
    c.put(0, 1); // no timing advance index
    c.put(0, 1); // no TBF starting time
    c.put(0, 1); // no P0
    c.L(); // no R99 additions
    b4(l2, &m, 11);
}
