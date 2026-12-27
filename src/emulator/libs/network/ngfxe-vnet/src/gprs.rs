// SPDX-License-Identifier: MPL-2.0

//! The network's packet side: the BSS end of a PDCH on one timeslot of the cell (3GPP TS 44.060 RLC/MAC), the SGSN
//! behind it ([`sgsn`]: LLC, GMM) and above GMM the user plane ([`sm`], [`sndcp`], [`ggsn`], its state in [`user`]).
//! Only a cell with `--net gprs=1` announces GPRS in SI 3 and SI 4 and broadcasts SI 13.
//!
//! **Uplink.** A one-phase PACKET CHANNEL REQUEST (8 bits, 01111xxx; 44.018 §3.5.2.1.2) gets one uplink TBF: dynamic
//! allocation on the PDCH, RLC acknowledged mode (two-phase access: [`twophase`]). While it lasts every downlink block
//! carries its USF, so every uplink block is the MS's. Data blocks are taken in order (44.060 §9.1: the channel loses
//! nothing, so a block out of order is a resend) and cut into LLC frames for the SGSN. The first block with the MS's
//! TLLI gets a PACKET UPLINK ACK/NACK carrying it (contention resolution, §7.1.2.3); the block with countdown value 0
//! gets the final one, polled, whose PACKET CONTROL ACKNOWLEDGEMENT ends the TBF (§9.3.2.4, §9.3.3.3); unanswered, it
//! goes again.
//!
//! **Downlink.** LLC frames wait for a downlink TBF: on the uplink TBF's PACCH after its contention resolution
//! (`Vnet::establish_dl`), else on the CCCH ([`dlassign`]). Its last block carries FBI, and the MS's final PACKET
//! DOWNLINK ACK/NACK ends it after the delayed release ([`DELAYED_RELEASE_MS`]). Blocks the MS reports missing go again
//! before new ones (§9.1). A handset's layer 1 misses a block now and then: the 7250i, an MMS sent right after the
//! welcome \[C\], whose T3190 then ended both its TBFs.
//!
//! **Coding schemes.** Data blocks both ways use [`Vnet::pdch_cs`] (CS-1 unless LLE mode's air settings name another);
//! control blocks and the two-phase uplink assignment are CS-1. A burst front end carries them
//! ([`ngfxe_um::AirL2::pdch_dl`]); HLE mode's layer 1 exchanges 23-octet blocks, so it gets CS-1 only.

pub mod dlassign;
pub mod ggsn;
pub mod multislot;
pub mod sgsn;
pub mod sm;
pub mod sndcp;
pub mod twophase;
pub mod user;

use alloc::boxed::Box;
use core::fmt;

use ngfxe_gsm::csn1::CsnWriter;
use ngfxe_gsm::rlcmac::{self, Pdan, RlcUlData, SNS, WS};
use ngfxe_gsm::tdma;
use ngfxe_um::{BLOCK_BYTES, Cs, L2Block, PdchBlock, UmBlock};

use crate::bss::{b4, ia_head, u32_enum};
use crate::{Effects, Hex, Vnet, inc, vlog};
use sgsn::Sgsn;

/// Largest LLC frame, octets: N201-U 1520 (44.064 §8.9.8) plus header and FCS **\[S\]**.
pub const LLC_MAX: usize = 1600;
/// LLC frames waiting for the MS.
pub(crate) const DLQ: usize = 4;
/// Control blocks waiting for the PACCH.
pub(crate) const CTLQ: usize = 4;

/// **\[S\]** The uplink TBF's USF and TFI and the downlink TBF's TFI, however assigned (any free values do).
pub(crate) const GPRS_USF: u8 = 5;
pub(crate) const GPRS_TFI: u8 = 3;
pub(crate) const GPRS_DL_TFI: u8 = 1;
/// The USF of a downlink block with no TBF.
const GPRS_USF_NONE: u8 = 7;
/// **\[S\]** Uplink blocks per PACKET UPLINK ACK/NACK.
const GPRS_ACK_EVERY: u32 = 8;
/// **\[S\]** Downlink data blocks per poll.
const GPRS_POLL_EVERY: u8 = 8;
/// **\[S\]** Downlink blocks from an assignment to its first data block: the MS's reaction time (45.010 §6.11.1) with
/// margin.
const GPRS_DL_WAIT: u32 = 8;
/// **\[S\]** Downlink blocks to wait for the answer to a final poll before resending the FBI block (after
/// [`DL_FINAL_TRIES`], ending the TBF).
const GPRS_ANSWER_WAIT: u32 = 16;
/// **\[S\]** Resends of the FBI block when no answer comes (the network's N3105, 44.060 §9.3.2.6).
pub const DL_FINAL_TRIES: u8 = 3;
/// **\[S\]** Downlink blocks from an uplink TBF's final ack to the same again when no PACKET CONTROL ACKNOWLEDGEMENT
/// comes (44.060 §9.3.2.4.2; the answer is due after 3). In CS-1 the TBF ends unanswered after [`GPRS_ANSWER_WAIT`], as
/// in the runs recorded in it.
const UL_FINAL_WAIT: u32 = 6;
/// **\[S\]** How often it goes again before the TBF ends (the network's N3103).
pub const UL_FINAL_TRIES: u32 = 3;
/// **\[S\]** Downlink blocks from an uplink TBF's assignment on the PACCH to the same again when the MS sends nothing on
/// it. (Its first block comes within 4.) In CS-1 it does not go again, as in the runs recorded in it.
pub const UL_UNUSED_WAIT: u32 = 12;
/// **\[S\]** How often it goes again before the TBF ends unused (the network's N3101 and T3169, 44.060 §8.1.1.1).
pub const UL_UNUSED_TRIES: u32 = 3;
/// Downlink blocks kept for resending: the window's, by BSN modulo [`WS`].
pub(crate) const SENT: usize = WS as usize;
/// … each at most CS-4's whole octets.
pub(crate) const SENT_OCTETS: usize = whole_octets(Cs::Cs4);
/// The schemes by CHANNEL_CODING_COMMAND's value.
pub(crate) const CS: [Cs; 4] = [Cs::Cs1, Cs::Cs2, Cs::Cs3, Cs::Cs4];
/// RRBP 0: the uplink block starting N + 13 (44.060 table 10.4.5.1).
const GPRS_RRBP0_FRAMES: i64 = 13;
/// **\[S\]** Delayed release (44.060 §9.3.1a), milliseconds: how long a downlink TBF with no frames left stays open,
/// so a late answer (a page the host is still fetching, a TCP segment) finds the MS on the PDCH; the clause advises at
/// most 5 s.
pub const DELAYED_RELEASE_MS: u64 = 2_000;
/// **\[S\]** Downlink blocks between delayed-release fillers. Each filler is polled, so the MS's T3190 (5 s) never
/// expires and it has a PACCH block for a channel request (§8.1.2.5) every eighth block.
pub const DUMMY_EVERY: u32 = 8;
/// The LLC UI Dummy command (44.064 §6.4.2.2, figure 11a): six octets, SAPI 3, `2B` from the fourth. Its FCS always
/// fails, so any release's LLC discards it (the clause's note).
pub const UI_DUMMY: [u8; 6] = [0x43, 0xC0, 0x01, 0x2B, 0x2B, 0x2B];

