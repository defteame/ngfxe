// SPDX-License-Identifier: MPL-2.0

//! The core's surface for a translator of its code (`ngfxe-xlat-c55x`): the facts the core decides a bundle's run by,
//! shared so a translator decides them the same way, and the calls a dispatcher needs to run translated blocks between
//! the core's steps.
//!
//! | Item | What |
//! |---|---|
//! | [`Lead3::decode_at`], [`Lead3::decode_quiet`], [`Lead3::decode_copy`], [`Lead3::decode_from`] | the bundle at a pc as the core runs it |
//! | [`Lead3::block_ready`], [`Lead3::boundary_lines`], [`boundary_quiet`] | where a block may be entered |
//! | [`Lead3::retire`] | a translated block's counts and time |
//! | [`fetch_lines`] (with [`FillMemory`], [`Fetch`], [`BLOCKS`], [`MISS_RETURN_CYCLES`]), [`Lead3::take_fills`] | the instruction cache's fetch over a copy of its lines, and a block's fills taken back |
//! | [`Lead3::code_pages`], [`Lead3::code_epoch`] | where pre-decoded code may lie, and how often code was dropped |
//! | [`row_flags`], [`nonrepeatable`], [`address_phase_only`], [`stack_step`], [`is_xcc`], [`is_xcc_part`] | the P unit's per-row rules |
//! | [`Bundle`], [`Op`] (its [`Op::mem_form`], [`Op::dual_code`]), [`FETCH`] | a bundle as the core runs it |
//! | [`Cond::decode`], with [`Relop`] and [`TcOp`] | what a condition code tests |
//! | [`Dm`], [`Carry`], [`M32`] | the D unit's modes, CARRY handling and 32-bit mask |
//! | [`swaps`] | the register pairs a `SWAP` code exchanges |
//! | [`dual_kind`], [`ar_modifier`], [`dual_modifier`], [`cmem_modifier`], [`cdp_modifier`], with [`Dual`], [`Modifier`], [`Ptr`] and [`Size`] | the address engine's decode tables |
//! | [`mmr_decode`], [`mmr_decode_write`], with [`MmrReg`] | the register an MMR address names in a page model |
//! | [`lone_nop`], [`poll_head_port`], [`poll_port_of`] | the run-ahead waits' shapes |
//! | [`Table`] (its [`Table::owner`]) | the unit that registers a row: the file a translator keeps its arm in |
//!
//! A translator takes these here, and the registers (with [`crate::regs::loop_ctx`]), status bits, knobs and cost model
//! from [`crate::regs`], [`crate::status`], [`crate::config`] and [`crate::cost`]; never from the units, the
//! pre-decoder or the waits' modules.
//!
//! Exactness is the translator's: a block entered where [`Lead3::block_ready`] and [`boundary_quiet`] hold, run as the
//! core would and retired with [`Lead3::retire`], leaves the core where its own steps would. The lockstep replay in
//! `ngfxe-xlat-c55x` holds a translator to that. Nothing here changes the core's own steps (HLE mode's A/B SAME, LLE
//! mode's runs byte-identical).

use alloc::boxed::Box;

use crate::bus::C55xBus;
use crate::config::StatusLayout;
use crate::cpu::{Lead3, Pending};
use crate::exec::Seen;
use crate::regs::{Reg, Regs};
use crate::status::{self, Mode};
use crate::unit::p;

pub use crate::icache::{BLOCKS, Fetch, FillMemory, MISS_RETURN_CYCLES, fetch_lines};
pub use crate::mmr::{MmrReg, decode as mmr_decode, decode_write as mmr_decode_write};
pub use crate::nopwait::lone_nop;
pub use crate::pollwait::{poll_head_port, poll_port_of};
pub use crate::predecode::{Bundle, CodeEpoch, FETCH, Op};
pub use crate::unit::Table;
pub use crate::unit::cond::{Cond, Relop, TcOp};
pub use crate::unit::d::dp::{Carry, Dm, M32};
pub use crate::unit::ea::{Dual, Modifier, Ptr, Size, ar_modifier, cdp_modifier, cmem_modifier, dual_modifier};

/// The blocks that ran of late ([`Blocks::ran`]).
#[derive(Clone, Debug, Default)]
pub struct Ran {
    /// How many ran.
    pub blocks: usize,
    /// Those entered most often first, as far as they go in, as [`Blocks::warm_from`] takes them.
    pub profile: alloc::vec::Vec<u8>,
    /// How many go in.
    pub named: usize,
    /// The program's bytes these were made from: from, and up to.
    pub code: alloc::vec::Vec<(u32, u32)>,
}

