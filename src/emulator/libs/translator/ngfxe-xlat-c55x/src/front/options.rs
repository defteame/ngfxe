// SPDX-License-Identifier: MPL-2.0

//! **How blocks are made** ([`FrontOptions`]): the longest block, the budget's segments and what it counts ([`Unit`]),
//! the core's cost model, where a block may reach the I/O space ([`IoMode`]), the instruction cache, the resume points
//! and the clean-up.

use super::*;

/// How blocks are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrontOptions {
    /// The longest block, in bundles (a loop's bundles counted once).
    pub max_bundles: u32,
    /// The budget's segments: a block checks the budget at entry for its first `segment` bundles, then every `segment`
    /// bundles outside its loops and at each loop iteration. 0: one segment, the whole block; 1: every bundle (a
    /// step-bounded run). 8 by default (16 left a longer tail to the interpreter; 4 and below were no better).
    pub segment: u32,
    /// The core's cycles per cost class (its `Config::cost`): a block's cycles are summed from it.
    pub cost: CostModel,
    /// Some pages of the internal RAM are [`SLOW`] (shared, or with waits): every read checks its page's attributes
    /// too (else only writes do, for [`CODE`]). Set from the dispatcher's memory map before any translation.
    pub slow_pages: bool,
    /// Where a block may reach the I/O space ([`IoMode`]).
    pub io: IoMode,
    /// What the budget counts ([`Unit`]).
    pub unit: Unit,
    /// The core has the Lead3's instruction cache (`Config::icache`): a cacheable bundle in memory that waits is
    /// fetched through it while CAEN is set, each cache block checked with its guards
    /// ([`ngfxe_xlat::ir::Inst::Fetched`]): a hit costs no time and is counted ([`crate::frame::HITS`]). Else such a
    /// bundle is the interpreter's.
    pub icache: bool,
    /// A diagnostic: each guard of a bundle gets its own side exit, which records where the guard was made
    /// ([`ngfxe_xlat::build::ExitSite::why`]); same semantics, more exits (the dispatcher counts them by guard).
    pub split_guards: bool,
    /// Resume points between top-level bundles ([`ngfxe_xlat::ir::Func::resumes`]), where the dispatcher may enter a
    /// block; kept only for an executor that runs a block from one (`Caps::resumes`; else the dispatcher clears it).
    pub resumes: bool,
    /// The block's code cleaned up before any executor sees it ([`ngfxe_xlat::opt`]).
    pub clean: bool,
    /// The clean-up's width rules too, for an executor that gains by them (`Caps::widths`; else the dispatcher clears
    /// it).
    pub widths: bool,
    /// The I/O port the core's bus may hold steady, whose polls are the core's ([`super::POLL`]). `None` (the default):
    /// a poll of any port translates like any loop (a bus that declares no port steady; the recorded worlds' replay).
    pub poll_port: Option<u16>,
    /// **The data pages the fast path reaches**: 1, page 0; 2, pages 0 and 1 (a 17-bit address). Set from the geometry
    /// ([`crate::frame::Geometry::DATA_PAGES`]) with [`FrontOptions::slow_pages`], since a window past page 0 has
    /// words past its RAM and MMRs in each page. A plain byte on purpose: with no niche it lies in the struct's
    /// padding and moves none of the fields the run path reads.
    pub pages: u8,
}

/// What a run's budget counts: bundles (a recording's steps) or cycles (the machine's time: run-ahead's limit,
/// [`crate::dispatch::Dispatcher::try_run_to`]). A bundle runs while the cycles before it are fewer than the budget,
/// as the interpreter runs every bundle that starts before its run's limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Bundles.
    Bundles,
    /// Cycles.
    Cycles,
}

/// Where a block may reach the I/O space. A port access is a device's event, which ends run-ahead's run at the end of
/// its step (`docs/architecture/machine.md#the-rule`), so the dispatcher bounds a block that holds one by the step's
/// edge ([`crate::dispatch::Dispatcher::try_run_to`]). At most one access a bundle, none in a block loop or a repeat
/// the block does not unroll, none in a bundle that changes the flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoMode {
    /// Never: every port access is the interpreter's.
    Never,
    /// In a block's first bundle only.
    FirstBundle,
    /// In any bundle.
    Any,
}

impl Default for FrontOptions {
    fn default() -> FrontOptions {
        FrontOptions {
            max_bundles: 64,
            segment: 8,
            cost: CostModel::DEFAULT,
            slow_pages: false,
            io: IoMode::Any,
            unit: Unit::Bundles,
            icache: false,
            split_guards: false,
            resumes: true,
            clean: true,
            widths: true,
            poll_port: None,
            pages: 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::FrontOptions;

    /// **The fast path's pages move nothing**: they lie in the struct's padding, past every field with a niche, so the
    /// fields the run path reads stay in place and the dispatcher's struct keeps its size.
    #[test]
    fn the_pages_lie_in_the_padding() {
        assert_eq!(size_of::<FrontOptions>(), 40);
        assert!(offset_of!(FrontOptions, pages) > offset_of!(FrontOptions, io));
    }
}