/// Whole octets of a block in scheme `cs`, which an RLC/MAC block's headers and data fill: 23, 33, 39, 53 for CS-1 to
/// CS-4 (45.003 §5.1's 184, 271, 315 and 431 bits; the rest spare).
#[must_use]
pub(crate) const fn whole_octets(cs: Cs) -> usize {
    cs.bits() / 8
}

/// CHANNEL_CODING_COMMAND's value for `cs` (44.018 §10.5.2.16: 00 CS-1 … 11 CS-4).
pub(crate) const fn cs_command(cs: Cs) -> u8 {
    match cs {
        Cs::Cs1 => 0,
        Cs::Cs2 => 1,
        Cs::Cs3 => 2,
        Cs::Cs4 => 3,
    }
}

/// An uplink temporary block flow (44.060 §5.2, §7.1).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UlTbf {
    /// Up.
    pub active: bool,
    /// Temporary flow identity.
    pub tfi: u8,
    /// Uplink state flag it may send on.
    pub usf: u8,
    /// The access burst that asked for it (0: the PACCH did).
    pub ra: u8,
    /// … and its frame.
    pub rach_fn: u32,
    /// The TLLI is known.
    pub has_tlli: bool,
    /// From the MS's data blocks (TI = 1).
    pub tlli: u32,
    /// V(R), the next BSN taken (acknowledged mode, 44.060 §9.1.4).
    pub v_r: u8,
    /// The last block carried the TLLI: the MS has not seen its contention resolution.
    pub resolving: bool,
    /// A PACKET UPLINK ACK/NACK is owed.
    pub ack_due: bool,
    /// The block with countdown value 0 is in.
    pub last: bool,
    /// The final PACKET UPLINK ACK/NACK is sent.
    pub fin: bool,
    /// Blocks taken since the last ack; after the final one, how often that went again.
    pub unacked: u32,
    /// Downlink blocks since the final ack; before the first data block, since the assignment on the PACCH.
    pub wait: u32,
    /// Octets so far of the LLC frame being assembled.
    pub llc_n: u32,
    /// Longer than [`LLC_MAX`]: dropped.
    pub llc_over: bool,
    /// Its octets.
    pub llc: [u8; LLC_MAX],
}

impl Default for UlTbf {
    fn default() -> Self {
        UlTbf {
            active: false,
            tfi: 0,
            usf: 0,
            ra: 0,
            rach_fn: 0,
            has_tlli: false,
            tlli: 0,
            v_r: 0,
            resolving: false,
            ack_due: false,
            last: false,
            fin: false,
            unacked: 0,
            wait: 0,
            llc_n: 0,
            llc_over: false,
            llc: [0; LLC_MAX],
        }
    }
}

u32_enum! {
    /// A downlink TBF's state.
    DlState {
        /// None.
        None = 0,
        /// Assignment sent; the MS gets ready.
        Assigned = 1,
        /// Sending the frames.
        Data = 2,
        /// The FBI block is sent, polled.
        Final = 3,
    }
}

u32_enum! {
    /// What the MS's answer to a poll does.
    Poll {
        /// Nothing polled.
        None = 0,
        /// PACKET CONTROL ACK: the uplink TBF ends.
        UlFinal = 1,
        /// PACKET DOWNLINK ACK/NACK.
        DlAck = 2,
    }
}

/// A downlink TBF.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct DlTbf {
    /// Its state.
    pub state: DlState,
    /// Its TFI.
    pub tfi: u8,
    /// The BSN of the next block.
    pub v_s: u8,
    /// Blocks to wait (`Assigned`), or since the final block (`Final`).
    pub wait: u32,
    /// Octets of the first waiting frame already sent.
    pub off: u32,
    /// V(A), the BSN of the oldest unacknowledged block (acknowledged mode, 44.060 §9.1) …
    pub v_a: u8,
    /// … the blocks after it acknowledged, a bit per BSN modulo [`WS`] …
    pub acked: u64,
    /// … and those the MS reports missing, to resend.
    pub nacked: u64,
    /// Resends of the FBI block for want of an answer.
    pub tries: u8,
}

impl DlTbf {
    /// Blocks sent and not acknowledged: V(S) - V(A).
    #[must_use]
    pub const fn outstanding(&self) -> u32 {
        (self.v_s as u32 + SNS - self.v_a as u32) % SNS
    }

    /// The window is full (44.060 §9.1): no new block.
    const fn stalled(&self) -> bool {
        self.outstanding() >= WS
    }

    /// Takes a PACKET DOWNLINK ACK/NACK (44.060 §9.1, §12.3): marks each block it covers acknowledged or missing (all
    /// acknowledged with the final ack indicator), then moves V(A) past the acknowledged. Returns the blocks newly
    /// missing.
    fn take_ack(&mut self, p: &Pdan) -> u32 {
        let mut missing = 0;
        for i in 0..self.outstanding() {
            let bsn = (u32::from(self.v_a) + i) % SNS;
            let bit = 1u64 << (bsn % WS);
            let n = (u32::from(p.ssn) + SNS - bsn) % SNS; // the bitmap's bit n - 1; 0, or past WS: not covered
            if p.fin || (1..=WS).contains(&n) && (p.rbb >> (n - 1)) & 1 != 0 {
                self.acked |= bit;
                self.nacked &= !bit;
            } else if (1..=WS).contains(&n) && self.nacked & bit == 0 {
                self.nacked |= bit;
                missing += 1;
            }
        }
        while self.outstanding() != 0 && (self.acked >> (u32::from(self.v_a) % WS)) & 1 != 0 {
            self.acked &= !(1u64 << (u32::from(self.v_a) % WS));
            self.v_a = ((u32::from(self.v_a) + 1) % SNS) as u8;
        }
        missing
    }
}

