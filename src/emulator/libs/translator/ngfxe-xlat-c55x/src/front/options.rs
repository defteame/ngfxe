// SPDX-License-Identifier: MPL-2.0

//! **How blocks are made** ([`FrontOptions`]): the longest block, the budget's segments and what it counts ([`Unit`]),
//! the core's cost model, where a block may reach the I/O space ([`IoMode`]), the instruction cache, the resume points
//! and the clean-up.

use super::*;
use ngfxe_cpu_c55x::{Config, IntmWindow, PageModel};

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
    /// **The core's model** ([`CoreModel`]): the pages, the status bits and the registers' map a block's instructions
    /// go by. The dispatcher sets it from the core's own configuration before any translation. A plain byte as
    /// [`FrontOptions::pages`], the padding's last: with the feature `copr` the struct is one word longer.
    pub model: CoreModel,
    /// **A recheck end checked in the block**: after a bundle that changes what an entry is checked by (the interrupt
    /// enables written, INTM cleared), the block makes the entry's checks itself (`key::entry_state`, the boundary's
    /// lines as the chain found them: inside a chain they move only by an event, which ends it first) and ends as any
    /// end where they hold, a link the code may hold; else at a recheck end, which the dispatcher judges. Off by
    /// default: every such bundle ends at a recheck end.
    pub link_rechecks: bool,
    /// **The bus carries TI's hardware extensions** (`copr()`, `ngfxe_cpu_c55x::copr`): a bundle that holds one of
    /// their encodings is translated, its operation a call of the bus's coprocessor from the block
    /// ([`ngfxe_xlat::ir::Inst::Copr`], past every guard of the bundle). Off by default: every such bundle is the
    /// interpreter's ([`super::COPR`]).
    #[cfg(feature = "copr")]
    pub copr: bool,
    /// **How a block meets a bus like TIKU's** ([`BusRules`]: another page's words read past a block's first bundle
    /// and as long words; a waited end taken in the block; another page's words written; blocks for runs apart). None
    /// by default.
    pub bus: BusRules,
}

/// **The core's model a block is made for**: the page model, the status register layout and the interrupt mask's window
/// of [`Config`], of which the translator knows two sets. The core's configuration decides which ([`CoreModel::of`]);
/// a core of any other set is the interpreter's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoreModel(u8);

impl CoreModel {
    /// [`Config::lead3`]'s: the three main data page pointers, the MMRs in the pages the bus says
    /// ([`CoreFacts::mmr_pages`]).
    pub const LEAD3: CoreModel = CoreModel(0);
    /// [`Config::rev2`]'s: each pointer with its own high part, the MMRs in page 0 alone (SPRU371F §2.6, §6.4).
    pub const REV2: CoreModel = CoreModel(1);

    /// The model of a core configured as `cfg`; `None` for a set the translator does not know.
    #[must_use]
    pub const fn of(cfg: &Config) -> Option<CoreModel> {
        match (cfg.page, cfg.status, cfg.intm) {
            (PageModel::Lead3Mdp, StatusLayout::Lead3, IntmWindow::Pre22) => Some(CoreModel::LEAD3),
            (PageModel::Rev2, StatusLayout::Rev2, IntmWindow::Rev22) => Some(CoreModel::REV2),
            _ => None,
        }
    }

    /// The model whose page model is `page`.
    #[must_use]
    pub const fn of_page(page: PageModel) -> CoreModel {
        match page {
            PageModel::Lead3Mdp => CoreModel::LEAD3,
            PageModel::Rev2 => CoreModel::REV2,
        }
    }

    /// Whether it is revision 2's.
    #[inline(always)]
    #[must_use]
    pub const fn is_rev2(self) -> bool {
        self.0 == CoreModel::REV2.0
    }

    /// Its page model.
    #[must_use]
    pub const fn page(self) -> PageModel {
        if self.is_rev2() {
            PageModel::Rev2
        } else {
            PageModel::Lead3Mdp
        }
    }

    /// Its status register layout.
    #[must_use]
    pub const fn status(self) -> StatusLayout {
        if self.is_rev2() {
            StatusLayout::Rev2
        } else {
            StatusLayout::Lead3
        }
    }

    /// The preset a core of this model is configured as, but for its costs and its cache.
    #[must_use]
    pub const fn config(self) -> Config {
        if self.is_rev2() {
            Config::rev2()
        } else {
            Config::lead3()
        }
    }
}