/// Translated code in the core's runs (`docs/architecture/processors-and-dsp.md#the-code-translator`): a translator
/// (`ngfxe-xlat-c55x`'s `Dispatcher`) that [`Lead3::run_ahead_with`] offers the next bundles to before interpreting
/// one. It runs translated blocks as the core's steps would, or declines. Its report and profile are the process's
/// work, never state.
pub trait Blocks<B: C55xBus> {
    /// Runs translated code from where `core` stands. Every bundle it runs starts before `limit` (the core's local
    /// time, master ticks); every bundle of a block that may meet an event, and of every block after one, starts before
    /// `edge`, the current step's end. Returns the bundles run; 0 lets the core interpret its next bundle.
    fn run_blocks(&mut self, core: &mut Lead3<B>, bus: &mut B, limit: u64, edge: u64) -> u64;

    /// The poll wait's port ([`crate::pollwait`]). `Some(port)`: the machine has read I/O `port`, which its bus may
    /// hold steady, at program byte `head`; the translator drops its blocks over those bytes and from then on leaves
    /// polls of the port to the core (no block starts at a poll's head; one that reaches it ends there). `None` (a
    /// restore) drops that rule until the machine reads the port again.
    ///
    /// The translator's state, not the machine's: it follows from the machine's reads alone, so runs with the same
    /// reads agree, and where a block ends never moves the machine. Does nothing by default.
    fn poll_port(&mut self, port: Option<u16>, head: u32) {
        let _ = (port, head);
    }

    /// What it did, as text for a report. Writes nothing by default.
    ///
    /// # Errors
    /// The writer's.
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let _ = out;
        Ok(())
    }

    /// What it translated, as bytes a later run's [`Blocks::warm_from`] takes (a frontend keeps it beside the phone).
    /// Empty by default.
    fn profile(&self) -> alloc::vec::Vec<u8> {
        alloc::vec::Vec::new()
    }

    /// What another translator of the same code has not been told of [`Blocks::profile`]: with `told` `None` all of it,
    /// else the blocks made after the first `told` of them; `told` counts them then. At most `most` bytes at a time, and
    /// empty where there is nothing to tell (by default).
    fn profile_since(&self, told: &mut Option<usize>, most: usize) -> alloc::vec::Vec<u8> {
        let _ = (told, most);
        alloc::vec::Vec::new()
    }

    /// The blocks that run from now on are those [`Blocks::ran`] has. Nothing by default.
    fn runs_anew(&mut self) {}

    /// The blocks that ran since ([`Blocks::runs_anew`]), for another translator of the same code, `most` bytes of
    /// their profile at most. None by default.
    fn ran(&self, most: usize) -> Ran {
        let _ = most;
        Ran::default()
    }

    /// A warm start from an earlier run's [`Blocks::profile`]: what it names is translated when first met. What it was
    /// given before stays. Whether it was taken (false by default).
    fn warm_from(&mut self, profile: &[u8]) -> bool {
        let _ = profile;
        false
    }

    /// Makes blocks a warm start named ahead of their first meeting, from the state each names and the code as it
    /// stands, with nothing run: a few at a time. Whether there are more. None by default.
    fn make_named(&mut self, core: &mut Lead3<B>, bus: &mut B) -> bool {
        let _ = (core, bus);
        false
    }

    /// Taken to another core (its blocks carried into another machine, its executor and their code with them): what it
    /// keeps of a core (its pages' marks, the code epoch) is read again from the next core that offers it bundles, and
    /// each block is checked by content at its next entry, as after a restore. Nothing by default.
    fn rebind(&mut self) {}

    /// Its makings in flight: handed to its executor and not done there. None by default.
    fn in_flight(&self) -> usize {
        0
    }

    /// Has its blocks made away from the machine's thread a few at a time from now on, or as many at once as are hot.
    /// It decides when blocks come, never what they do. Nothing by default.
    fn few_makings(&mut self, on: bool) {
        let _ = on;
    }

    /// The blocks it holds (a report's count). None by default.
    fn blocks(&self) -> usize {
        0
    }

    /// Waits up to `budget_us` microseconds for a making in flight to be done, where its executor can wait (natively);
    /// the blocks done come into its cache at its next offer. Returns the makings still in flight. Waits for none by
    /// default.
    fn settle(&mut self, budget_us: u64) -> usize {
        let _ = budget_us;
        0
    }

    /// Keeps a record of each block it makes from now on for a store kept between runs (`true`), or stops. Nothing by
    /// default.
    fn keep_records(&mut self, on: bool) {
        let _ = on;
    }

    /// The records of its blocks for a store, as bytes a later run's [`Blocks::take_store`] reads (the wire's version
    /// and its guest's tag first). Empty by default.
    fn store_bytes(&self) -> alloc::vec::Vec<u8> {
        alloc::vec::Vec::new()
    }

    /// How many records [`Blocks::store_bytes`] holds, counted without making them. None by default.
    fn store_records(&self) -> usize {
        0
    }

    /// Whether it reads a store's records ([`Blocks::store_bytes`]' bytes): its wire's version and its guest's tag, the
    /// records whole. False by default.
    fn reads_store(&self, bytes: &[u8]) -> bool {
        let _ = bytes;
        false
    }

    /// Takes a store's records ([`Blocks::store_bytes`]' bytes), each compiled as the core is offered bundles and
    /// checked by content at its first entry: whether it read them (another build's or another guest's are refused
    /// whole). False by default.
    fn take_store(&mut self, bytes: &[u8]) -> bool {
        let _ = bytes;
        false
    }

    /// Lends its offers' filter for a run, boxed (lent and given back by its pointer), so the core refuses those offers
    /// itself ([`OfferFilter::refuse`]) without a call. The core gives it back ([`Blocks::return_filter`]) when the run
    /// returns; meanwhile the translator is called only through [`Blocks::run_offered`]. `None` by default: every offer
    /// goes to [`Blocks::run_blocks`].
    fn lend_filter(&mut self) -> Option<Box<OfferFilter>> {
        None
    }

    /// Takes back the filter [`Blocks::lend_filter`] lent, as the core left it.
    #[allow(clippy::boxed_local)] // the filter goes back by its pointer; the box is the translator's
    fn return_filter(&mut self, filter: Box<OfferFilter>) {
        let _ = filter;
    }

    /// Whether its blocks may run in a **run apart** ([`Blocks::private_run`]). `false` by default: such a run is the
    /// interpreter's.
    fn private_runs(&self) -> bool {
        false
    }

    /// A **run apart** from another master starts (`on`) or ends: a run whose changes are kept to be put back (a node's
    /// DSP that runs ahead of another privately), its bus saving each granule (32 data words) of the DSP's own memory
    /// before the run first writes it and handing them over ([`C55xBus::take_saved`]). In one, a block writes only into
    /// a granule saved so far; every other write is the interpreter's, whose bus saves it first. Nothing by default.
    fn private_run(&mut self, on: bool) {
        let _ = on;
    }

    /// **Watches data words**, a few ranges `(first, count)`, until told otherwise, in place of those watched before; an
    /// empty slice: none. A block's store to one is the interpreter's: the block leaves before the bundle, with nothing
    /// of it done, so the machine sees the store on its bus. A block may leave so for a word near them too; its loads
    /// there stay in the block. For a machine that lets a run go on past another master's reads of the core's memory and
    /// has to make up for them before the words change. A call costs by the words' number, for short ranges little
    /// enough for one at every run. Returns whether every word is watched. `false` by default, with nothing watched.
    fn watch(&mut self, words: &[(u32, u32)]) -> bool {
        let _ = words;
        false
    }

    /// [`Blocks::run_blocks`] for an offer the lent `filter` did not refuse, without asking it again. The translator
    /// uses `filter` as its own and leaves it as the offer ends (its makings in flight noted). [`Blocks::run_blocks`]
    /// by default.
    fn run_offered(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        limit: u64,
        edge: u64,
        filter: &mut Box<OfferFilter>,
    ) -> u64 {
        let _ = filter;
        self.run_blocks(core, bus, limit, edge)
    }

    /// **Keeps data words from the blocks**: any access to one of the ranges `now`, `(first, count)`, is the
    /// interpreter's, as a store to a watched one is ([`Blocks::watch`]); those of `was`, kept so before, are the
    /// blocks' again. For a machine that lets a run go on past another master's writes to the core's memory. `false`,
    /// with none of `now` kept, where the blocks' loads ask nothing of their words or a word lies outside the core's own
    /// memory; so by default.
    fn hold(&mut self, was: &[(u32, u32)], now: &[(u32, u32)]) -> bool {
        let _ = (was, now);
        false
    }
}