/// The packet side.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Gprs {
    /// The uplink TBF.
    pub ul: UlTbf,
    /// The downlink TBF.
    pub dl: DlTbf,
    /// Control blocks for the PACCH, whole but for their USF.
    pub ctl: [L2Block; CTLQ],
    /// Control blocks waiting.
    pub ctl_n: u32,
    /// LLC frames from the SGSN, oldest first (boxed: 6.4 KB).
    pub dlq: Box<[[u8; LLC_MAX]; DLQ]>,
    /// Their lengths.
    pub dlq_len: [u16; DLQ],
    /// Frames waiting.
    pub dlq_n: u32,
    /// Blocks V(A) to V(S) kept for resending, by BSN modulo [`WS`] (boxed: 3.4 KB) …
    pub sent: Box<[[u8; SENT_OCTETS]; SENT]>,
    /// … and their schemes, CHANNEL_CODING_COMMAND's values.
    pub sent_cs: [u8; SENT],
    /// The last poll: what the answer does …
    pub poll: Poll,
    /// … and the uplink block it is due in.
    pub poll_fn: u32,
    /// The SGSN.
    pub sgsn: Sgsn,
    /// Packet channel requests answered.
    pub n_access: u32,
    /// … with an assignment on the AGCH.
    pub n_ia: u32,
    /// PDCH radio blocks sent.
    pub n_dl: u32,
    /// PDCH radio blocks received.
    pub n_ul: u32,
    /// … of which RLC data blocks of the TBF.
    pub n_ul_data: u32,
    /// LLC frames assembled.
    pub n_llc_ul: u32,
    /// PACKET UPLINK ACK/NACKs sent.
    pub n_puan: u32,
    /// PACKET DOWNLINK ASSIGNMENTs sent.
    pub n_pda: u32,
    /// PACKET UPLINK ASSIGNMENTs sent.
    pub n_pua: u32,
    /// Downlink RLC data blocks.
    pub n_dl_data: u32,
    /// … sent again.
    pub n_dl_again: u32,
    /// LLC frames sent.
    pub n_llc_dl: u32,
    /// … not queued.
    pub n_dlq_full: u32,
    /// PACKET CONTROL ACKNOWLEDGEMENTs.
    pub n_pca: u32,
    /// PACKET DOWNLINK ACK/NACKs.
    pub n_pdan: u32,
    /// Uplink TBFs that ended.
    pub n_ul_tbf: u32,
    /// Downlink TBFs that ended.
    pub n_dl_tbf: u32,
}

impl Default for Gprs {
    fn default() -> Self {
        Gprs {
            ul: UlTbf::default(),
            dl: DlTbf::default(),
            ctl: [[0; BLOCK_BYTES]; CTLQ],
            ctl_n: 0,
            dlq: Box::new([[0; LLC_MAX]; DLQ]),
            dlq_len: [0; DLQ],
            dlq_n: 0,
            sent: Box::new([[0; SENT_OCTETS]; SENT]),
            sent_cs: [0; SENT],
            poll: Poll::None,
            poll_fn: 0,
            sgsn: Sgsn::default(),
            n_access: 0,
            n_ia: 0,
            n_dl: 0,
            n_ul: 0,
            n_ul_data: 0,
            n_llc_ul: 0,
            n_puan: 0,
            n_pda: 0,
            n_pua: 0,
            n_dl_data: 0,
            n_dl_again: 0,
            n_llc_dl: 0,
            n_dlq_full: 0,
            n_pca: 0,
            n_pdan: 0,
            n_ul_tbf: 0,
            n_dl_tbf: 0,
        }
    }
}

impl Gprs {
    /// The USF a downlink block gives: the uplink TBF's while it may send.
    const fn dl_usf(&self) -> u8 {
        if self.ul.active && !self.ul.fin {
            self.ul.usf
        } else {
            GPRS_USF_NONE
        }
    }

    pub(crate) fn ctl_push(&mut self, blk: &L2Block) -> bool {
        if self.ctl_n as usize >= CTLQ {
            return false;
        }
        self.ctl[self.ctl_n as usize] = *blk;
        self.ctl_n += 1;
        true
    }

    /// The next downlink RLC data block (§10.2.1) in `blk`: as much of the first waiting frame as its data field holds,
    /// with a length indicator where the frame ends. The last frame's block leaves the TBF open for the delayed
    /// release. A frame that would end exactly at a block's end takes the singular-case length indicator (§10.4.14) and
    /// leaves its last octet to the next block; in CS-1 the TBF ends there with FBI, as in the runs recorded in it. (A
    /// TCP acknowledgement without data is 40 octets and 10 of SNDCP and LLC: one CS-4 block. With the TBF ended by
    /// each, the answer after it waited for T3193 and the paging block, about a second.) Polled on the last `polls` of
    /// every eight blocks (one; on several timeslots as many as those, since only the uplink's own polls, so one of
    /// them falls on it), the last, and the one that empties the queue. Returns the poll and whether the queue emptied
    /// with the TBF open.
    fn dl_data_block(&mut self, usf: u8, cs: Cs, polls: u8, blk: &mut [u8]) -> (bool, bool) {
        let full = (blk.len() - 3) as u32;
        let len = u32::from(self.dlq_len[0]);
        let t = &mut self.dl;
        let rem = len.wrapping_sub(t.off);
        let fbi = rem == full && cs == Cs::Cs1;
        let empties = rem < full && self.dlq_n == 1;
        let poll = fbi || empties || t.v_s % GPRS_POLL_EVERY >= GPRS_POLL_EVERY - polls;
        let at = t.off as usize;
        t.off += rlcmac::dl_data(blk, usf, poll, 0, t.tfi, fbi, t.v_s, &self.dlq[0][at..], rem);
        self.keep(cs, blk);
        let t = &mut self.dl;
        if t.off >= len {
            let n = self.dlq_n as usize;
            self.dlq.copy_within(1..n, 0);
            self.dlq_len.copy_within(1..n, 0);
            self.dlq_n -= 1;
            t.off = 0;
            inc(&mut self.n_llc_dl);
        }
        t.v_s = ((u32::from(t.v_s) + 1) % SNS) as u8;
        inc(&mut self.n_dl_data);
        if fbi {
            t.state = DlState::Final;
        }
        t.wait = 0;
        (poll, empties)
    }