/// **The rules a block meets a bus like TIKU's by** (with [`IoMode::FirstBundle`]), each a bit of one byte so
/// [`FrontOptions`] keeps its size: [`BusRules::FAR_READS`], [`BusRules::WAITS_IN_CODE`], [`BusRules::FAR_WRITES`],
/// [`BusRules::PRIVATE_RUNS`]; [`BusRules::NONE`] by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BusRules(u8);

impl BusRules {
    /// No rule: another page's word read in a block's first bundle alone and never written, a long word in the fast
    /// path's pages alone, every waited end left to the dispatcher, which counts the waits.
    pub const NONE: BusRules = BusRules(0);
    /// **Another page's words read past a block's first bundle and as long words**: a word in any bundle outside the
    /// loops the block holds, the step first crossed to its bundle's start where that lies past the edge
    /// ([`ngfxe_xlat::ir::Inst::Cross`]: the interpreter's bus answers it at its bundle's step); a `dbl(Lmem)` read of
    /// another page, its two words in one access ([`ngfxe_xlat::ir::Inst::FarRead2`], [`crate::Ports::data_read2`]).
    /// A read is no event (`docs/architecture/machine.md#the-rule`), and the bus refuses one it would count, refuse or
    /// stall.
    pub const FAR_READS: BusRules = BusRules(1);
    /// **A waited end taken in the block**: after a bundle whose bus access waited, the block takes the waits itself
    /// ([`ngfxe_xlat::ir::Inst::Waits`]: rounded as the core rounds a bundle's, counted in its cycles) and ends at a
    /// point the run goes on from, as any end; where the bus wants the core back it leaves as without this rule, the
    /// dispatcher asking the bus.
    pub const WAITS_IN_CODE: BusRules = BusRules(2);
    /// **Another page's words written**, where [`BusRules::FAR_READS`] reads them: one bus access, made at the
    /// bundle's commit past every guard and before any other write ([`ngfxe_xlat::ir::Inst::FarWrite`],
    /// [`crate::Ports::data_write`]); refused, with nothing written, where the write could meet the core's decoded code
    /// (the guest checks the frame's map first) or the bus would do more than a plain store.
    pub const FAR_WRITES: BusRules = BusRules(4);
    /// **Blocks for runs apart** (`ngfxe_cpu_c55x::xlat::Blocks::private_run`: a DSP that runs ahead of another
    /// privately, its changes kept to be put back): every write guard also minds the frame's
    /// [`crate::frame::Part::wextra`], which such a run sets to [`crate::frame::SAVE`], so a block writes there only
    /// into a granule the run's bus has saved; the dispatcher keeps the bit on every other granule. TIKU's C-DSP alone,
    /// where its windows' first runs may run in its blocks; off by default (the UPP's DSP): the guards as before.
    pub const PRIVATE_RUNS: BusRules = BusRules(8);
    /// Bundles fetched with the instruction cache off from the range the bus declares (`C55xBus::PLAIN_FETCH`) run in
    /// blocks, their wait charged there (`Tx::plain_fetch`). Off by default: such a bundle is the interpreter's.
    pub const PLAIN_FETCH: BusRules = BusRules(16);
    /// **A port written beside another page's word read**: a bundle may do both, the read first, as the interpreter does
    /// them. The port's refusal then has to take the read back, so its access says so ([`crate::READ_BESIDE`]). Off by
    /// default: such a bundle is the interpreter's.
    pub const PORT_BESIDE_READ: BusRules = BusRules(32);
    /// **A conditional repeat's failing pass made in the block** (`loops::failing_pass`): the repeated bundle's stores
    /// and the pointers' steps where `RPTCC`'s condition no longer holds, for a bundle that does no more than that. Off
    /// by default: the block leaves before that pass, and the interpreter makes it.
    pub const FAILING_PASS: BusRules = BusRules(64);
    /// **Another page's word written beside one read** (`MOV Xmem, Ymem` between two such words), with
    /// [`BusRules::FAR_WRITES`]: the read first, the write at the commit, as the interpreter does them. The write's
    /// refusal then takes the read back ([`crate::Ports::take_back`]). A long move (`MOV dbl(Xmem), dbl(Ymem)`) reads
    /// and writes such long words, each in one access ([`crate::Ports::data_write2`]). And one such word read or
    /// written by a member of a soft-dual packet, whose other member's word lies in the internal RAM. Off by default:
    /// such a bundle is the interpreter's.
    pub const WORD_BESIDE_READ: BusRules = BusRules(128);
    /// Every rule both of TIKU's DSPs take (not [`BusRules::PRIVATE_RUNS`], the C-DSP's alone).
    pub const ALL: BusRules = BusRules(7);
    /// Every rule there is: the bits [`BusRules::from_bits`] takes.
    const KNOWN: u8 = Self::ALL.0
        | Self::PRIVATE_RUNS.0
        | Self::PLAIN_FETCH.0
        | Self::PORT_BESIDE_READ.0
        | Self::FAILING_PASS.0
        | Self::WORD_BESIDE_READ.0;