/// The offers' cold filter, its state and rule the translator's. It refuses an offer before the translator's frame when
/// the run is nearly at its limit (fewer than the fewest cycles a chain starts with left), the pc is not hot yet (its
/// count moved) or the pc's block is being made, and counts each as the translator does. The translator refuses
/// through it or lends it to the core ([`Blocks::lend_filter`]): the same offers are refused at the same counts,
/// whoever asks.
#[derive(Clone, Debug)]
pub struct OfferFilter {
    /// The counters, a pc's at [`OfferFilter::slot`]: times met with no block, or a mark ([`OfferFilter::HOT`],
    /// [`OfferFilter::BLOCK`], [`OfferFilter::MAKING`]). The array's type bounds every slot, so no index is checked.
    pub cold: Box<[u16; OfferFilter::COUNTERS]>,
    /// Offers left before the translator asks its executor again which makings came back.
    pub poll: u32,
    /// The translator's makings in flight.
    pub away: bool,
    /// Offers refused: not hot yet, a block being made.
    pub quick: [u64; 2],
    /// Offers refused with fewer than the fewest cycles a chain starts with left before the run's limit.
    pub short: u64,
    /// The settings ([`OfferFilter::set`]): offers weighed in cycles, the fewest cycles a chain starts with, the filter
    /// armed (a hot count over 1, the cold filter on), and the bound the counts stay below.
    cycles: bool,
    min_start: u32,
    armed: bool,
    below: u32,
    /// The nearest gap to a run's limit (master ticks) past which an offer is not short, and the rate it was found for
    /// ([`OfferFilter::at_rate`]).
    near: u64,
    near_for: Option<(u64, u64)>,
}