    /// The delayed-release filler (44.060 §9.3.1a, "the insertion of LLC UI Dummy commands"): an RLC data block
    /// carrying [`UI_DUMMY`], polled, with FBI when `last` (the delay is over and the TBF ends).
    fn dl_dummy_block(&mut self, usf: u8, last: bool, cs: Cs, blk: &mut [u8]) {
        let t = &mut self.dl;
        let n = UI_DUMMY.len() as u32;
        rlcmac::dl_data(blk, usf, true, 0, t.tfi, last, t.v_s, &UI_DUMMY, n);
        self.keep(cs, blk);
        let t = &mut self.dl;
        t.v_s = ((u32::from(t.v_s) + 1) % SNS) as u8;
        t.wait = 0;
        inc(&mut self.n_dl_data);
        if last {
            t.state = DlState::Final;
        }
    }

    /// Keeps the new block `blk` (BSN V(S), scheme `cs`) until the MS acknowledges it.
    fn keep(&mut self, cs: Cs, blk: &[u8]) {
        let slot = (u32::from(self.dl.v_s) % WS) as usize;
        self.sent[slot][..blk.len()].copy_from_slice(blk);
        self.sent_cs[slot] = cs_command(cs);
        self.dl.acked &= !(1 << slot);
        self.dl.nacked &= !(1 << slot);
    }

    /// Resends the oldest block the MS reports missing (44.060 §9.1), as sent but for the MAC header's USF and poll;
    /// polled when no other is missing or the TBF is ending. Returns the poll.
    fn dl_again_block(&mut self, usf: u8, blk: &mut PdchBlock) -> bool {
        let t = &mut self.dl;
        let Some(slot) = (0..t.outstanding())
            .map(|i| ((u32::from(t.v_a) + i) % WS) as usize)
            .find(|&slot| (t.nacked >> slot) & 1 != 0)
        else {
            return false;
        };
        t.nacked &= !(1 << slot);
        t.wait = 0;
        let poll = t.nacked == 0 || t.state == DlState::Final;
        let cs = CS[usize::from(self.sent_cs[slot] & 3)];
        let n = whole_octets(cs);
        blk.cs = cs;
        blk.octets[..n].copy_from_slice(&self.sent[slot][..n]);
        blk.octets[0] = if poll { 0x08 } else { 0 } | (usf & 7); // PT 00, RRBP 0
        inc(&mut self.n_dl_again);
        poll
    }
}

/// IMMEDIATE ASSIGNMENT for an uplink TBF (44.018 §9.1.18): page mode normal, "Dedicated mode or TBF" = TBF, uplink
/// (0x10); the Packet Channel Description (10.5.2.25a; channel type bits spare, sent as 00001); the access burst's
/// Request Reference; the IA Rest Octets' Packet Uplink Assignment (10.5.2.16), field by field below. Its
/// CHANNEL_CODING_COMMAND, [`Vnet::pdch_cs`], also covers the blocks with the TLLI (TLLI_BLOCK_CHANNEL_CODING), so an
/// attach's uplink uses it.
fn ia_uplink(v: &Vnet, t: &UlTbf, l2: &mut L2Block) {
    let mut m = [0u8; 22];
    ia_head(&mut m, 0x10, 0x08 | (v.cell.pdch_tn & 7), &v.cell, t.ra, t.rach_fn);
    let mut c = CsnWriter::new(&mut m[11..22], true);
    c.H();
    c.H();
    c.put(0, 2); // Packet Uplink Assignment
    c.put(1, 1); // not a single block
    c.put(u32::from(t.tfi), 5);
    c.put(0, 1); // POLLING
    c.put(0, 1); // dynamic allocation
    c.put(u32::from(t.usf), 3);
    c.put(0, 1); // USF_GRANULARITY
    c.put(0, 1); // no P0
    c.put(u32::from(cs_command(v.pdch_cs)), 2); // CHANNEL_CODING_COMMAND
    c.put(u32::from(v.pdch_cs != Cs::Cs1), 1); // TLLI_BLOCK_CHANNEL_CODING: 0 (CS-1) under CS-1; else 1, the command's
    c.put(0, 1); // no ALPHA
    c.put(0, 5); // GAMMA
    c.put(0, 1); // no TA index
    c.put(0, 1); // no starting time
    c.L(); // no R99 additions
    b4(l2, &m, 11);
}

/// `VNET gprs <dir> B<sub> fn=<fn>: <octets>  [<what>]`.
struct Block<'a>(&'a str, &'a UmBlock, &'a [u8], &'a dyn fmt::Display);

impl fmt::Display for Block<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "VNET gprs {} B{} fn={}:{}  [{}]",
            self.0,
            self.1.sub,
            self.1.frame,
            Hex(self.2),
            self.3
        )
    }
}

impl Vnet {
    fn release_ul(&mut self, fx: &mut Effects, why: &str) {
        self.gprs.ul.active = false;
        inc(&mut self.gprs.n_ul_tbf);
        vlog!(self, fx, "VNET gprs: uplink TBF {} ends ({why})", self.gprs.ul.tfi);
    }

    /// Assigns a downlink TBF for the waiting frames: on the uplink TBF's PACCH while it lasts (§8.1.1.1.3), once the
    /// MS's contention resolution is complete (§7.1.2.3a: "the mobile station shall not accept a PACKET DOWNLINK
    /// ASSIGNMENT" during it; RM-37 04.40 took none sent before its first data block \[C\]); with no uplink TBF, on the
    /// CCCH once the MS is in packet idle ([`Vnet::gprs_ccch_ia`]). Never within [`dlassign::T3192_GUARD_MS`] of the
    /// last downlink TBF's end, whose TFI the new one takes: the MS is still in that TBF's T3192 then and reuse waits
    /// for the network's T3193 (§9.3.2.6). RH-20 04.08 ignored an assignment sent there and answered the new TBF's
    /// polls with the old one's final PACKET DOWNLINK ACK/NACK, which acknowledged blocks it never took \[C\].
    pub(crate) fn establish_dl(&mut self, fx: &mut Effects) {
        if self.gprs.dl.state != DlState::None || !self.gprs_dl_waits() {
            return;
        }
        let g = &mut self.gprs;
        if !g.ul.active || g.ul.fin {
            if self.cell.gprs && !self.user_plane.dl.want && self.user_plane.sm.pdp.iter().any(|p| p.active) {
                self.user_plane.dl.want = true;
            }
            return;
        }
        if !self.user_plane.ul_resolved {
            return; // after the contention resolution (`gprs_pdch_block` asks again each block)
        }
        let ended = self.user_plane.dl.ended_at;
        if ended != 0 && self.now < ended.saturating_add(self.ms_ticks(dlassign::T3192_GUARD_MS)) {
            return; // after T3193 (asked again each block and at each pump)
        }
        let whole = self.dl_waits_long();
        let slots = self.begin_dl_slots(whole);
        let g = &mut self.gprs;
        let mut blk = [0u8; BLOCK_BYTES];
        rlcmac::pda(&mut blk, 0, g.ul.tfi, slots, GPRS_DL_TFI);
        if !g.ctl_push(&blk) {
            return;
        }
        inc(&mut g.n_pda);
        self.gprs_dl_begin();
        self.user_plane.dl.heard_at = self.now.max(1); // the watch (`dlassign.rs`)
        vlog!(
            self,
            fx,
            "VNET gprs: downlink TBF {} assigned on the PACCH of uplink TBF {}",
            self.gprs.dl.tfi,
            self.gprs.ul.tfi
        );
    }

