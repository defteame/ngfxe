// SPDX-License-Identifier: MPL-2.0

//! The tripwires: the pipeline-visible effects a sequential ISS does not reproduce, counted where they happen. The C55x
//! pipeline is protected (a sequence behaves as if executed one instruction at a time, SPRU371F §1.7.2 \[C:doc\])
//! except where TI documents otherwise; each documented exception is a variant here, its source in its docs. A tripwire
//! never changes execution. It counts hits and keeps the first pc, saved with the core; the translator's replay
//! compares them (`ngfxe-xlat-c55x`).
//!
//! The P unit hooks the repeat and interrupt rows (it owns loops and the INTM window), the address engine the CDP-page
//! row (it alone knows an address came through CDP), and the frame the rest.

/// A tripwire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Trip {
    /// Both halves of a parallel pair wrote one register, one in the address phase and one in the execute phase, as
    /// SPRU374G §2.2 allows; the execute phase's value stands. Both in one phase is undefined in the silicon and stops
    /// the core. Pipeline protection does not cover a parallel pair (SPRU371F §1.7.2 note). Hook: the frame.
    PairSameDestination = 0,
    /// A step began with a pair's second instruction (its parallel-enable bit set \[D\], or the `0x9E` or `0x9F`
    /// `XCC`/`XCCPART` that pairs by its opcode, `L3-XCC-9E`, `L3-XCC-9F`): a branch or return into the middle of a
    /// pair \[S: executed alone; a `0x9E` alone makes nothing conditional, a `0x9F` alone decides for the next bundle
    /// as a `0x96` does\]. Hook: the frame.
    PairSecondAlone = 1,
    /// A data write into the instruction bytes already fetched: the bundle's own and the next 64 (the instruction
    /// buffer queue, SPRU371F §1.2 \[C:doc\]; the window is \[S\]). This covers a write into a running `RPTBLOCAL` body
    /// (a local loop runs from the queue, SPRU374G p. 5-399). Hook: the frame (the bundle's window), the P unit (a
    /// running `RPTBLOCAL` body).
    FetchedWindowWrite = 2,
    /// A write to BRAF, which is not pipeline-protected (SPRU371F §2.10.2.2). Hook: the frame.
    BrafWrite = 3,
    /// A write to BRC0/BRC1 in the last three instructions of a block-repeat loop (SPRU371F §2.9.2 note). Hook: the P
    /// unit.
    BrcNearLoopEnd = 4,
    /// An MPNMC update followed too closely by a branch (SPRU371F §2.10.4.7, Tables 2-14 and 2-15). Hook: the P unit.
    MpnmcBranch = 5,
    /// An interrupt the pre-2.2 INTM window let in, or one it would have let in under the other knob (SPRU371F
    /// §2.10.2.8). Hook: the P unit.
    IntmWindow = 6,
    /// A data access through CDP under the Lead3 page model while MDP and MDP05 differ: the case where CDP paged by MDP
    /// (US 6,363,470 Table 1 \[R\], the core's) and by MDP05 \[U\] reach different words (`L3-CDP-PAGE`). Hook: the
    /// address engine, through [`crate::exec::Exec::cdp_access`].
    CdpPage = 7,
    /// Both members of a parallel pair wrote one status bit in one phase (undefined in SPRU374G §2.2). Under the Lead3
    /// the second member's value stands (the delta register's `L3-PAIR-STATUS` \[S\]), on revision 2 CARRY's alone
    /// (`R2-PAIR-CARRY` \[S\]), and another bit stops. Hook: the pair executor.
    PairStatus = 8,
}

/// How many tripwires.
pub const N_TRIPS: usize = 9;

/// The instruction buffer queue's bytes, the reach of [`Trip::FetchedWindowWrite`] \[S: the queue's size, SPRU371F
/// §1.2\].
pub const FETCHED_WINDOW: u32 = 64;

/// Hits and the first hit's pc, per tripwire. Saved in the `lead3` section, so a restored run reports the totals an
/// unbroken run would.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Tripwires {
    /// Hits.
    pub hits: [u64; N_TRIPS],
    /// The first hit's pc (0 before any).
    pub first_pc: [u32; N_TRIPS],
}

impl Tripwires {
    /// Records a hit of `t` at `pc`.
    pub fn hit(&mut self, t: Trip, pc: u32) {
        let i = t as usize;
        if self.hits[i] == 0 {
            self.first_pc[i] = pc;
        }
        self.hits[i] = self.hits[i].saturating_add(1);
    }

    /// The hits of `t`.
    #[must_use]
    pub const fn count(&self, t: Trip) -> u64 {
        self.hits[t as usize]
    }
}