impl Default for OfferFilter {
    /// A filter with its counters at 0 and nothing set: it refuses nothing.
    fn default() -> OfferFilter {
        let cold = match alloc::vec![0u16; Self::COUNTERS].into_boxed_slice().try_into() {
            Ok(c) => c,
            Err(_) => unreachable!("a vector of the counters' count is that long"),
        };
        OfferFilter {
            cold,
            poll: 0,
            away: false,
            quick: [0; 2],
            short: 0,
            cycles: false,
            min_start: 0,
            armed: false,
            below: 0,
            near: 0,
            near_for: None,
        }
    }
}

impl OfferFilter {
    /// The counters (a power of two).
    pub const COUNTERS: usize = 1 << 17;
    /// A counter whose pcs are hot: met the hot count of times with no block.
    pub const HOT: u16 = u16::MAX;
    /// A counter whose pcs hold a block or a resume point.
    pub const BLOCK: u16 = u16::MAX - 1;
    /// A counter whose pcs lie in the bundles a block being made off the machine's thread was decoded from.
    pub const MAKING: u16 = u16::MAX - 2;
    /// The counts stay below this, under the marks.
    pub const COUNTS_BELOW: u16 = u16::MAX - 3;
    /// The furthest a run's limit lies (master ticks) where [`OfferFilter::refuse`] answers without
    /// [`crate::Clock::short_of`]'s products: there they fit 64 bits at every rate it answers so at (below 2^32 master
    /// ticks a cycle, a denominator below 2^16).
    const FAR: u64 = 1 << 40;

    /// A filter with zeroed counters, the makings' poll at `poll` and the translator's settings ([`OfferFilter::set`]).
    #[must_use]
    pub fn new(hot: u32, on: bool, cycles: bool, min_start: u32, poll: u32) -> OfferFilter {
        let mut f = OfferFilter {
            poll,
            ..OfferFilter::default()
        };
        f.set(hot, on, cycles, min_start);
        f
    }

    /// The translator's settings: its hot count `hot`, its cold filter `on`, its budgets in `cycles`, the fewest cycles
    /// a chain starts with `min_start`.
    #[inline]
    pub fn set(&mut self, hot: u32, on: bool, cycles: bool, min_start: u32) {
        self.cycles = cycles;
        if min_start != self.min_start {
            self.min_start = min_start;
            self.near_for = None;
        }
        self.armed = hot > 1 && on;
        self.below = hot.min(u32::from(Self::COUNTS_BELOW));
    }

    /// The counter of `pc`: the pcs of one 32-byte stretch of program in one cache line of counters, the stretches
    /// spread by a hash.
    #[must_use]
    #[inline(always)]
    pub const fn slot(pc: u32) -> usize {
        let stretch = (pc >> 5).wrapping_mul(0x9E37_79B1) >> 16;
        ((stretch << 5 | (pc & 31)) as usize) & (Self::COUNTERS - 1)
    }

    /// Sets the filter to `clock`'s rate: the nearest gap to a run's limit (master ticks) past which an offer is not
    /// short, `n·num − 1` (`n` the fewest cycles a chain starts with, `num` at least 1). `u64::MAX` (always ask
    /// [`crate::Clock::short_of`]) where the products may not fit; 0 when `n` is 0. Found again only when the rate or
    /// `n` changed. Call it before [`OfferFilter::refuse`]: the core once a run, the translator before each refusal.
    #[inline]
    pub fn at_rate(&mut self, clock: &crate::Clock) {
        let rate = (clock.num, clock.den);
        if self.near_for != Some(rate) {
            self.near_for = Some(rate);
            let num = clock.num.max(1);
            self.near = if self.min_start == 0 {
                0
            } else if num < 1 << 32 && clock.den < 1 << 16 {
                u64::from(self.min_start) * num - 1
            } else {
                u64::MAX
            };
        }
    }

    /// Whether the offer at `pc` is refused before the translator's frame, the run's limit at `limit` (master ticks):
    /// fewer than the fewest cycles a chain starts with left (counted in [`OfferFilter::short`]), or
    /// [`OfferFilter::quick_refusal`]'s. The filter must be at `clock`'s rate ([`OfferFilter::at_rate`]).
    #[inline(always)]
    pub fn refuse(&mut self, clock: &crate::Clock, limit: u64, pc: u32) -> bool {
        debug_assert_eq!(
            self.near_for,
            Some((clock.num, clock.den)),
            "the filter at the clock's rate"
        );
        if !(self.cycles && limit > clock.local) {
            return false;
        }
        if self.may_be_short(clock, limit - clock.local) && clock.short_of(limit, self.min_start) {
            self.short += 1;
            return true;
        }
        self.quick_refusal(pc)
    }