    fn release_dl(&mut self, fx: &mut Effects, why: &str) {
        self.gprs.dl.state = DlState::None;
        if self.pdch_cs != Cs::Cs1 {
            self.gprs.dl.nacked = 0; // nothing put back
        }
        self.user_plane.dl.ended_at = self.now;
        self.user_plane.dl.ia_at = 0;
        self.user_plane.dl.idle_at = 0;
        inc(&mut self.gprs.n_dl_tbf);
        vlog!(self, fx, "VNET gprs: downlink TBF {} ends ({why})", self.gprs.dl.tfi);
        self.establish_dl(fx);
    }

    /// Assigns an uplink TBF on the downlink TBF's PACCH for a PACKET DOWNLINK ACK/NACK's channel request (§8.1.2.5),
    /// addressed by the downlink TFI. The MS sends no TLLI in it, so its frames belong to the downlink TBF's MS.
    fn assign_ul_pacch(&mut self, fx: &mut Effects) {
        if self.gprs.ul.active || !self.pua_push() {
            return;
        }
        let g = &mut self.gprs;
        g.ul = UlTbf {
            active: true,
            tfi: GPRS_TFI,
            usf: GPRS_USF,
            has_tlli: true,
            tlli: g.sgsn.tlli,
            ..UlTbf::default()
        };
        inc(&mut g.n_pua);
        self.user_plane.ul_resolved = true; // assigned by the downlink TFI: no contention to resolve
        vlog!(
            self,
            fx,
            "VNET gprs: uplink TBF {} assigned on the PACCH of downlink TBF {}",
            self.gprs.ul.tfi,
            self.gprs.dl.tfi
        );
    }

    /// Queues the uplink TBF's PACKET UPLINK ASSIGNMENT, addressed by the downlink TFI (false: queue full).
    fn pua_push(&mut self) -> bool {
        let mut blk = [0u8; BLOCK_BYTES];
        rlcmac::pua(
            &mut blk,
            0,
            self.gprs.dl.tfi,
            self.cell.pdch_tn,
            GPRS_TFI,
            GPRS_USF,
            cs_command(self.pdch_cs),
        );
        self.gprs.ctl_push(&blk)
    }

    /// An uplink TBF assigned on the PACCH on which the MS sends nothing: it missed the assignment (the 6600 now and
    /// then, as it reads a neighbour cell \[C\]), which goes again; then the TBF ends, and the MS's next request gets
    /// another.
    fn gprs_unused_tick(&mut self, fx: &mut Effects) {
        let t = &mut self.gprs.ul;
        if self.pdch_cs == Cs::Cs1 || !t.active || t.ra != 0 || t.v_r != 0 || t.last {
            return;
        }
        t.wait += 1;
        if !t.wait.is_multiple_of(UL_UNUSED_WAIT) {
            return;
        }
        if t.wait > UL_UNUSED_WAIT * UL_UNUSED_TRIES {
            self.release_ul(fx, "not used");
        } else if self.gprs.dl.state != DlState::None && self.pua_push() {
            inc(&mut self.gprs.n_pua);
            vlog!(
                self,
                fx,
                "VNET gprs: uplink TBF {} not used: assigned again",
                self.gprs.ul.tfi
            );
        }
    }

    /// Sends the PACKET UPLINK ASSIGNMENT a channel request waits for when its delay runs out. \[C\] Sent in the
    /// PACKET DOWNLINK ACK/NACK's own block (HLE mode's timing), RM-37 04.40 set up the uplink TBF, dropped it at once
    /// and kept asking; an assignment a block later is taken (LLE mode's DSP answers in its polled block).
    fn gprs_chreq_tick(&mut self, fx: &mut Effects) {
        if self.user_plane.chreq_wait == 0 {
            return;
        }
        self.user_plane.chreq_wait -= 1;
        if self.user_plane.chreq_wait == 0 {
            self.assign_ul_pacch(fx);
        }
    }

    /// Block timers: a downlink TBF's reaction time and missing answers to final polls.
    fn gprs_tick(&mut self, fx: &mut Effects) {
        let g = &mut self.gprs;
        if g.dl.state == DlState::Assigned && {
            g.dl.wait = g.dl.wait.wrapping_add(1);
            g.dl.wait >= GPRS_DL_WAIT
        } {
            g.dl.state = DlState::Data;
        }
        let g = &mut self.gprs;
        if g.dl.state == DlState::Final && {
            g.dl.wait = g.dl.wait.wrapping_add(1);
            g.dl.wait > GPRS_ANSWER_WAIT
        } {
            if g.dl.tries < DL_FINAL_TRIES && g.dl.outstanding() != 0 {
                g.dl.tries += 1;
                g.dl.wait = 0;
                g.dl.nacked |= 1 << ((u32::from(g.dl.v_s) + SNS - 1) % WS); // the block with FBI, again
            } else {
                self.release_dl(fx, "no final PACKET DOWNLINK ACK/NACK");
            }
        }
        // The final ack goes again when the MS leaves it unanswered: the 7610 misses one now and then as it reads a
        // neighbour cell, and an MS that has none waits for it for 5 s (T3182) with its next frames \[C\].
        let (after, tries) = match self.pdch_cs {
            Cs::Cs1 => (GPRS_ANSWER_WAIT, 0),
            _ => (UL_FINAL_WAIT, UL_FINAL_TRIES),
        };
        let g = &mut self.gprs;
        if g.ul.active && g.ul.fin && (tries == 0 || !g.ul.ack_due) && {
            g.ul.wait = g.ul.wait.wrapping_add(1);
            g.ul.wait > after
        } {
            if g.ul.unacked < tries {
                g.ul.unacked += 1;
                g.ul.ack_due = true;
            } else {
                self.release_ul(fx, "no PACKET CONTROL ACKNOWLEDGEMENT");
            }
        }
    }