    /// This and `other`'s rules.
    #[must_use]
    pub const fn with(self, other: BusRules) -> BusRules {
        BusRules(self.0 | other.0)
    }

    /// Whether it holds every rule of `rules` (and `rules` names one).
    #[must_use]
    pub const fn has(self, rules: BusRules) -> bool {
        rules.0 != 0 && self.0 & rules.0 == rules.0
    }

    /// Its bits (the maker's wire).
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The rules of `bits`; `None` where a bit names none.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<BusRules> {
        if bits | Self::KNOWN == Self::KNOWN {
            Some(BusRules(bits))
        } else {
            None
        }
    }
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
/// edge ([`crate::dispatch::Dispatcher::try_run_to`]). At most one access a bundle ([`BusRules::PORT_BESIDE_READ`] apart),
/// none in a block loop or a repeat the block does not unroll, none in a bundle that changes the flow.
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
            model: CoreModel::LEAD3,
            link_rechecks: false,
            #[cfg(feature = "copr")]
            copr: false,
            bus: BusRules::NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::{BusRules, CoreModel, FrontOptions};

    /// **The fast path's pages and the core's model move nothing**: they lie past every field with a niche, so the
    /// fields the run path reads stay in place. Both fit the struct's padding; with the feature `copr` its own byte
    /// is one more than the padding holds, and the struct is one word longer.
    #[test]
    fn the_pages_lie_in_the_padding() {
        assert_eq!(size_of::<FrontOptions>(), if cfg!(feature = "copr") { 44 } else { 40 });
        assert!(offset_of!(FrontOptions, pages) > offset_of!(FrontOptions, io));
        assert!(offset_of!(FrontOptions, model) > offset_of!(FrontOptions, io));
    }

    /// **The two presets' models, and no other set's**: a core whose page model, status layout and interrupt window
    /// are not one preset's three is none the translator knows.
    #[test]
    fn a_model_is_a_presets_three_knobs() {
        use ngfxe_cpu_c55x::{Config, IntmWindow, PageModel, StatusLayout};
        for m in [CoreModel::LEAD3, CoreModel::REV2] {
            assert_eq!(CoreModel::of(&m.config()), Some(m));
            assert_eq!(CoreModel::of_page(m.page()), m);
            assert_eq!(m.config().status, m.status());
        }
        let mut known = 0;
        for page in [PageModel::Lead3Mdp, PageModel::Rev2] {
            for status in [StatusLayout::Lead3, StatusLayout::Rev2] {
                for intm in [IntmWindow::Pre22, IntmWindow::Rev22] {
                    let cfg = Config {
                        page,
                        status,
                        intm,
                        ..Config::lead3()
                    };
                    known += u32::from(CoreModel::of(&cfg).is_some());
                }
            }
        }
        assert_eq!(known, 2);
    }

    /// **Every combination of the rules read back from its bits**; every bit names a rule.
    #[test]
    fn the_bus_rules_read_back_from_their_bits() {
        let every = BusRules::ALL.with(BusRules::PRIVATE_RUNS);
        assert_eq!(BusRules::from_bits(every.bits()), Some(every));
        assert_eq!(BusRules::from_bits(8), Some(BusRules::PRIVATE_RUNS));
        assert!(!BusRules::ALL.has(BusRules::PRIVATE_RUNS));
        assert_eq!(BusRules::from_bits(16), Some(BusRules::PLAIN_FETCH));
        assert!(!every.has(BusRules::PLAIN_FETCH));
        assert_eq!(BusRules::from_bits(32), Some(BusRules::PORT_BESIDE_READ));
        assert!(!every.has(BusRules::PORT_BESIDE_READ));
        assert_eq!(BusRules::from_bits(64), Some(BusRules::FAILING_PASS));
        assert!(!every.has(BusRules::FAILING_PASS));
        assert_eq!(BusRules::from_bits(128), Some(BusRules::WORD_BESIDE_READ));
        assert!(!every.has(BusRules::WORD_BESIDE_READ));
        for byte in 0..=u8::MAX {
            assert_eq!(BusRules::from_bits(byte).map(BusRules::bits), Some(byte), "{byte:#x}");
        }
    }
}