    /// Whether an offer `gap` master ticks before its run's limit may be short of it. `false` only where it is not:
    /// the gap past [`OfferFilter::at_rate`]'s nearest and within [`OfferFilter::FAR`], the clock's remainder below its
    /// denominator. There
    /// `gap·den − frac ≥ (gap − 1)·den + 1 ≥ gap ≥ n·num > (n − 1)·num` (`n` the fewest cycles a chain starts with,
    /// `num` and `den` at least 1), every product within 64 bits: [`crate::Clock::short_of`]'s answer without its
    /// products.
    #[inline(always)]
    fn may_be_short(&self, clock: &crate::Clock, gap: u64) -> bool {
        !(gap > self.near && gap <= Self::FAR && clock.frac < clock.den)
    }

    /// Turns down the offer at `pc` as the translator's own look would (the makings' poll counted, the pc's count
    /// moved) when the pc is not hot yet or its block is being made. `false`, nothing changed, when it needs the
    /// translator (its count reaching the hot count, a block or a hot pc there, the poll's turn).
    #[inline(always)]
    pub fn quick_refusal(&mut self, pc: u32) -> bool {
        if !self.armed {
            return false;
        }
        // the poll's turn (the makings back) is the translator's
        if self.away && self.poll <= 1 {
            return false;
        }
        let c = &mut self.cold[Self::slot(pc)];
        // below the hot count (the marks above it): counted; a block being made there; else the translator's
        let k = if u32::from(*c) + 1 < self.below {
            *c += 1;
            0
        } else if *c == Self::MAKING {
            1
        } else {
            return false;
        };
        if self.away {
            self.poll -= 1;
        }
        self.quick[k] += 1;
        true
    }
}

/// [`row_flags`]: a control instruction (it changes the flow, sets up a repeat or conditions the next one).
pub const CONTROL: u8 = p::rows::CONTROL;
/// [`row_flags`]: its single memory operand is a long word.
pub const LONG: u8 = p::rows::LONG;
/// [`row_flags`]: a push, a pop, a call, a return or a software interrupt (it moves SP and SSP).
pub const STACK: u8 = p::rows::STACK;

/// The P unit's flags of row `row`. A translator reads [`CONTROL`], [`LONG`] and [`STACK`]; the others mark a row that
/// cannot be repeated, one that executes wholly in the address phase, one that cannot be in a parallel pair, a
/// single-repeat instruction and an explicit write of SP or SSP.
#[must_use]
pub fn row_flags(row: ngfxe_isa_c55x::decode::RowId) -> u8 {
    p::rows::flags(row)
}

/// Whether the instruction cannot be repeated (a row that cannot be, or a long opcode with a `*(#k23)` operand).
#[must_use]
pub fn nonrepeatable(row: ngfxe_isa_c55x::decode::RowId, insn: &ngfxe_isa_c55x::decode::Insn) -> bool {
    p::rows::nonrepeatable(row, insn)
}

/// Whether the bundle stops the core while a local loop is the innermost running: a call, a return, an indirect branch
/// or a software interrupt (SPRU374G p. 5-399).
#[must_use]
pub fn stops_in_local<B: C55xBus>(bundle: &Bundle<B>) -> bool {
    p::stops_in_local(bundle)
}

/// Whether `o` runs wholly in the address phase (its writes the address phase's, which a pair's second reads).
#[must_use]
pub fn address_phase_only<B: C55xBus>(o: &Op<B>) -> bool {
    p::rows::address_phase_only(o)
}

/// A push's or a pop's move of SP in words, and whether SSP moves with it; `None` for every other row.
#[must_use]
pub fn stack_step(row: ngfxe_isa_c55x::decode::RowId) -> Option<(i16, bool)> {
    p::rows::stack_step(row)
}

/// How row `row` uses its `Xmem` and `Ymem` ([`Dual`]).
#[must_use]
pub fn dual_kind(row: ngfxe_isa_c55x::decode::RowId) -> Dual {
    crate::unit::ea::dual_kind(row)
}

/// Whether `o`, an `XCC` row ([`is_xcc`]), is the `XCCPART` form (the second byte's top bit), whose instruction's
/// address phase runs when the condition fails.
#[must_use]
pub fn is_xcc_part<B: C55xBus>(o: &Op<B>) -> bool {
    p::xcc::is_part(o)
}

/// The register pairs `SWAP` code `code` exchanges (`SWAP`, `SWAPP`, `SWAP4`, SPRU374G pp. 5-493 to 5-503); `None` for
/// a reserved code, where the core stops.
#[must_use]
pub fn swaps(code: u32) -> Option<&'static [(Reg, Reg)]> {
    crate::unit::a::swaps(code)
}

/// Whether `o` is an `XCC`/`XCCPART` row (any of its three opcode positions).
#[must_use]
pub fn is_xcc<B: C55xBus>(o: &Op<B>) -> bool {
    p::xcc::is_xcc(o)
}