    /// The downlink radio block the PDCH carries in `b`, all in CS-1 (false: no PDCH on that timeslot).
    pub(crate) fn gprs_pdch_dl(&mut self, fx: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        let mut blk = PdchBlock::default();
        let got = self.gprs_pdch_block(fx, b, &mut blk, Cs::Cs1);
        l2.copy_from_slice(&blk.octets[..BLOCK_BYTES]);
        got
    }

    /// The downlink radio block the PDCH carries in `b`: data blocks in scheme `data`, the rest in CS-1.
    pub(crate) fn gprs_pdch_block(&mut self, fx: &mut Effects, b: &UmBlock, blk: &mut PdchBlock, data: Cs) -> bool {
        *blk = PdchBlock::default();
        if !self.cell.gprs {
            return false;
        }
        if b.tn != self.cell.pdch_tn {
            return self.gprs_more_block(fx, b, blk, data);
        }
        self.gprs_tick(fx);
        self.gprs_unused_tick(fx);
        self.gprs_more_tick(fx, b.frame);
        self.gprs_pua_tick(fx);
        self.gprs_chreq_tick(fx);
        self.sndcp_pump(fx);
        self.establish_dl(fx); // a downlink TBF that waited for the contention resolution
        let cs = cs_command(self.pdch_cs);
        let resolved = self.user_plane.ul_resolved;
        let mut resolves = false;
        let idle_at = self.user_plane.dl.idle_at;
        let delay_over = idle_at != 0 && self.now >= idle_at.saturating_add(self.ms_ticks(DELAYED_RELEASE_MS));
        let mut emptied = false;
        let waits = self.gprs_dl_waits();
        let g = &mut self.gprs;
        let stalled = g.dl.stalled();
        // delayed release: a TBF with no frames left, or a full window, counts blocks since its last data block
        let idle = g.dl.state == DlState::Data && (g.dlq_n == 0 || stalled);
        if idle {
            g.dl.wait = g.dl.wait.wrapping_add(1);
        }
        let mut data_blk = false;
        let usf = g.dl_usf();
        let mut poll = Poll::None;
        let mut l2 = [0u8; BLOCK_BYTES];
        let l2 = &mut l2;
        let what: Option<&str> = if g.ul.active
            && g.ul.ack_due
            && !g.ul.fin
            && g.ul.last
            && g.ul.has_tlli
            && !resolved
            && g.ctl_n == 0
            && waits
            && g.dl.state == DlState::None
        {
            // The uplink TBF's last block came before contention resolution, and frames wait for a downlink TBF on its
            // PACCH (a one-block TBF in any scheme): first a non-final PACKET UPLINK ACK/NACK with the TLLI (44.060
            // §7.1.2.3; the MS takes no assignment before it, §7.1.2.3a; RH-20 04.08's MCU in CS-4 ignored one and left
            // the PDCH [C]), then the assignment, then the final ack.
            rlcmac::puan(l2, usf, g.ul.tfi, false, g.ul.v_r, g.ul.tlli, cs);
            resolves = true;
            inc(&mut g.n_puan);
            Some("PACKET UPLINK ACK/NACK, contention resolution")
        } else if g.ctl_n != 0 {
            *l2 = g.ctl[0];
            let n = g.ctl_n as usize;
            g.ctl.copy_within(1..n, 0);
            g.ctl_n -= 1;
            l2[0] = (l2[0] & !7) | usf;
            Some(match l2[1] >> 2 {
                rlcmac::PDA => "PACKET DOWNLINK ASSIGNMENT",
                rlcmac::PUA => "PACKET UPLINK ASSIGNMENT",
                _ => "control",
            })
        } else if g.ul.active && g.ul.ack_due && (!g.ul.fin || self.pdch_cs != Cs::Cs1) {
            // PACKET UPLINK ACK/NACK: all before V(R) received; the TLLI while the MS still sends it; final and polled
            // after the last block.
            let fin = g.ul.last;
            let tlli = if g.ul.resolving { g.ul.tlli } else { 0 };
            // with the TLLI, or after the MS has stopped sending it: its contention resolution is complete
            resolves = g.ul.has_tlli;
            rlcmac::puan(
                l2,
                if fin { GPRS_USF_NONE } else { usf },
                g.ul.tfi,
                fin,
                g.ul.v_r,
                tlli,
                cs,
            );
            if !g.ul.fin {
                g.ul.unacked = 0;
            }
            if fin {
                l2[0] = rlcmac::ctl_hdr(GPRS_USF_NONE, true, 0);
                g.ul.fin = true;
                g.ul.wait = 0;
                poll = Poll::UlFinal;
            }
            g.ul.ack_due = false;
            inc(&mut g.n_puan);
            Some(if fin {
                "PACKET UPLINK ACK/NACK, final, polled"
            } else {
                "PACKET UPLINK ACK/NACK"
            })
        } else if g.dl.nacked != 0 && matches!(g.dl.state, DlState::Data | DlState::Final) {
            if g.dl_again_block(usf, blk) {
                poll = Poll::DlAck;
            }
            data_blk = true;
            Some("data, again")
        } else if g.dl.state == DlState::Data && g.dlq_n != 0 && !stalled {
            blk.cs = data;
            let polls = self.user_plane.multi.map_or(1, |m| m.slots.count_ones().max(1) as u8);
            let (polled, empties) = g.dl_data_block(usf, data, polls, &mut blk.octets[..whole_octets(data)]);
            if polled {
                poll = Poll::DlAck;
            }
            emptied = empties;
            data_blk = true;
            Some("data")
        } else if idle && stalled && g.dl.wait >= DUMMY_EVERY {
            // window full: resend its oldest block, polled, for the MS's bitmap
            g.dl.nacked |= 1 << (u32::from(g.dl.v_a) % WS);
            if g.dl_again_block(usf, blk) {
                poll = Poll::DlAck;
            }
            data_blk = true;
            Some("data, again")
        } else if idle && g.dl.wait >= DUMMY_EVERY {
            // delayed-release filler, polled; with FBI once the delay is over, ending the TBF
            blk.cs = data;
            g.dl_dummy_block(usf, delay_over, data, &mut blk.octets[..whole_octets(data)]);
            poll = Poll::DlAck;
            data_blk = true;
            Some(if delay_over {
                "data, LLC UI Dummy, final"
            } else {
                "data, LLC UI Dummy"
            })
        } else {
            rlcmac::dummy(l2, usf);
            None
        };
        if !data_blk {
            blk.octets[..BLOCK_BYTES].copy_from_slice(l2);
        }
        if poll != Poll::None {
            g.poll = poll;
            g.poll_fn = tdma::fn_add(b.frame, GPRS_RRBP0_FRAMES);
        }
        inc(&mut g.n_dl);
        if resolves {
            self.user_plane.ul_resolved = true;
        }
        if emptied {
            self.user_plane.dl.idle_at = self.now.max(1); // the delayed release's start
        }
        if let Some(what) = what {
            vlog!(self, fx, "{}", Block("dl", b, blk.as_slice(), &what));
        }
        true
    }