/// Whether the boundary before the next bundle changes nothing, the interrupt inputs at `lines`: no input changed since
/// the last boundary sampled them, no NMI waits, the core does not idle, and no maskable request is pending and enabled
/// unless INTM masks it steadily (set, no INTM window open). Then `unit::p::boundary` changes and takes nothing (its
/// tests hold it to that), and so does every boundary after it until a bundle changes INTM or the enables, which ends
/// a translated block.
///
/// A request the acceptance passes by at this boundary only is therefore not quiet: between a standalone `XCC` and its
/// instruction, before a stack pointer is written, or under a clear of INTM still in flight (five packets). A block
/// entered there would meet the request unmasked a bundle on.
#[must_use]
pub fn boundary_quiet(regs: &Regs, layout: StatusLayout, lines: u64) -> bool {
    let r = Seen::of(regs);
    if !p::boundary_due(r, lines) {
        return true;
    }
    lines == regs.lines
        && !regs.nmi_pending
        && !regs.idle
        && status::get(layout, regs, Mode::Intm)
        && regs.intm_window == 0
}

impl<B: C55xBus> Lead3<B> {
    /// A copy of the bundle at `pc` as the core runs it, through the pre-decode cache (decoded afresh with the cache
    /// off). Its program pages are marked as code either way ([`Lead3::code_pages`]).
    pub fn decode_at(&mut self, bus: &mut B, pc: u32) -> Bundle<B> {
        let page = self.core.cfg.page;
        if self.run.predecode {
            self.cache.get(bus, &self.table, page, pc).clone()
        } else {
            let b = crate::predecode::decode_bundle(bus, &self.table, page, pc);
            let (lo, hi) = b.span();
            self.cache.mark_span(lo, hi);
            b
        }
    }

    /// A copy of the bundle at `pc` for a translator's decode-ahead: the cached bundle if there is one, else decoded
    /// afresh outside the cache. The cache's contents and replacement order stay untouched, so nothing of the core's
    /// depends on when or how often a translator decodes; the bus's fetch has no side effect ([`C55xBus::fetch`]). No
    /// page is marked as code: what lies ahead may be data, and a page marked for it would move [`Lead3::code_epoch`]
    /// at each write there. The translator marks the bytes it made a block from ([`Lead3::mark_code`]).
    pub fn decode_quiet(&self, bus: &mut B, pc: u32) -> Bundle<B> {
        if self.run.predecode
            && let Some(b) = self.cache.peek(pc)
        {
            return b.clone();
        }
        crate::predecode::decode_bundle(bus, &self.table, self.core.cfg.page, pc)
    }

    /// The bundle at `pc` decoded from `src` (copies of the program's bytes, for a block made on another worker) with
    /// this core's table: [`Lead3::decode_quiet`]'s bundle where `src` answers as this core's bus did. Touches nothing
    /// of this core's (no cache, no page marked).
    pub fn decode_from<S: C55xBus + ?Sized>(&self, src: &mut S, pc: u32) -> Bundle<B> {
        crate::predecode::decode_bundle(src, &self.table, self.core.cfg.page, pc)
    }

    /// The bundle at `pc` for a block whose hash is taken of `bytes`, the translator's copy of what the bus's fetch gave
    /// there (at most [`FETCH`]): the code of these very bytes. As [`Lead3::decode_quiet`] gives it, with the waits the
    /// core holds, but where the core holds other code decoded: another master has laid these bytes since, and the
    /// program has yet to clear its cache.
    pub fn decode_copy(&self, bus: &mut B, pc: u32, bytes: &[u8]) -> Bundle<B> {
        let b = crate::predecode::decode_bytes(bus, &self.table, self.core.cfg.page, pc, bytes);
        match self.cache.peek(pc).filter(|_| self.run.predecode) {
            Some(held) if held.same_code(&b) => held.clone(),
            _ => b,
        }
    }

    /// Marks the program bytes `[lo, hi)` as code ([`Lead3::code_pages`]): the bytes of a translation made from quiet
    /// decodes, or taken back after a flush cleared the marks.
    pub fn mark_code(&mut self, lo: u32, hi: u32) {
        self.cache.mark_span(lo, hi);
    }

    /// The interrupt inputs the next boundary samples: the bus's, or those last given through
    /// [`ngfxe_emu_core::Processor::set_irq_inputs`].
    pub fn boundary_lines(&self, bus: &mut B) -> u64 {
        bus.irq_inputs().unwrap_or(self.run.lines).0
    }

    /// Whether the core stands between two bundles with nothing of its own pending: no reset vector fetch, debugger
    /// branch or stalled bundle, no stop, no breakpoint, no `faults` defect planted (a block runs the defect-free
    /// semantics). The bundle at the pc is then what the next step runs once its boundary passes ([`boundary_quiet`]).
    #[must_use]
    pub fn block_ready(&self) -> bool {
        !self.planted() && self.run.pending == Pending::None && self.run.stop.is_none() && self.run.bps.is_empty()
    }

    /// Counts a translated block's `instructions` and `cycles` and advances the local time by the cycles in one sum,
    /// the remainder carried: the same time as the bundles' advances one by one (the division is exact with its
    /// remainder).
    pub fn retire(&mut self, instructions: u64, cycles: u64) {
        self.core.instret += instructions;
        self.core.cycles += cycles;
        self.clock.advance_whole(cycles);
    }

    /// Counts a translated block's `lines` 32-bit fetches as instruction-cache hits, all found at the block's entry.
    /// Nothing a block runs changes the cache: a miss, CACLR and every write of `ST3_55` are the interpreter's.
    pub fn fetched(&mut self, lines: u64) {
        self.icache.hits += lines;
    }

    /// Takes back a translated block's missed fetches and their fills. A block fills a miss in the translator's copy of
    /// the cache by the cache's rule ([`crate::icache::fetch_lines`]); the dispatcher hands back the `blocks` the fills
    /// changed (index, tag, validity bits) and the fetches' counts `f` ([`crate::icache::ICache::take_fills`]). Lines
    /// found by blocks that missed nothing count through [`Lead3::fetched`].
    pub fn take_fills(&mut self, f: &Fetch, blocks: &[(u8, u16, u8)]) {
        self.icache.take_fills(f, blocks);
    }

    /// The 256-byte program pages (bit `p % 64` of word `p / 64`, over the 24-bit space) where pre-decoded code may
    /// lie: every page a decode read since the last flush. A data write to one moves [`Lead3::code_epoch`]; a write
    /// elsewhere drops no decoded code.
    #[must_use]
    pub fn code_pages(&self) -> &[u64] {
        self.cache.pages()
    }

    /// How many pages of [`Lead3::code_pages`] were marked so far, one marked again after a flush counted again: while
    /// neither this nor [`Lead3::code_epoch`] moves, the pages of a core are the same.
    #[must_use]
    pub fn code_marks(&self) -> u64 {
        self.cache.marks()
    }