    /// Queues an LLC frame from the SGSN for a downlink TBF (false: queue full, or the frame empty or too long).
    pub(crate) fn gprs_llc_dl(&mut self, fx: &mut Effects, frame: &[u8]) -> bool {
        let g = &mut self.gprs;
        let len = frame.len();
        if g.dlq_n as usize >= DLQ || len == 0 || len > LLC_MAX {
            inc(&mut g.n_dlq_full);
            return false;
        }
        let k = g.dlq_n as usize;
        g.dlq[k][..len].copy_from_slice(frame);
        g.dlq_len[k] = len as u16;
        g.dlq_n += 1;
        self.establish_dl(fx);
        true
    }

    /// Takes an uplink RLC data block of the TBF if it is next in order (§9.1.4.2 V(R)), adds its pieces to the frame
    /// being assembled (§10.4.14 length indicators) and hands each finished frame to the SGSN.
    fn ul_data(&mut self, fx: &mut Effects, b: &UmBlock, l2: &[u8]) {
        let Some(d) = rlcmac::parse_ul_data(l2) else {
            vlog!(self, fx, "{}", Block("ul", b, l2, &"data, not read"));
            return;
        };
        if self.log {
            struct What(RlcUlData);
            impl fmt::Display for What {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    let d = &self.0;
                    write!(f, "data CV={} TFI={} BSN={}", d.cv, d.tfi, d.bsn)?;
                    if d.ti {
                        write!(f, " TLLI={:08X}", d.tlli)?;
                    }
                    Ok(())
                }
            }
            vlog!(self, fx, "{}", Block("ul", b, l2, &What(d)));
        }
        if !self.gprs.ul.active || d.tfi != self.gprs.ul.tfi {
            return;
        }
        if d.ti && !self.gprs.ul.has_tlli {
            self.gprs_dl_not_heard(fx);
        }
        let g = &mut self.gprs;
        inc(&mut g.n_ul_data);
        if d.ti {
            if !g.ul.has_tlli {
                g.ul.ack_due = true; // contention resolution
            }
            g.ul.has_tlli = true;
            g.ul.tlli = d.tlli;
        }
        g.ul.resolving = d.ti;
        if d.bsn != g.ul.v_r || g.ul.last {
            return; // a resend
        }
        for k in 0..d.nseg as usize {
            let g = &mut self.gprs;
            let t = &mut g.ul;
            let sl = usize::from(d.seg_len[k]);
            let at = usize::from(d.seg_off[k]);
            let n = t.llc_n as usize;
            if n + sl > LLC_MAX {
                t.llc_over = true;
            } else {
                t.llc[n..n + sl].copy_from_slice(&l2[at..at + sl]);
                t.llc_n += sl as u32;
            }
            // 44.060 §10.4.14: a TBF's final block with no length indicator ends its frame ("unless this PDU fills the
            // RLC data block precisely")
            let last_piece = k + 1 == d.nseg as usize && d.cv == 0;
            if !d.seg_end[k] && !last_piece {
                continue;
            }
            if !t.llc_over && t.llc_n != 0 {
                inc(&mut g.n_llc_ul);
                let tlli = g.ul.tlli;
                let n = g.ul.llc_n as usize;
                let frame = g.ul.llc;
                self.sgsn_llc_ul(fx, tlli, &frame[..n]);
            }
            let t = &mut self.gprs.ul;
            t.llc_n = 0;
            t.llc_over = false;
        }
        let t = &mut self.gprs.ul;
        t.v_r = ((u32::from(t.v_r) + 1) % SNS) as u8;
        t.wait = 0; // used
        if d.cv == 0 {
            t.last = true;
        }
        if t.last || {
            t.unacked = t.unacked.wrapping_add(1);
            t.unacked >= GPRS_ACK_EVERY
        } {
            t.ack_due = true;
        }
    }

    /// An uplink control block: poll answers and the MS's other PACCH messages.
    fn ul_control(&mut self, fx: &mut Effects, b: &UmBlock, l2: &L2Block) {
        let ty = rlcmac::ul_ctl_type(l2);
        let g = &self.gprs;
        let due = g.poll != Poll::None && b.frame == g.poll_fn;
        let polled = if due { ", in the polled block" } else { "" };
        if ty == i32::from(rlcmac::PCA) {
            inc(&mut self.gprs.n_pca);
            if self.log {
                let what = alloc::format!("PACKET CONTROL ACKNOWLEDGEMENT{polled}");
                vlog!(self, fx, "{}", Block("ul", b, l2, &what));
            }
            if self.gprs.ul.active && self.gprs.ul.fin {
                self.release_ul(fx, "acknowledged");
            }
            return;
        }
        if ty == i32::from(rlcmac::PDAN) {
            let (p, ok) = rlcmac::parse_pdan(l2).unwrap_or_default();
            inc(&mut self.gprs.n_pdan);
            if self.log {
                let what = alloc::format!(
                    "PACKET DOWNLINK ACK/NACK TFI={}{} SSN={}{}{polled}",
                    p.tfi,
                    if p.fin { " final" } else { "" },
                    p.ssn,
                    if p.chreq { " channel request" } else { "" }
                );
                vlog!(self, fx, "{}", Block("ul", b, l2, &what));
            }
            let g = &self.gprs;
            if !ok || g.dl.state == DlState::None || p.tfi != g.dl.tfi {
                return;
            }
            self.gprs_dl_heard(); // the watch (`dlassign.rs`)
            let missing = self.gprs.dl.take_ack(&p);
            if missing != 0 {
                vlog!(
                    self,
                    fx,
                    "VNET gprs: downlink TBF {}: {missing} block(s) missing, sent again",
                    self.gprs.dl.tfi
                );
            }
            if p.chreq && self.gprs.ul.active && self.gprs.ul.fin {
                // The MS asks here only when it has no uplink TBF (§8.1.2.5): the old one, whose final ack was sent,
                // is over for it. It leaves that ack's poll unanswered while it changes to the timeslots of the
                // downlink TBF assigned a block earlier (3100, 5140, 6230 \[C\]).
                self.release_ul(fx, "the MS asks for another");
            }
            if p.chreq && !self.gprs.ul.active && self.user_plane.chreq_wait == 0 {
                // answered after the BSC's reaction time, as a PACKET RESOURCE REQUEST is
                self.user_plane.chreq_wait = twophase::PUA_AFTER_BLOCKS;
            }
            if p.fin && self.gprs.dl.state == DlState::Final {
                self.release_dl(fx, "acknowledged");
            }
            return;
        }
        if let Some(tlli) = rlcmac::parse_prr_tlli(l2) {
            if self.log {
                let what = alloc::format!("PACKET RESOURCE REQUEST TLLI={tlli:08X}{polled}");
                vlog!(self, fx, "{}", Block("ul", b, l2, &what));
            }
            self.gprs_resource_request(fx, tlli);
            return;
        }
        if self.log {
            let what = alloc::format!("control, message type 0x{:02X}", if ty < 0 { 0 } else { ty as u32 });
            vlog!(self, fx, "{}", Block("ul", b, l2, &what));
        }
    }

    /// Uplink radio block `b` of the PDCH, `l2` its whole octets in any scheme: a data block is read at its length, a
    /// control block (always CS-1) by its first 23 octets.
    pub(crate) fn gprs_pdch_ul_block(&mut self, fx: &mut Effects, b: &UmBlock, l2: &[u8]) {
        if !self.cell.gprs || b.tn != self.cell.pdch_tn || l2.len() < BLOCK_BYTES {
            return;
        }
        inc(&mut self.gprs.n_ul);
        match l2[0] >> 6 {
            0 => self.ul_data(fx, b, l2),
            1 => {
                let mut c = [0u8; BLOCK_BYTES];
                c.copy_from_slice(&l2[..BLOCK_BYTES]);
                self.ul_control(fx, b, &c);
            }
            _ => vlog!(self, fx, "{}", Block("ul", b, l2, &"payload type reserved")),
        }
    }

    /// A PACKET CHANNEL REQUEST on the RACH: true if `ra` is packet access this network answers (the IMMEDIATE
    /// ASSIGNMENT queued on the AGCH), false to leave it to the circuit side.
    pub(crate) fn gprs_rach(&mut self, fx: &mut Effects, fn_: u32, ra: u8) -> bool {
        if self.gprs_single_block(fx, fn_, ra) {
            return true; // two-phase access (`twophase.rs`)
        }
        if !self.cell.gprs || ra & 0xF8 != 0x78 {
            return false; // one phase
        }
        let g = &mut self.gprs;
        inc(&mut g.n_access);
        g.ul = UlTbf {
            active: true,
            tfi: GPRS_TFI,
            usf: GPRS_USF,
            ra,
            rach_fn: fn_,
            ..UlTbf::default()
        };
        self.user_plane.ul_resolved = false; // one-phase access: contention to resolve
        let mut l2 = [0u8; BLOCK_BYTES];
        ia_uplink(self, &self.gprs.ul, &mut l2);
        if !self.agch_push(&l2, fn_) {
            return true; // queue full
        }
        inc(&mut self.gprs.n_ia);
        vlog!(
            self,
            fx,
            "VNET gprs: packet channel request ra=0x{ra:02X} fn={fn_} -> uplink TBF TFI {} USF {} on TN {}",
            self.gprs.ul.tfi,
            self.gprs.ul.usf,
            self.cell.pdch_tn
        );
        true
    }

    /// The report's GPRS lines.
    pub(crate) fn gprs_report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        const DL: [&str; 4] = ["none", "assigned", "data", "final"];
        const GMM: [&str; 3] = ["detached", "accepted", "attached"];
        let g = &self.gprs;
        write!(
            f,
            "vnet: gprs rac={} pdch TN {}  packet-access={} assigned={} pdch dl={} ul={} (data {})  tbf {}",
            self.cell.rac,
            self.cell.pdch_tn,
            g.n_access,
            g.n_ia,
            g.n_dl,
            g.n_ul,
            g.n_ul_data,
            if g.ul.active { "up" } else { "none" }
        )?;
        if g.ul.has_tlli {
            write!(f, " tlli={:08X}", g.ul.tlli)?;
        }
        writeln!(f, ", downlink {}", DL[g.dl.state as usize])?;
        writeln!(
            f,
            "vnet: gprs rlc: llc up={} down={} (waiting {}, refused {})  puan={} pda={} pua={} data-blocks={} (again \
             {})  answers pca={} pdan={}  tbfs ended ul={} dl={}",
            g.n_llc_ul,
            g.n_llc_dl,
            g.dlq_n,
            g.n_dlq_full,
            g.n_puan,
            g.n_pda,
            g.n_pua,
            g.n_dl_data,
            g.n_dl_again,
            g.n_pca,
            g.n_pdan,
            g.n_ul_tbf,
            g.n_dl_tbf
        )?;
        let s = &g.sgsn;
        writeln!(
            f,
            "vnet: sgsn gmm {} imsi={} p-tmsi={:08X} tlli={:08X}  llc ul={} (bad {}) dl={}  attach={} complete={} \
             detach={} rau={} other={}",
            GMM[s.gmm as usize],
            crate::CStr(if s.imsi[0] != 0 { &s.imsi } else { b"-" }),
            s.ptmsi,
            s.tlli,
            s.n_llc_ul,
            s.n_llc_bad,
            s.n_llc_dl,
            s.n_attach,
            s.n_attach_complete,
            s.n_detach,
            s.n_rau,
            s.n_gmm_other
        )?;
        self.user_report(f)
    }
}