    /// How often code was dropped: the writes that met a page of [`Lead3::code_pages`] (the core's own, and
    /// [`ngfxe_emu_core::Processor::invalidate_code`]'s), and the cache's flushes, each of which clears the pages.
    #[must_use]
    pub fn code_epoch(&self) -> CodeEpoch {
        self.cache.epoch()
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::{IrqInputs, Processor};

    use super::boundary_quiet;
    use crate::{BareBus, Boundary, Config, Lead3, Mode, StatusLayout};

    /// A small deterministic generator (xorshift64*).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn chance(&mut self, one_in: u64) -> bool {
            self.next().is_multiple_of(one_in)
        }
    }

    /// [`Lead3::decode_quiet`] gives [`Lead3::decode_at`]'s bundle and leaves the pre-decode cache as it was (no miss,
    /// nothing filled, the replacement order the same, no page marked as code).
    #[test]
    fn a_quiet_decode_is_the_core_s_bundle_and_leaves_its_cache_alone() {
        let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
        let mut bus = BareBus::new();
        // NOP; NOP; NOP at 0x2000; 0x2001 and 0x2002 fall in the next sets (pc ^ pc >> 11)
        bus.load(0x2000, &[0x20, 0x20, 0x20]);
        let quiet = core.decode_quiet(&mut bus, 0x2000);
        assert_eq!(core.cache.misses, 0, "a quiet decode is no miss");
        assert!(core.code_pages().iter().all(|w| *w == 0), "no page marked");
        let at = core.decode_at(&mut bus, 0x2000);
        assert_ne!(core.code_pages()[0] & 1 << (0x2000 >> 8), 0, "its page marked as code");
        assert_eq!(alloc::format!("{quiet:?}"), alloc::format!("{at:?}"));
        assert_eq!(core.cache.misses, 1);
        // held now: quiet decodes of it and of two others move nothing
        let again = core.decode_quiet(&mut bus, 0x2000);
        assert_eq!(alloc::format!("{again:?}"), alloc::format!("{at:?}"));
        let _ = core.decode_quiet(&mut bus, 0x2001);
        let _ = core.decode_quiet(&mut bus, 0x2002);
        assert_eq!(core.cache.misses, 1);
        let _ = core.decode_at(&mut bus, 0x2000);
        assert_eq!(core.cache.misses, 1, "still held");
    }

    /// [`Lead3::decode_from`] gives the core's own bundle from another bus's bytes (a pair, a soft-dual packet, an
    /// unknown opcode, nothing mapped) and touches nothing of the core's.
    #[test]
    fn a_decode_from_another_bus_is_the_core_s_bundle_and_touches_nothing() {
        let core: Lead3<BareBus> = Lead3::new(Config::lead3());
        let mut mine = BareBus::new();
        let mut other = BareBus::new();
        // NOP; then bytes the decode reads as a pair and as unknown opcodes, at two addresses, in both buses
        let code = [0x20, 0x20, 0x20, 0x4A, 0x7A, 0x40, 0x10, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        for b in [&mut mine, &mut other] {
            b.load(0x2000, &code);
            b.load(0x3100, &code);
        }
        let fresh: Lead3<BareBus> = Lead3::new(Config::lead3());
        for pc in [0x2000, 0x2001, 0x2003, 0x2005, 0x2007, 0x3100, 0x3105, 0x5000] {
            let from = core.decode_from(&mut other, pc);
            let quiet = fresh.decode_quiet(&mut mine, pc);
            assert_eq!(alloc::format!("{from:?}"), alloc::format!("{quiet:?}"), "pc {pc:#x}");
        }
        assert_eq!(core.cache.misses, 0, "no miss");
        assert!(core.code_pages().iter().all(|w| *w == 0), "no page marked");
    }

    /// Whenever [`boundary_quiet`] holds, the boundary takes and changes nothing, over random states biased toward the
    /// cases it weighs; many states it calls loud do change something.
    #[test]
    fn a_quiet_boundary_changes_nothing() {
        let mut g = Rng(0x5EED_0B0D_A11E);
        let (mut quiet, mut loud_changed) = (0u32, 0u32);
        let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
        let mut bus = BareBus::new();
        let reset = *core.regs();
        for _ in 0..20_000 {
            let _ = core.take_stop();
            core.force_pc(0x2000);
            *core.regs_mut() = reset;
            let r = core.regs_mut();
            r.pc = 0x2000;
            r.lines = if g.chance(2) { 0 } else { g.next() & 0x7FF_FFFE };
            let lines = if g.chance(2) { r.lines } else { g.next() & 0x7FF_FFFE };
            r.nmi_pending = g.chance(6);
            r.idle = g.chance(6);
            r.ifr = [(g.next() as u16) & 0xFFFC, (g.next() as u16) & 0x07FF];
            r.ier = if g.chance(3) {
                [0, 0]
            } else {
                [(g.next() as u16) & 0xFFFC, (g.next() as u16) & 0x07FF]
            };
            r.intm_window = if g.chance(3) { (g.next() & 0x1F) as u8 } else { 0 };
            r.flow.xcc = if g.chance(5) { (g.next() % 4) as u8 } else { 0 };
            r.sp_init = !g.chance(6);
            r.ssp_init = !g.chance(6);
            r.sp = 0x4000;
            r.ssp = 0x3000;
            let intm = g.chance(2);
            core.set_mode(Mode::Intm, intm);
            core.set_irq_inputs(IrqInputs(lines));
            let before = (*core.regs(), *core.tripwires());
            let q = boundary_quiet(core.regs(), StatusLayout::Lead3, lines);
            let b = core.boundary(&mut bus);
            let same = (*core.regs(), *core.tripwires()) == before && b == Boundary::Open;
            if q {
                quiet += 1;
                assert!(
                    same,
                    "a quiet boundary changed something: {before:?} -> {:?} ({b:?})",
                    core.regs()
                );
            } else if !same {
                loud_changed += 1;
            }
        }
        assert!(quiet > 1_000, "too few quiet states drawn: {quiet}");
        assert!(loud_changed > 1_000, "too few loud states drawn: {loud_changed}");
    }

    /// The filter's look at a run's limit agrees with [`crate::Clock::short_of`] over random clocks and gaps (past
    /// [`super::OfferFilter`]'s bounds too), the rate and the fewest cycles changed under it: with a hot count of 1 it
    /// refuses exactly what is short, and counts it.
    #[test]
    fn the_filters_look_at_a_limit_is_short_of() {
        use super::OfferFilter;
        use crate::Clock;
        let mut rng = Rng(0x7827_0FFE_45C0_0D11);
        let mut f = OfferFilter::new(1, true, true, 8, 64);
        let (mut short, mut fast) = (0u64, 0u64);
        for i in 0..400_000u64 {
            if i % 1_000 == 0 {
                let n = [0, 1, 2, 8, 1_000, u32::MAX][(rng.next() % 6) as usize];
                f.set(1, true, true, n);
            }
            let num = match rng.next() % 8 {
                0 => 1 << 32,
                1 => u64::MAX,
                k => 1 + rng.next() % (5 * k),
            };
            let den = [1, 1, 2, 3, 7, 1_000, 65_535, 1 << 16, 1 << 20][(rng.next() % 9) as usize];
            let frac = if rng.chance(50) {
                den + rng.next() % 4
            } else {
                rng.next() % den
            };
            let local = rng.next() >> (rng.next() % 64);
            let n = f.min_start;
            let near = u64::from(n).saturating_mul(num.max(1));
            let gap = match rng.next() % 6 {
                0 => near.saturating_sub(rng.next() % 4),
                1 => near.saturating_add(rng.next() % 4),
                2 => rng.next() % 4_096,
                3 => (1 << 40) - 2 + rng.next() % 4,
                4 => rng.next() >> (rng.next() % 64),
                _ => rng.next(),
            };
            let limit = local.saturating_add(gap);
            let clock = Clock { num, den, local, frac };
            let want = limit > local && clock.short_of(limit, n);
            let before = f.short;
            f.at_rate(&clock);
            assert_eq!(f.refuse(&clock, limit, 0x1000), want, "{clock:?} limit {limit} n {n}");
            assert_eq!(f.short - before, u64::from(want));
            short += u64::from(want);
            fast += u64::from(limit > local && !f.may_be_short(&clock, limit - local));
        }
        assert!(
            short > 10_000 && fast > 100_000,
            "{short} short, {fast} answered without the products"
        );
    }
}
